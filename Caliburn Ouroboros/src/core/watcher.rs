//! Watches running Roblox windows and closes the ones that got stuck: back in the home menu, disconnected,
//! using too little memory or showing the wrong title. Also remembers window positions.
use super::account_control::{lines, open_log, player_logs, user_in};
use super::players::{self, Player};
use super::shell::{self, Program};
use super::tools::{lock, reading_time};
use super::{Fail, Out, log, paths, problem, settings};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

#[derive(Default)]
struct State { existing: Option<HashSet<u32>>, readers: HashMap<u32, Reader>, next_scan: Option<Instant>, next_read: Option<Instant> }

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn on(name: &str) -> bool { settings::on("Watcher", name) }
fn number(name: &str, minimum: f64, maximum: f64) -> f64 { settings::number("Watcher", name, minimum, maximum) }
pub fn running() -> bool { on("Enabled") }

/// Called several times a second; does its work at the intervals from the settings.
pub fn tick(players: &[Arc<Player>]) {
    let mut state = lock(&STATE);
    let state = state.get_or_insert_default();

    if !running() {
        if state.existing.take().is_some() { state.readers.clear() }
        return;
    }

    state.existing.get_or_insert_with(|| players.iter().map(|player| player.id).collect());
    let now = Instant::now();

    if state.next_scan.is_none_or(|next| now >= next) {
        state.next_scan = Some(now + Duration::from_secs_f64(number("ScanInterval", 1.0, 3600.0)));
        scan(state, players);
    }

    if state.next_read.is_none_or(|next| now >= next) {
        state.next_read = Some(now + Duration::from_secs_f64(number("ReadInterval", 50.0, 60_000.0) / 1000.0));
        let until = reading_time();
        for reader in state.readers.values_mut() { reader.read(until) }
    }
}

fn scan(state: &mut State, players: &[Arc<Player>]) {
    let focused = players::focused();
    state.readers.retain(|id, _| players.iter().any(|player| player.id == *id && player.obeys()));

    for player in players.iter().filter(|player| player.obeys()) {
        let settled = player.seconds() > 30.0;
        if settled && on("SaveWindowPositions") { players::remember_position(player) }

        if on("IgnoreExistingProcesses") && state.existing.as_ref().is_some_and(|existing| existing.contains(&player.id)) { continue }
        if player.window() == Some(focused) { continue } // never touch the window in use

        if settled {
            let least = number("MemoryLowValue", 1.0, 100_000.0) as u64;
            if on("CloseRbxMemory") && let Some(memory) = player.memory() && memory < least { player.kill(&format!("uses {memory} MB, less than {least}")); continue }

            let (title, expected) = (player.title(), settings::get("Watcher", "ExpectedWindowTitle"));
            if on("CloseRbxWindowTitle") && title != expected { player.kill(&format!("title is \"{title}\", not \"{expected}\"")); continue }
        }

        state.readers.entry(player.id).or_insert_with(|| Reader::new(player.clone()));
    }
}

// Handle.exe, the way the original found logs. Only used when the log can't be found by its time.

/// Microsoft does not let others pass Handle on, so it is not in a release and everyone gets it from there.
const HANDLE_PAGE: &str = "https://learn.microsoft.com/sysinternals/downloads/handle";
fn tools() -> PathBuf { paths::app().join("Tools") }
/// The zip has one for each kind of Windows.
fn handle_tool() -> Option<PathBuf> { ["handle64.exe", "handle.exe"].map(|name| tools().join(name)).into_iter().find(|file| file.is_file()) }
/// What is still to do: "missing", "terms", or nothing: "ready".
pub fn handle_state() -> &'static str { if handle_tool().is_none() { "missing" } else if handle_accepted() { "ready" } else { "terms" } }

pub fn handle_accepted() -> bool {
    const KEY: &str = r"SOFTWARE\Sysinternals\Handle";
    shell::user_number(KEY, "EulaAccepted") == Some(1) || shell::user_text(KEY, "EulaAccepted").as_deref() == Some("1")
}

/// Opens the page to download it and the folder it belongs into. Later Handle itself, so the person can read and accept its terms.
pub fn open_handle() -> Out {
    if let Some(tool) = handle_tool() { return if handle_accepted() { Ok(()) } else { shell::start(&Program { file: tool.to_string_lossy().into(), ..Default::default() }) } }
    std::fs::create_dir_all(tools())?;
    shell::open(HANDLE_PAGE)?;
    shell::open(&tools().to_string_lossy())
}

