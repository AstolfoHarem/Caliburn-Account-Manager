//! Writes a clip. Usually the finished video only has to be put into a file, which takes a moment.
//! It is made again when the window had another size in between, or when the clip has to be smaller.
use crate::capture::Pace;
use crate::card::Card;
use crate::encoder::{Encoder, Scaler, rate, shape};
use crate::sounds;
use crate::sound::{AHEAD, Loud, NAMES, Packet, RATE, even, mix};
use crate::tape::{Format, Part, Piece, SECOND};
use std::cell::Cell;
use std::collections::VecDeque;
use std::mem::ManuallyDrop;
use std::path::{Path, PathBuf};
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
use windows::Win32::{Foundation::*, Graphics::Direct3D11::ID3D11Texture2D, Media::MediaFoundation::*, Storage::FileSystem::GetDiskFreeSpaceExW, System::{Com::*, SystemInformation::GetLocalTime}};
use windows::core::*;

/// Discord takes files up to 20 MB. A little is left for the rest of the file.
const SMALL: usize = 19 * 1024 * 1024 + 512 * 1024;
const VOICE: u32 = 24_000;

/// Nobody may be there to notice that clips that are made by themselves fill up the drive, so this much always stays free.
const FREE: u64 = 2 << 30;
#[cfg(debug_assertions)]
pub static JAM: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A clip that was made by itself has to fit into a message.
pub struct Limit { pub high: u32 }
pub struct Job { pub folder: PathBuf, pub game: String, pub parts: Vec<Part>, pub from: i64, pub until: i64, pub sound: Vec<Heard>, pub limit: Option<Limit> }
/// What it is called, and what was heard.
pub type Heard = (&'static str, Vec<Packet>);
pub struct Saved { pub file: PathBuf, pub seconds: f64, pub size: u64, pub again: bool }

pub fn save(job: Job, card: &mut Option<Card>, luid: LUID) -> Result<Saved> {
    let Job { folder, game, mut parts, from, until, sound, limit } = job;
    let Some(last) = parts.last() else { return Err(Error::new(E_FAIL, "Nothing was recorded yet")) };
    let sound: Vec<Heard> = sound.into_iter().filter(|(_, packets)| !packets.is_empty()).collect();
    // One that is sent only has the finished sound, because every other one would take room in the message.
    let apart = if limit.is_some() { vec![] } else { apart(&sound) };
    let voice = if sound.is_empty() { 0 } else { VOICE };
    let seconds = (until - from) as f64 / SECOND as f64;
    let size = parts.iter().flat_map(|part| &part.pieces).map(|piece| piece.data.len()).sum::<usize>() + (voice as f64 * seconds) as usize;
    let high = limit.as_ref().map_or(u32::MAX, |limit| limit.high);

    std::fs::create_dir_all(&folder).map_err(|error| Error::new(E_FAIL, error.to_string()))?;
    if limit.is_some() && room(&folder).is_some_and(|room| room < FREE) { return Err(Error::new(E_FAIL, "The drive is almost full")) }

    let again = parts.len() > 1 || limit.is_some() && (size > SMALL || last.format.high > high);
    if again {
        let out = shape((last.format.wide, last.format.high), high);
        let fps = if limit.is_some() { last.format.fps.min(30) } else { last.format.fps };
        let mut kbps = rate(out, fps);
        if limit.is_some() { kbps = kbps.min(((SMALL as f64 / seconds.max(1.0) - voice as f64) * 8.0 / 1000.0 / 1.2) as u32) }
        let made = (|| { if card.is_none() { *card = Some(Card::again(luid)?) } remake(card.as_ref().ok_or(E_FAIL)?, &parts, from, out, fps, kbps) })();
        match made {
            Ok(made) => parts = vec![made],
            // Better the longest piece as it is than no clip at all, as long as it can be sent.
            Err(error) => {
                crate::trouble(&error);
                parts.sort_by_key(|part| part.pieces.back().map_or(0, |last| last.time) - part.pieces.front().map_or(0, |first| first.time));
                parts.reverse();
                parts.truncate(1);
                if limit.is_some() && parts.iter().flat_map(|part| &part.pieces).map(|piece| piece.data.len()).sum::<usize>() + (voice as f64 * seconds) as usize > SMALL { return Err(error) }
            }
        }
    }

    let file = free_name(&folder, &format!("{} {}", clean(&game), when()));
    let unfinished = file.with_extension("unfinished");
    let mut written = write(&unfinished, &parts[0], &sound, &apart);
    // Better without the sounds on their own than no clip at all
    if written.is_err() && !apart.is_empty() { written = write(&unfinished, &parts[0], &sound, &[]) }
    let written = written.and_then(|seconds| {
        name(&unfinished, &file).map_err(|error| Error::new(E_FAIL, error.to_string()))?;
        Ok(Saved { size: std::fs::metadata(&file).map_or(0, |about| about.len()), file, seconds, again })
    });
    if written.is_err() { remove(&unfinished) }
    written
}

/// Something can still hold a file that was just written.
pub fn remove(file: &Path) { for _ in 0..20 { if std::fs::remove_file(file).is_ok() || !file.exists() { break } std::thread::sleep(std::time::Duration::from_millis(50)) } }

/// Gives a finished clip its name. A virus scanner can hold a new file for a moment.
pub fn name(from: &Path, to: &Path) -> std::io::Result<()> {
    for _ in 0..30 { if std::fs::rename(from, to).is_ok() { return Ok(()) } if !from.exists() { break } crate::saving(); std::thread::sleep(std::time::Duration::from_millis(100)) }
    std::fs::rename(from, to)
}

/// How much fits onto the drive of a folder.
pub fn room(folder: &Path) -> Option<u64> { let mut room = 0; unsafe { GetDiskFreeSpaceExW(&HSTRING::from(folder), Some(&mut room), None, None) }.ok()?; Some(room) }

/// A name Windows takes.
pub fn clean(name: &str) -> String {
    let name: String = name.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { ' ' } else { c }).collect();
    let name: String = name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect();
    let name = name.trim_matches(['.', ' ']);
    if name.is_empty() { "Roblox".into() } else { name.into() }
}
fn when() -> String { let t = unsafe { GetLocalTime() }; format!("{:04}-{:02}-{:02} {:02}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond) }
fn free_name(folder: &Path, name: &str) -> PathBuf {
    (1..).map(|i| folder.join(if i == 1 { format!("{name}.mp4") } else { format!("{name} ({i}).mp4") })).find(|file| !file.exists()).unwrap_or_default()
}

pub fn sample(data: &[u8], time: i64, long: i64) -> Result<IMFSample> {
    unsafe {
        let (buffer, mut place) = (MFCreateMemoryBuffer(data.len() as u32)?, std::ptr::null_mut());
        buffer.Lock(&mut place, None, None)?;
        std::ptr::copy_nonoverlapping(data.as_ptr(), place, data.len());
        buffer.Unlock()?;
        buffer.SetCurrentLength(data.len() as u32)?;
        let sample = MFCreateSample()?;
        sample.AddBuffer(&buffer)?;
        sample.SetSampleTime(time)?;
        sample.SetSampleDuration(long)?;
        Ok(sample)
    }
}

/// The app deletes unfinished clips. As long as this is open it can't delete this one.
pub fn hold(file: &Path) -> std::io::Result<std::fs::File> { use std::os::windows::fs::OpenOptionsExt; std::fs::OpenOptions::new().read(true).share_mode(3).open(file) }

/// What is kept on its own too: every sound, when there is more than one.
fn apart(sound: &[Heard]) -> Vec<&'static str> {
    let names: Vec<&'static str> = NAMES.into_iter().filter(|name| sound.iter().any(|(other, _)| other == name)).collect();
    if names.len() > 1 { names } else { vec![] }
}

/// A video file that is being written. The finished sound comes first, and it is the only one that players use. Behind it are the others.
pub struct Writer { writer: IMFSinkWriter, video: u32, voices: Vec<u32>, held: std::io::Result<std::fs::File>, /// How much it got, unless nothing of it can be seen in the file
    given: Cell<Option<u64>> }
/// Windows writes on the side. This much may wait for a slow drive.
const PILE: u64 = 64 << 20;
fn written(file: &std::fs::File) -> u64 { file.metadata().map_or(0, |about| about.len()) }
impl Writer {
    pub fn new(file: &Path, kind: &IMFMediaType, voices: usize) -> Result<Writer> {
        unsafe {
            let mut about = None;
            MFCreateAttributes(&mut about, 2)?;
            let about = about.ok_or(E_FAIL)?;
            about.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
            about.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)?;
            let writer = MFCreateSinkWriterFromURL(&HSTRING::from(file), None, &about)?;
            let held = hold(file);
            let video = writer.AddStream(kind)?;
            writer.SetInputMediaType(video, kind, None)?;

            let sound = |format: GUID, bytes: u32| -> Result<IMFMediaType> {
                let kind = MFCreateMediaType()?;
                kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                kind.SetGUID(&MF_MT_SUBTYPE, &format)?;
                for (key, value) in [(MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE as u32), (MF_MT_AUDIO_NUM_CHANNELS, 2), (MF_MT_AUDIO_BITS_PER_SAMPLE, 16), (MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes)] { kind.SetUINT32(&key, value)? }
                Ok(kind)
            };
            let voices = (0..voices).map(|_| {
                let (finished, plain) = (sound(MFAudioFormat_AAC, VOICE)?, sound(MFAudioFormat_PCM, RATE as u32 * 4)?);
                plain.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
                let voice = writer.AddStream(&finished)?;
                writer.SetInputMediaType(voice, &plain, None)?;
                Ok(voice)
            }).collect::<Result<Vec<u32>>>()?;
            writer.BeginWriting()?;
            Ok(Writer { writer, video, voices, held, given: Cell::new(Some(0)) })
        }
    }
    pub fn picture(&self, data: &[u8], key: bool, time: i64, long: i64) -> Result<()> {
        self.given.set(self.given.get().map(|given| given + data.len() as u64));
        self.breathe();
        unsafe {
            let data = sample(data, time, long)?;
            if key { data.SetUINT32(&MFSampleExtension_CleanPoint, 1)? }
            self.writer.WriteSample(self.video, &data)
        }
    }
    /// The next moments of one sound, left and right one after the other.
    pub fn sound(&self, voice: usize, samples: &[i32], time: i64) -> Result<()> {
        let bytes: Vec<u8> = samples.iter().flat_map(|sample| (*sample).clamp(i16::MIN as i32, i16::MAX as i32).to_le_bytes().into_iter().take(2)).collect();
        unsafe { self.writer.WriteSample(self.voices[voice], &sample(&bytes, time, samples.len() as i64 / 2 * SECOND / RATE as i64)?) }
    }
    /// Waits while a slow drive is too far behind, so that the clip isn't in the memory twice.
    fn breathe(&self) {
        let (Some(given), Ok(held)) = (self.given.get(), &self.held) else { return };
        if given < PILE { return }
        let (mut before, mut still) = (written(held), 0);
        while given > before + PILE {
            std::thread::sleep(std::time::Duration::from_millis(10));
            let now = written(held);
            if now > before { crate::saving(); (before, still) = (now, 0) } else { still += 1 }
            if still > 300 { self.given.set(None); break }
        }
    }
    /// What is left is written now. On a slow drive that can take minutes, and as long as the file grows it isn't stuck.
    pub fn finish(self) -> Result<()> {
        let (held, done) = (&self.held, AtomicBool::new(false));
        std::thread::scope(|scope| {
            let watching = scope.spawn(|| { let mut before = 0; while !done.load(Ordering::Acquire) { if let Ok(held) = held { let now = written(held); if now != before { before = now; crate::saving() } } std::thread::park_timeout(std::time::Duration::from_millis(500)) } });
            let finished = unsafe { self.writer.Finalize() };
            done.store(true, Ordering::Release);
            watching.thread().unpark();
            finished
        })
    }
}
/// One on its own is written so that all of it fits, and the file says how much louder it really is, in steps of 1/256.
pub fn louder(most: u32) -> u16 { (most as f32 / 32_000.0 * 256.0).ceil().clamp(256.0, 65_535.0) as u16 }
pub fn quieter(samples: &mut [i32], louder: u16) { if louder > 256 { for sample in samples { *sample = (*sample as f32 * 256.0 / louder as f32).round() as i32 } } }
/// The loudest samples of every 5 ms
pub fn peaks(samples: &[i32]) -> impl Iterator<Item = u32> + '_ { samples.chunks(AHEAD * 2).map(|step| step.iter().map(|sample| sample.unsigned_abs()).max().unwrap_or(0)) }

