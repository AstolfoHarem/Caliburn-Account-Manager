//! Keeps accounts from being kicked after 20 minutes without a key press.
//! Roblox only counts keys while its window is in use, so each window gets the focus for about a tenth of a second.
//! That happens as rarely as possible, for all of them in one go, and only while nobody is typing or moving the mouse.
use super::account::Account;
use super::players::{self, Player};
use super::tools::{lock, pause};
use crate::cover::covered;
use super::{live, local, log, settings, stage, ui};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::System::StationsAndDesktops::{CloseDesktop, DESKTOP_ACCESS_FLAGS, DESKTOP_CONTROL_FLAGS, OpenInputDesktop};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Accounts with this field are left out.
pub const LEFT_OUT: &str = "NoAntiAfk";
/// Roblox kicks after this many minutes.
#[cfg(test)]
const KICK: f64 = 20.0;
/// From here on a short moment without a pressed key is enough, and from there on it can't wait any longer.
const SOON: f64 = 18.4;
const NOW: f64 = 19.2;

#[derive(Default)]
struct State { last: HashMap<u32, Instant>, seen: u32, told: String }

static STATE: Mutex<Option<State>> = Mutex::new(None);
static PRESSING: AtomicBool = AtomicBool::new(false);
static ASKED: AtomicBool = AtomicBool::new(false);
static ROUND: AtomicU32 = AtomicU32::new(0);
/// Who touched the keyboard or the mouse last, all as Windows counts time.
struct Input { /** the person */ person: u32, /** this app */ own: u32, /** when it sent its last input, from and to */ from: u32, to: u32 }
static INPUT: Mutex<Input> = Mutex::new(Input { person: 0, own: 0, from: 0, to: 0 });

impl Input {
    /// Windows only tells when the last input was. If this app sent nothing at that time, it was the person.
    fn look(&mut self) {
        let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        unsafe { let _ = GetLastInputInfo(&mut last); }
        self.judge(last.dwTime)
    }

    fn judge(&mut self, last: u32) {
        if self.from != self.to && last.wrapping_sub(self.from) <= self.to.wrapping_sub(self.from) { self.own = last } else if last != self.own || self.from == self.to { self.person = last }
    }
}

fn on(name: &str) -> bool { settings::on("AntiAfk", name) }
pub fn enabled() -> bool { on("Enabled") }
/// No key presses: the kick is accepted and the account joins again.
pub fn only_rejoins() -> bool { settings::get("AntiAfk", "Way") == "rejoin" }
pub fn pressing() -> bool { PRESSING.load(Ordering::SeqCst) }
pub fn takes(account: Option<&Account>) -> bool { account.is_none_or(|account| account.field(LEFT_OUT).is_empty()) }
fn minutes() -> f64 { settings::number("AntiAfk", "Minutes", 3.0, 18.0) }

/// Presses at the next possible moment, whatever the clock says.
pub fn press_now() { ASKED.store(true, Ordering::Relaxed) }

/// Milliseconds since the person last touched the keyboard or the mouse. What this app pressed does not count.
pub fn quiet() -> (u32, u32) {
    let mut input = lock(&INPUT);
    input.look();
    (unsafe { GetTickCount() }.wrapping_sub(input.person), input.person)
}

/// Minutes since a window last got a key press.
fn age(state: &State, player: &Player) -> f64 { state.last.get(&player.id).map_or(0.0, |last| last.elapsed().as_secs_f64() / 60.0) }

/// Minutes until the next press for this window.
pub fn left(player: &Player) -> Option<f64> {
    if !enabled() || only_rejoins() || !player.obeys() || !takes(player.account().as_deref()) { return None }
    lock(&STATE).as_ref().filter(|state| state.last.contains_key(&player.id)).map(|state| (minutes() - age(state, player)).max(0.0))
}

/// A new game starts counting from the beginning.
pub fn joined(id: u32) { if let Some(state) = lock(&STATE).as_mut() { state.last.insert(id, Instant::now()); } }

/// Whether a key was pressed for this window lately, although Roblox kicked it. Then the presses take a little longer from now on.
pub fn was_kicked(id: u32) {
    let pressed = lock(&STATE).as_ref().and_then(|state| state.last.get(&id).copied()).is_some_and(|last| last.elapsed() < Duration::from_secs(19 * 60));
    if enabled() && !only_rejoins() && pressed && !on("Slow") { log::warn("A window was kicked although a key was pressed, the presses take longer now"); settings::set("AntiAfk", "Slow", "true") }
}

