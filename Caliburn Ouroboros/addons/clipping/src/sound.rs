//! What can be heard: one program, everything but one program, or the microphone. Windows mixes it, nothing is taken from the programs themselves.
use crate::tape::{SECOND, now};
use std::collections::VecDeque;
use std::mem::ManuallyDrop;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, atomic::{AtomicBool, Ordering}};
use std::time::Duration;
use windows::Win32::{Foundation::*, Media::Audio::*, System::{Com::{StructuredStorage::*, *}, Threading::*, Variant::*}};
use windows::core::*;

pub const RATE: usize = 48_000;
/// Windows keeps this much of a microphone until it is fetched. Of a game it only ever keeps three packets of 10 ms, whatever it is asked for.
const BUFFER: i64 = SECOND;
/// Only numbers with a point can be larger than what is loudest.
const FLOAT: u16 = 3;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum What { Game(u32), AllBut(u32), Microphone }
impl What {
    /// How it is called inside of a clip.
    pub fn name(self) -> &'static str { match self { What::Game(_) => NAMES[0], What::AllBut(_) => NAMES[1], What::Microphone => NAMES[2] } }
}
pub const NAMES: [&str; 3] = ["Game", "System", "Microphone"];

/// Left and right, one after the other. Sound effects of Windows can make a game louder than a sample can hold, so the last number says how much louder it really is.
pub type Packet = (i64, Arc<[i16]>, f32);

/// What was heard so far. The thread that listens adds to it.
#[derive(Default)]
struct Ear { heard: VecDeque<Packet>, next: i64, problem: Option<String>, /// When it was listened to
    spans: VecDeque<(i64, i64)> }

/// Something that is listened to, on a thread of its own: a packet that isn't fetched within 30 ms is lost.
pub struct Sound { pub what: What, ear: Arc<Mutex<Ear>>, /// Tells the thread that it is over. Nothing while nobody listens.
    over: Option<Arc<AtomicBool>> }

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Ready(Arc<AtomicBool>);
impl IActivateAudioInterfaceCompletionHandler_Impl for Ready_Impl { fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> Result<()> { self.0.store(true, Ordering::Release); Ok(()) } }

fn device(kind: GUID) -> HSTRING { HSTRING::from(format!("{{{kind:?}}}")) }

fn open(what: What) -> Result<(Arc<AtomicBool>, IActivateAudioInterfaceAsyncOperation)> {
    unsafe {
        let done = Arc::new(AtomicBool::new(false));
        let handler: IActivateAudioInterfaceCompletionHandler = Ready(done.clone()).into();
        let (process, mode) = match what {
            What::Game(process) => (process, PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE),
            What::AllBut(process) => (process, PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE),
            // This name stands for the microphone that is chosen in Windows, also when it gets another one.
            What::Microphone => return Ok((done, ActivateAudioInterfaceAsync(&device(DEVINTERFACE_AUDIO_CAPTURE), &IAudioClient::IID, None, &handler)?)),
        };
        let mut about = AUDIOCLIENT_ACTIVATION_PARAMS { ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK, ..Default::default() };
        about.Anonymous.ProcessLoopbackParams = AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS { TargetProcessId: process, ProcessLoopbackMode: mode };
        // It only points to `about`, so it must not be freed.
        let mut value = ManuallyDrop::new(PROPVARIANT::default());
        { let inner = &mut *value.Anonymous.Anonymous; inner.vt = VT_BLOB; inner.Anonymous.blob = BLOB { cbSize: size_of_val(&about) as u32, pBlobData: &mut about as *mut _ as *mut u8 }; }
        Ok((done, ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID, Some(&*value), &handler)?))
    }
}

/// Waits until Windows has opened it, which may take a while when it asks for permission.
fn opened(what: What, over: &AtomicBool) -> Result<IAudioClient> {
    let (done, operation) = open(what)?;
    for _ in 0..1000 {
        if done.load(Ordering::Acquire) {
            let (mut code, mut found) = (HRESULT(0), None);
            unsafe { operation.GetActivateResult(&mut code, &mut found)? }
            code.ok()?;
            return found.ok_or(E_FAIL)?.cast();
        }
        if over.load(Ordering::Acquire) { break }
        std::thread::sleep(Duration::from_millis(10))
    }
    Err(E_ABORT.into())
}

