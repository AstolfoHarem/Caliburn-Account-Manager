//! Pictures in the graphics memory become H.264 video, by the part of the graphics chip that is made for it.
use crate::card::Card;
use crate::tape::{Format, Piece, SECOND};
use std::collections::VecDeque;
use std::mem::ManuallyDrop;
use std::sync::Arc;
use windows::Win32::{Foundation::*, Graphics::{Direct3D11::*, Dxgi::Common::*}, Media::MediaFoundation::*, System::Variant::*};
use windows::core::*;

/// So many pictures can wait inside the chip.
const ROOM: usize = 6;
/// Finer than this can't be seen anymore. Without it a picture that stands still would fill up the whole bitrate.
const FINEST: u32 = 22;
/// A whole picture comes at least this often, and a clip can only start with one.
const WHOLE: i64 = 2 * SECOND;

/// Checks pretend that the chip only makes one whole picture.
fn once() -> bool { cfg!(debug_assertions) && std::env::var_os("CALIBURN_ONCE").is_some() }

fn pack(high: u32, low: u32) -> u64 { (high as u64) << 32 | low as u64 }
fn even(x: f64) -> u32 { (x / 2.0).round() as u32 * 2 }

/// The size of the video for a window of this size. It never gets bigger than the window.
pub fn shape(from: (u32, u32), limit: u32) -> (u32, u32) {
    let (wide, high) = (from.0.max(1) as f64, from.1.max(1) as f64);
    let small = (limit as f64 / high).min(limit as f64 * 2.4 / wide).min(4096.0 / wide).min(1.0);
    (even(wide * small).max(256), even(high * small).max(144))
}

/// Thousand bits per second when a lot is going on.
pub fn rate(size: (u32, u32), fps: u32) -> u32 {
    let share = (size.0 * size.1) as f64 / (1280.0 * 720.0);
    ((4000.0 * share.powf(0.85) * (fps as f64 / 30.0).powf(0.585)) as u32).clamp(800, 40_000)
}

/// Checks pretend that the chip can't make more than this.
#[cfg(debug_assertions)]
static MADE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
#[cfg(debug_assertions)]
fn full() -> bool { std::env::var("CALIBURN_MOST").ok().and_then(|most| most.parse().ok()).is_some_and(|most: usize| MADE.load(std::sync::atomic::Ordering::Relaxed) >= most) }

/// A chip can only make so many videos at once. With this a clip or the editor asks the recorder to give one back. The editor is a program of its own.
pub struct Room(HANDLE);
unsafe impl Send for Room {}
impl Room {
    pub fn new() -> Result<Room> { unsafe { windows::Win32::System::Threading::CreateEventW(None, false, false, w!("Local\\Caliburn Clipping room")) }.map(Room) }
    fn ask(&self) { _ = unsafe { windows::Win32::System::Threading::SetEvent(self.0) } }
    pub fn asked(&self) -> bool { unsafe { windows::Win32::System::Threading::WaitForSingleObject(self.0, 0) == WAIT_OBJECT_0 } }
}
impl Drop for Room { fn drop(&mut self) { _ = unsafe { CloseHandle(self.0) } } }

pub struct Encoder { mft: IMFTransform, events: IMFMediaEventGenerator, codec: ICodecAPI, targets: Vec<ID3D11Texture2D>, turn: usize, want: usize, inside: VecDeque<i64> /* the times of the pictures in the chip */, since: i64, whole: i64, format: Option<Arc<Format>>, pub size: (u32, u32), pub fps: u32 }