// Logs

/// The log of a window. Its name carries the time it was made, which is a few seconds after the window started.
pub fn log_of(player: &Player) -> Option<PathBuf> { log_without(player, &[], false) }

/// Who wrote a log: a program that still runs, one that is gone, or Windows does not say.
enum Writer { Running(u32), Gone, Hidden }

/// Every line names the thread that wrote it, and the first one comes from the thread that lives as long as the program. So Windows knows whose log it is.
fn writer(file: &Path) -> Writer {
    use windows::Win32::Foundation::{ERROR_INVALID_PARAMETER, FILETIME};
    use windows::Win32::System::Threading::{GetProcessIdOfThread, GetThreadTimes, OpenThread, THREAD_QUERY_LIMITED_INFORMATION};

    let Some(first) = lines(file).next() else { return Writer::Gone };
    let Some(found) = regex!(r"^(\d{4}-[\dT:.\-]+Z),[\d.]+,([0-9a-fA-F]{1,8}),").captures(&first) else { return Writer::Hidden };
    let (Ok(written), Ok(id)) = (chrono::DateTime::parse_from_rfc3339(&found[1]), u32::from_str_radix(&found[2], 16)) else { return Writer::Hidden };

    unsafe {
        let thread = match OpenThread(THREAD_QUERY_LIMITED_INFORMATION, false, id) {
            Ok(thread) => windows::core::Owned::new(thread),
            Err(error) => return if error.code() == ERROR_INVALID_PARAMETER.to_hresult() { Writer::Gone } else { Writer::Hidden },
        };
        let mut times = [FILETIME::default(); 4];
        let [made, ended, kernel, user] = &mut times;
        if GetThreadTimes(*thread, made, ended, kernel, user).is_err() { return Writer::Hidden }

        // The numbers are used again. A thread that is younger than the line did not write it.
        let made = (u64::from(made.dwHighDateTime) << 32 | u64::from(made.dwLowDateTime)) as f64 / 1e7 - 11_644_473_600.0;
        if made > written.timestamp_millis() as f64 / 1000.0 + 0.5 { return Writer::Gone }
        match GetProcessIdOfThread(*thread) { 0 => Writer::Hidden, program => Writer::Running(program) }
    }
}

/// The same, without the ones that turned out to be wrong. `sure`: only the log this window wrote for certain, as long as Windows can say it.
fn log_without(player: &Player, wrong: &[PathBuf], sure: bool) -> Option<PathBuf> {
    let seconds = |time: SystemTime| time.duration_since(SystemTime::UNIX_EPOCH).map_or(0.0, |time| time.as_secs_f64());
    let started = seconds(player.started);

    let mut found: Vec<_> = player_logs().into_iter().filter(|file| !paths::file_name(file).contains("CrashHandler")).filter_map(|file| {
        let after = made_at(&file)? - started;
        (!wrong.contains(&file) && (-2.0..40.0).contains(&after)).then_some((after, file))
    }).collect();
    found.sort_by(|one, other| one.0.total_cmp(&other.0));

    // Each start also leaves a tiny log of a helper, and other windows may have opened at the same moment.
    let any = !found.is_empty();
    let mut own = None;
    found.retain(|(_, file)| own.is_none() && match writer(file) {
        Writer::Running(id) => { if id == player.id { own = Some(file.clone()) } false }
        Writer::Gone => !sure,
        Writer::Hidden => true,
    });
    if own.is_some() { return own }

    // Without that, read who joined instead of guessing.
    if found.len() > 1 && let Some(account) = player.account()
        && let Some(own) = found.iter().find(|(_, file)| lines(file).find_map(|line| user_in(&line)) == Some(account.user_id))
    {
        return Some(own.1.clone());
    }

    if !found.is_empty() { return Some(found.swap_remove(0).1) }
    if handle_accepted() && !(sure && any) { ask_handle(player).filter(|file| !wrong.contains(file)) } else { None }
}

