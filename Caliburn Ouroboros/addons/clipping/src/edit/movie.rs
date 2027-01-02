//! Reads clips: what is in a file, its pictures one after the other, and its sounds.
use super::plan::VOICES;
use crate::card::Card;
use crate::sound::RATE;
use crate::sounds;
use crate::tape::SECOND;
use std::path::{Path, PathBuf};
use windows::Win32::{Foundation::*, Graphics::{Direct3D11::*, Dxgi::Common::*}, Media::MediaFoundation::*, System::Com::StructuredStorage::PROPVARIANT};
use windows::core::*;

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const ALL: u32 = MF_SOURCE_READER_ALL_STREAMS.0 as u32;
/// Going forward this far is faster than jumping.
const NEAR: i64 = SECOND;

/// What is in a file. `voices` = which of the known sounds it has, where, and how much louder each of them really is.
#[derive(Clone, Debug)]
pub struct Movie { pub file: PathBuf, pub size: (u32, u32), pub fps: u32, pub kbps: u32, pub long: i64, pub voices: Vec<(usize, u32, f32)> }

fn open(file: &Path, card: Option<&Card>) -> Result<IMFSourceReader> {
    unsafe {
        let mut about = None;
        MFCreateAttributes(&mut about, 4)?;
        let about = about.ok_or(E_FAIL)?;
        if let Some(card) = card {
            about.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, &card.manager)?;
            about.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
            if plain() { about.SetUINT32(&MF_SOURCE_READER_DISABLE_DXVA, 1)? }
        }
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(file), &about)?;
        reader.SetStreamSelection(ALL, false)?;
        Ok(reader)
    }
}
/// Checks can leave the decoder of the chip out.
fn plain() -> bool { cfg!(debug_assertions) && std::env::var_os("CALIBURN_PLAIN_VIDEO").is_some() }
fn jump(reader: &IMFSourceReader, time: i64) -> Result<()> { unsafe { reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(time.max(0))) } }

/// What is in a clip.
pub fn look(file: &Path) -> Result<Movie> {
    unsafe {
        let reader = open(file, None)?;
        let kind = reader.GetNativeMediaType(VIDEO, 0)?;
        let size = kind.GetUINT64(&MF_MT_FRAME_SIZE)?;
        let size = ((size >> 32) as u32, size as u32);
        if size.0 < 16 || size.1 < 16 { return Err(Error::new(E_FAIL, "This is no video")) }
        let source: IMFMediaSource = { let mut source = std::ptr::null_mut(); reader.GetServiceForStream(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &GUID::zeroed(), &IMFMediaSource::IID, &mut source)?; IMFMediaSource::from_raw(source) };
        let about = source.CreatePresentationDescriptor()?;
        let long = about.GetUINT64(&MF_PD_DURATION)? as i64;
        if long <= 0 { return Err(Error::new(E_FAIL, "This video has no length")) }

        // Windows can count them from behind. In the file the video comes first, so it shows which way that is.
        let (mut streams, mut behind) = (vec![], false);
        for i in 0..about.GetStreamDescriptorCount()? {
            let (mut on, mut stream) = (BOOL(0), None);
            about.GetStreamDescriptorByIndex(i, &mut on, &mut stream)?;
            let kind = stream.ok_or(E_FAIL)?.GetMediaTypeHandler()?.GetMajorType()?;
            if kind == MFMediaType_Audio { streams.push(i) } else if kind == MFMediaType_Video { behind = !streams.is_empty() }
        }
        if behind { streams.reverse() }
        let list = sounds::list(file);
        let mut voices: Vec<(usize, u32, f32)> = if list.len() == streams.len() { list.iter().zip(&streams).filter_map(|(sound, stream)| Some((VOICES.iter().position(|name| *name == sound.name)?, *stream, sound.louder))).collect() } else { vec![] };
        voices.sort_by_key(|voice| voice.0);
        voices.dedup_by_key(|voice| voice.0);
        // Without names there is only the one that every player plays.
        if voices.is_empty() && let Some(first) = streams.first() { voices.push((3, *first, 1.0)) }

        let bytes = std::fs::metadata(file).map_or(0, |about| about.len());
        let usual = kind.GetUINT64(&MF_MT_FRAME_RATE).map_or(30.0, |rate| (rate >> 32) as f64 / (rate as u32).max(1) as f64);
        let fps = round(sounds::pace(file).unwrap_or(usual));
        Ok(Movie { file: file.into(), size, fps, kbps: (bytes as f64 * 8.0 / 1000.0 / (long as f64 / SECOND as f64)).min(200_000.0) as u32, long, voices })
    }
}
/// To the nearest usual one.
fn round(fps: f64) -> u32 { [24, 25, 30, 48, 50, 60].into_iter().min_by(|a, b| (*a as f64 - fps).abs().total_cmp(&(*b as f64 - fps).abs())).unwrap_or(30) }

