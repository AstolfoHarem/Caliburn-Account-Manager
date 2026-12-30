//! Finds the installed Roblox and prepares its settings: the frame rate, and a ClientAppSettings.json the user picked.
use super::account::Account;
use super::tools::lock;
use super::{Out, accounts, log, paths, players, problem, settings, shell};
use serde_json::{Map, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime};

static GATE: Mutex<()> = Mutex::new(());
/// The folders Windows opens Roblox links with. Tests replace this.
static REGISTERED: Mutex<fn() -> Vec<PathBuf>> = Mutex::new(registered);

fn registered() -> Vec<PathBuf> {
    [r"roblox-player\shell\open\command", r"roblox\DefaultIcon"].into_iter().filter_map(folder_of).collect()
}
fn folder_of(key: &str) -> Option<PathBuf> { Some(Path::new(regex!("(?i)\"?([^\"]+?\\.exe)").captures(&shell::class_text(key)?)?.get(1)?.as_str()).parent()?.to_path_buf()) }

pub fn register_with(folders: fn() -> Vec<PathBuf>) { *lock(&REGISTERED) = folders }

/// The folders of the player and of Studio that Windows starts.
pub fn registered_folders() -> Vec<PathBuf> {
    let mut all = (*lock(&REGISTERED))();
    if !paths::own_roblox() { all.extend(folder_of(r"roblox-studio\shell\open\command")) }
    all
}

/// The folder of the installed player. An empty version means any.
pub fn roblox_folder(version: Option<&str>) -> Option<PathBuf> {
    let folders = paths::roblox_versions();
    if let Some(version) = version.filter(|version| !version.is_empty()) { return folders.iter().map(|folder| folder.join(version)).find(|folder| is_player(folder)) }

    let registered = *lock(&REGISTERED);
    if let Some(folder) = registered().into_iter().find(|folder| is_player(folder)) { return Some(folder) }

    let installed = folders.iter().filter_map(|folder| fs::read_dir(folder).ok()).flatten().flatten().map(|entry| entry.path()).filter(|folder| is_player(folder));
    installed.max_by_key(|folder| fs::metadata(folder).and_then(|folder| folder.modified()).ok())
}

fn is_player(folder: &Path) -> bool { paths::file_name(folder).starts_with("version-") && folder.join("RobloxPlayerBeta.exe").is_file() }

pub fn apply() -> Out {
    let _one = lock(&GATE);
    // With limits for single accounts it is written right before each start instead.
    if !anyone_limited() { let _turn = Turn::take(); if let Err(error) = frame_rate() { log::error("The frame rate could not be written", &error) } }

    let own = settings::get("General", "CustomClientSettings");
    let own = Path::new(&own);
    if !own.is_file() { return Ok(()) }

    let Some(player) = roblox_folder(None) else { log::warn("Client settings skipped, Roblox was not found"); return Ok(()) };
    let folder = player.join("ClientSettings");
    fs::create_dir_all(&folder)?;
    Ok(fs::copy(own, folder.join("ClientAppSettings.json")).map(|_| ())?)
}

/// The file where Roblox itself keeps what is picked in its menu. Its name ends with a number that grows with new versions.
pub fn roblox_settings() -> Option<PathBuf> {
    let files = fs::read_dir(paths::roblox_data()).into_iter().flatten().flatten().map(|entry| entry.path());
    let numbered = files.filter_map(|file| Some((regex!(r"(?i)^GlobalBasicSettings_(\d+)\.xml$").captures(&paths::file_name(&file))?[1].parse::<u32>().ok()?, file)));
    numbered.max_by_key(|file| file.0).map(|file| file.1)
}

/// Since September 2025 Roblox ignores the frame rate in ClientAppSettings.json, so it is written where its own menu keeps it.
/// Roblox reads it when it starts. Turned off, the value from before comes back.
fn frame_rate() -> Out {
    let (on, before) = (settings::on("General", "UnlockFPS"), settings::get("General", "FpsBefore"));
    if !on && before.is_empty() { return Ok(()) }

    let Some(file) = roblox_settings() else { if on { log::warn("The frame rate was not set, Roblox has no settings yet") } return Ok(()) };
    let Some(found) = read_rate(&file)? else { log::warn("The frame rate was not set, Roblox keeps it somewhere else now"); return Ok(()) };

    if on && before.is_empty() { settings::set("General", "FpsBefore", &found) }
    write_usual(&file)?;
    if !on { settings::set("General", "FpsBefore", "") }
    Ok(())
}

