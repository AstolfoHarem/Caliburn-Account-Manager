//! Plays a video. Windows decodes it on the graphics chip, in time with its sound. This gets the finished pictures from there to the window.
//! Everything that can take a while happens on a thread of its own, so the window never waits. It ends together with the `Player`.
use crate::core::tools::lock;
use eframe::glow::{self, HasContext};
use egui::{Context, TextureId};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, atomic::{AtomicBool, AtomicU64, Ordering}};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HMODULE, RECT, S_OK, WAIT_FAILED};
use windows::Win32::Graphics::{Direct3D::{D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP}, Direct3D11::*, Dxgi::{IDXGIDevice3, Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC}}};
use windows::Win32::Media::{Audio::AudioCategory_SoundEffects, MediaFoundation::*};
use windows::Win32::System::{Com::*, LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW}, Threading::*};
use windows::core::{BSTR, HRESULT, HSTRING, IUnknown, Interface, PCSTR, PCWSTR, Result, implement, s, w};

/// What the window wants. Only the newest wish counts.
#[derive(Clone, Default)]
struct Wish { file: Option<PathBuf>, /// Another video, or the same one from the start
    turn: u64, play: bool, seek: Option<f64>, volume: f32, muted: bool, rate: f64, again: bool, /// How high it is shown, in pixels
    high: u32, /// Nobody sees it
    hidden: bool, over: bool }

/// How it is going.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Now { pub turn: u64, pub ready: bool, pub failed: bool, pub ended: bool, pub time: f64, pub long: f64, pub size: [u32; 2], /// How many pictures there were
    pub pictures: u64 }

#[derive(Default)]
struct Picture { dots: Vec<u8>, size: [u32; 2], /// Of which video
    turn: u64, fresh: bool }
struct Shared { wish: Mutex<Wish>, now: Mutex<Now>, picture: Mutex<Picture>, bell: Bell }

/// Wakes the thread.
struct Bell(HANDLE);
unsafe impl Send for Bell {}
unsafe impl Sync for Bell {}
impl Bell { fn ring(&self) { unsafe { _ = SetEvent(self.0) } } }
impl Drop for Bell { fn drop(&mut self) { unsafe { _ = CloseHandle(self.0) } } }

/// Ending it lets go of the file. The thread is done a moment later.
pub struct Player { shared: Arc<Shared>, quiet: bool, worker: Option<std::thread::JoinHandle<()>> }
/// Every video has a number of its own, also in different players.
static TURN: AtomicU64 = AtomicU64::new(1);

