//! What happened to the accounts in their games: joined, left, kicked. Only on this PC, and only the newest ones.
use super::account::Account;
use super::tools::{Json, Later, lock, now, pretty};
use super::{Out, live, log, paths, settings, ui};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// How many are kept.
pub const KEPT: usize = 1000;

/// The oldest one first. Read from the file when it is first needed.
static LIST: Mutex<Option<Vec<Value>>> = Mutex::new(None);
/// Since when each window is in a game.
static INSIDE: Mutex<Option<HashMap<u32, Instant>>> = Mutex::new(None);
static SAVE: Later = Later::new(save_now);

fn with<T>(work: impl FnOnce(&mut Vec<Value>) -> T) -> T {
    let mut list = lock(&LIST);
    work(list.get_or_insert_with(|| {
        let file = paths::history();
        if !file.exists() { return vec![] }
        let saved = paths::read_text(&file).ok().and_then(|text| serde_json::from_str::<Vec<Value>>(&text).ok());
        saved.unwrap_or_else(|| { log::warn("History.json could not be read"); vec![] })
    }))
}

fn save_now() {
    let text = with(|list| pretty(&Value::Array(list.clone())));
    if let Err(error) = paths::write_safely(&paths::history(), text.as_bytes()) { log::error("The history could not be saved", &error) }
}

/// Writes what is still waiting, when the app closes.
pub fn finish() { if SAVE.used() { save_now() } }

/// A game an account was in, until `at`.
pub struct Past { pub at: i64, pub place: i64, pub game: String, pub seconds: u64 }
pub fn lasted(account: &str) -> Vec<Past> {
    let read = |entry: &Value| Some(Past { at: entry["at"].whole()?, place: entry["place"].whole().unwrap_or(0), game: entry["game"].words(), seconds: entry["seconds"].as_u64().filter(|seconds| *seconds > 0)? });
    with(|list| list.iter().filter(|entry| entry["id"] == account).filter_map(read).collect())
}

/// The newest one first.
pub fn view() -> Value { with(|list| list.iter().rev().cloned().collect()) }

/// Puts entries of a backup between the ones that are here.
pub fn merge(entries: &[Value]) {
    with(|list| {
        for entry in entries { if entry["at"].is_i64() && !list.iter().any(|old| old["at"] == entry["at"] && old["id"] == entry["id"] && old["kind"] == entry["kind"]) { list.push(entry.clone()) } }
        list.sort_by_key(|entry| entry["at"].as_i64());
        let extra = list.len().saturating_sub(KEPT);
        list.drain(..extra);
    });
    save_now()
}

pub fn clear() -> Out {
    with(Vec::clear);
    let file = paths::history();
    if file.exists() { std::fs::remove_file(file)? }
    Ok(())
}

fn add(account: &Account, at: i64, mut entry: Value) {
    if !settings::on("General", "History") { return }
    entry["at"] = at.into();
    entry["id"] = account.id().into();
    entry["name"] = account.username().into();

    with(|list| {
        // The name of a game can take a moment, so a later event may be here already.
        let place = list.iter().rposition(|known| known["at"].whole().unwrap_or(0) <= at).map_or(0, |place| place + 1);
        list.insert(place, entry.clone());
        let extra = list.len().saturating_sub(KEPT);
        list.drain(..extra);
    });

    SAVE.within(30_000);
    ui::push("history", entry);
}

/// Whether this window is in a game as far as the history knows.
pub fn inside(player: u32) -> bool { lock(&INSIDE).as_ref().is_some_and(|all| all.contains_key(&player)) }
/// A window got into a game.
pub fn enter(player: u32, since: Instant) { lock(&INSIDE).get_or_insert_default().insert(player, since); }
/// What it does from now on is no longer noted.
pub fn forget(player: u32) { lock(&INSIDE).get_or_insert_default().remove(&player); }

pub fn joined(account: &Account, at: i64, place: i64, game: &str, back: bool) { add(account, at, json!({ "kind": if back { "back" } else { "joined" }, "place": place, "game": game })) }

/// It is not in its game anymore: by itself, or for this reason.
pub fn ended(player: u32, account: &Arc<Account>, place: i64, reason: Option<String>) {
    let since = lock(&INSIDE).get_or_insert_default().remove(&player);
    if since.is_none() && reason.is_none() { return }
    let (at, account) = (now(), account.clone());

    ui::background("History", move || {
        add(&account, at, json!({ "kind": if reason.is_some() { "lost" } else { "left" }, "place": place, "game": live::name_of(place).unwrap_or_default(), "text": reason, "seconds": since.map(|since| since.elapsed().as_secs()) }));
        Ok(())
    })
}

pub fn failed(account: &Account, reason: &str) { add(account, now(), json!({ "kind": "failed", "text": reason })) }
