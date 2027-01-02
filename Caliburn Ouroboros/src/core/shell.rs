//! What Windows does for the app: open links and programs, pick files, the clipboard and the registry.
use super::local::wide;
use super::tools::{lock, pause};
use super::{Fail, Out, problem};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::{ERROR_CANCELLED, GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile, STGM_READ};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{FLASHW_STOP, FLASHW_TIMERNOFG, FLASHW_TRAY, FLASHWINFO, FlashWindowEx, SW_SHOWNORMAL};
use windows::core::{HRESULT, HSTRING, Interface, PCWSTR};

// Starting

/// A program with its arguments, or a link or folder for Windows to open.
#[derive(Clone, Debug, Default)]
pub struct Program {
    pub file: String,
    pub arguments: String,
    /// Windows picks the program that opens this.
    pub shell: bool,
    pub folder: Option<PathBuf>,
}

type Starter = Arc<dyn Fn(&Program) -> Out + Send + Sync>;
static STARTER: Mutex<Option<Starter>> = Mutex::new(None);

/// Tests start something else, so neither Roblox nor a browser ever opens.
pub fn start_with(starter: impl Fn(&Program) -> Out + Send + Sync + 'static) { *lock(&STARTER) = Some(Arc::new(starter)) }
#[cfg(test)]
pub fn start_for_real() { *lock(&STARTER) = None }

pub fn start(program: &Program) -> Out {
    let starter = lock(&STARTER).clone();
    if let Some(starter) = starter { return starter(program) }

    if program.shell {
        let program = program.clone();
        return on_own_thread(move || shell(&program));
    }

    use std::os::windows::process::CommandExt;
    let mut command = std::process::Command::new(&program.file);
    if !program.arguments.is_empty() { command.raw_arg(&program.arguments); }
    if let Some(folder) = &program.folder { command.current_dir(folder); }
    command.spawn()?;
    Ok(())
}

/// Opens a link, a file or a folder with the program Windows has for it.
pub fn open(target: &str) -> Out { start(&Program { file: target.into(), shell: true, ..Default::default() }) }

fn shell(program: &Program) -> Out {
    let (file, arguments, folder) = (HSTRING::from(&program.file), HSTRING::from(&program.arguments), program.folder.as_ref().map(|folder| HSTRING::from(folder.as_path())));

    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC,
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(arguments.as_ptr()),
        lpDirectory: folder.as_ref().map_or(PCWSTR::null(), |folder| PCWSTR(folder.as_ptr())),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };

    Ok(unsafe { ShellExecuteExW(&mut info) }?)
}

/// Links, dialogs and other parts of Windows need a thread that is set up for them.
fn on_own_thread<T: Send + 'static>(work: impl FnOnce() -> Out<T> + Send + 'static) -> Out<T> {
    let thread = std::thread::spawn(move || unsafe {
        let ready = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let result = super::ui::guarded(work);
        if ready.is_ok() { CoUninitialize() }
        result
    });
    thread.join().unwrap_or_else(|_| Err(Fail::Error("The thread stopped".into())))
}

/// What a picture from Windows begins with. Then its width, its height, and its colours.
pub const PLAIN: &[u8] = b"plain picture";