impl Player {
    /// `quiet` = never with sound, for checks
    pub fn new(ctx: &Context, quiet: bool) -> Option<Player> {
        let bell = Bell(unsafe { CreateEventW(None, false, false, PCWSTR::null()) }.ok()?);
        let shared = Arc::new(Shared { wish: Mutex::new(Wish { volume: 1.0, rate: 1.0, high: 360, muted: true, ..Default::default() }), now: Default::default(), picture: Default::default(), bell });
        let (own, ctx) = (shared.clone(), ctx.clone());
        let worker = std::thread::Builder::new().name("player".into()).spawn(move || {
            // Whatever a broken file does, the window only says that it can't be played.
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&own, &ctx))).is_err() { lock(&own.now).failed = true }
            ctx.request_repaint()
        }).ok();
        Some(Player { shared, quiet, worker })
    }
    fn wish<R>(&self, change: impl FnOnce(&mut Wish) -> R) -> R { let result = change(&mut lock(&self.shared.wish)); self.shared.bell.ring(); result }

    /// Plays a file from `from` on. `again` = starts over at the end.
    pub fn open(&mut self, file: &Path, from: f64, again: bool) {
        self.wish(|wish| { (wish.file, wish.turn, wish.play, wish.seek, wish.again, wish.rate) = (Some(file.into()), TURN.fetch_add(1, Ordering::Relaxed), true, (from > 0.0).then_some(from), again, 1.0) });
    }
    /// Lets go of the file.
    pub fn close(&mut self) { self.wish(|wish| { (wish.file, wish.turn, wish.play) = (None, TURN.fetch_add(1, Ordering::Relaxed), false) }) }
    pub fn play(&self, on: bool) { self.wish(|wish| wish.play = on) }
    pub fn plays(&self) -> bool { lock(&self.shared.wish).play }
    pub fn seek(&self, time: f64) { self.wish(|wish| wish.seek = Some(time.max(0.0))) }
    pub fn sound(&self, volume: f32, muted: bool) {
        let muted = muted || self.quiet;
        if { let wish = lock(&self.shared.wish); wish.volume != volume || wish.muted != muted } { self.wish(|wish| (wish.volume, wish.muted) = (volume, muted)) }
    }
    pub fn rate(&self, rate: f64) { self.wish(|wish| wish.rate = rate) }
    pub fn again(&self, again: bool) { self.wish(|wish| wish.again = again) }
    /// How high it is shown and whether anybody can see it.
    pub fn shown(&self, high: u32, hidden: bool) { if { let wish = lock(&self.shared.wish); wish.high != high || wish.hidden != hidden } { self.wish(|wish| (wish.high, wish.hidden) = (high, hidden)) } }

    /// How the video goes that was asked for last.
    pub fn now(&self) -> Now {
        let (turn, seek) = { let wish = lock(&self.shared.wish); (wish.turn, wish.seek) };
        let mut now = *lock(&self.shared.now);
        if now.turn != turn { now = Now { turn, failed: now.failed && self.worker.as_ref().is_none_or(|worker| worker.is_finished()), ..Default::default() } }
        if let Some(time) = seek { now.time = if now.long > 0.0 { time.min(now.long) } else { time } }
        now
    }
    /// Hands a new picture to the graphics chip that draws the window.
    pub fn take(&self, screen: &mut Option<Screen>, frame: &mut eframe::Frame) {
        let mut picture = lock(&self.shared.picture);
        if !std::mem::take(&mut picture.fresh) { return }
        if screen.is_none() { *screen = Screen::new(frame) }
        if let (Some(screen), Some(gl)) = (screen, frame.gl()) { screen.show(gl, picture.size, &picture.dots); screen.turn = picture.turn }
    }
    /// The newest picture of this video with its size.
    pub fn picture(&self, screen: &Option<Screen>) -> Option<(TextureId, egui::Vec2)> {
        let screen = screen.as_ref().filter(|screen| screen.size[0] > 1 && screen.turn == lock(&self.shared.wish).turn)?;
        Some((screen.id, egui::vec2(screen.size[0] as f32, screen.size[1] as f32)))
    }
}

/// Where the pictures are shown. There is one for all videos, because the library that draws the window never gives a place back.
pub struct Screen { id: TextureId, texture: glow::Texture, size: [u32; 2], /// Of which video its picture is
    turn: u64 }
impl Screen {
    fn new(frame: &mut eframe::Frame) -> Option<Screen> {
        let gl = frame.gl()?.clone();
        let texture = unsafe {
            let texture = gl.create_texture().ok()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            for (name, value) in [(glow::TEXTURE_MIN_FILTER, glow::LINEAR), (glow::TEXTURE_MAG_FILTER, glow::LINEAR), (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE), (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE)] { gl.tex_parameter_i32(glow::TEXTURE_2D, name, value as i32) }
            gl.bind_texture(glow::TEXTURE_2D, None);
            texture
        };
        Some(Screen { id: frame.register_native_glow_texture(texture), texture, size: [0, 0], turn: 0 })
    }
    fn show(&mut self, gl: &glow::Context, size: [u32; 2], dots: &[u8]) {
        let ([wide, high], colors) = (size, glow::PixelUnpackData::Slice(Some(dots)));
        if dots.len() != wide as usize * high as usize * 4 { return }
        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(self.texture));
            if self.size == size { gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, wide as i32, high as i32, glow::BGRA, glow::UNSIGNED_BYTE, colors) }
            else { gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, wide as i32, high as i32, 0, glow::BGRA, glow::UNSIGNED_BYTE, colors) }
            gl.bind_texture(glow::TEXTURE_2D, None);
        }
        self.size = size
    }
    /// The pictures of the editor have this number.
    const EDITED: u64 = u64::MAX;
    /// A new picture from the editor
    pub fn edit(screen: &mut Option<Screen>, frame: &mut eframe::Frame, size: [u32; 2], dots: &[u8]) {
        if screen.is_none() { *screen = Screen::new(frame) }
        if let (Some(screen), Some(gl)) = (screen, frame.gl()) { screen.show(gl, size, dots); screen.turn = Screen::EDITED }
    }
    pub fn edited(screen: &Option<Screen>) -> Option<(TextureId, egui::Vec2)> { screen.as_ref().filter(|screen| screen.turn == Screen::EDITED && screen.size[0] > 1).map(|screen| (screen.id, egui::vec2(screen.size[0] as f32, screen.size[1] as f32))) }
    /// Gives back what the last picture took.
    pub fn clear(&mut self, frame: &eframe::Frame) { if self.size != [1, 1] && let Some(gl) = frame.gl() { self.show(gl, [1, 1], &[0; 4]) } }
}
impl Drop for Player { fn drop(&mut self) { self.wish(|wish| wish.over = true) } }