/// Windows rings it for every packet.
struct Bell(HANDLE);
impl Drop for Bell { fn drop(&mut self) { _ = unsafe { CloseHandle(self.0) } } }

/// Listens until it is over or something goes wrong.
fn attend(what: What, ear: &Mutex<Ear>, over: &AtomicBool) -> Result<()> {
    let client = opened(what, over)?;
    unsafe {
        let bell = Bell(CreateEventW(None, false, false, None)?);
        let format = WAVEFORMATEX { wFormatTag: FLOAT, nChannels: 2, nSamplesPerSec: RATE as u32, wBitsPerSample: 32, nBlockAlign: 8, nAvgBytesPerSec: RATE as u32 * 8, cbSize: 0 };
        let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY | if what == What::Microphone { 0 } else { AUDCLNT_STREAMFLAGS_LOOPBACK };
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, BUFFER, 0, &format, None)?;
        client.SetEventHandle(bell.0)?;
        let packets: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        let start = now();
        { let mut ear = lock(ear); if over.load(Ordering::Acquire) { return client.Stop() } ear.problem = None; ear.spans.push_back((start, start)) }
        let done = loop {
            WaitForSingleObject(bell.0, 100);
            let fetched = fetch(&packets, what, ear, over);
            if fetched.is_err() || over.load(Ordering::Acquire) { break fetched }
        };
        _ = client.Stop();
        done
    }
}

fn fetch(packets: &IAudioCaptureClient, what: What, ear: &Mutex<Ear>, over: &AtomicBool) -> Result<()> {
    unsafe {
        while packets.GetNextPacketSize()? > 0 {
            let (mut data, mut count, mut flags, mut when) = (std::ptr::null_mut(), 0, 0, 0u64);
            packets.GetBuffer(&mut data, &mut count, &mut flags, None, Some(&mut when))?;
            let quiet = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
            let samples = if quiet || data.is_null() { None } else { pack(std::slice::from_raw_parts(data as *const f32, count as usize * 2)) };
            packets.ReleaseBuffer(count)?;
            let mut ear = lock(ear);
            // Somebody else may listen already.
            if over.load(Ordering::Acquire) { return Ok(()) }
            ear.add(when as i64, count, samples, what);
        }
        let mut ear = lock(ear);
        if !over.load(Ordering::Acquire) && let Some(span) = ear.spans.back_mut() { span.1 = now() }
        Ok(())
    }
}

/// Takes half the room. Nothing when it is silent.
fn pack(samples: &[f32]) -> Option<(Arc<[i16]>, f32)> {
    let by = samples.iter().fold(1.0f32, |most, sample| most.max(sample.abs())).min(64.0);
    let small: Arc<[i16]> = samples.iter().map(|sample| (sample / by * 32_768.0).round() as i16).collect();
    small.iter().any(|sample| *sample != 0).then_some((small, by))
}

fn lock(ear: &Mutex<Ear>) -> MutexGuard<'_, Ear> { ear.lock().unwrap_or_else(PoisonError::into_inner) }

impl Ear {
    /// The times of a microphone jump around a little, and that would be heard as clicks. Those of a game are exact, and a packet that is missing there is 10 ms long.
    fn add(&mut self, when: i64, count: u32, samples: Option<(Arc<[i16]>, f32)>, what: What) {
        let jitter = if what == What::Microphone { SECOND / 20 } else { SECOND * 9 / 1000 };
        let time = if (when - self.next).abs() < jitter { self.next } else { when };
        self.next = time + count as i64 * SECOND / RATE as i64;
        if let Some((samples, by)) = samples { self.heard.push_back((time, samples, by)) }
    }
}

impl Sound {
    pub fn new(what: What) -> Sound { Sound { what, ear: Arc::default(), over: None } }