// Pictures

#[derive(Clone)]
pub struct Frame { pub time: i64, pub picture: ID3D11Texture2D, pub slice: u32, _sample: IMFSample }
/// The pictures of a clip, one after the other.
pub struct Film { pub file: PathBuf, pub size: (u32, u32), reader: IMFSourceReader, device: ID3D11Device, context: ID3D11DeviceContext, now: Option<Frame>, next: Option<Frame>, over: bool }
impl Film {
    pub fn open(card: &Card, movie: &Movie) -> Result<Film> {
        unsafe {
            let reader = self::open(&movie.file, Some(card))?;
            let kind = MFCreateMediaType()?;
            kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            kind.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
            reader.SetCurrentMediaType(VIDEO, None, &kind)?;
            reader.SetStreamSelection(VIDEO, true)?;
            Ok(Film { file: movie.file.clone(), size: movie.size, reader, device: card.device.clone(), context: card.context.clone(), now: None, next: None, over: false })
        }
    }
    fn read(&mut self) -> Result<Option<Frame>> {
        unsafe {
            loop {
                let (mut flags, mut time, mut data) = (0, 0, None);
                self.reader.ReadSample(VIDEO, 0, None, Some(&mut flags), Some(&mut time), Some(&mut data))?;
                if let Some(data) = data { let (picture, slice) = self.picture(&data)?; return Ok(Some(Frame { time, picture, slice, _sample: data })) }
                if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 | MF_SOURCE_READERF_ERROR.0) as u32 != 0 { self.over = true; return Ok(None) }
            }
        }
    }
    /// Without a decoder in the chip the picture still has to get there.
    fn picture(&self, data: &IMFSample) -> Result<(ID3D11Texture2D, u32)> {
        unsafe {
            if let Ok(place) = data.GetBufferByIndex(0)?.cast::<IMFDXGIBuffer>() {
                let mut picture: Option<ID3D11Texture2D> = None;
                place.GetResource(&ID3D11Texture2D::IID, &mut picture as *mut _ as _)?;
                return Ok((picture.ok_or(E_FAIL)?, place.GetSubresourceIndex()?))
            }
            let (buffer, mut dots, mut length) = (data.ConvertToContiguousBuffer()?, std::ptr::null_mut(), 0);
            // A decoder can add a few lines at the bottom.
            let high = { let kind = self.reader.GetCurrentMediaType(VIDEO)?; (kind.GetUINT64(&MF_MT_FRAME_SIZE)? as u32).max(self.size.1).next_multiple_of(2) };
            let wide = (self.reader.GetCurrentMediaType(VIDEO)?.GetUINT64(&MF_MT_FRAME_SIZE)? >> 32) as u32;
            buffer.Lock(&mut dots, None, Some(&mut length))?;
            let about = D3D11_TEXTURE2D_DESC { Width: wide, Height: high, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_NV12, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32, ..Default::default() };
            let mut picture = None;
            let made = if length as u64 * 2 < wide as u64 * high as u64 * 3 { Err(E_FAIL.into()) } else { self.device.CreateTexture2D(&about, None, Some(&mut picture)) };
            if let (Ok(()), Some(picture)) = (&made, &picture) { self.context.UpdateSubresource(picture, 0, None, dots as _, wide, 0) }
            buffer.Unlock()?;
            made?;
            Ok((picture.ok_or(E_FAIL)?, 0))
        }
    }
    /// How far away this moment is: nothing when the next pictures lead there.
    pub fn away(&self, time: i64) -> i64 { match &self.now { Some(now) if now.time <= time && time - now.time < NEAR => 0, Some(now) => (time - now.time).abs(), None => i64::MAX } }
    /// The picture of this moment. While `hurry` says so it stops on the way there and gives the one it has.
    pub fn at(&mut self, time: i64, hurry: &mut dyn FnMut() -> bool) -> Result<Option<Frame>> {
        if self.away(time) != 0 {
            (self.now, self.next, self.over) = (None, None, false);
            jump(&self.reader, time)?;
            self.now = self.read()?;
        }
        loop {
            if self.next.is_none() && !self.over { self.next = self.read()? }
            let Some(next) = self.next.take_if(|next| next.time <= time) else { break };
            self.now = Some(next);
            if hurry() { break }
        }
        Ok(self.now.clone())
    }
    /// The picture after the last one.
    pub fn next(&mut self) -> Result<Option<Frame>> { if self.next.is_none() && !self.over { self.next = self.read()? } if let Some(next) = self.next.take() { self.now = Some(next.clone()); return Ok(Some(next)) } Ok(None) }
    /// When the next picture comes.
    pub fn due(&self) -> Option<i64> { self.next.as_ref().map(|next| next.time) }
    /// The nearest picture before this moment that can be shown without any other, which is fast.
    pub fn near(&mut self, time: i64) -> Result<Option<Frame>> { (self.now, self.next, self.over) = (None, None, false); jump(&self.reader, time)?; self.read() }
}

