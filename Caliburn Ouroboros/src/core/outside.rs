//! Roblox that was opened without this app. Its status is shown like any other and it can be closed here, but the settings only count for it after a yes.
use super::players::{self, Player};
use super::tools::lock;
use super::account::Account;
use super::accounts::{self, Login};
use super::{history, live, stage, ui};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Whose it is turns out when it joins. One that stays in the menu is asked about after this long.
const MENU: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 15 });

/// A question: the program, its account, whether somebody joined who is not in the list, and its window.
type Question = (u32, String, bool, isize);
#[derive(Default)]
struct State { since: HashMap<u32, Instant>, told: Vec<Question>, /** Nobody answered these before they joined a game */ ignored: HashSet<u32>, /** Accounts in windows with a no */ left: Vec<i64>, /** These were synced before and then got a no. What they did until now is not meant when they are synced again */ apart: HashSet<u32> }
static STATE: Mutex<Option<State>> = Mutex::new(None);

/// Called every second. Tells the window of the app which ones are waiting for an answer, whenever that changes.
pub fn tick(players: &[Arc<Player>]) {
    let mut state = lock(&STATE);
    let State { since, told, ignored, left, apart } = state.get_or_insert_default();
    since.retain(|id, _| players.iter().any(|player| player.id == *id));
    apart.retain(|id| players.iter().any(|player| player.id == *id));
    if !ignored.is_empty() {
        for player in players.iter().filter(|player| player.user() != 0) { if ignored.remove(&player.id) { player.ask_again() } }
        ignored.retain(|id| players.iter().any(|player| player.id == *id));
    }

    let mut open: Vec<Question> = vec![];
    for player in players.iter().filter(|player| player.unanswered()) {
        let Some(window) = player.window() else { continue };
        let since = *since.entry(player.id).or_insert_with(Instant::now);
        let joined = player.user() != 0;
        if !joined && since.elapsed() < MENU { continue }
        let account = player.account().map(|account| account.id()).unwrap_or_default();
        let other = joined && account.is_empty();
        open.push((player.id, account, other, window.0 as isize));
    }
    if open != *told {
        *told = open;
        ui::push("outside", list(told))
    }

    let mut now: Vec<i64> = players.iter().filter(|player| player.left_out()).map(|player| player.user()).filter(|user| *user != 0).collect();
    now.sort();
    now.dedup();
    let before = std::mem::replace(left, now);
    let changed: Vec<i64> = left.iter().filter(|user| !before.contains(user)).chain(before.iter().filter(|user| !left.contains(user))).copied().collect();
    drop(state);
    changed.into_iter().for_each(accounts::changed)
}
/// Whether an account is in a window the settings do not count for. Nothing that runs by itself may take it out of there.
pub fn own(players: &[Arc<Player>], account: &Account) -> bool { players.iter().any(|player| !player.obeys() && player.belongs_to(account)) }
/// Whether an account plays in a window that has a no.
pub fn unsynced(account: &Account) -> bool { lock(&STATE).as_ref().is_some_and(|state| state.left.contains(&account.user_id)) }

fn list(told: &[Question]) -> Value { json!(told.iter().map(|(id, account, other, window)| json!({ "window": id, "id": account, "other": other, "at": window })).collect::<Vec<_>>()) }
/// The questions nobody has answered yet.
#[cfg(test)]
pub fn view() -> Value { list(lock(&STATE).as_ref().map_or(&[], |state| &state.told)) }

/// Whether the settings count for these windows from now on. `ignored` = the question left without an answer. Then it comes once more when a game is joined. Returns how many there are.
pub fn answer(windows: &[u32], yes: bool, ignored: bool) -> usize {
    let players = players::all();
    let meant: Vec<_> = players.iter().filter(|player| windows.contains(&player.id) && player.outside()).collect();
    for player in &meant {
        let before = player.obeys();
        player.answer(yes);
        // The rest goes back to normal by itself within a second.
        if before && !yes {
            stage::let_go(player);
            // Also when it was just about to be brought back.
            if let Some(account) = player.account() { live::leave_out(&HashSet::from([account.user_id])) }
        }
        if !yes && player.stop_noting() {
            history::forget(player.id);
            lock(&STATE).get_or_insert_default().apart.insert(player.id);
        }
    }
    {
        let mut state = lock(&STATE);
        let list = &mut state.get_or_insert_default().ignored;
        for player in &meant { if ignored && player.user() == 0 { list.insert(player.id); } else { list.remove(&player.id); } }
    }
    tick(&players);
    meant.len()
}

/// The windows of these accounts that have a no count like the ones that were started here, also for History, play time, Discord and pictures. Returns how many there are.
pub fn sync(accounts: &[Login]) -> usize {
    let players = players::all();
    let meant: Vec<_> = players.iter().filter(|player| player.left_out() && accounts.iter().any(|account| player.belongs_to(account))).collect();
    for player in &meant {
        player.answer(true);
        let fresh = { let mut state = lock(&STATE); let state = state.get_or_insert_default(); state.ignored.remove(&player.id); !state.apart.remove(&player.id) };
        live::synced(player, fresh)
    }
    tick(&players);
    meant.len()
}

#[cfg(test)]
pub fn forget() { *lock(&STATE) = None }
