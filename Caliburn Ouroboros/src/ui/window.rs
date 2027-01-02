//! Size and place of the real window. All numbers are screen pixels.
use windows::Win32::{
    Foundation::{HWND, POINT, RECT},
    System::{Com::{CLSCTX_INPROC_SERVER, CoCreateInstance}, SystemServices::SS_BLACKRECT},
    Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, MonitorFromRect, MonitorFromWindow},
    UI::{HiDpi::GetDpiForWindow, Shell::{ITaskbarList2, TaskbarList}, Input::KeyboardAndMouse::{GetAsyncKeyState, GetKeyState}, WindowsAndMessaging::*},
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode { Card, Full, Pill }

pub struct Window { hidden: std::cell::Cell<(bool, Option<std::time::Instant>)>, wait: std::cell::Cell<Option<([i32; 2], std::time::Instant)>>, pub handle: HWND, pub mode: Mode, pub before: Option<[i32; 4]> /* place before it was maximized */, pub away: Option<(i32, i32)> /* tests stay outside the screen */, pub cinema: Option<Cinema> }
/// A video fills the whole screen: what the window was like before, whether it is above everything else, and the black line at the end of the screen.
pub struct Cinema { place: [i32; 4], whole: Option<[i32; 4]>, up: bool, line: Option<HWND> }

fn area_of(monitor: HMONITOR) -> RECT {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { _ = GetMonitorInfoW(monitor, &mut info) };
    info.rcWork
}
/// Brings a saved place back into view when screens have changed.
fn on_screen([mut x, mut y, mut w, mut h]: [i32; 4]) -> [i32; 4] {
    let area = area_of(unsafe { MonitorFromRect(&RECT { left: x, top: y, right: x + w, bottom: y + h }, MONITOR_DEFAULTTONEAREST) });
    w = w.min(area.right - area.left);
    h = h.min(area.bottom - area.top);
    x = x.min(area.right - w).max(area.left);
    y = y.min(area.bottom - h).max(area.top);
    [x, y, w, h]
}

