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

/// What fills the screen. An exclusive full screen game is minimized by Windows when another window gets the focus, a borderless one stays.
#[derive(Clone, Copy, PartialEq)]
pub enum Screen { Free, Full, Exclusive }

fn screen() -> Screen {
    #[cfg(test)]
    if let Some(said) = *lock(&trial::SCREEN) { return said }
    match unsafe { SHQueryUserNotificationState() }.unwrap_or_default() { QUNS_RUNNING_D3D_FULL_SCREEN => Screen::Exclusive, QUNS_BUSY | QUNS_PRESENTATION_MODE => Screen::Full, _ => Screen::Free }
}

/// Whether the keys have to wait for what fills the screen. An exclusive game is only left when it can't wait much longer.
fn full_screen_waits(screen: Screen, oldest: f64, asked: bool) -> bool {
    match screen { Screen::Free => false, _ if on("NotFullScreen") => true, Screen::Full => false, Screen::Exclusive => !on("LeaveFullScreen") || oldest < SOON && !asked }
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

    let screen = screen();
    let game = screen == Screen::Exclusive;
    // A game is not left for one that should have been kicked long ago.
    let in_time = |player: &Arc<Player>| Some(age(state, player)).filter(|age| *age < KICK);
    let oldest = if game { waiting.iter().filter_map(in_time).fold(0.0, f64::max) } else { oldest };
    if full_screen_waits(screen, oldest, asked) { return tell(state, "Waits for the full screen game") }
    if let Some(reason) = blocked(quiet, if asked { minutes().min(SOON - 0.1) } else { oldest }) { return tell(state, reason) }
    // One interruption is enough for all that would be due soon, and a game is only left for everyone at once. One that hangs gets its key when it reacts again.
    waiting.retain(|player| (asked || game || age(state, player) >= (minutes() - 5.0).max(minutes() * 0.5)) && player.window().is_some_and(stage::answers));
    if waiting.is_empty() || game && !asked && !waiting.iter().filter_map(in_time).any(|age| age >= SOON) { return }
    ASKED.store(false, Ordering::Relaxed);
    tell(state, "");
    waiting.sort_by_key(|player| player.id != front);
    drop(open);

    PRESSING.store(true, Ordering::SeqCst);
    // A picture is taken since a moment ago. That one goes first.
    if stage::peeking() { ASKED.store(asked, Ordering::Relaxed); PRESSING.store(false, Ordering::SeqCst); return }
    std::thread::spawn(move || {
        let start = Instant::now();
        let done = ui::guarded(|| Ok(round(&waiting, game))).unwrap_or_else(|error| { log::error("Anti-AFK", &error); vec![] });
        // After a game was left, the ones that did not get their key count too. It would be minimized for them again and again.
        if let Some(state) = lock(&STATE).as_mut() { for player in &waiting { if game || done.contains(&player.id) { state.last.insert(player.id, Instant::now()); } } }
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

/// Shows a full screen game again. It minimizes itself when it loses the focus, sometimes only a moment later, so this looks until it stays.
fn bring_back(game: HWND) -> bool {
    let (start, mut asked, mut there) = (Instant::now(), None::<Instant>, None::<Instant>);
    while start.elapsed() < Duration::from_secs(5) && unsafe { IsWindow(Some(game)) }.as_bool() {
        let minimized = unsafe { IsIconic(game) }.as_bool();
        if !minimized && players::focused() == game {
            if there.get_or_insert_with(Instant::now).elapsed() >= Duration::from_millis(500) { return true }
        } else {
            there = None;
            // Changing the screen takes some games a while. Asking all the time would only make them do it again.
            if !minimized { focus(game); } else if asked.is_none_or(|asked| asked.elapsed() > Duration::from_millis(1500)) {
                unsafe { if asked.is_none() { SwitchToThisWindow(game, true) } else { let _ = ShowWindowAsync(game, SW_RESTORE); } }
                asked = Some(Instant::now());
            }
        }
        pause(50);
    }
    false
}

/// Visits every window and goes back to where the person was. Returns the ones that got their key.
/// With `game` that is an exclusive full screen game, which has to be shown again afterwards.
fn round(players: &[Arc<Player>], game: bool) -> Vec<u32> {
    let (before, mut mouse) = (players::focused(), POINT::default());
    unsafe { let _ = GetCursorPos(&mut mouse); }
    let (keys, start) = (keys(), quiet().1);
    let mut done = vec![];

    // A game that minimizes itself can take the focus from the first ones. They get a second, slower try, since there is no other round for them.
    for (index, player) in players.iter().chain(if game { players } else { &[] }).enumerate() {
        if done.contains(&player.id) { continue }
        // The person is back. The others get their turn a little later, but a game is not left twice for that.
        if !game && quiet().1 != start { break }
        let Some(window) = player.window() else { continue };
        if visit(window, before, stage::is_away(player), game, on("Slow") || index >= players.len(), &keys) { done.push(player.id) }
    }

    if !before.is_invalid() && unsafe { IsWindow(Some(before)) }.as_bool() {
        if game { let back = bring_back(before); log::info(if back { "Anti-AFK: the full screen game is back" } else { "Anti-AFK: the full screen game did not come back" }) } else if players::focused() != before { focus(before); }
    }
    // A game may have taken the mouse to its middle.
    if quiet().1 == start { unsafe { let mut now = POINT::default(); if GetCursorPos(&mut now).is_ok() && (now.x, now.y) != (mouse.x, mouse.y) { let _ = SetCursorPos(mouse.x, mouse.y); } } }
    done
}

/// Gives one window the focus, presses the keys and puts it back exactly as it was.
fn visit(window: HWND, before: HWND, away: bool, game: bool, slow: bool, keys: &[(VIRTUAL_KEY, u64)]) -> bool {
    let (settle, hold) = if slow { (150, 80) } else { (40, 35) };
    if !stage::answers(window) { return false }

    unsafe {
        let own = window == before;
        let minimized = IsIconic(window).as_bool();
        let above = GetWindow(window, GW_HWNDPREV).ok().filter(|above| !above.is_invalid());
        let glass = stage::see_through(window);

        // One that can't be seen now must not show up for that moment: it is made see-through.
        // One that is partly seen stays behind the window in use, which is kept on top meanwhile.
        let hide = !own && !away && (glass.is_some() || GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_LAYERED.0 == 0) && (minimized || covered(window));
        let raise = !own && !away && !hide && !game && !before.is_invalid() && GetWindowLongW(before, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 == 0;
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
    pub fn round(players: &[Arc<Player>]) -> Vec<u32> { super::round(players, false) }
    /// The same while an exclusive full screen game is in front.
    pub fn round_in_game(players: &[Arc<Player>]) -> Vec<u32> { super::round(players, true) }
    pub fn bring_back(game: HWND) -> bool { super::bring_back(game) }
    /// What fills the screen, for the checks.
    pub static SCREEN: Mutex<Option<Screen>> = Mutex::new(None);
    /// How many rounds there were.
    pub fn rounds() -> u32 { ROUND.load(Ordering::Relaxed) }
    /// Says how many minutes ago a window got its last key.
    pub fn age_is(id: u32, minutes: f64) { lock(&STATE).get_or_insert_default().last.insert(id, Instant::now().checked_sub(Duration::from_secs_f64(minutes * 60.0)).unwrap()); }
    pub fn age_of(id: u32) -> f64 { lock(&STATE).as_ref().unwrap().last[&id].elapsed().as_secs_f64() / 60.0 }
    /// Whether the keys wait for a full screen window that is not exclusive, for an exclusive one, for that one right before the kick, and after a click on Press now.
    pub fn waits() -> [bool; 4] { [full_screen_waits(Screen::Full, SOON, false), full_screen_waits(Screen::Exclusive, SOON - 0.1, false), full_screen_waits(Screen::Exclusive, SOON, false), full_screen_waits(Screen::Exclusive, 5.0, true)] }
    pub fn blocked_now() -> Option<&'static str> { if screen() == Screen::Free { blocked(quiet().0, 0.0) } else { Some("full screen") } }
}
