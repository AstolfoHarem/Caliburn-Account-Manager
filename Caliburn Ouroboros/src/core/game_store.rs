//! What each account owns in each game. Kept apart from the logins, so it can be copied or shared safely.
use super::tools::{Json, Later, lock, new_id, pretty};
use super::{Out, accounts, log, paths, pictures, playtime, problem, ui};
use serde_json::{Map, Value, json};
use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const PHOTOS_PER_SLOT: usize = 6;
const PHOTO_LIMIT: usize = 5 * 1024 * 1024;

/// The games of each account, always in the shape `game` gives them.
static GAMES: Mutex<Option<Map<String, Value>>> = Mutex::new(None);
static SAVING: Mutex<()> = Mutex::new(());
static SAVE: Later = Later::new(save);
static UNREADABLE: AtomicBool = AtomicBool::new(false);
/// Pictures of removed accounts. They stay until the app is closed, because a removal can be undone.
static KEPT: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn file() -> std::path::PathBuf { paths::games().join("games.json") }

pub fn load() -> Out {
    std::fs::create_dir_all(paths::photos())?;
    let file = file();
    if !file.exists() { return Ok(()) }

    match serde_json::from_str::<Option<Map<String, Value>>>(&paths::read_text(&file)?) {
        Ok(saved) => *lock(&GAMES) = Some(saved.unwrap_or_default().into_iter().map(|(account, games)| (account, games.items().iter().map(game).collect())).collect()),
        Err(error) => {
            std::fs::copy(&file, paths::with(&file, ".bak"))?;
            UNREADABLE.store(true, Ordering::Relaxed);
            log::error("Game storage could not be read", &error.into());
        }
    }

    Ok(())
}

fn game(game: &Value) -> Value {
    let slot = |slot: &Value| json!({ "id": slot["id"].text(), "name": slot["name"].text(), "note": slot["note"].text(), "photos": slot["photos"].items().iter().filter_map(Json::text).collect::<Vec<_>>() });
    let slots: Vec<_> = game["slots"].items().iter().map(slot).collect();
    json!({ "id": game["id"].text(), "name": game["name"].text(), "place": game["place"].text(), "note": game["note"].text(), "icon": game["icon"].text(), "slots": slots })
}

pub fn view() -> Value { Value::Object(lock(&GAMES).clone().unwrap_or_default()) }
/// A game of an account, without its slots.
pub struct Saved { pub id: String, pub place: i64, pub name: String }
pub fn saved(account: &str) -> Vec<Saved> {
    let read = |game: &Value| Saved { id: game["id"].words(), place: game["place"].words().trim().parse().unwrap_or(0), name: game["name"].words() };
    lock(&GAMES).as_ref().and_then(|all| all.get(account)).map(|games| games.items().iter().map(read).collect()).unwrap_or_default()
}
pub fn owners() -> Vec<String> { lock(&GAMES).iter().flat_map(|all| all.keys()).cloned().collect() }
pub fn was_unreadable() -> bool { UNREADABLE.load(Ordering::Relaxed) }

/// Replaces the games of one account.
pub fn set(account: &str, games: &Value) -> Out {
    accounts::need(account)?;
    let mut games: Vec<_> = games.items().iter().map(game).collect();

    for game in &mut games {
        if game["name"].words().trim().is_empty() { return problem("Enter a game name") }

        for slot in game["slots"].as_array_mut().into_iter().flatten() {
            let photos: Vec<_> = slot["photos"].items().iter().filter(|name| pictures::photo(&name.words()).is_some()).cloned().collect();
            if photos.len() > PHOTOS_PER_SLOT { return problem(format!("A slot holds up to {PHOTOS_PER_SLOT} pictures")) }
            slot["photos"] = photos.into();
        }
    }

    {
        let mut all = lock(&GAMES);
        let all = all.get_or_insert_default();
        if games.is_empty() { all.shift_remove(account); } else { all.insert(account.into(), games.into()); }
    }

    SAVE.after(300);
    playtime::changed(account);
    Ok(())
}

/// Takes out the games of removed accounts.
pub fn take(accounts: &[String]) -> Map<String, Value> {
    let mut taken = Map::new();
    { let mut all = lock(&GAMES); if let Some(all) = all.as_mut() { for account in accounts { if let Some(games) = all.shift_remove(account) { taken.insert(account.clone(), games); } } } }
    if !taken.is_empty() { lock(&KEPT).extend(taken.values().flat_map(photos)); SAVE.after(300) }
    taken
}