/// Seconds since 1970.
fn made_at(file: &Path) -> Option<f64> {
    let name = paths::file_name(file);
    let written = regex!(r"_(\d{8}T\d{6})Z_").captures(&name).and_then(|time| chrono::NaiveDateTime::parse_from_str(&time[1], "%Y%m%dT%H%M%S").ok());
    if let Some(time) = written { return Some(time.and_utc().timestamp() as f64) }
    Some(std::fs::metadata(file).ok()?.created().ok()?.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_secs_f64())
}

fn ask_handle(player: &Player) -> Option<PathBuf> {
    use std::os::windows::process::CommandExt;
    const NO_WINDOW: u32 = 0x0800_0000;
    let mut tool = std::process::Command::new(handle_tool()?).args(["-nobanner", "-p", &player.id.to_string()]).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).creation_flags(NO_WINDOW).spawn().ok()?;
    let mut output = tool.stdout.take()?;
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || { let mut text = vec![]; let _ = output.read_to_end(&mut text); send.send(text) });

    let Ok(text) = receive.recv_timeout(Duration::from_secs(6)) else { let _ = tool.kill(); return None };
    let _ = tool.wait();
    let name = regex!(r"\\logs\\([\d+.]+_\w+_Player_\w+_last\.log)").captures(&String::from_utf8_lossy(&text))?[1].to_string();
    Some(paths::roblox_data().join("logs").join(name)).filter(|file| file.exists())
}

/// Opens the logs of the running windows, or the folder when nothing runs.
pub fn open_logs() -> Out<usize> {
    let mut logs: Vec<_> = players::all().iter().filter_map(|player| log_of(player)).collect();
    logs.sort();
    logs.dedup();

    for log in &logs { shell::start(&Program { file: "notepad.exe".into(), arguments: format!("\"{}\"", log.display()), ..Default::default() })? }

    if logs.is_empty() {
        let folder = paths::roblox_data().join("logs");
        if !folder.is_dir() { return problem("Roblox has no logs yet") }
        shell::open(&folder.to_string_lossy())?;
    }

    Ok(logs.len())
}

/// Looking for the log takes a moment, so it happens on another thread.
#[derive(Default)]
struct Found { looking: bool, file: Option<(File, PathBuf)> }

/// Reads what is new in the log of one window.
pub struct Follower { player: Arc<Player>, found: Arc<Mutex<Found>>, file: Option<(File, PathBuf)>, rest: Vec<u8>, tries: u32, next_try: Instant, wrong: Vec<PathBuf> }

const BLOCK: u64 = 256 * 1024;
/// So many tries wait for the log that is this window's for certain. After that the best guess counts.
pub static SURE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(20);
fn sure() -> u32 { SURE.load(std::sync::atomic::Ordering::Relaxed) }

impl Follower {
    pub fn new(player: Arc<Player>) -> Self { Follower { player, found: Default::default(), file: None, rest: vec![], tries: 0, next_try: Instant::now(), wrong: vec![] } }
    pub fn found(&self) -> bool { self.file.is_some() }
    pub fn path(&self) -> Option<&Path> { self.file.as_ref().map(|(_, path)| path.as_path()) }

    /// The log belongs to another window. The next one is looked for right away.
    pub fn is_wrong(&mut self) {
        if let Some((_, path)) = self.file.take() { log::info(&format!("{} is not the log of Roblox {}", paths::file_name(&path), self.player.id)); self.wrong.push(path) }
        self.rest.clear();
        (self.tries, self.next_try) = (sure(), Instant::now());
    }

    /// The next lines, or nothing when there are none yet. A log can be many megabytes, so they come in blocks: ask until nothing is left.
    pub fn read(&mut self) -> Option<String> {
        if self.file.is_none() { self.file = lock(&self.found).file.take() }
        let Some((file, _)) = &mut self.file else { self.find(); return None };

        loop {
            let count = file.by_ref().take(BLOCK).read_to_end(&mut self.rest).unwrap_or_else(|error| { log::warn(&format!("The log of Roblox {} could not be read: {error}", self.player.id)); 0 });
            if count == 0 { self.rest.shrink_to(8 * 1024); return None }
            // The rest never holds a whole line, so only the new part can end one.
            let Some(end) = self.rest[self.rest.len() - count..].iter().rposition(|byte| *byte == b'\n').map(|end| self.rest.len() - count + end) else { continue };
            let text = String::from_utf8_lossy(&self.rest[..end]).into_owned();
            self.rest.drain(..=end);
            return Some(text)
        }
    }

