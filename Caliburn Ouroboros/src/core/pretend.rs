//! A pretend Roblox with made-up users, for checks and for trying out the window. Not part of a release.
//! Nothing here ever reaches the real Roblox.
use super::account::{Account, Data};
use super::http::{self, Answer, Request, Trouble};
use super::shell::{self, Program};
use super::tools::{Json, Moment, lock, pause};
use super::{Out, client_settings, cryptography, multi_roblox, paths, players, program};
use regex::Regex;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, MutexGuard};

/// A made-up user.
#[derive(Clone, Default)]
pub struct Person {
    pub id: i64,
    pub name: String,
    pub cookie: String,
    pub password: String,
    pub pin: Option<String>,
    pub friends: Vec<i64>,
    /// Who asked to be a friend.
    pub wanted: Vec<i64>,
    pub privacy: String,
    pub display: Option<String>,
    pub robux: i64,
    pub unlocked: bool,
    pub blocked: BTreeSet<i64>,
    pub presence: i64,
    pub place: i64,
    pub job: Option<String>,
    /// Others can't see that it plays.
    pub hides: bool,
}

/// Answers the requests of the app the way Roblox does.
pub struct Roblox {
    pub people: Vec<Person>,
    pub seen: Vec<String>,
    pub offline: bool,
    pub limit_next: u32,
    pub purchased: Option<String>,
    /// Asks the real Roblox for public game data. Never with a login.
    pub real: bool,
    /// What was sent to the pretend Discord, and how many of the next messages it puts off.
    pub posts: Vec<String>,
    pub busy_discord: u32,
    fresh: u64,
}

static ROBLOX: Mutex<Roblox> = Mutex::new(Roblox { people: Vec::new(), seen: Vec::new(), offline: false, limit_next: 0, purchased: None, real: false, posts: Vec::new(), busy_discord: 0, fresh: 0 });
pub fn roblox() -> MutexGuard<'static, Roblox> { lock(&ROBLOX) }

pub const WARNING: &str = "_|WARNING:-DO-NOT-SHARE-THIS.--Sharing-this-will-allow-someone-to-log-in-as-you-and-to-steal-your-ROBUX-and-items.|_";
const CSRF: &str = "csrf-token-of-the-test";
const ACCESS: &str = "aaaaaaaa-1111-2222-3333-bbbbbbbbbbbb";

pub fn server(number: usize) -> String { format!("00000000-0000-0000-0000-{number:012}") }

impl Roblox {
    pub fn add(&mut self, id: i64, name: &str) -> &mut Person {
        let cookie = self.new_cookie();
        self.people.push(Person { id, name: name.into(), cookie, password: "Password1".into(), privacy: "NoOne".into(), robux: 100, ..Default::default() });
        self.people.last_mut().expect("just added")
    }

    pub fn new_cookie(&mut self) -> String {
        self.fresh += 1;
        let mut state = self.fresh.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let letters = (0..600).map(|_| { state ^= state << 13; state ^= state >> 7; state ^= state << 17; char::from(b"0123456789ABCDEF"[(state >> 32) as usize % 16]) });
        WARNING.chars().chain(letters).collect()
    }

    #[cfg(test)]
    pub fn asked(&self, part: &str) -> usize { self.seen.iter().filter(|url| url.contains(part)).count() }
}

fn reply(value: Value) -> Answer { raw(200, value.to_string()) }
fn raw(status: u16, text: String) -> Answer { Answer { status, headers: vec![("Content-Type".into(), "application/json; charset=utf-8".into())], body: text.into_bytes() } }
fn error(status: u16, message: &str) -> Answer { raw(status, json!({ "errors": [{ "code": 0, "message": message }] }).to_string()) }
fn with(mut answer: Answer, name: &str, value: &str) -> Answer { answer.headers.push((name.into(), value.into())); answer }

