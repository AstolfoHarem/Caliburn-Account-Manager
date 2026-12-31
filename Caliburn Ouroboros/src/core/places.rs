//! Game names and pictures, recent games, favorites, search and universes.
use super::destination::codes_in;
use super::http::{Ask, Reply};
use super::tools::{Json, cut_off, escape, lock, new_guid, new_id, now, pretty, same_text};
use super::{Fail, Out, log, paths, private_servers, problem, settings, ui};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Condvar, Mutex, PoisonError};

#[derive(Clone, Debug, Default)]
pub struct Place {
    pub place_id: i64,
    pub universe_id: i64,
    pub name: Option<String>,
    pub icon: Option<String>,
    pub creator: Option<String>,
    pub playing: i64,
    pub likes: Option<i64>,
    /// Private server link of a favorite.
    pub server: Option<String>,
    pub id: Option<String>,
    /// What the last check of a private server found: active, inactive or invalid. Empty when it was never checked.
    pub state: Option<String>,
    /// When that was, in milliseconds since 1970. For a recent game: when its name and picture were asked for.
    pub looked: i64,
    /// The link code behind a share link.
    pub code: Option<String>,
    /// The game of a private server, which has a name of its own.
    pub game: Option<String>,
    /// The name of an earlier favorite that is the same server.
    pub twin: Option<String>,
}

impl Place {
    pub fn view(&self) -> Value {
        json!({
            "placeId": self.place_id, "universeId": self.universe_id, "name": self.name, "icon": self.icon, "creator": self.creator, "playing": self.playing, "likes": self.likes,
            "server": self.server, "id": self.id, "state": self.state, "looked": self.looked, "code": self.code, "game": self.game, "twin": self.twin,
        })
    }

    fn has_id(&self, id: &str) -> bool { self.id.as_deref() == Some(id) }
}

fn views(places: &[Place]) -> Vec<Value> { places.iter().map(Place::view).collect() }

#[derive(Default)]
struct Lists { recent: Vec<Place>, favorites: Vec<Place> }

static LISTS: Mutex<Lists> = Mutex::new(Lists { recent: Vec::new(), favorites: Vec::new() });
static KNOWN: Mutex<Option<HashMap<i64, Place>>> = Mutex::new(None);
/// The places somebody is asking about right now.
static ASKING: Mutex<Vec<i64>> = Mutex::new(Vec::new());
static ANSWERED: Condvar = Condvar::new();
/// How long the saved name and picture of a recent game are good for.
const DAY: i64 = 24 * 60 * 60 * 1000;

// Files. Old ones keep the name inside "Details", new ones are flat; both can be read.

pub fn load() -> Out {
    let (recent, mut favorites) = (read(&paths::recent())?, read(&paths::favorites())?);
    for place in &mut favorites { place.id.get_or_insert_with(short_id); }
    find_twins(&mut favorites);
    *lock(&LISTS) = Lists { recent, favorites };
    Ok(())
}

fn short_id() -> String { new_id()[..12].into() }

fn read(file: &Path) -> Out<Vec<Place>> {
    if !file.exists() { return Ok(vec![]) }

    let saved: Vec<Value> = match serde_json::from_str(&paths::read_text(file)?) {
        Ok(saved) => saved,
        Err(error) => {
            std::fs::copy(file, paths::with(file, ".bak"))?;
            log::error(&format!("{} could not be read", paths::file_name(file)), &error.into());
            return Ok(vec![]);
        }
    };

    Ok(parse(&Value::Array(saved)))
}

