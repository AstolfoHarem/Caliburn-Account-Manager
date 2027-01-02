//! Shows what the edited video will look and sound like, while it is still being edited. Cuts are smooth, because the next piece is got ready before it comes.
use super::board::{Board, HIGH, WIDE};
use super::mixer::{Block, Mixer, together};
use super::movie::{Film, Frame, Movie};
use super::plan::{Plan, place_of, placed};
use crate::card::Card;
use crate::encoder::Scaler;
use crate::say;
use crate::sound::{AHEAD, Loud, RATE};
use crate::tape::{SECOND, now};
use crate::trouble;
use serde_json::json;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, atomic::{AtomicBool, Ordering}};
use windows::Win32::{Foundation::*, Graphics::{Direct3D11::*, Dxgi::Common::*}, Media::Audio::*, System::{Com::*, Threading::*}};
use windows::core::*;

/// What the app wants to see. `turn` goes up whenever it has to begin somewhere else.
#[derive(Clone)]
pub struct Want { pub plan: Arc<Plan>, pub turn: u32, /// The last wish of the app, so that it knows which of the news are still about an older one
    pub wish: u64, pub play: bool, pub high: u32, pub volume: f32, /// Every file has to be let go
    pub rest: bool, pub over: bool }
/// Which moment it is. `since` = it has been going on from there since then.
#[derive(Clone, Copy, Default)]
struct Hand { at: i64, since: Option<i64> }
impl Hand { fn now(&self) -> i64 { self.at + self.since.map_or(0, |since| (now() - since).max(0)) } }

struct Bell(HANDLE);
unsafe impl Send for Bell {}
unsafe impl Sync for Bell {}
impl Bell { fn new() -> Result<Bell> { unsafe { CreateEventW(None, false, false, None) }.map(Bell) } fn ring(&self) { unsafe { _ = SetEvent(self.0) } } }
impl Drop for Bell { fn drop(&mut self) { unsafe { _ = CloseHandle(self.0) } } }

pub struct Shared { want: Mutex<Want>, hand: Mutex<Hand>, pub movies: Mutex<HashMap<PathBuf, Movie>>, bells: [Bell; 2], /// The threads that hold no file right now
    idle: [AtomicBool; 2] }
pub fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> { what.lock().unwrap_or_else(PoisonError::into_inner) }

impl Shared {
    pub fn new() -> Result<Arc<Shared>> {
        let want = Want { plan: Arc::default(), turn: 1, wish: 0, play: false, high: 480, volume: 1.0, rest: false, over: false };
        Ok(Arc::new(Shared { want: Mutex::new(want), hand: Mutex::default(), movies: Mutex::default(), bells: [Bell::new()?, Bell::new()?], idle: [AtomicBool::new(true), AtomicBool::new(true)] }))
    }
    pub fn change(&self, change: impl FnOnce(&mut Want, &mut i64)) {
        let mut want = lock(&self.want);
        let mut hand = lock(&self.hand);
        let (turn, play, mut at) = (want.turn, want.play, hand.now());
        change(&mut want, &mut at);
        if want.turn != turn || want.play != play { want.turn = want.turn.max(turn + 1); *hand = Hand { at: at.clamp(0, want.plan.long()), since: None } }
        drop((want, hand));
        for bell in &self.bells { bell.ring() }
    }
    pub fn plan(&self) -> Arc<Plan> { lock(&self.want).plan.clone() }
    fn want(&self) -> Want { lock(&self.want).clone() }
    /// Whether the time goes on. Only asked for like this, because nobody may hold the hand while something is told.
    fn goes(&self) -> bool { lock(&self.hand).since.is_some() }
    /// Nobody may open a file right now.
    pub fn rests(&self) -> bool { lock(&self.want).rest }
    pub fn over(&self) -> bool { lock(&self.want).over }
    fn turned(&self, turn: u32) -> bool { lock(&self.want).turn != turn }
    /// Waits until no file is open anymore.
    pub fn let_go(&self) -> bool { self.change(|want, _| (want.rest, want.play) = (true, false)); for _ in 0..500 { if self.idle.iter().all(|idle| idle.load(Ordering::Acquire)) { return true } std::thread::sleep(std::time::Duration::from_millis(10)) } false }
    fn tell(&self, turn: u32, play: bool) { let want = lock(&self.want); if want.turn == turn { let (time, wish) = (lock(&self.hand).now().min(want.plan.long()), want.wish); drop(want); say(json!({ "say": "now", "time": time as f64 / SECOND as f64, "play": play, "wish": wish })) } }
}