/// Called twice a second.
pub fn tick(players: &[Arc<Player>]) {
    let mut open = lock(&STATE);
    if !enabled() || only_rejoins() { *open = None; ASKED.store(false, Ordering::Relaxed); return }
    if pressing() || stage::peeking() { return }

    let state = open.get_or_insert_default();
    state.last.retain(|id, _| players.iter().any(|player| player.id == *id));
    // One that was open before may have been waiting for a while already.
    for player in players { state.last.entry(player.id).or_insert_with(|| Instant::now().checked_sub(Duration::from_secs_f64((player.seconds() / 60.0).min(minutes()) * 60.0)).unwrap_or_else(Instant::now)); }

    let (quiet, last) = quiet();
    let front = players::in_front();
    if last != state.seen { state.seen = last; if let Some(time) = state.last.get_mut(&front) { *time = Instant::now() } }

    let mut waiting: Vec<_> = players.iter().filter(|player| player.obeys() && player.window().is_some() && takes(player.account().as_deref()) && live::could_be_kicked(player.id)).cloned().collect();
    let asked = ASKED.load(Ordering::Relaxed);
    let oldest = waiting.iter().map(|player| age(state, player)).fold(0.0, f64::max);
    if waiting.is_empty() { ASKED.store(false, Ordering::Relaxed); return tell(state, "") }
    if !asked && oldest < minutes() { return tell(state, "") }

    if let Some(reason) = blocked(quiet, if asked { minutes().min(SOON - 0.1) } else { oldest }) { return tell(state, reason) }
    // One interruption is enough for all that would be due soon. One that hangs gets its key when it reacts again.
    waiting.retain(|player| (asked || age(state, player) >= (minutes() - 5.0).max(minutes() * 0.5)) && player.window().is_some_and(stage::answers));
    if waiting.is_empty() { return }
    ASKED.store(false, Ordering::Relaxed);
    tell(state, "");
    waiting.sort_by_key(|player| player.id != front);
    drop(open);

    PRESSING.store(true, Ordering::SeqCst);
    // A picture is taken since a moment ago. That one goes first.
    if stage::peeking() { ASKED.store(asked, Ordering::Relaxed); PRESSING.store(false, Ordering::SeqCst); return }
    std::thread::spawn(move || {
        let start = Instant::now();
        let done = ui::guarded(|| Ok(round(&waiting))).unwrap_or_else(|error| { log::error("Anti-AFK", &error); vec![] });
        if let Some(state) = lock(&STATE).as_mut() { for id in &done { state.last.insert(*id, Instant::now()); } }
        PRESSING.store(false, Ordering::Release);
        log::info(&format!("Anti-AFK: {} of {} windows in {} ms", done.len(), waiting.len(), start.elapsed().as_millis()));
        if !done.is_empty() { ui::push("control", json!({ "afk": format!("{} at {}", ui::plural(done.len(), "window"), local::clock()) })) }
    });
}

fn tell(state: &mut State, text: &str) { if state.told != text { state.told = text.into(); ui::push("control", json!({ "afkWaits": text })) } }

/// Why this is not a good moment, if it is not one.
fn blocked(quiet: u32, oldest: f64) -> Option<&'static str> {
    unsafe {
        // Another desktop is shown while the PC is locked or Windows asks for permission.
        match OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_ACCESS_FLAGS(0x0100)) { Ok(desktop) => { let _ = CloseDesktop(desktop); } Err(_) => return Some("Waits until the PC is unlocked") }

        // Taking the focus from an exclusive full screen game would minimize it.
        let shown = SHQueryUserNotificationState().unwrap_or_default();
        if shown == QUNS_RUNNING_D3D_FULL_SCREEN || on("NotFullScreen") && matches!(shown, QUNS_BUSY | QUNS_PRESENTATION_MODE) { return Some("Waits for the full screen game") }

        if oldest >= NOW { return None }
        let held = (1..255).any(|key| GetAsyncKeyState(key) as u16 & 0x8000 != 0);
        let mut focus = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let menu = GetGUIThreadInfo(0, &mut focus).is_ok() && (focus.flags & (GUI_INMENUMODE | GUI_POPUPMENUMODE | GUI_SYSTEMMENUMODE | GUI_INMOVESIZE)).0 != 0;
        if held || menu || quiet < if oldest >= SOON { 250 } else { 1500 } { return Some("Waits until you stop typing") }
    }
    None
}