fn parse(saved: &Value) -> Vec<Place> {
    saved.items().iter().filter(|item| item.is_object()).map(|item| {
        let details = &item["Details"];
        Place {
            place_id: item["placeId"].whole().or_else(|| item["PlaceID"].whole()).or_else(|| details["placeId"].whole()).unwrap_or(0),
            universe_id: item["universeId"].whole().or_else(|| details["universeId"].whole()).unwrap_or(0),
            name: item["name"].text().or_else(|| item["Name"].text()).or_else(|| details["name"].text()).or_else(|| Some("Unknown".into())),
            icon: item["icon"].text().or_else(|| item["ImageUrl"].text()),
            server: item["server"].text().or_else(|| item["PrivateServer"].text()).filter(|link| !link.is_empty()),
            id: item["id"].text(),
            state: item["state"].text(),
            looked: item["looked"].whole().unwrap_or(0),
            code: item["code"].text(),
            game: item["game"].text(),
            ..Default::default()
        }
    }).filter(|place| place.place_id > 0).collect()
}

/// Leaves out everything that is empty.
fn write(file: &Path, places: &[Place]) -> Out {
    let mut list = Value::Array(views(places));
    for place in list.as_array_mut().into_iter().flatten() { if let Some(place) = place.as_object_mut() { place.retain(|_, value| !value.is_null() && *value != json!(0)) } }
    paths::write_safely(file, pretty(&list).as_bytes())
}

pub fn import(folder: &Path) -> Out<usize> {
    put_in(read(&folder.join("FavoriteGames.json"))?, read(&folder.join("RecentGames.json"))?)
}

/// Favorites and recent games, the way they are saved.
pub fn saved() -> (Value, Value) { let lists = lock(&LISTS); (Value::Array(views(&lists.favorites)), Value::Array(views(&lists.recent))) }
/// Puts the games of a backup next to the ones that are here.
pub fn merge(favorites: &Value, recent: &Value) -> Out<usize> { put_in(parse(favorites), parse(recent)) }

fn put_in(favorites: Vec<Place>, recent: Vec<Place>) -> Out<usize> {
    let mut added = 0;

    {
        let mut lists = lock(&LISTS);

        for mut place in favorites {
            if lists.favorites.iter().any(|saved| saved.place_id == place.place_id && saved.server == place.server) { continue }
            place.id = Some(short_id());
            lists.favorites.push(place);
            added += 1;
        }

        for place in recent { if !lists.recent.iter().any(|saved| saved.place_id == place.place_id) { lists.recent.push(place) } }

        if added > 0 { find_twins(&mut lists.favorites); write(&paths::favorites(), &lists.favorites)? }
        write(&paths::recent(), &lists.recent)?;
    }

    push();
    Ok(added)
}

pub fn view() -> Value {
    let checking = private_servers::checking();
    let lists = lock(&LISTS);
    json!({ "recent": lists.recent.iter().rev().map(Place::view).collect::<Vec<_>>(), "favorites": views(&lists.favorites), "checking": checking })
}

pub fn push() { ui::push("places", view()) }

/// Changes a list, writes it down and tells the window.
fn change<T>(favorites: bool, work: impl FnOnce(&mut Vec<Place>) -> Out<T>) -> Out<T> {
    let result = {
        let mut lists = lock(&LISTS);
        let result = work(if favorites { &mut lists.favorites } else { &mut lists.recent })?;
        if favorites { find_twins(&mut lists.favorites); write(&paths::favorites(), &lists.favorites)? } else { write(&paths::recent(), &lists.recent)? }
        result
    };

    push();
    Ok(result)
}

// Recent games

pub fn recent_by_name(name: &str) -> Option<i64> {
    if name.is_empty() { return None }
    let lists = lock(&LISTS);
    lists.recent.iter().chain(&lists.favorites).rfind(|place| place.name.as_deref().is_some_and(|saved| same_text(saved, name))).map(|place| place.place_id)
}

pub fn remember(place_id: i64) -> Out {
    let Some(place) = get(place_id)? else { return Ok(()) };
    let limit = settings::number("General", "MaxRecentGames", 0.0, 100.0) as usize;

    change(false, |recent| {
        recent.retain(|saved| saved.place_id != place_id);
        recent.push(place);
        let extra = recent.len().saturating_sub(limit);
        recent.drain(..extra);
        Ok(())
    })
}

pub fn forget(place_id: i64) -> Out { change(false, |recent| { recent.retain(|place| place.place_id != place_id); Ok(()) }) }

// Favorites

