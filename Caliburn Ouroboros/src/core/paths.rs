//! Everything the app saves sits in one folder: next to the exe, or in %LOCALAPPDATA% when that is read-only.
use super::Out;
use super::tools::{lock, new_id, pause};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_LocalAppData, FOLDERID_ProgramFilesX86, FOLDERID_Programs, FOLDERID_Videos, KF_FLAG_DEFAULT, KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath};
use windows::core::GUID;

static APP: LazyLock<PathBuf> = LazyLock::new(|| std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf)).unwrap_or_default());
static DATA: Mutex<Option<PathBuf>> = Mutex::new(None);
static ROBLOX: Mutex<Option<PathBuf>> = Mutex::new(None);

/// The folder of the program.
pub fn app() -> PathBuf { APP.clone() }
/// The folder with everything that is saved.
pub fn data() -> PathBuf { lock(&DATA).clone().unwrap_or_else(app) }
pub fn inside(name: &str) -> PathBuf { data().join(name) }

pub fn accounts() -> PathBuf { inside("AccountData.json") }
pub fn settings() -> PathBuf { inside("RAMSettings.ini") }
pub fn theme() -> PathBuf { inside("RAMTheme.ini") }
pub fn themes() -> PathBuf { inside("Themes") }
pub fn recent() -> PathBuf { inside("RecentGames.json") }
pub fn history() -> PathBuf { inside("History.json") }
pub fn favorites() -> PathBuf { inside("FavoriteGames.json") }
pub fn browser_config() -> PathBuf { inside("BrowserConfig.json") }
pub fn login_checks() -> PathBuf { inside("LoginChecks.json") }
/// Which game each saved clip shows.
pub fn clip_facts() -> PathBuf { inside("Clips.json") }
pub fn proxies() -> PathBuf { inside("proxies.txt") }
pub fn extension() -> PathBuf { inside("extension") }
pub fn client_settings() -> PathBuf { inside("CustomClientAppSettings.json") }
pub fn no_encryption() -> PathBuf { inside("NoEncryption.IUnderstandTheRisks.iautamor") }
pub fn no_773_fix() -> PathBuf { inside("no773fix.txt") }
pub fn log() -> PathBuf { inside("log.txt") }
pub fn dumps() -> PathBuf { inside("AccountDumps") }
pub fn games() -> PathBuf { inside("GameData") }
pub fn photos() -> PathBuf { games().join("Photos") }
pub fn browsers() -> PathBuf { inside("Browsers") }
pub fn webview() -> PathBuf { inside("WebView") }
pub fn update() -> PathBuf { inside("Update") }

fn known(folder: &GUID) -> PathBuf {
    unsafe {
        // A folder somebody deleted still has its place, and is made again when something is saved there.
        let Ok(text) = SHGetKnownFolderPath(folder, KF_FLAG_DEFAULT, None).or_else(|_| SHGetKnownFolderPath(folder, KF_FLAG_DONT_VERIFY, None)) else { return PathBuf::new() };
        let path = PathBuf::from(text.to_string().unwrap_or_default());
        windows::Win32::System::Com::CoTaskMemFree(Some(text.0 as _));
        path
    }
}

pub fn local() -> PathBuf { known(&FOLDERID_LocalAppData) }
pub fn desktop() -> PathBuf { known(&FOLDERID_Desktop) }
/// Where clips are saved. Tests have a folder of their own.
pub fn clips() -> PathBuf { if own_roblox() { inside("Clips") } else { real_clips() } }
pub fn real_clips() -> PathBuf { known(&FOLDERID_Videos).join("Caliburn Clips") }
/// Shortcuts in here are listed in the start menu.
pub fn start_menu() -> PathBuf { known(&FOLDERID_Programs) }

/// Where Roblox keeps its logs and versions.
pub fn roblox_data() -> PathBuf { lock(&ROBLOX).clone().unwrap_or_else(|| known(&FOLDERID_LocalAppData).join("Roblox")) }

/// Whether another folder than the real one is used.
pub fn own_roblox() -> bool { lock(&ROBLOX).is_some() }

/// The folders Roblox is installed in.
pub fn roblox_versions() -> Vec<PathBuf> {
    let mut folders = vec![roblox_data().join("Versions")];
    if lock(&ROBLOX).is_none() { folders.push(known(&FOLDERID_ProgramFilesX86).join("Roblox").join("Versions")) }
    folders
}

/// Tests use another folder, so nothing of the real Roblox is touched.
pub fn choose_roblox(folder: &Path) { *lock(&ROBLOX) = Some(folder.to_path_buf()) }

pub fn choose(folder: Option<&str>) -> Out {
    let data = match folder.filter(|folder| !folder.is_empty()) {
        Some(folder) => std::path::absolute(folder)?,
        None if can_write(&app()) => app(),
        None => known(&FOLDERID_LocalAppData).join("Caliburn Account Manager"),
    };

    fs::create_dir_all(&data)?;
    *lock(&DATA) = Some(data);
    Ok(())
}

pub fn chosen() -> bool { lock(&DATA).is_some() }

fn can_write(folder: &Path) -> bool {
    let probe = folder.join(format!(".{}", new_id()));
    let good = fs::write(&probe, "").is_ok();
    let _ = fs::remove_file(probe);
    good
}

/// Writes to a temporary file first, so a crash never leaves half a file behind.
pub fn write_safely(file: &Path, data: &[u8]) -> Out {
    static WRITING: Mutex<()> = Mutex::new(());
    let _one = lock(&WRITING);
    let temporary = with(file, ".tmp");

    let mut stream = fs::File::create(&temporary)?;
    stream.write_all(data)?;
    stream.sync_all()?;
    drop(stream);

    for attempt in 0.. {
        // In one step. ReplaceFileW leaves a moment without any file.
        let done = fs::rename(&temporary, file).map_err(super::Fail::from);
        // A sync program or virus scanner can hold the file for a moment.
        if done.is_ok() || attempt == 4 { return done }
        pause(100);
    }

    Ok(())
}

/// The text of a file, without the mark some editors put in front.
pub fn read_text(file: &Path) -> Out<String> {
    let bytes = fs::read(file)?;
    let wide = |from: fn([u8; 2]) -> u16| String::from_utf16_lossy(&bytes[2..].chunks_exact(2).map(|pair| from([pair[0], pair[1]])).collect::<Vec<_>>());

    Ok(match bytes.as_slice() {
        [0xFF, 0xFE, ..] => wide(u16::from_le_bytes),
        [0xFE, 0xFF, ..] => wide(u16::from_be_bytes),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => String::from_utf8_lossy(&bytes).into_owned(),
    })
}

/// The same path with something behind it, like AccountData.json.bak.
pub fn with(file: &Path, ending: &str) -> PathBuf { let mut name = file.as_os_str().to_owned(); name.push(ending); name.into() }

pub fn file_name(file: &Path) -> String { file.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default() }

pub fn delete_folder(folder: &Path) -> Out {
    if !folder.is_dir() { return Ok(()) }
    writable(folder)?;
    Ok(fs::remove_dir_all(folder)?)
}

/// Windows refuses to delete files that are marked read-only.
#[allow(clippy::permissions_set_readonly_false)]
fn writable(folder: &Path) -> Out {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let mut rights = entry.metadata()?.permissions();
        if rights.readonly() { rights.set_readonly(false); let _ = fs::set_permissions(entry.path(), rights); }
        if entry.file_type()?.is_dir() { writable(&entry.path())? }
    }

    Ok(())
}