    /// Listens from now on, and forgets what is older than `keep`.
    pub fn listen(&mut self, keep: i64) {
        if self.over.is_none() {
            let (what, ear, over) = (self.what, self.ear.clone(), Arc::new(AtomicBool::new(false)));
            self.over = Some(over.clone());
            std::thread::spawn(move || {
                let mut task = 0;
                // Before everything else, also when a game uses the whole processor
                let first = unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED); AvSetMmThreadCharacteristicsW(w!("Audio"), &mut task) };
                while !over.load(Ordering::Acquire) {
                    let Err(error) = attend(what, &ear, &over) else { break };
                    if !over.load(Ordering::Acquire) { lock(&ear).problem = Some(error.message()) }
                    // No microphone, or a device that was pulled out: another try every few seconds
                    for _ in 0..30 { if !over.load(Ordering::Acquire) { std::thread::sleep(Duration::from_millis(100)) } }
                }
                unsafe { if let Ok(first) = first { _ = AvRevertMmThreadCharacteristics(first) } CoUninitialize() }
            });
        }
        let (mut ear, time) = (lock(&self.ear), now());
        while ear.heard.front().is_some_and(|packet| packet.0 < time - keep) { ear.heard.pop_front(); }
        while ear.spans.len() > 1 && ear.spans[0].1 < time - keep { ear.spans.pop_front(); }
    }

    /// Nobody needs it right now. What was heard stays.
    pub fn rest(&mut self) { if let Some(over) = self.over.take() { let _ear = lock(&self.ear); over.store(true, Ordering::Release) } }

    /// Why nothing can be heard
    pub fn problem(&self) -> Option<String> { lock(&self.ear).problem.clone() }
    /// When it was listened to
    pub fn spans(&self) -> Vec<(i64, i64)> { lock(&self.ear).spans.iter().copied().collect() }
    pub fn part(&self, from: i64, until: i64) -> Vec<Packet> { lock(&self.ear).heard.iter().filter(|packet| packet.0 > from - SECOND && packet.0 < until).cloned().collect() }
}
impl Drop for Sound { fn drop(&mut self) { self.rest() } }

/// Adds everything that is heard from `start` on to `out`.
pub fn mix(packets: &[Packet], start: i64, out: &mut [i32]) {
    // To the nearest sample, so that a packet that goes on in the next second isn't off by one there
    let place = |time: i64| ((time - start) as i128 * RATE as i128 + SECOND as i128 / 2).div_euclid(SECOND as i128) as i64 * 2;
    let first = packets.partition_point(|packet| packet.0 < start - SECOND);
    for (time, samples, by) in &packets[first..] {
        let at = place(*time);
        if at >= out.len() as i64 { break }
        for (i, sample) in samples.iter().enumerate().skip((-at).max(0) as usize) { let Some(out) = out.get_mut((at + i as i64) as usize) else { break }; *out += if *by == 1.0 { *sample as i32 } else { (*sample as f32 * by).round() as i32 } }
    }
}

/// Loud parts are looked at in steps of 5 ms.
pub const AHEAD: usize = RATE / 200;
/// Nothing gets louder than this, 1 dB below the most that fits, because a compressed sound comes back a little louder here and there.
const MOST: f32 = 29_200.0;

/// How much the whole clip is turned down, so that all but its loudest moments fit. Evenly, so that it sounds the same otherwise. `steps` are the loudest samples of every 5 ms.
pub fn even(mut steps: Vec<u32>) -> f32 {
    if steps.is_empty() { return 1.0 }
    let most = steps.len() - 1 - steps.len() / 200;
    let usual = *steps.select_nth_unstable(most).1;
    (MOST / usual.max(1) as f32).clamp(0.5, 1.0)
}

