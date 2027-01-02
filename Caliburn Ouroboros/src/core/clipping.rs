//! Clips of the Roblox windows, and of other games that were added. The add-on records them, a program of its own. This starts it while a game is open, tells it what is wanted, and sends finished clips.
use super::account::Account;
use super::accounts::Login;
use super::clips::Facts;
use super::players::{self, Player};
use super::tools::{Json, lock, pause};
use super::{Fail, Out, addons, clips, discord, editor, live, log, paths, programs, settings, shell, ui};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The recorder ends this long after the last game was closed.
const IDLE: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 60 });
/// With a key it waits longer, because the last game can still be clipped after it was closed.
const KEPT: Duration = Duration::from_secs(if cfg!(test) { 4 } else { 300 });
/// It can't use the graphics chip without a switch that only counts from its start on.
pub const OTHER_CHIP: i32 = 3;
/// Waits this long after it failed once, and twice as long after each further time.
const REST: Duration = Duration::from_millis(if cfg!(test) { 20 } else { 10_000 });
/// How often it may fail in a row.
const TRIES: u32 = 5;
/// A clip waits this often for Discord. Losing the connection is what many of them are about.
const PATIENCE: u32 = 40;
/// A recorder that should end and says nothing for this long is stuck. It notices that by itself much earlier, so this is only for the worst case.
const STUCK: Duration = Duration::from_secs(if cfg!(test) { 4 } else { 600 });
/// The app stays open this long at most until Discord has the last clips. They stay on the PC when that isn't enough.
const SENT: Duration = Duration::from_secs(if cfg!(test) { 3 } else { 60 });
/// Closing is only talked about when it takes longer than this.
const SOON: Duration = Duration::from_millis(250);

/// The recorder that runs now. Letting go of `line` makes it finish its clips and end.
struct Recorder { turn: u32, since: Instant, line: Sender<String>, wishes: Value, list: Value }
#[derive(Default)]
struct State { now: Option<Recorder>, turn: u32, /** When a game was open last */ seen: Option<Instant>, /** Not started again before */ next: Option<Instant>, tries: u32, chip: bool, trouble: String, about: HashMap<u32, About> }
/// A window the recorder knows.
#[derive(Clone)]
struct About { game: String, window: i64, account: Option<Login>, /** Nothing for Roblox */ program: Option<PathBuf>, seen: Instant }

static STATE: Mutex<Option<State>> = Mutex::new(None);
/// The programs that still run, also ones that are only finishing a clip.
static RUNNING: Mutex<Vec<u32>> = Mutex::new(Vec::new());
/// How often a recorder said something.
static NEWS: AtomicU32 = AtomicU32::new(0);
/// The app is about to close: no recorder starts anymore.
static CLOSING: AtomicBool = AtomicBool::new(false);
/// Every clip is done, so the app can close.
static DONE: AtomicBool = AtomicBool::new(false);
/// A clip that was made by hand could not be saved.
static LOST: AtomicBool = AtomicBool::new(false);
/// Clips are on their way to Discord.
static SENDING: AtomicBool = AtomicBool::new(false);
/// Accounts with this field are never recorded.
pub const LEFT_OUT: &str = "NoClipping";
/// Whether the windows of an account are recorded. One that belongs to nobody in the list is.
fn takes(player: &Player) -> bool { player.account().is_none_or(|account| account.field(LEFT_OUT).is_empty()) }

/// Something was changed in the settings.
static CHANGED: AtomicBool = AtomicBool::new(true);

fn on(name: &str) -> bool { settings::on("Clipping", name) }
/// What can make a clip by itself. Each of them has its own switch.
pub const EVENTS: [&str; 6] = ["Kick", "Idle", "Disconnect", "Shutdown", "Crash", "Rejoin"];
fn by_itself() -> bool { on("Auto") && EVENTS.iter().any(|event| on(event)) }
fn number(name: &str, minimum: f64, maximum: f64) -> u32 { settings::number("Clipping", name, minimum, maximum) as u32 }

/// Why nothing can be recorded on this PC.
pub fn trouble() -> String { lock(&STATE).as_ref().map(|state| state.trouble.clone()).unwrap_or_default() }

pub fn changed(name: &str) {
    CHANGED.store(true, Ordering::Release);
    if name == "Enabled" { again() }
}
/// A new try after it gave up.
pub fn again() {
    let mut state = lock(&STATE);
    let state = state.get_or_insert_default();
    (state.next, state.tries) = (None, 0);
    if !std::mem::take(&mut state.trouble).is_empty() { std::thread::spawn(addons::tell); }
}

