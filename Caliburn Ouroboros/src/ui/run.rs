//! Opens the window and keeps it running.
use super::{app::{App, Backend, Msg}, drop, paint, window::Window};
use std::sync::mpsc;
use windows::Win32::{Foundation::{HWND, LPARAM, LRESULT, WPARAM}, UI::{Shell::{DefSubclassProc, SetWindowSubclass}, WindowsAndMessaging::{PBT_APMRESUMEAUTOMATIC, SC_MAXIMIZE, WM_DISPLAYCHANGE, WM_ENDSESSION, WM_POWERBROADCAST, WM_SYSCOMMAND}}};

/// How the window is opened.
pub struct Start {
    pub backend: Backend,
    /// Hands out the way for news, before anything is asked.
    pub news: Box<dyn FnOnce(News)>,
    /// The saved window size, before the settings are read by the page
    pub scale: f32,
    /// The name of the theme, for the first pictures
    pub pack: String,
    /// The message a second copy sends to show this one
    pub show: u32,
    /// Tests stay outside the screen.
    pub away: Option<(i32, i32)>,
    /// Pictures of the window, for tests: seconds, file
    pub shots: Vec<(f64, String)>,
    /// What a test does by itself: seconds, step
    pub steps: Vec<(f64, String)>,
    pub ready: Box<dyn FnOnce(HWND)>,
}
/// Sends news to the window from any thread.
#[derive(Clone)]
pub struct News { tx: mpsc::Sender<Msg>, ctx: egui::Context }
impl News { pub fn send(&self, name: &str, data: serde_json::Value) { self.tx.send(Msg::Event(name.into(), data)).ok(); self.ctx.request_repaint() } }

struct Hook { show: u32, news: News }
unsafe extern "system" fn hook(window: HWND, message: u32, w: WPARAM, l: LPARAM, _: usize, data: usize) -> LRESULT {
    let hook = unsafe { &*(data as *const Hook) };
    // The system menu can maximize it too, and must not cover the taskbar.
    if message == WM_SYSCOMMAND && w.0 as u32 & 0xfff0 == SC_MAXIMIZE { hook.news.send("maximize", serde_json::Value::Null); return LRESULT(0) }
    if message == hook.show && message != 0 { hook.news.send("reveal", serde_json::Value::Null); return LRESULT(0) }
    // Windows shuts down, restarts or signs out, and ends the app right after this.
    if message == WM_ENDSESSION && w.0 != 0 { crate::core::log::info("Windows is closing"); crate::core::program::save(); crate::core::engine::windows_ends(); last_clips(window) }
    // A closed laptop, another resolution, or awake again
    if message == WM_DISPLAYCHANGE || message == WM_POWERBROADCAST && w.0 as u32 == PBT_APMRESUMEAUTOMATIC { hook.news.send("screens", serde_json::Value::Null) }
    unsafe { DefSubclassProc(window, message, w, l) }
}

/// Windows shows why it has to wait when saving a clip takes longer than a few seconds.
fn last_clips(window: HWND) {
    use windows::{Win32::System::Shutdown::{ShutdownBlockReasonCreate, ShutdownBlockReasonDestroy}, core::HSTRING};
    if !crate::core::clipping::working() { return }
    unsafe { _ = ShutdownBlockReasonCreate(window, &HSTRING::from(super::lang::tr("Saving clip").to_string())) }
    crate::core::clipping::windows_ends();
    unsafe { _ = ShutdownBlockReasonDestroy(window) }
}