/// Turns down what would still be too loud. Cutting it off instead would crackle, and hurrying back up would be heard in everything else that plays.
pub struct Loud { now: f32 }
impl Default for Loud { fn default() -> Loud { Loud { now: 1.0 } } }
impl Loud {
    /// The last `AHEAD` samples are only looked at, they come again next time.
    pub fn soften(&mut self, out: &mut [i32]) {
        let fits = |step: &[i32]| (MOST / step.iter().map(|sample| sample.unsigned_abs()).max().unwrap_or(0).max(1) as f32).min(1.0);
        let size = AHEAD * 2;
        for at in (0..out.len().saturating_sub(size)).step_by(size) {
            let (step, next) = out[at..].split_at_mut(size);
            let here = fits(step);
            // Down before the loud part begins, and slowly up again after it
            let (from, to) = (self.now.min(here), here.min(fits(&next[..next.len().min(size)])).min(self.now + 0.006));
            self.now = to;
            if from < 1.0 || to < 1.0 { for (i, two) in step.chunks_mut(2).enumerate() { let by = from + (to - from) * i as f32 / AHEAD as f32; for sample in two { *sample = (*sample as f32 * by).round() as i32 } } }
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// The handles of the whole program are counted in some tests, so those that open something take turns.
    pub fn alone() -> MutexGuard<'static, ()> { static ALONE: Mutex<()> = Mutex::new(()); ALONE.lock().unwrap_or_else(PoisonError::into_inner) }
    pub fn holds() -> u32 { let mut count = 0; unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut count).unwrap() } count }