impl Window {
    pub fn new(handle: HWND) -> Window { Window { hidden: Default::default(), wait: Default::default(), handle, mode: Mode::Card, before: None, away: None, cinema: None } }
    fn area(&self) -> RECT { area_of(unsafe { MonitorFromWindow(self.handle, MONITOR_DEFAULTTONEAREST) }) }
    pub fn dpi(&self) -> f32 { unsafe { GetDpiForWindow(self.handle) as f32 / 96.0 } }
    pub fn bounds(&self) -> [i32; 4] { let mut r = RECT::default(); unsafe { _ = GetWindowRect(self.handle, &mut r) }; [r.left, r.top, r.right - r.left, r.bottom - r.top] }
    /// False for the moment between asking for another size and getting it.
    pub fn settled(&self, size: egui::Vec2) -> bool {
        let Some(([w, h], since)) = self.wait.get() else { return true };
        let there = (size.x - w as f32).abs() < 3.0 && (size.y - h as f32).abs() < 3.0 || since.elapsed().as_millis() > 400;
        if there { self.wait.set(None) }
        there
    }
    /// Where it is on which screens, for the log
    pub fn about(&self) -> String {
        let [x, y, w, h] = self.bounds();
        let (number, area) = (unsafe { GetSystemMetrics(SM_CMONITORS) }, self.area());
        format!("{number} with {} x {} for windows, {} %, window {w} x {h} at {x}, {y}{}", area.right - area.left, area.bottom - area.top, (self.dpi() * 100.0).round(), if crate::cover::away(self.handle) { ", not shown" } else { "" })
    }
    pub fn minimized(&self) -> bool { unsafe { IsIconic(self.handle).as_bool() } }
    fn centered(&self, w: i32, h: i32) -> [i32; 4] {
        let area = self.area();
        let (w, h) = (w.min(area.right - area.left), h.min(area.bottom - area.top));
        [area.left + (area.right - area.left - w) / 2, area.top + (area.bottom - area.top - h) / 2, w, h]
    }
    pub fn place(&self, [x, y, w, h]: [i32; 4], top: bool) {
        let (x, y) = self.away.unwrap_or((x, y));
        self.wait.set(Some(([w, h], std::time::Instant::now())));
        unsafe { _ = SetWindowPos(self.handle, Some(if top { HWND_TOPMOST } else { HWND_NOTOPMOST }), x, y, w, h, SWP_NOACTIVATE | SWP_NOOWNERZORDER) }
    }
    /// `scale` = screen pixels per point.
    pub fn set_mode(&mut self, mode: Mode, scale: f32, bounds: &str, pill: &str, top: bool) {
        self.mode = mode;
        if let Some(line) = self.cinema.take().and_then(|cinema| cinema.line) { unsafe { _ = DestroyWindow(line) }; self.tell_taskbar(false) }
        self.before = None;
        self.place(self.usual(scale, bounds, pill), top || mode == Mode::Pill);
    }
    /// The screens changed, for example because the laptop was closed. Goes to where it was last left, or as close to it as the screens allow now.
    pub fn fit(&self, scale: f32, bounds: &str, pill: &str, top: bool) {
        if self.cinema.is_some() { return self.fill() }
        let place = if self.before.is_some() { let a = self.area(); [a.left, a.top, a.right - a.left, a.bottom - a.top] } else { self.usual(scale, bounds, pill) };
        if place != self.bounds() { self.place(place, top || self.mode == Mode::Pill) }
    }
    fn usual(&self, scale: f32, bounds: &str, pill: &str) -> [i32; 4] {
        let saved = |text: &str| text.split(',').map(|x| x.trim().parse::<i32>()).collect::<Result<Vec<_>, _>>().unwrap_or_default();
        let px = |w: f32, h: f32| ((w * scale).round() as i32, (h * scale).round() as i32);
        match self.mode {
            Mode::Card => { let (w, h) = px(560.0, 340.0); self.centered(w, h) }
            Mode::Full => if let [x, y, w, h] = saved(bounds)[..] { on_screen([x, y, w, h]) } else { let (w, h) = px(1144.0, 804.0); self.centered(w, h) },
            Mode::Pill => { let (w, h) = px(247.0, 75.0); let area = self.area(); on_screen(if let [x, y] = saved(pill)[..] { [x, y, w, h] } else { [area.right - w, area.bottom - h, w, h] }) }
        }
    }
    /// Fills the screen without covering the taskbar, or goes back.
    pub fn toggle_maximized(&mut self, top: bool) {
        match self.before.take() {
            Some(before) => self.place(on_screen(before), top),
            None => { self.before = Some(self.bounds()); let a = self.area(); self.place([a.left, a.top, a.right - a.left, a.bottom - a.top], top) }
        }
    }
    /// Covers the screen with the taskbar. A graphics card shows a window that is as large as the screen in another way,
    /// and nothing ever shines through its edges again. So this one ends a line earlier, and a black window covers that.
    fn fill(&self) {
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        unsafe { _ = GetMonitorInfoW(MonitorFromWindow(self.handle, MONITOR_DEFAULTTONEAREST), &mut info) };
        let all = info.rcMonitor;
        let (wide, high) = (all.right - all.left, all.bottom - all.top);
        self.place([all.left, all.top, wide, high - 1], true);
        if let Some(line) = self.cinema.as_ref().and_then(|cinema| cinema.line) { unsafe { _ = SetWindowPos(line, Some(HWND_TOPMOST), all.left, all.bottom - 1, wide, 1, SWP_NOACTIVATE | SWP_SHOWWINDOW) } }
    }
    pub fn enter_cinema(&mut self) {
        if self.cinema.is_some() { return }
        let place = self.bounds();
        // It belongs to this window, so it is always right above it and goes away with it.
        let line = unsafe { CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, windows::core::w!("STATIC"), None, WS_POPUP | WINDOW_STYLE(SS_BLACKRECT.0), 0, 0, 1, 1, Some(self.handle), None, None, None) }.ok();
        self.cinema = Some(Cinema { place, whole: self.before.replace(place), up: true, line });
        self.fill();
        self.tell_taskbar(true)
    }
    /// The taskbar stays behind a window that is called full screen.
    fn tell_taskbar(&self, full: bool) {
        if self.away.is_some() || cfg!(test) { return }
        unsafe { if let Ok(bar) = CoCreateInstance::<_, ITaskbarList2>(&TaskbarList, None, CLSCTX_INPROC_SERVER) { _ = bar.HrInit().and_then(|()| bar.MarkFullscreenWindow(self.handle, full)) } }
    }
    pub fn leave_cinema(&mut self, top: bool) {
        let Some(cinema) = self.cinema.take() else { return };
        if let Some(line) = cinema.line { unsafe { _ = DestroyWindow(line) } }
        self.tell_taskbar(false);
        self.before = cinema.whole;
        let area = self.area();
        self.place(if cinema.whole.is_some() { [area.left, area.top, area.right - area.left, area.bottom - area.top] } else { on_screen(cinema.place) }, top)
    }
    /// Lets a window that somebody goes to on the same screen come before the video.
    pub fn tend_cinema(&mut self) {
        let Some(cinema) = &mut self.cinema else { return };
        unsafe {
            let front = GetForegroundWindow();
            let screen = |window: HWND| MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
            let up = front == self.handle || front.is_invalid() || screen(front) != screen(self.handle);
            if std::mem::replace(&mut cinema.up, up) != up { _ = SetWindowPos(self.handle, Some(if up { HWND_TOPMOST } else { front }), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) }
        }
    }
    /// Dragging a maximized window makes it small again under the mouse.
    pub fn free_under_mouse(&mut self, top: bool) {
        let Some([_, _, w, h]) = self.before.take() else { return };
        let mut q = POINT::default();
        unsafe { _ = GetCursorPos(&mut q) };
        let [x, y, wide, _] = self.bounds();
        let share = (q.x - x) as f32 / wide.max(1) as f32;
        self.place([q.x - (w as f32 * share) as i32, y.min(q.y - 10), w, h], top)
    }
    /// Whether nobody can see it: covered by other windows, on another desktop, or the PC is locked. Looks once a second.
    pub fn behind(&self) -> bool {
        if self.in_front() { self.hidden.set((false, None)); return false }
        let (hidden, last) = self.hidden.get();
        if last.is_some_and(|last| last.elapsed().as_millis() < 900) { return hidden }
        let hidden = crate::cover::away(self.handle) || crate::cover::covered(self.handle);
        self.hidden.set((hidden, Some(std::time::Instant::now())));
        hidden
    }
    pub fn in_front(&self) -> bool { unsafe { GetForegroundWindow() == self.handle } }
    /// Ctrl and V are held in this window.
    pub fn paste_key(&self) -> bool { unsafe { self.in_front() && GetKeyState(0x11) < 0 && GetKeyState(0x56) < 0 } }
    pub fn grow(&self, change: f32, top: bool) { let [x, y, w, h] = self.bounds(); self.place(on_screen([x, y, (w as f32 * change) as i32, (h as f32 * change) as i32]), top) }
    /// Screenshots, recordings and streams show what is behind the window instead.
    pub fn hide_from_capture(&self, hide: bool) { unsafe { _ = SetWindowDisplayAffinity(self.handle, if hide { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE }) } }
    pub fn set_top(&self, top: bool) { unsafe { _ = SetWindowPos(self.handle, Some(if top { HWND_TOPMOST } else { HWND_NOTOPMOST }), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) } }
    /// A quick flick may already be over. Without a pressed button the window would stick to the mouse.
    pub fn button_down() -> bool { unsafe { let swapped = GetSystemMetrics(SM_SWAPBUTTON) != 0; GetAsyncKeyState(if swapped { 2 } else { 1 }) < 0 } }
    // Windows brings another window to the front then, which a test must not do.
    pub fn minimize(&self) { if self.away.is_none() { unsafe { _ = ShowWindow(self.handle, SW_MINIMIZE); } } }
    pub fn show(&self) { if self.away.is_some() { return } unsafe { if self.minimized() { _ = ShowWindow(self.handle, SW_RESTORE); } _ = SetForegroundWindow(self.handle); } }
    /// The screen the mouse is on, for the first place of the window.
    pub fn start(scale_setting: f32) -> ([i32; 4], f32) {
        let mut at = POINT::default();
        unsafe {
            _ = GetCursorPos(&mut at);
            let monitor = MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST);
            let (mut x, mut y) = (96, 96);
            _ = windows::Win32::UI::HiDpi::GetDpiForMonitor(monitor, windows::Win32::UI::HiDpi::MDT_EFFECTIVE_DPI, &mut x, &mut y);
            let scale = x as f32 / 96.0 * scale_setting;
            let (area, w, h) = (area_of(monitor), (560.0 * scale) as i32, (340.0 * scale) as i32);
            ([area.left + (area.right - area.left - w) / 2, area.top + (area.bottom - area.top - h) / 2, w, h], x as f32 / 96.0)
        }
    }
}

