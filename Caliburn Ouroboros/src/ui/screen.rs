//! Follows the rhythm of the screen, so movement is even and waiting costs nothing.
use std::sync::{Condvar, Mutex, MutexGuard, Once, PoisonError};
use std::time::{Duration, Instant};
use windows::Wdk::Graphics::Direct3D::*;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{CreateDCW, DEVMODEW, DeleteDC, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW, GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MONITORINFOEXW, MonitorFromWindow};
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL};
use windows::core::PCWSTR;

/// How many pictures of the screen go by for one of ours: every one up to 150 Hz, on faster screens about 80 a second. Only a small star turning gets about 60.
/// Always the same number, so the steps are even.
fn every(speed: f64, calm: bool) -> f64 { if calm { (speed / 62.0).round().max(1.0) } else if speed <= 150.0 { 1.0 } else { (speed / 85.0).round() } }

/// What the thread that waits is asked for: which screen, when the last picture was, whether it can be calm. Then whether it is over.
#[derive(Default)]
struct Wait { wish: Option<(isize, Instant, bool)>, over: bool }
static WAIT: Mutex<Wait> = Mutex::new(Wait { wish: None, over: false });
static ASKED: Condvar = Condvar::new();
static OVER: Condvar = Condvar::new();
fn wait() -> MutexGuard<'static, Wait> { WAIT.lock().unwrap_or_else(PoisonError::into_inner) }

/// Waits for the next picture of the screen when the last one was only a moment ago. Returns how many seconds that took.
pub fn pace(window: HWND, calm: bool) -> f64 {
    thread_local!(static LAST: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) });
    let start = Instant::now();
    if let Some(last) = LAST.get() && last.elapsed() < Duration::from_millis(20) && std::env::var("CALIBURN_PACE").is_err() {
        // A screen that is off has no rhythm.
        if super::closed::off() { std::thread::sleep(Duration::from_millis(16).saturating_sub(last.elapsed())); LAST.set(Some(Instant::now())); return start.elapsed().as_secs_f64() }
        static BEGIN: Once = Once::new();
        BEGIN.call_once(|| { std::thread::Builder::new().name("screen".into()).spawn(follow).ok(); });
        let screen = unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) };

        // On its own thread, so a driver that never answers can't stop the window.
        let mut now = wait();
        *now = Wait { wish: Some((screen.0 as isize, last, calm)), over: false };
        ASKED.notify_one();
        drop(OVER.wait_timeout_while(now, Duration::from_millis(50), |now| !now.over));
    }
    LAST.set(Some(Instant::now()));
    start.elapsed().as_secs_f64()
}

fn follow() {
    unsafe { _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL); }
    let mut open: Option<Screen> = None;
    let mut gap = Duration::from_millis(4);

    loop {
        let (id, last, calm) = { let mut now = wait(); loop { if let Some(wish) = now.wish.take() { break wish } now = ASKED.wait(now).unwrap_or_else(PoisonError::into_inner) } };
        // Now and then again, because the speed can be changed.
        if open.as_ref().is_none_or(|screen| screen.id != id || screen.since.elapsed() > Duration::from_secs(10)) { open = Screen::open(id) }
        let speed = open.as_ref().map_or(60.0, |screen| screen.speed);
        let want = Duration::from_secs_f64(every(speed, calm) / speed);

        let (mut quick, mut before_it) = (0, None);
        loop {
            let before = Instant::now();
            let there = open.as_ref().is_some_and(Screen::next);
            if before.elapsed() < Duration::from_micros(50) { quick += 1 }
            // A screen that is off, or a remote one, has no rhythm. One quick answer only means that the picture was about to come.
            if !there || quick >= 3 {
                open = None;
                std::thread::sleep(want.max(Duration::from_millis(8)).saturating_sub(last.elapsed()));
                break;
            }
            // Some screens change their speed all the time, so this one is taken when it is closer to the wanted moment than the next.
            let now = Instant::now();
            if let Some(before_it) = before_it.replace(now) { gap = now - before_it }
            if last.elapsed() + gap / 2 >= want { break }
        }

        wait().over = true;
        OVER.notify_one();
    }
}

