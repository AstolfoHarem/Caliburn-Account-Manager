//! Files and text that come from other programs: dropped on the window, pasted, or picked in the file window.
use std::{path::PathBuf, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}}};
use windows::{
    Win32::{
        Foundation::{HGLOBAL, HWND, POINTL},
        System::{Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, TYMED_HGLOBAL}, DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard}, Memory::{GlobalLock, GlobalSize, GlobalUnlock}, Ole::{CF_HDROP, CF_UNICODETEXT, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, IDropTarget, IDropTarget_Impl, OleInitialize, RegisterDragDrop, ReleaseStgMedium}, SystemServices::MODIFIERKEYS_FLAGS},
        UI::Shell::{Common::COMDLG_FILTERSPEC, DragQueryFileW, FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FileOpenDialog, HDROP, IFileOpenDialog, SIGDN_FILESYSPATH},
    },
    core::{Ref, implement, w},
};

pub enum Dropped { Text(String), Files(Vec<Vec<u8>>) }
pub type Inbox = Arc<Mutex<Vec<Dropped>>>;

static OVER: AtomicBool = AtomicBool::new(false);
/// True while something is held above the window.
pub fn over() -> bool { OVER.load(Ordering::Relaxed) }

/// Reads files on another thread. One that is far too big is only started, the form says so.
fn read(files: Vec<PathBuf>, inbox: Inbox, ctx: egui::Context) {
    if files.is_empty() { return }
    std::thread::spawn(move || {
        use std::io::Read;
        let bytes: Vec<Vec<u8>> = files.into_iter().take(12).filter_map(|f| { let mut out = vec![]; std::fs::File::open(f).ok()?.take(5 * 1024 * 1024 + 1).read_to_end(&mut out).ok()?; Some(out) }).collect();
        if let Ok(mut inbox) = inbox.lock() { inbox.push(Dropped::Files(bytes)) }
        ctx.request_repaint()
    });
}

fn files_in(drop: HDROP) -> Vec<PathBuf> {
    unsafe {
        let n = DragQueryFileW(drop, u32::MAX, None);
        (0..n).map(|i| { let mut name = vec![0u16; DragQueryFileW(drop, i, None) as usize + 1]; let len = DragQueryFileW(drop, i, Some(&mut name)) as usize; PathBuf::from(String::from_utf16_lossy(&name[..len])) }).collect()
    }
}
fn text_at(memory: HGLOBAL) -> String {
    unsafe {
        let start = GlobalLock(memory) as *const u16;
        if start.is_null() { return String::new() }
        let all = std::slice::from_raw_parts(start, GlobalSize(memory) / 2);
        let text = String::from_utf16_lossy(&all[..all.iter().position(|c| *c == 0).unwrap_or(all.len())]);
        _ = GlobalUnlock(memory);
        text
    }
}

fn wanted(format: u16) -> FORMATETC { FORMATETC { cfFormat: format, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 } }
fn take<T>(data: &IDataObject, format: u16, read: impl FnOnce(HGLOBAL) -> T) -> Option<T> {
    unsafe {
        let mut medium: STGMEDIUM = data.GetData(&wanted(format)).ok()?;
        let out = read(medium.u.hGlobal);
        ReleaseStgMedium(&mut medium);
        Some(out)
    }
}

#[implement(IDropTarget)]
struct Target { inbox: Inbox, ctx: egui::Context }
impl Target {
    fn show(&self, on: bool, effect: *mut DROPEFFECT) { OVER.store(on, Ordering::Relaxed); if !effect.is_null() { unsafe { *effect = if on { DROPEFFECT_COPY } else { DROPEFFECT_NONE } } } self.ctx.request_repaint() }
}
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        let usable = data.as_ref().is_some_and(|d| unsafe { [CF_HDROP.0, CF_UNICODETEXT.0].iter().any(|f| d.QueryGetData(&wanted(*f)).is_ok()) });
        self.show(usable, effect);
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> { unsafe { *effect = if over() { DROPEFFECT_COPY } else { DROPEFFECT_NONE } } Ok(()) }
    fn DragLeave(&self) -> windows::core::Result<()> { self.show(false, std::ptr::null_mut()); Ok(()) }
    fn Drop(&self, data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        self.show(false, std::ptr::null_mut());
        if let Some(data) = data.as_ref() {
            if let Some(files) = take(data, CF_HDROP.0, |m| files_in(HDROP(m.0))).filter(|f| !f.is_empty()) { read(files, self.inbox.clone(), self.ctx.clone()) }
            else if let Some(text) = take(data, CF_UNICODETEXT.0, text_at) && let Ok(mut inbox) = self.inbox.lock() { inbox.push(Dropped::Text(text)) }
        }
        unsafe { *effect = DROPEFFECT_COPY }
        self.ctx.request_repaint();
        Ok(())
    }
}

/// Lets things be dropped on the window.
pub fn listen(window: HWND, inbox: Inbox, ctx: egui::Context) {
    unsafe {
        if OleInitialize(None).is_err() { return }
        let target: IDropTarget = Target { inbox, ctx }.into();
        _ = RegisterDragDrop(window, &target);
    }
}

/// Files that were copied in the file explorer.
pub fn paste(inbox: Inbox, ctx: egui::Context, window: HWND) {
    let files = unsafe {
        if OpenClipboard(Some(window)).is_err() { return }
        let files = GetClipboardData(CF_HDROP.0 as u32).map(|h| files_in(HDROP(h.0))).unwrap_or_default();
        _ = CloseClipboard();
        files
    };
    read(files, inbox, ctx)
}
/// A picture that was copied, for example a screenshot.
pub fn paste_picture(picture: &egui::ColorImage, inbox: Inbox, ctx: egui::Context) {
    let (w, h) = (picture.width() as u32, picture.height() as u32);
    let bytes: Vec<u8> = picture.pixels().iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
    std::thread::spawn(move || {
        let mut out = std::io::Cursor::new(vec![]);
        if image::write_buffer_with_format(&mut out, &bytes, w, h, image::ColorType::Rgba8, image::ImageFormat::Png).is_ok() && let Ok(mut inbox) = inbox.lock() { inbox.push(Dropped::Files(vec![out.into_inner()])) }
        ctx.request_repaint()
    });
}

/// Asks for pictures in the file window of Windows.
pub fn pick(inbox: Inbox, ctx: egui::Context, window: HWND) {
    let window = window.0 as isize;
    std::thread::spawn(move || {
        let files = unsafe {
            if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() { return }
            let files = ask(HWND(window as _)).unwrap_or_default();
            CoUninitialize();
            files
        };
        read(files, inbox, ctx)
    });
}
unsafe fn ask(window: HWND) -> windows::core::Result<Vec<PathBuf>> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(FOS_ALLOWMULTISELECT | FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM)?;
        dialog.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("Pictures"), pszSpec: w!("*.png;*.jpg;*.jpeg;*.webp;*.gif") }])?;
        dialog.Show(Some(window))?;
        let items = dialog.GetResults()?;
        let mut files = vec![];
        for i in 0..items.GetCount()? {
            let name = items.GetItemAt(i)?.GetDisplayName(SIGDN_FILESYSPATH)?;
            files.push(PathBuf::from(name.to_string().unwrap_or_default()));
            CoTaskMemFree(Some(name.0 as _))
        }
        Ok(files)
    }
}