/// A picture Windows has of a file: a moment of a video, or the icon of a program. It is at most this large.
pub fn picture(file: &Path, width: i32, height: i32, icon: bool) -> Out<Vec<u8>> {
    let file = HSTRING::from(file);
    on_own_thread(move || unsafe {
        use windows::Win32::Foundation::SIZE;
        use windows::Win32::Graphics::Gdi::{BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDIBits, GetObjectW};
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&file, None)?;
        let bitmap = item.GetImage(SIZE { cx: width, cy: height }, if icon { SIIGBF_ICONONLY } else { SIIGBF_THUMBNAILONLY })?;

        let mut about = BITMAP::default();
        GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some(&mut about as *mut _ as _));
        let (wide, high) = (about.bmWidth.max(0) as usize, about.bmHeight.unsigned_abs() as usize);
        let mut colors = vec![0u8; wide * high * 4];
        let mut how = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: wide as i32, biHeight: -(high as i32), biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
        let screen = CreateCompatibleDC(None);
        let lines = GetDIBits(screen, bitmap, 0, high as u32, Some(colors.as_mut_ptr() as _), &mut how, DIB_RGB_COLORS);
        let _ = DeleteDC(screen);
        let _ = DeleteObject(bitmap.into());
        if lines as usize != high || colors.is_empty() { return problem("This picture can't be shown") }

        // Blue comes first, and see-through parts are darker. Old pictures have no see-through parts at all.
        let solid = !icon || colors.chunks_exact(4).all(|dot| dot[3] == 0);
        for dot in colors.chunks_exact_mut(4) {
            dot.swap(0, 2);
            if solid { dot[3] = 255 } else if dot[3] > 0 { for part in 0..3 { dot[part] = (dot[part] as u32 * 255 / dot[3] as u32).min(255) as u8 } }
        }
        Ok([PLAIN, &(wide as u32).to_le_bytes(), &(high as u32).to_le_bytes(), &colors].concat())
    })
}

/// Moves files into the recycle bin.
pub fn recycle(files: &[PathBuf]) {
    use std::os::windows::ffi::OsStrExt;
    // The list ends with an empty name.
    let list: Vec<u16> = files.iter().flat_map(|file| file.as_os_str().encode_wide().chain([0])).chain([0]).collect();
    let _ = on_own_thread(move || unsafe {
        let mut what = SHFILEOPSTRUCTW { wFunc: FO_DELETE, pFrom: PCWSTR(list.as_ptr()), fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT).0 as u16, ..Default::default() };
        SHFileOperationW(&mut what);
        Ok(())
    });
}

// Picking a file

static OWNER: AtomicIsize = AtomicIsize::new(0);

/// The window that dialogs belong to. It takes no clicks while one is open.
pub fn set_owner(window: isize) { OWNER.store(window, Ordering::Relaxed) }
pub fn owner() -> isize { OWNER.load(Ordering::Relaxed) }
/// The button in the taskbar blinks until the window is in front.
pub fn flash(on: bool) {
    if owner() == 0 { return }
    let how = FLASHWINFO { cbSize: size_of::<FLASHWINFO>() as u32, hwnd: HWND(owner() as _), dwFlags: if on { FLASHW_TRAY | FLASHW_TIMERNOFG } else { FLASHW_STOP }, uCount: 0, dwTimeout: 0 };
    unsafe { _ = FlashWindowEx(&how) }
}

/// Lets the user pick a file. The filters are names with their patterns. Closing the dialog counts as stopping.
pub fn pick(title: &'static str, filters: &'static [(&'static str, &'static str)]) -> Out<PathBuf> {
    on_own_thread(move || unsafe {
        let words: Vec<_> = filters.iter().map(|(name, pattern)| (wide(name), wide(pattern))).collect();
        let types: Vec<_> = words.iter().map(|(name, pattern)| COMDLG_FILTERSPEC { pszName: PCWSTR(name.as_ptr()), pszSpec: PCWSTR(pattern.as_ptr()) }).collect();

        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetTitle(&HSTRING::from(title))?;
        dialog.SetFileTypes(&types)?;
        dialog.SetOptions(dialog.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR)?;
        chosen(&dialog)
    })
}

/// Lets the user pick where a new file goes. Windows asks before it replaces one.
pub fn pick_new(title: &'static str, name: &str, ending: &'static str, filters: &'static [(&'static str, &'static str)]) -> Out<PathBuf> {
    let name = name.to_owned();
    on_own_thread(move || unsafe {
        let words: Vec<_> = filters.iter().map(|(name, pattern)| (wide(name), wide(pattern))).collect();
        let types: Vec<_> = words.iter().map(|(name, pattern)| COMDLG_FILTERSPEC { pszName: PCWSTR(name.as_ptr()), pszSpec: PCWSTR(pattern.as_ptr()) }).collect();

        let dialog: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetTitle(&HSTRING::from(title))?;
        dialog.SetFileTypes(&types)?;
        dialog.SetDefaultExtension(&HSTRING::from(ending))?;
        dialog.SetFileName(&HSTRING::from(name))?;
        dialog.SetOptions(dialog.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_OVERWRITEPROMPT | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR)?;
        chosen(&dialog)
    })
}

