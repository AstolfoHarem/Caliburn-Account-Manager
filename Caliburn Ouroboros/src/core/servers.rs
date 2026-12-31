//! The servers of a game: list, regions, finding a player and picking one at random.
use super::account::{Account, find_user};
use super::http::Ask;
use super::tools::{Json, Stop, escape, lock, random};
use super::{Fail, Out, accounts, log, problem, settings, ui};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;
use windows::Win32::NetworkManagement::IpHelper::{ICMP_ECHO_REPLY, IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho};

#[derive(Clone, Default)]
pub struct Server {
    pub id: String,
    pub kind: &'static str,
    pub region: Option<String>,
    pub name: Option<String>,
    pub playing: i64,
    pub max_players: i64,
    pub ping: i64,
    pub fps: f64,
    /// What to put in the Job ID box to join it.
    pub job: String,
    address: Option<String>,
}

type Shared = Arc<Mutex<Server>>;

#[derive(Default)]
struct Listed { place: i64, servers: Option<HashMap<String, Shared>> }

static LISTED: Mutex<Listed> = Mutex::new(Listed { place: 0, servers: None });
static CURRENT: Mutex<Option<Stop>> = Mutex::new(None);
/// Whether the list waits before its next page, because nobody sees it.
static HELD: Mutex<bool> = Mutex::new(false);
static GO_ON: Condvar = Condvar::new();

impl Server {
    fn read(item: &Value, kind: &'static str) -> Self {
        let id = item["id"].words();

        Server {
            kind,
            region: None,
            name: item["name"].text(),
            playing: item["playing"].whole().unwrap_or(0),
            max_players: item["maxPlayers"].whole().unwrap_or(0),
            ping: item["ping"].whole().unwrap_or(0),
            fps: item["fps"].real().unwrap_or(0.0).round_ties_even(),
            job: if kind == "Private" { format!("VIP:{}", item["accessCode"].words()) } else { id.clone() },
            id,
            address: None,
        }
    }

    pub fn view(&self) -> Value {
        json!({ "id": self.id, "type": self.kind, "region": self.region, "name": self.name, "playing": self.playing, "maxPlayers": self.max_players, "ping": self.ping, "fps": self.fps, "job": self.job })
    }
}

pub fn cancel() {
    if let Some(current) = lock(&CURRENT).as_ref() { current.stop() }
    wake();
}

/// The window shows something else than the list, or the list again.
pub fn hold(yes: bool) {
    *lock(&HELD) = yes;
    if !yes { wake() }
}
#[cfg(test)]
pub fn held() -> bool { *lock(&HELD) }

/// Whoever waits has looked at everything before it sleeps, so nobody misses this.
fn wake() { drop(lock(&HELD)); GO_ON.notify_all() }

fn wait_for_window(stop: &Stop) -> Out {
    let mut held = lock(&HELD);
    while *held && !stop.stopped() { held = GO_ON.wait(held).unwrap_or_else(PoisonError::into_inner) }
    drop(held);
    stop.check()
}

fn begin() -> Stop {
    cancel();
    let stop = Stop::default();
    *lock(&CURRENT) = Some(stop.clone());
    stop
}

/// One page after another. Waits when Roblox asks to slow down.
fn page(url: &str, account: Option<&Account>, stop: &Stop) -> Out<Value> {
    for attempt in 0.. {
        let reply = Ask::get(url).maybe_by(account).stop(stop).send()?;
        stop.check()?;

        let page = reply.json();
        if reply.ok() && page.is_object() { return Ok(page) }
        if reply.status != 429 || attempt == 5 { return problem(reply.reason()) }

        ui::push("servers", json!({ "waiting": true }));
        stop.sleep(Duration::from_secs(3 * (attempt + 1)))?;
    }

    Err(Fail::Cancelled)
}