impl Encoder {
    /// For work that is not recording. When the chip has no room for it, a window in the background has to wait for a while.
    pub fn when_free(card: &Card, wide: u32, high: u32, fps: u32, kbps: u32) -> Result<Encoder> {
        let mut made = Encoder::new(card, wide, high, fps, kbps);
        if made.is_err() && let Ok(room) = Room::new() {
            room.ask();
            for _ in 0..25 {
                crate::saving();
                std::thread::sleep(std::time::Duration::from_millis(100));
                made = Encoder::new(card, wide, high, fps, kbps);
                if made.is_ok() { break }
            }
        }
        made
    }
    pub fn new(card: &Card, wide: u32, high: u32, fps: u32, kbps: u32) -> Result<Encoder> {
        #[cfg(debug_assertions)]
        if full() { return Err(Error::new(E_FAIL, "The chip is full")) }
        unsafe {
            let mut about = None;
            MFCreateAttributes(&mut about, 1)?;
            let about = about.ok_or(E_FAIL)?;
            about.SetBlob(&MFT_ENUM_ADAPTER_LUID, std::slice::from_raw_parts(&card.luid as *const _ as *const u8, size_of::<LUID>()))?;
            let wanted = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: MFVideoFormat_H264 };
            let (mut list, mut count) = (std::ptr::null_mut::<Option<IMFActivate>>(), 0);
            MFTEnum2(MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER, None, Some(&wanted), &about, &mut list, &mut count)?;
            let found: Vec<IMFActivate> = (0..count as usize).filter_map(|i| (*list.add(i)).take()).collect();
            windows::Win32::System::Com::CoTaskMemFree(Some(list as _));
            let first = found.first().ok_or_else(|| Error::new(E_FAIL, "This PC has no video encoder"))?;

            let mft: IMFTransform = first.ActivateObject()?;
            mft.GetAttributes()?.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
            mft.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, card.manager.as_raw() as usize)?;
            let codec: ICodecAPI = mft.cast()?;
            // Not every chip knows all of them, and it works without.
            for (key, value) in [
                (CODECAPI_AVEncCommonRateControlMode, VARIANT::from(eAVEncCommonRateControlMode_PeakConstrainedVBR.0 as u32)), (CODECAPI_AVEncCommonMeanBitRate, VARIANT::from(kbps * 1000)), (CODECAPI_AVEncCommonMaxBitRate, VARIANT::from(kbps * 1150)),
                (CODECAPI_AVEncVideoMinQP, VARIANT::from(FINEST)), (CODECAPI_AVEncMPVGOPSize, VARIANT::from(if once() { 1 << 20 } else { fps * (WHOLE / SECOND) as u32 })), (CODECAPI_AVEncMPVDefaultBPictureCount, VARIANT::from(0u32)), (CODECAPI_AVLowLatencyMode, VARIANT::from(!card.queues)),
            ] { _ = codec.SetValue(&key, &value); }

