//! Installing and removing the app. The installer is the program itself with its other files packed behind it.
use super::program::TITLE;
use super::tools::pause;
use super::{Fail, Out, addons, clipping, clips, engine, packs, paths, players, problem, program, shell, updater};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub const PROGRAM: &str = "Caliburn Account Manager.exe";
/// In the folder of the app. Starts it with `--uninstall`.
const UNINSTALLER: &str = "Uninstall.lnk";
/// The last bytes of an installer. Before them: the checksum of everything in front, and how long the packed files are.
const MARK: &[u8; 16] = b"Caliburn setup 1";
const TAIL: u64 = 32 + 8 + 16;
/// How big a folder or file name in the installer may get, as a guard against broken files.
const LARGEST: u64 = 64 << 20;

/// What a release puts into the folder besides the program.
const FILES: [&str; 7] = [UNINSTALLER, "LICENSE", "README.txt", r"Licenses\CefSharp.txt", r"Licenses\Exo 2 font.txt", r"Licenses\Outfit font.txt", r"Licenses\Rust libraries.txt"];
/// What the app saves. Only removed when the person asks for it.
const SAVED: [&str; 19] = [
    "AccountData.json", "RAMSettings.ini", "RAMTheme.ini", "RecentGames.json", "History.json", "FavoriteGames.json", "BrowserConfig.json", "LoginChecks.json", "proxies.txt", "CustomClientAppSettings.json",
    "NoEncryption.IUnderstandTheRisks.iautamor", "no773fix.txt", "Interface.json", "Clips.json", "log.txt",
    // Downloaded by hand for the watcher.
    r"Tools\handle64.exe", r"Tools\handle.exe", r"Tools\handle64a.exe", r"Tools\Eula.txt",
];
/// For tests: whether removing everything deletes this file or folder.
#[cfg(test)]
pub fn is_saved(name: &str) -> bool { SAVED.contains(&name) || SAVED_FOLDERS.contains(&name) }
/// Copies of these files have one of these behind the name.
const COPIES: [&str; 5] = [".backup", ".bak", ".old", ".tmp", ".1"];
const SAVED_FOLDERS: [&str; 8] = [addons::FOLDER, "GameData", "AccountDumps", "Browsers", "WebView", "Update", "extension", "Themes"];

/// Where Windows lists the app and its shortcuts, and where the clips are. Tests use other places.
#[derive(Clone, Debug)]
pub struct Places { pub key: String, pub menu: PathBuf, pub desktop: PathBuf, pub clips: PathBuf }