/// The frame rate from the settings, for every account without its own.
fn everyone() -> String { (settings::number("General", "MaxFPSValue", 1.0, 9999.0) as i64).to_string() }

fn entry() -> &'static regex::Regex { regex!(r#"(<int name="FramerateCap">)\s*(-?\d+)\s*(</int>)"#) }
fn read_rate(file: &Path) -> Out<Option<String>> { Ok(entry().captures(&paths::read_text(file)?).map(|found| found[2].to_string())) }
fn write_rate(file: &Path, rate: &str) -> Out {
    let text = paths::read_text(file)?;
    if entry().captures(&text).is_none_or(|found| &found[2] == rate) { return Ok(()) }
    // In one step: everything a person set in Roblox is in this file, and a Roblox that starts now must not read half of it.
    if fs::metadata(file)?.permissions().readonly() { log::warn("The frame rate was not set, the settings of Roblox are read-only"); return Ok(()) }
    let whole = file.with_extension("caliburn");
    fs::write(&whole, entry().replace(&text, format!("${{1}}{rate}${{3}}")).as_bytes())?;

    for attempt in 0.. {
        match fs::rename(&whole, file) {
            Ok(()) => break,
            // Somebody has it open for a moment.
            Err(_) if attempt < 10 => std::thread::sleep(Duration::from_millis(50)),
            Err(error) => { let _ = fs::remove_file(&whole); return Err(error.into()) }
        }
    }
    Ok(())
}

// A limit for one account. All Roblox windows share one file, and each reads it only when it starts.
// So the accounts start in turns: its limit is written, its Roblox reads it, and what was there before comes back.

/// The most frames a second for this account. Without it the one from the settings counts.
pub const FPS: &str = "FpsLimit";
pub fn fps_of(account: &Account) -> Option<u32> { account.field(FPS).trim().parse().ok().filter(|limit| (1..=9999).contains(limit)) }
fn anyone_limited() -> bool { accounts::all().iter().any(|account| fps_of(account).is_some()) }

static BUSY: Mutex<bool> = Mutex::new(false);
static FREE: Condvar = Condvar::new();
/// The limits written since the app is open. A Roblox can write its own one back at any time.
static WRITTEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// While it lasts, no other account reads or writes the frame rate.
pub struct Turn { wrote: bool }

impl Turn {
    fn take() -> Self {
        let mut busy = lock(&BUSY);
        while *busy { busy = FREE.wait(busy).unwrap_or_else(|broken| broken.into_inner()) }
        *busy = true;
        Turn { wrote: false }
    }
    fn try_take() -> Option<Self> { let mut busy = lock(&BUSY); if *busy { return None } *busy = true; Some(Turn { wrote: false }) }
}

impl Drop for Turn {
    fn drop(&mut self) {
        if self.wrote && let Err(error) = roblox_settings().map_or(Ok(()), |file| write_usual(&file)) { log::error("The frame rate could not be put back", &error) }
        *lock(&BUSY) = false;
        FREE.notify_one()
    }
}

/// Nothing when no account has its own limit. Nobody has to wait for anybody then.
pub fn turn() -> Option<Turn> { anyone_limited().then(Turn::take) }

/// What the file says while no limited account starts.
fn usual() -> String { if settings::on("General", "UnlockFPS") { everyone() } else { settings::get("General", "FpsBefore") } }

fn write_usual(file: &Path) -> Out {
    write_rate(file, &usual())?;
    settings::set("General", "FpsWritten", &if settings::on("General", "UnlockFPS") { everyone() } else { String::new() });
    Ok(())
}

/// Whether this is the limit of an account, and not something a person picked in the menu of Roblox.
fn is_ours(rate: &str) -> bool { settings::get("General", "FpsWritten") == rate || lock(&WRITTEN).iter().any(|written| written == rate) || accounts::all().iter().any(|account| fps_of(account).is_some_and(|limit| limit.to_string() == rate)) }