/// The finished pictures of a clip as they are in the file, for a video that only gets another sound or another end.
pub fn pieces(movie: &Movie, until: i64, each: &mut dyn FnMut(&IMFMediaType, i64, bool, &[u8]) -> Result<()>) -> Result<()> {
    unsafe {
        let reader = open(&movie.file, None)?;
        reader.SetStreamSelection(VIDEO, true)?;
        let kind = reader.GetCurrentMediaType(VIDEO)?;
        loop {
            let (mut flags, mut time, mut data) = (0, 0, None);
            reader.ReadSample(VIDEO, 0, None, Some(&mut flags), Some(&mut time), Some(&mut data))?;
            if let Some(data) = data {
                if time >= until { return Ok(()) }
                let (buffer, mut dots, mut length) = (data.ConvertToContiguousBuffer()?, std::ptr::null_mut(), 0);
                buffer.Lock(&mut dots, None, Some(&mut length))?;
                let done = each(&kind, time, data.GetUINT32(&MFSampleExtension_CleanPoint).unwrap_or(0) != 0, std::slice::from_raw_parts(dots, length as usize));
                buffer.Unlock()?;
                done?
            }
            if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 | MF_SOURCE_READERF_ERROR.0) as u32 != 0 { return Ok(()) }
        }
    }
}
/// Whether its pictures can go into a new file as they are. In videos from elsewhere they can stand in another order than they are shown.
pub fn copies(movie: &Movie) -> bool {
    unsafe {
        let straight = || -> Result<bool> {
            let reader = open(&movie.file, None)?;
            if reader.GetNativeMediaType(VIDEO, 0)?.GetGUID(&MF_MT_SUBTYPE)? != MFVideoFormat_H264 { return Ok(false) }
            reader.SetStreamSelection(VIDEO, true)?;
            let mut before = i64::MIN;
            for _ in 0..90 {
                let (mut flags, mut time, mut data) = (0, 0, None);
                reader.ReadSample(VIDEO, 0, None, Some(&mut flags), Some(&mut time), Some(&mut data))?;
                if data.is_none() { break }
                if time <= before { return Ok(false) }
                before = time
            }
            Ok(true)
        };
        straight().unwrap_or(false)
    }
}

// Sounds