impl Places {
    pub fn real() -> Places { Places { key: format!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{TITLE}"), menu: paths::start_menu(), desktop: paths::desktop(), clips: paths::clips() } }
    fn links(&self) -> [PathBuf; 2] { [&self.menu, &self.desktop].map(|folder| folder.join(format!("{TITLE}.lnk"))) }
    /// The uninstaller in the start menu.
    fn uninstaller(&self) -> PathBuf { self.menu.join(format!("Uninstall {TITLE}.lnk")) }
}

/// What the person chose.
#[derive(Clone, Debug)]
pub struct Wish { pub folder: PathBuf, pub menu: bool, pub desktop: bool, pub clipping: bool }

// The installer file

/// An installer: the program, and the zip with the other files behind it.
#[derive(Clone, Debug)]
pub struct Package { file: PathBuf, program: u64, packed: u64 }

/// The parts of an installer, or nothing when the file is the app itself.
pub fn package(file: &Path) -> Option<Package> {
    let mut stream = fs::File::open(file).ok()?;
    let size = stream.metadata().ok()?.len();
    let mut tail = [0u8; 24];
    stream.seek(SeekFrom::Start(size.checked_sub(24)?)).ok()?;
    stream.read_exact(&mut tail).ok()?;
    if tail[8..] != MARK[..] { return None }

    let packed = u64::from_le_bytes(tail[..8].try_into().ok()?);
    let program = size.checked_sub(TAIL)?.checked_sub(packed).filter(|_| packed < LARGEST)?;
    Some(Package { file: file.into(), program, packed })
}

/// Makes an installer. Used when a release is built.
pub fn pack(program: &[u8], zip: &[u8]) -> Vec<u8> {
    let mut all = [program, zip].concat();
    let hash = Sha256::digest(&all);
    all.extend_from_slice(&hash);
    all.extend_from_slice(&(zip.len() as u64).to_le_bytes());
    all.extend_from_slice(MARK);
    all
}

impl Package {
    /// Every file with its name, the program last. A damaged download is noticed here.
    fn read(&self) -> Out<Vec<(String, Vec<u8>)>> {
        let mut all = fs::read(&self.file)?;
        let end = (self.program + self.packed) as usize;
        if all.len() as u64 != self.program + self.packed + TAIL || Sha256::digest(&all[..end])[..] != all[end..end + 32] { return problem("The installer is damaged. Download it again") }

        let broken = |error: zip::result::ZipError| Fail::Error(error.to_string());
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&all[self.program as usize..end])).map_err(broken)?;
        let mut files = vec![];
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).map_err(broken)?;
            if entry.is_dir() { continue }
            let Some(name) = entry.enclosed_name() else { return Err(Fail::Error("The installer holds a path that leads outside".into())) };
            let mut bytes = vec![];
            entry.read_to_end(&mut bytes)?;
            files.push((name.to_string_lossy().into_owned(), bytes));
        }

        drop(archive);
        all.truncate(self.program as usize);
        files.push((PROGRAM.into(), all));
        Ok(files)
    }

    /// Whether the clip recorder is in it.
    pub fn clipping(&self) -> bool {
        let mut packed = vec![0; self.packed as usize];
        let there = fs::File::open(&self.file).and_then(|mut file| { file.seek(SeekFrom::Start(self.program))?; file.read_exact(&mut packed) });
        there.is_ok() && zip::ZipArchive::new(std::io::Cursor::new(packed)).is_ok_and(|files| files.file_names().flatten().any(|name| is_clipping(&name) && name.ends_with(addons::FILES[0])))
    }

    /// About how much room the app needs.
    pub fn size(&self) -> u64 { self.program + self.packed * 3 }
}

// Folders

/// Where the clip recorder goes, inside the folder of the app.
fn clipping_folder() -> PathBuf { Path::new(addons::FOLDER).join(addons::PLACES[0]) }
fn is_clipping(name: &str) -> bool { Path::new(name).starts_with(clipping_folder()) }
pub fn has_clipping(folder: &Path) -> bool { folder.join(clipping_folder()).join(addons::FILES[0]).is_file() }
/// Also what an interrupted download left. A recorder that still saves its last clip ends by itself soon.
fn remove_clipping(folder: &Path) {
    for place in addons::PLACES {
        let place = folder.join(addons::FOLDER).join(place);
        for name in addons::FILES { let file = place.join(name); if file.is_file() { let _ = patient(100, || fs::remove_file(&file)); } }
        let _ = fs::remove_dir(place);
    }
    let _ = fs::remove_dir(folder.join(addons::FOLDER));
}

/// The folder it is installed in, if it still is.
pub fn installed(places: &Places) -> Option<PathBuf> { shell::user_text(&places.key, "InstallLocation").map(PathBuf::from).filter(|folder| folder.join(PROGRAM).is_file()) }

/// Where it goes when nothing else is chosen. Every person can write there, so no administrator is needed.
pub fn usual_folder(places: &Places) -> PathBuf { installed(places).unwrap_or_else(|| paths::local().join("Programs").join(TITLE)) }

/// A folder that holds other things gets one of its own inside.
pub fn own_folder(folder: &Path) -> PathBuf {
    let used = folder.parent().is_none() || !folder.join(PROGRAM).is_file() && fs::read_dir(folder).is_ok_and(|mut entries| entries.next().is_some());
    if used { folder.join(TITLE) } else { folder.into() }
}

/// Refuses what cannot work before anything is written.
pub fn check_folder(text: &str) -> Out<PathBuf> {
    let text = text.trim().trim_matches('"').trim();
    let folder = Path::new(text);
    let drive = text.as_bytes().get(..3).is_some_and(|start| start[0].is_ascii_alphabetic() && start[1] == b':' && matches!(start[2], b'\\' | b'/'));
    if !drive && !text.starts_with(r"\\") || text[2..].contains(['<', '>', '"', '|', '?', '*', ':']) { return problem("Enter a whole path, like C:\\Games") }

    let folder = own_folder(&std::path::absolute(folder)?);
    if program::inside(&folder, &std::env::temp_dir()) { return problem("Windows empties this folder from time to time. Pick another one") }
    if folder.is_file() { return problem("This is a file. Pick a folder") }
    Ok(folder)
}