/// Sends the server list to the window page by page.
pub fn list(place: i64, account: Option<&Account>) -> Out<Value> {
    let stop = begin();
    let mut count = 0;
    *lock(&LISTED) = Listed { place, servers: Some(HashMap::new()) };

    let mut add = |servers: Vec<Server>| {
        let new: Vec<_> = servers.into_iter().filter(|server| !server.id.is_empty()).collect();
        count += new.len();
        let views: Vec<_> = new.iter().map(Server::view).collect();
        { let mut listed = lock(&LISTED); for server in new { listed.servers.get_or_insert_default().insert(server.id.clone(), Arc::new(Mutex::new(server))); } }
        ui::push("servers", json!({ "place": place, "add": views }));
    };

    let mut private = || -> Out {
        let mut cursor = String::new();

        loop {
            wait_for_window(&stop)?;
            let page = page(&format!("https://games.roblox.com/v1/games/{place}/private-servers?limit=100&sortOrder=Asc&cursor={}", escape(&cursor)), account, &stop)?;
            add(page["data"].items().iter().map(|item| {
                let mut server = Server::read(item, "Private");
                if server.id.is_empty() { server.id = format!("vip-{}", item["vipServerId"].words()) }
                server
            }).collect());

            cursor = page["nextPageCursor"].words();
            if cursor.is_empty() { return Ok(()) }
        }
    };

    let result = if account.is_none() { Ok(()) } else { match private() { Err(Fail::Problem(text)) => { log::warn(&format!("Private servers: {text}")); Ok(()) } done => done } };

    let mut public = || -> Out {
        let mut cursor = String::new();

        loop {
            wait_for_window(&stop)?;
            let page = page(&format!("https://games.roblox.com/v1/games/{place}/servers/Public?sortOrder=Asc&limit=100&cursor={}", escape(&cursor)), None, &stop)?;
            add(page["data"].items().iter().map(|item| Server::read(item, "Public")).collect());
            cursor = page["nextPageCursor"].words();
            if cursor.is_empty() { return Ok(()) }
        }
    };

    match result.and_then(|_| public()) {
        Ok(()) => Ok(json!({ "count": count, "stopped": false })),
        Err(Fail::Cancelled) => Ok(json!({ "count": count, "stopped": true })),
        Err(error) => Err(error),
    }
}

/// A random server with room, or the emptiest one.
pub fn shuffle(place: i64) -> Out<Option<String>> {
    let lowest = settings::on("General", "ShuffleChoosesLowestServer");
    let pages = if lowest { 1 } else { settings::number("General", "ShufflePageCount", 1.0, 100.0) as usize };
    let mut open = vec![];
    let mut cursor = String::new();

    for _ in 0..pages {
        let reply = Ask::get(format!("https://games.roblox.com/v1/games/{place}/servers/Public?sortOrder=Asc&limit=100&cursor={}", escape(&cursor))).send()?;
        if !reply.ok() { break }

        let page = reply.json();
        open.extend(page["data"].items().iter().map(|item| Server::read(item, "Public")).filter(|server| server.playing > 0 && server.playing < server.max_players));
        cursor = page["nextPageCursor"].words();
        if cursor.is_empty() { break }
    }

    if open.is_empty() { return Ok(None) }
    let index = if lowest { (0..open.len()).min_by_key(|index| open[*index].playing).unwrap_or(0) } else { random(0, open.len() as u64) as usize };
    Ok(Some(open.swap_remove(index).id))
}

/// Goes through the servers and compares player pictures with the one of the user.
pub fn find_player(place: i64, name: &str) -> Out<Option<Value>> {
    let stop = begin();
    let user = find_user(name)?;

    let picture = Ask::get(format!("https://thumbnails.roblox.com/v1/users/avatar-headshot?size=48x48&format=Png&userIds={user}")).stop(&stop).send()?;
    let wanted = picture.json()["data"][0]["imageUrl"].words();
    if wanted.is_empty() { return problem("The picture of this user could not be loaded") }

    let mut cursor = String::new();
    let mut searched = 0;

    loop {
        let page = page(&format!("https://games.roblox.com/v1/games/{place}/servers/Public?limit=100&cursor={}", escape(&cursor)), None, &stop)?;
        let tokens: Vec<_> = page["data"].items().iter().flat_map(|item| item["playerTokens"].items().iter().map(move |token| (token, item))).collect();
        searched += page["data"].items().len();

        for part in tokens.chunks(100) {
            let body: Value = part.iter().enumerate().map(|(index, (token, _))| json!({ "requestId": index.to_string(), "type": "AvatarHeadShot", "targetId": 0, "token": token, "format": "png", "size": "48x48" })).collect();
            let reply = Ask::post("https://thumbnails.roblox.com/v1/batch").json(body).stop(&stop).send()?;
            stop.check()?;

            let answer = reply.json();
            let found = answer["data"].items().iter().filter(|item| item["imageUrl"].as_str() == Some(&wanted)).find_map(|item| part.get(item["requestId"].whole()? as usize));

            if let Some((_, item)) = found {
                let server = Server::read(item, "Public");
                let view = server.view();
                let mut listed = lock(&LISTED);
                listed.place = place;
                listed.servers.get_or_insert_default().insert(server.id.clone(), Arc::new(Mutex::new(server)));
                return Ok(Some(view));
            }
        }

        ui::push("servers", json!({ "searched": searched }));
        cursor = page["nextPageCursor"].words();
        if cursor.is_empty() { return Ok(None) }
        stop.sleep(Duration::from_millis(750))?;
    }
}

// Regions