fn decode(text: &str) -> String {
    let (mut bytes, mut rest) = (vec![], text.as_bytes());
    while let [first, others @ ..] = rest {
        rest = others;
        let code = (*first == b'%').then(|| others.get(..2)).flatten().and_then(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok());
        match code { Some(byte) => { bytes.push(byte); rest = &others[2..] } None => bytes.push(if *first == b'+' { b' ' } else { *first }) }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn field(form: &str, name: &str) -> String { form.split('&').filter_map(|part| part.split_once('=')).find(|part| part.0 == name).map(|part| decode(part.1)).unwrap_or_default() }

fn handle(request: &Request) -> Result<Answer, Trouble> {
    let header = |name: &str| request.headers.iter().find(|header| header.0.eq_ignore_ascii_case(name)).map(|header| header.1.as_str());
    let cookie = header("Cookie").and_then(|cookie| cookie.split_once('=')).map(|cookie| cookie.1.to_string());
    let body = String::from_utf8_lossy(request.body.as_deref().unwrap_or_default()).into_owned();
    let (_, rest) = request.url.split_once("://").unwrap_or_default();
    let (address, query) = rest.split_once('?').unwrap_or((rest, ""));
    let host = address.split('/').next().unwrap_or_default();
    let url = format!("{} {address}", request.method);

    if host.ends_with(".rbxcdn.com") { return Ok(Answer { status: 200, headers: vec![], body: picture(address) }) }

    let mut roblox = roblox();
    roblox.seen.push(url.clone());
    if roblox.offline { return Err(Trouble::Offline("offline".into())) }
    assert!(cookie.is_none() || http::is_roblox(host), "A cookie left Roblox");

    if host == "discord.com" {
        if address.contains("/webhooks/404") { return Ok(raw(404, json!({ "message": "Unknown Webhook", "code": 10015 }).to_string())) }
        if roblox.busy_discord > 0 { roblox.busy_discord -= 1; return Ok(raw(429, json!({ "message": "You are being rate limited.", "retry_after": 0.6, "global": false }).to_string())) }
        roblox.posts.push(body);
        return Ok(reply(json!({ "id": "1" })));
    }

    if roblox.limit_next > 0 { roblox.limit_next -= 1; return Ok(error(429, "Too many requests")) }

    let me = cookie.as_ref().and_then(|cookie| roblox.people.iter().position(|person| person.cookie == *cookie));

    if cookie.is_none() && roblox.real && host != "presence.roblox.com" && !(url.ends_with("/usernames/users") && roblox.people.iter().any(|person| body.contains(&format!("\"{}\"", person.name)))) {
        drop(roblox);
        return http::network(request);
    }

    if cookie.is_some() && me.is_none() { return Ok(error(401, "User is not authenticated")) }
    if request.method != "GET" && me.is_some() && header("X-CSRF-TOKEN") != Some(CSRF) { return Ok(with(error(403, "XSRF token invalid"), "x-csrf-token", CSRF)) }

    drop(roblox);
    { let mut busy = lock(&BUSY); busy.0 += 1; busy.1 = busy.1.max(busy.0); }
    pause(5);
    lock(&BUSY).0 -= 1;
    Ok(answer(&url, query, &body, me).unwrap_or_else(|| error(404, &format!("Nothing here: {url}"))))
}

/// Which address was asked, and the first number in it.
struct Asked<'a>(&'a str);
impl Asked<'_> {
    fn is(&self, pattern: &str) -> Option<i64> {
        let found = Regex::new(&format!("^(?:{pattern})$")).expect("a fixed pattern").captures(self.0)?;
        Some(found.get(1).and_then(|number| number.as_str().parse().ok()).unwrap_or(0))
    }
}