// Installing

/// Writes the files, the shortcuts and the entry in Windows. `step` hears how much is done.
pub fn install(package: &Package, wish: &Wish, places: &Places, step: &dyn Fn(f32)) -> Out {
    if program::running() { return problem(format!("{TITLE} is open. Close it first")) }
    let mut files = package.read()?;
    if !wish.clipping { files.retain(|(name, _)| !is_clipping(name)) }
    step(0.1);

    let refused = |error: std::io::Error| if error.kind() == std::io::ErrorKind::PermissionDenied { Fail::Problem("Windows does not allow writing to this folder. Pick another one".into()) } else { error.into() };
    fs::create_dir_all(&wish.folder).map_err(refused)?;
    let all = files.iter().map(|file| file.1.len()).sum::<usize>().max(1);
    let mut done = 0;
    for (name, bytes) in &files {
        if packs::stays(&wish.folder, Path::new(name)) { done += bytes.len(); continue }
        let to = wish.folder.join(name);
        if let Some(folder) = to.parent() { fs::create_dir_all(folder).map_err(refused)? }

        // First next to it, so a full disk never leaves half a program behind.
        let new = paths::with(&to, ".new");
        let written = (|| {
            let mut stream = fs::File::create(&new)?;
            for part in bytes.chunks(1 << 20) { stream.write_all(part)?; done += part.len(); step(0.1 + 0.75 * done as f32 / all as f32) }
            stream.sync_all()?;
            drop(stream);
            patient(if is_clipping(name) { 100 } else { 20 }, || fs::rename(&new, &to))
        })();
        if let Err(error) = written { let _ = fs::remove_file(&new); return Err(refused(error)) }
    }

    if !wish.clipping { remove_clipping(&wish.folder) }

    let target = wish.folder.join(PROGRAM);
    for (link, wanted) in places.links().iter().zip([wish.menu, wish.desktop]) {
        if wanted { if let Some(folder) = link.parent() { fs::create_dir_all(folder)? } shell::shortcut(link, &target, "", TITLE)? } else { drop_link(link, &wish.folder) }
    }
    if !wish.menu { drop_link(&places.uninstaller(), &wish.folder) }
    add_uninstallers(places, &wish.folder)?;
    step(0.95);

    let folder = wish.folder.to_string_lossy();
    let program = target.to_string_lossy();
    for (name, value) in [("DisplayName", TITLE), ("Publisher", "AstolfoHarem"), ("DisplayIcon", &*program), ("InstallLocation", &*folder), ("UninstallString", &format!("\"{program}\" --uninstall")), ("URLInfoAbout", updater::PROJECT)] {
        shell::set_user_text(&places.key, name, Some(value))?
    }
    for name in ["NoModify", "NoRepair"] { shell::set_user_number(&places.key, name, 1)? }
    note_version(places, all as u64)?;
    step(1.0);
    Ok(())
}

/// The uninstaller in the folder, and next to the shortcut in the start menu when there is one.
fn add_uninstallers(places: &Places, folder: &Path) -> Out {
    let add = |link: &Path| shell::shortcut(link, &folder.join(PROGRAM), "--uninstall", &format!("Uninstall {TITLE}"));
    add(&folder.join(UNINSTALLER))?;
    if places.links()[0].is_file() { add(&places.uninstaller())? }
    Ok(())
}

fn note_version(places: &Places, size: u64) -> Out {
    shell::set_user_text(&places.key, "DisplayVersion", Some(updater::version()))?;
    shell::set_user_number(&places.key, "EstimatedSize", (size >> 10) as u32)
}

/// After the app updated itself, Windows still lists the old version. Older installers made no uninstallers.
pub fn refresh(places: &Places, app: &Path) -> Out {
    let same = |one: &Path, two: &Path| plain(one) == plain(two);
    if !installed(places).is_some_and(|folder| same(&folder, app)) || shell::user_text(&places.key, "DisplayVersion").as_deref() == Some(updater::version()) { return Ok(()) }
    note_version(places, fs::metadata(app.join(PROGRAM))?.len() + packs::size())?;
    add_uninstallers(places, app)
}

fn plain(path: &Path) -> String { path.to_string_lossy().trim_end_matches('\\').to_lowercase() }

