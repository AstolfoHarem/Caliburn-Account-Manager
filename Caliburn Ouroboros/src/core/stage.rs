//! Where Roblox windows are: in a grid, or out of sight in the background.
use super::players::{self, Player};
use super::tools::{lock, pause};
use super::{Out, afk, in_use, log, problem, settings, shell};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromRect, MonitorFromWindow};
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::BOOL;

/// How large a window is in the background. Small ones are less work for the graphics card.
const SMALL: (i32, i32) = (480, 300);

/// Roblox does not want its game to be smaller. A smaller window grows to this again as soon as it is used.
const LEAST: (i32, i32) = (800, 600);

/// Where the windows in the background were before.
static BEFORE: Mutex<Option<HashMap<u32, RECT>>> = Mutex::new(None);

fn area(window: HWND) -> RECT { let mut area = RECT::default(); unsafe { let _ = GetWindowRect(window, &mut area); } area }

/// Minimized, or just opening: until that is done the window is where Windows keeps minimized ones.
fn minimized(window: HWND) -> bool { unsafe { IsIconic(window) }.as_bool() || area(window).left <= -32000 }

/// Whether a window reacts right now. Moving one that hangs would take until it is back, and hold up everything else.
pub fn answers(window: HWND) -> bool { unsafe { !IsHungAppWindow(window).as_bool() && SendMessageTimeoutW(window, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG | SMTO_BLOCK, 150, None).0 != 0 } }

fn off_screen(window: HWND) -> bool { unsafe { !IsIconic(window).as_bool() && MonitorFromRect(&area(window), MONITOR_DEFAULTTONULL).is_invalid() } }

/// Whether a window is in the background place. One from a copy of the app that was ended has its size there.
pub fn is_away(player: &Player) -> bool {
    let Some(window) = player.window().filter(|window| off_screen(*window)) else { return false };
    let place = area(window);
    lock(&BEFORE).as_ref().is_some_and(|before| before.contains_key(&player.id)) || (place.right - place.left, place.bottom - place.top) == SMALL
}

// Small windows: in the grid and after Auto Minimize

fn dpi(window: HWND) -> u32 { unsafe { GetDpiForWindow(window) }.max(96) }

/// What the frame of a normal window adds to the game, and how much of that is an edge nobody can see.
fn frame(dpi: u32) -> ((i32, i32), (i32, i32)) {
    let mut outer = RECT::default();
    let edge = unsafe {
        let _ = AdjustWindowRectExForDpi(&mut outer, WS_OVERLAPPEDWINDOW, false, WINDOW_EX_STYLE(0), dpi);
        (GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi) - 1).max(0)
    };
    ((outer.right - outer.left, outer.bottom - outer.top), (edge * 2, edge))
}

/// The size of the game that was picked. Nothing: it depends on how many windows are open.
fn picked() -> Option<(i32, i32)> {
    let number = |name, least, most| settings::number("AccountControl", name, least, most) as i32;
    (settings::get("AccountControl", "WindowSize") == "Custom").then(|| (number("WindowWidth", 200.0, 7680.0), number("WindowHeight", 150.0, 4320.0)))
}

/// The places for this many windows.
pub struct Places { pub size: (i32, i32), pub step: (i32, i32), pub columns: usize, pub rows: usize }

/// Whatever is picked stays that large, and lies over the next one when there is no room. Otherwise the windows are as large as fits next to each other, but not larger than Roblox needs.
pub fn places(count: usize, room: (i32, i32), dpi: u32, picked: Option<(i32, i32)>) -> Places {
    let (outer, edge) = frame(dpi);
    let seen = |game: (i32, i32)| (game.0 + outer.0 - edge.0, game.1 + outer.1 - edge.1);
    let least = (LEAST.0 * dpi as i32 / 96, LEAST.1 * dpi as i32 / 96);
    let (size, columns, rows) = boxes(count, room, seen(picked.unwrap_or(least)));
    let Some(picked) = picked else { return Places { size, step: size, columns, rows } };

    // Of every window at least the corner can be seen.
    const CORNER: i32 = 32;
    let fit = |wanted: i32, room: i32, count: usize| {
        let others = count as i32 - 1;
        let size = wanted.min(room - CORNER * others).max(1);
        (size, if others > 0 { size.min((room - size) / others) } else { size })
    };
    let wanted = seen(picked);
    let (used, lines) = (columns.min(count.max(1)), rows.min(count.max(1).div_ceil(columns)));
    let ((wide, right), (high, down)) = (fit(wanted.0, room.0, used), fit(wanted.1, room.1, lines));
    Places { size: (wide, high), step: (right, down), columns, rows }
}