#[cfg(test)]
mod check {
    use super::*;
    use windows::core::w;

    /// A window the screens left behind comes back, and goes home when its place exists again.
    /// Windows of these checks get in the way of each other.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// The video never gets as large as the screen, a black line covers the rest, and everything is as before afterwards.
    #[test]
    fn fills_the_screen() {
        let _one = crate::core::tools::lock(&ONE);
        unsafe {
            let handle = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, windows::core::w!("STATIC"), windows::core::w!("Test"), WS_POPUP, 50, 40, 400, 300, None, None, None, None).expect("a window");
            let mut window = Window::new(handle);
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            assert!(GetMonitorInfoW(MonitorFromWindow(handle, MONITOR_DEFAULTTONEAREST), &mut info).as_bool());
            let RECT { left, top, right, bottom } = info.rcMonitor;
            let before = window.bounds();
            for _ in 0..3 {
                window.enter_cinema();
                window.enter_cinema();
                assert_eq!(window.bounds(), [left, top, right - left, bottom - top - 1]);
                let line = window.cinema.as_ref().and_then(|cinema| cinema.line).expect("a line");
                assert_eq!(Window::new(line).bounds(), [left, bottom - 1, right - left, 1]);
                assert!([handle, line].iter().all(|window| GetWindowLongW(*window, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0), "both are above the taskbar");
                window.leave_cinema(false);
                window.leave_cinema(false);
                assert_eq!((window.bounds(), window.before), (before, None));
                assert!(!IsWindow(Some(line)).as_bool(), "the line is gone");
            }
            _ = DestroyWindow(handle);
        }
    }
    #[test]
    fn fits_the_screens() {
        let _one = crate::core::tools::lock(&ONE);
        unsafe {
            let handle = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, w!("STATIC"), w!("Test"), WS_POPUP, 50, 40, 400, 300, None, None, None, None).expect("a window");
            let mut window = Window::new(handle);
            window.mode = Mode::Full;
            let area = window.area();
            let inside = |[x, y, w, h]: [i32; 4]| x >= area.left && y >= area.top && x + w <= area.right && y + h <= area.bottom;

            // Where the bigger screen was
            for lost in [[9000, 7000, 400, 300], [-9000, -7000, 400, 300], [area.right - 60, area.bottom - 40, 400, 300], [area.left, area.top, 9000, 9000]] {
                let [x, y, w, h] = lost;
                SetWindowPos(handle, None, x, y, w, h, SWP_NOACTIVATE | SWP_NOZORDER).expect("moves");
                window.fit(1.0, &format!("{x},{y},{w},{h}"), "", false);
                assert!(inside(window.bounds()), "{lost:?}: {:?}", window.bounds());
            }

            window.fit(1.0, "50,40,400,300", "", false);
            assert_eq!(window.bounds(), [50, 40, 400, 300], "goes back to where it was left");
            window.fit(1.0, "", "", false);
            assert!(inside(window.bounds()), "without a place it goes to the middle");
            window.before = Some([50, 40, 400, 300]);
            window.fit(1.0, "50,40,400,300", "", false);
            assert_eq!(window.bounds(), [area.left, area.top, area.right - area.left, area.bottom - area.top], "a maximized one fills the new screen");
            assert_eq!(window.before, Some([50, 40, 400, 300]), "and still knows its size");
            window.before = None;
            window.mode = Mode::Pill;
            window.fit(0.5, "50,40,400,300", "9000,9000", false);
            assert!(inside(window.bounds()) && window.bounds()[2] < 200, "the small one too: {:?}", window.bounds());
            let _ = DestroyWindow(handle);
        }
    }
}
