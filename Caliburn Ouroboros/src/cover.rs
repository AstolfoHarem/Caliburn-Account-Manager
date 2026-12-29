//! Finds out whether anybody can see a window.
use windows::Win32::Foundation::{E_ACCESSDENIED, HWND, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{CombineRgn, CreateRectRgnIndirect, DeleteObject, NULLREGION, RGN_DIFF};
use windows::Win32::System::StationsAndDesktops::{CloseDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_READOBJECTS, OpenInputDesktop};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Whether this window is on another virtual desktop, or the PC is locked.
pub fn away(window: HWND) -> bool {
    unsafe {
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
        // The screen where Windows asks for the password belongs to Windows alone.
        cloaked != 0 || match OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS) { Ok(desktop) => { let _ = CloseDesktop(desktop); false } Err(error) => error.code() == E_ACCESSDENIED }
    }
}

/// Whether other windows lie over all of this one.
pub fn covered(window: HWND) -> bool {
    unsafe {
        let area = |window: HWND| { let mut area = RECT::default(); GetWindowRect(window, &mut area).is_ok().then_some(area) };
        let Some(own) = area(window) else { return false };
        let rest = CreateRectRgnIndirect(&own);
        let (mut above, mut empty) = (window, false);

        // Windows that change their order meanwhile could send this in circles.
        for _ in 0..2000 {
            if empty { break }
            above = match GetWindow(above, GW_HWNDPREV) { Ok(next) if !next.is_invalid() => next, _ => break };
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(above, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
            // See-through windows cover nothing.
            if !IsWindowVisible(above).as_bool() || IsIconic(above).as_bool() || cloaked != 0 || GetWindowLongW(above, GWL_EXSTYLE) as u32 & (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0) != 0 { continue }
            // Without the invisible border around most windows
            let mut seen = RECT::default();
            let seen = DwmGetWindowAttribute(above, DWMWA_EXTENDED_FRAME_BOUNDS, &mut seen as *mut _ as _, size_of::<RECT>() as u32).is_ok().then_some(seen);
            let Some(area) = seen.or_else(|| area(above)) else { continue };
            let part = CreateRectRgnIndirect(&area);
            empty = CombineRgn(Some(rest), Some(rest), Some(part), RGN_DIFF) == NULLREGION;
            let _ = DeleteObject(part.into());
        }

        let _ = DeleteObject(rest.into());
        empty
    }
}

#[cfg(test)]
#[test]
fn another_desktop() {
    use windows::Win32::Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute};
    use windows::core::w;
    unsafe {
        let window = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, w!("STATIC"), w!("Test"), WS_POPUP, -900, -900, 40, 40, None, None, None, None).expect("a window");
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        // Windows hides the windows of other virtual desktops this way. On a locked PC it is always away.
        let locked = away(window);
        let hide = |on: i32| DwmSetWindowAttribute(window, DWMWA_CLOAK, &on as *const _ as _, 4).expect("hides it");
        hide(1);
        assert!(away(window));
        hide(0);
        assert_eq!(away(window), locked);
        let _ = DestroyWindow(window);
    }
}