fn wishes() -> Value {
    let keys: Vec<u16> = settings::get("Clipping", "Hotkey").split_whitespace().filter_map(|key| key.parse().ok()).take(2).collect();
    json!({
        "do": "wishes", "seconds": number("Seconds", 10.0, 300.0), "high": number("Quality", 480.0, 1440.0), "fps": number("Fps", 30.0, 60.0), "keys": keys,
        "game": on("Game"), "system": on("System"), "microphone": on("Microphone"), "folder": paths::clips(),
        "auto": if by_itself() { json!({ "seconds": number("AutoSeconds", 5.0, 30.0), "high": number("AutoQuality", 480.0, 720.0) }) } else { Value::Null },
    })
}

/// Called every second.
pub fn tick(players: &[Arc<Player>]) {
    if !addons::clipping() { return }
    let mut state = lock(&STATE);
    // Asked once more, because it can be removed in just this moment.
    if CLOSING.load(Ordering::Acquire) || !addons::clipping() { return }
    let state = state.get_or_insert_default();
    if !on("Enabled") { state.now = None; return }

    let (auto, key) = (by_itself(), !settings::get("Clipping", "Hotkey").trim().is_empty());
    let games = live::games();
    // Other games have no automatic clips, so without a key there is nothing to do for them.
    let others = if key { programs::windows() } else { vec![] };
    if games.is_empty() && others.is_empty() && state.now.is_none() { return }
    let mut list = vec![];
    for (id, place) in games {
        let Some(player) = players.iter().find(|player| player.id == id && takes(player)) else { continue };
        let Some(window) = player.window().map(|window| window.0 as i64) else { continue };
        // Without a key nobody could make a clip of this one.
        let auto = auto && player.noted();
        if !key && !auto { continue }
        let game = name(place);
        list.push(json!({ "id": id, "window": window, "game": game, "auto": auto }));
        state.about.insert(id, About { game, window, account: player.account(), program: None, seen: Instant::now() });
    }
    for other in others {
        list.push(json!({ "id": other.id, "window": other.window, "game": other.name, "auto": false }));
        state.about.insert(other.id, About { game: other.name, window: other.window, account: None, program: Some(other.file), seen: Instant::now() });
    }
    // Finished clips can come a while after their window.
    state.about.retain(|_, about| about.seen.elapsed() < Duration::from_secs(600));

    if !list.is_empty() { state.seen = Some(Instant::now()) }
    let idle = if state.now.as_ref().is_some_and(|now| !now.wishes["keys"].items().is_empty()) { KEPT } else { IDLE };
    if list.is_empty() && state.seen.is_none_or(|seen| seen.elapsed() > idle) { state.now = None; return }

    if state.now.is_none() {
        if list.is_empty() || !state.trouble.is_empty() || state.next.is_some_and(|next| next > Instant::now()) { return }
        let wishes = wishes();
        // Without a key and without automatic clips there is nothing to record.
        if wishes["keys"].items().is_empty() && wishes["auto"].is_null() { return }
        match start(state) { Ok(()) => {} Err(Fail::Problem(text)) => return give_up(state, &text), Err(error) => return failed(state, &error.to_string()) }
        CHANGED.store(true, Ordering::Release);
    }

    let Some(now) = &mut state.now else { return };
    if CHANGED.swap(false, Ordering::AcqRel) {
        let wishes = wishes();
        if wishes["keys"].items().is_empty() && wishes["auto"].is_null() { state.now = None; return }
        if now.wishes != wishes { let _ = now.line.send(wishes.to_string()); now.wishes = wishes }
    }
    let list = Value::from(list);
    if now.list != list { let _ = now.line.send(json!({ "do": "windows", "list": list }).to_string()); now.list = list }
}

/// The name of a game. An unknown one is asked for in the background, and not again right away when that did not work.
fn name(place: i64) -> String {
    static ASKED: Mutex<Option<HashMap<i64, Instant>>> = Mutex::new(None);
    if let Some(name) = live::known_name(place) { return name }
    let mut asked = lock(&ASKED);
    let asked = asked.get_or_insert_default();
    if place > 0 && asked.get(&place).is_none_or(|last| last.elapsed() > Duration::from_secs(300)) {
        asked.insert(place, Instant::now());
        ui::background("Game name", move || { live::name_of(place); Ok(()) })
    }
    "Roblox".into()
}

// The recorder