fn answer(url: &str, query: &str, body: &str, me: Option<usize>) -> Option<Answer> {
    let asked = Asked(url);
    let is = |pattern: &str| asked.is(pattern).is_some();
    let query_of = |name: &str| field(query, name);
    let sent: Value = serde_json::from_str(body).unwrap_or_default();
    let mut roblox = roblox();
    let fresh = if is("POST auth.roblox.com/v2/user/passwords/change|POST auth.roblox.com/v1/logoutfromallsessionsandreauthenticate") { roblox.new_cookie() } else { String::new() };
    let Roblox { people, purchased, .. } = &mut *roblox;
    let set_cookie = |cookie: &str| with(reply(json!({})), "Set-Cookie", &format!("{}={cookie}; domain=.roblox.com; path=/; secure; HttpOnly", http::COOKIE_NAME));

    // Requests that work without a login

    if is("GET clientsettingscdn.roblox.com/v2/client-version/WindowsPlayer") { return Some(reply(json!({ "clientVersionUpload": "version-pretend" }))) }
    if is("GET ip-api.com/json/.*") { return Some(reply(json!({ "city": "Frankfurt", "countryCode": "DE" }))) }

    if is("POST users.roblox.com/v1/usernames/users") {
        let wanted: Vec<_> = sent["usernames"].items().iter().map(|name| name.words().to_lowercase()).collect();
        let found: Vec<_> = people.iter().filter(|person| wanted.contains(&person.name.to_lowercase())).map(|person| json!({ "id": person.id, "name": person.name })).collect();
        return Some(reply(json!({ "data": found })));
    }

    if is("POST users.roblox.com/v1/users") {
        let found: Vec<_> = sent["userIds"].items().iter().filter_map(Json::whole).map(|id| { let name = people.iter().find(|person| person.id == id).map_or_else(|| format!("User{id}"), |person| person.name.clone()); json!({ "id": id, "name": name, "displayName": format!("{name} D") }) }).collect();
        return Some(reply(json!({ "data": found })));
    }

    if let Some(id) = asked.is(r"GET users.roblox.com/v1/users/(\d+)") { return Some(reply(json!({ "id": id, "created": (chrono::Utc::now() - chrono::Duration::days(100)).to_rfc3339() }))) }

    if is("POST presence.roblox.com/v1/presence/users") {
        let asks = me.map(|me| people[me].id);
        let nobody = Person::default();
        let found: Vec<_> = sent["userIds"].items().iter().filter_map(|id| people.iter().find(|person| Some(person.id) == id.whole())).map(|person| (person.id, if person.hides && asks != Some(person.id) { &nobody } else { person })).map(|(id, person)| json!({
            "userId": id, "userPresenceType": person.presence, "lastLocation": if person.presence == 2 { "Pretend Game" } else { "Website" },
            "placeId": (person.place > 0).then_some(person.place), "gameId": person.job,
        })).collect();
        return Some(reply(json!({ "userPresences": found })));
    }

    if let Some(id) = asked.is(r"GET economy.roblox.com/v2/assets/(\d+)/details") {
        if id == 404 { return Some(error(400, "Invalid asset")) }
        return Some(reply(json!({ "AssetId": id, "ProductId": id + 1, "Name": format!("Thing {id}"), "PriceInRobux": 25, "IsForSale": true, "Creator": { "Id": 7, "Name": "Maker" } })));
    }

    if is(r"GET avatar.roblox.com/v2/avatar/users/(\d+)/outfits") {
        let first = query_of("paginationToken").is_empty();
        return Some(reply(if first { json!({ "data": [{ "id": 11, "name": "First" }, { "id": 12, "name": "Second" }], "paginationToken": "more" }) } else { json!({ "data": [{ "id": 13, "name": "Third" }], "paginationToken": "" }) }));
    }
    if is(r"GET avatar.roblox.com/v3/outfits/(\d+)/details") { return Some(reply(json!({ "id": 11, "name": "First", "assets": [{ "id": 5 }, { "id": 901 }], "bodyColor3s": { "headColor3": "FFFFFF" }, "scale": { "height": 1.0 }, "playerAvatarType": "R15" }))) }
    if is(r"GET avatar.roblox.com/v2/avatar/users/(\d+)/avatar") { return Some(reply(json!({ "playerAvatarType": "R15", "assets": [{ "id": 5 }] }))) }

    if let Some(id) = asked.is(r"GET apis.roblox.com/universes/v1/places/(\d+)/universe") { return Some(reply(json!({ "universeId": (id != 404).then_some(if id / 10 == 88_000 { 88_000 } else { id + 1000 }) }))) }
    if is(r"GET develop.roblox.com/v1/universes/(\d+)/places") { return Some(reply(json!({ "data": [{ "id": 1818, "name": "Main" }, { "id": 1819, "name": "Other" }], "nextPageCursor": null }))) }
    if is("GET games.roblox.com/v1/games") { return Some(reply(json!({ "data": [{ "rootPlaceId": query_of("universeIds").parse::<i64>().unwrap_or(0) - 1000 }] }))) }

    if is("GET apis.roblox.com/search-api/omni-search") {
        return Some(reply(json!({ "nextPageToken": "next", "searchResults": [{ "contents": [{ "rootPlaceId": 1818, "universeId": 2818, "name": "Found", "creatorName": "Maker", "playerCount": 5, "totalUpVotes": 90, "totalDownVotes": 10 }] }] })));
    }

    if is("GET www.roblox.com/games/404") { return Some(error(404, "Not found")) }
    if let Some(place) = asked.is(r"GET www.roblox.com/games/(\d+)") { return Some(with(raw(302, String::new()), "Location", &format!("/games/{place}/Pretend-Game?{query}"))) }

    // Codes that start with OFF belong to servers that were turned off.
    if let Some(place) = asked.is(r"GET www.roblox.com/games/(\d+)/Pretend-Game") {
        let link = query_of("privateServerLinkCode");
        let works = me.is_some() && !link.starts_with("OFF");
        let user = me.map(|me| format!("<meta name=\"user-data\" data-userid=\"{}\" data-name=\"{}\">", people[me].id, people[me].name)).unwrap_or_default();
        let script = if works { format!("<script>Roblox.GameLauncher.joinPrivateGame({place}, '{ACCESS}', '{link}')</script>") } else { String::new() };
        return Some(raw(200, format!("{user}<div data-private-server-link-code=\"{}\"></div>{script}", if works { &link } else { "" })));
    }

    if is(r"GET games.roblox.com/v1/games/(\d+)/servers/Public") {
        let page: usize = query_of("cursor").parse().unwrap_or(0);
        let servers: Vec<_> = (0..20).map(|index| json!({ "id": server(page * 20 + index), "maxPlayers": 10, "playing": 1 + index % 10, "playerTokens": [format!("TOKEN{}", page * 20 + index)], "fps": 59.9, "ping": 80 + index })).collect();
        return Some(reply(json!({ "data": servers, "nextPageCursor": (page < 2).then(|| (page + 1).to_string()) })));
    }

    if is("POST thumbnails.roblox.com/v1/batch") {
        let found: Vec<_> = sent.items().iter().map(|item| json!({ "requestId": item["requestId"], "imageUrl": if item["token"] == "TOKEN33" { "https://tr.rbxcdn.com/wanted" } else { "https://tr.rbxcdn.com/other" } })).collect();
        return Some(reply(json!({ "data": found })));
    }

    if is("GET thumbnails.roblox.com/v1/users/avatar-headshot") {
        let small = query_of("size") == "48x48"; // used to compare players
        let found: Vec<_> = query_of("userIds").split(',').filter_map(|id| id.parse::<i64>().ok()).map(|id| json!({ "targetId": id, "state": "Completed", "imageUrl": if small { "https://tr.rbxcdn.com/wanted".into() } else { format!("https://tr.rbxcdn.com/face{id}") } })).collect();
        return Some(reply(json!({ "data": found })));
    }
    if is("GET thumbnails.roblox.com/v1/places/gameicons") {
        let found: Vec<_> = query_of("placeIds").split(',').filter_map(|id| id.parse::<i64>().ok()).map(|id| json!({ "targetId": id, "state": "Completed", "imageUrl": format!("https://tr.rbxcdn.com/game{id}") })).collect();
        return Some(reply(json!({ "data": found })));
    }
    if is("GET thumbnails.roblox.com/.*") { return Some(reply(json!({ "data": [] }))) }

    if is("GET users.roblox.com/v1/users/authenticated") && me.is_none() { return Some(error(401, "User is not authenticated")) }

    // Requests of a signed in user

    let me = &mut people[me?];

    if is("GET users.roblox.com/v1/users/authenticated") { return Some(reply(json!({ "id": me.id, "name": me.name, "displayName": me.display.as_ref().unwrap_or(&me.name) }))) }
    if is("POST auth.roblox.com/v1/authentication-ticket/") { return Some(with(reply(json!({})), "rbx-authentication-ticket", &format!("TICKET{}", me.id))) }
    if is("GET auth.roblox.com/v1/account/pin") { return Some(reply(json!({ "isEnabled": me.pin.is_some(), "unlockedUntil": me.unlocked.then_some(300.0) }))) }

    if is("POST auth.roblox.com/v1/account/pin/unlock") {
        if me.pin != Some(field(body, "pin")) { return Some(error(400, "Incorrect PIN")) }
        me.unlocked = true;
        return Some(reply(json!({ "unlockedUntil": 300.0 })));
    }

    if is("POST auth.roblox.com/v2/user/passwords/change") {
        if field(body, "currentPassword") != me.password { return Some(error(400, "Incorrect password")) }
        me.password = field(body, "newPassword");
        me.cookie = fresh.clone();
        return Some(set_cookie(&fresh));
    }

    if is("POST auth.roblox.com/v1/logoutfromallsessionsandreauthenticate") { me.cookie = fresh.clone(); return Some(set_cookie(&fresh)) }
    if is("GET accountsettings.roblox.com/v1/email") { return Some(reply(json!({ "emailAddress": "t***@example.com", "verified": true }))) }
    if is("POST accountsettings.roblox.com/v1/email") { return Some(if field(body, "password") == me.password { reply(json!({})) } else { error(400, "Incorrect password") }) }
    if is(r"PATCH users.roblox.com/v1/users/(\d+)/display-names") { me.display = sent["newDisplayName"].text(); return Some(reply(json!({}))) }

    if is("GET apis.roblox.com/user-settings-api/v1/user-settings/settings-and-options") {
        let options: Vec<_> = ["All", "FriendsAndFollowers", "Friends", "NoOne"].iter().map(|option| json!({ "option": { "optionValue": option } })).collect();
        let setting = json!({ "currentValue": me.privacy, "options": options });
        return Some(reply(json!({ "whoCanJoinMeInExperiences": setting, "privateServerPrivacy": setting })));
    }

    if is("POST apis.roblox.com/user-settings-api/v1/user-settings") { me.privacy = sent.as_object()?.values().next()?.words(); return Some(reply(json!({}))) }
    if is("POST apis.roblox.com/auth-token-service/v1/login/enterCode") { return Some(if sent["code"] == "ABC123" { reply(json!({ "deviceInfo": "Pretend PC", "location": "Nowhere" })) } else { error(400, "This code is not valid") }) }
    if is("POST apis.roblox.com/auth-token-service/v1/login/validateCode") { return Some(reply(json!({}))) }

    if is(r"GET friends.roblox.com/v1/users/(\d+)/friends") { return Some(reply(json!({ "data": me.friends.iter().map(|id| json!({ "id": id, "name": "", "displayName": "" })).collect::<Vec<_>>() }))) }
    if is("GET friends.roblox.com/v1/user/friend-requests/count") { return Some(reply(json!({ "count": me.wanted.len() }))) }
    if is("GET friends.roblox.com/v1/my/friends/requests") { return Some(reply(json!({ "nextPageCursor": null, "data": me.wanted.iter().map(|id| json!({ "id": id, "name": "", "displayName": "", "friendRequest": { "sentAt": "2026-12-20T10:00:00.123Z" } })).collect::<Vec<_>>() }))) }
    if let Some(user) = asked.is(r"POST friends.roblox.com/v1/users/(\d+)/accept-friend-request") {
        if !me.wanted.contains(&user) { return Some(error(400, "The friend request does not exist")) }
        me.wanted.retain(|id| *id != user);
        me.friends.push(user);
        return Some(reply(json!({})));
    }
    if let Some(user) = asked.is(r"POST friends.roblox.com/v1/users/(\d+)/decline-friend-request") { me.wanted.retain(|id| *id != user); return Some(reply(json!({}))) }
    if is("POST friends.roblox.com/v1/user/friend-requests/decline-all") { me.wanted.clear(); return Some(reply(json!({}))) }
    if let Some(user) = asked.is(r"POST friends.roblox.com/v1/users/(\d+)/unfriend") { me.friends.retain(|id| *id != user); return Some(reply(json!({}))) }

    // Everyone owns item 1, and one with the own number. The second page has the rest.
    if is(r"GET inventory.roblox.com/v2/users/(\d+)/inventory") {
        let first = query_of("cursor").is_empty();
        let item = |id: i64| json!({ "assetId": id, "name": format!("Item {id}"), "assetType": "Hat" });
        return Some(reply(if first { json!({ "data": [item(1), item(me.id)], "nextPageCursor": "more" }) } else { json!({ "data": [item(2)], "nextPageCursor": null }) }));
    }
    if is(r"GET inventory.roblox.com/v1/users/(\d+)/assets/collectibles") { return Some(reply(json!({ "nextPageCursor": null, "data": [{ "assetId": 50, "name": "Crown", "recentAveragePrice": 900, "serialNumber": 7 }, { "assetId": 50, "name": "Crown", "recentAveragePrice": 900, "serialNumber": 8 }] }))) }
    if is(r"GET apis.roblox.com/game-passes/v1/users/(\d+)/game-passes") { return Some(reply(json!({ "gamePasses": [{ "gamePassId": 77, "iconAssetId": 78, "name": "VIP", "price": 100 }] }))) }

    if let Some(user) = asked.is(r"POST friends.roblox.com/v1/users/(\d+)/request-friendship") { return Some(if user == me.id { error(400, "You can't add yourself") } else { reply(json!({ "success": true })) }) }
    if is("GET apis.roblox.com/user-blocking-api/v1/users/get-blocked-users") { return Some(reply(json!({ "data": { "blockedUserIds": me.blocked, "cursor": null } }))) }
    if let Some(user) = asked.is(r"POST apis.roblox.com/user-blocking-api/v1/users/(\d+)/block-user") { me.blocked.insert(user); return Some(reply(json!({}))) }
    if let Some(user) = asked.is(r"POST apis.roblox.com/user-blocking-api/v1/users/(\d+)/unblock-user") { me.blocked.remove(&user); return Some(reply(json!({}))) }

    if is(r"GET economy.roblox.com/v1/users/(\d+)/currency") { return Some(reply(json!({ "robux": me.robux }))) }
    if is(r"GET premiumfeatures.roblox.com/v1/users/(\d+)/validate-membership") { return Some(reply(json!(false))) }

    if let Some(product) = asked.is(r"POST economy.roblox.com/v1/purchases/products/(\d+)") {
        let price = sent["expectedPrice"].whole()?;
        if price > me.robux { return Some(reply(json!({ "purchased": false, "errorMsg": "Not enough Robux" }))) }
        me.robux -= price;
        *purchased = Some(product.to_string());
        return Some(reply(json!({ "purchased": true })));
    }

    if is("POST avatar.roblox.com/v1/avatar/.*|POST avatar.roblox.com/v2/avatar/set-body-colors") { return Some(reply(json!({ "success": true }))) }
    if is("POST avatar.roblox.com/v2/avatar/set-wearing-assets") {
        let missing: Vec<_> = sent["assets"].items().iter().filter_map(|asset| asset["id"].whole()).filter(|id| *id >= 900).collect();
        return Some(reply(json!({ "invalidAssets": [], "invalidAssetIds": missing, "success": true })));
    }

    if is("POST apis.roblox.com/sharelinks/v1/resolve-link") {
        let server = match sent["linkId"].as_str()? {
            "old" => Value::Null,
            "wrong" => json!({ "status": "Invalid" }),
            "ended" => json!({ "status": "Expired", "universeId": 2818, "linkCode": "OFF2" }),
            "universe" => json!({ "status": "Valid", "universeId": 2820, "linkCode": "LINK20" }),
            _ => json!({ "status": "Valid", "placeId": 1818, "linkCode": "LINK77" }),
        };
        return Some(reply(json!({ "privateServerInviteData": server })));
    }

    if is(r"GET games.roblox.com/v1/games/(\d+)/private-servers") {
        return Some(reply(json!({ "data": [{ "vipServerId": 5, "name": "Mine", "maxPlayers": 10, "playing": 0, "accessCode": ACCESS, "owner": { "id": me.id, "name": me.name } }], "nextPageCursor": null })));
    }

    if is("POST gamejoin.roblox.com/v1/join-game") { return Some(reply(json!({ "status": 2 }))) }
    if is("POST gamejoin.roblox.com/v1/join-game-instance") {
        return Some(reply(if sent["gameId"] == server(3) { json!({ "status": 22, "message": "Full" }) } else { json!({ "status": 2, "joinScript": { "MachineAddress": "10.0.0.1", "ServerPort": 5000, "UdmuxEndpoints": [{ "Address": "127.0.0.1", "Port": 5000 }] } }) }));
    }

    None
}