/// Starts both: one for the pictures, one for the sound.
pub fn start(chip: LUID, board: Board, shared: &Arc<Shared>) -> Vec<std::thread::JoinHandle<()>> {
    let (one, two) = (shared.clone(), shared.clone());
    let care = |work: &mut dyn FnMut() -> Result<()>, shared: &Shared| loop {
        // A broken file must not end it. It tries again when something else is wanted.
        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(&mut *work));
        match done { Ok(Ok(())) => return, Ok(Err(error)) => { say(json!({ "say": "stuck", "text": error.message() })); trouble(error) } Err(_) => {} }
        // It stands still then, and the app gets to know that.
        let mut plays = false;
        shared.change(|want, _| plays = std::mem::replace(&mut want.play, false));
        if plays { let turn = lock(&shared.want).turn; shared.tell(turn, false) }
        let turn = lock(&shared.want).turn;
        while !shared.turned(turn) && !lock(&shared.want).over { std::thread::sleep(std::time::Duration::from_millis(20)) }
    };
    vec![
        std::thread::spawn(move || { unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED) } let (mut board, mut first) = (board, true); care(&mut || { let card = Card::again(chip).inspect_err(|error| if first { say(json!({ "say": "none", "text": error.message() })) })?; first = false; pictures(&card, &mut board, &one) }, &one); one.idle[0].store(true, Ordering::Release) }),
        std::thread::spawn(move || {
            let mut task = 0;
            unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED); _ = AvSetMmThreadCharacteristicsW(w!("Audio"), &mut task) }
            care(&mut || sound(&two), &two);
            two.idle[1].store(true, Ordering::Release)
        }),
    ]
}

// Pictures

/// A clock that is exact to a part of a millisecond, unlike the usual waiting.
struct Timer(HANDLE);
impl Timer {
    fn new() -> Result<Timer> { unsafe { CreateWaitableTimerExW(None, PCWSTR::null(), CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0) }.or_else(|_| unsafe { CreateWaitableTimerExW(None, PCWSTR::null(), 0, TIMER_ALL_ACCESS.0) }).map(Timer) }
    /// Until the bell rings or this much time has passed.
    fn wait(&self, bell: &Bell, long: i64) { unsafe { if SetWaitableTimer(self.0, &-long.max(1000), 0, None, None, false).is_ok() { WaitForMultipleObjects(&[bell.0, self.0], false, 1000); } else { WaitForSingleObject(bell.0, 5); } } }
}
impl Drop for Timer { fn drop(&mut self) { unsafe { _ = CloseHandle(self.0) } } }