    fn find(&mut self) {
        if self.tries > sure() + 20 || Instant::now() < self.next_try || std::mem::replace(&mut lock(&self.found).looking, true) { return }
        self.tries += 1;
        self.next_try = Instant::now() + Duration::from_millis(1500);
        let (player, found, wrong, sure) = (self.player.clone(), self.found.clone(), self.wrong.clone(), self.tries <= sure());

        std::thread::spawn(move || {
            let look = || -> Out<Option<(File, PathBuf)>> {
                let Some(file) = log_without(&player, &wrong, sure) else { return Ok(None) };
                let open = open_log(&file)?;
                log::info(&format!("Watching Roblox {} with {}", player.id, paths::file_name(&file)));
                Ok(Some((open, file)))
            };

            let file = super::ui::guarded(look).unwrap_or_else(|error: Fail| { log::warn(&format!("No log for Roblox {}: {error}", player.id)); None });
            *lock(&found) = Found { looking: false, file };
        });
    }
}

/// Follows one log and decides when its window should be closed.
struct Reader {
    player: Arc<Player>,
    log: Follower,
    disconnected: Instant,
    connected: bool,
    paused: bool,
    closing: bool,
    model: Option<String>,
    last: String,
}

impl Reader {
    fn new(player: Arc<Player>) -> Self {
        let now = Instant::now();
        Reader { log: Follower::new(player.clone()), player, disconnected: now + Duration::from_secs(90), connected: false, paused: false, closing: false, model: None, last: String::new() }
    }

    fn read(&mut self, until: Instant) {
        if self.closing { return }

        let (timeout, without) = (number("NoConnectionTimeout", 0.0, 100_000.0), self.disconnected.elapsed().as_secs_f64());
        if on("ExitIfNoConnection") && timeout > 0.0 && !self.connected && without > timeout { return self.close(&format!("no connection for {without:.0} seconds")) }

        while let Some(new) = self.log.read() {
            for line in new.split('\n') { self.line(line); if self.closing { return } }
            // The rest of a long log comes at the next look.
            if Instant::now() > until { return }
        }
    }

    fn line(&mut self, line: &str) {
        // Most lines are about other things.
        if !regex!("! Joining game|Sending disconnect|UGCGameController|SurfaceController|returnToLuaApp").is_match(line) { return self.last.clear() }

        let start = || {
            let found = regex!(r"\[FLog::UGCGameController\] UGCGameController, initialized DataModel\((\w+)\)|\[FLog::SurfaceController\] SurfaceController\[_:1\]::start dataModel\((\w+)\)").captures(line)?;
            Some(found.get(1).or(found.get(2))?.as_str().to_string())
        };
        let model = |pattern: &regex::Regex, line: &str| pattern.captures(line).map(|found| found[1].to_string());

        if regex!(r"\[FLog::Output\] ! Joining game '[\w\-]{36}' place \d+ at").is_match(line) { self.connected = true }
        else if regex!(r"\[FLog::Network\] Sending disconnect with reason: \d+").is_match(line) { self.connected = false; self.disconnected = Instant::now() }
        else if self.model.is_none() && let Some(new) = start() { self.model = Some(new); self.paused = false }
        else if self.model.is_some() && model(regex!(r"\[FLog::SurfaceController\] SurfaceController\[_:1\]::pause dataModel\((\w+)\)"), line) == self.model { self.paused = true }
        else if regex!(r"\[FLog::SingleSurfaceApp\] returnToLuaApp: \.\.\. App (not yet|has been) initialized, returning from game").is_match(line) {
            // Teleports pass through here too. Only a game that was really left counts.
            let stopped = model(regex!(r"\[FLog::UGCGameController\] UGCGameController::leave \(blocking:\d+\) dataModel\((\w+)\)"), &self.last);
            let left = !on("VerifyDataModel") || self.paused || stopped.is_some() && stopped == self.model;

            if left {
                self.model = None;
                if on("ExitOnBeta") { self.close("back in the home menu") }
            }
        }
        else if self.paused && on("VerifyDataModel") && regex!(r"\[FLog::SurfaceController\] SurfaceController\[_:1\]::stop").is_match(line) { self.model = None }

        self.last = line.into();
    }

    fn close(&mut self, reason: &str) {
        self.closing = true;
        self.player.kill(reason);
    }
}
