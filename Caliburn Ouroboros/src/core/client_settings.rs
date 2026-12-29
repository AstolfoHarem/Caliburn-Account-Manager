//! Finds the installed Roblox and prepares its settings: the frame rate, and a ClientAppSettings.json the user picked.
use super::tools::lock;
use super::{Out, log, paths, problem, settings, shell};
use serde_json::{Map, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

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
    if let Err(error) = frame_rate() { log::error("The frame rate could not be written", &error) }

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
    let text = paths::read_text(&file)?;
    let entry = regex!(r#"(<int name="FramerateCap">)\s*(-?\d+)\s*(</int>)"#);
    let Some(found) = entry.captures(&text) else { log::warn("The frame rate was not set, Roblox keeps it somewhere else now"); return Ok(()) };

    let wanted = if on { (settings::number("General", "MaxFPSValue", 1.0, 9999.0) as i64).to_string() } else { before.clone() };
    if on && before.is_empty() { settings::set("General", "FpsBefore", &found[2]) }
    if found[2] != wanted { fs::write(&file, entry.replace(&text, format!("${{1}}{wanted}${{3}}")).as_bytes())? }
    if !on { settings::set("General", "FpsBefore", "") }
    Ok(())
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