pub fn add_favorite(place_id: i64, server: Option<&str>, name: Option<&str>, code: Option<&str>) -> Out<Place> {
    let Some(place) = get(place_id)? else { return problem("Roblox does not know this game") };
    let server = server.map(|server| server.trim().to_string()).and_then(cut_off);
    let game = place.name.clone().unwrap_or_default();
    let looked = if server.is_some() { 0 } else { place.looked };

    let favorite = Place {
        id: Some(short_id()),
        name: Some(name.and_then(|name| cut_off(name.trim().into())).unwrap_or_else(|| if server.is_none() { game.clone() } else { format!("{game} (VIP)") })),
        game: server.as_ref().map(|_| game),
        code: code.filter(|code| !code.is_empty()).map(str::to_string),
        server,
        looked,
        ..place
    };

    change(true, |favorites| {
        if let Some(twin) = favorites.iter().find(|saved| same(saved, &favorite)) {
            return problem(if favorite.server.is_none() { "This game is already a favorite".into() } else { format!("Already saved as {}", twin.name.clone().unwrap_or_default()) });
        }
        favorites.push(favorite.clone());
        Ok(())
    })?;

    if favorite.server.is_some() {
        let id = favorite.id.clone();
        ui::background("Private server check", move || private_servers::check(id.as_ref().map(std::slice::from_ref), true).map(|_| ()));
    }

    Ok(favorite)
}

pub fn rename_favorite(id: &str, name: &str) -> Out {
    if name.trim().is_empty() { return problem("Enter a name") }

    change(true, |favorites| {
        let Some(place) = favorites.iter_mut().find(|saved| saved.has_id(id)) else { return problem("This favorite is gone") };
        place.name = Some(name.trim().into());
        Ok(())
    })
}

pub fn remove_favorite(id: &str) -> Out { change(true, |favorites| { favorites.retain(|place| !place.has_id(id)); Ok(()) }) }

// Private servers

pub fn private_favorites() -> Vec<Place> { lock(&LISTS).favorites.iter().filter(|place| place.server.is_some()).cloned().collect() }

/// Everything that names the server of a favorite. A link can be written in more than one way.
fn keys(place: &Place) -> Vec<String> {
    let codes = codes_in(place.server.as_deref().unwrap_or_default());
    let code = place.code.clone().unwrap_or_default();
    [("share", codes.share), ("link", codes.link), ("access", codes.access), ("link", code)].into_iter().filter(|key| !key.1.is_empty()).map(|(kind, code)| format!("{kind} {code}").to_uppercase()).collect()
}

fn same(one: &Place, other: &Place) -> bool {
    if one.server == other.server && one.place_id == other.place_id { return true }
    if one.server.is_none() || other.server.is_none() { return false }
    let others = keys(other);
    keys(one).iter().any(|key| others.contains(key))
}

fn find_twins(favorites: &mut [Place]) {
    for index in 0..favorites.len() { favorites[index].twin = favorites[..index].iter().find(|earlier| same(earlier, &favorites[index])).and_then(|earlier| earlier.name.clone()) }
}

/// Keeps what a check found out about a private server.
pub fn found(id: &str, state: &str, code: Option<String>) -> Out {
    let place_id = private_favorites().iter().find(|place| place.has_id(id)).map_or(0, |place| place.place_id);
    let game = get(place_id)?;
    let mut lists = lock(&LISTS);

    let Some(place) = lists.favorites.iter_mut().find(|saved| saved.has_id(id)) else { return Ok(()) };
    place.state = Some(state.into());
    place.looked = now();
    if let Some(code) = code.filter(|code| !code.is_empty()) { place.code = Some(code) }
    if let Some(game) = game { place.game = game.name; place.icon = game.icon.or(place.icon.take()) }

    find_twins(&mut lists.favorites);
    write(&paths::favorites(), &lists.favorites)
}

// Details

fn universe_details(universe: i64) -> Out<Value> { Ok(Ask::get(format!("https://games.roblox.com/v1/games?universeIds={universe}")).send()?.json()["data"][0].take()) }