            let kind = |format: GUID| -> Result<IMFMediaType> {
                let kind = MFCreateMediaType()?;
                kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                kind.SetGUID(&MF_MT_SUBTYPE, &format)?;
                kind.SetUINT64(&MF_MT_FRAME_SIZE, pack(wide, high))?;
                kind.SetUINT64(&MF_MT_FRAME_RATE, pack(fps, 1))?;
                kind.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))?;
                for (key, value) in [(MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0), (MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0), (MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0), (MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0), (MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0)] { kind.SetUINT32(&key, value as u32)? }
                Ok(kind)
            };
            let out = kind(MFVideoFormat_H264)?;
            out.SetUINT32(&MF_MT_AVG_BITRATE, kbps * 1000)?;
            out.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
            mft.SetOutputType(0, &out, 0)?;
            mft.SetInputType(0, &kind(MFVideoFormat_NV12)?, 0)?;

            let targets = (0..ROOM).map(|_| {
                let mut target = None;
                card.device.CreateTexture2D(&D3D11_TEXTURE2D_DESC {
                    Width: wide, Height: high, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_NV12, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_VIDEO_ENCODER.0) as u32, ..Default::default()
                }, None, Some(&mut target))?;
                target.ok_or(E_FAIL.into())
            }).collect::<Result<Vec<ID3D11Texture2D>>>()?;

            mft.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            let events = mft.cast()?;
            #[cfg(debug_assertions)]
            MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Ok(Encoder { events, mft, codec, targets, turn: 0, want: 0, inside: VecDeque::with_capacity(ROOM), since: i64::MIN, whole: i64::MIN, format: None, size: (wide, high), fps })
        }
    }

    /// Another bitrate from now on. Not every chip can do that while it is working.
    pub fn hurry(&self, kbps: u32) -> bool { unsafe { self.codec.SetValue(&CODECAPI_AVEncCommonMaxBitRate, &VARIANT::from(kbps * 1150)).is_ok() && self.codec.SetValue(&CODECAPI_AVEncCommonMeanBitRate, &VARIANT::from(kbps * 1000)).is_ok() } }

    /// Gives away what is finished.
    pub fn take(&mut self, mut to: impl FnMut(&Arc<Format>, Piece)) -> Result<()> { while let Ok(event) = unsafe { self.events.GetEvent(MF_EVENT_FLAG_NO_WAIT) } { self.handle(event, &mut to)?; } Ok(()) }

    /// Where the next picture has to be drawn, when there is room for it.
    pub fn free(&self) -> Option<ID3D11Texture2D> { (self.want > 0 && self.inside.len() + 1 < ROOM).then(|| self.targets[self.turn].clone()) }

    /// The picture that was drawn last.
    pub fn last(&self) -> Option<&ID3D11Texture2D> { (self.since != i64::MIN).then(|| &self.targets[(self.turn + self.targets.len() - 1) % self.targets.len()]) }

    /// Waits until there is room. Only for work that is not recording.
    pub fn wait(&mut self, mut to: impl FnMut(&Arc<Format>, Piece)) -> Result<ID3D11Texture2D> {
        loop {
            if let Some(target) = self.free() { return Ok(target) }
            let event = unsafe { self.events.GetEvent(MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS(0)) }?;
            self.handle(event, &mut to)?;
        }
    }

    /// The picture was drawn.
    pub fn put(&mut self, time: i64) -> Result<()> {
        unsafe {
            if self.since == i64::MIN { self.since = time }
            // Counted in pictures alone it would take long in a window that shows only a few of them.
            if self.whole != i64::MIN && time - self.whole >= WHOLE && !once() { _ = self.codec.SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &VARIANT::from(1u32)); self.whole = time }
            if self.whole == i64::MIN { self.whole = time }
            let buffer = MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, &self.targets[self.turn], 0, false)?;
            buffer.SetCurrentLength(buffer.cast::<IMF2DBuffer>()?.GetContiguousLength()?)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(time - self.since)?;
            sample.SetSampleDuration(SECOND / self.fps as i64)?;
            self.mft.ProcessInput(0, &sample, 0)?;
            self.turn = (self.turn + 1) % self.targets.len();
            self.want -= 1;
            self.inside.push_back(time - self.since);
            Ok(())
        }
    }

    /// Everything that is still inside.
    pub fn finish(&mut self, mut to: impl FnMut(&Arc<Format>, Piece)) -> Result<()> {
        unsafe {
            self.mft.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0)?;
            self.mft.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0)?;
            loop { let event = self.events.GetEvent(MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS(0))?; if self.handle(event, &mut to)? { return Ok(()) } }
        }
    }

    /// True after the last picture.
    fn handle(&mut self, event: IMFMediaEvent, to: &mut impl FnMut(&Arc<Format>, Piece)) -> Result<bool> {
        unsafe {
            event.GetStatus()?.ok()?;
            let what = MF_EVENT_TYPE(event.GetType()? as i32);
            if what == METransformNeedInput { self.want += 1 }
            if what != METransformHaveOutput { return Ok(what == METransformDrainComplete) }

            let (mut out, mut status) = ([MFT_OUTPUT_DATA_BUFFER::default()], 0);
            let done = self.mft.ProcessOutput(0, &mut out, &mut status);
            let sample = ManuallyDrop::take(&mut out[0].pSample);
            ManuallyDrop::drop(&mut out[0].pEvents);
            if let Err(error) = done {
                if error.code() != MF_E_TRANSFORM_STREAM_CHANGE { return Err(error) }
                self.mft.SetOutputType(0, &self.mft.GetOutputAvailableType(0, 0)?, 0)?;
                return Ok(false);
            }
            left(&mut self.inside, sample.as_ref().and_then(|sample| sample.GetSampleTime().ok()));
            let Some(sample) = sample else { return Ok(false) };
            if self.format.is_none() {
                let kind = MFCreateMediaType()?;
                self.mft.GetOutputCurrentType(0)?.CopyAllItems(&kind)?;
                let mut header = vec![0; kind.GetBlobSize(&MF_MT_MPEG_SEQUENCE_HEADER).unwrap_or(0) as usize];
                if !header.is_empty() && kind.GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut header, None).is_err() { header.clear() }
                self.format = Some(Arc::new(Format { wide: self.size.0, high: self.size.1, fps: self.fps, kind, header }));
            }
            let (buffer, mut data, mut length) = (sample.ConvertToContiguousBuffer()?, std::ptr::null_mut(), 0);
            buffer.Lock(&mut data, None, Some(&mut length))?;
            let bytes: Arc<[u8]> = std::slice::from_raw_parts(data, length as usize).into();
            buffer.Unlock()?;
            let piece = Piece { time: sample.GetSampleTime()? + self.since, key: sample.GetUINT32(&MFSampleExtension_CleanPoint).unwrap_or(0) != 0, data: bytes };
            if let Some(format) = &self.format { to(format, piece) }
            Ok(false)
        }
    }
}
/// The pictures come out in the order they went in. When one comes, the chip is done with all before it too, also with any it swallowed.
fn left(inside: &mut VecDeque<i64>, time: Option<i64>) {
    inside.pop_front();
    while let (Some(first), Some(time)) = (inside.front(), time) && *first <= time { inside.pop_front(); }
}
impl Drop for Encoder {
    // A chip has only so many of them, so it is given back right away.
    fn drop(&mut self) {
        #[cfg(debug_assertions)]
        MADE.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
        unsafe { _ = self.mft.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0); if let Ok(mft) = self.mft.cast::<IMFShutdown>() { _ = mft.Shutdown() } }
    }
}