/// A virus scanner, or the app that is still closing, can hold a file for a moment.
fn patient(tries: u32, work: impl Fn() -> std::io::Result<()>) -> std::io::Result<()> {
    for _ in 0..tries { if work().is_ok() { return Ok(()) } pause(150) }
    work()
}

/// Removes a shortcut, but only when it leads to this folder.
fn drop_link(link: &Path, folder: &Path) {
    if !link.is_file() { return }
    if shell::shortcut_target(link).is_ok_and(|target| target.parent().is_some_and(|parent| plain(parent) == plain(folder))) { let _ = fs::remove_file(link); }
}

// Removing

/// A running program cannot delete itself, so a copy in the temporary folder does it.
fn copies() -> PathBuf { std::env::temp_dir().join("Caliburn uninstall") }

/// Starts the copy that removes this folder. With `back` the app opens again when it is not removed after all.
pub fn start_removal(back: bool) -> Out {
    clean();
    let folder = copies().join(super::tools::new_id());
    fs::create_dir_all(&folder)?;
    let copy = folder.join("Uninstall.exe");
    fs::copy(std::env::current_exe()?, &copy)?;
    let app = paths::app();
    shell::start(&shell::Program { file: copy.to_string_lossy().into(), arguments: format!("--uninstall \"{}\" {}{}", app.to_string_lossy().trim_end_matches('\\'), std::process::id(), if back { " back" } else { "" }), shell: false, folder: Some(folder) })
}

/// Copies from earlier removals. The one that runs right now cannot be deleted and stays.
pub fn clean() { if copies().is_dir() { let _ = paths::delete_folder(&copies()); for entry in fs::read_dir(copies()).into_iter().flatten().flatten() { let _ = fs::remove_dir_all(entry.path()); } } }

/// Deletes the app with its add-ons. With `everything` also the accounts and settings, with `clips` also the saved clips. Files that are not from the app always stay.
/// Returns whether the folder is gone.
pub fn remove(folder: &Path, everything: bool, clips: bool, places: &Places, step: &dyn Fn(f32)) -> Out<bool> {
    if program::running() { return problem(format!("{TITLE} is open. Close it first")) }
    if !folder.join(PROGRAM).is_file() { return problem("The app was not found in this folder") }

    // The program first: while it is in use, nothing else is touched.
    let program = folder.join(PROGRAM);
    patient(20, || fs::remove_file(&program)).map_err(|_| Fail::Problem(format!("{TITLE} is still in use. Close it first")))?;
    step(0.3);

    let drop_file = |name: &str| { let file = folder.join(name); if file.is_file() { let _ = patient(20, || fs::remove_file(&file)); } };
    for name in FILES { drop_file(name) }
    remove_clipping(folder);
    clipping::tidy(&places.clips);
    if clips {
        for (file, _) in clips::made(&places.clips, &folder.join("Clips.json")) { let _ = patient(20, || fs::remove_file(&file)); }
        let _ = fs::remove_dir(&places.clips);
    }
    packs::remove_ours(folder);
    if everything { for name in SAVED { drop_file(name); for copy in COPIES { drop_file(&format!("{name}{copy}")) } } }
    step(0.5);
    if everything {
        for name in SAVED_FOLDERS {
            let saved = folder.join(name);
            if saved.is_dir() { let _ = patient(20, || paths::delete_folder(&saved).map_err(|_| std::io::ErrorKind::Other.into())); }
        }
    }
    step(0.8);

    for link in places.links().into_iter().chain([places.uninstaller()]) { drop_link(&link, folder) }
    engine::forget_startup(&program)?;
    if shell::user_text(&places.key, "InstallLocation").is_some_and(|listed| plain(Path::new(&listed)) == plain(folder)) { shell::delete_user_key(&places.key)? }

    // Only works when nothing is left inside.
    for name in ["Licenses", "Tools"] { let _ = fs::remove_dir(folder.join(name)); }
    let gone = patient_empty(folder);
    step(1.0);
    Ok(gone)
}

fn patient_empty(folder: &Path) -> bool {
    for _ in 0..10 {
        if fs::read_dir(folder).is_ok_and(|mut entries| entries.next().is_some()) { return false }
        if fs::remove_dir(folder).is_ok() || !folder.exists() { return true }
        pause(150)
    }
    false
}

/// Waits for the program that started this copy.
pub fn wait_for(process: u32) { players::wait_for_end(process, 20_000) }
