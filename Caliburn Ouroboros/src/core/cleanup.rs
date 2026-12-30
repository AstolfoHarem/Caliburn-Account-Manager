//! Frees space on the disk: what Roblox and the login windows leave behind. Accounts, settings, the Roblox login and the versions in use stay.
use super::tools::lock;
use super::{Out, client_settings, launcher, log, paths, players, problem};
use serde_json::{Value, json};
use std::fs::{self, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

const KINDS: [&str; 4] = ["cache", "versions", "logs", "browsers"];
/// Everything gets this name first and is deleted then. So nothing is ever half there, and what a crash leaves is found the next time.
const ASIDE: &str = ".caliburn-old";

/// Where to look.
struct Places { roblox: PathBuf, temp: PathBuf, dumps: PathBuf, data: PathBuf }

/// What is in use right now.
#[derive(Default)]
struct Used { /// Roblox or Studio is open, so the cache can't go
    open: bool, /// Names of versions that have to stay
    versions: Vec<String> }

impl Places {
    /// Tests and tries have a Roblox folder of their own. Then nothing of the real temporary folder is touched either.
    fn real() -> Out<Places> {
        let roblox = paths::roblox_data();
        let (temp, dumps) = if paths::own_roblox() { (roblox.with_file_name("Temp"), roblox.with_file_name("CrashDumps")) } else if cfg!(test) { return problem("No folder for this test") } else { (std::env::temp_dir(), paths::local().join("CrashDumps")) };
        Ok(Places { roblox, temp, dumps, data: paths::data() })
    }
}

impl Used {
    fn now() -> Used {
        let name = |folder: &Path| paths::file_name(folder);
        let mut versions: Vec<String> = players::folders_in_use().iter().chain(&client_settings::registered_folders()).chain(&client_settings::roblox_folder(None)).map(|folder| name(folder)).collect();
        versions.push(launcher::version());
        Used { open: players::any_open(), versions }
    }
}

fn entries(folder: &Path) -> Vec<(String, PathBuf)> {
    // A link leads somewhere else, so it is never followed and never deleted.
    fs::read_dir(folder).into_iter().flatten().flatten().filter(|entry| entry.file_type().is_ok_and(|kind| !kind.is_symlink())).map(|entry| (entry.file_name().to_string_lossy().into_owned(), entry.path())).collect()
}

/// Whether no program has this file open, and it isn't a running program itself. Those only refuse to be written.
fn free(file: &Path) -> bool {
    const IN_USE: [i32; 2] = [32, 33];
    match OpenOptions::new().read(true).write(true).share_mode(0).open(file) {
        Ok(_) => true,
        Err(error) if error.raw_os_error().is_some_and(|code| IN_USE.contains(&code)) => false,
        Err(_) => OpenOptions::new().read(true).share_mode(0).open(file).is_ok(), // read-only
    }
}
/// Whether a program in this folder is running. Windows would let the folder be renamed anyway.
fn runs(folder: &Path) -> bool {
    entries(folder).iter().any(|(name, path)| if path.is_dir() { runs(path) } else { let name = name.to_lowercase(); (name.ends_with(".exe") || name.ends_with(".dll")) && !free(path) })
}
/// Whether nothing was added to this folder for so long. What was only just made is about to be used.
fn older(folder: &Path, seconds: u64) -> bool { fs::metadata(folder).and_then(|about| about.modified()).is_ok_and(|time| time.elapsed().is_ok_and(|time| time > Duration::from_secs(seconds))) }
const DAY: u64 = 24 * 60 * 60;
/// Every browser keeps one of these open as long as it uses the folder.
fn browser_open(folder: &Path) -> bool { ["lockfile", r"EBWebView\lockfile", "parent.lock"].iter().map(|name| folder.join(name)).any(|file| file.is_file() && !free(&file)) }

/// Bytes in a file or folder.
fn weigh(path: &Path) -> u64 {
    let Ok(about) = fs::symlink_metadata(path) else { return 0 };
    if about.is_dir() { entries(path).iter().map(|entry| weigh(&entry.1)).sum() } else { about.len() }
}

/// The folders of login browsers. Each one is only needed until its window closes, and somebody may be signed in there.
fn signed_in(places: &Places) -> Vec<(String, PathBuf)> {
    let mut all = entries(&places.temp);
    all.retain(|(name, _)| name.starts_with("caliburn-chromium-") || name.starts_with("caliburn-firefox-"));
    all.extend(entries(&places.data.join("Browsers").join("CefSharpCache")));
    all
}

/// Deletes the ones an earlier run left behind, for example after a crash. Anything newer than that moment may be in use now.
fn forget_logins(places: &Places, before: SystemTime) -> usize {
    let mut all = signed_in(places);
    all.retain(|(_, path)| path.is_dir() && fs::metadata(path).and_then(|about| about.modified()).is_ok_and(|time| time < before) && !browser_open(path));
    all.retain(|(_, path)| { clear(std::slice::from_ref(path)); !path.exists() });
    all.len()
}

/// Called once, when the app starts.
pub fn after_crash(started: SystemTime) -> Out {
    let count = forget_logins(&Places::real()?, started);
    if count > 0 { log::info(&format!("{} of login browsers left from last time deleted", super::ui::plural(count, "folder"))) }
    Ok(())
}

/// What can go. Things in one group only go together.
fn list(kind: &str, places: &Places, used: &Used) -> Vec<Vec<PathBuf>> {
    let one = |path: PathBuf| vec![path];
    let temporary = || entries(&places.temp.join("Roblox"));
    let is_installer = |name: &str| name.starts_with("Roblox") && name.contains("Installer");

    match kind {
        "cache" if used.open => vec![],
        "cache" => {
            let mut all: Vec<Vec<PathBuf>> = entries(&places.roblox).into_iter().filter(|(name, _)| name.starts_with("rbx-storage") && name.ends_with(ASIDE)).map(|entry| one(entry.1)).collect();
            // The list of what is in the cache goes with it.
            let storage = ["rbx-storage.db", "rbx-storage.db-wal", "rbx-storage.db-shm", "rbx-storage"];
            let storage: Vec<PathBuf> = entries(&places.roblox).into_iter().filter(|(name, _)| storage.contains(&name.as_str())).map(|entry| entry.1).collect();
            if !storage.is_empty() { all.push(storage) }
            all.extend(temporary().into_iter().filter(|(name, _)| !is_installer(name)).map(|entry| one(entry.1)));
            all
        }
        "versions" => {
            let mut all = old_versions(places, used);
            all.extend(temporary().into_iter().filter(|(name, path)| is_installer(name) && free(path)).map(|entry| entry.1));
            all.extend(entries(&places.temp).into_iter().filter(|(name, path)| regex!(r"^RBX-[0-9A-Fa-f]{6,}(\.caliburn-old)?$").is_match(name) && path.is_dir() && (name.ends_with(ASIDE) || older(path, DAY))).map(|entry| entry.1));
            all.into_iter().filter(|path| !runs(path)).map(one).collect()
        }
        "logs" => {
            let logs = places.roblox.join("logs");
            let reports = ["reports", "attachments"].into_iter().flat_map(|name| entries(&logs.join("crashes").join(name)));
            let dumps = entries(&places.dumps).into_iter().filter(|(name, _)| name.starts_with("Roblox") && (name.ends_with(".dmp") || name.ends_with(ASIDE)));
            entries(&logs).into_iter().filter(|(name, _)| name.ends_with(".log") || name.ends_with(ASIDE)).chain(reports).chain(dumps).filter(|(_, path)| path.is_dir() || free(path)).map(|entry| one(entry.1)).collect()
        }
        "browsers" => {
            let view = entries(&places.data).into_iter().filter(|(name, _)| name == "WebView" || *name == format!("WebView{ASIDE}"));
            signed_in(places).into_iter().chain(view).filter(|(name, path)| path.is_dir() && !browser_open(path) && (name.ends_with(ASIDE) || older(path, 60))).map(|entry| one(entry.1)).collect()
        }
        _ => vec![],
    }
}

/// All but the newest player, the newest Studio and what is in use or registered in Windows.
fn old_versions(places: &Places, used: &Used) -> Vec<PathBuf> {
    let folders: Vec<_> = entries(&places.roblox.join("Versions")).into_iter().filter(|(name, path)| name.starts_with("version-") && path.is_dir()).map(|(name, path)| {
        let changed = fs::metadata(&path).and_then(|about| about.modified()).unwrap_or_else(|_| SystemTime::now());
        (name, changed, path)
    }).collect();

    let whole = |name: &str| !name.ends_with(ASIDE);
    let has = |path: &Path, program: &str| path.join(program).is_file();
    let programs = ["RobloxPlayerBeta.exe", "RobloxStudioBeta.exe"];
    let newest: Vec<&PathBuf> = programs.iter().filter_map(|program| folders.iter().filter(|(name, _, path)| whole(name) && has(path, program)).max_by_key(|folder| folder.1)).map(|folder| &folder.2).collect();

    folders.iter().filter(|(name, changed, path)| {
        if !whole(name) { return true }
        if newest.contains(&path) || used.versions.iter().any(|used| used.eq_ignore_ascii_case(name)) { return false }
        // Without a program it is an installation that broke off, or one that is just running.
        programs.iter().any(|program| has(path, program)) || changed.elapsed().is_ok_and(|time| time > Duration::from_secs(DAY))
    }).map(|folder| folder.2.clone()).collect()
}

/// Deletes a group and returns how much that freed. When a part of it is in use, all of it stays.
fn clear(group: &[PathBuf]) -> u64 {
    let mut moved: Vec<(&PathBuf, PathBuf)> = vec![];
    for path in group {
        if path.to_string_lossy().ends_with(ASIDE) { moved.push((path, path.clone())); continue }
        let aside = paths::with(path, ASIDE);
        if aside.exists() { delete(&aside); }
        // Windows doesn't rename a folder while something in it is open.
        if (path.is_dir() || free(path)) && fs::rename(path, &aside).is_ok() { moved.push((path, aside)); continue }
        for (path, aside) in moved { if *path != aside { let _ = fs::rename(aside, path); } }
        return 0
    }
    moved.iter().map(|(_, aside)| delete(aside)).sum()
}

fn delete(path: &Path) -> u64 {
    let before = weigh(path);
    if path.is_dir() { let _ = paths::delete_folder(path); } else { let _ = fs::remove_file(path); }
    before - weigh(path).min(before)
}

fn rows(places: &Places, used: &Used) -> Value {
    let sizes = super::tools::together(&KINDS, |kind| list(kind, places, used).iter().flatten().map(|path| weigh(path)).sum::<u64>());
    json!({ "open": used.open, "sizes": KINDS.iter().zip(sizes).map(|(kind, size)| (kind.to_string(), json!(size))).collect::<serde_json::Map<_, _>>() })
}

fn clean(kinds: &[String], places: &Places, used: &Used) -> u64 {
    let mut all = 0;
    for kind in KINDS.iter().filter(|kind| kinds.iter().any(|wanted| wanted == *kind)) {
        let freed: u64 = list(kind, places, used).iter().map(|group| clear(group)).sum();
        log::info(&format!("Cleanup of {kind}: {} MB", freed >> 20));
        all += freed;
    }
    all
}

/// How much each kind takes.
pub fn look() -> Out<Value> { Ok(rows(&Places::real()?, &Used::now())) }

pub fn run(kinds: &[String]) -> Out<Value> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = lock(&ONE);
    let places = Places::real()?;
    Ok(json!({ "freed": clean(kinds, &places, &Used::now()) }))
}

#[cfg(test)]
#[path = "cleanup_checks.rs"]
mod checks;