// Pressing

/// Sends input and notes when, so it is not mistaken for the person. What came before it is looked at first, so somebody who starts typing is noticed right away.
fn send(input: &[INPUT]) {
    unsafe {
        let mut times = lock(&INPUT);
        times.look();
        let from = GetTickCount().wrapping_sub(1);
        SendInput(input, size_of::<INPUT>() as i32);
        // One step of the clock Windows uses here
        (times.from, times.to) = (from, GetTickCount().wrapping_add(16));
    }
}

fn key(code: VIRTUAL_KEY, up: bool) -> INPUT {
    let scan = unsafe { MapVirtualKeyW(code.0 as u32, MAPVK_VK_TO_VSC) } as u16;
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: code, wScan: scan, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() } } }
}

/// The keys of one round, each with the time to wait after it. One is enough; the other direction comes the next time, so nothing changes for long.
fn keys() -> Vec<(VIRTUAL_KEY, u64)> {
    let mut keys: Vec<_> = moving().into_iter().map(|key| (key, 15)).collect();
    // The menu of Roblox needs a moment to open and to ask.
    if on("Reset") { keys.extend([(VK_ESCAPE, 350), (VK_R, 250), (VK_RETURN, 60)]) }
    keys
}
fn moving() -> Vec<VIRTUAL_KEY> {
    let odd = ROUND.fetch_add(1, Ordering::Relaxed) % 2 == 1;
    let pair = match settings::get("AntiAfk", "Key").as_str() { "jump" => return vec![VK_SPACE], "walk" => [VK_W, VK_S], _ => [VK_O, VK_I] };
    if on("Slow") { pair.to_vec() } else { vec![pair[odd as usize]] }
}

/// Gives the focus to a window. Windows only allows that to the program that sent the last input, so a mouse move of zero comes first.
pub fn focus(window: HWND) -> bool {
    let there = || unsafe { GetForegroundWindow() } == window;
    let wait = |milliseconds: u64| { let until = Instant::now() + Duration::from_millis(milliseconds); while !there() && Instant::now() < until { pause(1) } there() };
    if there() { return true }

    send(&[INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: MOUSEEVENTF_MOVE, ..Default::default() } } }]);
    unsafe { let _ = SetForegroundWindow(window); }
    if wait(80) { return true }

    // The other way: act as a part of the program that has the focus.
    unsafe {
        let front = GetForegroundWindow();
        let (mine, other) = (GetCurrentThreadId(), GetWindowThreadProcessId(front, None));
        let joined = other != 0 && other != mine && stage::answers(front) && AttachThreadInput(mine, other, true).as_bool();
        let _ = SetForegroundWindow(window);
        let good = wait(80);
        if joined { let _ = AttachThreadInput(mine, other, false); }
        good
    }
}

/// Visits every window and goes back to where the person was. Returns the ones that got their key.
fn round(players: &[Arc<Player>]) -> Vec<u32> {
    let (before, mut mouse) = (players::focused(), POINT::default());
    unsafe { let _ = GetCursorPos(&mut mouse); }
    let (keys, start) = (keys(), quiet().1);
    let mut done = vec![];

    for player in players {
        // The person is back. The others get their turn a little later.
        if quiet().1 != start { break }
        let Some(window) = player.window() else { continue };
        if visit(window, before, stage::is_away(player), &keys) { done.push(player.id) }
    }

    if !before.is_invalid() && players::focused() != before && unsafe { IsWindow(Some(before)) }.as_bool() { focus(before); }
    // A game may have taken the mouse to its middle.
    if quiet().1 == start { unsafe { let mut now = POINT::default(); if GetCursorPos(&mut now).is_ok() && (now.x, now.y) != (mouse.x, mouse.y) { let _ = SetCursorPos(mouse.x, mouse.y); } } }
    done
}

