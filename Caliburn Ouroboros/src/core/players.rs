//! Finds and controls Roblox windows.
use super::account::Account;
use super::accounts::{self, Login};
use super::destination::Destination;
use super::tools::{lock, pause, together};
use super::{Out, log, settings};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::Wdk::System::SystemInformation::{NtQuerySystemInformation, SYSTEM_INFORMATION_CLASS};
use windows::Wdk::System::Threading::{NtQueryInformationProcess, PROCESSINFOCLASS};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, HWND, LPARAM, RECT, STATUS_INFO_LENGTH_MISMATCH, UNICODE_STRING, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PWSTR};

/// The names Roblox uses. Tests use another program here.
pub struct Names {
    pub player: String,
    /// Runs next to every Roblox and sometimes stays behind.
    pub helper: String,
    /// Seconds without a window until Roblox counts as left behind.
    pub left_after: f64,
}

static NAMES: Mutex<Option<Names>> = Mutex::new(None);

pub fn use_names(names: Names) { *lock(&NAMES) = Some(names) }

/// Without names of its own, a test finds nothing instead of the real Roblox.
fn names() -> (String, String, f64) {
    match lock(&NAMES).as_ref() {
        Some(names) => (names.player.clone(), names.helper.clone(), names.left_after),
        None if cfg!(test) => ("CaliburnNoPlayer".into(), "CaliburnNoHelper".into(), 10.0),
        None => ("RobloxPlayerBeta".into(), "RobloxCrashHandler".into(), 10.0),
    }
}

// Processes

/// An open process. As long as it is held, Windows gives its number to no other one.
pub struct Handle(pub HANDLE);
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}
impl Drop for Handle { fn drop(&mut self) { unsafe { let _ = CloseHandle(self.0); } } }

impl Handle {
    pub fn open(id: u32, rights: PROCESS_ACCESS_RIGHTS) -> Out<Self> { Ok(Handle(unsafe { OpenProcess(rights, false, id) }?)) }
    fn ended_within(&self, milliseconds: u32) -> bool { unsafe { WaitForSingleObject(self.0, milliseconds) == WAIT_OBJECT_0 } }

    /// When it was started, and the processor time it has used since, both in steps of 100 ns.
    fn times(&self) -> Out<(u64, u64)> {
        let mut times = [FILETIME::default(); 4];
        let [made, ended, kernel, user] = &mut times;
        unsafe { GetProcessTimes(self.0, made, ended, kernel, user) }?;
        let [made, _, kernel, user] = times.map(|time| (time.dwHighDateTime as u64) << 32 | time.dwLowDateTime as u64);
        Ok((made, kernel + user))
    }

    fn started(&self) -> Out<SystemTime> { Ok(UNIX_EPOCH + Duration::from_nanos(self.times()?.0.saturating_sub(116_444_736_000_000_000) * 100)) }

    /// Windows hands this out itself, the memory of the process is not touched.
    fn command_line(&self) -> Option<String> {
        const COMMAND_LINE: PROCESSINFOCLASS = PROCESSINFOCLASS(60);
        let mut buffer = vec![0u64; 8 * 1024]; // room for the longest one, 32767 letters
        let mut size = 0;

        unsafe {
            NtQueryInformationProcess(self.0, COMMAND_LINE, buffer.as_mut_ptr() as _, size_of_val(buffer.as_slice()) as u32, &mut size).ok().ok()?;
            let text = &*(buffer.as_ptr() as *const UNICODE_STRING);
            if text.Buffer.is_null() { return None }
            Some(String::from_utf16_lossy(std::slice::from_raw_parts(text.Buffer.0, text.Length as usize / 2)))
        }
    }

    fn file(&self) -> Option<PathBuf> {
        let mut text = vec![0u16; 32 * 1024];
        let mut size = text.len() as u32;
        unsafe { QueryFullProcessImageNameW(self.0, PROCESS_NAME_WIN32, PWSTR(text.as_mut_ptr()), &mut size) }.ok()?;
        Some(String::from_utf16_lossy(&text[..size as usize]).into())
    }
}