/// Finds out where servers are. At most 16 at a time, or Roblox stops answering.
pub fn regions(ids: &[String], main_place: i64) -> Out {
    let Some(account) = accounts::any_login() else { return problem("Regions need a signed in account") };

    let (place, servers) = {
        let listed = lock(&LISTED);
        let known = |id: &String| listed.servers.as_ref()?.get(id).cloned();
        (listed.place, ids.iter().take(16).filter_map(known).filter(|server| lock(server).kind == "Public").collect::<Vec<_>>())
    };

    let inside = main_place > 0 && main_place != place;

    // Places inside a universe can only be asked about after joining its main place.
    if inside { Ask::post("https://gamejoin.roblox.com/v1/join-game").by(&account).json(json!({ "placeId": main_place })).agent("Roblox/WinInet").send()?; }

    let views: Vec<_> = servers.iter().map(|server| { let mut server = lock(server); if server.address.is_none() { server.region = Some("Loading".into()) } server.view() }).collect();
    ui::push("servers", json!({ "update": views }));

    for server in &servers {
        let (id, mut address) = { let server = lock(server); (server.id.clone(), server.address.clone()) };

        if address.is_none() {
            let region = match find_region(&id, &account, place, inside) {
                Ok((region, found)) => { address = found; region }
                Err(error) => { log::warn(&format!("Region: {error}")); "Failed".into() }
            };

            let mut server = lock(server);
            server.region = Some(region);
            server.address = address.clone();
        }

        if let Some(time) = address.and_then(|address| ping(&address)) { lock(server).ping = time }

        let view = lock(server).view();
        ui::push("servers", json!({ "update": [view] }));
    }

    Ok(())
}

/// Whether this account could join a server right now. When Roblox does not say, it is worth a try.
pub fn has_room(account: &Account, place: i64, job: &str) -> Out<bool> {
    let reply = Ask::post("https://gamejoin.roblox.com/v1/join-game-instance").by(account).json(json!({ "gameId": job, "placeId": place })).agent("Roblox/WinInet").send()?;
    let unknown = reply.offline() || reply.status == 429 || reply.status >= 500;
    Ok(unknown || reply.ok() && reply.json()["status"].whole() == Some(2))
}

/// The text for the region and the address when it is known.
fn find_region(id: &str, account: &Account, place: i64, inside: bool) -> Out<(String, Option<String>)> {
    let mut body = json!({ "gameId": id, "placeId": place });
    if inside { body["isTeleport"] = true.into() }
    let reply = Ask::post("https://gamejoin.roblox.com/v1/join-game-instance").by(account).json(body).agent("Roblox/WinInet").send()?;
    if !reply.ok() { return Ok((reply.reason(), None)) }

    let answer = reply.json();
    let script = &answer["joinScript"];
    let address = script["UdmuxEndpoints"][0]["Address"].text().or_else(|| script["MachineAddress"].text()).unwrap_or_default();

    if address.is_empty() {
        let status = answer["status"].whole().unwrap_or(0);
        return Ok((match status { 6 | 22 => "Server full".into(), 11 => "Server closed".into(), 12 => "No access".into(), _ => answer["message"].text().unwrap_or_else(|| format!("Error {status}")) }, None));
    }

    let Value::Object(mut info) = Ask::get(settings::get("General", "IPApiLink").replace("<ip>", &address)).send()?.json() else { return Ok(("Lookup failed".into(), None)) };
    info.insert("address".into(), address.as_str().into());
    info.insert("port".into(), script["ServerPort"].clone());

    let format = settings::get("General", "ServerRegionFormat");
    let region = regex!(r"<(\w+)>").replace_all(&format, |name: &regex::Captures| info.get(&name[1]).and_then(Json::text).unwrap_or_else(|| "?".into())).into_owned();
    Ok((region, Some(address)))
}

/// Milliseconds to the server and back, or nothing when it does not answer.
fn ping(address: &str) -> Option<i64> {
    let address: Ipv4Addr = address.parse().ok()?;
    let data = [0u8; 32];
    let mut answer = [0u64; 32]; // room for the answer, in 8 bytes so its fields line up

    unsafe {
        let handle = IcmpCreateFile().ok()?;
        let time = (0..4).find_map(|_| {
            let count = IcmpSendEcho(handle, u32::from_ne_bytes(address.octets()), data.as_ptr() as _, data.len() as u16, None, answer.as_mut_ptr() as _, size_of_val(&answer) as u32, 400);
            let answer = &*(answer.as_ptr() as *const ICMP_ECHO_REPLY);
            (count > 0 && answer.Status == 0).then_some(answer.RoundTripTime as i64)
        });
        let _ = IcmpCloseHandle(handle);
        time
    }
}