/// Shows the dialog and waits for the answer.
unsafe fn chosen(dialog: &IFileDialog) -> Out<PathBuf> {
    unsafe {
        let owner = OWNER.load(Ordering::Relaxed);
        match dialog.Show((owner != 0).then_some(HWND(owner as _))) {
            Err(error) if error.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => return Err(Fail::Cancelled),
            shown => shown?,
        }

        let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = PathBuf::from(String::from_utf16_lossy(name.as_wide()));
        CoTaskMemFree(Some(name.0 as _));
        Ok(path)
    }
}

/// Lets the user pick a folder.
pub fn pick_folder(title: &'static str) -> Out<PathBuf> {
    on_own_thread(move || unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetTitle(&HSTRING::from(title))?;
        dialog.SetOptions(dialog.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_PICKFOLDERS | FOS_NOCHANGEDIR)?;
        chosen(&dialog)
    })
}

// Shortcuts

pub fn shortcut(link: &Path, program: &Path, arguments: &str, about: &str) -> Out {
    let (link, program, arguments, about) = (link.to_path_buf(), program.to_path_buf(), arguments.to_owned(), about.to_owned());
    on_own_thread(move || unsafe {
        let shortcut: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let file = HSTRING::from(program.as_path());
        shortcut.SetPath(&file)?;
        shortcut.SetArguments(&HSTRING::from(arguments))?;
        shortcut.SetIconLocation(&file, 0)?;
        shortcut.SetDescription(&HSTRING::from(about))?;
        if let Some(folder) = program.parent() { shortcut.SetWorkingDirectory(&HSTRING::from(folder))? }
        Ok(shortcut.cast::<IPersistFile>()?.Save(&HSTRING::from(link.as_path()), true)?)
    })
}

/// The program a shortcut starts.
pub fn shortcut_target(link: &Path) -> Out<PathBuf> { Ok(read_shortcut(link)?.0) }

/// The program a shortcut starts, and its arguments.
pub fn read_shortcut(link: &Path) -> Out<(PathBuf, String)> {
    let link = link.to_path_buf();
    on_own_thread(move || unsafe {
        let shortcut: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        shortcut.cast::<IPersistFile>()?.Load(&HSTRING::from(link.as_path()), STGM_READ)?;
        let mut path = [0u16; 1024];
        shortcut.GetPath(&mut path, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)?;
        let mut arguments = [0u16; 1024];
        shortcut.GetArguments(&mut arguments)?;
        let text = |words: &[u16]| String::from_utf16_lossy(words.split(|word| *word == 0).next().unwrap_or_default());
        Ok((PathBuf::from(text(&path)), text(&arguments)))
    })
}

// Clipboard

/// Tests keep the clipboard of the user as it is.
#[cfg(any(test, debug_assertions, feature = "checks"))]
pub static PRETEND_CLIPBOARD: Mutex<Option<String>> = Mutex::new(None);

struct Clipboard;
impl Drop for Clipboard { fn drop(&mut self) { unsafe { let _ = CloseClipboard(); } } }

/// Another program may have it open for a moment.
fn open_clipboard() -> Out<Clipboard> {
    for _ in 0..10 {
        if unsafe { OpenClipboard(None) }.is_ok() { return Ok(Clipboard) }
        pause(50);
    }

    Err(Fail::Error("The clipboard is in use".into()))
}