/// Everything of Roblox that runs now, also Studio.
fn all_open() -> Vec<String> {
    let (player, helper, _) = names();
    let mut all = vec![player, helper];
    if !cfg!(test) && lock(&NAMES).is_none() { all.push("RobloxStudioBeta".into()) }
    all
}
/// Whether this is how the file of a player or its helper is called.
pub fn is_player(name: &str) -> bool { let (player, helper, _) = names(); name.eq_ignore_ascii_case(&player) || name.eq_ignore_ascii_case(&helper) }
/// Whether a player or Studio is open, also without a window. What only reports crashes doesn't count.
pub fn any_open() -> bool { let helper = names().1; all_open().iter().any(|name| *name != helper && !processes(name).is_empty()) }
/// The folders of the versions that run now.
pub fn folders_in_use() -> Vec<PathBuf> {
    let ids = all_open().into_iter().flat_map(|name| processes(&name));
    ids.filter_map(|id| Handle::open(id, PROCESS_QUERY_LIMITED_INFORMATION).ok()?.file()?.parent().map(PathBuf::from)).collect()
}

/// The numbers of all running programs with this name.
/// This runs every second, so it uses the short list of Windows 11. The long one also describes every thread and takes a hundred times longer.
pub fn processes(name: &str) -> Vec<u32> {
    static NO_SHORT: AtomicBool = AtomicBool::new(false);
    if !NO_SHORT.load(Ordering::Relaxed) {
        if let Some(found) = read_processes(name, SHORT) { return found }
        NO_SHORT.store(true, Ordering::Relaxed);
    }
    read_processes(name, LONG).unwrap_or_default()
}

/// Kind of list, and where an entry keeps the number and the name.
type Shape = (i32, usize, usize);
const SHORT: Shape = (252, 8, 32);
const LONG: Shape = (5, 80, 56);

fn read_processes(name: &str, (kind, number, text): Shape) -> Option<Vec<u32>> {
    let name: Vec<u16> = format!("{name}.exe").encode_utf16().collect();
    let same = |text: &[u16]| text.len() == name.len() && text.iter().zip(&name).all(|(a, b)| a == b || (*a < 128 && *b < 128 && (*a as u8).eq_ignore_ascii_case(&(*b as u8))));

    let mut list = vec![0u64; 8 * 1024];
    let (mut size, mut found, mut myself) = (0, vec![], false);
    unsafe {
        for _ in 0..8 {
            let answer = NtQuerySystemInformation(SYSTEM_INFORMATION_CLASS(kind), list.as_mut_ptr() as _, size_of_val(list.as_slice()) as u32, &mut size);
            if answer == STATUS_INFO_LENGTH_MISMATCH { list.resize(size as usize / 8 + 8 * 1024, 0); continue }
            if answer.is_err() { return None }

            let (start, end) = (list.as_ptr() as *const u8, size as usize);
            let mut at = 0;
            while at + 88 <= size_of_val(list.as_slice()) && at < end {
                let entry = start.add(at);
                let id = *(entry.add(number) as *const usize) as u32;
                let text = &*(entry.add(text) as *const UNICODE_STRING);
                // A name lies inside the list. Anything else is not a name.
                let first = text.Buffer.0 as *const u8;
                let whole = first >= start && first.wrapping_add(text.Length as usize) <= start.add(size_of_val(list.as_slice()));
                if whole && same(std::slice::from_raw_parts(text.Buffer.0, text.Length as usize / 2)) { found.push(id) }
                myself |= id == std::process::id();
                match *(entry as *const u32) { 0 => break, next => at += next as usize }
            }
            // This program is always running. Without it the list means something else on this Windows.
            return myself.then_some(found);
        }
    }
    None
}

/// Only for programs this app started.
pub fn end_process(id: u32) { let _ = end(id); }
fn end(id: u32) -> Out { let process = Handle::open(id, PROCESS_TERMINATE)?; Ok(unsafe { TerminateProcess(process.0, 1) }?) }

/// Waits until a process is gone, at most this long.
pub fn wait_for_end(id: u32, milliseconds: u32) { if let Ok(process) = Handle::open(id, PROCESS_SYNCHRONIZE) { process.ended_within(milliseconds); } }

// Windows

const OPEN: u8 = 0;
const BUTTON: u8 = 1;
const RULE: u8 = 2;

/// Whether the settings count for a window: nobody knows yet, it was started here, or what somebody said.
const UNKNOWN: u8 = 0;
const STARTED: u8 = 1;
const YES: u8 = 2;
const NO: u8 = 3;

/// How a title from this app begins.
pub const NAMED: &str = "Roblox - ";