/// Gives one window the focus, presses the keys and puts it back exactly as it was.
fn visit(window: HWND, before: HWND, away: bool, keys: &[(VIRTUAL_KEY, u64)]) -> bool {
    let (settle, hold) = if on("Slow") { (150, 80) } else { (40, 35) };
    if !stage::answers(window) { return false }

    unsafe {
        let own = window == before;
        let minimized = IsIconic(window).as_bool();
        let above = GetWindow(window, GW_HWNDPREV).ok().filter(|above| !above.is_invalid());
        let glass = stage::see_through(window);

        // One that can't be seen now must not show up for that moment: it is made see-through.
        // One that is partly seen stays behind the window in use, which is kept on top meanwhile.
        let hide = !own && !away && (glass.is_some() || GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_LAYERED.0 == 0) && (minimized || covered(window));
        let raise = !own && !away && !hide && !before.is_invalid() && GetWindowLongW(before, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 == 0;
        const STILL: SET_WINDOW_POS_FLAGS = SET_WINDOW_POS_FLAGS(SWP_NOACTIVATE.0 | SWP_NOMOVE.0 | SWP_NOSIZE.0 | SWP_NOOWNERZORDER.0 | SWP_ASYNCWINDOWPOS.0);

        if hide { stage::show_through(window, 0) }
        if raise { let _ = SetWindowPos(before, Some(HWND_TOPMOST), 0, 0, 0, 0, STILL); }
        if minimized { let _ = ShowWindow(window, SW_SHOWNOACTIVATE); }

        let mut good = focus(window);
        if good {
            pause(settle);
            for (code, rest) in keys {
                // Never into another window.
                if players::focused() != window { good = false; break }
                send(&[key(*code, false)]);
                pause(hold);
                send(&[key(*code, true)]);
                pause(*rest);
            }
        }

        // Back behind the window it was behind. One that hangs since then does it when it reacts again.
        let late = !stage::answers(window);
        if minimized && late { let _ = ShowWindowAsync(window, SW_SHOWMINNOACTIVE); } else if minimized { let _ = ShowWindow(window, SW_SHOWMINNOACTIVE); } else if !own { let _ = SetWindowPos(window, Some(above.unwrap_or(HWND_TOP)), 0, 0, 0, 0, STILL); }
        if raise { let _ = SetWindowPos(before, Some(HWND_NOTOPMOST), 0, 0, 0, 0, STILL); }
        if hide {
            let (window, alpha) = (window.0 as isize, glass.unwrap_or(255));
            let back = move || stage::show_through(HWND(window as _), alpha);
            if late { std::thread::spawn(back); } else { back() }
        }
        good
    }
}

/// Shows a window again that was left see-through because the app was ended in that tenth of a second.
pub fn repair(player: &Player) {
    let Some(window) = player.window() else { return };
    if !pressing() && stage::see_through(window) == Some(0) { stage::show_through(window, 255) }
}

pub fn view() -> Value { json!({ "waits": lock(&STATE).as_ref().map(|state| state.told.clone()) }) }

/// Somebody who types between two keys of this app counts, the keys do not.
#[cfg(test)]
#[test]
fn tells_the_person_apart() {
    let mut input = Input { person: 0, own: 0, from: 0, to: 0 };
    input.judge(500);
    assert_eq!(input.person, 500);
    (input.from, input.to) = (999, 1016);
    input.judge(1000);
    assert_eq!((input.person, input.own), (500, 1000));
    // The next key did not arrive, so the last one is still the newest.
    (input.from, input.to) = (1040, 1056);
    input.judge(1000);
    assert_eq!(input.person, 500);
    input.judge(1030);
    assert_eq!(input.person, 1030);
    // The clock starts again at zero after 49 days.
    (input.from, input.to) = (u32::MAX - 3, 12);
    input.judge(5);
    assert_eq!((input.person, input.own), (1030, 5));
}

/// The times these presses rely on have to stay before the kick.
#[cfg(test)]
#[test]
fn presses_come_before_the_kick() { const { assert!(SOON < NOW && NOW < KICK) } assert!(minutes() < SOON) }

#[cfg(test)]
pub mod trial {
    use super::*;
    pub fn quiet_for() -> u32 { quiet().0 }
    pub fn round(players: &[Arc<Player>]) -> Vec<u32> { super::round(players) }
    pub fn blocked_now() -> Option<&'static str> { blocked(quiet().0, 0.0) }
}