/// Puts them back. An account that has games again keeps those.
pub fn give_back(taken: Map<String, Value>) {
    if taken.is_empty() { return }
    { let mut all = lock(&GAMES); let all = all.get_or_insert_default(); for (account, games) in taken { all.entry(account).or_insert(games); } }
    SAVE.after(300)
}

/// Every picture that is used.
pub fn used_photos() -> Vec<String> { let mut all: Vec<_> = lock(&GAMES).iter().flat_map(|all| all.values()).flat_map(photos).collect(); all.sort(); all.dedup(); all }

/// Adds the games of a backup. A game that is here already stays as it is. Returns the pictures that belong to the new ones.
pub fn merge(saved: &Value) -> Vec<String> {
    let mut wanted = vec![];
    {
        let mut all = lock(&GAMES);
        let all = all.get_or_insert_default();
        for (account, games) in saved.as_object().into_iter().flatten() {
            let new: Vec<Value> = { let here = all.get(account).map(Json::items).unwrap_or_default(); games.items().iter().map(game).filter(|game| !here.iter().any(|old| old["id"] == game["id"])).collect() };
            if new.is_empty() { continue }
            let new = Value::Array(new);
            wanted.extend(photos(&new));
            if let Some(list) = all.entry(account.clone()).or_insert_with(|| json!([])).as_array_mut() { list.extend(new.items().iter().cloned()) }
        }
    }
    if !wanted.is_empty() { lock(&KEPT).extend(wanted.iter().cloned()) }
    SAVE.after(300);
    wanted
}

/// A picture from a backup, under the name it had.
pub fn restore_photo(name: &str, data: &[u8]) -> Out {
    let Some(ending) = kind(data).filter(|_| data.len() <= PHOTO_LIMIT) else { return Ok(()) };
    let plain = name.strip_suffix(ending).and_then(|name| name.strip_suffix('.')).is_some_and(|name| !name.is_empty() && name.chars().all(|letter| letter.is_ascii_alphanumeric() || letter == '-'));
    let file = paths::photos().join(name);
    if plain && !file.exists() { paths::write_safely(&file, data)? }
    Ok(())
}

/// The names of all pictures in the games of an account.
fn photos(games: &Value) -> Vec<String> { games.items().iter().flat_map(|game| game["slots"].items()).flat_map(|slot| slot["photos"].items()).map(|name| name.words().to_lowercase()).collect() }

pub fn save() {
    let write = || -> Out {
        let _one = lock(&SAVING);
        let games = view();
        paths::write_safely(&file(), pretty(&games).as_bytes())?;
        remove_unused(&games)
    };

    if let Err(error) = write() {
        log::error("Game storage could not be saved", &error);
        ui::bad("The game storage could not be saved");
    }
}

/// Writes a pending save when the app closes.
pub fn finish() { if SAVE.used() { save() } }

// Pictures

/// Saves a picture and returns its name.
pub fn add_photo(data: &[u8]) -> Out<String> {
    if data.len() > PHOTO_LIMIT { return problem("A picture can be up to 5 MB") }
    let Some(kind) = kind(data) else { return problem("Use a PNG, JPG, WEBP or GIF picture") };

    let name = format!("{}.{kind}", new_id());
    paths::write_safely(&paths::photos().join(&name), data)?;
    Ok(name)
}

fn kind(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(b"\x89PNG") { return Some("png") }
    if data.starts_with(&[0xFF, 0xD8, 0xFF]) { return Some("jpg") }
    if data.starts_with(b"GIF8") { return Some("gif") }
    (data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP")).then_some("webp")
}

/// Removes pictures no slot shows any more. New ones get a day, in case a window is still open.
fn remove_unused(games: &Value) -> Out {
    let all = games.as_object().into_iter().flat_map(|all| all.values());
    let used: HashSet<_> = all.flat_map(photos).chain(lock(&KEPT).iter().cloned()).collect();

    for photo in std::fs::read_dir(paths::photos())? {
        let photo = photo?;
        let (data, name) = (photo.metadata()?, photo.file_name().to_string_lossy().to_lowercase());
        let old = data.created().ok().and_then(|made| made.elapsed().ok()).is_some_and(|age| age > Duration::from_secs(24 * 3600));
        if data.is_file() && old && !used.contains(&name) { std::fs::remove_file(photo.path())? }
    }

    Ok(())
}
