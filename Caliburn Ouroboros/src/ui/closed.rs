//! A closed laptop or a screen that is off. Windows may not show what the graphics card draws then, so someone at a remote desktop keeps seeing the old picture.
//! What Windows draws itself still arrives, so it copies every finished picture into the window meanwhile.
use eframe::{egui_glow, glow::{self, HasContext}};
use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::{Arc, OnceLock, atomic::{AtomicBool, Ordering::Relaxed}};
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::{ERROR_SUCCESS, HANDLE, HWND};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Power::{DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, POWERBROADCAST_SETTING, PowerSettingRegisterNotification};
use windows::Win32::System::SystemServices::{GUID_CONSOLE_DISPLAY_STATE, GUID_LIDSWITCH_STATE_CHANGE};
use windows::Win32::UI::WindowsAndMessaging::{DEVICE_NOTIFY_CALLBACK, PBT_POWERSETTINGCHANGE};

/// The laptop is closed, the screen is off, a screen of its own is connected
static SHUT: AtomicBool = AtomicBool::new(false);
static DARK: AtomicBool = AtomicBool::new(false);
static OTHER: AtomicBool = AtomicBool::new(false);
static WINDOW: OnceLock<egui::Context> = OnceLock::new();

/// Whether nobody at the computer can see a screen.
pub fn off() -> bool {
    #[cfg(any(debug_assertions, feature = "checks"))]
    if *{ static PRETEND: OnceLock<bool> = OnceLock::new(); PRETEND.get_or_init(|| std::env::var("CALIBURN_CLOSED").is_ok()) } { return true }
    nobody_sees(SHUT.load(Relaxed), DARK.load(Relaxed), OTHER.load(Relaxed))
}
fn nobody_sees(shut: bool, dark: bool, other: bool) -> bool { dark || shut && !other }

/// Listens for the lid and the screen. Windows says right away how both are.
pub fn watch(ctx: &egui::Context) {
    if WINDOW.set(ctx.clone()).is_err() { return }
    look();
    for what in [GUID_LIDSWITCH_STATE_CHANGE, GUID_CONSOLE_DISPLAY_STATE] {
        // It listens as long as the program runs.
        let ask = Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS { Callback: Some(heard), Context: std::ptr::null_mut() }));
        let mut handle = std::ptr::null_mut();
        _ = unsafe { PowerSettingRegisterNotification(&what, DEVICE_NOTIFY_CALLBACK, HANDLE(ask as *mut _ as _), &mut handle) };
    }
}
unsafe extern "system" fn heard(_: *const c_void, kind: u32, setting: *const c_void) -> u32 {
    if kind != PBT_POWERSETTINGCHANGE || setting.is_null() { return 0 }
    let setting = unsafe { &*(setting as *const POWERBROADCAST_SETTING) };
    let (before, zero) = (off(), setting.Data[0] == 0);
    #[cfg(test)]
    check::HEARD.lock().unwrap().push((setting.PowerSetting, zero));
    if setting.PowerSetting == GUID_LIDSWITCH_STATE_CHANGE { SHUT.store(zero, Relaxed) } else if setting.PowerSetting == GUID_CONSOLE_DISPLAY_STATE { DARK.store(zero, Relaxed) }
    look();
    if off() != before { changed() }
    0
}
/// Looks whether a closed laptop still has another screen.
pub fn look() {
    let before = off();
    OTHER.store(screens().is_some_and(|all| all.into_iter().any(real)), Relaxed);
    if off() != before { changed() }
}
fn changed() {
    crate::core::log::info(if off() { "The laptop is closed or its screen is off: Windows draws the window" } else { "The screen is on: the graphics card draws the window" });
    if let Some(ctx) = WINDOW.get() { ctx.request_repaint() }
}

/// How the active screens are connected
fn screens() -> Option<Vec<DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY>> {
    unsafe {
        let (mut paths, mut modes) = (0, 0);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths, &mut modes) != ERROR_SUCCESS { return None }
        let (mut path, mut mode) = (vec![DISPLAYCONFIG_PATH_INFO::default(); paths as usize], vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize]);
        if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut paths, path.as_mut_ptr(), &mut modes, mode.as_mut_ptr(), None) != ERROR_SUCCESS { return None }
        path.truncate(paths as usize);
        Some(path.iter().map(|p| p.targetInfo.outputTechnology).collect())
    }
}
/// Neither the laptop's own screen nor one that only exists for a remote desktop
fn real(how: DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY) -> bool {
    ![DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INDIRECT_VIRTUAL].contains(&how)
}