// The thread

/// Some editions of Windows come without the parts for videos. The app has to start there too, so they are only looked for here.
struct Parts { startup: unsafe extern "system" fn(u32, u32) -> HRESULT, shutdown: unsafe extern "system" fn() -> HRESULT, attributes: unsafe extern "system" fn(*mut *mut core::ffi::c_void, u32) -> HRESULT,
    manager: unsafe extern "system" fn(*mut u32, *mut *mut core::ffi::c_void) -> HRESULT, file: unsafe extern "system" fn(i32, i32, i32, PCWSTR, *mut *mut core::ffi::c_void) -> HRESULT }
impl Parts {
    fn find() -> Option<Parts> {
        unsafe {
            let library = LoadLibraryExW(w!("mfplat.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            let part = |name: PCSTR| GetProcAddress(library, name);
            // These are the functions as Windows describes them.
            Some(Parts { startup: std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(part(s!("MFStartup"))?), shutdown: std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(part(s!("MFShutdown"))?), attributes: std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(part(s!("MFCreateAttributes"))?),
                manager: std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(part(s!("MFCreateDXGIDeviceManager"))?), file: std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(part(s!("MFCreateFile"))?) })
        }
    }
}

/// Windows tells it when something happens. It looks for itself what that was.
#[implement(IMFMediaEngineNotify)]
struct Listener(Arc<Shared>, Arc<AtomicBool>);
impl IMFMediaEngineNotify_Impl for Listener_Impl {
    fn EventNotify(&self, event: u32, kind: usize, why: u32) -> Result<()> {
        if event == MF_MEDIA_ENGINE_EVENT_ERROR.0 as u32 { crate::core::log::warn(&format!("The player: problem {kind}, {why:#x}")); self.1.store(true, Ordering::Release) }
        self.0.bell.ring();
        Ok(())
    }
}

/// The order matters: the parts go one after the other, and the graphics chip last.
struct Engine { engine: IMFMediaEngineEx, _manager: IMFDXGIDeviceManager, stage: Option<Stage>, wrong: Arc<AtomicBool>, chip: Chip }
struct Chip { device: ID3D11Device, context: ID3D11DeviceContext }
impl Chip {
    /// How many still use it. Two of them are its own parts.
    fn users(&self) -> u32 { unsafe { let (raw, table) = (self.device.as_raw(), &self.device.vtable().base__); (table.AddRef)(raw); (table.Release)(raw) } }
}
/// Without being asked its driver would keep a lot of memory for the next video. That only works when Windows let go of everything, which it does a moment after the end.
impl Drop for Chip {
    fn drop(&mut self) {
        for _ in 0..50 { if self.users() <= 2 { break } std::thread::sleep(std::time::Duration::from_millis(10)) }
        unsafe { self.context.ClearState(); self.context.Flush(); if let Ok(device) = self.device.cast::<IDXGIDevice3>() { device.Trim() } }
    }
}
/// Where a picture is made, and where the processor can read it.
struct Stage { size: [u32; 2], picture: ID3D11Texture2D, copy: ID3D11Texture2D }
impl Drop for Engine { fn drop(&mut self) { unsafe { _ = self.engine.Shutdown() } } }

impl Engine {
    fn new(parts: &Parts, shared: &Arc<Shared>) -> Result<Engine> {
        let make = |kind: D3D_DRIVER_TYPE| unsafe {
            let (mut device, mut context) = (None, None);
            D3D11CreateDevice(None, kind, HMODULE::default(), if kind == D3D_DRIVER_TYPE_WARP { D3D11_CREATE_DEVICE_BGRA_SUPPORT } else { D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT }, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context))?;
            Ok::<_, windows::core::Error>((device.ok_or_else(windows::core::Error::empty)?, context.ok_or_else(windows::core::Error::empty)?))
        };
        // Without a graphics chip for videos the processor does it.
        let (device, context): (ID3D11Device, ID3D11DeviceContext) = (if plain() { Err(windows::core::Error::empty()) } else { make(D3D_DRIVER_TYPE_HARDWARE) }).or_else(|_| make(D3D_DRIVER_TYPE_WARP))?;
        unsafe {
            _ = device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
            let (mut token, mut manager) = (0, std::ptr::null_mut());
            (parts.manager)(&mut token, &mut manager).ok()?;
            let manager = IMFDXGIDeviceManager::from_raw(manager);
            manager.ResetDevice(&device, token)?;

            let mut wishes = std::ptr::null_mut();
            (parts.attributes)(&mut wishes, 4).ok()?;
            let wishes = IMFAttributes::from_raw(wishes);
            let wrong = Arc::new(AtomicBool::new(false));
            let listener: IMFMediaEngineNotify = Listener(shared.clone(), wrong.clone()).into();
            wishes.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &listener)?;
            wishes.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &manager)?;
            wishes.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32)?;
            // Windows runs the sound effects of some headphones over everything that plays. They are already in a clip, and this kind of sound is left as it is.
            wishes.SetUINT32(&MF_MEDIA_ENGINE_AUDIO_CATEGORY, AudioCategory_SoundEffects.0 as u32)?;
            let factory: IMFMediaEngineClassFactory = CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)?;
            let engine: IMFMediaEngineEx = factory.CreateInstance(0, &wishes)?.cast()?;
            Ok(Engine { engine, _manager: manager, stage: None, wrong, chip: Chip { device, context } })
        }
    }

    fn open(&self, parts: &Parts, file: &Path) -> Result<()> {
        unsafe {
            let mut stream = std::ptr::null_mut();
            (parts.file)(MF_ACCESSMODE_READ.0, MF_OPENMODE_FAIL_IF_NOT_EXIST.0, MF_FILEFLAGS_NONE.0, PCWSTR(HSTRING::from(file).as_ptr()), &mut stream).ok()?;
            let stream = IMFByteStream::from_raw(stream);
            self.wrong.store(false, Ordering::Release);
            // The name only says what kind of file it is.
            self.engine.SetSourceFromByteStream(&stream, &BSTR::from("clip.mp4"))
        }
    }
    /// Whether there is a new picture to show.
    fn ticks(&self) -> bool { let mut time = 0; unsafe { (self.engine.vtable().base__.OnVideoStreamTick)(self.engine.as_raw(), &mut time) == S_OK } }

    /// Copies the picture of this moment.
    fn copy(&mut self, size: [u32; 2], into: &mut Vec<u8>) -> Result<()> {
        unsafe {
            if self.stage.as_ref().is_none_or(|stage| stage.size != size) {
                self.stage = None;
                let make = |usage: D3D11_USAGE, bind: u32, read: u32| {
                    let about = D3D11_TEXTURE2D_DESC { Width: size[0], Height: size[1], MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: usage, BindFlags: bind, CPUAccessFlags: read, MiscFlags: 0 };
                    let mut texture = None;
                    self.chip.device.CreateTexture2D(&about, None, Some(&mut texture))?;
                    texture.ok_or_else(windows::core::Error::empty)
                };
                self.stage = Some(Stage { size, picture: make(D3D11_USAGE_DEFAULT, (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32, 0)?, copy: make(D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32)? });
            }
            let Some(stage) = &self.stage else { return Ok(()) };
            self.engine.TransferVideoFrame(&stage.picture.cast::<IUnknown>()?, None, &RECT { left: 0, top: 0, right: size[0] as i32, bottom: size[1] as i32 }, None)?;
            self.chip.context.CopyResource(&stage.copy, &stage.picture);
            let mut there = D3D11_MAPPED_SUBRESOURCE::default();
            self.chip.context.Map(&stage.copy, 0, D3D11_MAP_READ, 0, Some(&mut there))?;
            let (wide, high) = (size[0] as usize, size[1] as usize);
            into.resize(wide * high * 4, 0);
            for (line, to) in into.chunks_exact_mut(wide * 4).enumerate() {
                let from = std::slice::from_raw_parts((there.pData as *const u8).add(line * there.RowPitch as usize), wide * 4);
                // Nothing of it is see-through.
                for (to, from) in to.chunks_exact_mut(4).zip(from.chunks_exact(4)) { to.copy_from_slice(&(u32::from_ne_bytes([from[0], from[1], from[2], from[3]]) | 0xff00_0000).to_ne_bytes()) }
            }
            self.chip.context.Unmap(&stage.copy, 0);
        }
        Ok(())
    }
}