/// A running Roblox.
pub struct Player {
    pub id: u32,
    pub tracker: String,
    /// Who joined with it, as its log says. Only for windows that were not started here.
    user: AtomicI64,
    /// Started here, so its games are noted. What somebody joins without this app stays out of History, play time and Discord.
    noted: AtomicBool,
    /// Whether the settings count for it.
    follows: AtomicU8,
    pub started: SystemTime,
    /// Started with Windows, only to sit in the tray.
    pub tray: bool,
    /// Where it was sent when it was started.
    pub goal: Destination,
    process: Handle,
    /// Whether it ever had a window, and when it last did.
    seen: Mutex<(bool, Instant)>,
    /// The title Roblox gave its window, and the one it has from this app.
    named: Mutex<Option<(String, String)>>,
    /// Closed by this app: with its button, or by one of its rules.
    ended: AtomicU8,
    /// The window found last, and when. It is nearly always still the same one.
    last: Mutex<Option<(isize, Instant)>>,
}

/// Nothing when this is no main window of the process that can be seen. False when it has no size: some programs show an empty helper window first.
fn main_window(window: HWND, id: u32) -> Option<bool> {
    unsafe {
        let (mut owner, mut room) = (0, RECT::default());
        GetWindowThreadProcessId(window, Some(&mut owner));
        if owner != id || !IsWindowVisible(window).as_bool() || GetWindow(window, GW_OWNER).is_ok_and(|owner| !owner.is_invalid()) { return None }
        Some(GetWindowRect(window, &mut room).is_ok() && room.right > room.left && room.bottom > room.top)
    }
}

impl Player {
    /// Going through every window of the PC takes a while and is asked for all the time, so it only happens every few seconds, or when the last one is gone.
    pub fn window(&self) -> Option<HWND> {
        struct Search { id: u32, found: Option<HWND>, real: bool }

        extern "system" fn look(window: HWND, search: LPARAM) -> BOOL {
            let search = unsafe { &mut *(search.0 as *mut Search) };
            let Some(real) = main_window(window, search.id) else { return true.into() };
            if real || search.found.is_none() { (search.found, search.real) = (Some(window), real) }
            (!real).into()
        }

        if let Some((last, _)) = lock(&self.last).filter(|last| last.1.elapsed() < Duration::from_secs(5)) && main_window(HWND(last as _), self.id) == Some(true) { return Some(HWND(last as _)) }

        let mut search = Search { id: self.id, found: None, real: false };
        unsafe { let _ = EnumWindows(Some(look), LPARAM(&mut search as *mut Search as isize)); }
        *lock(&self.last) = search.found.filter(|_| search.real).map(|window| (window.0 as isize, Instant::now()));
        search.found
    }

    /// Whether there is a window with something in it. An empty helper window comes first while Roblox is still loading.
    pub fn has_window(&self) -> bool { self.window().is_some_and(|window| main_window(window, self.id) == Some(true)) }

    /// What is written on the window right now.
    pub fn shown_title(&self) -> String {
        let Some(window) = self.window() else { return String::new() };
        let mut text = [0u16; 512];
        let length = unsafe { GetWindowTextW(window, &mut text) };
        String::from_utf16_lossy(&text[..length.max(0) as usize])
    }

    /// The title from Roblox, also when the window has a name from this app.
    pub fn title(&self) -> String {
        let shown = self.shown_title();
        match &*lock(&self.named) { Some((before, ours)) if *ours == shown => before.clone(), _ => shown }
    }

    /// Writes the name of the account on the window, or takes it off again. A title that means something else stays.
    pub fn name(&self, name: Option<&str>) {
        let Some(window) = self.window() else { return };
        let shown = self.shown_title();
        let mut named = lock(&self.named);
        // One that starts like this is left from a copy of the app that was ended.
        let before = match &*named { Some((before, ours)) if *ours == shown => before.clone(), _ if shown.starts_with(NAMED) => "Roblox".into(), _ if shown == "Roblox" => shown.clone(), _ => return };

        let next = name.unwrap_or(&before).to_string();
        // One that hangs gets it when it reacts again.
        if next != shown && !super::stage::answers(window) { return }
        if next != shown { unsafe { let _ = SetWindowTextW(window, &windows::core::HSTRING::from(&next)); } }
        *named = name.map(|name| (before, name.to_string()));
    }

