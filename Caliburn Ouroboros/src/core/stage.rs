//! Where Roblox windows are: in a grid, or out of sight in the background.
use super::players::{self, Player};
use super::tools::lock;
use super::{Out, afk, log, problem, settings, shell};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromRect, MonitorFromWindow};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::BOOL;

/// How large a window in the background is. Small ones are less work for the graphics card.
const SMALL: (i32, i32) = (480, 300);

/// Where the windows in the background were before.
static BEFORE: Mutex<Option<HashMap<u32, RECT>>> = Mutex::new(None);

fn area(window: HWND) -> RECT { let mut area = RECT::default(); unsafe { let _ = GetWindowRect(window, &mut area); } area }

fn off_screen(window: HWND) -> bool { unsafe { !IsIconic(window).as_bool() && MonitorFromRect(&area(window), MONITOR_DEFAULTTONULL).is_invalid() } }

/// Whether a window is in the background place. One from a copy of the app that was ended has its size there.
pub fn is_away(player: &Player) -> bool {
    let Some(window) = player.window().filter(|window| off_screen(*window)) else { return false };
    let place = area(window);
    lock(&BEFORE).as_ref().is_some_and(|before| before.contains_key(&player.id)) || (place.right - place.left, place.bottom - place.top) == SMALL
}

