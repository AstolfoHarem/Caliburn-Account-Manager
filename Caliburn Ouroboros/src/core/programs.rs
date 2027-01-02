//! Other games than Roblox that somebody wants clips of: which programs are open, how they are called, and where their windows are. Nobody looks for them while that is switched off.
use super::tools::{Json, lock, same_text};
use super::{Out, players, problem, settings, shell};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::System::Threading::{GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PWSTR, w};

/// A game somebody added, with its own switch.
#[derive(Clone, Debug, PartialEq)]
pub struct Game { pub file: PathBuf, pub name: String, pub on: bool }

pub fn added() -> Vec<Game> {
    let all: Value = serde_json::from_str(&settings::get("Clipping", "Games")).unwrap_or_default();
    all.items().iter().map(|game| Game { file: game["file"].words().into(), name: game["name"].words(), on: game["on"].yes() }).filter(|game| !game.name.trim().is_empty() && game.file.file_name().is_some()).collect()
}

impl Game {
    /// Some programs move into a new folder with every update. Then the name of the file has to do.
    fn is(&self, file: &Path) -> bool {
        let same = |one: Option<&std::ffi::OsStr>, other: Option<&std::ffi::OsStr>| matches!((one, other), (Some(one), Some(other)) if same_text(&one.to_string_lossy(), &other.to_string_lossy()));
        same(self.file.file_name(), file.file_name()) && (same_text(&self.file.to_string_lossy(), &file.to_string_lossy()) || !self.file.exists())
    }
}

/// A window of a game that was added. `id` is its process.
pub struct Window { pub id: u32, pub window: i64, pub file: PathBuf, pub name: String }

/// The windows of the added games that are open now.
pub fn windows() -> Vec<Window> {
    if !settings::on("Clipping", "Others") { return vec![] }
    let games: Vec<Game> = added().into_iter().filter(|game| game.on).collect();
    if games.is_empty() { return vec![] }
    open().into_iter().filter_map(|open| games.iter().find(|game| game.is(&open.file)).map(|game| Window { id: open.id, window: open.window, file: game.file.clone(), name: game.name.clone() })).collect()
}

/// A program with a window, and its largest one.
struct Open { id: u32, window: i64, file: PathBuf, room: i64, here: bool }

/// What is known about the processes with windows and about the frames around store apps, so that each is asked only once.
#[derive(Default)]
struct Known { files: HashMap<u32, Option<PathBuf>>, frames: HashMap<isize, u32> }
static KNOWN: Mutex<Option<Known>> = Mutex::new(None);

fn open() -> Vec<Open> {
    extern "system" fn note(window: HWND, list: LPARAM) -> BOOL {
        let list = unsafe { &mut *(list.0 as *mut Vec<HWND>) };
        if unsafe { IsWindowVisible(window) }.as_bool() { list.push(window) }
        true.into()
    }
    let mut windows: Vec<HWND> = vec![];
    unsafe { _ = EnumWindows(Some(note), LPARAM(&mut windows as *mut _ as isize)) }

    let mut known = lock(&KNOWN);
    let known = known.get_or_insert_default();
    let mut found: Vec<Open> = vec![];
    let (mut seen, mut frames) = (vec![], vec![]);
    for window in windows {
        let style = unsafe { GetWindowLongW(window, GWL_EXSTYLE) } as u32;
        if style & WS_EX_TOOLWINDOW.0 != 0 && style & WS_EX_APPWINDOW.0 == 0 || unsafe { GetWindow(window, GW_OWNER) }.is_ok_and(|owner| !owner.is_invalid()) { continue }
        let Some(id) = process(window, &mut known.frames, &mut frames) else { continue };
        let file = known.files.entry(id).or_insert_with(|| file_of(id));
        seen.push(id);
        let Some(file) = file else { continue };
        let (room, here) = (room(window), !cloaked(window));
        if room < 200 * 150 { continue }
        match found.iter_mut().find(|open| open.id == id) {
            Some(open) => if (here, room) > (open.here, open.room) { (open.window, open.room, open.here) = (window.0 as i64, room, here) },
            None => found.push(Open { id, window: window.0 as i64, file: file.clone(), room, here }),
        }
    }
    // The numbers of processes are used again some time.
    known.files.retain(|id, _| seen.contains(id));
    known.frames.retain(|window, _| frames.contains(window));
    found
}

/// Whose window it is. Apps from the Microsoft Store live in a frame that belongs to Windows.
fn process(window: HWND, known: &mut HashMap<isize, u32>, frames: &mut Vec<isize>) -> Option<u32> {
    let owner = |window: HWND| { let mut id = 0; unsafe { GetWindowThreadProcessId(window, Some(&mut id)) }; id };
    let mut name = [0u16; 32];
    let long = unsafe { GetClassNameW(window, &mut name) }.max(0) as usize;
    let name = String::from_utf16_lossy(&name[..long]);
    let id = if name != "ApplicationFrameWindow" { owner(window) } else {
        frames.push(window.0 as isize);
        // A minimized app is taken out of its frame.
        match unsafe { FindWindowExW(Some(window), None, w!("Windows.UI.Core.CoreWindow"), None) } { Ok(inner) if !inner.is_invalid() => { let id = owner(inner); known.insert(window.0 as isize, id); id } _ => *known.get(&(window.0 as isize))? }
    };
    (id != 0 && id != unsafe { GetCurrentProcessId() }).then_some(id)
}

