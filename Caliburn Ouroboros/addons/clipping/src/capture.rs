//! The picture of one window, as Windows shows it. It also works when other windows are in front of it, but not when it is minimized.
use crate::Event;
use crate::card::Card;
use crate::encoder::{Encoder, Scaler, rate, shape};
use crate::tape::{SECOND, Tape, now};
use std::sync::{Arc, atomic::{AtomicBool, Ordering}, mpsc::Sender};
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Graphics::{Capture::*, DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat}, SizeInt32};
use windows::Win32::Graphics::{Direct3D11::*, Dwm::*, Dxgi::IDXGIDevice, Gdi::ClientToScreen};
use windows::Win32::System::WinRT::{Direct3D11::*, Graphics::Capture::IGraphicsCaptureItemInterop};
use windows::Win32::{Foundation::*, UI::WindowsAndMessaging::*};
use windows::core::*;

/// A minimized window gets its last picture again this often.
const STILL: i64 = SECOND / 5;

/// How a window is recorded. `top` = the most pictures it gets in each second while it is played in, so that it can go on in the same video then.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Plan { pub high: u32, pub fps: u32, pub top: u32 }
impl Plan {
    /// The chip counts in pictures, so each one gets a bigger share when fewer of them come.
    fn rate(&self, size: (u32, u32)) -> u32 { rate(size, self.fps) * self.top / self.fps }
}

pub struct Stream { pub plan: Plan, window: HWND, format: IDirect3DDevice, pool: Direct3D11CaptureFramePool, session: GraphicsCaptureSession, _item: GraphicsCaptureItem, waiting: Arc<AtomicBool>, whole: SizeInt32, scaler: Scaler, encoder: Encoder, pace: Pace, resized: Option<((u32, u32), i64)>, pub shown: bool, /// The game is a lot faster than the video
    fast: bool, /// So many came since then
    pictures: (i64, u32), /// When the last one was taken
    last: i64, count: [u32; 3], pub since: i64 }

/// Picks the pictures that are needed when more of them arrive.
pub struct Pace { step: i64, due: i64 }
impl Pace {
    pub fn new(fps: u32) -> Pace { Pace { step: SECOND / fps as i64, due: i64::MIN } }
    /// Half a step too early or too late is fine as long as it evens out, because games are never exactly on time.
    pub fn wants(&self, time: i64) -> bool { self.due == i64::MIN || time >= self.due - self.step / 2 }
    pub fn took(&mut self, time: i64) { self.due = if self.due == i64::MIN { time + self.step } else { (self.due + self.step).max(time + self.step / 2) } }
}

/// The size of what is inside the window.
pub fn inside(window: HWND) -> Option<(u32, u32)> { let mut r = RECT::default(); unsafe { GetClientRect(window, &mut r) }.ok()?; (r.right > 0 && r.bottom > 0).then_some((r.right as u32, r.bottom as u32)) }
/// For a moment after it came back it still has no size.
pub fn minimized(window: HWND) -> bool { unsafe { IsIconic(window) }.as_bool() || inside(window).is_none() }

/// The time Windows waits at least between two pictures. It only looks for a new one that often, so with a long one the pictures of a game that is not much
/// faster than the video come at uneven times. With a short one a fast game sends many that nobody needs.
fn gap(fps: u32, fast: bool) -> TimeSpan { TimeSpan { Duration: SECOND * if fast { 95 } else { 25 } / 100 / fps as i64 } }

/// Where the game is in the picture, without the title bar.
fn part(window: HWND, whole: SizeInt32) -> RECT {
    let (mut frame, mut corner) = (RECT::default(), POINT::default());
    let all = RECT { left: 0, top: 0, right: whole.Width, bottom: whole.Height };
    let Some((wide, high)) = inside(window) else { return all };
    unsafe { if DwmGetWindowAttribute(window, DWMWA_EXTENDED_FRAME_BOUNDS, &mut frame as *mut _ as _, size_of::<RECT>() as u32).is_err() || !ClientToScreen(window, &mut corner).as_bool() { return all } }
    let (left, top) = ((corner.x - frame.left).max(0), (corner.y - frame.top).max(0));
    let r = RECT { left, top, right: (left + wide as i32).min(whole.Width), bottom: (top + high as i32).min(whole.Height) };
    if r.right - r.left < 16 || r.bottom - r.top < 16 { all } else { r }
}