/// Where a picture is made, and where the processor can read it.
struct Easel { from: (u32, u32), to: (u32, u32), scaler: Scaler, picture: ID3D11Texture2D, copy: ID3D11Texture2D }
impl Easel {
    fn new(card: &Card, from: (u32, u32), to: (u32, u32)) -> Result<Easel> {
        let make = |usage: D3D11_USAGE, bind: u32, read: u32| {
            let mut picture = None;
            unsafe { card.device.CreateTexture2D(&D3D11_TEXTURE2D_DESC { Width: to.0, Height: to.1, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: usage, BindFlags: bind, CPUAccessFlags: read, MiscFlags: 0 }, None, Some(&mut picture)) }?;
            picture.ok_or_else(|| Error::from(E_FAIL))
        };
        Ok(Easel { from, to, scaler: Scaler::new(card, from, to, 60, false)?.for_screen(), picture: make(D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET.0 as u32, 0)?, copy: make(D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32)? })
    }
    /// Draws a picture and gives its dots, a line at a time.
    fn draw(&mut self, card: &Card, frame: &Frame, zoom: f64, at: (f64, f64), give: impl FnOnce(&dyn Fn(usize, &mut [u8]))) -> Result<()> {
        unsafe {
            let (part, place) = placed(self.from, self.to, zoom, at);
            self.scaler.place(part, place);
            self.scaler.put(&frame.picture, frame.slice, &self.picture)?;
            card.context.CopyResource(&self.copy, &self.picture);
            let mut there = D3D11_MAPPED_SUBRESOURCE::default();
            card.context.Map(&self.copy, 0, D3D11_MAP_READ, 0, Some(&mut there))?;
            give(&|i, line| {
                let from = std::slice::from_raw_parts((there.pData as *const u8).add(i * there.RowPitch as usize), line.len());
                // Nothing of it is see-through.
                for (to, from) in line.as_chunks_mut::<4>().0.iter_mut().zip(from.as_chunks::<4>().0) { *to = (u32::from_ne_bytes(*from) | 0xff00_0000).to_ne_bytes() }
            });
            card.context.Unmap(&self.copy, 0);
            Ok(())
        }
    }
}
/// How large it is shown: like the finished video, but only as large as it is seen. In a few steps, so that a window that grows doesn't make new ones all the time.
fn fitting(size: (u32, u32), high: u32) -> (u32, u32) {
    const STEPS: [u32; 8] = [240, 360, 480, 600, 720, 840, 960, 1080];
    let step = STEPS.into_iter().find(|step| *step as f32 >= high as f32 * 0.96).unwrap_or(HIGH);
    let by = (step as f64 / size.1.max(1) as f64).min(WIDE as f64 / size.0.max(1) as f64).min(1.0);
    (((size.0 as f64 * by).round() as u32).clamp(2, WIDE) & !1, ((size.1 as f64 * by).round() as u32).clamp(2, HIGH) & !1)
}

/// The clips that are open. There is one for now, one for what comes next, and one more.
struct Films { all: Vec<(Film, u64)>, turn: u64 }
impl Films {
    /// The one that is nearest to this moment. `not` = it is still needed somewhere else.
    fn get(&mut self, card: &Card, movie: &Movie, time: i64, not: Option<usize>) -> Result<usize> {
        self.turn += 1;
        let near = (0..self.all.len()).filter(|i| Some(*i) != not && self.all[*i].0.file == movie.file).min_by_key(|i| self.all[*i].0.away(time));
        let found = match near {
            Some(i) => i,
            None if self.all.len() < 3 => { self.all.push((Film::open(card, movie)?, 0)); self.all.len() - 1 }
            None => { let i = (0..self.all.len()).filter(|i| Some(*i) != not).min_by_key(|i| self.all[*i].1).unwrap_or(0); self.all[i].0 = Film::open(card, movie)?; i }
        };
        self.all[found].1 = self.turn;
        Ok(found)
    }
}