pub fn run(start: Start) -> eframe::Result {
    let ([x, y, w, h], dpi) = Window::start(start.scale);
    let place = start.away.map_or([x as f32 / dpi, y as f32 / dpi], |(x, y)| [x as f32 / dpi, y as f32 / dpi]);
    use crate::core::packs;
    packs::remember();
    // A theme can have only one big picture. The window does not wait long for it.
    let (icon_tx, icon_rx) = mpsc::channel();
    let pack = start.pack.clone();
    std::thread::spawn(move || icon_tx.send(super::themes::icon(&pack)));
    let (icon, late) = match icon_rx.recv_timeout(std::time::Duration::from_millis(60)) { Ok(icon) => (icon, None), Err(_) => (super::themes::icon(packs::FIRST), Some(icon_rx)) };
    let mut viewport = egui::ViewportBuilder::default().with_title("Caliburn Account Manager").with_transparent(true).with_decorations(false).with_has_shadow(false).with_drag_and_drop(false).with_icon(icon).with_inner_size([w as f32 / dpi, h as f32 / dpi]).with_position(place);
    if start.away.is_some() { viewport = viewport.with_taskbar(false).with_active(false) }
    // The driver's own wait for the screen keeps a processor core busy. `screen::pace` waits instead.
    let vsync = std::env::var("CALIBURN_PACE").is_ok_and(|p| p == "driver");
    let mut options = eframe::NativeOptions { viewport, persist_window: false, ..Default::default() };
    options.glow_options.vsync = vsync;
    eframe::run_native("Caliburn Account Manager", options, Box::new(move |cc| {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let handle = match cc.window_handle()?.as_raw() { RawWindowHandle::Win32(h) => HWND(h.hwnd.get() as _), _ => return Err("no window".into()) };
        super::lang::choose("");
        paint::install(&cc.egui_ctx);
        let (tx, rx) = mpsc::channel();
        let news = News { tx: tx.clone(), ctx: cc.egui_ctx.clone() };
        let data = Box::leak(Box::new(Hook { show: start.show, news: news.clone() }));
        unsafe { _ = SetWindowSubclass(handle, Some(hook), 1, data as *const Hook as usize) };
        (start.news)(news);
        let mut window = Window::new(handle);
        window.away = start.away;
        if let Some(gl) = &cc.gl { use eframe::glow::HasContext; crate::core::log::info(&format!("Draws with {}, screens: {}", unsafe { gl.get_parameter_string(eframe::glow::RENDERER) }, window.about())) }
        super::closed::watch(&cc.egui_ctx);
        if let Some(late) = late { let ctx = cc.egui_ctx.clone(); std::thread::spawn(move || if let Ok(icon) = late.recv() { ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(std::sync::Arc::new(icon)))) }); }
        let mut app = App::new(cc.egui_ctx.clone(), window, start.backend, tx, rx);
        app.pack = serde_json::json!({"name": start.pack});
        app.shots = start.shots;
        app.steps = start.steps;
        drop::listen(handle, app.dropped.clone(), cc.egui_ctx.clone());
        // A test window never takes the keyboard away from the person at the computer.
        if start.away.is_some() { unsafe { use windows::Win32::UI::WindowsAndMessaging::*; SetWindowLongPtrW(handle, GWL_EXSTYLE, GetWindowLongPtrW(handle, GWL_EXSTYLE) | WS_EX_NOACTIVATE.0 as isize); } }
        (start.ready)(handle);
        app.start();
        Ok(Box::new(app))
    }))
}

/// A window with the same hook gets what Windows sends when it shuts down.
#[cfg(test)]
pub fn shut_down() {
    use windows::{Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, SendMessageW, WM_QUERYENDSESSION, WINDOW_EX_STYLE, WS_OVERLAPPED}, core::w};
    let data = Box::new(Hook { show: 0, news: News { tx: mpsc::channel().0, ctx: Default::default() } });
    unsafe {
        let window = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!(""), WS_OVERLAPPED, 0, 0, 10, 10, None, None, None, None).unwrap();
        assert!(SetWindowSubclass(window, Some(hook), 1, &*data as *const Hook as usize).as_bool());
        assert_eq!(SendMessageW(window, WM_QUERYENDSESSION, None, None).0, 1);
        SendMessageW(window, WM_ENDSESSION, Some(WPARAM(1)), None);
        DestroyWindow(window).unwrap();
    }
}