/// Checks can leave the graphics chip out.
fn plain() -> bool { cfg!(any(test, debug_assertions, feature = "checks")) && std::env::var_os("CALIBURN_PLAIN_VIDEO").is_some() }

/// How large the pictures are made: never larger than the video, and only as large as they are shown. In a few steps, so that a window that grows doesn't make new ones all the time.
fn fitting(video: [u32; 2], high: u32) -> [u32; 2] {
    const STEPS: [u32; 9] = [270, 360, 480, 600, 720, 900, 1080, 1440, 2160];
    let step = STEPS.into_iter().find(|step| *step as f32 >= high as f32 * 0.96).unwrap_or(u32::MAX);
    if video[1] <= step || video[1] == 0 { return video }
    [((video[0] as u64 * step as u64 / video[1] as u64) as u32).max(2) & !1, step]
}

fn work(shared: &Arc<Shared>, ctx: &Context) {
    unsafe {
        let ready = CoInitializeEx(None, COINIT_MULTITHREADED);
        let parts = Parts::find().filter(|parts| (parts.startup)(MF_VERSION, MFSTARTUP_FULL).is_ok());
        match &parts {
            Some(parts) => { if let Err(error) = play(shared, ctx, parts) { crate::core::log::warn(&format!("The player: {error}")) } (parts.shutdown)().ok().ok(); }
            None => crate::core::log::warn("The player: Windows has no parts for videos here"),
        }
        if !lock(&shared.wish).over { lock(&shared.now).failed = true }
        if ready.is_ok() { CoUninitialize() }
    }
}