/// One sound of a clip, left and right one after the other, from any moment on.
pub struct Voice { reader: IMFSourceReader, stream: u32, louder: f32, /// The first sample that is kept
    start: i64, kept: Vec<f32>, over: bool, /// Where it is over for good, once that is known
    ends: i64 }
/// This much from before stays, because changing the speed looks back a little.
const BEHIND: i64 = RATE as i64 / 2;
impl Voice {
    pub fn open(file: &Path, stream: u32, louder: f32) -> Result<Voice> {
        unsafe {
            let reader = self::open(file, None)?;
            let kind = MFCreateMediaType()?;
            kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            kind.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float)?;
            for (key, value) in [(MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE as u32), (MF_MT_AUDIO_NUM_CHANNELS, 2), (MF_MT_AUDIO_BITS_PER_SAMPLE, 32), (MF_MT_AUDIO_BLOCK_ALIGNMENT, 8), (MF_MT_AUDIO_AVG_BYTES_PER_SECOND, RATE as u32 * 8)] { kind.SetUINT32(&key, value)? }
            reader.SetStreamSelection(stream, true)?;
            reader.SetCurrentMediaType(stream, None, &kind)?;
            Ok(Voice { reader, stream, louder, start: 0, kept: vec![], over: false, ends: i64::MAX })
        }
    }
    fn end(&self) -> i64 { self.start + self.kept.len() as i64 / 2 }
    /// Reads on. The first time after a jump tells where that is.
    fn more(&mut self) -> Result<()> {
        unsafe {
            let (mut flags, mut time, mut data) = (0, 0, None);
            self.reader.ReadSample(self.stream, 0, None, Some(&mut flags), Some(&mut time), Some(&mut data))?;
            if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 | MF_SOURCE_READERF_ERROR.0) as u32 != 0 { self.over = true }
            let Some(data) = data else { return Ok(()) };
            let at = super::plan::place_of(time.max(0));
            if self.kept.is_empty() { self.start = at }
            // A hole stays silent. Times that are only rounded are none.
            let hole = at - self.end();
            if hole > RATE as i64 / 500 { self.kept.resize(self.kept.len() + hole.min(RATE as i64 * 60) as usize * 2, 0.0) }
            let (buffer, mut place, mut length) = (data.ConvertToContiguousBuffer()?, std::ptr::null_mut(), 0);
            buffer.Lock(&mut place, None, Some(&mut length))?;
            self.kept.extend(std::slice::from_raw_parts(place as *const f32, length as usize / 8 * 2).iter().map(|sample| sample * self.louder));
            buffer.Unlock()
        }
    }
    /// What is heard from this sample on. Before the start and after the end it is silent.
    pub fn read(&mut self, at: i64, out: &mut [f32]) -> Result<()> {
        // A sound can be shorter than the pictures.
        if at >= self.ends { out.fill(0.0); return Ok(()) }
        let until = at + out.len() as i64 / 2;
        if at.max(0) < self.start || at > self.end() + RATE as i64 {
            self.kept.clear();
            self.over = false;
            // A little earlier, because the first moment after a jump isn't clean.
            jump(&self.reader, (at.max(0) as i128 * SECOND as i128 / RATE as i128) as i64 - SECOND / 10)?;
            self.start = 0;
            while self.kept.is_empty() && !self.over { self.more()? }
        }
        while self.end() < until && !self.over { self.more()? }
        if self.over { self.ends = if self.kept.is_empty() { at.max(0) } else { self.end() } }
        out.fill(0.0);
        let first = at.max(self.start);
        if first < until.min(self.end()) { let count = (until.min(self.end()) - first) as usize * 2; let (to, from) = ((first - at) as usize * 2, (first - self.start) as usize * 2); out[to..to + count].copy_from_slice(&self.kept[from..from + count]) }
        let old = (at - BEHIND - self.start).clamp(0, self.kept.len() as i64 / 2);
        // Not every time, because everything behind it has to move.
        if old > RATE as i64 { self.kept.drain(..old as usize * 2); self.start += old }
        Ok(())
    }
}