fn screen_of(window: HWND) -> Option<RECT> {
    let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut screen) }.as_bool().then_some(screen.rcWork)
}

/// The size of a small window when this many are open, with its whole frame.
fn small(window: HWND, open: usize) -> (i32, i32) {
    let room = screen_of(window).map_or((1920, 1040), |room| (room.right - room.left, room.bottom - room.top));
    let (size, edge) = (places(open.max(1), room, dpi(window), picked()).size, frame(dpi(window)).1);
    (size.0 + edge.0, size.1 + edge.1)
}

/// A window this app made small.
struct Small {
    /// Nothing: it was minimized or in use, so it becomes small later.
    size: Option<(i32, i32)>,
    since: Instant,
    /// It was in front or minimized since then. Only that makes it grow.
    touched: bool,
    /// It has a place in the grid, so its size does not change alone.
    grid: bool,
}
static BOXES: Mutex<Option<HashMap<u32, Small>>> = Mutex::new(None);

fn count(players: &[Arc<Player>]) -> usize { players.iter().filter(|player| player.obeys() && player.window().is_some() && !is_away(player)).count() }

/// Makes a window small where it is. A minimized one is small when it opens. This does not wait for the window.
pub fn shrink(player: &Player, players: &[Arc<Player>]) {
    let Some(window) = player.window().filter(|_| !is_away(player)) else { return };
    let size = if minimized(window) { None } else { make_small(window, small(window, count(players))) };
    lock(&BOXES).get_or_insert_default().insert(player.id, Small { size, since: Instant::now(), touched: false, grid: false });
}

/// In full screen a window has no frame. Without one a small window could not be moved or closed. False when it does not answer.
fn give_frame(window: HWND) -> bool {
    unsafe {
        let style = GetWindowLongW(window, GWL_STYLE) as u32;
        if style & WS_CAPTION.0 == WS_CAPTION.0 { return true }
        if !answers(window) { return false }
        SetWindowLongW(window, GWL_STYLE, (style & !WS_POPUP.0 | WS_OVERLAPPEDWINDOW.0) as i32);
        let _ = SetWindowPos(window, None, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED);
        true
    }
}

fn make_small(window: HWND, (wide, high): (i32, i32)) -> Option<(i32, i32)> {
    unsafe {
        let mut spot = area(window);
        if IsZoomed(window).as_bool() {
            let mut place = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            if GetWindowPlacement(window, &mut place).is_ok() { spot = place.rcNormalPosition }
            let _ = ShowWindowAsync(window, SW_SHOWNOACTIVATE);
        }
        if !give_frame(window) { return None }
        // Without asking the window, because Roblox would not get smaller than its own limit.
        SetWindowPos(window, None, spot.left, spot.top, wide, high, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSENDCHANGING | SWP_ASYNCWINDOWPOS).ok()?;
    }
    Some((wide, high))
}

/// Roblox made a small window as large as it needs, which happens when it is used.
fn grew(now: (i32, i32), small: (i32, i32), dpi: u32) -> bool {
    [96, dpi].iter().any(|dpi| {
        let outer = frame(*dpi).0;
        let least = (LEAST.0 * *dpi as i32 / 96 + outer.0, LEAST.1 * *dpi as i32 / 96 + outer.1);
        now != small && (now.0 - small.0.max(least.0)).abs() <= 6 && (now.1 - small.1.max(least.1)).abs() <= 6
    })
}

/// Keeps small windows small. The one in front stays as it is, and one that was made larger or smaller by hand is left alone from then on.
fn keep_small(players: &[Arc<Player>], front: u32) {
    let count = count(players);
    lock(&BOXES).get_or_insert_default().retain(|id, small_one| {
        let Some(player) = players.iter().find(|player| player.id == *id && player.obeys()) else { return false };
        let Some(window) = player.window() else { return true };
        if minimized(window) { small_one.touched = true; return true }
        if is_away(player) || small_one.since.elapsed() < Duration::from_secs(2) { return true }

        let place = area(window);
        let now = (place.right - place.left, place.bottom - place.top);
        // It gets its size when it reacts again.
        if small_one.size.is_some_and(|size| now != size) && !answers(window) { small_one.since = Instant::now(); return true }
        if small_one.size.is_some_and(|size| now != size && !grew(now, size, dpi(window))) { return false }
        if *id == front { small_one.touched = true; return true }

        let next = match small_one.size {
            Some(size) if now != size && !small_one.touched => return true,
            Some(size) if small_one.grid => size,
            _ => small(window, count),
        };
        if now != next { (small_one.size, small_one.since) = (make_small(window, next), Instant::now()) }
        small_one.touched = false;
        true
    })
}