/// A small picture with colours that depend on its address.
fn picture(address: &str) -> Vec<u8> {
    let seed = address.bytes().fold(7u32, |seed, byte| seed.wrapping_mul(31).wrapping_add(byte as u32));
    let color = |shift: u32| 90 + (seed >> shift) as u8 % 150;
    let image = image::RgbImage::from_fn(96, 96, |x, y| {
        let head = (x as i32 - 48).pow(2) + (y as i32 - 42).pow(2) < 24 * 24 || y > 72;
        image::Rgb(if head { [color(0), color(8), color(16)] } else { [color(16) / 3, color(0) / 3, color(8) / 3] })
    });

    let mut bytes = std::io::Cursor::new(vec![]);
    let _ = image.write_to(&mut bytes, image::ImageFormat::Png);
    bytes.into_inner()
}

// The stand-in for the player

const PRETEND: &str = "PretendRoblox";
/// Every run has its own name, so several can run at once.
pub fn player() -> String { format!("{PRETEND}{}", std::process::id()) }
fn own_name() -> String { std::env::current_exe().map(|exe| paths::file_name(&exe)).unwrap_or_default() }

static COPYING: Mutex<()> = Mutex::new(());
static FOLDER: Mutex<Option<PathBuf>> = Mutex::new(None);
/// What was started, as one line each.
pub static STARTED: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// How the next ones behave: milliseconds until the window goes away while the program stays.
pub static LEAVE: Mutex<Option<u32>> = Mutex::new(None);
/// The next stand-ins start in full screen.
pub static FULL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The next stand-ins read the frame rate when they start, and write their settings back like Roblox.
pub static RATES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The frame rate a stand-in started with, next to the program.
fn rate_of(id: u32) -> PathBuf { std::env::current_exe().unwrap_or_default().with_file_name(format!("rate-{id}.txt")) }