/// Tests press the key without a keyboard.
#[cfg(test)]
pub fn order(what: Value) { if let Some(now) = lock(&STATE).as_ref().and_then(|state| state.now.as_ref()) { now.line.send(what.to_string()).unwrap() } }
/// Tests start something else.
#[cfg(any(test, debug_assertions, feature = "checks"))]
pub static INSTEAD: Mutex<Option<fn() -> Command>> = Mutex::new(None);
#[cfg(any(test, debug_assertions, feature = "checks"))]
pub fn command() -> Out<Command> { match *lock(&INSTEAD) { Some(command) => Ok(command()), None => Ok(Command::new(addons::program()?)) } }
#[cfg(not(any(test, debug_assertions, feature = "checks")))]
pub fn command() -> Out<Command> { Ok(Command::new(addons::program()?)) }

fn start(state: &mut State) -> Out {
    let mut command = command()?;
    std::thread::spawn(|| tidy(&paths::clips()));
    // Without a console window
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(0x0800_0000);
    if state.chip { command.env("SHIM_MCCOMPAT", "0x800000001"); }
    let mut child = command.spawn()?;
    let (Some(mut input), Some(output)) = (child.stdin.take(), child.stdout.take()) else { return Err(Fail::Error("The recorder has no line".into())) };
    lock(&RUNNING).push(child.id());

    let (line, lines) = channel::<String>();
    std::thread::spawn(move || for text in lines { if writeln!(input, "{text}").is_err() { break } });
    state.turn += 1;
    let turn = state.turn;
    std::thread::spawn(move || {
        for text in BufReader::new(output).lines().map_while(Result::ok) { if let Ok(news) = serde_json::from_str(&text) { if let Err(error) = ui::guarded(|| { heard(&news); Ok(()) }) { log::error("Clipping", &error) } } }
        ended(turn, child)
    });
    state.now = Some(Recorder { turn, since: Instant::now(), line, wishes: Value::Null, list: Value::Null });
    Ok(())
}

fn ended(turn: u32, mut child: Child) {
    let started = Instant::now();
    let code = child.wait().ok().and_then(|end| end.code()).unwrap_or(-1);
    lock(&RUNNING).retain(|id| *id != child.id());
    log::info(&format!("Clipping: the recorder ended ({code}, {} ms)", started.elapsed().as_millis()));

    let mut state = lock(&STATE);
    let state = state.get_or_insert_default();
    // It was let go, so this is its normal end.
    let Some(now) = state.now.take_if(|now| now.turn == turn) else { return };
    if code == OTHER_CHIP && !state.chip { state.chip = true; return }
    if now.since.elapsed() > Duration::from_secs(300) { state.tries = 0 }
    if state.trouble.is_empty() { failed(state, &format!("the recorder ended with {code}")) }
}

/// Waits longer after each time, and gives up in the end.
fn failed(state: &mut State, why: &str) {
    log::warn(&format!("Clipping: {why}"));
    state.now = None;
    state.tries += 1;
    state.next = Some(Instant::now() + REST * (1 << (state.tries - 1).min(4)));
    if state.tries >= TRIES { give_up(state, "Clipping stopped working") }
}
fn give_up(state: &mut State, text: &str) {
    state.now = None;
    state.trouble = text.into();
    let text = text.to_string();
    std::thread::spawn(move || { addons::tell(); ui::toast("bad", &text, Some("Clipping")) });
}

// The editor is the same program, and the app waits for its videos too.

/// Whether the graphics chip needs its switch. `yes` = it turned out that it does. Returns how it was before.
pub fn other_chip(yes: bool) -> bool { let mut state = lock(&STATE); let chip = &mut state.get_or_insert_default().chip; let before = *chip; *chip |= yes; before }
pub fn runs(id: u32, on: bool) { let mut running = lock(&RUNNING); running.retain(|other| *other != id); if on { running.push(id) } }
pub fn still_there() { NEWS.fetch_add(1, Ordering::AcqRel); }
pub fn closing() -> bool { CLOSING.load(Ordering::Acquire) }
/// An edited video was not saved. Only said when the app closes, because otherwise the editor says it.
pub fn lost() { if closing() { LOST.store(true, Ordering::Release) } }

/// Ends the recorder and waits until its clips are saved.
pub fn stop() { save_all(|| {}) }

fn save_all(mut meanwhile: impl FnMut()) {
    if let Some(state) = lock(&STATE).as_mut() { state.now = None }
    editor::finish();
    let (mut news, mut since) = (NEWS.load(Ordering::Acquire), Instant::now());
    while !lock(&RUNNING).is_empty() {
        let now = NEWS.load(Ordering::Acquire);
        if now != news { (news, since) = (now, Instant::now()) }
        if since.elapsed() > STUCK {
            log::warn("Clipping: the recorder was stuck");
            for id in lock(&RUNNING).iter() { players::end_process(*id) }
            for _ in 0..40 { if lock(&RUNNING).is_empty() { return } pause(50) }
            return
        }
        meanwhile();
        pause(20)
    }
}