struct Screen { id: isize, speed: f64, since: Instant, wait: D3DKMT_WAITFORVERTICALBLANKEVENT }
impl Screen {
    fn open(id: isize) -> Option<Screen> {
        unsafe {
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            if !GetMonitorInfoW(HMONITOR(id as _), &mut info as *mut _ as *mut MONITORINFO).as_bool() { return None }
            let name = PCWSTR(info.szDevice.as_ptr());
            let place = CreateDCW(name, name, None, None);
            if place.is_invalid() { return None }
            let mut adapter = D3DKMT_OPENADAPTERFROMHDC { hDc: place, ..Default::default() };
            let opened = D3DKMTOpenAdapterFromHdc(&mut adapter).is_ok();
            _ = DeleteDC(place);
            let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
            // 0 and 1 mean "whatever the screen likes".
            let speed = if EnumDisplaySettingsW(name, ENUM_CURRENT_SETTINGS, &mut mode).as_bool() && mode.dmDisplayFrequency > 1 { mode.dmDisplayFrequency as f64 } else { 60.0 };
            opened.then_some(Screen { id, speed, since: Instant::now(), wait: D3DKMT_WAITFORVERTICALBLANKEVENT { hAdapter: adapter.hAdapter, hDevice: 0, VidPnSourceId: adapter.VidPnSourceId } })
        }
    }
    /// Waits until the screen starts a new picture.
    fn next(&self) -> bool { unsafe { D3DKMTWaitForVerticalBlankEvent(&self.wait).is_ok() } }
}
impl Drop for Screen { fn drop(&mut self) { unsafe { _ = D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: self.wait.hAdapter }); } } }

#[cfg(test)]
mod check {
    use super::*;

    #[test]
    fn speeds() {
        for speed in [24.0, 30.0, 50.0, 59.0, 60.0, 75.0, 100.0, 120.0, 144.0, 150.0] { assert_eq!(every(speed, false), 1.0) }
        for speed in [160.0, 165.0, 180.0, 200.0, 240.0, 280.0, 300.0, 360.0, 480.0, 500.0, 540.0, 1000.0] { let shown = speed / every(speed, false); assert!((70.0..=110.0).contains(&shown), "{speed}: {shown}") }
        for speed in [60.0, 75.0, 100.0, 120.0, 144.0, 165.0, 240.0, 360.0] { let shown = speed / every(speed, true); assert!((48.0..=80.0).contains(&shown), "{speed}: {shown}") }
    }

    /// Even steps at the speed of the screen.
    #[test]
    fn follows_the_screen() {
        let screen = Screen::open(unsafe { MonitorFromWindow(HWND::default(), windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTOPRIMARY) }.0 as isize).expect("a screen");
        for calm in [false, true] {
            let want = every(screen.speed, calm) * 1000.0 / screen.speed;
            pace(HWND::default(), calm);
            let mut steps: Vec<f64> = (0..240).map(|_| { let from = Instant::now(); std::thread::sleep(Duration::from_millis(1)); pace(HWND::default(), calm); from.elapsed().as_secs_f64() * 1000.0 }).collect();
            steps.sort_by(f64::total_cmp);
            let odd = steps.iter().filter(|s| (*s - want).abs() > want * 0.25).count();
            println!("{} Hz, calm {calm}, wanted {want:.2}: {:.2} {:.2} {:.2} ms, {odd} of {} not even", screen.speed, steps[24], steps[120], steps[216], steps.len());
            // A screen that changes its speed is not even, but always near.
            assert!(steps[120] > want * 0.6 && steps[120] < want * 1.4, "{steps:?}");
        }
        std::thread::sleep(Duration::from_millis(30));
        assert!(pace(HWND::default(), false) < 0.002, "a single picture never waits");
    }
}