pub fn folder() -> PathBuf { lock(&FOLDER).clone().unwrap_or_default() }

/// From here on every request, every start and every name is a pretend one. Everything is kept in this folder.
pub fn install(folder: &Path, hidden: bool) -> Out {
    *lock(&FOLDER) = Some(folder.into());
    let player = player();

    http::answer_with(handle);
    http::download_with(|_| None);
    players::use_names(players::Names { player: player.clone(), helper: format!("{player}Helper"), left_after: 10.0 });
    multi_roblox::use_names(&format!("{player}_singletonMutex"), &format!("{player}Manager"));
    program::use_lock(&format!("{player}_app"));
    client_settings::register_with(Vec::new);

    // Roblox logs and versions come from this folder, never from the real Roblox.
    let data = folder.join("Roblox");
    paths::choose_roblox(&data);
    std::fs::create_dir_all(data.join("logs"))?;
    std::fs::create_dir_all(data.join("Versions").join("version-test"))?;
    std::fs::write(data.join("Versions").join("version-test").join("RobloxPlayerBeta.exe"), "")?;

    shell::start_with(move |program: &Program| {
        lock(&STARTED).push(format!("{} {}", program.file, program.arguments).trim().to_string());
        let argument = if program.file.starts_with("roblox-player:") { program.file.clone() } else { program.arguments.replace('"', "") };
        if program.file.starts_with("roblox-player:") || program.file.ends_with("RobloxPlayerBeta.exe") { start(&self::player(), &format!("\"{argument}\"{}", if hidden { " --hidden" } else { "" }), false)?; }
        Ok(())
    });

    Ok(())
}