/// Why a window can't be recorded. `full` = it was not about the window, the chip took no more videos.
pub struct Refused { pub error: Error, pub full: bool }
impl<E: Into<Error>> From<E> for Refused { fn from(error: E) -> Refused { Refused { error: error.into(), full: false } } }

impl Stream {
    pub fn new(card: &Card, id: u32, window: HWND, plan: Plan, to: Sender<Event>) -> std::result::Result<Stream, Refused> {
        unsafe {
            let size = inside(window).ok_or(E_FAIL)?;
            let out = shape(size, plan.high);
            let encoder = Encoder::new(card, out.0, out.1, plan.top, plan.rate(out)).map_err(|error| Refused { error, full: true })?;

            let format: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&card.device.cast::<IDXGIDevice>()?)?.cast()?;
            let item: GraphicsCaptureItem = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?.CreateForWindow(window)?;
            let whole = item.Size()?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&format, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, whole)?;
            let session = pool.CreateCaptureSession(&item)?;
            session.SetIsCursorCaptureEnabled(false)?;
            // Windows 10 doesn't know these two. It draws a yellow line around the window then, and sends more pictures than are needed.
            _ = session.SetIsBorderRequired(false);
            _ = session.SetMinUpdateInterval(gap(plan.fps, false));

            let waiting = Arc::new(AtomicBool::new(false));
            let told = waiting.clone();
            pool.FrameArrived(&TypedEventHandler::new(move |_, _| { if !told.swap(true, Ordering::AcqRel) { _ = to.send(Event::Picture(id)) } Ok(()) }))?;
            let scaler = Scaler::new(card, (whole.Width as u32, whole.Height as u32), out, plan.fps, true)?;
            session.StartCapture()?;
            Ok(Stream { plan, window, format, pool, session, _item: item, waiting, whole, scaler, encoder, pace: Pace::new(plan.fps), resized: None, shown: false, fast: false, pictures: (now(), 0), last: i64::MIN, count: [0; 3], since: now() })
        }
    }

    /// Goes on with another plan. False when that needs a video of another size.
    pub fn follow(&mut self, plan: Plan) -> bool {
        if plan == self.plan { return true }
        if plan.top != self.plan.top || inside(self.window).is_none_or(|size| shape(size, plan.high) != self.encoder.size) || !self.encoder.hurry(plan.rate(self.encoder.size)) { return false }
        if plan.fps != self.plan.fps { self.pace = Pace::new(plan.fps); self.fast = false; self.pictures = (now(), 0); _ = self.session.SetMinUpdateInterval(gap(plan.fps, false)); }
        self.plan = plan;
        true
    }

    /// Takes the newest picture and gives the finished ones to the tape.
    pub fn picture(&mut self, card: &Card, tape: &mut Tape) -> Result<()> {
        self.waiting.store(false, Ordering::Release);
        self.encoder.take(|format, piece| tape.add(format, piece))?;
        let time = now();
        if time - self.pictures.0 >= SECOND {
            let (speed, wanted) = (self.pictures.1 as f64 / (time - self.pictures.0) as f64 * SECOND as f64, self.plan.fps as f64);
            let fast = if self.fast { speed > wanted * 0.85 } else { speed > wanted * 1.5 };
            if fast != self.fast { self.fast = fast; _ = self.session.SetMinUpdateInterval(gap(self.plan.fps, fast)); }
            self.pictures = (time, 0);
        }
        // Two of them can be there when they came faster than they were fetched.
        while let Ok(frame) = self.pool.TryGetNextFrame() { self.count[0] += 1; self.pictures.1 += 1; if !self.draw(card, frame)? { break } }
        Ok(())
    }

    /// False when the window has another size now, and the next pictures come in that size.
    fn draw(&mut self, card: &Card, frame: Direct3D11CaptureFrame) -> Result<bool> {
        // While it is being minimized it only shows something small or nothing.
        if minimized(self.window) { return Ok(true) }
        let whole = frame.ContentSize()?;
        if whole != self.whole {
            if whole.Width < 1 || whole.Height < 1 { return Ok(true) }
            self.whole = whole;
            self.scaler = Scaler::new(card, (whole.Width as u32, whole.Height as u32), self.encoder.size, self.plan.fps, true)?;
            drop(frame);
            self.pool.Recreate(&self.format, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, whole)?;
            return Ok(false);
        }

        let time = frame.SystemRelativeTime()?.Duration;
        if !self.pace.wants(time) || time <= self.last { return Ok(true) }
        let Some(target) = self.encoder.free() else { self.count[1] += 1; return Ok(true) };
        self.count[2] += 1;
        self.pace.took(time);
        let picture: ID3D11Texture2D = unsafe { frame.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()? };
        self.scaler.draw(&picture, 0, part(self.window, whole), &target)?;
        self.encoder.put(time)?;
        self.last = time;
        self.shown = true;
        Ok(true)
    }

    /// Windows gives no pictures of a minimized window, so the last one stays. The sound goes on meanwhile.
    pub fn hold(&mut self, card: &Card) -> Result<()> {
        let time = now();
        if time - self.last < STILL || !self.shown { return Ok(()) }
        let (Some(target), Some(picture)) = (self.encoder.free(), self.encoder.last()) else { return Ok(()) };
        unsafe { card.context.CopyResource(&target, picture) }
        self.encoder.put(time)?;
        self.last = time;
        Ok(())
    }

    /// What the chip finished since the last picture.
    pub fn catch_up(&mut self, tape: &mut Tape) -> Result<()> { self.encoder.take(|format, piece| tape.add(format, piece)) }

    /// The window has had another size for a while, so the video should get it too. While somebody is still pulling at its edge the picture is only fitted in.
    pub fn outgrown(&mut self, now: i64) -> bool {
        let Some(size) = inside(self.window) else { return false };
        if shape(size, self.plan.high) == self.encoder.size { self.resized = None; return false }
        match self.resized { Some((same, since)) if same == size => now - since > SECOND, _ => { self.resized = Some((size, now)); false } }
    }
}
impl Drop for Stream { fn drop(&mut self) { if cfg!(debug_assertions) { crate::say(serde_json::json!({ "say": "count", "pictures": self.count, "each second": self.count[2] as f64 / (now() - self.since) as f64 * SECOND as f64 })) }
    // Windows sometimes never answers this when the game has just crashed, and the other windows go on meanwhile.
    let (session, pool, item) = (self.session.clone(), self.pool.clone(), self._item.clone());
    std::thread::spawn(move || { let start = now(); _ = session.Close(); _ = pool.Close(); drop((session, pool, item)); if cfg!(debug_assertions) { crate::say(serde_json::json!({ "say": "closed", "ms": (now() - start) / 10_000 })) } });
} }

