//! The frame around the built-in browser and CefSharp: back, reload and an address bar.
use super::Area;
use super::wire::{broken, fail};
use crate::core::{Out, settings};
use std::cell::Cell;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DWMWINDOWATTRIBUTE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_FOCUS, ODS_SELECTED, WM_MOUSELEAVE};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::ExtractIconExW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

pub const BACK: COLORREF = rgb(24, 16, 25);
const BOX: COLORREF = rgb(17, 12, 20);
const PINK: COLORREF = rgb(255, 149, 185);
const HOVER: COLORREF = rgb(60, 34, 48);
const fn rgb(red: u32, green: u32, blue: u32) -> COLORREF { COLORREF(red | green << 8 | blue << 16) }

/// Sent to the window when another thread has work for it.
pub const WORK: u32 = WM_APP + 1;
/// Closes the window from another thread, without asking the page.
pub const END: u32 = WM_APP + 2;

/// What happens to the window. The owner of the page inside handles it.
pub enum Act<'a> {
    Back,
    Reload,
    Go(&'a str),
    /// The place for the page, inside the window.
    Size(RECT),
    Moved,
    Focus,
    Work,
    /// The window should close. Returning false keeps it open for now.
    Close,
    /// It is gone.
    Gone,
}

struct State { hear: Box<dyn Fn(Act) -> bool>, address: HWND, buttons: [HWND; 2], fonts: Cell<[HFONT; 2]>, back: HBRUSH, inside: HBRUSH, hot: Cell<HWND> }

#[derive(Clone, Copy)]
pub struct Frame { pub window: HWND, address: HWND }

/// The size of something on the screen this window is on.
fn scaled(window: HWND, size: i32) -> i32 { size * unsafe { GetDpiForWindow(window) }.max(96) as i32 / 96 }

fn fonts(window: HWND) -> [HFONT; 2] {
    let font = |name: PCWSTR| unsafe { CreateFontW(-scaled(window, 40) / 3, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, name) };
    [font(w!("Segoe UI")), font(w!("Segoe MDL2 Assets"))]
}

impl Frame {
    /// Creates the window. It belongs to the thread that calls this, which has to run a message loop.
    pub fn create(area: Area, hear: impl Fn(Act) -> bool + 'static) -> Out<Frame> {
        unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let program = GetModuleHandleW(None).map_err(fail)?;
            let name = w!("CaliburnBrowser");

            // All windows share this class with its icons, so it is only made for the first one.
            static CLASS: std::sync::Once = std::sync::Once::new();
            CLASS.call_once(|| {
                let mut icons = [HICON::default(); 2];
                if let Ok(file) = std::env::current_exe() { ExtractIconExW(&HSTRING::from(file.as_os_str()), 0, Some(&mut icons[0]), Some(&mut icons[1]), 1); }
                let class = WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(messages), hInstance: program.into(), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), hbrBackground: CreateSolidBrush(BACK), lpszClassName: name, hIcon: icons[0], hIconSm: icons[1], ..Default::default() };
                RegisterClassExW(&class);
            });

            let window = CreateWindowExW(WINDOW_EX_STYLE(0), name, w!("Roblox"), WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, area.x, area.y, area.width, area.height, None, None, Some(program.into()), None).map_err(fail)?;
            let child = |class: PCWSTR, text: PCWSTR, style: u32, id: usize| CreateWindowExW(WINDOW_EX_STYLE(0), class, text, WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style), 0, 0, 0, 0, Some(window), Some(HMENU(id as _)), Some(program.into()), None);
            let (Ok(address), Ok(back), Ok(reload)) = (child(w!("EDIT"), w!(""), ES_AUTOHSCROLL as u32, 3), child(w!("BUTTON"), w!("Back"), BS_OWNERDRAW as u32, 1), child(w!("BUTTON"), w!("Reload"), BS_OWNERDRAW as u32, 2)) else {
                let _ = DestroyWindow(window);
                return broken("the window could not be created");
            };

            for (control, handler) in [(address, address_messages as *const () as isize), (back, button_messages as *const () as isize), (reload, button_messages as *const () as isize)] {
                SetWindowLongPtrW(control, GWLP_USERDATA, SetWindowLongPtrW(control, GWLP_WNDPROC, handler));
            }

            let state = State { hear: Box::new(hear), address, buttons: [back, reload], fonts: Cell::new(fonts(window)), back: CreateSolidBrush(BACK), inside: CreateSolidBrush(BOX), hot: Cell::default() };
            SendMessageW(address, WM_SETFONT, Some(WPARAM(state.fonts.get()[0].0 as usize)), Some(LPARAM(1)));
            SetWindowLongPtrW(window, GWLP_USERDATA, Box::into_raw(Box::new(state)) as isize);

            let dark = 1i32;
            let _ = DwmSetWindowAttribute(window, DWMWINDOWATTRIBUTE(20), &dark as *const _ as _, 4);
            // The window was measured with the scale of the main screen. This puts it where it belongs on any screen.
            let _ = SetWindowPos(window, None, area.x, area.y, area.width, area.height, SWP_NOZORDER | SWP_NOACTIVATE);
            if settings::on("General", "HideCapture") { let _ = SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE); }
            let _ = ShowWindow(window, SW_SHOWNORMAL);
            Ok(Frame { window, address })
        }
    }

    /// The part of the window below the address bar.
    pub fn inside(&self) -> RECT { inside(self.window) }

    pub fn show_address(&self, url: &str) { unsafe { if GetFocus() != self.address { let _ = SetWindowTextW(self.address, &HSTRING::from(url)); } } }
    pub fn show_title(&self, title: &str) { unsafe { let _ = SetWindowTextW(self.window, &HSTRING::from(if title.trim().is_empty() { "Roblox" } else { title })); } }
}