/// The first place of a universe, or 0.
pub fn root(universe: i64) -> Out<i64> { Ok(universe_details(universe)?["rootPlaceId"].whole().unwrap_or(0)) }

pub fn universe(place_id: i64) -> Out<i64> {
    let reply = Ask::get(format!("https://apis.roblox.com/universes/v1/places/{place_id}/universe")).send()?;
    if reply.offline() { return problem(reply.reason()) }
    Ok(reply.json()["universeId"].whole().unwrap_or(0))
}

/// What is known about a place without asking Roblox.
pub fn known(place_id: i64) -> Option<Place> {
    if let Some(place) = lock(&KNOWN).as_ref().and_then(|known| known.get(&place_id)) { return Some(place.clone()) }
    let lists = lock(&LISTS);
    lists.recent.iter().chain(&lists.favorites).find(|place| place.place_id == place_id && place.universe_id > 0 && place.server.is_none()).cloned()
}

/// A recent game, when its name and picture were asked for in the last 24 hours.
fn fresh(place_id: i64) -> Option<Place> {
    let lists = lock(&LISTS);
    let good = |place: &&Place| place.place_id == place_id && place.universe_id > 0 && (0..DAY).contains(&(now() - place.looked)) && (place.icon.is_some() || settings::on("General", "DisableImages"));
    let Place { universe_id, name, icon, looked, .. } = lists.recent.iter().find(good)?.clone();
    Some(Place { place_id, universe_id, name, icon, looked, ..Default::default() })
}

/// Lets one ask about a place. The others wait and find its answer.
struct Turn(i64);

impl Turn {
    fn wait(place_id: i64) -> Turn {
        let mut asking = lock(&ASKING);
        while asking.contains(&place_id) { asking = ANSWERED.wait(asking).unwrap_or_else(PoisonError::into_inner) }
        asking.push(place_id);
        Turn(place_id)
    }
}

impl Drop for Turn { fn drop(&mut self) { lock(&ASKING).retain(|place| *place != self.0); ANSWERED.notify_all() } }

/// Name, icon and universe of a place. Nothing when Roblox does not know it.
pub fn get(place_id: i64) -> Out<Option<Place>> {
    if place_id <= 0 { return Ok(None) }
    let _turn = Turn::wait(place_id);
    if let Some(known) = lock(&KNOWN).as_ref().and_then(|known| known.get(&place_id)) { return Ok(Some(known.clone())) }

    let place = match fresh(place_id) { None => ask(place_id)?, place => place };
    if let Some(place) = &place { lock(&KNOWN).get_or_insert_default().insert(place_id, place.clone()); }
    Ok(place)
}

fn ask(place_id: i64) -> Out<Option<Place>> {
    let failed = |_| Fail::Error("A request stopped".into());
    let (asset, universe, mut icons) = std::thread::scope(|threads| -> Out<_> {
        let universe = threads.spawn(|| universe(place_id));
        let icons = threads.spawn(|| icons(&[place_id]));
        let asset = Ask::get(format!("https://economy.roblox.com/v2/assets/{place_id}/details")).send();
        let (universe, icons) = (universe.join().map_err(failed)?, icons.join().map_err(failed)?);
        Ok((asset?, universe?, icons?))
    })?;

    let mut name = asset.json()["Name"].words();
    if name.is_empty() && universe > 0 { name = universe_details(universe)?["name"].words() }
    if name.is_empty() { return Ok(None) }

    Ok(Some(Place { place_id, universe_id: universe, name: Some(name), icon: icons.remove(&place_id), looked: now(), ..Default::default() }))
}

pub fn icons(places: &[i64]) -> Out<HashMap<i64, String>> {
    let mut icons = HashMap::new();
    if settings::on("General", "DisableImages") { return Ok(icons) }

    let mut seen = HashSet::new();
    let wanted: Vec<_> = places.iter().copied().filter(|place| *place > 0 && seen.insert(*place)).collect();

    for part in wanted.chunks(50) {
        thumbnails(&Ask::get(format!("https://thumbnails.roblox.com/v1/places/gameicons?placeIds={}&returnPolicy=PlaceHolder&size=150x150&format=Png&isCircular=false", joined(part))).send()?, &mut icons);
    }

    Ok(icons)
}