fn pictures(card: &Card, board: &mut Board, shared: &Shared) -> Result<()> {
    let timer = Timer::new()?;
    let (mut films, mut easel) = (Films { all: vec![], turn: 0 }, None::<Easel>);
    // What is on the screen: which picture of which clip, and how it was shown
    let mut shown: Option<(PathBuf, i64, (u32, u32), (f64, (f64, f64)))> = None;
    let mut ready = None;
    // When it was told last how far it is, which moment is waited for, and when the last picture came
    let (mut told, mut aim, mut last) = (0, (0, 0), (0, 0));
    loop {
        let want = shared.want();
        if want.over { return Ok(()) }
        shared.idle[0].store(want.rest, Ordering::Release);
        if want.play && !want.rest && want.plan.cuts.is_empty() { shared.change(|now, at| if now.turn == want.turn { now.play = false; *at = 0 }); shared.tell(want.turn + 1, false); continue }
        if want.rest || want.plan.cuts.is_empty() { films.all.clear(); easel = None; shown = None; if !want.rest { shared.idle[0].store(true, Ordering::Release) } unsafe { WaitForSingleObject(shared.bells[0].0, INFINITE); } continue }

        let (plan, long) = (&want.plan, want.plan.long());
        let time = lock(&shared.hand).now();
        if want.play && time >= long { shared.change(|now, at| if now.turn == want.turn { now.play = false; *at = long }); shared.tell(want.turn + 1, false); continue }
        let Some((i, inside)) = plan.find(time) else { continue };
        let cut = &plan.cuts[i];
        let Some(movie) = lock(&shared.movies).get(&cut.file).cloned() else { unsafe { WaitForSingleObject(shared.bells[0].0, 50); } continue };
        let one = films.get(card, &movie, inside, None)?;
        // The newest wish comes first. On the way to an older one it shows what it has.
        let frame = films.all[one].0.at(inside, &mut || shared.turned(want.turn))?;
        let size = fitting(plan.size, want.high);
        let look = (cut.zoom, cut.at);
        if let Some(frame) = frame && shown.as_ref().is_none_or(|shown| (&shown.0, shown.1, shown.2, shown.3) != (&cut.file, frame.time, size, look)) {
            if easel.as_ref().is_none_or(|easel| (easel.from, easel.to) != (movie.size, size)) { easel = Some(Easel::new(card, movie.size, size)?) }
            if let Some(easel) = &mut easel { easel.draw(card, &frame, look.0, look.1, |lines| board.show(size, lines))? }
            shown = Some((cut.file.clone(), frame.time, size, look));
            shared.tell(want.turn, want.play && shared.goes());
            last = (want.turn, if aim.0 == want.turn && time >= aim.1 { aim.1 } else { time });
            told = now()
        } else if want.play && now() - told > SECOND / 10 { told = now(); shared.tell(want.turn, shared.goes()) }
        if shared.turned(want.turn) { continue }
        if !want.play { unsafe { WaitForSingleObject(shared.bells[0].0, INFINITE); } continue }

        // The next piece is got ready in time.
        let starts = plan.starts();
        let time = lock(&shared.hand).now();
        let next = plan.cuts.get(i + 1).filter(|next| starts[i + 1] - time < SECOND * 5 / 4 && ready != Some((want.turn, i)) && !cut.goes_on(next));
        let movie = next.and_then(|next| lock(&shared.movies).get(&next.file).cloned());
        if let (Some(next), Some(movie)) = (next, movie) {
            ready = Some((want.turn, i));
            let two = films.get(card, &movie, next.from, Some(one)).and_then(|two| if two == one { Ok(two) } else { films.all[two].0.at(next.from, &mut || false).map(|_| two) });
            if let Err(error) = two { trouble(error) }
            continue
        }
        let due = films.all[one].0.due().map_or(i64::MAX, |due| starts[i] + ((due - cut.from) as f64 / cut.speed) as i64).min(starts[i + 1]);
        // More than a screen shows is left out, for pieces that are faster.
        let due = if last.0 == want.turn { due.max((last.1 + SECOND / 61).min(starts[i + 1])) } else { due };
        aim = (want.turn, due);
        // Until the sound has begun there is nothing to wait for.
        let long = if shared.goes() { (due - lock(&shared.hand).now()).min(SECOND / 10) } else { SECOND / 250 };
        timer.wait(&shared.bells[0], long)
    }
}

// Sound

struct Speaker { client: IAudioClient, out: IAudioRenderClient, clock: IAudioClock, per: u64, size: u32 }
impl Speaker {
    fn open(bell: &Bell) -> Result<Speaker> {
        unsafe {
            let list: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let client: IAudioClient = list.GetDefaultAudioEndpoint(eRender, eMultimedia)?.Activate(CLSCTX_ALL, None)?;
            // Windows runs the sound effects of some headphones over everything that plays. They are already in a clip, and this kind of sound is left as it is.
            if let Ok(client) = client.cast::<IAudioClient2>() { _ = client.SetClientProperties(&AudioClientProperties { cbSize: size_of::<AudioClientProperties>() as u32, bIsOffload: false.into(), eCategory: AudioCategory_SoundEffects, Options: AUDCLNT_STREAMOPTIONS_NONE }) }
            let format = WAVEFORMATEX { wFormatTag: 3, nChannels: 2, nSamplesPerSec: RATE as u32, wBitsPerSample: 32, nBlockAlign: 8, nAvgBytesPerSec: RATE as u32 * 8, cbSize: 0 };
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, SECOND / 12, 0, &format, None)?;
            client.SetEventHandle(bell.0)?;
            let clock: IAudioClock = client.GetService()?;
            Ok(Speaker { size: client.GetBufferSize()?, out: client.GetService()?, per: clock.GetFrequency()?.max(1), clock, client })
        }
    }
}