fn inside(window: HWND) -> RECT {
    let mut area = RECT::default();
    unsafe { let _ = GetClientRect(window, &mut area); }
    area.top = scaled(window, 42).min(area.bottom);
    area
}

fn place(window: HWND, state: &State) {
    let (mut area, at) = (RECT::default(), |size| scaled(window, size));
    unsafe {
        let _ = GetClientRect(window, &mut area);
        let _ = MoveWindow(state.buttons[0], at(4), at(5), at(36), at(32), true);
        let _ = MoveWindow(state.buttons[1], at(44), at(5), at(36), at(32), true);
        let _ = MoveWindow(state.address, at(94), at(12), (area.right - at(94) - at(18)).max(0), at(19), true);
        let _ = InvalidateRect(Some(window), Some(&RECT { bottom: at(42), ..area }), true);
    }
    (state.hear)(Act::Size(inside(window)));
}

unsafe fn state<'a>(window: HWND) -> Option<&'a State> { unsafe { (GetWindowLongPtrW(window, GWLP_USERDATA) as *const State).as_ref() } }

extern "system" fn messages(window: HWND, message: u32, wide: WPARAM, long: LPARAM) -> LRESULT {
    unsafe {
        let Some(state) = state(window) else { return DefWindowProcW(window, message, wide, long) };
        match message {
            WM_SIZE => { if wide.0 as u32 != SIZE_MINIMIZED { place(window, state); } }
            WM_MOVE => { (state.hear)(Act::Moved); }
            WM_SETFOCUS => { (state.hear)(Act::Focus); }
            WORK => { (state.hear)(Act::Work); }
            END => { let _ = DestroyWindow(window); }
            WM_CLOSE => { if (state.hear)(Act::Close) { let _ = DestroyWindow(window); } }
            WM_COMMAND => { let _ = match wide.0 & 0xffff { 1 => (state.hear)(Act::Back), 2 => (state.hear)(Act::Reload), _ => false }; }
            WM_DPICHANGED => {
                let area = &*(long.0 as *const RECT);
                for font in state.fonts.replace(fonts(window)) { let _ = DeleteObject(font.into()); }
                SendMessageW(state.address, WM_SETFONT, Some(WPARAM(state.fonts.get()[0].0 as usize)), Some(LPARAM(1)));
                let _ = SetWindowPos(window, None, area.left, area.top, area.right - area.left, area.bottom - area.top, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            WM_CTLCOLOREDIT => {
                let paper = HDC(wide.0 as _);
                SetTextColor(paper, COLORREF(0xffffff));
                SetBkColor(paper, BOX);
                return LRESULT(state.inside.0 as isize);
            }
            WM_CTLCOLORBTN => return LRESULT(state.back.0 as isize),
            WM_DRAWITEM => {
                let item = &*(long.0 as *const DRAWITEMSTRUCT);
                let bright = state.hot.get() == item.hwndItem || item.itemState.0 & (ODS_SELECTED.0 | ODS_FOCUS.0) != 0;
                let brush = CreateSolidBrush(if bright { HOVER } else { BACK });
                FillRect(item.hDC, &item.rcItem, brush);
                let _ = DeleteObject(brush.into());
                let before = SelectObject(item.hDC, state.fonts.get()[1].into());
                SetTextColor(item.hDC, PINK);
                SetBkMode(item.hDC, TRANSPARENT);
                let mut area = item.rcItem;
                DrawTextW(item.hDC, &mut [if item.CtlID == 1 { 0xE72B } else { 0xE72C }], &mut area, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                SelectObject(item.hDC, before);
                return LRESULT(1);
            }
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                let paper = BeginPaint(window, &mut paint);
                let (mut area, at) = (RECT::default(), |size| scaled(window, size));
                let _ = GetClientRect(window, &mut area);
                FillRect(paper, &RECT { left: at(84), top: at(5), right: area.right - at(8), bottom: at(37) }, state.inside);
                let _ = EndPaint(window, &paint);
            }
            WM_DESTROY => { (state.hear)(Act::Gone); }
            WM_NCDESTROY => {
                SetWindowLongPtrW(window, GWLP_USERDATA, 0);
                let state = Box::from_raw(state as *const State as *mut State);
                for thing in [state.fonts.get()[0].into(), state.fonts.get()[1].into(), HGDIOBJ::from(state.back), state.inside.into()] { let _ = DeleteObject(thing); }
                return DefWindowProcW(window, message, wide, long);
            }
            _ => return DefWindowProcW(window, message, wide, long),
        }
        LRESULT(0)
    }
}

/// What a control did before this window took over its messages.
unsafe fn usual(control: HWND, message: u32, wide: WPARAM, long: LPARAM) -> LRESULT {
    unsafe { CallWindowProcW(std::mem::transmute::<isize, WNDPROC>(GetWindowLongPtrW(control, GWLP_USERDATA)), control, message, wide, long) }
}

extern "system" fn address_messages(control: HWND, message: u32, wide: WPARAM, long: LPARAM) -> LRESULT {
    unsafe {
        match (message, wide.0) {
            (WM_KEYDOWN, 13) => {
                let mut text = [0u16; 4096];
                let length = GetWindowTextW(control, &mut text) as usize;
                let text = String::from_utf16_lossy(&text[..length]).trim().to_string();
                let url = if text.contains("://") { text } else { format!("https://{text}") };
                if url != "https://" && let Ok(window) = GetParent(control) && let Some(state) = state(window) { (state.hear)(Act::Go(&url)); }
                LRESULT(0)
            }
            (WM_CHAR, 13) => LRESULT(0), // would only beep
            (WM_CHAR, 1) => { SendMessageW(control, 0xB1, Some(WPARAM(0)), Some(LPARAM(-1))); LRESULT(0) } // Ctrl+A selects everything
            _ => usual(control, message, wide, long),
        }
    }
}

extern "system" fn button_messages(control: HWND, message: u32, wide: WPARAM, long: LPARAM) -> LRESULT {
    unsafe {
        if let (WM_MOUSEMOVE | WM_MOUSELEAVE, Ok(window)) = (message, GetParent(control)) && let Some(state) = state(window) {
            let hot = if message == WM_MOUSEMOVE { control } else { HWND::default() };
            if state.hot.replace(hot) != hot {
                let _ = InvalidateRect(Some(control), None, false);
                if message == WM_MOUSEMOVE { let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: control, dwHoverTime: 0 }); }
            }
        }
        usual(control, message, wide, long)
    }
}

