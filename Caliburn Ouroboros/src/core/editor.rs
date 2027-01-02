//! The editor for clips. The add-on does the work in a program of its own: it shows what the edited video will look like, and makes it. This starts it, hands its pictures to the window, and puts the finished video into the folder.
use super::tools::{Json, lock};
use super::{Fail, Out, clipping, clips, log, paths, problem, ui};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::System::Memory::{CreateFileMappingW, FILE_MAP_READ, FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, PAGE_READWRITE, UnmapViewOfFile};
use windows::core::HSTRING;

// The pictures

/// The add-on knows these too. There are three places for pictures, so that nobody ever waits for the other one.
const WIDE: u32 = 1920;
const HIGH: u32 = 1080;
const HEAD: usize = 64;
const PLACE: usize = HEAD + (WIDE * HIGH * 4) as usize;
const SIZE: usize = HEAD + PLACE * 3;
/// The place in the middle was filled and nobody took it yet.
const FRESH: u32 = 4;

/// The side that looks at them. `front` = the place nobody else touches.
struct Board { file: HANDLE, view: MEMORY_MAPPED_VIEW_ADDRESS, front: u32 }
unsafe impl Send for Board {}
impl Board {
    fn new(name: &str) -> Out<Board> {
        unsafe {
            let file = CreateFileMappingW(INVALID_HANDLE_VALUE, None, PAGE_READWRITE, 0, SIZE as u32, &HSTRING::from(name))?;
            let view = MapViewOfFile(file, FILE_MAP_WRITE | FILE_MAP_READ, 0, 0, SIZE);
            if view.Value.is_null() { let error = windows::core::Error::from_thread(); _ = CloseHandle(file); return Err(error.into()) }
            (view.Value as *mut u32).write(1);
            Ok(Board { file, view, front: 2 })
        }
    }
    /// The newest picture, when there is one that wasn't shown yet.
    fn take(&mut self) -> Option<([u32; 2], &[u8])> {
        unsafe {
            let (base, state) = (self.view.Value as *const u8, &*(self.view.Value as *const AtomicU32));
            if state.load(Ordering::Acquire) & FRESH == 0 { return None }
            self.front = state.swap(self.front, Ordering::AcqRel) & 3;
            let place = base.add(HEAD + PLACE * self.front.min(2) as usize);
            let size = [(place as *const u32).read(), (place as *const u32).add(1).read()];
            if size[0] == 0 || size[1] == 0 || size[0] > WIDE || size[1] > HIGH { return None }
            Some((size, std::slice::from_raw_parts(place.add(HEAD), size[0] as usize * size[1] as usize * 4)))
        }
    }
}
impl Drop for Board { fn drop(&mut self) { unsafe { _ = UnmapViewOfFile(self.view); _ = CloseHandle(self.file) } } }

// The program

/// A text on the video as a picture, in its pixels: blue, green, red and how solid, already multiplied.
pub struct Words { pub at: [i32; 2], pub size: [u32; 2], pub from: f64, pub until: f64, pub dots: Vec<u8> }

/// A video that is being made, and where it goes.
#[derive(Clone)]
struct Making { file: PathBuf, of: PathBuf, instead: bool }
struct Shared { name: String, /** Nobody needs it anymore */ over: AtomicBool, /** Letting go of it ends the program */ line: Mutex<Option<Sender<Vec<u8>>>>, /** What was said before it was ready, in case it has to start once more */ early: Mutex<Option<Vec<Vec<u8>>>>, news: Mutex<Vec<Value>>, making: Mutex<Option<Making>>, /** It ends after this video */ last: AtomicBool, wake: Box<dyn Fn() + Send + Sync> }
pub struct Editor { shared: Arc<Shared>, board: Board }

/// There is one at a time.
static NOW: Mutex<Option<Arc<Shared>>> = Mutex::new(None);

impl Editor {
    /// `wake` is called whenever there is a new picture or something to read.
    pub fn start(wake: impl Fn() + Send + Sync + 'static) -> Out<Editor> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let name = format!("Local\\Caliburn-edit-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
        let board = Board::new(&name)?;
        if clipping::closing() { return problem("The app is closing") }
        let shared = Arc::new(Shared { name, over: AtomicBool::new(false), line: Mutex::default(), early: Mutex::new(Some(vec![])), news: Mutex::default(), making: Mutex::default(), last: AtomicBool::new(false), wake: Box::new(wake) });
        run(&shared)?;
        if let Some(before) = lock(&NOW).replace(shared.clone()) { before.leave() }
        // It may have begun just now.
        if clipping::closing() { finish() }
        Ok(Editor { shared, board })
    }
    pub fn tell(&self, what: &Value) { self.shared.send(format!("{what}\n").into_bytes()) }
    /// What it said since the last time.
    pub fn news(&self) -> Vec<Value> { std::mem::take(&mut *lock(&self.shared.news)) }
    pub fn take(&mut self) -> Option<([u32; 2], &[u8])> { self.board.take() }