/// Starts a stand-in under any name: with a window, or in the tray. It can take the lock like the real one.
pub fn start(name: &str, arguments: &str, holds_lock: bool) -> std::io::Result<Child> { start_in(&folder(), name, arguments, holds_lock) }

pub fn start_in(folder: &Path, name: &str, arguments: &str, holds_lock: bool) -> std::io::Result<Child> {
    let program = folder.join(format!("{name}.exe"));
    { let _one = lock(&COPYING); if !program.exists() { std::fs::copy(std::env::current_exe()?, &program)?; } } // a link would show up under the name of the original

    const NO_CONSOLE: u32 = 0x0800_0000;
    let mut command = Command::new(program);
    command.raw_arg(arguments).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(NO_CONSOLE).env("PRETEND_ROBLOX", "1");
    if holds_lock { command.env("PRETEND_LOCK", format!("{}_singletonMutex", player())); }
    if FULL.load(std::sync::atomic::Ordering::Relaxed) { command.env("PRETEND_FULL", "1"); }
    if RATES.load(std::sync::atomic::Ordering::Relaxed) && let Some(file) = client_settings::roblox_settings() { command.env("PRETEND_RATES", file); }
    if let Some(leave) = *lock(&LEAVE) { command.env("PRETEND_LEAVE", leave.to_string()); }
    command.spawn()
}

