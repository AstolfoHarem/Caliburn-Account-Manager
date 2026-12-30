//! What happens around the window: reading the arguments, letting only one copy run, starting and ending.
use super::tools::lock;
use super::{Fail, Out, accounts, engine, game_store, log, multi_roblox, paths, settings, updater};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, HANDLE, LPARAM, WAIT_ABANDONED, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::Threading::{CreateMutexW, OpenMutexW, ReleaseMutex, SYNCHRONIZATION_SYNCHRONIZE, WaitForSingleObject};
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow, FindWindowW, HWND_BROADCAST, PostMessageW, RegisterWindowMessageW, SetForegroundWindow};
use windows::core::HSTRING;

pub const TITLE: &str = "Caliburn Account Manager";

/// Only one copy runs at a time, wherever it was started from. Tests use another name.
static LOCK: Mutex<Option<String>> = Mutex::new(None);
static UPDATED: AtomicBool = AtomicBool::new(false);

/// What the program was started with.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Arguments {
    pub data: Option<String>,
    /// Started by the updater a moment ago.
    pub updated: bool,
    /// The folder to update, the process to wait for and the data folder.
    pub replace: Option<(String, u32, String)>,
}

impl Arguments {
    pub fn read(words: &[String]) -> Self {
        if let [first, target, process, data] = words && first == "--replace" && let Ok(process) = process.parse() {
            return Arguments { replace: Some((target.clone(), process, data.clone())), ..Default::default() };
        }

        let data = words.iter().position(|word| word == "--data").and_then(|index| words.get(index + 1)).cloned();
        Arguments { data, updated: words.iter().any(|word| word == "--updated"), replace: None }
    }
}

/// True when the app was started from inside its zip file, where it could not save anything.
pub fn needs_unpacking(arguments: &Arguments) -> bool { arguments.data.is_none() && inside(&paths::app(), &std::env::temp_dir()) }

pub fn inside(folder: &Path, other: &Path) -> bool { folder.to_string_lossy().to_lowercase().starts_with(&other.to_string_lossy().to_lowercase()) }

/// Before the window opens: finds the data folder, reads the settings and takes the Multi Roblox lock.
/// Without a folder it saves next to the program, or in %LOCALAPPDATA% when that is read-only.
/// A folder that `paths::choose` picked before stays, so `in_own_folder` can be asked first.
pub fn begin(data: Option<&str>) -> Out {
    if data.is_some() || !paths::chosen() { paths::choose(data)? }
    log::info(&format!("{TITLE} {}", updater::version()));
    settings::load()?;

    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        let place = panic.location().map(|place| format!(" ({}:{})", place.file(), place.line())).unwrap_or_default();
        let text = panic.payload().downcast_ref::<String>().cloned().or_else(|| panic.payload().downcast_ref::<&str>().map(|text| text.to_string())).unwrap_or_default();
        log::error("Unhandled", &Fail::Error(format!("{text}{place}")));
        usual(panic);
    }));

    // As early as possible: Roblox may be starting with Windows right now.
    multi_roblox::update();
    Ok(())
}

/// Writes what is waiting to be saved, and what was played until now. The app can go on after it.
pub fn save() {
    accounts::finish();
    super::history::finish();
    super::playtime::finish();
    game_store::finish();
}

/// After the window closed: saves, and gives the locks back.
pub fn finish() {
    engine::end();
    save();
    multi_roblox::stop();
    multi_roblox::release_cookies();
}

pub fn updated() -> bool { UPDATED.load(Ordering::Relaxed) }

// One copy

pub fn use_lock(name: &str) { *lock(&LOCK) = Some(name.into()) }

fn usual_lock() -> String { if cfg!(test) { format!("CaliburnTestApp{}", std::process::id()) } else { "CaliburnAccountManager".into() } }
fn lock_name() -> String { lock(&LOCK).clone().unwrap_or_else(usual_lock) }

/// Whether the app is open. The installer asks this.
pub fn running() -> bool {
    match unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &HSTRING::from(usual_lock())) } {
        Ok(handle) => { unsafe { let _ = CloseHandle(handle); } true }
        // Refused when it runs as administrator.
        Err(error) => error.code() == ERROR_ACCESS_DENIED.to_hresult(),
    }
}

/// Lets only one window with this name open. A second one shows the first.
pub fn alone(name: &str, title: &str) -> Option<Single> {
    unsafe {
        let handle = CreateMutexW(None, false, &HSTRING::from(name)).ok()?;
        if matches!(WaitForSingleObject(handle, 0), WAIT_OBJECT_0 | WAIT_ABANDONED) { return Some(Single(handle)) }
        let _ = CloseHandle(handle);
        if let Ok(window) = FindWindowW(None, &HSTRING::from(title)) { let _ = SetForegroundWindow(window); }
        None
    }
}

/// Sent by a second copy so the first one shows itself. The window has to listen for it.
pub fn show_message() -> u32 { unsafe { RegisterWindowMessageW(&HSTRING::from(format!("{}.Show", lock_name()))) } }

/// Held for as long as this copy runs, by the thread that asked for it.
pub struct Single(HANDLE);
impl Drop for Single { fn drop(&mut self) { unsafe { let _ = ReleaseMutex(self.0); let _ = CloseHandle(self.0); } } }

/// Returns nothing when the app is already open. That one comes to the front instead.
pub fn only(updated: bool) -> Option<Single> {
    UPDATED.store(updated, Ordering::Relaxed);
    // Windows only lets the open one come to the front when this one, just started by the person, allows it.
    let show = || unsafe { let _ = AllowSetForegroundWindow(ASFW_ANY); let _ = PostMessageW(Some(HWND_BROADCAST), show_message(), WPARAM(0), LPARAM(0)); };

    unsafe {
        // Refused when the other one runs as administrator.
        let Ok(handle) = CreateMutexW(None, false, &HSTRING::from(lock_name())) else { show(); return None };
        let enter = |time| matches!(WaitForSingleObject(handle, time), WAIT_OBJECT_0 | WAIT_ABANDONED);
        if enter(0) { return Some(Single(handle)) }
        show();

        // It may just be closing, for example after an update.
        if enter(if updated { 20_000 } else { 3000 }) { return Some(Single(handle)) }
        let _ = CloseHandle(handle);
        None
    }
}

/// True when the folder only holds the app, or was used before.
pub fn in_own_folder() -> bool { own_folder(&paths::app(), &paths::data()) }

pub fn own_folder(app: &Path, data: &Path) -> bool {
    let plain = |path: &Path| path.to_string_lossy().trim_end_matches('\\').to_lowercase();
    if plain(app) != plain(data) || data.join("AccountData.json").exists() || data.join("RAMSettings.ini").exists() { return true }

    let ending = |file: &Path| file.extension().map(|ending| ending.to_string_lossy().to_lowercase()).unwrap_or_default();
    let files: Vec<_> = std::fs::read_dir(app).into_iter().flatten().flatten().map(|entry| entry.path()).filter(|file| file.is_file()).collect();
    files.iter().all(|file| ["exe", "dll", "config", "pdb", "xml", "txt", "ini", "json", "md", ""].contains(&ending(file).as_str())) && files.iter().filter(|file| ending(file) == "exe").count() <= 2
}