    /// Makes the video as it was planned last. `instead` = it takes the place of the clip.
    pub fn make(&self, of: &str, instead: bool, words: Vec<Words>) -> Out {
        let (of, folder) = (clips::known(of)?, paths::clips());
        if lock(&self.shared.line).is_none() { return problem("The editor is not running") }
        // What is left of it after a power cut is deleted like other clips that never got finished.
        let file = folder.join(format!("Edit {}.unfinished", chrono::Local::now().format("%Y-%m-%d %H-%M-%S")));
        let about: Vec<Value> = words.iter().map(|words| json!({ "x": words.at[0], "y": words.at[1], "wide": words.size[0], "high": words.size[1], "from": words.from, "until": words.until })).collect();
        let mut line = format!("{}\n", json!({ "do": "make", "to": file, "texts": about })).into_bytes();
        for words in &words { line.extend(&words.dots) }
        *lock(&self.shared.making) = Some(Making { file, of, instead });
        self.shared.send(line);
        Ok(())
    }
}
impl Drop for Editor { fn drop(&mut self) { lock(&NOW).take_if(|now| Arc::ptr_eq(now, &self.shared)); self.shared.leave() } }

impl Shared {
    fn send(&self, line: Vec<u8>) {
        if let Some(early) = &mut *lock(&self.early) { early.push(line.clone()) }
        if let Some(to) = &*lock(&self.line) { let _ = to.send(line); }
    }
    fn say(&self, news: Value) { lock(&self.news).push(news); (self.wake)() }
    fn end(&self) { *lock(&self.line) = None }
    /// Like `end`, but it also doesn't start again.
    fn leave(&self) { self.over.store(true, Ordering::Release); self.end() }
    /// The window starts a new one then.
    fn gone(&self) { if !self.over.load(Ordering::Acquire) && !clipping::closing() { self.say(json!({ "say": "gone" })) } }
}

/// Whether this file is the video that is being made right now.
pub fn makes(file: &Path) -> bool { lock(&NOW).as_ref().is_some_and(|now| lock(&now.making).as_ref().is_some_and(|making| making.file == file)) }

/// Ends it, but a video that is being made is finished before.
pub fn finish() { if let Some(now) = &*lock(&NOW) { now.last.store(true, Ordering::Release); if lock(&now.making).is_none() { now.end() } } }

pub fn open() -> bool { lock(&NOW).is_some() }
/// The app stays open after all, but this one has already ended.
pub fn go_on() { if let Some(now) = &*lock(&NOW) { now.last.store(false, Ordering::Release); if lock(&now.line).is_none() { now.gone() } } }

fn run(shared: &Arc<Shared>) -> Out {
    let mut command = clipping::command()?;
    command.args(["edit", &shared.name]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(0x0800_0000);
    if clipping::other_chip(false) { command.env("SHIM_MCCOMPAT", "0x800000001"); }
    let mut child = command.spawn()?;
    let (Some(mut input), Some(output)) = (child.stdin.take(), child.stdout.take()) else { return Err(Fail::Error("The editor has no line".into())) };
    clipping::runs(child.id(), true);
    let (line, lines): (Sender<Vec<u8>>, Receiver<Vec<u8>>) = channel();
    for early in lock(&shared.early).iter().flatten() { let _ = line.send(early.clone()); }
    *lock(&shared.line) = Some(line);
    if shared.over.load(Ordering::Acquire) || shared.last.load(Ordering::Acquire) { shared.end() }
    std::thread::spawn(move || for line in lines { if input.write_all(&line).and_then(|_| input.flush()).is_err() { break } });
    let shared = shared.clone();
    std::thread::spawn(move || {
        for text in BufReader::new(output).lines().map_while(Result::ok) {
            clipping::still_there();
            if let Ok(news) = serde_json::from_str(&text) && let Err(error) = ui::guarded(|| { heard(&shared, news); Ok(()) }) { log::error("Editor", &error) }
        }
        ended(&shared, child)
    });
    Ok(())
}

fn heard(shared: &Shared, news: Value) {
    match news["say"].words().as_str() {
        "ready" => *lock(&shared.early) = None,
        "trouble" => return log::warn(&format!("Editor: {}", news["text"].words())),
        "none" => log::warn(&format!("Editor: {}", news["text"].words())),
        "made" => {
            let Some(making) = lock(&shared.making).clone() else { return };
            log::info(&format!("Editor: made {:.1} s in {} ms", news["seconds"].real().unwrap_or(0.0), news["took"].real().unwrap_or(0.0)));
            let done = clips::keep(&making.file, &making.of, making.instead);
            *lock(&shared.making) = None;
            if let Err(error) = &done { log::error("Editor", error); let _ = std::fs::remove_file(&making.file); clipping::lost() }
            shared.say(done.map_or_else(|error| json!({ "say": "failed", "text": error.to_string() }), |kept| json!({ "say": "kept", "file": kept["file"], "instead": kept["instead"], "asked": making.instead })));
            return if shared.last.load(Ordering::Acquire) { shared.end() }
        }
        "failed" | "stopped" => {
            *lock(&shared.making) = None;
            if news["say"] == "failed" { log::warn(&format!("Editor: {}", news["text"].words())) }
            if shared.last.load(Ordering::Acquire) { clipping::lost(); shared.end() }
        }
        _ => {}
    }
    shared.say(news)
}

fn ended(shared: &Arc<Shared>, mut child: Child) {
    let code = child.wait().ok().and_then(|end| end.code()).unwrap_or(-1);
    // It can't use the graphics chip without a switch that only counts from its start on.
    let again = code == clipping::OTHER_CHIP && lock(&shared.line).is_some() && !clipping::other_chip(true) && run(shared).inspect_err(|error| log::error("Editor", error)).is_ok();
    clipping::runs(child.id(), false);
    if again { return }
    if let Some(making) = lock(&shared.making).take() { clipping::lost(); let _ = std::fs::remove_file(making.file); }
    if lock(&shared.line).take().is_some() { log::warn(&format!("Editor: it ended with {code}")) }
    shared.gone()
}