    /// Turned on and off again and again: every thread ends, and nothing stays open.
    #[test]
    fn leaves_nothing_behind() {
        let _alone = alone();
        unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED) }
        let what = What::Game(std::process::id());
        let mut ears = vec![];
        let mut turn = |wait: u64| { let mut sound = Sound::new(what); sound.listen(SECOND); std::thread::sleep(Duration::from_millis(wait)); sound.rest(); sound.listen(SECOND); std::thread::sleep(Duration::from_millis(wait)); ears.push(Arc::downgrade(&sound.ear)) };
        for _ in 0..3 { turn(150) }
        std::thread::sleep(Duration::from_millis(800));
        let before = holds();
        for i in 0..12 { turn([0, 5, 30, 120][i % 4]) }
        for _ in 0..30 { if ears.iter().all(|ear| ear.strong_count() == 0) { break } std::thread::sleep(Duration::from_millis(100)) }
        assert!(ears.iter().all(|ear| ear.strong_count() == 0), "a thread still listens");
        std::thread::sleep(Duration::from_millis(800));
        println!("{before} handles, {} after 24 more times", holds());
        assert!(holds() <= before + 8, "{before} handles, then {}", holds());
    }

    #[test]
    fn mixes_by_time() {
        let packets = [(0, [1i16, 2, 3, 4].into(), 1.0), (SECOND, [10; 8].into(), 1.0)];
        let mut out = [0; 8];
        mix(&packets, 0, &mut out);
        assert_eq!(out, [1, 2, 3, 4, 0, 0, 0, 0]);
        let mut out = [5; 4];
        mix(&packets, SECOND + SECOND / RATE as i64 * 2 + 10, &mut out);
        assert_eq!(out, [15, 15, 15, 15], "it starts in the middle of a packet");
        mix(&packets, SECOND - SECOND / RATE as i64 - 5, &mut out);
        assert_eq!(out, [15, 15, 25, 25]);
        for off in [0, 50, 103, 105, 160, 207] {
            let count_up: Vec<Packet> = (0..203).map(|i| (off + i * SECOND / 100, (0..960).map(|sample| ((i * 480 + sample / 2) % 30_000) as i16).collect(), 1.0)).collect();
            let (mut first, mut second) = (vec![0; RATE * 2], vec![0; RATE * 2]);
            mix(&count_up, SECOND / 200, &mut first);
            mix(&count_up, SECOND / 200 + SECOND, &mut second);
            assert!([first, second].concat().chunks(2).enumerate().all(|(i, two)| two[0] == (i as i32 + 240 - (off > 104) as i32) % 30_000), "nothing is repeated or left out at a full second");
        }
    }

    /// Windows can hand over more than a sample can hold, and nothing of it may be cut off.
    #[test]
    fn keeps_what_is_too_loud() {
        assert!(pack(&[0.0, 0.000_001]).is_none(), "silence takes no room");
        let (small, by) = pack(&[0.25, -3.0 / 32_768.0, 1.0 / 32_768.0, 0.0]).unwrap();
        assert_eq!((&small[..], by), (&[8192i16, -3, 1, 0][..], 1.0), "what fits stays exactly as it is");
        let wave: Vec<f32> = (0..960).map(|i| (i as f32 * 0.0576).sin() * 1.75).collect();
        let (small, by) = pack(&wave).unwrap();
        let mut out = vec![0; 960];
        mix(&[(0, small, by)], 0, &mut out);
        assert!(out.iter().zip(&wave).all(|(got, real)| (*got as f32 - real * 32_768.0).abs() < 3.0), "a loud one comes back whole");
        assert!(pack(&[f32::NAN, 0.5]).is_some_and(|(small, by)| small[..] == [0, 16_384] && by == 1.0));

        assert_eq!(even(vec![]), 1.0);
        assert_eq!(even(vec![20_000; 1000]), 1.0, "what fits is not turned down");
        assert_eq!(even([vec![20_000; 1000], vec![60_000; 3]].concat()), 1.0, "one bang doesn't turn down the whole clip");
        assert!((even([vec![9_000; 900], vec![40_000; 100]].concat()) - MOST / 40_000.0).abs() < 0.001);
        assert_eq!(even(vec![500_000; 1000]), 0.5, "at most to the half");
    }

    #[test]
    fn loud_parts_are_turned_down_softly() {
        let tone = |loud: f32, from: usize, count: usize| (from..from + count).flat_map(move |i| [(loud * (i as f32 * 0.0576).sin()) as i32; 2]).collect::<Vec<i32>>();
        // Quiet, then two loud things at once, then quiet again, in two halves like in a clip
        let all = [tone(9_000.0, 0, RATE / 2), tone(60_000.0, RATE / 2, RATE / 4), tone(9_000.0, RATE * 3 / 4, RATE * 5 / 4 + AHEAD)].concat();
        let (mut loud, mut out) = (Loud::default(), vec![]);
        for from in [0, RATE] { let mut part = all[from * 2..(from + RATE + AHEAD) * 2].to_vec(); loud.soften(&mut part); out.extend_from_slice(&part[..RATE * 2]) }
        assert!(out.iter().all(|sample| sample.unsigned_abs() <= MOST as u32), "nothing is too loud");
        let quiet = RATE - AHEAD * 2;
        assert_eq!(out[..quiet], all[..quiet], "what comes before stays as it is");
        assert_eq!(out[RATE * 3..], all[RATE * 3..RATE * 4], "what comes after too");
        // How much it is turned down never jumps
        let by: Vec<f32> = (0..RATE).filter(|i| all[i * 2].abs() > 4_000).map(|i| out[i * 2] as f32 / all[i * 2] as f32).collect();
        assert!(by.windows(2).all(|two| (two[0] - two[1]).abs() < 0.12), "{}", by.windows(2).map(|two| (two[0] - two[1]).abs()).fold(0.0, f32::max));
        assert!(out[RATE * 5 / 4..RATE * 5 / 4 + 2000].iter().max().unwrap() > &28_500, "and it stays as loud as it can");
        // A clip that ends in the middle of a step
        let mut end = tone(50_000.0, 0, 700 + AHEAD);
        Loud::default().soften(&mut end);
        assert!(end[..1400].iter().all(|sample| sample.unsigned_abs() <= MOST as u32 + 1));
    }

    /// Plays a tone that is much too quiet to be heard, for as long as it is told to.
    fn plays(stop: Arc<AtomicBool>) {
        unsafe {
            _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let list: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
            let client: IAudioClient = list.GetDefaultAudioEndpoint(eRender, eConsole).unwrap().Activate(CLSCTX_ALL, None).unwrap();
            let format = WAVEFORMATEX { wFormatTag: WAVE_FORMAT_PCM as u16, nChannels: 2, nSamplesPerSec: RATE as u32, wBitsPerSample: 16, nBlockAlign: 4, nAvgBytesPerSec: RATE as u32 * 4, cbSize: 0 };
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, SECOND / 2, 0, &format, None).unwrap();
            let (size, out): (u32, IAudioRenderClient) = (client.GetBufferSize().unwrap(), client.GetService().unwrap());
            client.Start().unwrap();
            let mut at = 0u64;
            while !stop.load(Ordering::Relaxed) {
                let room = size - client.GetCurrentPadding().unwrap();
                if room > 0 {
                    let place = std::slice::from_raw_parts_mut(out.GetBuffer(room).unwrap() as *mut i16, room as usize * 2);
                    for two in place.chunks_mut(2) { let tone = ((at as f64 * 440.0 * std::f64::consts::TAU / RATE as f64).sin() * 8.0) as i16; two.fill(if tone == 0 { 1 } else { tone }); at += 1 }
                    out.ReleaseBuffer(room, 0).unwrap();
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            _ = client.Stop();
        }
    }

    /// A tone that never stops has to arrive without a hole, also while every part of the processor is busy.
    #[test]
    fn loses_nothing() {
        let _alone = alone();
        unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED) }
        let stop = Arc::new(AtomicBool::new(false));
        let player = { let stop = stop.clone(); std::thread::spawn(move || plays(stop)) };
        std::thread::sleep(Duration::from_millis(500));
        let mut sound = Sound::new(What::Game(std::process::id()));
        let busy: Vec<_> = (0..std::thread::available_parallelism().unwrap().get()).map(|_| { let stop = stop.clone(); std::thread::spawn(move || { let mut x = 0u64; while !stop.load(Ordering::Relaxed) { x = std::hint::black_box(x.wrapping_mul(31).wrapping_add(7)) } }) }).collect();
        // By hand: LONG = seconds
        let long: u64 = std::env::var("LONG").map_or(4, |long| long.parse().unwrap());
        for _ in 0..long * 10 { sound.listen(400 * SECOND); std::thread::sleep(Duration::from_millis(100)) }
        stop.store(true, Ordering::Relaxed);
        player.join().unwrap();
        for one in busy { one.join().unwrap() }
        let heard = sound.part(0, i64::MAX);
        if heard.is_empty() { return println!("this PC plays nothing") }
        let lasted = (heard[heard.len() - 1].0 - heard[0].0) as f64 / SECOND as f64;
        let holes: Vec<f64> = heard.windows(2).map(|two| (two[1].0 - two[0].0) as f64 / 1e4 - two[0].1.len() as f64 / 96.0).filter(|hole| hole.abs() > 0.05).collect();
        println!("{lasted:.2} s in {} packets, holes: {holes:?}", heard.len());
        assert!(lasted > long as f64 - 1.5 && holes.is_empty(), "{lasted} s, {} holes: {holes:?}", holes.len());
    }

    #[test]
    fn puts_packets_in_order() {
        let ten = SECOND / 100;
        let add = |ear: &mut Ear, when: i64, what| ear.add(when, 480, Some(([1; 960].into(), 1.0)), what);
        let (mut game, mut voice) = (Ear::default(), Ear::default());
        for when in [1000 * ten, 1001 * ten, 1003 * ten] { add(&mut game, when, What::Game(1)) }
        assert_eq!(game.heard.iter().map(|packet| packet.0 / ten).collect::<Vec<_>>(), [1000, 1001, 1003], "a lost packet leaves its place empty");
        for (i, off) in [0, 7000, -9000, 20_000].into_iter().enumerate() { add(&mut voice, (1000 + i as i64) * ten + off, What::Microphone) }
        assert_eq!(voice.heard.iter().map(|packet| packet.0).collect::<Vec<_>>(), [1000 * ten, 1001 * ten, 1002 * ten, 1003 * ten], "times that jump a little don't click");
    }

    /// Nothing is kept here, and the microphone is left alone.
    #[test]
    fn opens_what_is_heard() {
        let _alone = alone();
        unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED) }
        assert_eq!(device(DEVINTERFACE_AUDIO_RENDER).to_string(), "{E6327CAD-DCEC-4949-AE8A-991E976A79D2}");
        for what in [What::Game(std::process::id()), What::AllBut(std::process::id())] {
            let mut sound = Sound::new(what);
            for _ in 0..60 { sound.listen(0); if sound.problem().is_some() || !sound.spans().is_empty() { break } std::thread::sleep(Duration::from_millis(50)) }
            assert!(!sound.spans().is_empty(), "{what:?}: {:?}", sound.problem());
            sound.rest();
            let until = sound.spans()[0].1;
            std::thread::sleep(Duration::from_millis(200));
            assert!(sound.over.is_none() && sound.spans()[0].1 == until, "nobody listens anymore");
        }
    }
}