#[cfg(test)]
mod tests {
    use super::*;
    /// How many pictures of a game with this speed are taken in ten seconds. They come a few milliseconds early or late.
    fn taken(game: f64, fps: u32) -> usize {
        let mut pace = Pace::new(fps);
        (0..(game * 10.0) as i64).filter(|i| { let time = (*i as f64 / game * SECOND as f64) as i64 + i * 7919 % 41 * SECOND / 10_000; let wants = pace.wants(time); if wants { pace.took(time) } wants }).count()
    }
    #[test]
    fn takes_uneven_pictures() {
        let (mut pace, mut time, mut count) = (Pace::new(30), 0, 0);
        for i in 0..300 { time += if i % 3 == 2 { SECOND / 20 } else { SECOND / 40 }; if pace.wants(time) { pace.took(time); count += 1 } }
        assert!(count >= 298, "{count} of 300");
    }
    #[test]
    fn keeps_the_pace() {
        for (game, fps, wanted) in [(60.0, 60, 600), (59.0, 60, 590), (60.0, 30, 300), (144.0, 60, 600), (240.0, 30, 300), (20.0, 30, 200), (90.0, 60, 600)] { let got = taken(game, fps); println!("{game} {fps} {got}"); assert!(got.abs_diff(wanted) <= wanted / 50, "{got} of {wanted} for a game with {game}") }
    }
}