/// Puts a window next to the screens, where it keeps running but nobody sees it. Unlike a minimized one it can still get a key press without showing up.
pub fn send_away(player: &Player) -> bool {
    let Some(window) = player.window() else { return false };
    if is_away(player) { return true }
    let in_front = unsafe { GetForegroundWindow() } == window;

    unsafe {
        // The size it has when it is not minimized or maximized
        let mut place = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        let known = GetWindowPlacement(window, &mut place).is_ok();
        lock(&BEFORE).get_or_insert_default().insert(player.id, if known && (IsIconic(window).as_bool() || IsZoomed(window).as_bool()) { place.rcNormalPosition } else { area(window) });
        if IsIconic(window).as_bool() || IsZoomed(window).as_bool() { let _ = ShowWindow(window, SW_SHOWNOACTIVATE); }

        let (right, top) = (GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
        let _ = SetWindowPos(window, Some(HWND_BOTTOM), right + 200, top, SMALL.0, SMALL.1, SWP_NOACTIVATE | SWP_NOSENDCHANGING);
    }

    // Nobody can type into a window they do not see.
    if in_front && let Some(next) = next_window(window) { afk::focus(next); }
    off_screen(window)
}

/// Puts a window from the background back where it was.
pub fn bring_back(player: &Player) -> bool {
    let Some(window) = player.window() else { return false };
    let away = is_away(player);
    let before = lock(&BEFORE).as_mut().and_then(|before| before.remove(&player.id));
    if !away { return false }

    unsafe {
        // Without a place from before, or when that screen is gone, it comes to the middle of the main one.
        let place = before.filter(|place| !MonitorFromRect(place, MONITOR_DEFAULTTONULL).is_invalid()).unwrap_or_else(|| {
            let (wide, high) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
            let (w, h) = (1000.min(wide), 700.min(high));
            RECT { left: (wide - w) / 2, top: (high - h) / 2, right: (wide + w) / 2, bottom: (high + h) / 2 }
        });
        SetWindowPos(window, None, place.left, place.top, place.right - place.left, place.bottom - place.top, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSENDCHANGING).is_ok()
    }
}

/// The highest window that can be seen and is not this one.
fn next_window(than: HWND) -> Option<HWND> {
    struct Search { than: HWND, found: Option<HWND> }

    extern "system" fn look(window: HWND, search: LPARAM) -> BOOL {
        unsafe {
            let search = &mut *(search.0 as *mut Search);
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
            let style = GetWindowLongW(window, GWL_EXSTYLE) as u32;
            if window == search.than || !IsWindowVisible(window).as_bool() || IsIconic(window).as_bool() || cloaked != 0 || style & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0 || off_screen(window) { return true.into() }
            search.found = Some(window);
            false.into()
        }
    }

    let mut search = Search { than, found: None };
    unsafe { let _ = EnumWindows(Some(look), LPARAM(&mut search as *mut Search as isize)); }
    search.found
}

/// How much of a window shows when something was set for that: 0 is nothing, 255 everything.
pub fn see_through(window: HWND) -> Option<u8> {
    let (mut alpha, mut flags) = (255, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
    unsafe { (GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_LAYERED.0 != 0 && GetLayeredWindowAttributes(window, None, Some(&mut alpha), Some(&mut flags)).is_ok() && flags == LWA_ALPHA).then_some(alpha) }
}

/// Makes a window see-through. With 255 it is a normal one again.
pub fn show_through(window: HWND, alpha: u8) {
    unsafe {
        let style = GetWindowLongW(window, GWL_EXSTYLE);
        if style as u32 & WS_EX_LAYERED.0 == 0 { SetWindowLongW(window, GWL_EXSTYLE, style | WS_EX_LAYERED.0 as i32); }
        let _ = SetLayeredWindowAttributes(window, COLORREF(0), alpha, LWA_ALPHA);
        if alpha == 255 { SetWindowLongW(window, GWL_EXSTYLE, style & !(WS_EX_LAYERED.0 as i32)); }
    }
}

/// Gives all windows the chosen opacity. One that was left see-through by a copy of the app that was ended is a normal one again.
pub fn fade(players: &[Arc<Player>], opacity: f64) {
    if afk::pressing() { return }
    let alpha = (opacity / 100.0 * 255.0).round() as u8;
    for window in players.iter().filter_map(|player| player.window()) { if see_through(window).unwrap_or(255) != alpha { show_through(window, alpha) } }
}
pub fn opacity() -> f64 { settings::number("AccountControl", "Opacity", 20.0, 100.0) }

/// Accounts with this field open in the background.
pub const START_AWAY: &str = "StartInBackground";

#[derive(Default)]
struct Seen { front: u32, started: HashMap<u32, Option<Instant>>, open: usize, seen: usize, moved: Option<Instant> }
static SEEN: Mutex<Option<Seen>> = Mutex::new(None);

/// Called every second.
pub fn tick(players: &[Arc<Player>]) {
    if afk::pressing() { return }
    fade(players, opacity());
    let mut seen = lock(&SEEN);
    let first = seen.is_none();
    let seen = seen.get_or_insert_default();

    // Someone who clicks a window in the taskbar wants to see it.
    let front = players::in_front();
    if std::mem::replace(&mut seen.front, front) != front && let Some(player) = players.iter().find(|player| player.id == front) { bring_back(player); }

    // Roblox places its window itself in the beginning, so it is sent away a moment later.
    seen.started.retain(|id, _| players.iter().any(|player| player.id == *id));
    for player in players {
        let since = seen.started.entry(player.id).or_insert_with(|| if first { None } else { Some(Instant::now()) });
        let Some(time) = since else { continue };
        if player.window().is_none() { *time = Instant::now(); continue }
        if time.elapsed() < Duration::from_secs(3) { continue }
        *since = None;
        if player.account().is_some_and(|account| !account.field(START_AWAY).is_empty()) { send_away(player); seen.front = player.id; }
    }

    // The grid follows windows that come and go. A minimized one stays minimized, and has its place again when it is back.
    let mut open: Vec<_> = players.iter().filter(|player| player.window().is_some() && !is_away(player)).cloned().collect();
    let all = open.len();
    open.retain(|player| !player.is_minimized());
    if all != seen.open || open.len() > seen.seen { seen.moved = Some(Instant::now()) }
    (seen.open, seen.seen) = (all, open.len());

    if seen.moved.is_some_and(|time| time.elapsed() > Duration::from_secs(4)) {
        seen.moved = None;
        if !first && !open.is_empty() && settings::on("AccountControl", "AutoGrid") && let Err(error) = grid(&open, HWND(shell::owner() as _)) { log::warn(&format!("Grid: {error}")) }
    }
}

/// How many columns and rows fit this many windows.
pub fn shape(count: usize) -> (usize, usize) {
    let columns = (count as f64).sqrt().ceil().max(1.0) as usize;
    (columns, count.div_ceil(columns).max(1))
}

/// Puts the windows next to each other on the screen where this window is. The ones in the background stay there.
pub fn grid(players: &[Arc<Player>], beside: HWND) -> Out<usize> {
    let windows: Vec<HWND> = players.iter().filter(|player| !is_away(player)).filter_map(|player| player.window()).collect();
    if windows.is_empty() { return problem("There is no Roblox window to arrange") }

    let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { if !GetMonitorInfoW(MonitorFromWindow(beside, MONITOR_DEFAULTTONEAREST), &mut screen).as_bool() { return problem("This screen could not be read") } }
    let room = screen.rcWork;
    let (columns, rows) = shape(windows.len());

    for (index, window) in windows.iter().enumerate() {
        let (column, row) = (index % columns, index / columns);
        // The last row shares the whole width.
        let here = if row + 1 == rows { windows.len() - row * columns } else { columns };
        let part = |from: i32, to: i32, index: usize, of: usize| from + ((to - from) as i64 * index as i64 / of as i64) as i32;
        let wanted = RECT { left: part(room.left, room.right, column, here), right: part(room.left, room.right, column + 1, here), top: part(room.top, room.bottom, row, rows), bottom: part(room.top, room.bottom, row + 1, rows) };
        place(*window, wanted);
    }
    Ok(windows.len())
}

/// Moves a window so that what can be seen of it fills this place. Windows draws an invisible edge around it.
fn place(window: HWND, wanted: RECT) {
    unsafe {
        if IsIconic(window).as_bool() || IsZoomed(window).as_bool() { let _ = ShowWindow(window, SW_SHOWNOACTIVATE); }
        // Without asking the window, because Roblox would not get smaller than its own limit.
        let set = |place: RECT| { let _ = SetWindowPos(window, None, place.left, place.top, place.right - place.left, place.bottom - place.top, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSENDCHANGING); };
        let edges = |outer: RECT| {
            let mut seen = RECT::default();
            DwmGetWindowAttribute(window, DWMWA_EXTENDED_FRAME_BOUNDS, &mut seen as *mut _ as _, size_of::<RECT>() as u32).ok()?;
            let edges = [seen.left - outer.left, seen.top - outer.top, outer.right - seen.right, outer.bottom - seen.bottom];
            edges.iter().all(|edge| (0..40).contains(edge)).then_some(edges)
        };
        let [left, top, right, bottom] = edges(area(window)).unwrap_or_default();
        set(RECT { left: wanted.left - left, top: wanted.top - top, right: wanted.right + right, bottom: wanted.bottom + bottom });
        let _ = SetWindowPos(window, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
    }
}

/// Everything in the background comes back when the app closes, because only the app can show it again. See-through windows are normal ones again.
pub fn end(players: &[Arc<Player>]) { fade(players, 100.0); for player in players { bring_back(player); } }

#[cfg(test)]
#[test]
fn grids_have_room_for_everyone() {
    for (count, expected) in [(1, (1, 1)), (2, (2, 1)), (3, (2, 2)), (4, (2, 2)), (5, (3, 2)), (9, (3, 3)), (10, (4, 3))] { assert_eq!(shape(count), expected, "{count}"); }
}