/// Whether the app has to wait before it closes. While a game is recorded that is only for a blink.
pub fn working() -> bool { !DONE.load(Ordering::Acquire) && (!lock(&RUNNING).is_empty() || SENDING.load(Ordering::Acquire)) }

/// Before the app closes: every clip is saved, and sent when that was chosen. The window says what it waits for.
pub fn finish() {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = lock(&ONE);
    if DONE.load(Ordering::Acquire) { return }
    last_start();

    let (start, mut told) = (Instant::now(), "");
    let mut tell = |step: &'static str| if step != told && start.elapsed() > SOON { told = step; ui::push("closing", json!(step)) };
    save_all(|| tell("saving"));
    let sending = Instant::now();
    while SENDING.load(Ordering::Acquire) && sending.elapsed() < SENT { tell("sending"); pause(20) }
    if start.elapsed() > SOON { log::info(&format!("Clipping: closing waited {} ms for clips", start.elapsed().as_millis())) }
    if LOST.load(Ordering::Acquire) { ui::push("closing", json!("lost")); pause(if cfg!(test) { 50 } else { 2500 }) }
    DONE.store(true, Ordering::Release)
}
/// Held for a moment, so that none is just starting.
fn last_start() { let _state = lock(&STATE); LOST.store(false, Ordering::Release); CLOSING.store(true, Ordering::Release) }

/// For tests of closing: as if a clip was on its way for this long.
#[cfg(any(test, debug_assertions, feature = "checks"))]
pub fn seem_busy(milliseconds: u64) { SENDING.store(true, Ordering::Release); std::thread::spawn(move || { pause(milliseconds); SENDING.store(false, Ordering::Release) }); }

/// The app stays open after all.
pub fn go_on() {
    DONE.store(false, Ordering::Release);
    if CLOSING.swap(false, Ordering::AcqRel) { ui::push("closing", json!("")) }
    editor::go_on()
}

/// Windows shuts down. There is only time for what would be lost.
pub fn windows_ends() { last_start(); save_all(|| {}) }

// What it says

fn heard(news: &Value) {
    NEWS.fetch_add(1, Ordering::AcqRel);
    let closing = CLOSING.load(Ordering::Acquire);
    let id = news["id"].whole().unwrap_or(0) as u32;
    let about = || lock(&STATE).as_ref().and_then(|state| state.about.get(&id).cloned());
    let card = |kind: &str, more: Value| {
        let about = about();
        ui::push("clip", json!({ "kind": kind, "id": id, "game": about.as_ref().map_or("Roblox", |about| &about.game), "at": about.as_ref().map_or(0, |about| about.window), "file": more }))
    };
    let auto = news["auto"].text();
    let text = news["text"].words();

    match news["say"].words().as_str() {
        "ready" => log::info(&format!("Clipping: version {} on {}", news["version"].words(), news["chip"].words())),
        "none" => { log::warn(&format!("Clipping: {text}")); if let Some(state) = lock(&STATE).as_mut() { give_up(state, "This PC can't record clips") } }
        "on" => card("on", Value::Null),
        "saved" => {
            if let Some(about) = about() { clips::note(Path::new(&news["file"].words()), &about.program.as_ref().map_or_else(|| Facts::roblox(&about.game), |program| Facts::other(program, &about.game))) }
            match auto {
                // The card would be gone together with the app.
                None => if !closing { card("saved", news["file"].clone()) },
                Some(reason) => if on("Send") { send(Clip { file: news["file"].words().into(), reason, about: about(), tries: 0 }) },
            }
        }
        "empty" => if auto.is_none() && !closing { card("empty", Value::Null) },
        "lost" => { log::warn(&format!("Clipping: a clip was not saved: {text}")); if auto.is_none() { if closing { LOST.store(true, Ordering::Release) } else { card("lost", Value::Null) } } }
        "deaf" => {
            log::warn(&format!("Clipping: {}: {text}", news["what"].words()));
            ui::toast("warn", if news["what"] == "microphone" { "The microphone can't be recorded" } else { "The system audio can't be recorded" }, Some("Clipping"))
        }
        "trouble" => log::warn(&format!("Clipping: {text}")),
        _ => {}
    }
}

/// The hotkey does nothing while another one is chosen.
pub fn picking(on: bool) { if let Some(now) = lock(&STATE).as_ref().and_then(|state| state.now.as_ref()) { let _ = now.line.send(json!({ "do": "picking", "on": on }).to_string()); } }