    /// Processor time used so far, in steps of 100 ns.
    pub fn processor_time(&self) -> Option<u64> { self.process.times().ok().map(|times| times.1) }
    /// Whether this app closed it.
    pub fn was_ended(&self) -> bool { self.ended.load(Ordering::Relaxed) != OPEN }
    /// With a button of this app, or with the one on the window.
    pub fn closed_by_hand(&self) -> bool { self.ended.load(Ordering::Relaxed) != RULE }
    pub fn exit_code(&self) -> Option<u32> { let mut code = 0; unsafe { GetExitCodeProcess(self.process.0, &mut code) }.is_ok().then_some(code) }
    pub fn is_minimized(&self) -> bool { self.window().is_some_and(|window| unsafe { IsIconic(window) }.as_bool()) }

    /// In MB. Nothing when Windows does not tell.
    pub fn memory(&self) -> Option<u64> {
        let mut memory = PROCESS_MEMORY_COUNTERS { cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
        unsafe { K32GetProcessMemoryInfo(self.process.0, &mut memory, memory.cb) }.as_bool().then_some(memory.WorkingSetSize as u64 / 1024 / 1024)
    }

    pub fn gone(&self) -> bool { self.process.ended_within(0) }
    pub fn seconds(&self) -> f64 { self.started.elapsed().map_or(0.0, |time| time.as_secs_f64()) }
    pub fn shown(&self) -> bool { lock(&self.seen).0 }

    /// Runs without a window: in the tray, or left behind after the game was closed. One that is still starting does not count.
    pub fn idle(&self) -> bool {
        if self.window().is_some() { return false }
        let (shown, last) = *lock(&self.seen);
        let (quiet, left_after) = (last.elapsed().as_secs_f64(), names().2);
        if shown { quiet > left_after } else if self.tray { quiet > 2.0 } else { quiet > left_after && self.seconds() > 180.0 }
    }

    /// Its window was closed. From the last look at all of them, so it costs nothing.
    pub fn left(&self) -> bool { let (shown, last) = *lock(&self.seen); shown && last.elapsed().as_secs_f64() > names().2 }

    /// Whose window it is: the account it was started for, or else the one that joined with it.
    pub fn account(&self) -> Option<Login> { self.started_for().or_else(|| match self.user() { 0 => None, user => accounts::find_user(user) }) }
    pub fn started_for(&self) -> Option<Login> { if self.tracker.is_empty() { None } else { accounts::all().into_iter().find(|account| account.read(|data| data.tracker == self.tracker)) } }
    pub fn belongs_to(&self, account: &Account) -> bool { self.user() == account.user_id || !self.tracker.is_empty() && account.read(|data| data.tracker == self.tracker) }
    pub fn user(&self) -> i64 { self.user.load(Ordering::Relaxed) }
    pub fn noted(&self) -> bool { self.noted.load(Ordering::Relaxed) }
    pub fn note(&self) { self.noted.store(true, Ordering::Relaxed) }
    pub fn stop_noting(&self) -> bool { self.noted.swap(false, Ordering::Relaxed) }
    fn followed(&self) -> u8 {
        let known = self.follows.load(Ordering::Relaxed);
        if known != UNKNOWN || self.started_for().is_none() { return known }
        self.follows.store(STARTED, Ordering::Relaxed);
        STARTED
    }
    /// Whether the settings count for it: it was started here, or somebody said yes.
    pub fn obeys(&self) -> bool { matches!(self.followed(), STARTED | YES) }
    /// Opened without this app.
    pub fn outside(&self) -> bool { self.followed() != STARTED }
    pub fn unanswered(&self) -> bool { self.followed() == UNKNOWN }
    /// Somebody said no, or nobody answered.
    pub fn left_out(&self) -> bool { self.followed() == NO }
    pub fn answer(&self, yes: bool) { if self.outside() { self.follows.store(if yes { YES } else { NO }, Ordering::Relaxed) } }
    pub fn ask_again(&self) { if self.outside() { self.follows.store(UNKNOWN, Ordering::Relaxed) } }
    /// The one before.
    pub fn set_user(&self, user: i64) -> i64 { self.user.swap(user, Ordering::Relaxed) }

    /// One in the background place is out of sight already.
    pub fn minimize(&self) -> bool { self.window().is_some_and(|window| unsafe { !IsIconic(window).as_bool() && !super::stage::is_away(self) && ShowWindowAsync(window, SW_MINIMIZE).as_bool() }) }

    pub fn show(&self) -> bool {
        let Some(window) = self.window() else { return false };
        super::stage::bring_back(self);
        unsafe {
            if IsIconic(window).as_bool() { let _ = ShowWindowAsync(window, SW_RESTORE); }
            SetForegroundWindow(window).as_bool()
        }
    }

    /// Closes the window first, so the game notices the player left, and ends the process if that did not help.
    pub fn close(&self) {
        self.ended.store(BUTTON, Ordering::Relaxed);
        for _ in 0..2 {
            if self.gone() { break }
            if let Some(window) = self.window() { unsafe { if GetWindowLongW(window, GWL_STYLE) as u32 & WS_DISABLED.0 == 0 { let _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)); } } }
            self.process.ended_within(250);
        }