pub fn copy(text: &str) -> Out {
    if text.is_empty() { return problem("There is nothing to copy") }

    #[cfg(any(test, debug_assertions, feature = "checks"))]
    if let Some(kept) = lock(&PRETEND_CLIPBOARD).as_mut() { *kept = text.into(); return Ok(()) }

    let text = wide(text);
    let _open = open_clipboard()?;

    unsafe {
        EmptyClipboard()?;
        let memory = GlobalAlloc(GMEM_MOVEABLE, text.len() * 2)?;
        let target = GlobalLock(memory) as *mut u16;
        if target.is_null() { let _ = GlobalFree(Some(memory)); return Err(Fail::Error("The clipboard has no room".into())) }
        std::ptr::copy_nonoverlapping(text.as_ptr(), target, text.len());
        let _ = GlobalUnlock(memory);

        if let Err(error) = SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(memory.0))) { let _ = GlobalFree(Some(memory)); return Err(error.into()) }
    }

    Ok(())
}

/// The text in the clipboard, or an empty one.
pub fn paste() -> Out<String> {
    #[cfg(any(test, debug_assertions, feature = "checks"))]
    if let Some(kept) = lock(&PRETEND_CLIPBOARD).as_ref() { return Ok(kept.clone()) }

    let _open = open_clipboard()?;

    unsafe {
        let Ok(data) = GetClipboardData(CF_UNICODETEXT.0 as u32) else { return Ok(String::new()) };
        let memory = HGLOBAL(data.0);
        let source = GlobalLock(memory) as *const u16;
        if source.is_null() { return Ok(String::new()) }
        let words = std::slice::from_raw_parts(source, GlobalSize(memory) / 2);
        let text = String::from_utf16_lossy(words.split(|word| *word == 0).next().unwrap_or_default());
        let _ = GlobalUnlock(memory);
        Ok(text)
    }
}

// Registry

fn read(root: HKEY, key: &str, name: &str, kind: REG_ROUTINE_FLAGS) -> Option<Vec<u8>> {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    let mut size = 0;

    unsafe {
        RegGetValueW(root, &key, &name, kind, None, None, Some(&mut size)).ok().ok()?;
        let mut data = vec![0u8; size as usize + 2];
        size = data.len() as u32;
        RegGetValueW(root, &key, &name, kind, None, Some(data.as_mut_ptr() as _), Some(&mut size)).ok().ok()?;
        data.truncate(size as usize);
        Some(data)
    }
}

fn read_text(root: HKEY, key: &str, name: &str) -> Option<String> {
    let data = read(root, key, name, RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ)?;
    let words: Vec<_> = data.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).take_while(|word| *word != 0).collect();
    Some(String::from_utf16_lossy(&words))
}

pub fn user_text(key: &str, name: &str) -> Option<String> { read_text(HKEY_CURRENT_USER, key, name) }
pub fn user_number(key: &str, name: &str) -> Option<u32> { read(HKEY_CURRENT_USER, key, name, RRF_RT_REG_DWORD)?.try_into().ok().map(u32::from_le_bytes) }
/// How Windows opens a kind of file or link.
pub fn class_text(key: &str) -> Option<String> { read_text(HKEY_CLASSES_ROOT, key, "") }

pub fn set_user_number(key: &str, name: &str, value: u32) -> Out { Ok(unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name), REG_DWORD.0, Some(&value as *const u32 as _), 4) }.ok()?) }

/// Deletes a key with everything in it.
pub fn delete_user_key(key: &str) -> Out {
    if key.trim_matches('\\').matches('\\').count() < 2 { return Err(Fail::Error(format!("{key} is not a key of this app"))) }
    let result = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(key)) };
    if result == windows::Win32::Foundation::ERROR_FILE_NOT_FOUND { Ok(()) } else { Ok(result.ok()?) }
}

/// Writes a text for this user, or removes it.
pub fn set_user_text(key: &str, name: &str, value: Option<&str>) -> Out {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));

    let result = unsafe {
        match value {
            Some(value) => { let value = wide(value); RegSetKeyValueW(HKEY_CURRENT_USER, &key, &name, REG_SZ.0, Some(value.as_ptr() as _), value.len() as u32 * 2) }
            None => RegDeleteKeyValueW(HKEY_CURRENT_USER, &key, &name),
        }
    };

    if value.is_none() && result == windows::Win32::Foundation::ERROR_FILE_NOT_FOUND { return Ok(()) }
    Ok(result.ok()?)
}