/// Draws a picture into another size. Black goes where the shape doesn't fit.
pub struct Scaler { video: ID3D11VideoDevice, context: ID3D11VideoContext, list: ID3D11VideoProcessorEnumerator, processor: ID3D11VideoProcessor, to: (u32, u32), from: RECT }
impl Scaler {
    pub fn new(card: &Card, from: (u32, u32), to: (u32, u32), fps: u32, colors: bool) -> Result<Scaler> {
        unsafe {
            let (video, context): (ID3D11VideoDevice, ID3D11VideoContext) = (card.device.cast()?, card.context.cast()?);
            let rate = DXGI_RATIONAL { Numerator: fps, Denominator: 1 };
            let list = video.CreateVideoProcessorEnumerator(&D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE, InputFrameRate: rate, InputWidth: from.0, InputHeight: from.1, OutputFrameRate: rate, OutputWidth: to.0, OutputHeight: to.1, Usage: D3D11_VIDEO_USAGE_OPTIMAL_SPEED,
            })?;
            let processor = video.CreateVideoProcessor(&list, 0)?;
            context.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
            context.VideoProcessorSetOutputBackgroundColor(&processor, true, &D3D11_VIDEO_COLOR { Anonymous: D3D11_VIDEO_COLOR_0 { YCbCr: D3D11_VIDEO_COLOR_YCbCrA { Y: 16.0 / 255.0, Cb: 0.5, Cr: 0.5, A: 1.0 } } });
            if let Ok(context) = context.cast::<ID3D11VideoContext1>() {
                context.VideoProcessorSetStreamColorSpace1(&processor, 0, if colors { DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709 } else { DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709 });
                context.VideoProcessorSetOutputColorSpace1(&processor, DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709);
            }
            Ok(Scaler { video, context, list, processor, to, from: RECT::default() })
        }
    }

    /// The pictures are for a screen and not for a video.
    pub fn for_screen(self) -> Scaler {
        unsafe {
            self.context.VideoProcessorSetOutputBackgroundColor(&self.processor, false, &D3D11_VIDEO_COLOR { Anonymous: D3D11_VIDEO_COLOR_0 { RGBA: D3D11_VIDEO_COLOR_RGBA { R: 0.0, G: 0.0, B: 0.0, A: 1.0 } } });
            if let Ok(context) = self.context.cast::<ID3D11VideoContext1>() { context.VideoProcessorSetOutputColorSpace1(&self.processor, DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709) }
        }
        self
    }
    /// Shows `part` of the picture in this place.
    pub fn place(&mut self, part: RECT, place: RECT) {
        unsafe {
            self.context.VideoProcessorSetStreamSourceRect(&self.processor, 0, true, Some(&part));
            self.context.VideoProcessorSetStreamDestRect(&self.processor, 0, true, Some(&place));
        }
    }

    /// `part` is the piece of the picture that is shown.
    pub fn draw(&mut self, picture: &ID3D11Texture2D, slice: u32, part: RECT, target: &ID3D11Texture2D) -> Result<()> {
        if part != self.from {
            let (wide, high) = ((part.right - part.left).max(1) as f64, (part.bottom - part.top).max(1) as f64);
            let size = (self.to.0 as f64 / wide).min(self.to.1 as f64 / high);
            // A few pixels are rather stretched than left black.
            let fit = |long: f64, room: u32| { let long = (long * size).round() as i32; if room as i32 - long <= 4 { (0, room as i32) } else { let start = (room as i32 - long) / 2 & !1; (start, start + (long & !1)) } };
            let (across, down) = (fit(wide, self.to.0), fit(high, self.to.1));
            self.place(part, RECT { left: across.0, top: down.0, right: across.1, bottom: down.1 });
            self.from = part;
        }
        self.put(picture, slice, target)
    }
    /// Draws it where it was placed.
    pub fn put(&self, picture: &ID3D11Texture2D, slice: u32, target: &ID3D11Texture2D) -> Result<()> {
        unsafe {
            let (mut input, mut output) = (None, None);
            self.video.CreateVideoProcessorInputView(picture, &self.list, &D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                FourCC: 0, ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D, Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPIV { MipSlice: 0, ArraySlice: slice } },
            }, Some(&mut input))?;
            self.video.CreateVideoProcessorOutputView(target, &self.list, &D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC { ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D, ..Default::default() }, Some(&mut output))?;
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM { Enable: true.into(), pInputSurface: ManuallyDrop::new(input), ..Default::default() };
            let done = self.context.VideoProcessorBlt(&self.processor, &output.ok_or(E_FAIL)?, 0, std::slice::from_ref(&stream));
            ManuallyDrop::drop(&mut stream.pInputSurface);
            done
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn swallowed_pictures_take_no_room() {
        let mut inside = VecDeque::from([0, 10, 20, 30, 40]);
        let mut after = |time| -> Vec<i64> { left(&mut inside, time); inside.iter().copied().collect() };
        assert_eq!(after(Some(0)), [10, 20, 30, 40]);
        assert_eq!(after(Some(30)), [40], "10 and 20 were swallowed");
        assert!(after(None).is_empty(), "one without a picture");
        assert!(after(Some(50)).is_empty());
    }
    /// By hand: what is left behind when it is made again and again, as it happens when somebody changes the quality or the size of a window.
    #[test]
    #[ignore]
    fn leaves_nothing_behind() {
        let holds = || { let mut count = 0; unsafe { windows::Win32::System::Threading::GetProcessHandleCount(windows::Win32::System::Threading::GetCurrentProcess(), &mut count) }.unwrap(); count };
        unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED).unwrap(); MFStartup(MF_VERSION, MFSTARTUP_LITE).unwrap() };
        if let Ok(card) = crate::card::pick() {
            for (what, times) in [("encoder", 60), ("scaler", 60)] {
                let mut counts = vec![];
                for i in 0..times {
                    let size = [(1280, 720), (854, 480)][i % 2];
                    if what == "encoder" { if let Err(error) = Encoder::new(&card, size.0, size.1, 60, 6000) { println!("{error}"); break } } else { Scaler::new(&card, (1920, 1080), size, 60, true).unwrap(); }
                    if i % 10 == 9 { std::thread::sleep(std::time::Duration::from_millis(300)); counts.push(holds()) }
                }
                println!("{what}: {counts:?}")
            }
        }
    }
    #[test]
    fn sizes_and_rates() {
        assert_eq!(shape((1920, 1080), 720), (1280, 720));
        assert_eq!(shape((816, 638), 1080), (816, 638), "never bigger than the window");
        assert_eq!(shape((1919, 1017), 1080), (1920, 1018), "only even sizes can be made");
        assert_eq!(shape((3440, 1440), 1080), (2580, 1080));
        assert_eq!(shape((100, 50), 720), (256, 144), "chips refuse tiny videos");
        assert_eq!(rate((1280, 720), 30), 4000);
        let near = |got: u32, wanted: u32| assert!(got.abs_diff(wanted) * 10 < wanted, "{got} instead of {wanted}");
        near(rate((1280, 720), 60), 6000);
        near(rate((1920, 1080), 30), 8000);
        near(rate((1920, 1080), 60), 12_000);
        near(rate((2560, 1440), 60), 19_500);
        near(rate((854, 480), 30), 2000);
    }
}