/// Keeps what a person picked in Roblox, so it can come back.
fn note(rate: &str) {
    let before = settings::get("General", "FpsBefore");
    if before.is_empty() || before != rate && !settings::on("General", "UnlockFPS") && !is_ours(rate) { settings::set("General", "FpsBefore", rate) }
}

impl Turn {
    /// Right before Roblox starts.
    pub fn write(&mut self, account: &Account) {
        let mut write = || -> Out {
            let Some(file) = roblox_settings() else { log::warn("The frame rate was not set, Roblox has no settings yet"); return Ok(()) };
            let Some(found) = read_rate(&file)? else { log::warn("The frame rate was not set, Roblox keeps it somewhere else now"); return Ok(()) };
            note(&found);
            self.wrote = true;
            let Some(limit) = fps_of(account).map(|limit| limit.to_string()) else { return write_usual(&file) };
            { let mut written = lock(&WRITTEN); if !written.contains(&limit) { written.push(limit.clone()) } }
            write_rate(&file, &limit)
        };
        if let Err(error) = write() { log::error("The frame rate could not be written", &error) }
    }

    /// Lasts until this Roblox has read the file. It writes the file itself about a second after its start, so by then it has.
    pub fn until_read(self, account: &Account) {
        let Some(file) = roblox_settings().filter(|_| self.wrote) else { return };
        let (begun, wanted) = (SystemTime::now(), read_rate(&file).ok().flatten());
        let (since, mut seen) = (Instant::now(), None);

        loop {
            std::thread::sleep(Duration::from_millis(100));
            let new = players::of(account).into_iter().find(|player| player.started >= begun - Duration::from_secs(2));

            if let Some(player) = new {
                let written = fs::metadata(&file).and_then(|file| file.modified()).is_ok_and(|written| written > player.started);
                if player.seconds() > if written { 2.0 } else { 10.0 } { return }
                seen = Some(Instant::now());
                continue
            }

            // It closed again, or never came. While Roblox updates itself, another one still follows.
            let updating = !players::processes("RobloxPlayerInstaller").is_empty() && since.elapsed() < Duration::from_secs(180);
            if !updating && seen.map_or(since.elapsed() > Duration::from_secs(20), |seen: Instant| seen.elapsed() > Duration::from_secs(3)) { return }
            // Another one that closed can have written its own over it.
            if let Some(wanted) = &wanted { let _ = write_rate(&file, wanted); }
        }
    }
}

/// Called every second. A Roblox with its own limit writes it back into the file when it saves its settings. The next one started by hand would get it too.
pub fn tick() {
    static SEEN: Mutex<Option<SystemTime>> = Mutex::new(None);
    if settings::get("General", "FpsBefore").is_empty() || !anyone_limited() && lock(&WRITTEN).is_empty() { return }

    let look = || -> Out {
        let Some(file) = roblox_settings() else { return Ok(()) };
        let changed = fs::metadata(&file)?.modified()?;
        if *lock(&SEEN) == Some(changed) { return Ok(()) }
        let Some(_turn) = Turn::try_take() else { return Ok(()) };
        if let Some(found) = read_rate(&file)? {
            note(&found);
            if is_ours(&found) { write_usual(&file)? }
        }
        *lock(&SEEN) = Some(fs::metadata(&file)?.modified()?);
        Ok(())
    };
    if let Err(error) = look() { log::warn(&format!("Frame rate: {error}")) }
}

fn object(text: &str) -> Option<Map<String, Value>> { serde_json::from_str(text).ok() }

/// Keeps a copy of the picked file, so moving the original changes nothing.
pub fn use_file(file: Option<&Path>) -> Out {
    let Some(file) = file else { return settings::change("General", "CustomClientSettings", "") };
    if object(&paths::read_text(file)?).is_none() { return problem("This file is not valid JSON") }

    let kept = paths::client_settings();
    if file.to_string_lossy().to_lowercase() != kept.to_string_lossy().to_lowercase() { fs::copy(file, &kept)?; }
    settings::change("General", "CustomClientSettings", &kept.to_string_lossy())
}