fn write(file: &Path, part: &Part, sound: &[Heard], apart: &[&'static str]) -> Result<f64> {
    let (Some(first), Some(last)) = (part.pieces.front(), part.pieces.back()) else { return Err(Error::new(E_FAIL, "Nothing was recorded yet")) };
    let (start, step) = (first.time, SECOND / part.format.fps as i64);
    let long = last.time - start + step;
    let writer = Writer::new(file, &part.format.kind, if sound.is_empty() { 0 } else { 1 + apart.len() })?;

    // How loud all of it is
    let (mut mixed, mut steps, mut most) = (vec![0i32; (RATE + AHEAD) * 2], Vec::new(), vec![0u32; apart.len()]);
    let hear = |name: Option<&str>, from: i64, out: &mut [i32]| { out.fill(0); for (_, packets) in sound.iter().filter(|(other, _)| name.is_none_or(|name| name == *other)) { mix(packets, from, out) } };
    for second in 0..if sound.is_empty() { 0 } else { long / SECOND + 1 } {
        let from = start + second * SECOND;
        hear(None, from, &mut mixed[..RATE * 2]);
        steps.extend(peaks(&mixed[..RATE * 2]));
        for (name, most) in apart.iter().zip(&mut most) { hear(Some(name), from, &mut mixed[..RATE * 2]); *most = mixed[..RATE * 2].iter().fold(*most, |most, sample| most.max(sample.unsigned_abs())) }
    }
    let by = even(steps);
    let louder: Vec<u16> = most.into_iter().map(louder).collect();

    // Second by second, so that a player finds picture and sound next to each other.
    let (mut pieces, mut loud) = (part.pieces.iter().peekable(), Loud::default());
    for second in 0..=long / SECOND {
        crate::saving();
        #[cfg(debug_assertions)]
        while JAM.load(std::sync::atomic::Ordering::Relaxed) { std::thread::sleep(std::time::Duration::from_millis(50)) }
        let from = second * SECOND;
        while let Some(piece) = pieces.next_if(|piece| piece.time - start < from + SECOND) {
            let next = pieces.peek().map_or(step, |next| (next.time - piece.time).max(1));
            writer.picture(&piece.data, piece.key, piece.time - start, next)?
        }
        let count = ((long - from).min(SECOND) as i128 * RATE as i128 / SECOND as i128) as usize * 2;
        if count == 0 || sound.is_empty() { continue }
        // A little further, to see what is coming
        hear(None, start + from, &mut mixed[..count + AHEAD * 2]);
        if by < 1.0 { for sample in &mut mixed[..count + AHEAD * 2] { *sample = (*sample as f32 * by).round() as i32 } }
        loud.soften(&mut mixed[..count + AHEAD * 2]);
        writer.sound(0, &mixed[..count], from)?;
        for (i, name) in apart.iter().enumerate() {
            hear(Some(name), start + from, &mut mixed[..count]);
            quieter(&mut mixed[..count], louder[i]);
            writer.sound(i + 1, &mixed[..count], from)?
        }
    }
    writer.finish()?;
    if !apart.is_empty() { sounds::name(file, &apart.iter().copied().zip(louder).collect::<Vec<_>>())? } else if let Some((name, _)) = sound.first() && sound.iter().all(|(other, _)| other == name) { _ = sounds::name_one(file, name) }
    Ok(long as f64 / SECOND as f64)
}

/// Plays the parts and records them once more, all in one size.
fn remake(card: &Card, parts: &[Part], from: i64, size: (u32, u32), fps: u32, kbps: u32) -> Result<Part> {
    let (mut encoder, mut made) = (Encoder::when_free(card, size.0, size.1, fps, kbps)?, None::<Part>);
    let mut keep = |format: &Arc<Format>, piece: Piece| made.get_or_insert_with(|| Part { format: format.clone(), pieces: VecDeque::new() }).pieces.push_back(piece);
    let mut pace = Pace::new(fps);
    for part in parts {
        let (wide, high) = (part.format.wide, part.format.high);
        let mut scaler = Scaler::new(card, (wide, high), size, fps, false)?;
        let whole = RECT { left: 0, top: 0, right: wide as i32, bottom: high as i32 };
        play(card, part, |picture, slice, time| {
            crate::saving();
            if time < from || !pace.wants(time) { return Ok(()) }
            pace.took(time);
            let target = encoder.wait(&mut keep)?;
            scaler.draw(picture, slice, whole, &target)?;
            encoder.put(time)
        })?;
    }
    encoder.finish(&mut keep)?;
    made.ok_or_else(|| Error::new(E_FAIL, "Nothing was recorded yet"))
}

/// Gives every picture of a part, in the graphics memory.
fn play(card: &Card, part: &Part, mut show: impl FnMut(&ID3D11Texture2D, u32, i64) -> Result<()>) -> Result<()> {
    unsafe {
        let decoder: IMFTransform = CoCreateInstance(&CLSID_MSH264DecoderMFT, None, CLSCTX_INPROC_SERVER)?;
        let about = decoder.GetAttributes()?;
        _ = about.SetUINT32(&CODECAPI_AVDecVideoAcceleration_H264, 1);
        _ = about.SetUINT32(&MF_LOW_LATENCY, 1);
        decoder.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, card.manager.as_raw() as usize)?;
        let kind = MFCreateMediaType()?;
        part.format.kind.CopyAllItems(&kind)?;
        decoder.SetInputType(0, &kind, 0)?;
        pick_format(&decoder)?;
        decoder.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
        decoder.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;

        let start = part.pieces.front().map_or(0, |piece| piece.time);
        let mut next = || -> Result<bool> {
            let (mut out, mut status) = ([MFT_OUTPUT_DATA_BUFFER::default()], 0);
            let done = decoder.ProcessOutput(0, &mut out, &mut status);
            let sample = ManuallyDrop::take(&mut out[0].pSample);
            ManuallyDrop::drop(&mut out[0].pEvents);
            match done {
                Ok(()) => {}
                Err(error) if error.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(false),
                Err(error) if error.code() == MF_E_TRANSFORM_STREAM_CHANGE => { pick_format(&decoder)?; return Ok(true) }
                Err(error) => return Err(error),
            }
            let Some(sample) = sample else { return Ok(true) };
            let (place, mut picture): (IMFDXGIBuffer, Option<ID3D11Texture2D>) = (sample.GetBufferByIndex(0)?.cast()?, None);
            place.GetResource(&ID3D11Texture2D::IID, &mut picture as *mut _ as _)?;
            show(&picture.ok_or(E_FAIL)?, place.GetSubresourceIndex()?, sample.GetSampleTime()? + start)?;
            Ok(true)
        };
        for piece in &part.pieces {
            let data = sample(&piece.data, piece.time - start, SECOND / part.format.fps as i64)?;
            while let Err(error) = decoder.ProcessInput(0, &data, 0) { if error.code() != MF_E_NOTACCEPTING || !next()? { return Err(error) } }
            while next()? {}
        }
        decoder.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0)?;
        decoder.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0)?;
        while next()? {}
        Ok(())
    }
}
fn pick_format(decoder: &IMFTransform) -> Result<()> {
    unsafe {
        for i in 0.. { let kind = decoder.GetOutputAvailableType(0, i)?; if kind.GetGUID(&MF_MT_SUBTYPE)? == MFVideoFormat_NV12 { return decoder.SetOutputType(0, &kind, 0) } }
        Ok(())
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::tape::Tape;
    use windows::Win32::Graphics::{Direct3D11::*, Dxgi::Common::*};

    #[test]
    fn names() {
        assert_eq!(clean(" [UPD] Blox: Fruits / 2?  "), "[UPD] Blox Fruits 2");
        assert_eq!((clean("..."), clean("🌸 Sol's RNG")), ("Roblox".into(), "🌸 Sol's RNG".into()));
        let folder = std::env::temp_dir().join(format!("clip-names-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for expected in ["Obby.mp4", "Obby (2).mp4", "Obby (3).mp4"] { let file = free_name(&folder, "Obby"); assert_eq!(file.file_name().unwrap(), expected); std::fs::write(file, "").unwrap() }
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// A file that was left behind can be deleted while another clip is still being written, without harming that one.
    #[test]
    fn holds_what_it_writes() {
        unsafe {
            _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_FULL).unwrap();
            let file = std::env::temp_dir().join(format!("clip-held-{}.unfinished", std::process::id()));
            let mut about = None;
            MFCreateAttributes(&mut about, 1).unwrap();
            let about = about.unwrap();
            about.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4).unwrap();
            let writer = MFCreateSinkWriterFromURL(&HSTRING::from(file.as_path()), None, &about).unwrap();
            let held = hold(&file).unwrap();
            assert!(std::fs::remove_file(&file).is_err() && file.is_file());
            let named = file.with_extension("mp4");
            let letting_go = std::thread::spawn({ let held = held.try_clone().unwrap(); move || { std::thread::sleep(std::time::Duration::from_millis(500)); drop(held) } });
            drop((writer, held));
            name(&file, &named).unwrap();
            letting_go.join().unwrap();
            assert!(named.is_file() && name(&file, &named).is_err(), "one that is gone is not waited for");
            std::fs::rename(&named, &file).unwrap();
            std::fs::remove_file(&file).unwrap();
            assert!(room(&std::env::temp_dir()).unwrap() > 0 && room(Path::new("Q:\\nothing")).is_none());
        }
    }

    /// Size of the video, pictures, length of the picture and of the sound in seconds
    fn look(file: &Path) -> Result<((u32, u32), usize, f64, f64)> {
        unsafe {
            let reader = MFCreateSourceReaderFromURL(&HSTRING::from(file), None)?;
            let read = |stream: u32| -> Result<(usize, f64)> {
                let (mut count, mut end) = (0, 0);
                loop {
                    let (mut flags, mut time, mut data) = (0, 0, None);
                    reader.ReadSample(stream, 0, None, Some(&mut flags), Some(&mut time), Some(&mut data))?;
                    if let Some(data) = data { count += 1; end = time + data.GetSampleDuration()? }
                    if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 { return Ok((count, end as f64 / SECOND as f64)) }
                }
            };
            let video = read(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32)?;
            let sound = read(MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32).unwrap_or_default();
            let size = reader.GetNativeMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, 0)?.GetUINT64(&MF_MT_FRAME_SIZE)?;
            Ok((((size >> 32) as u32, size as u32), video.0, video.1, sound.1))
        }
    }

    /// Everything that can be heard in a file, left and right one after the other.
    pub fn voice_of(file: &Path) -> Vec<i16> { voice(file, MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32) }
    pub fn voice(file: &Path, voice: u32) -> Vec<i16> {
        unsafe {
            let reader = MFCreateSourceReaderFromURL(&HSTRING::from(file), None).unwrap();
            let plain = MFCreateMediaType().unwrap();
            reader.SetStreamSelection(voice, true).unwrap();
            plain.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).unwrap();
            plain.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM).unwrap();
            reader.SetCurrentMediaType(voice, None, &plain).unwrap();
            let mut all = vec![];
            loop {
                let (mut flags, mut data) = (0, None);
                reader.ReadSample(voice, 0, None, Some(&mut flags), None, Some(&mut data)).unwrap();
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 { return all }
                let Some(data) = data else { continue };
                let (buffer, mut place, mut length) = (data.ConvertToContiguousBuffer().unwrap(), std::ptr::null_mut(), 0);
                buffer.Lock(&mut place, None, Some(&mut length)).unwrap();
                all.extend_from_slice(std::slice::from_raw_parts(place as *const i16, length as usize / 2));
                buffer.Unlock().unwrap()
            }
        }
    }

    /// By hand: CLIP = a file. Finds short cuts in the sound.
    #[test]
    #[ignore]
    fn hears_cuts() {
        unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED); MFStartup(MF_VERSION, MFSTARTUP_FULL).unwrap() }
        let all = voice_of(Path::new(&std::env::var("CLIP").unwrap()));
        // The loudest sample of each half millisecond
        let loud: Vec<i32> = all.chunks(48).map(|part| part.iter().map(|sample| (*sample as i32).abs()).max().unwrap()).collect();
        println!("{:.1} s, loudest {}, silent {:.1} %", all.len() as f64 / 96_000.0, loud.iter().max().unwrap(), loud.iter().filter(|peak| **peak <= 3).count() as f64 * 100.0 / loud.len() as f64);
        let (mut cuts, mut i) = (vec![], 0);
        while i < loud.len() {
            if loud[i] > 3 { i += 1; continue }
            let end = (i..loud.len()).find(|j| loud[*j] > 3).unwrap_or(loud.len());
            let near = |range: std::ops::Range<usize>| loud.get(range).and_then(|part| part.iter().max().copied()).unwrap_or(0);
            if end - i >= 2 && end - i < 1000 && near(i.saturating_sub(10)..i) > 40 && near(end..end + 10) > 40 { cuts.push((i as f64 / 2.0, (end - i) as f64 / 2.0)) }
            i = end
        }
        println!("{} cuts; (at ms, long ms): {:?}", cuts.len(), &cuts[..cuts.len().min(60)]);
        println!("between them: {:?}", cuts.windows(2).map(|two| two[1].0 - two[0].0).take(60).collect::<Vec<_>>());
        let per: Vec<usize> = loud.chunks(2000).map(|second| second.iter().filter(|peak| **peak <= 3).count() / 20).collect();
        println!("silent % in each second: {per:?}");
        let (full, mut runs, mut run) = (all.iter().filter(|sample| sample.unsigned_abs() >= 32_700).count(), vec![], 0);
        for two in all.chunks(2) { if two[0].unsigned_abs() >= 32_700 { run += 1 } else if run > 0 { runs.push(run); run = 0 } }
        println!("too loud: {full} samples = {:.3} %, {} times, longest {} samples", full as f64 * 100.0 / all.len() as f64, runs.len(), runs.iter().max().unwrap_or(&0));
    }

    /// By hand: CLIP = a file. Shows the pictures and the loudness of every half second, and the longest time without a new picture.
    #[test]
    #[ignore]
    fn describes_a_clip() {
        unsafe {
            _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_FULL).unwrap();
            let reader = MFCreateSourceReaderFromURL(&HSTRING::from(std::env::var("CLIP").unwrap()), None).unwrap();
            let (voice, plain) = (MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32, MFCreateMediaType().unwrap());
            plain.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).unwrap();
            plain.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM).unwrap();
            let heard = reader.SetCurrentMediaType(voice, None, &plain).is_ok();
            let video = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
            let drawn = MFCreateMediaType().unwrap();
            drawn.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).unwrap();
            drawn.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12).unwrap();
            reader.SetCurrentMediaType(video, None, &drawn).unwrap();
            let all = (reader.GetNativeMediaType(video, 0).unwrap().GetUINT64(&MF_MT_FRAME_SIZE).unwrap() >> 32) as usize * 400;
            let (mut pictures, mut loud, mut last, mut gap) = (vec![0; 700], vec![0i32; 700], 0, 0);
            // How bright it is, and how much it changed since half a second before
            let (mut bright, mut changed, mut before) = (vec![0; 700], vec![0; 700], vec![]);
            for stream in [video, voice] {
                if stream == voice && !heard { continue }
                loop {
                    let (mut flags, mut time, mut data) = (0, 0, None);
                    reader.ReadSample(stream, 0, None, Some(&mut flags), Some(&mut time), Some(&mut data)).unwrap();
                    if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 { break }
                    let (Some(data), at) = (data, (time * 2 / SECOND) as usize) else { continue };
                    if stream != voice {
                        pictures[at] += 1;
                        (gap, last) = (gap.max(time - last), time);
                        if pictures[at] > 1 { continue }
                        let (buffer, mut place) = (data.ConvertToContiguousBuffer().unwrap(), std::ptr::null_mut());
                        buffer.Lock(&mut place, None, None).unwrap();
                        let now = std::slice::from_raw_parts(place, all).to_vec();
                        buffer.Unlock().unwrap();
                        bright[at] = now.iter().map(|dot| *dot as usize).sum::<usize>() / all;
                        changed[at] = now.iter().zip(&before).map(|(a, b): (&u8, &u8)| a.abs_diff(*b) as usize).sum::<usize>() * 100 / all;
                        before = now;
                        continue
                    }
                    let (buffer, mut place, mut length) = (data.ConvertToContiguousBuffer().unwrap(), std::ptr::null_mut(), 0);
                    buffer.Lock(&mut place, None, Some(&mut length)).unwrap();
                    loud[at] = std::slice::from_raw_parts(place as *const i16, length as usize / 2).iter().map(|sample| (*sample as i32).abs()).max().unwrap_or(0).max(loud[at]);
                    buffer.Unlock().unwrap()
                }
            }
            let end = (last * 2 / SECOND) as usize + 1;
            println!("pictures {:?}\nbright {:?}\nchanged {:?}\nloudness {:?}\nlongest without a new one: {} ms", &pictures[..end], &bright[..end], &changed[..end], &loud[..end], gap / 10_000);
        }
    }

    /// Records made-up pictures on the real chip. A PC without one has nothing to check here.
    #[test]
    fn makes_real_clips() {
        let _alone = crate::sound::tests::alone();
        unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED); MFStartup(MF_VERSION, MFSTARTUP_FULL).unwrap() }
        let Ok(card) = crate::card::pick() else { return println!("no encoder here") };
        let folder = std::env::temp_dir().join(format!("clip-test-{}", std::process::id()));
        let mut tape = Tape::default();
        let record = |tape: &mut Tape, size: (u32, u32), fps: u32, from: i64, seconds: i64| {
            let mut picture = None;
            unsafe { card.device.CreateTexture2D(&D3D11_TEXTURE2D_DESC { Width: size.0, Height: size.1, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32, ..Default::default() }, None, Some(&mut picture)) }.unwrap();
            let picture = picture.unwrap();
            let out = shape(size, 1080);
            let (mut encoder, mut scaler) = (Encoder::new(&card, out.0, out.1, fps, rate(out, fps)).unwrap(), Scaler::new(&card, size, out, fps, true).unwrap());
            let rows: Vec<Vec<u32>> = (0..4).map(|i| (0..size.0 * size.1).map(|at| at.wrapping_mul(i + 3) >> 8 | 0xFF00_0000).collect()).collect();
            for i in 0..seconds * fps as i64 {
                unsafe { card.context.UpdateSubresource(&picture, 0, None, rows[i as usize % 4].as_ptr() as _, size.0 * 4, 0) }
                let target = encoder.wait(|format, piece| tape.add(format, piece)).unwrap();
                scaler.draw(&picture, 0, RECT { left: 0, top: 0, right: size.0 as i32, bottom: size.1 as i32 }, &target).unwrap();
                encoder.put(from + i * SECOND / fps as i64).unwrap();
            }
            encoder.finish(|format, piece| tape.add(format, piece)).unwrap();
        };
        let second = |from: i64| -> Vec<Packet> { (0..100).map(|i| (from + i * SECOND / 100, vec![((i % 7) * 900) as i16; 960].into(), 1.0)).collect() };
        let job = |tape: &Tape, from: i64, until: i64, limit: Option<Limit>| Job { folder: folder.clone(), game: "Test / game".into(), parts: tape.cut(from, until, limit.is_some()), from, until, sound: vec![("Game", second(8 * SECOND)), ("System", vec![])], limit };
        let mut other = None;

        record(&mut tape, (640, 480), 30, 5 * SECOND, 6);
        let saved = save(job(&tape, 7 * SECOND, 11 * SECOND, None), &mut other, card.luid).unwrap();
        assert!(!saved.again && other.is_none(), "the finished video is used as it is");
        let (size, count, long, sound) = look(&saved.file).unwrap();
        assert_eq!((size, count), ((640, 480), 120));
        assert!((long - 4.0).abs() < 0.1 && (sound - 4.0).abs() < 0.2, "{long} {sound}");

        record(&mut tape, (1920, 1080), 60, 11 * SECOND, 3);
        let saved = save(job(&tape, 8 * SECOND + SECOND / 2, 14 * SECOND, None), &mut other, card.luid).unwrap();
        assert!(saved.again, "one video can't have two sizes");
        let (size, count, long, _) = look(&saved.file).unwrap();
        assert_eq!(size, (1920, 1080));
        assert!((long - 5.5).abs() < 0.1 && (250..=262).contains(&count), "{long} {count}");

        let saved = save(job(&tape, 11 * SECOND, 14 * SECOND, Some(Limit { high: 720 })), &mut other, card.luid).unwrap();
        let (size, count, long, _) = look(&saved.file).unwrap();
        assert!(saved.again && saved.size < 3 * 1024 * 1024, "{}", saved.size);
        assert_eq!(size, (1280, 720));
        assert!((long - 3.0).abs() < 0.1 && (88..=91).contains(&count), "{long} {count}");
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 3, "nothing unfinished stays behind");

        // A game that is far too loud, as sound effects of Windows can make it, still sounds like itself: a clean tone stays one.
        let tone = |at: usize| (at as f64 * std::f64::consts::TAU / 48.0).sin();
        let loud: Vec<Packet> = (0..400).map(|i| (10 * SECOND + i * SECOND / 100, (0..960).map(|at| (tone(i as usize * 480 + at / 2) * 32_767.0) as i16).collect(), 1.75)).collect();
        let saved = save(Job { sound: vec![("Game", loud)], ..job(&tape, 11 * SECOND, 14 * SECOND, None) }, &mut other, card.luid).unwrap();
        let left: Vec<f64> = voice_of(&saved.file).chunks(2).skip(48_000).take(48_000).map(|two| two[0] as f64).collect();
        let (a, b) = left.iter().enumerate().fold((0.0, 0.0), |(a, b), (at, x)| (a + x * tone(at) / 24_000.0, b + x * tone(at + 12) / 24_000.0));
        let rest = left.iter().enumerate().map(|(at, x)| (x - a * tone(at) - b * tone(at + 12)).powi(2)).sum::<f64>() / left.iter().map(|x| x * x).sum::<f64>();
        println!("a loud tone: {:.0} high, {:.4} % of it is something else", a.hypot(b), rest * 100.0);
        assert!(a.hypot(b) > 27_000.0 && rest < 0.001, "{} {rest}", a.hypot(b));

        // The game and the microphone are there on their own too, and the first sound is both of them. One that is sent only has that.
        let high = |at: usize| (at as f64 * std::f64::consts::TAU / 30.0).sin();
        let loud = |by: f32, tone: &dyn Fn(usize) -> f64, size: f64| -> Vec<Packet> { (0..400).map(|i| (10 * SECOND + i * SECOND / 100, (0..960).map(|at| (tone(i as usize * 480 + at / 2) * size) as i16).collect(), by)).collect() };
        let both = || vec![("Microphone", loud(1.0, &high, 9_000.0)), ("Game", loud(1.5, &tone, 32_767.0)), ("System", vec![])];
        let saved = save(Job { sound: both(), ..job(&tape, 11 * SECOND, 14 * SECOND, None) }, &mut other, card.luid).unwrap();
        let found = sounds::list(&saved.file);
        assert_eq!(found.iter().map(|sound| sound.name.as_str()).collect::<Vec<_>>(), ["", "Game", "Microphone", ""]);
        assert!(found[0].louder == 1.0 && (found[1].louder - 1.5).abs() < 0.05 && found[2].louder == 1.0, "{found:?}");
        // How much of each tone is in it
        let parts = |all: &[i16]| { let left: Vec<f64> = all.chunks(2).skip(48_000).take(48_000).map(|two| two[0] as f64).collect(); [(&tone as &dyn Fn(usize) -> f64, 12.0), (&high, 7.5)].map(|(_, quarter)| { let (a, b) = left.iter().enumerate().fold((0.0, 0.0), |(a, b), (at, x)| { let turn = at as f64 * std::f64::consts::TAU / (quarter * 4.0); (a + x * turn.sin() / 24_000.0, b + x * turn.cos() / 24_000.0) }); a.hypot(b) }) };
        let streams: Vec<[f64; 2]> = unsafe {
            let reader = MFCreateSourceReaderFromURL(&HSTRING::from(saved.file.as_path()), None).unwrap();
            (0..5u32).filter(|i| reader.GetNativeMediaType(*i, 0).unwrap().GetGUID(&MF_MT_MAJOR_TYPE).unwrap() == MFMediaType_Audio).map(|i| { println!("stream {i}, chosen by itself: {:?}", reader.GetStreamSelection(i)); parts(&voice(&saved.file, i)) }).collect()
        };
        println!("tones in each sound: {streams:.0?}, in the one that is played: {:.0?}", parts(&voice_of(&saved.file)));
        // Windows counts from behind, and takes the first one it finds.
        let near = |got: [f64; 2], wanted: [f64; 2]| got.iter().zip(wanted).all(|(got, wanted)| (got - wanted).abs() < 400.0);
        assert_eq!(streams.len(), 4);
        assert!(near(streams[2], [32_000.0, 0.0]) && near(streams[1], [0.0, 9_000.0]), "{streams:?}");
        assert!(near(streams[0], streams[3]) && near(parts(&voice_of(&saved.file)), streams[3]) && streams[3][0] > 20_000.0 && streams[3][1] > 3_500.0, "{streams:?}");
        if let Ok(keep) = std::env::var("KEEP") { std::fs::copy(&saved.file, keep).unwrap(); }
        let saved = save(Job { sound: both(), ..job(&tape, 11 * SECOND, 14 * SECOND, Some(Limit { high: 720 })) }, &mut other, card.luid).unwrap();
        assert_eq!(sounds::list(&saved.file).len(), 1, "a clip that is sent has one sound");
        let saved = save(job(&tape, 11 * SECOND, 14 * SECOND, None), &mut other, card.luid).unwrap();
        assert_eq!(sounds::list(&saved.file), [sounds::Sound { name: "Game".into(), louder: 1.0 }]);

        // Every clip that is made again opens the chip, a decoder and an encoder, and all of that has to go again. AMD's driver keeps three handles of each encoder.
        let holds = crate::sound::tests::holds;
        let again = || { let mut other = None; save(job(&tape, 10 * SECOND, 12 * SECOND, None), &mut other, card.luid).unwrap(); };
        again();
        let first_time = holds();
        // Windows opens 16 more for one clip now and then, and they are gone with the next one. So the lowest of a few counts.
        let more: Vec<i32> = (1..=5).map(|i| { again(); holds() as i32 - first_time as i32 - 3 * i }).collect();
        println!("{first_time} handles, and {more:?} more than the driver keeps");
        assert!(*more[2..].iter().min().unwrap() <= 3, "{first_time} handles, then {more:?}");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
