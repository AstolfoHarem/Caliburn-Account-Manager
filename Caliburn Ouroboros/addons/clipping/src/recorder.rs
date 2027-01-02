//! Decides which windows are recorded and how, and when a clip is made.
use crate::capture::{Plan, Refused, Stream, minimized};
use crate::card::Card;
use crate::clip::{self, Job, Limit};
use crate::encoder::Room;
use crate::keys::{self, Shared, Watched};
use crate::sound::{Packet, Sound, What};
use crate::tape::{SECOND, Tape, now};
use crate::{BEAT, CHIP_LOST, Event, SAVING, Window, Wishes, say, trouble};
use serde_json::json;
use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{PoisonError, atomic::Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;

const TICK: Duration = Duration::from_millis(100);
/// Another Roblox window has to be in front for this long before it becomes the one that is played in.
const SWITCHED: i64 = 2 * SECOND;
/// A window that is opened for a screenshot is not worth starting for.
const SETTLED: i64 = SECOND * 3 / 2;
/// What a closed or minimized window showed is kept this long, for a clip of a crash.
const GONE: i64 = 20 * SECOND;
/// It is kept longer when somebody played in it, because they may come back and go on, or press the key a little later.
const AWAY: i64 = 300 * SECOND;
fn away() -> i64 { if cfg!(debug_assertions) && let Some(away) = std::env::var("CALIBURN_AWAY").ok().and_then(|away| away.parse::<i64>().ok()) { away * SECOND } else { AWAY } }
/// All windows that wait for that together keep this much more than one clip.
const SPARE: i64 = 60 * SECOND;
/// Windows that are only open in the background get this many pictures in each second.
const CALM: u32 = 30;
/// Old pictures can only be forgotten up to a whole one. A chip that doesn't make those often enough starts a new video after this much too many.
const STUFFED: i64 = 20 * SECOND;
/// A game that hangs shows nothing new. What it showed before stays this much longer, for a clip of what happened.
const FROZEN: i64 = 60 * SECOND;
/// A window in the background stops for this long when something else needs the chip.
const LENT: i64 = 15 * SECOND;
/// A clip that is made by itself also shows what came right after.
const AFTER: i64 = 3 * SECOND;
/// The key does nothing for this long after it made a clip of the same window.
const REST: i64 = 3 * SECOND;

/// Something that was heard. `covered` = the sound of a game that was also part of everything else, because another window was played in.
struct Heard { what: What, covered: bool, packets: VecDeque<Packet> }

struct Watch { about: Window, stream: Option<Stream>, tape: Tape, sound: Option<Sound>, /// What was heard before the last pause. It moves together with the pictures.
    before: Vec<Heard>, /// When it went on after that
    since: i64, /// It was minimized then, and goes on with its last picture
    still: Option<i64>, shown: Option<i64>, stopped: Option<i64>, played: i64, gone: Option<i64>, told: bool, clipped: i64, pressed: i64, again: i64, failed: u32 }
impl Watch {
    fn new(about: Window) -> Watch { Watch { about, stream: None, tape: Tape::default(), sound: None, before: vec![], since: 0, still: None, shown: None, stopped: None, played: -AWAY, gone: None, told: false, clipped: i64::MIN, pressed: -AWAY, again: 0, failed: 0 } }
    fn handle(&self) -> HWND { HWND(self.about.window as _) }
    /// Whether the key makes a clip now. Presses that come too early don't make the wait longer.
    fn takes_press(&mut self, time: i64) -> bool { let ready = time - self.pressed >= REST; if ready { self.pressed = time } ready }

    /// What was heard since the last pause.
    fn heard(&self, other: &[Sound], until: i64) -> Vec<Heard> {
        let from = self.tape.first().unwrap_or(until).max(self.since);
        let part = |sound: &Sound| sound.part(from, until).into_iter().filter(|packet| packet.0 >= self.since);
        let mut all: Vec<Heard> = other.iter().map(|sound| Heard { what: sound.what, covered: false, packets: part(sound).collect() }).collect();
        if let Some(game) = &self.sound {
            let spans: Vec<(i64, i64)> = other.iter().filter(|sound| matches!(sound.what, What::AllBut(other) if What::Game(other) != game.what)).flat_map(Sound::spans).collect();
            let (hidden, alone) = part(game).partition(|packet| spans.iter().any(|(from, until)| (*from..*until).contains(&packet.0)));
            all.extend([(true, hidden), (false, alone)].map(|(covered, packets)| Heard { what: game.what, covered, packets }))
        }
        all.retain(|heard| !heard.packets.is_empty());
        all
    }

    /// Stops for now. What is there stays, and goes on with the next picture.
    fn pause(&mut self, other: &[Sound], time: i64) {
        if let Some(mut stream) = self.stream.take() { _ = stream.catch_up(&mut self.tape); self.go_on() }
        if self.stopped.is_some() { return }
        if let Some(until) = self.tape.last() {
            let heard = self.heard(other, until);
            self.before.extend(heard)
        }
        self.tape.pause();
        (self.sound, self.since, self.stopped) = (None, i64::MAX, Some(time))
    }
    /// The first picture after a pause is there.
    fn go_on(&mut self) {
        let Some((by, since)) = self.tape.moved() else { return };
        for packet in self.before.iter_mut().flat_map(|heard| &mut heard.packets) { packet.0 += by }
        (self.since, self.stopped) = (since, None)
    }
    fn forget_before(&mut self, time: i64) {
        self.tape.forget_before(time);
        let Some(first) = self.tape.first() else { return };
        for heard in &mut self.before { while heard.packets.front().is_some_and(|packet| packet.0 < first - SECOND) { heard.packets.pop_front(); } }
        self.before.retain(|heard| !heard.packets.is_empty())
    }
    /// How long it has shown nothing new.
    fn quiet(&self, time: i64) -> i64 { self.tape.last().map_or(0, |last| (time - last).clamp(0, FROZEN)) }
    fn forget(&mut self) { self.tape.parts.clear(); self.before.clear() }
}

/// A clip that is waiting until a little more happened
struct Waiting { id: u32, reason: String, due: i64 }
struct Order { job: Job, id: u32, auto: Option<String> }

pub struct Recorder { card: Card, to: Sender<Event>, wishes: Option<Wishes>, watches: HashMap<u32, Watch>, main: Option<u32>, front: Option<(u32, i64)>, other: Vec<Sound>, waiting: Vec<Waiting>, keys: Shared, saver: Option<Sender<Order>>, saving: Option<JoinHandle<()>>, silent: HashMap<&'static str, bool>, /// Somebody asks for a place in the chip
    room: Option<Room>, /// All windows together may take this much memory
    most: usize, lightened: i64, /// Something was recorded since the last rest
    busy: bool }

impl Recorder {
    pub fn new(card: Card, to: Sender<Event>) -> Recorder {
        let keys = Shared::default();
        keys::watch(keys.clone(), to.clone());
        let (saver, orders) = channel::<Order>();
        let luid = card.luid;
        // One after the other, so that many at once don't slow down the games.
        let saving = std::thread::spawn(move || save_all(orders, luid));
        Recorder { card, to, wishes: None, watches: HashMap::new(), main: None, front: None, other: vec![], waiting: vec![], keys, saver: Some(saver), saving: Some(saving), silent: HashMap::new(), room: Room::new().ok(), most: memory(), lightened: 0, busy: true }
    }

    pub fn run(mut self, events: Receiver<Event>) {
        let mut next = Instant::now();
        loop {
            crate::beat();
            match events.recv_timeout(next.saturating_duration_since(Instant::now())) {
                Ok(Event::Picture(id)) => self.picture(id),
                Ok(Event::Wishes(wishes)) => { self.wishes = Some(wishes); self.tell_keys(); next = Instant::now() }
                Ok(Event::Windows(list)) => { self.windows(list); next = Instant::now() }
                Ok(Event::Pressed(window)) => self.pressed(window),
                Ok(Event::Picking(on)) => self.keys.lock().unwrap_or_else(PoisonError::into_inner).picking = on,
                Ok(Event::Auto { id, reason }) => self.auto(id, reason),
                Ok(Event::End) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            }
            if Instant::now() >= next { self.tick(); next = Instant::now() + if self.watches.values().all(|watch| watch.gone.is_some()) { Duration::from_secs(1) } else { TICK } }
        }
        // What just happened in a game is saved too, without the seconds after it.
        for waiting in std::mem::take(&mut self.waiting) { self.clip(waiting.id, Some(waiting.reason)) }
    }

    /// Nothing is recorded anymore, and the clips that wait are saved.
    fn end(&mut self) {
        self.watches.clear();
        BEAT.store(0, Ordering::Relaxed);
        self.saver = None;
        if let Some(saving) = self.saving.take() { _ = saving.join(); }
    }

    fn windows(&mut self, list: Vec<Window>) {
        for about in &list {
            match self.watches.get_mut(&about.id) {
                Some(watch) => { if watch.about.window != about.window { watch.stream = None } watch.about = about.clone(); watch.gone = None }
                None => { self.watches.insert(about.id, Watch::new(about.clone())); }
            }
        }
        for (id, watch) in &mut self.watches { if !list.iter().any(|about| about.id == *id) { watch.gone.get_or_insert(now()); } }
        self.tell_keys();
    }

    fn tell_keys(&self) {
        let windows = self.watches.values().map(|watch| watch.about.window).collect();
        let kept = self.last().is_some();
        let mut shared = self.keys.lock().unwrap_or_else(PoisonError::into_inner);
        *shared = Watched { keys: self.wishes.as_ref().map_or(vec![], |wishes| wishes.keys.clone()), windows, kept, picking: shared.picking };
    }

    /// The window that was played in last, while something of it is there.
    fn last(&self) -> Option<u32> { self.main.filter(|main| self.watches.get(main).is_some_and(|watch| watch.tape.first().is_some())) }

    fn picture(&mut self, id: u32) {
        let Some(watch) = self.watches.get_mut(&id) else { return };
        let Some(stream) = &mut watch.stream else { return };
        let done = stream.picture(&self.card, &mut watch.tape);
        watch.go_on();
        if let Err(error) = done { self.failed(id, error.into()) }
    }

    /// The clips that don't need the chip are still saved then.
    fn chip_works(&mut self) { if let Err(error) = unsafe { self.card.device.GetDeviceRemovedReason() } { trouble(error); self.end(); crate::end(CHIP_LOST) } }

    /// A clip or the editor needs a place in the chip. The window in the background that was not used for the longest time stops for a while.
    fn lend(&mut self, time: i64) {
        if !self.room.as_ref().is_some_and(Room::asked) { return }
        let main = self.main;
        let Some((_, watch)) = self.watches.iter_mut().filter(|(id, watch)| main != Some(**id) && watch.stream.is_some()).min_by_key(|(_, watch)| watch.played) else { return };
        watch.pause(&self.other, time);
        watch.again = time + LENT
    }

    fn failed(&mut self, id: u32, Refused { error, full }: Refused) {
        self.chip_works();
        // A chip can only make so many videos at once. The window that is played in comes first, and the one that was not used for the longest time has to wait.
        if full && let Some(last) = self.watches.iter().filter(|(other, watch)| **other != id && watch.stream.is_some()).min_by_key(|(_, watch)| watch.played).map(|(id, _)| *id) {
            let out = if self.main == Some(id) { last } else { id };
            if let Some(watch) = self.watches.get_mut(&out) { watch.pause(&self.other, now()); watch.again = now() + 60 * SECOND }
            return
        }
        let Some(watch) = self.watches.get_mut(&id) else { return };
        watch.pause(&self.other, now());
        watch.failed += 1;
        watch.again = now() + SECOND * [2, 5, 15, 60][watch.failed.min(4) as usize - 1];
        // A window that is being closed fails too, and that is no problem.
        if watch.failed == 2 { trouble(error) }
    }

    fn tick(&mut self) {
        let Some(wishes) = self.wishes.clone() else { return };
        let time = now();
        // A chip that is gone doesn't always say so by itself.
        if self.busy { self.chip_works() }
        self.lend(time);
        self.follow(time);
        for due in self.waiting.extract_if(.., |waiting| waiting.due <= time).collect::<Vec<_>>() { self.clip(due.id, Some(due.reason)) }

        let front = self.front.map(|(id, _)| id);
        // The window that is played in comes first.
        let mut all: Vec<u32> = self.watches.keys().copied().collect();
        all.sort_by_key(|id| self.main != Some(*id));
        for id in all {
            crate::beat();
            let main = self.main == Some(id);
            let Some(watch) = self.watches.get_mut(&id) else { continue };
            let auto = wishes.auto.filter(|_| watch.about.auto);
            let high = !wishes.keys.is_empty();
            let plan = if high { Some(Plan { high: wishes.high, fps: if main { wishes.fps } else { wishes.fps.min(CALM) }, top: wishes.fps }) } else { auto.map(|auto| Plan { high: auto.1, fps: CALM, top: CALM }) };
            let keep = SECOND * (if high { wishes.seconds } else { 0 }).max(auto.map_or(0, |auto| auto.0 + 3)) as i64 + 3 * SECOND;

            let visible = watch.gone.is_none() && !minimized(watch.handle());
            // The window that was played in last goes on while it is minimized. Nobody needs that of the others.
            let still = watch.gone.is_none() && !visible && main && high && watch.stream.is_some();
            if still { watch.still.get_or_insert(time); } else if visible { watch.still = None }
            if !visible { watch.shown = None } else if main && front == Some(id) { watch.shown = Some(time) } else { watch.shown.get_or_insert(if watch.told || watch.stopped.is_some() { time + SETTLED } else { time }); }

            // Stops when it can't be seen or nobody wants it, and starts again with the new wishes.
            if let Some(stream) = &mut watch.stream {
                // Without a whole picture nothing old can be forgotten, so a new video starts. What was heard stays.
                let stuffed = watch.tape.long() > keep + STUFFED && time - stream.since > STUFFED && watch.tape.whole().is_some_and(|whole| whole < time - keep);
                let done = plan.is_none_or(|plan| !still && (!visible || stuffed || !stream.follow(plan) || stream.outgrown(time)));
                if done && (!visible || plan.is_none()) { watch.pause(&self.other, time) } else if done { _ = stream.catch_up(&mut watch.tape); watch.go_on(); watch.stream = None }
            }
            if let Some(plan) = plan && watch.stream.is_none() && time >= watch.again && watch.shown.is_some_and(|since| time >= since) {
                match Stream::new(&self.card, id, watch.handle(), plan, self.to.clone()) { Ok(stream) => watch.stream = Some(stream), Err(refused) => { self.failed(id, refused); continue } }
            }

            if let Some(stream) = &mut watch.stream {
                let done = if still { stream.hold(&self.card) } else { Ok(()) }.and_then(|_| stream.catch_up(&mut watch.tape));
                let shown = stream.shown;
                watch.go_on();
                if let Err(error) = done { self.failed(id, error.into()); continue }
                if shown { watch.failed = 0 }
                if main { watch.played = time }
                if shown && main && !watch.told { watch.told = true; say(json!({ "say": "on", "id": id })) }
            }
            let keep = keep + watch.quiet(time);
            match watch.stopped { None => watch.forget_before(time - keep), Some(since) => if time - since > GONE && time - watch.played > away() { watch.forget() } }

            let heard = watch.stream.is_some() && (auto.is_some() || high && wishes.game);
            if heard && watch.sound.is_none() { watch.sound = Some(Sound::new(What::Game(id))) }
            if !heard { watch.sound = None } else if let Some(sound) = &mut watch.sound { sound.listen(keep) }
        }
        self.tidy((wishes.seconds as i64) * SECOND + SPARE);
        if time - self.lightened > SECOND { self.lightened = time; self.lighten() }
        let busy = self.watches.values().any(|watch| watch.stream.is_some());
        if std::mem::replace(&mut self.busy, busy) && !busy { self.card.rest() }

        self.listen(&wishes, time);
        let main = self.main;
        self.watches.retain(|id, watch| watch.gone.is_none_or(|since| time - since < GONE || main == Some(*id) && !wishes.keys.is_empty() && time - watch.played < away()));
        self.tell_keys();
        if self.main.is_some_and(|main| !self.watches.contains_key(&main)) { self.main = None }
    }

    /// Somebody who looks into many windows must not fill up the memory. What was left first is forgotten first.
    fn tidy(&mut self, most: i64) {
        let mut left: Vec<&mut Watch> = self.watches.values_mut().filter(|watch| watch.stopped.is_some() && watch.gone.is_none() && watch.tape.first().is_some()).collect();
        left.sort_by_key(|watch| -watch.played);
        let mut sum = 0;
        for watch in left { sum += watch.tape.last().unwrap_or(0) - watch.tape.first().unwrap_or(0); if sum > most { watch.forget() } }
    }

    /// Many windows with long clips must not fill up the memory. The ones that nobody played in for the longest time keep less then.
    fn lighten(&mut self) {
        let mut all: Vec<(usize, &mut Watch)> = self.watches.values_mut().map(|watch| (watch.tape.size(), watch)).collect();
        if all.iter().map(|(size, _)| size).sum::<usize>() <= self.most { return }
        all.sort_by_key(|(_, watch)| -watch.played);
        let mut left = self.most;
        for (size, watch) in all {
            if size > left && let Some(last) = watch.tape.last() { watch.forget_before(last - (watch.tape.long() as f64 * left as f64 / size as f64) as i64) }
            left = left.saturating_sub(size)
        }
    }

    /// Finds out which window is played in.
    fn follow(&mut self, time: i64) {
        let window = keys::front();
        let Some((id, _)) = self.watches.iter().find(|(_, watch)| watch.about.window == window && watch.gone.is_none()) else { self.front = None; return };
        let since = match self.front { Some((same, since)) if same == *id => since, _ => { self.front = Some((*id, time)); time } };
        // A game that is minimized or closed still counts, so that a window that is in front for a moment doesn't take its place.
        let free = self.main.and_then(|main| self.watches.get(&main)).is_none_or(|main| main.stream.is_none() && main.tape.first().is_none());
        let id = *id;
        if (free || time - since >= SWITCHED) && self.main != Some(id) { self.main = Some(id); if let Some(watch) = self.watches.get_mut(&id) && watch.failed == 0 { watch.again = 0 } }
    }

    /// The sounds that don't belong to a window. What the played game sounds like is left out of the rest, so that it isn't heard twice.
    fn listen(&mut self, wishes: &Wishes, time: i64) {
        let playing = self.main.filter(|main| !wishes.keys.is_empty() && self.watches.get(main).is_some_and(|watch| watch.stream.is_some()));
        let wanted: Vec<What> = playing.into_iter().flat_map(|main| [wishes.system.then_some(What::AllBut(main)), wishes.microphone.then_some(What::Microphone)]).flatten().collect();
        let keep = (wishes.seconds as i64 + 5) * SECOND + playing.and_then(|main| self.watches.get(&main)).map_or(0, |watch| watch.quiet(time));
        for what in &wanted { if !self.other.iter().any(|sound| sound.what == *what) { self.other.push(Sound::new(*what)) } }
        for sound in &mut self.other { if wanted.contains(&sound.what) { sound.listen(keep) } else { sound.rest() } }
        self.other.retain(|sound| wanted.contains(&sound.what) || sound.spans().last().is_some_and(|span| time - span.1 < keep));
        for (name, kind) in [("microphone", What::Microphone), ("system", What::AllBut(playing.unwrap_or(0)))] {
            let problem = self.other.iter().find(|sound| sound.what == kind).and_then(Sound::problem);
            if self.silent.insert(name, problem.is_some()) != Some(true) && let Some(problem) = problem { say(json!({ "say": "deaf", "what": name, "text": problem })) }
        }
    }

    /// Outside of Roblox the key is for the window that was played in last, also when that is minimized or closed.
    fn pressed(&mut self, window: isize) { if let Some(id) = self.watches.iter().find(|(_, watch)| watch.about.window == window).map(|(id, _)| *id).or_else(|| self.last()) && self.watches.get_mut(&id).is_some_and(|watch| watch.takes_press(now())) { self.clip(id, None) } }

    fn auto(&mut self, id: u32, reason: String) {
        let Some(watch) = self.watches.get(&id) else { return };
        let (Some((seconds, _)), true) = (self.wishes.as_ref().and_then(|wishes| wishes.auto), watch.about.auto) else { return };
        let time = now();
        // A minimized window shows nothing of what happened.
        if watch.still.or(watch.stopped).is_some_and(|stopped| watch.gone.is_none_or(|gone| gone - stopped > AFTER)) { return }
        // Being kicked and joining again is one thing that happened, not two.
        if self.waiting.iter().any(|waiting| waiting.id == id) || watch.clipped != i64::MIN && time - watch.clipped < seconds as i64 * SECOND { return }
        self.waiting.push(Waiting { id, reason, due: time + if watch.gone.is_some() { 0 } else { AFTER } });
    }

    fn clip(&mut self, id: u32, auto: Option<String>) {
        let (Some(wishes), Some(watch)) = (self.wishes.clone(), self.watches.get_mut(&id)) else { return };
        if let Some(stream) = &mut watch.stream { _ = stream.catch_up(&mut watch.tape); watch.go_on() }
        let Some(until) = watch.tape.last() else { return say(json!({ "say": "empty", "id": id, "auto": auto })) };
        let (seconds, limit) = match (&auto, wishes.auto) { (Some(_), Some((seconds, high))) => (seconds, Some(Limit { high })), _ => (wishes.seconds, None) };
        if auto.is_some() { watch.clipped = now() }

        let parts = watch.tape.cut(until - seconds as i64 * SECOND, until, limit.is_some());
        let from = parts.first().and_then(|part| part.pieces.front()).map_or(until, |piece| piece.time).max(until - seconds as i64 * SECOND);
        // A clip that is made by itself only has the sound of its game.
        let wanted = |heard: &Heard| match heard.what { What::Game(_) => auto.is_some() || wishes.game && !(heard.covered && wishes.system), _ if auto.is_some() => false, What::AllBut(_) => wishes.system, What::Microphone => wishes.microphone };
        let now = watch.heard(&self.other, until);
        // The times of one source have to follow each other.
        let sound = watch.before.iter().chain(&now).filter(|heard| wanted(heard)).map(|heard| (heard.what.name(), heard.packets.iter().cloned().collect())).collect();

        let job = Job { folder: wishes.folder, game: watch.about.game.clone(), parts, from, until, sound, limit };
        if let Some(saver) = &self.saver { _ = saver.send(Order { job, id, auto }); }
    }
}

/// Also when something went wrong
impl Drop for Recorder { fn drop(&mut self) { self.end() } }

/// A quarter of what the PC has
fn memory() -> usize {
    use windows::Win32::System::SystemInformation::*;
    #[cfg(debug_assertions)]
    if let Some(most) = std::env::var("CALIBURN_MEMORY").ok().and_then(|most| most.parse().ok()) { return most }
    let mut about = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    if unsafe { GlobalMemoryStatusEx(&mut about) }.is_err() { return 1 << 30 }
    (about.ullTotalPhys / 4).clamp(1 << 30, 8 << 30) as usize
}

fn save_all(orders: Receiver<Order>, luid: LUID) {
    unsafe {
        use windows::Win32::System::{Com::*, Threading::*};
        _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
    for Order { job, id, auto } in &orders {
        // The second connection to the chip is only open while it is needed.
        let (started, mut card) = (Instant::now(), None);
        crate::saving();
        let done = clip::save(job, &mut card, luid);
        drop(card);
        SAVING.store(0, Ordering::Relaxed);
        match done {
            Ok(saved) => say(json!({ "say": "saved", "id": id, "auto": auto, "file": saved.file, "seconds": saved.seconds, "size": saved.size, "again": saved.again, "took": started.elapsed().as_millis() as u64 })),
            Err(error) => say(json!({ "say": "lost", "id": id, "auto": auto, "text": error.message() })),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pressing_fast_makes_one_clip() {
        let window = || Watch::new(Window { id: 1, window: 1, game: String::new(), auto: true });
        let (mut first, mut second) = (window(), window());
        // A thousand presses in ten seconds
        let clips: Vec<i64> = (0..1000).map(|press| press * SECOND / 100).filter(|time| first.takes_press(*time)).collect();
        assert_eq!(clips, [0, 3 * SECOND, 6 * SECOND, 9 * SECOND]);
        assert!(second.takes_press(9 * SECOND), "another window has its own");
    }
}