/// A minimized window is open for a picture right now. Nothing else moves windows meanwhile.
static PEEKING: AtomicBool = AtomicBool::new(false);
pub fn peeking() -> bool { PEEKING.load(Ordering::SeqCst) }

/// Opens a minimized window for a moment, behind the one in use and without the focus, and minimizes it again just as it was.
pub fn peek<T>(player: &Player, look: impl Fn() -> Option<T>) -> Option<T> {
    struct End;
    impl Drop for End { fn drop(&mut self) { PEEKING.store(false, Ordering::SeqCst) } }

    let window = player.window()?;
    let wait = |seconds: u64, done: &dyn Fn() -> bool| { let until = Instant::now() + Duration::from_secs(seconds); while !done() && Instant::now() < until { pause(20) } done() };
    let minimized = || unsafe { IsIconic(window) }.as_bool();
    PEEKING.store(true, Ordering::SeqCst);
    let _end = End;
    // Anti-AFK opens windows too.
    if !wait(30, &|| !afk::pressing()) { return None }
    if !minimized() { return look() }

    unsafe {
        let mut place = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        GetWindowPlacement(window, &mut place).ok()?;
        let used = GetForegroundWindow();
        let _ = ShowWindowAsync(window, SW_SHOWNOACTIVATE);
        let mut seen = None;

        if wait(2, &|| !minimized()) {
            let above = if used.is_invalid() || GetWindowLongW(used, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 { HWND_TOP } else { used };
            let _ = SetWindowPos(window, Some(above), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS);
            // Roblox does not draw while it is minimized, so it needs a moment.
            pause(700);
            let until = Instant::now() + Duration::from_millis(2500);
            loop { seen = look(); if seen.is_some() || Instant::now() > until { break } pause(200) }
        }

        // Whoever clicked it meanwhile wants to keep it open.
        if GetForegroundWindow() != window {
            place.showCmd = SW_SHOWMINNOACTIVE.0 as u32;
            place.flags |= WPF_ASYNCWINDOWPLACEMENT;
            let _ = SetWindowPlacement(window, &place);
            wait(2, &minimized);
        }
        seen
    }
}

/// How a window is moved: at once, or as soon as it reacts again when it hangs.
fn waiting(window: HWND) -> SET_WINDOW_POS_FLAGS { if answers(window) { SET_WINDOW_POS_FLAGS(0) } else { SWP_ASYNCWINDOWPOS } }

/// Puts a window next to the screens, where it keeps running but nobody sees it. Unlike a minimized one it can still get a key press without showing up.
pub fn send_away(player: &Player) -> bool {
    let Some(window) = player.window() else { return false };
    if is_away(player) { return true }
    let in_front = unsafe { GetForegroundWindow() } == window;
    let late = waiting(window);

    unsafe {
        // The size it has when it is not minimized or maximized
        let mut place = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        let known = GetWindowPlacement(window, &mut place).is_ok();
        lock(&BEFORE).get_or_insert_default().insert(player.id, if known && (minimized(window) || IsZoomed(window).as_bool()) { place.rcNormalPosition } else { area(window) });
        if IsIconic(window).as_bool() || IsZoomed(window).as_bool() { let _ = if late.0 == 0 { ShowWindow(window, SW_SHOWNOACTIVATE) } else { ShowWindowAsync(window, SW_SHOWNOACTIVATE) }; }

        let (right, top) = (GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
        let _ = SetWindowPos(window, Some(HWND_BOTTOM), right + 200, top, SMALL.0, SMALL.1, SWP_NOACTIVATE | SWP_NOSENDCHANGING | late);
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
        SetWindowPos(window, None, place.left, place.top, place.right - place.left, place.bottom - place.top, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSENDCHANGING | waiting(window)).is_ok()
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
    for window in players.iter().filter(|player| player.obeys()).filter_map(|player| player.window()) { if see_through(window).unwrap_or(255) != alpha && answers(window) { show_through(window, alpha) } }
}
/// The settings do not count for this window anymore: it can be seen again. Small ones stay where they are.
pub fn let_go(player: &Player) {
    bring_back(player);
    if let Some(window) = player.window() && see_through(window).is_some() && answers(window) { show_through(window, 255) }
}
pub fn opacity() -> f64 { settings::number("AccountControl", "Opacity", 20.0, 100.0) }

/// Accounts with this field open in the background.
pub const START_AWAY: &str = "StartInBackground";

#[derive(Default)]
struct Seen { front: u32, started: HashMap<u32, Option<Instant>>, open: usize, seen: usize, moved: Option<Instant> }
static SEEN: Mutex<Option<Seen>> = Mutex::new(None);
/// Places in the grid that are still free, because the window was in use or did not react.
static FREE: Mutex<Vec<(u32, RECT)>> = Mutex::new(Vec::new());

/// Another size was picked in the settings.
static RESIZED: AtomicBool = AtomicBool::new(false);
pub fn new_size() { RESIZED.store(true, Ordering::Relaxed) }

/// Called every second.
pub fn tick(players: &[Arc<Player>]) {
    if afk::pressing() || peeking() { return }
    fade(players, opacity());
    let front = players::in_front();
    keep_small(players, front);
    let mut seen = lock(&SEEN);
    let first = seen.is_none();
    let seen = seen.get_or_insert_default();

    // Someone who clicks a window in the taskbar wants to see it.
    if std::mem::replace(&mut seen.front, front) != front && let Some(player) = players.iter().find(|player| player.id == front) { bring_back(player); }

    // Roblox places its window itself in the beginning, so it is sent away a moment later.
    seen.started.retain(|id, _| players.iter().any(|player| player.id == *id));
    for player in players {
        let since = seen.started.entry(player.id).or_insert_with(|| if first && player.obeys() { None } else { Some(Instant::now()) });
        let Some(time) = since else { continue };
        // Without an answer it stays where it is until there is one.
        if player.window().is_none() || !player.obeys() { *time = Instant::now(); continue }
        if time.elapsed() < Duration::from_secs(3) { continue }
        *since = None;
        if player.account().is_some_and(|account| !account.field(START_AWAY).is_empty()) { send_away(player); seen.front = player.id; }
    }

    // The grid follows windows that come and go. A minimized one stays minimized, and has its place again when it is back.
    let mut open: Vec<_> = players.iter().filter(|player| player.obeys() && player.window().is_some() && !is_away(player)).cloned().collect();
    let all = open.len();
    open.retain(|player| !player.is_minimized());
    if all != seen.open || open.len() > seen.seen { seen.moved = Some(Instant::now()) }
    (seen.open, seen.seen) = (all, open.len());

    let follows = settings::on("AccountControl", "AutoGrid");
    let resized = RESIZED.swap(false, Ordering::Relaxed);
    // The one that was in use, or did not react, gets its place after that.
    lock(&FREE).retain(|(id, place)| {
        let Some(window) = players.iter().find(|player| player.id == *id && player.obeys()).and_then(|player| player.window()) else { return false };
        if in_use::using(*id) || !answers(window) { return true }
        if open.iter().any(|player| player.id == *id) { put(*id, window, *place, false) }
        false
    });

    if resized && !follows { open.retain(|player| lock(&BOXES).as_ref().and_then(|boxes| boxes.get(&player.id)).is_some_and(|small| small.grid)) }
    if resized || seen.moved.is_some_and(|time| time.elapsed() > Duration::from_secs(4)) {
        seen.moved = None;
        if (resized || !first && follows) && !open.is_empty() {
            let used = open.iter().map(|player| player.id).find(|id| in_use::in_hand(*id));
            if let Err(error) = arrange(&open, HWND(shell::owner() as _), used) { log::warn(&format!("Grid: {error}")) }
        }
    }
}

/// How large the boxes of a grid are, and how many columns and rows of them there are. With many windows they get even smaller, so everyone has room.
pub fn boxes(count: usize, room: (i32, i32), small: (i32, i32)) -> ((i32, i32), usize, usize) {
    let mut size = (small.0.min(room.0).max(1), small.1.min(room.1).max(1));
    loop {
        let (columns, rows) = ((room.0 / size.0).max(1) as usize, (room.1 / size.1).max(1) as usize);
        if columns * rows >= count || size.0 < 120 { return (size, columns, rows) }
        size = (size.0 * 19 / 20, size.1 * 19 / 20);
    }
}

/// Puts the windows next to each other as small boxes, on the screen where this window is. The ones in the background stay there.
pub fn grid(players: &[Arc<Player>], beside: HWND) -> Out<usize> { arrange(players, beside, None) }

/// Returns how many windows have a place. The one that is left out does not move, but its place stays free.
fn arrange(players: &[Arc<Player>], beside: HWND, left_out: Option<u32>) -> Out<usize> {
    let windows: Vec<(u32, HWND)> = players.iter().filter(|player| player.obeys() && !is_away(player)).filter_map(|player| Some((player.id, player.window()?))).collect();
    if windows.is_empty() { return problem("There is no Roblox window to arrange") }
    let Some(room) = screen_of(beside) else { return problem("This screen could not be read") };
    let Places { size: (wide, high), step, columns, rows } = places(windows.len(), (room.right - room.left, room.bottom - room.top), dpi(beside), picked());

    let count = windows.len();
    let mut free = vec![];
    for (index, (id, window)) in windows.into_iter().enumerate() {
        let (left, top) = (room.left + step.0 * (index % columns) as i32, room.top + step.1 * (index / columns % rows) as i32);
        let place = RECT { left, top, right: left + wide, bottom: top + high };
        if left_out == Some(id) || !answers(window) { free.push((id, place)) } else { put(id, window, place, true) }
    }
    *lock(&FREE) = free;
    Ok(count)
}

/// Gives a window its place in the grid.
fn put(id: u32, window: HWND, wanted: RECT, raise: bool) {
    let size = place(window, wanted, raise);
    lock(&BOXES).get_or_insert_default().insert(id, Small { size, since: Instant::now(), touched: false, grid: true });
}

/// Moves a window so that what can be seen of it fills this place. Windows draws an invisible edge around it. Returns its size with that edge.
fn place(window: HWND, wanted: RECT, raise: bool) -> Option<(i32, i32)> {
    unsafe {
        if IsIconic(window).as_bool() || IsZoomed(window).as_bool() { let _ = ShowWindow(window, SW_SHOWNOACTIVATE); }
        if !give_frame(window) { return None }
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
        if raise { let _ = SetWindowPos(window, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE); }
        let now = area(window);
        Some((now.right - now.left, now.bottom - now.top))
    }
}

/// Everything in the background comes back when the app closes, because only the app can show it again. See-through windows are normal ones again.
pub fn end(players: &[Arc<Player>]) { fade(players, 100.0); for player in players { bring_back(player); } }

#[cfg(test)]
#[test]
fn grids_have_room_for_everyone() {
    let room = (1920, 1040);
    let least = places(1, room, 96, None).size;
    assert!((800..=816).contains(&least.0) && (625..=640).contains(&least.1), "one window: {least:?}");
    let mut before = least;
    for count in 1..=150 {
        let Places { size: (wide, high), step, columns, rows } = places(count, room, 96, None);
        assert!(step == (wide, high) && columns * rows >= count && wide * columns as i32 <= room.0 && high * rows as i32 <= room.1, "{count}: {wide}x{high}, {columns} and {rows}");
        assert!(wide <= before.0 && high <= before.1 && ((wide, high) == least) == (count <= 2), "{count}: {wide}x{high} after {before:?}");
        before = (wide, high);
    }
    let Places { size: (wide, high), columns, rows, .. } = places(2, (400, 200), 96, None);
    assert!(columns * rows >= 2 && wide * columns as i32 <= 400 && high * rows as i32 <= 200, "a tiny screen: {wide}x{high}");

    // A picked size stays, also when there is no room. Then the windows lie over each other, but none is hidden.
    for picked in [(200, 150), (480, 300), (800, 600), (1600, 900), (7680, 4320)] {
        let one = places(1, room, 96, Some(picked)).size;
        assert!((one.0 - picked.0.min(room.0)).abs() <= 2 && (one.1 - picked.1.min(room.1)).abs() <= 40, "{picked:?}: {one:?}");
        for count in 1..=60 {
            let Places { size, step, columns, rows } = places(count, room, 96, Some(picked));
            let spots: std::collections::HashSet<_> = (0..count).map(|index| (step.0 * (index % columns) as i32, step.1 * (index / columns % rows) as i32)).collect();
            assert_eq!(spots.len(), count, "{picked:?}, {count}: one is hidden");
            assert!(spots.iter().all(|spot| spot.0 + size.0 <= room.0 && spot.1 + size.1 <= room.1), "{picked:?}, {count}: outside the screen");
            assert!(picked.0 > 1200 || size == one, "{picked:?}, {count}: {size:?} instead of {one:?}");
        }
    }
}