/// The last thing every picture draws. Costs nothing while the screen is on.
pub fn paint(ctx: &egui::Context, window: HWND) {
    if !off() { PICTURE.with(|p| if p.borrow().is_some() { *p.borrow_mut() = None }); return }
    let window = window.0 as isize;
    let copy = egui_glow::CallbackFn::new(move |info, painter| copy(HWND(window as _), info.screen_size_px, painter.gl()));
    ctx.layer_painter(egui::LayerId::new(egui::Order::Debug, egui::Id::new("closed"))).add(egui::PaintCallback { rect: ctx.content_rect(), callback: Arc::new(copy) });
}

thread_local!(static PICTURE: RefCell<Option<Picture>> = const { RefCell::new(None) });
struct Picture { size: [u32; 2], place: HDC, bitmap: HBITMAP, before: HGDIOBJ, bits: *mut u8 }
impl Picture {
    fn new([w, h]: [u32; 2]) -> Option<Picture> {
        // Both start with the lowest line.
        let head = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w as i32, biHeight: h as i32, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
        unsafe {
            let place = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            match CreateDIBSection(Some(place), &head, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(bitmap) if !bits.is_null() => { let before = SelectObject(place, bitmap.into()); Some(Picture { size: [w, h], place, bitmap, before, bits: bits as _ }) }
                _ => { _ = DeleteDC(place); None }
            }
        }
    }
}
impl Drop for Picture { fn drop(&mut self) { unsafe { SelectObject(self.place, self.before); _ = DeleteObject(self.bitmap.into()); _ = DeleteDC(self.place); } } }

fn copy(window: HWND, size: [u32; 2], gl: &glow::Context) {
    let [w, h] = size;
    if w == 0 || h == 0 { return }
    PICTURE.with(|p| {
        let mut p = p.borrow_mut();
        if p.as_ref().is_none_or(|p| p.size != size) { *p = None; *p = Picture::new(size) }
        let Some(p) = p.as_ref() else { return };
        unsafe {
            let bits = std::slice::from_raw_parts_mut(p.bits, w as usize * h as usize * 4);
            gl.read_pixels(0, 0, w as i32, h as i32, glow::BGRA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(bits)));
            let place = GetDC(Some(window));
            // Together with how much shows through, so the soft edge stays
            _ = BitBlt(place, 0, 0, w as i32, h as i32, Some(p.place), 0, 0, SRCCOPY);
            _ = GdiFlush();
            ReleaseDC(Some(window), place);
        }
    })
}

#[cfg(test)]
mod check {
    use super::*;

    pub static HEARD: std::sync::Mutex<Vec<(windows::core::GUID, bool)>> = std::sync::Mutex::new(vec![]);

    /// Windows answers right away: this PC has a screen, and maybe a lid.
    #[test]
    fn hears_the_lid_and_the_screen() {
        watch(&egui::Context::default());
        let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while HEARD.lock().unwrap().len() < 2 && std::time::Instant::now() < until { std::thread::sleep(std::time::Duration::from_millis(20)) }
        let heard = HEARD.lock().unwrap().clone();
        println!("       lid closed: {:?}, screen off: {:?}, others: {}", heard.iter().rfind(|h| h.0 == GUID_LIDSWITCH_STATE_CHANGE).map(|h| h.1), heard.iter().rfind(|h| h.0 == GUID_CONSOLE_DISPLAY_STATE).map(|h| h.1), OTHER.load(Relaxed));
        assert!(heard.iter().any(|h| h.0 == GUID_CONSOLE_DISPLAY_STATE), "nothing was heard");
        assert_eq!(off(), nobody_sees(SHUT.load(Relaxed), DARK.load(Relaxed), OTHER.load(Relaxed)));
    }

    #[test]
    fn when_nobody_sees_it() {
        for (shut, dark, other, off) in [(false, false, false, false), (true, false, false, true), (true, false, true, false), (false, true, false, true), (true, true, true, true), (false, false, true, false)] { assert_eq!(nobody_sees(shut, dark, other), off, "{shut} {dark} {other}") }
        assert!(real(DISPLAYCONFIG_OUTPUT_TECHNOLOGY_HDMI) && !real(DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL) && !real(DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INDIRECT_VIRTUAL));
        screens().expect("Windows says how the screens are connected");
    }

    /// The colours and how much shows through arrive in the window, the lowest line below.
    #[test]
    fn a_picture_for_the_window() {
        let p = Picture::new([3, 2]).expect("a picture");
        unsafe {
            std::slice::from_raw_parts_mut(p.bits, 24)[..4].copy_from_slice(&[10, 20, 30, 255]);
            _ = GdiFlush();
            assert_eq!((GetPixel(p.place, 0, 1).0, GetPixel(p.place, 0, 0).0), (30 | 20 << 8 | 10 << 16, 0));
        }
    }
}