pub fn joined(numbers: &[i64]) -> String { numbers.iter().map(i64::to_string).collect::<Vec<_>>().join(",") }

pub fn thumbnails(reply: &Reply, into: &mut HashMap<i64, String>) {
    for item in reply.json()["data"].items() {
        if let (Some(id), Some(url)) = (item["targetId"].whole(), item["imageUrl"].text()) && !url.is_empty() { into.insert(id, url); }
    }
}

fn add_icons(places: &mut [Place]) -> Out {
    let mut icons = icons(&places.iter().map(|place| place.place_id).collect::<Vec<_>>())?;
    for place in places { if let Some(icon) = icons.remove(&place.place_id) { place.icon = Some(icon) } }
    Ok(())
}

// Search

/// Finds games. Without a term it shows what is popular.
pub fn search(term: &str, page: &str) -> Out<Value> {
    let term = term.trim();
    let mut next = String::new();

    let url = if term.is_empty() { format!("https://apis.roblox.com/explore-api/v1/get-sorts?sessionId={}", new_guid()) }
        else { format!("https://apis.roblox.com/search-api/omni-search?searchQuery={}&pageToken={}&sessionId={}&pageType=all", escape(term), escape(page), new_guid()) };
    let reply = Ask::get(url).send()?;
    if !reply.ok() { return problem(reply.reason()) }

    let answer = reply.json();
    let (groups, games) = if term.is_empty() { ("sorts", "games") } else { ("searchResults", "contents") };
    let mut found: Vec<_> = answer[groups].items().iter().flat_map(|group| group[games].items()).map(read_game).filter(|place| place.place_id > 0).collect();

    if term.is_empty() { found.sort_by_key(|place| std::cmp::Reverse(place.playing)) } else { next = answer["nextPageToken"].words() }

    let mut seen = HashSet::new();
    found.retain(|place| seen.insert(place.place_id));
    found.truncate(120);
    add_icons(&mut found)?;

    Ok(json!({ "games": views(&found), "next": cut_off(next) }))
}

fn read_game(game: &Value) -> Place {
    let (up, down) = (game["totalUpVotes"].real().unwrap_or(0.0), game["totalDownVotes"].real().unwrap_or(0.0));

    Place {
        place_id: game["rootPlaceId"].whole().unwrap_or(0),
        universe_id: game["universeId"].whole().unwrap_or(0),
        name: game["name"].text(),
        creator: game["creatorName"].text(),
        playing: game["playerCount"].whole().unwrap_or(0),
        likes: (up + down > 0.0).then(|| (up / (up + down) * 100.0).round_ties_even() as i64),
        ..Default::default()
    }
}

/// Every place that belongs to a universe.
pub fn in_universe(universe: i64) -> Out<Vec<Place>> {
    let mut places = vec![];
    let mut cursor = String::new();

    loop {
        let reply = Ask::get(format!("https://develop.roblox.com/v1/universes/{universe}/places?isUniverseCreation=false&sortOrder=Asc&limit=100&cursor={}", escape(&cursor))).send()?;
        if !reply.ok() { if places.is_empty() { return problem(reply.reason()) } else { break } }

        let page = reply.json();
        places.extend(page["data"].items().iter().filter_map(|place| Some(Place { place_id: place["id"].whole()?, universe_id: universe, name: place["name"].text(), ..Default::default() })));

        cursor = page["nextPageCursor"].words();
        if cursor.is_empty() || places.len() >= 500 { break }
    }

    add_icons(&mut places)?;
    Ok(places)
}

/// The game's name without tags, for short labels.
pub fn short(name: &str) -> String {
    let text = regex!(r"\s?\[[^\]]*\]\s?|\s?\([^)]*\)\s?").replace_all(name, " ").trim().to_string();
    if text.is_empty() { name.into() } else { text }
}