/// Something happened in this window that is worth a clip, without anyone pressing a key.
pub fn happened(player: &Player, event: &str, reason: &str) {
    if !player.noted() || !addons::clipping() || !on("Enabled") || !on("Auto") || !on(event) || !takes(player) { return }
    if let Some(now) = lock(&STATE).as_ref().and_then(|state| state.now.as_ref()) { let _ = now.line.send(json!({ "do": "auto", "id": player.id, "reason": reason }).to_string()); }
}

// Discord

#[derive(Clone)]
struct Clip { file: PathBuf, reason: String, about: Option<About>, tries: u32 }
/// The first one is being sent. It stays in here until that is over, because it can get another name meanwhile.
static QUEUE: Mutex<VecDeque<Clip>> = Mutex::new(VecDeque::new());

/// A clip that still waits has another name now.
pub fn renamed(old: &Path, new: &Path) { for clip in lock(&QUEUE).iter_mut().filter(|clip| clip.file == old) { clip.file = new.into() } }

fn send(clip: Clip) {
    lock(&QUEUE).push_back(clip);
    if SENDING.swap(true, Ordering::AcqRel) { return }
    std::thread::spawn(|| loop {
        let Some(clip) = ({ let queue = lock(&QUEUE); let next = queue.front().cloned(); if next.is_none() { SENDING.store(false, Ordering::Release) } next }) else { return };
        let mut again = false;
        if let Err(error) = ui::guarded(|| { again = deliver(clip); Ok(()) }) { log::error("Clip", &error) }
        if !again { lock(&QUEUE).pop_front(); }
    });
}

/// Sends one clip. It is only deleted after Discord said that it has it. Returns whether it has to be tried once more.
fn deliver(clip: Clip) -> bool {
    let Some(data) = std::fs::read(&clip.file).ok().filter(|_| on("Send")) else { return false };
    let account: Option<&Account> = clip.about.as_ref().and_then(|about| about.account.as_deref());
    let game = clip.about.as_ref().map_or("Roblox", |about| &about.game);
    let size = data.len() as u64;
    let answer = discord::clip(data, &paths::file_name(&clip.file), account, &clip.reason, game);
    // What it is called now
    let file = lock(&QUEUE).front().map_or(clip.file, |clip| clip.file.clone());
    match answer {
        // Somebody can have put an edited one in its place meanwhile. That one stays.
        discord::Answer::Sent => if on("Delete") && file.metadata().is_ok_and(|now| now.len() == size) && let Err(error) = std::fs::remove_file(&file) { log::warn(&format!("Clipping: a sent clip could not be deleted: {error}")) },
        discord::Answer::Wait(_) | discord::Answer::Slow => {
            // On a line that is too slow it would only fill the line again and again.
            let (seconds, tries) = match answer { discord::Answer::Wait(seconds) => (seconds, 1), _ => (30.0, PATIENCE.div_ceil(3)) };
            // When the app closes, only a short wait is worth it.
            if clip.tries + tries >= PATIENCE || seconds > 5.0 && CLOSING.load(Ordering::Acquire) { log::warn("Clipping: a clip was not sent, Discord could not be reached"); return false }
            // The others wait too, they go the same way.
            if let Some(clip) = lock(&QUEUE).front_mut() { clip.tries += tries }
            let again = Instant::now() + Duration::from_secs_f64(seconds);
            // One last try right away when the app closes
            while Instant::now() < again && !(seconds > 5.0 && CLOSING.load(Ordering::Acquire)) { pause(100) }
            return true
        }
        discord::Answer::Refused(text) => { log::warn(&format!("Clipping: {text}")); ui::toast("bad", &text, Some("Discord")) }
    }
    false
}

// The folder

pub fn open_folder() -> Out {
    std::fs::create_dir_all(paths::clips())?;
    shell::open(&paths::clips().to_string_lossy())
}
/// Plays a clip with the program Windows has for videos.
pub fn open(file: &str) -> Out {
    shell::open(&clips::known(file)?.to_string_lossy())
}

/// Deletes what is left of clips that never got finished, because the recorder or the PC was turned off. One that is still being written is in use and stays.
pub fn tidy(folder: &Path) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() { if regex!(r" \d{4}-\d\d-\d\d \d\d-\d\d-\d\d(?: \(\d+\))?\.unfinished$").is_match(&entry.file_name().to_string_lossy()) && !editor::makes(&entry.path()) { let _ = std::fs::remove_file(entry.path()); } }
}