        if !self.gone() && let Err(error) = end(self.id) && !self.gone() { log::warn(&format!("Roblox {} could not be closed: {error}", self.id)) }
        self.wait(3000);
    }

    pub fn kill(&self, reason: &str) {
        self.ended.store(RULE, Ordering::Relaxed);
        log::info(&format!("Closing Roblox {}: {reason}", self.id));
        if let Err(error) = end(self.id) { log::warn(&format!("Roblox {} could not be closed: {error}", self.id)) }
    }

    pub fn wait(&self, milliseconds: u32) -> bool { self.process.ended_within(milliseconds) }
}

// All of them

#[derive(Default)]
struct Known { players: HashMap<u32, Arc<Player>>, helpers: HashSet<u32> }

static KNOWN: Mutex<Option<Known>> = Mutex::new(None);
/// As if the app had just been started.
#[cfg(test)]
pub fn forget() { *lock(&KNOWN) = None }

/// Every Roblox that plays or is about to. One that only sits in the tray is left out.
pub fn all() -> Vec<Arc<Player>> { let mut players = every(); players.retain(|player| !player.tray || player.shown()); players }

/// Every Roblox, also the ones without a window.
pub fn every() -> Vec<Arc<Player>> {
    let name = names().0;
    let mut known = lock(&KNOWN);
    let Known { players, helpers } = known.get_or_insert_default();
    let running = processes(&name);

    players.retain(|id, player| running.contains(id) && !player.gone());
    helpers.retain(|id| running.contains(id));

    for id in running {
        if players.contains_key(&id) || helpers.contains(&id) { continue }

        // Roblox starts a second, protected process. Touching it would kick the player.
        let Ok(process) = Handle::open(id, PROCESS_QUERY_INFORMATION | PROCESS_SYNCHRONIZE) else { helpers.insert(id); continue };
        let Ok(started) = process.started() else { helpers.insert(id); continue };
        if process.ended_within(0) { continue }
        let command = process.command_line().unwrap_or_default();

        if command.is_empty() || command.starts_with(r"\??\") {
            if started.elapsed().is_ok_and(|time| time.as_secs() > 5) { helpers.insert(id); }
            continue;
        }

        players.insert(id, Arc::new(Player { id, tracker: tracker_of(&command), user: AtomicI64::new(0), noted: AtomicBool::new(false), follows: AtomicU8::new(UNKNOWN), goal: Destination::of_command(&command), started, tray: command.to_lowercase().contains("--launch-to-tray"), process, seen: Mutex::new((false, Instant::now())), named: Mutex::new(None), ended: AtomicU8::new(OPEN), last: Mutex::new(None) }));
    }

    for player in players.values() { if player.window().is_some() { *lock(&player.seen) = (true, Instant::now()) } }

    let mut found: Vec<_> = players.values().cloned().collect();
    found.sort_by_key(|player| player.started);
    found
}

/// New Roblox versions pass the whole link, old ones used -b.
pub fn tracker_of(command: &str) -> String { regex!(r"(?i)(?:browsertrackerid:|(?:^|\s)-b\s+)(\d+)").captures(command).map(|found| found[1].to_string()).unwrap_or_default() }

pub fn of(account: &Account) -> Vec<Arc<Player>> { every().into_iter().filter(|player| player.belongs_to(account)).collect() }

pub fn close(players: &[Arc<Player>]) { together(players, |player| player.close()); }