/// What comes next, from the mixer to the speaker.
pub(super) struct Line { mixer: Mixer, blocks: VecDeque<(Block, usize)>, mixed: Vec<i32>, loud: Loud, over: bool }
impl Line {
    pub(super) fn new(plan: &Plan, movies: &HashMap<PathBuf, Movie>, at: i64) -> Line { Line { mixer: Mixer::new(plan, movies, at), blocks: VecDeque::new(), mixed: vec![], loud: Loud::default(), over: false } }
    fn waiting(&self) -> usize { self.blocks.iter().map(|(block, used)| block.count - used).sum() }
    /// Gets a little more ready.
    fn more(&mut self) -> Result<()> { if !self.over { match self.mixer.next(RATE / 50)? { Some(block) => self.blocks.push_back((block, 0)), None => self.over = true } } Ok(()) }
    /// The next samples with the volumes of this moment.
    pub(super) fn take(&mut self, plan: &Plan, out: &mut [f32], volume: f32) -> Result<()> {
        while self.mixed.len() < out.len() + AHEAD * 2 {
            if self.blocks.is_empty() { self.more()? }
            let Some((block, _)) = self.blocks.pop_front() else { self.mixed.resize(out.len() + AHEAD * 2, 0); break };
            let mut all = vec![0.0; block.count * 2];
            together(&block, plan, &mut all);
            self.mixed.extend(all.iter().map(|sample| (sample * 32_768.0).clamp(-1e9, 1e9) as i32))
        }
        let after = self.mixed[out.len()..out.len() + AHEAD * 2].to_vec();
        self.loud.soften(&mut self.mixed[..out.len() + AHEAD * 2]);
        self.mixed[out.len()..out.len() + AHEAD * 2].copy_from_slice(&after);
        for (out, sample) in out.iter_mut().zip(&self.mixed) { *out = *sample as f32 / 32_768.0 * volume }
        self.mixed.drain(..out.len());
        Ok(())
    }
}

