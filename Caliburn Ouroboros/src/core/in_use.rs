//! Which Roblox windows the person is using. The app does not minimize those or make them smaller.
use super::players::Player;
use super::tools::lock;
use super::{account_control, afk, stage};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetWindowRect};

/// How long a window still counts as used after the person went to another one.
pub const AFTER: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 30 });

#[derive(Default)]
struct State {
    front: u32,
    /// When the person last did something, and in how many seconds they did it in the window in front.
    input: u32,
    busy: u32,
    /// Windows that were minimized before. When one of these is in front, someone opened it.
    small: HashSet<u32>,
    /// When a window was last in front and in use.
    used: HashMap<u32, Instant>,
}
static STATE: Mutex<Option<State>> = Mutex::new(None);

/// What the person does, said by a check: milliseconds since the last input, its number, and whether it was in the window in front.
#[cfg(test)]
pub static SAID: Mutex<Option<(u32, u32, bool)>> = Mutex::new(None);

/// In use, or left a moment ago.
pub fn using(id: u32) -> bool { lock(&STATE).as_ref().is_some_and(|state| state.used.contains_key(&id)) }
/// In front and in use right now.
pub fn in_hand(id: u32) -> bool { lock(&STATE).as_ref().is_some_and(|state| state.front == id && state.used.contains_key(&id)) }
/// Someone opened this window with a button of the app. It needs a moment to get in front.
pub fn opened(id: u32) { lock(&STATE).get_or_insert_default().used.insert(id, Instant::now()); }

/// The app minimized it. Whoever has it in front after that opened it.
pub fn minimized(id: u32) { lock(&STATE).get_or_insert_default().small.insert(id); }

fn mouse_over(player: &Player) -> bool {
    let (Some(window), mut mouse, mut area) = (player.window(), POINT::default(), RECT::default()) else { return false };
    unsafe { GetCursorPos(&mut mouse).is_ok() && GetWindowRect(window, &mut area).is_ok() && (area.left..area.right).contains(&mouse.x) && (area.top..area.bottom).contains(&mouse.y) }
}

/// Called every second, before anything minimizes or moves windows.
pub fn look(players: &[Arc<Player>], front: u32) {
    // The app opens windows itself for these two.
    if afk::pressing() || stage::peeking() { return }
    let (quiet, last) = afk::quiet();
    #[cfg(test)]
    let (quiet, last, over) = lock(&SAID).unwrap_or((quiet, last, false));
    #[cfg(not(test))]
    let over = false;
    let mut state = lock(&STATE);
    let state = state.get_or_insert_default();
    if state.front != front { (state.front, state.busy) = (front, 0) }
    let active = std::mem::replace(&mut state.input, last) != last;

    let open = |id: &u32| players.iter().any(|player| player.id == *id);
    state.small.retain(open);
    state.used.retain(|id, time| open(id) && time.elapsed() < AFTER);

    for player in players {
        if player.is_minimized() {
            state.small.insert(player.id);
            // One that was just opened with a button may still be on its way.
            if state.used.get(&player.id).is_some_and(|time| time.elapsed() > Duration::from_millis(1500)) { state.used.remove(&player.id); }
        } else if player.id == front {
            if active && (over || mouse_over(player)) { state.busy += 1 }
            // Roblox comes to the front by itself when it starts, so that alone means nothing.
            let opened = state.small.contains(&front) && (quiet < 2500 || account_control::joined(player));
            if opened || state.busy >= 3 || state.used.contains_key(&front) { state.used.insert(front, Instant::now()); }
        }
    }
}