// Places on the screen

fn on_real_pixels<T>(work: impl FnOnce() -> T) -> T {
    unsafe {
        let before = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let result = work();
        if !before.0.is_null() { SetThreadDpiAwarenessContext(before); }
        result
    }
}

/// All screens together.
pub fn screens() -> Area {
    on_real_pixels(|| unsafe { Area { x: GetSystemMetrics(SM_XVIRTUALSCREEN), y: GetSystemMetrics(SM_YVIRTUALSCREEN), width: GetSystemMetrics(SM_CXVIRTUALSCREEN), height: GetSystemMetrics(SM_CYVIRTUALSCREEN) } })
}

/// The middle of the screen the mouse is on.
pub fn middle() -> Area {
    on_real_pixels(|| unsafe {
        let (mut mouse, mut screen) = (POINT::default(), MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() });
        let _ = GetCursorPos(&mut mouse);
        let _ = GetMonitorInfoW(MonitorFromPoint(mouse, MONITOR_DEFAULTTOPRIMARY), &mut screen);
        let (area, mut size) = (screen.rcWork, (880, 740));
        if area.right > area.left { size = (size.0.min(area.right - area.left), size.1.min(area.bottom - area.top)); }
        Area { x: area.left + (area.right - area.left - size.0) / 2, y: area.top + (area.bottom - area.top - size.1) / 2, width: size.0, height: size.1 }
    })
}