fn sound(shared: &Shared) -> Result<()> {
    let (mut speaker, mut line, mut turn, mut start) = (None::<Speaker>, None::<Line>, 0, 0);
    // This one has no speaker, or it was pulled out. Then the pictures go on without.
    let mut deaf = false;
    loop {
        let want = shared.want();
        if want.over { return Ok(()) }
        shared.idle[1].store(!want.play, Ordering::Release);
        if want.turn != turn {
            turn = want.turn;
            if let Some(speaker) = &speaker { unsafe { _ = speaker.client.Stop(); _ = speaker.client.Reset() } }
            line = None;
            deaf = false;
            if want.play {
                let at = lock(&shared.hand).at;
                start = at;
                let movies = lock(&shared.movies).clone();
                let mut new = Line::new(&want.plan, &movies, place_of(at));
                for _ in 0..10 { new.more()? }
                if speaker.is_none() { speaker = Speaker::open(&shared.bells[1]).inspect_err(|error| trouble(error)).ok() }
                line = Some(new);
                if let (Some(speaker), Some(line)) = (&speaker, &mut line) && fill(speaker, line, &want).is_ok() && unsafe { speaker.client.Start() }.is_ok() { } else { speaker = None; deaf = true }
                if shared.turned(turn) { continue }
                lock(&shared.hand).since = Some(now());
                shared.bells[0].ring()
            }
        }
        let (true, Some(own)) = (want.play, &mut line) else { unsafe { WaitForSingleObject(shared.bells[1].0, INFINITE); } continue };
        if deaf { unsafe { WaitForSingleObject(shared.bells[1].0, 200); } continue }
        let Some(speaking) = &speaker else { deaf = true; continue };
        let done = fill(speaking, own, &want).and_then(|_| unsafe {
            // The pictures follow what is really heard.
            let (mut place, mut when) = (0, 0);
            speaking.clock.GetPosition(&mut place, Some(&mut when))?;
            if place > 0 {
                let heard = Hand { at: start + (place as i128 * SECOND as i128 / speaking.per as i128) as i64, since: Some(when as i64) };
                let wants = lock(&shared.want);
                let mut hand = lock(&shared.hand);
                if wants.turn == turn && (hand.now() - heard.now()).abs() > SECOND / 125 { *hand = heard }
            }
            Ok(())
        });
        if done.is_err() { speaker = None; deaf = true; continue }
        if own.waiting() < RATE * 2 / 5 { own.more()?; if own.waiting() < RATE / 5 && !own.over { continue } }
        unsafe { WaitForSingleObject(shared.bells[1].0, 100); }
    }
}
fn fill(speaker: &Speaker, line: &mut Line, want: &Want) -> Result<()> {
    unsafe {
        let room = speaker.size - speaker.client.GetCurrentPadding()?;
        if room == 0 { return Ok(()) }
        let place = speaker.out.GetBuffer(room)?;
        let out = std::slice::from_raw_parts_mut(place as *mut f32, room as usize * 2);
        let done = line.take(&want.plan, out, want.volume);
        if done.is_err() { out.fill(0.0) }
        speaker.out.ReleaseBuffer(room, 0)?;
        done
    }
}

// Small pictures for the line below

/// A few small pictures of a clip. It stops when `stop` says so, and then it isn't done.
pub fn strip(card: &Card, movie: &Movie, stop: &AtomicBool) -> Result<bool> {
    const SMALL: u32 = 72;
    let size = (((movie.size.0 * SMALL / movie.size.1.max(1)).clamp(32, 256)) & !1, SMALL);
    let count = (movie.long / SECOND).clamp(8, 48);
    let (mut film, mut easel) = (Film::open(card, movie)?, Easel::new(card, movie.size, size)?);
    for i in 0..count {
        if stop.load(Ordering::Acquire) { return Ok(false) }
        let Some(frame) = film.near(movie.long * (2 * i + 1) / (2 * count))? else { continue };
        let mut dots = vec![0; (size.0 * size.1 * 4) as usize];
        easel.draw(card, &frame, 1.0, (0.5, 0.5), |lines| for (i, line) in dots.chunks_exact_mut(size.0 as usize * 4).enumerate() { lines(i, line) })?;
        say(json!({ "say": "small", "file": movie.file, "i": i, "of": count, "wide": size.0, "high": size.1, "dots": letters(&dots) }))
    }
    Ok(true)
}
/// Bytes as text (base64)
fn letters(data: &[u8]) -> String {
    const ALL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for three in data.chunks(3) {
        let all = (three[0] as u32) << 16 | (*three.get(1).unwrap_or(&0) as u32) << 8 | *three.get(2).unwrap_or(&0) as u32;
        for i in 0..4 { out.push(if i <= three.len() { ALL[(all >> (18 - i * 6)) as usize & 63] as char } else { '=' }) }
    }
    out
}
pub fn name(file: &Path) -> String { file.to_string_lossy().into() }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn writes_bytes_as_text() { for (data, text) in [(&b""[..], ""), (b"f", "Zg=="), (b"fo", "Zm8="), (b"foo", "Zm9v"), (b"foobar", "Zm9vYmFy")] { assert_eq!(letters(data), text) } }
    #[test]
    fn sizes_of_the_preview() {
        assert_eq!(fitting((1920, 1080), 500), (852, 480));
        assert_eq!(fitting((720, 1280), 700), (404, 720));
        assert_eq!(fitting((640, 480), 1000), (640, 480), "never larger than the video");
        assert_eq!(fitting((3440, 1440), 2000).0, 1920);
    }
}
