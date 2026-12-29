//! What each account owns in each game. Kept apart from the logins, so it can be copied or shared safely.
use super::tools::{Json, Later, lock, new_id, pretty};
use super::{Out, accounts, log, paths, pictures, problem, ui};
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