/// True when this program was started as the stand-in. It has played its part then and should end.
pub fn played() -> bool {
    if std::env::var("PRETEND_ROBLOX").is_err() || !own_name().starts_with(PRETEND) { return false }
    play();
    true
}

/// The file with the keys a stand-in got, next to the program.
pub fn keys_of(id: u32) -> PathBuf { std::env::current_exe().unwrap_or_default().with_file_name(format!("keys-{id}.txt")) }

/// Plays nothing, which is enough to show up in the volume mixer.
fn silence() -> windows::core::Result<windows::Win32::Media::Audio::IAudioClient> {
    use windows::Win32::Media::Audio::*;
    use windows::Win32::System::Com::*;
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let client: IAudioClient = devices.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)?;
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 10_000_000, 0, client.GetMixFormat()?, None)?;
        client.Start()?;
        Ok(client)
    }
}

/// A small window that stands in for a game.
/// Makes the pretend window hang for so many milliseconds.
pub const FREEZE: u32 = 0x8000 + 7;

/// How many requests of accounts are being answered right now, and the most there ever were.
pub static BUSY: Mutex<(usize, usize)> = Mutex::new((0, 0));

fn play() {
    if let Ok(file) = std::env::var("PRETEND_RATES") {
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(500));
            let Ok(read) = std::fs::read_to_string(&file) else { return };
            let rate = regex!(r#"FramerateCap">(-?\d+)<"#).captures(&read).map(|found| found[1].to_string()).unwrap_or_default();
            let _ = std::fs::write(rate_of(std::process::id()), rate);
            std::thread::sleep(std::time::Duration::from_millis(500));
            let whole = format!("{file}.{}", std::process::id());
            let _ = std::fs::write(&whole, read).and_then(|()| std::fs::rename(&whole, &file));
        });
    }

    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::Graphics::Gdi::CreateSolidBrush;
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::{HSTRING, w};

    const HIDE: usize = 2;

    extern "system" fn message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe {
            if message == FREEZE { std::thread::sleep(std::time::Duration::from_millis(w.0 as u64)); return LRESULT(0) }
            if message == WM_TIMER && w.0 == HIDE { let _ = ShowWindow(window, SW_HIDE); }
            // Roblox does not want to be smaller either.
            if message == WM_GETMINMAXINFO { (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize = windows::Win32::Foundation::POINT { x: 816, y: 638 }; return LRESULT(0) }
            // Writes down which keys arrive, for the checks of Anti-AFK.
            if message == WM_KEYDOWN || message == WM_KEYUP {
                use std::io::Write;
                if let Ok(mut file) = std::fs::File::options().create(true).append(true).open(keys_of(std::process::id())) { let _ = writeln!(file, "{}{}", if message == WM_KEYDOWN { '+' } else { '-' }, w.0); }
            }
            if message == WM_DESTROY { PostQuitMessage(0); return LRESULT(0) }
            DefWindowProcW(window, message, w, l)
        }
    }

    let arguments: Vec<_> = std::env::args().collect();
    let has = |name: &str| arguments.iter().any(|argument| argument == name);

    unsafe {
        // Takes the lock like the real one, when a check asks for it.
        let _held = std::env::var("PRETEND_LOCK").map(|name| CreateMutexW(None, true, &HSTRING::from(name)));
        let mut minutes = 10 * 60 * 1000;
        if std::env::var("PRETEND_WORK").is_ok() { std::thread::spawn(|| { let start = std::time::Instant::now(); while start.elapsed().as_secs() < 30 { std::hint::spin_loop() } }); }
        let _sound = std::env::var("PRETEND_SOUND").ok().and_then(|_| silence().ok());

        // Loads for a while with only an empty helper window.
        if let Some(late) = std::env::var("PRETEND_LATE").ok().and_then(|late| late.parse().ok()) {
            let helper = CreateWindowExW(WINDOW_EX_STYLE(0), w!("Static"), w!(""), WS_POPUP | WS_VISIBLE, 0, 0, 0, 0, None, None, None, None);
            std::thread::sleep(std::time::Duration::from_millis(late));
            if let Ok(helper) = helper { let _ = DestroyWindow(helper); }
        }

        if has("--launch-to-tray") { minutes = 100 * 1000 } else {
            let class = WNDCLASSW { lpfnWndProc: Some(message), lpszClassName: w!("PretendRoblox"), hbrBackground: CreateSolidBrush(COLORREF(0x5A3C28)), ..Default::default() };
            RegisterClassW(&class);
            let place = if has("--hidden") { -3000 } else { CW_USEDEFAULT };
            let Ok(window) = CreateWindowExW(WINDOW_EX_STYLE(0), class.lpszClassName, w!("Roblox"), WS_OVERLAPPEDWINDOW, place, place, 316, 199, None, None, None, None) else { return };
            let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
            // Full screen is a window without a frame.
            if std::env::var("PRETEND_FULL").is_ok() {
                SetWindowLongW(window, GWL_STYLE, (WS_POPUP | WS_VISIBLE | WS_CLIPSIBLINGS).0 as i32);
                let _ = SetWindowPos(window, None, 0, 0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN), SWP_FRAMECHANGED | SWP_NOACTIVATE);
            }

            // Sometimes Roblox stays behind after its window is closed.
            if let Some(leave) = std::env::var("PRETEND_LEAVE").ok().and_then(|leave| leave.parse().ok()) { SetTimer(Some(window), HIDE, leave, None); minutes = 100 * 1000 }
        }

        let end = SetTimer(None, 0, minutes, None); // Windows picks the number of a timer without a window
        let mut next = MSG::default();
        while GetMessageW(&mut next, None, 0, 0).as_bool() {
            if next.message == WM_TIMER && next.hwnd.is_invalid() && next.wParam.0 == end { return }
            let _ = TranslateMessage(&next);
            DispatchMessageW(&next);
        }
    }
}