fn file_of(id: u32) -> Option<PathBuf> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?;
        let mut name = vec![0u16; 1024];
        let mut length = name.len() as u32;
        let found = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(name.as_mut_ptr()), &mut length);
        let _ = CloseHandle(process);
        found.ok()?;
        Some(String::from_utf16_lossy(&name[..length as usize]).into())
    }
}

/// How large a window is, also while it is minimized.
fn room(window: HWND) -> i64 {
    unsafe {
        let mut area = RECT::default();
        if IsIconic(window).as_bool() {
            let mut place = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            if GetWindowPlacement(window, &mut place).is_ok() { area = place.rcNormalPosition }
        } else { let _ = GetWindowRect(window, &mut area); }
        (area.right - area.left) as i64 * (area.bottom - area.top) as i64
    }
}
/// On another virtual desktop, or an app from the store that sleeps.
fn cloaked(window: HWND) -> bool { let mut cloaked = 0u32; let _ = unsafe { DwmGetWindowAttribute(window, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4) }; cloaked != 0 }

fn title(window: i64) -> String { let mut text = [0u16; 256]; let long = unsafe { GetWindowTextW(HWND(window as _), &mut text) }; String::from_utf16_lossy(&text[..long.max(0) as usize]) }

// Adding one

/// The open programs that can be added. What sounds like a game comes first.
pub fn list() -> Value {
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()).to_lowercase() + "\\";
    let added = added();
    let mut all: Vec<(bool, String, PathBuf)> = vec![];
    for open in open() {
        let low = open.file.to_string_lossy().to_lowercase();
        if !open.here || low.starts_with(&windows) || refused(&open.file) || all.iter().any(|other| other.2 == open.file) || added.iter().any(|game| game.is(&open.file)) { continue }
        let game = ["\\steamapps\\", "\\epic games\\", "\\riot games\\", "\\xboxgames\\", "\\ea games\\", "\\gog", "\\ubisoft", "\\games\\", "minecraft"].iter().any(|part| low.contains(part));
        all.push((!game, name(&open.file, &title(open.window)), open.file));
    }
    all.sort_by_key(|(other, name, _)| (*other, name.to_lowercase()));
    all.iter().map(|(_, name, file)| json!({ "file": file, "name": name })).collect()
}

/// A program that isn't open can be picked too.
pub fn browse() -> Out<Value> {
    let file = shell::pick("Add game", &[("Programs", "*.exe")])?;
    if refused(&file) { return problem("This program can't be added") }
    Ok(json!({ "name": name(&file, ""), "file": file }))
}

/// Roblox has its own rules, and nobody needs clips of this app.
fn refused(file: &Path) -> bool {
    let name = file.file_stem().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    players::is_player(&name) || name.starts_with("Caliburn")
}

/// How a program is called: what it says about itself, or its window when that says nothing.
fn name(file: &Path, title: &str) -> String {
    let about = crate::browsers::version_text(file, "FileDescription").unwrap_or_default();
    let stem = file.file_stem().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    best_name(&about, title, &stem)
}
fn best_name(about: &str, title: &str, stem: &str) -> String {
    let tidy = |text: &str| text.chars().filter(|sign| !sign.is_control() && !"™®©".contains(*sign)).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ").chars().take(60).collect::<String>().trim().to_owned();
    // Many games are made with the same few programs.
    let nothing = |text: &str| text.is_empty() || regex!(r"(?i)\b(java|openjdk|bootstrap\w*|electron|unity player|unrealengine|ue4game|godot engine|application|launcher)\b").is_match(text);
    // Without what changes: "Minecraft 1.21.4 - Multiplayer"
    let title = tidy(&regex!(r"[\s*]+v?\d+(\.\d+)+.*$").replace(title, ""));
    let about = tidy(about);
    if !nothing(&about) { about } else if !title.is_empty() { title } else if !tidy(stem).is_empty() { tidy(stem) } else { "Game".into() }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_games() {
        for (about, title, stem, name) in [
            ("Counter-Strike 2", "Counter-Strike 2", "cs2", "Counter-Strike 2"), ("OpenJDK Platform binary", "Minecraft* 1.21.4 - Multiplayer (3rd-party Server)", "javaw", "Minecraft"), ("", "ELDEN RING™", "eldenring", "ELDEN RING"),
            ("BootstrapPackagedGame", "Lies  of P", "LOP", "Lies of P"), ("", "", "Hades2", "Hades2"), ("Java(TM) Platform SE binary", "", "javaw", "javaw"), ("", "", "", "Game"),
        ] { assert_eq!(best_name(about, title, stem), name) }
    }
    #[test]
    fn knows_a_moved_game() {
        let here = std::env::current_exe().unwrap();
        let game = |file: &Path| Game { file: file.into(), name: "x".into(), on: true };
        assert!(game(&here).is(Path::new(&here.to_string_lossy().to_uppercase())), "capital letters are the same");
        assert!(!game(&here).is(&Path::new(r"C:\Other").join(here.file_name().unwrap())), "another program with the same file name");
        assert!(game(Path::new(r"C:\Gone\app-1.0.1\game.exe")).is(Path::new(r"C:\Gone\app-1.0.2\Game.exe")), "an update moved it");
        assert!(!game(Path::new(r"C:\Gone\app-1.0.1\game.exe")).is(Path::new(r"C:\Gone\app-1.0.2\other.exe")));
    }
}