/// The window that is in use right now.
pub fn focused() -> HWND {
    #[cfg(test)]
    if let Some(said) = *lock(&SAID_WINDOW) { return HWND(said as _) }
    unsafe { GetForegroundWindow() }
}
#[cfg(test)]
pub static SAID_WINDOW: Mutex<Option<isize>> = Mutex::new(None);
/// A hidden desktop has no window in front, so the checks say which one it is.
#[cfg(test)]
pub static SAID: Mutex<Option<u32>> = Mutex::new(None);

/// The program of the window that is in use.
pub fn in_front() -> u32 {
    #[cfg(test)]
    if let Some(said) = *lock(&SAID) { return said }
    let mut owner = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut owner)); }
    owner
}

/// Ends every Roblox process: windows, the tray, and anything left behind. Studio is not touched.
pub fn close_all() -> Value {
    let players = every();
    let windows = players.iter().filter(|player| player.window().is_some()).count();
    let folder = |process: &Handle| Some(process.file()?.parent()?.to_path_buf());
    let folders: Vec<_> = players.iter().filter_map(|player| folder(&player.process)).map(|folder| folder.to_string_lossy().to_lowercase()).collect();

    close(&players);

    // The protected second process, and crash handlers that belong to the player. Studio has the same one in its own folder.
    let (player, helper, _) = names();
    let belongs = |id: &u32| Handle::open(*id, PROCESS_QUERY_LIMITED_INFORMATION).ok().and_then(|process| folder(&process)).is_some_and(|folder| folders.contains(&folder.to_string_lossy().to_lowercase()) || folder.join(format!("{player}.exe")).exists());
    let rest: Vec<_> = processes(&player).into_iter().chain(processes(&helper).into_iter().filter(belongs)).collect();
    let mut left = players.len() - windows;

    for id in rest {
        let waiting = Handle::open(id, PROCESS_SYNCHRONIZE);
        match end(id) {
            Ok(()) => { left += 1; if let Ok(process) = waiting { process.ended_within(3000); } }
            Err(error) => log::warn(&format!("{id} could not be closed: {error}")),
        }
    }

    let still = every().len();
    log::info(&format!("Closed every Roblox: {windows} windows, {left} without one{}", if still > 0 { format!(", {still} still running") } else { String::new() }));
    json!({ "windows": windows, "left": left, "still": still })
}

// Window positions

const POSITION: [&str; 4] = ["Window_Position_X", "Window_Position_Y", "Window_Width", "Window_Height"];

pub fn remember_position(player: &Player) {
    let (Some(account), Some(window)) = (player.account(), player.window()) else { return };
    let mut area = RECT::default();
    unsafe { if IsIconic(window).as_bool() || GetWindowRect(window, &mut area).is_err() || super::stage::is_away(player) || super::stage::peeking() { return } }

    let values = [area.left, area.top, area.right - area.left, area.bottom - area.top].map(|value| value.to_string());
    let changed = account.edit(|data| {
        let changed = POSITION.iter().zip(&values).any(|(name, value)| data.field(name) != *value);
        for (name, value) in POSITION.iter().zip(&values) { data.set_field(name, value) }
        changed
    });
    if changed { accounts::save() }
}

pub fn restore_position(account: &Account) {
    if !settings::on("Watcher", "SaveWindowPositions") { return }
    let saved: Vec<i32> = POSITION.iter().filter_map(|name| account.field(name).parse().ok()).collect();
    let [x, y, width, height] = saved[..] else { return };
    let until = Instant::now() + Duration::from_secs(45);

    while Instant::now() < until {
        if let Some(window) = of(account).last().and_then(|player| player.window()).filter(|window| super::stage::answers(*window)) { unsafe { let _ = MoveWindow(window, x, y, width, height, true); } return }
        pause(350);
    }
}

#[cfg(test)]
#[test]
fn both_lists_find_this_program() {
    // The checks themselves are running, and both lists have to say so.
    let own = std::env::current_exe().unwrap().file_stem().unwrap().to_string_lossy().into_owned();
    assert!(processes(&own.to_uppercase()).contains(&std::process::id()));
    for shape in [SHORT, LONG] { assert!(read_processes(&own, shape).unwrap().contains(&std::process::id()), "{shape:?}") }
    assert_eq!(read_processes("explorer", SHORT), read_processes("explorer", LONG));
    assert_eq!(processes("NothingHasThisName"), vec![0u32; 0]);
}