// Made-up accounts

const PEOPLE: [(&str, &str, &str, &str, i64); 8] = [
    ("PretendMain", "Main", "1 Mains", "Used for trading", 0),
    ("PretendSecond", "", "1 Mains", "", 1),
    ("PretendFarmA", "Farm A", "2 Farming", "Rolls at night", 0),
    ("PretendFarmB", "Farm B", "2 Farming", "", 2),
    ("PretendFarmC", "Farm C", "2 Farming", "", 5),
    ("PretendStorage", "Storage", "3 Storage", "Extra items", 34),
    ("PretendOld", "", "3 Storage", "", 25),
    ("PretendSignedOut", "", "Default", "Needs a new login", 60),
];

fn add_people() {
    let mut roblox = roblox();
    for (index, person) in PEOPLE.iter().enumerate() { roblox.add(9_000_000_001 + index as i64, person.0); }
    let people = &mut roblox.people;
    (people[0].presence, people[0].place, people[0].job) = (2, 1818, Some(server(7)));
    people[1].presence = 1;
    people[3].presence = 3;
}

fn saved_people() -> String {
    let roblox = roblox();

    let accounts: Vec<_> = PEOPLE.iter().zip(&roblox.people).enumerate().map(|(index, ((name, alias, group, description, days), person))| Account::new(person.id, Data {
        username: (*name).into(),
        token: if *name == "PretendSignedOut" { format!("{WARNING}{}", "A".repeat(600)) } else { person.cookie.clone() },
        alias: (*alias).into(),
        group: (*group).into(),
        description: (*description).into(),
        password: if index % 2 == 0 { "Password1".into() } else { String::new() },
        last_use: Moment::days_before_now(*days),
        last_refresh: Moment::now(),
        ..Default::default()
    }).to_json()).collect();

    Value::Array(accounts).to_string()
}

/// Gets everything ready to open the window with made-up accounts, and returns the data folder for `begin`.
/// With `real` it loads public game data from Roblox, never with a login. A cookie to add is in cookie.txt.
pub fn app(folder: &Path, real: bool, empty: bool) -> Out<PathBuf> {
    let data = folder.join("data");
    let first = !data.join("RAMSettings.ini").exists();
    std::fs::create_dir_all(&data)?;
    install(folder, false)?;
    roblox().real = real;
    add_people();

    // Never holds the cookie file of the real Roblox.
    std::fs::write(data.join("no773fix.txt"), "")?;

    if first && !empty {
        std::fs::write(data.join("AccountData.json"), cryptography::protect(&saved_people())?)?;
        std::fs::write(data.join("RAMSettings.ini"), "[General]\r\nAccountJoinDelay=2\r\nEnableMultiRbx=true\r\nCheckForUpdates=false\r\n")?;
    }

    std::fs::write(folder.join("cookie.txt"), &roblox().add(9_000_000_050, "PretendNew").cookie)?;
    Ok(data)
}