/// A clock that is exact to a part of a millisecond, unlike the usual waiting.
struct Clock(HANDLE);
impl Clock { fn new() -> Option<Clock> { unsafe { CreateWaitableTimerExW(None, PCWSTR::null(), CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0) }.ok().map(Clock) } }
impl Drop for Clock { fn drop(&mut self) { unsafe { _ = CloseHandle(self.0) } } }

fn play(shared: &Arc<Shared>, ctx: &Context, parts: &Parts) -> Result<()> {
    let clock = Clock::new();
    let mut engine: Option<Engine> = None;
    let (mut turn, mut playing, mut spare, mut busy_until) = (0u64, false, vec![], std::time::Instant::now());
    let (mut sound, mut speed, mut again) = (None, 1.0, None);
    // Where it jumps to, until it is there. Until then Windows still tells the old time.
    let mut jump: Option<(f64, std::time::Instant)> = None;

    loop {
        let wish = { let wish = lock(&shared.wish); if wish.over { return Ok(()) } wish.clone() };
        if wish.turn != turn {
            turn = wish.turn;
            (playing, speed, jump) = (false, 1.0, None);
            *lock(&shared.now) = Now { turn, ..Default::default() };
            let Some(file) = &wish.file else { engine = None; sound = None; again = None; lock(&shared.picture).dots = vec![]; spare = vec![]; continue };
            // One that stopped working, for example because the graphics driver was replaced, is made new.
            if engine.as_ref().is_some_and(|engine| unsafe { engine.chip.device.GetDeviceRemovedReason() }.is_err()) { engine = None; sound = None; again = None }
            let opened = match &engine { Some(_) => Ok(()), None => Engine::new(parts, shared).map(|new| engine = Some(new)) }.and_then(|_| engine.as_ref().map_or(Ok(()), |engine| engine.open(parts, file)));
            if let Err(error) = opened { crate::core::log::warn(&format!("The player: {error}")); lock(&shared.now).failed = true; engine = None; sound = None; again = None; ctx.request_repaint() }
            busy_until = std::time::Instant::now() + std::time::Duration::from_secs(1);
        }

        let mut lively = false;
        if let Some(own) = &mut engine && !lock(&shared.now).failed {
            let video = own.engine.clone();
            unsafe {
                if sound != Some((wish.volume, wish.muted)) { sound = Some((wish.volume, wish.muted)); _ = video.SetMuted(wish.muted); _ = video.SetVolume((wish.volume as f64).clamp(0.0, 1.0)); }
                if again != Some(wish.again) { again = Some(wish.again); _ = video.SetLoop(wish.again); }
                let ready = video.GetReadyState() as i32 >= MF_MEDIA_ENGINE_READY_HAVE_METADATA.0;
                let mut size = [0, 0];
                if ready { _ = video.GetNativeVideoSize(Some(&mut size[0]), Some(&mut size[1])); }

                if ready {
                    if speed != wish.rate { speed = wish.rate; _ = video.SetDefaultPlaybackRate(speed); _ = video.SetPlaybackRate(speed); }
                    // One jump after the other, always to the newest place.
                    if !video.IsSeeking().as_bool() && let Some(time) = wish.seek {
                        let long = video.GetDuration();
                        let time = if long.is_finite() { time.min((long - 0.01).max(0.0)) } else { time };
                        _ = video.SetCurrentTime(time);
                        jump = Some((time, std::time::Instant::now()));
                        busy_until = std::time::Instant::now() + std::time::Duration::from_millis(700);
                        let mut wishes = lock(&shared.wish);
                        if wishes.seek == wish.seek && wishes.turn == turn { wishes.seek = None }
                    }
                }
                if wish.play != playing {
                    playing = wish.play;
                    if playing { if video.IsEnded().as_bool() && wish.seek.is_none() { _ = video.SetCurrentTime(0.0); } _ = video.Play(); } else { _ = video.Pause(); }
                }

                // Pictures
                // Also once more when it is shown in another size while it stands still. While it is hidden the new one waits.
                let made = fitting(size, wish.high);
                if ready && size[1] > 0 && !wish.hidden && (own.ticks() || own.stage.as_ref().is_some_and(|stage| stage.size != made) && lock(&shared.now).pictures > 0) {
                    if own.copy(made, &mut spare).is_ok() {
                        let mut picture = lock(&shared.picture);
                        std::mem::swap(&mut picture.dots, &mut spare);
                        (picture.size, picture.turn, picture.fresh) = (made, turn, true);
                        drop(picture);
                        lock(&shared.now).pictures += 1;
                        ctx.request_repaint()
                    }
                }

                let ended = ready && video.IsEnded().as_bool();
                if ended && playing && !wish.again && wish.seek.is_none() && lock(&shared.wish).turn == turn {
                    // The button shows play again. Without the pause a jump would make it go on.
                    playing = false;
                    _ = video.Pause();
                    lock(&shared.wish).play = false;
                    ctx.request_repaint()
                }
                if jump.is_some_and(|(_, since)| !video.IsSeeking().as_bool() && since.elapsed().as_millis() > 25) { jump = None }
                let long = video.GetDuration();
                // A file without a picture, or one that Windows can't show
                let blind = ready && (!video.HasVideo().as_bool() || size[1] == 0 && video.GetReadyState() as i32 >= MF_MEDIA_ENGINE_READY_HAVE_CURRENT_DATA.0);
                if blind { _ = video.Pause(); }
                let failed = own.wrong.load(Ordering::Acquire) || blind;
                let mut now = lock(&shared.now);
                let before = *now;
                (now.ready, now.failed, now.ended, now.time, now.long, now.size) = (ready, failed, ended, jump.map_or_else(|| video.GetCurrentTime(), |(time, _)| time), if long.is_finite() { long } else { 0.0 }, size);
                if (before.ready, before.failed, before.ended) != (ready, failed, ended) { ctx.request_repaint() }
                lively = playing || !ready || video.IsSeeking().as_bool() || std::time::Instant::now() < busy_until;
                if failed { lively = false }
            }
        }

        // A picture of the video can come at any moment while it plays. Otherwise only the bell wakes it.
        let pause: u32 = if wish.hidden { 100 } else { 4 };
        unsafe {
            let woken = match &clock {
                Some(clock) if lively && SetWaitableTimer(clock.0, &-(pause as i64 * 10_000), 0, None, None, false).is_ok() => WaitForMultipleObjects(&[shared.bell.0, clock.0], false, 1000),
                _ => WaitForSingleObject(shared.bell.0, if lively { pause } else { INFINITE }),
            };
            if woken == WAIT_FAILED { return Err(windows::core::Error::from_thread()) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn pictures_fit() {
        assert_eq!(fitting([1920, 1080], 1080), [1920, 1080]);
        assert_eq!(fitting([1920, 1080], 1115), [1920, 1080], "never larger than the video");
        assert_eq!(fitting([1920, 1080], 640), [1280, 720]);
        assert_eq!(fitting([1920, 1080], 150), [480, 270]);
        assert_eq!(fitting([800, 600], 9000), [800, 600]);
        assert_eq!(fitting([1919, 1079], 300), [640, 360]);
        assert_eq!(fitting([0, 0], 300), [0, 0]);
    }

    /// A file that is no video ends with a plain answer, and the thread ends with the player.
    #[test]
    fn refuses_other_files() {
        let file = std::env::temp_dir().join(format!("caliburn no video {}.mp4", std::process::id()));
        std::fs::write(&file, b"this is no video").unwrap();
        let ctx = Context::default();
        let mut player = Player::new(&ctx, true).unwrap();
        for file in [file.as_path(), Path::new(r"C:\Gone\nothing.mp4")] {
            player.open(file, 0.0, false);
            let start = Instant::now();
            while !player.now().failed && start.elapsed() < Duration::from_secs(20) { std::thread::sleep(Duration::from_millis(5)) }
            assert!(player.now().failed, "{file:?}: {:?}", player.now());
        }
        player.close();
        player.wish(|wish| wish.over = true);
        player.worker.take().unwrap().join().unwrap();
        std::fs::remove_file(&file).expect("the file is free again");
    }

    /// By hand: plays the clips in the folder `CLIPS` without sound and tells what it costs.
    #[test]
    #[ignore]
    fn plays_clips() {
        let used = || unsafe {
            let mut t = [windows::Win32::Foundation::FILETIME::default(); 4];
            let [a, b, c, d] = &mut t;
            _ = GetProcessTimes(GetCurrentProcess(), a, b, c, d);
            [t[2], t[3]].iter().map(|t| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64).sum::<u64>() as f64 / 1e7
        };
        let holds = || unsafe {
            use windows::Win32::System::ProcessStatus::*;
            let mut all = PROCESS_MEMORY_COUNTERS_EX { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
            _ = GetProcessMemoryInfo(GetCurrentProcess(), &mut all as *mut _ as _, all.cb);
            let mut handles = 0;
            _ = GetProcessHandleCount(GetCurrentProcess(), &mut handles);
            (all.PrivateUsage >> 20, handles)
        };
        let nap = |ms: u64| std::thread::sleep(Duration::from_millis(ms));
        let files: Vec<PathBuf> = std::fs::read_dir(std::env::var("CLIPS").unwrap()).unwrap().filter_map(|f| Some(f.ok()?.path())).filter(|f| f.extension().is_some_and(|e| e == "mp4")).collect();
        let ctx = Context::default();
        println!("before: {:?}", holds());
        let mut player = Player::new(&ctx, true).unwrap();
        let until = |player: &Player, what: &str, ok: &dyn Fn(Now) -> bool| { let start = Instant::now(); while !ok(player.now()) { assert!(start.elapsed() < Duration::from_secs(12), "{what}: {:?}", player.now()); nap(1) } println!("{what}: {:.0} ms", start.elapsed().as_secs_f64() * 1000.0) };

        for file in &files {
            player.open(file, 0.0, false);
            player.shown(1080, false);
            until(&player, "ready", &|now| now.ready);
            until(&player, "first picture", &|now| now.pictures > 0);
            println!("{:?}", player.now());
            nap(300);
            let (a, cpu, start) = (player.now(), used(), Instant::now());
            nap(4000);
            let (b, wall) = (player.now(), start.elapsed().as_secs_f64());
            println!("plays: {:.3} s in {wall:.3} s, {:.1} pictures a second, {:.1} % of a core", b.time - a.time, (b.pictures - a.pictures) as f64 / wall, (used() - cpu) / wall * 100.0);
            player.shown(200, false);
            let (a, cpu, start) = (player.now(), used(), Instant::now());
            nap(2000);
            println!("small: {:.1} pictures a second, {:.1} % of a core", (player.now().pictures - a.pictures) as f64 / start.elapsed().as_secs_f64(), (used() - cpu) / start.elapsed().as_secs_f64() * 100.0);
            player.shown(1080, true);
            nap(200);
            let (a, cpu, start) = (player.now(), used(), Instant::now());
            nap(1000);
            println!("out of sight: {} pictures, {:.1} % of a core", player.now().pictures - a.pictures, (used() - cpu) / start.elapsed().as_secs_f64() * 100.0);
            player.shown(1080, false);

            for rate in [0.25, 2.0, 3.0] { player.rate(rate); nap(400); let (a, start) = (player.now(), Instant::now()); nap(900); let b = player.now(); println!("speed {rate}: {:.2}, {:.0} pictures a second", (b.time - a.time) / start.elapsed().as_secs_f64(), (b.pictures - a.pictures) as f64 / start.elapsed().as_secs_f64()) }
            player.rate(1.0);
            player.play(false);
            nap(400);
            for time in [8.0, 1.5, 11.0, 0.0, 6.2] {
                let before = player.now().pictures;
                player.seek(time);
                let start = Instant::now();
                let mut seen = vec![];
                while player.now().pictures == before { let t = player.now().time; if (t - time).abs() > 0.02 { seen.push(t) } assert!(start.elapsed() < Duration::from_secs(5), "{:?}", player.now()); nap(1) }
                println!("jump to {time}: {:.0} ms, at {:.3}, other times meanwhile {seen:.2?}", start.elapsed().as_secs_f64() * 1000.0, player.now().time);
            }
            nap(900);
            let (a, cpu) = (player.now(), used());
            nap(1000);
            println!("paused: {} pictures, {:.1} % of a core, moved {:.3}", player.now().pictures - a.pictures, (used() - cpu) * 100.0, player.now().time - a.time);
            assert_eq!((player.now().pictures, player.now().time), (a.pictures, a.time), "it stands still");
            // Many jumps, like dragging along the line
            let (before, start) = (player.now().pictures, Instant::now());
            for i in 0..90 { player.seek(i as f64 * 0.12); nap(16) }
            println!("dragging: {} pictures in {:.1} s", player.now().pictures - before, start.elapsed().as_secs_f64());
            let long = player.now().long;
            player.seek(long - 1.0);
            player.play(true);
            until(&player, "end", &|now| now.ended);
            nap(100);
            println!("ended: {:?}, plays {}", player.now(), player.plays());
            assert!(!player.plays());
            player.play(true);
            until(&player, "from the start", &|now| !now.ended && now.time > 0.05 && now.time < 1.0);
            player.again(true);
            player.seek(long - 0.5);
            until(&player, "over the end", &|now| now.time > long - 0.5);
            until(&player, "again", &|now| now.time < 1.0 && now.time > 0.1);
            assert!(player.plays());
        }
        println!("after these: {:?}", holds());
        for round in 0..4 {
            for i in 0..15 { player.open(&files[i % files.len()], if i % 3 == 0 { 3.0 } else { 0.0 }, true); player.shown(if i % 2 == 0 { 300 } else { 1080 }, false); let start = Instant::now(); while player.now().pictures < 3 && start.elapsed() < Duration::from_secs(5) { nap(1) } assert!(player.now().pictures >= 3, "{:?}", player.now()); if i % 5 == 0 { continue } nap(60) }
            println!("{} videos: {:?}", (round + 1) * 15, holds());
        }
        // Files that are only looked at for a moment
        for i in 0..60 { player.open(&files[i % files.len()], 0.0, true); nap(7) }
        nap(500);
        println!("quick ones: {:?}", holds());
        player.close();
        nap(400);
        println!("closed: {:?}", holds());
        for file in &files { let other = file.with_extension("moved"); std::fs::rename(file, &other).expect("the file is free"); std::fs::rename(other, file).unwrap(); }
        for _ in 0..12 { let mut player = Player::new(&ctx, true).unwrap(); player.open(&files[0], 0.0, true); nap(120); drop(player) }
        drop(player);
        nap(800);
        println!("without a player: {:?}", holds());
    }
}
