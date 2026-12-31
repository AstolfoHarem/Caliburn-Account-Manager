//! How long each account played the games in its game storage. It is counted in memory, and only written down when a game ends or the app closes.
use super::tools::{Json, Later, lock, now, pretty, same_text};
use super::{Out, game_store, history, log, paths, places};
use chrono::{Days, Local, NaiveDate, NaiveTime, TimeZone};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// So many days are kept one by one. Older ones are only part of the total.
const DAYS: u64 = 30;
/// More time between two looks means that the PC was asleep.
const STEP: Duration = Duration::from_secs(10);
/// So long it stays in an unknown place before Roblox is asked which game that belongs to.
const SETTLED: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 10 });
/// No number from a file is taken to be larger, in seconds.
const MOST: u64 = 10_000_000_000;

/// In seconds.
#[derive(Clone, Debug, Default, PartialEq)]
struct Time { before: u64, days: BTreeMap<NaiveDate, u64> }

impl Time {
    fn add(&mut self, day: NaiveDate, seconds: u64) { *self.days.entry(day).or_default() += seconds }

    /// Puts the days that are too old together.
    fn tidy(&mut self, today: NaiveDate) {
        let first = today - Days::new(DAYS - 1);
        while let Some(oldest) = self.days.first_entry().filter(|oldest| *oldest.key() < first) { self.before += oldest.remove() }
    }

    /// Today, 7 days, 30 days, total.
    fn view(&self, today: NaiveDate) -> Value {
        let last = |days: u64| self.days.range(today - Days::new(days - 1)..=today).map(|day| day.1).sum::<u64>();
        json!([last(1), last(7), last(DAYS), self.before + self.days.values().sum::<u64>()])
    }

    fn write(&self) -> Value { json!({ "before": self.before, "days": self.days.iter().map(|(day, seconds)| (day.to_string(), json!(seconds))).collect::<Map<_, _>>() }) }

    fn read(saved: &Value) -> Self {
        let seconds = |value: &Value| value.as_u64().unwrap_or(0).min(MOST);
        let days = saved["days"].as_object().into_iter().flatten().filter_map(|(day, time)| Some((day.parse().ok()?, seconds(time)))).collect();
        Time { before: seconds(&saved["before"]), days }
    }
}

/// By the id of the game in the game storage.
type Games = BTreeMap<String, Time>;

#[derive(Default)]
struct All {
    accounts: BTreeMap<String, Games>,
    /// The game that a place is part of, 0 when Roblox does not know it.
    places: BTreeMap<i64, i64>,
    /// Of removed accounts, because a removal can be undone.
    gone: HashMap<String, Games>,
}

static ALL: Mutex<Option<All>> = Mutex::new(None);
static CHANGED: AtomicBool = AtomicBool::new(false);
static SAVING: Mutex<()> = Mutex::new(());
static SAVE: Later = Later::new(save);

/// An account in a game. The time is what was not added yet.
#[derive(Clone)]
struct Session { account: String, place: i64, time: Duration, asked: bool }

#[derive(Default)]
struct Running { last: Option<Instant>, day: NaiveDate, until: i64, open: HashMap<u32, Session> }

/// Always locked before `ALL`.
static RUNNING: Mutex<Option<Running>> = Mutex::new(None);

fn file() -> std::path::PathBuf { paths::games().join("PlayTime.json") }

/// Read from the file when it is first needed.
fn with<T>(work: impl FnOnce(&mut All) -> T) -> T { work(lock(&ALL).get_or_insert_with(load)) }

fn load() -> All {
    let file = file();
    let mut all = All::default();

    if file.exists() {
        match paths::read_text(&file).ok().and_then(|text| serde_json::from_str::<Value>(&text).ok()) {
            Some(saved) => {
                all.accounts = parse(&saved);
                all.places = saved["places"].as_object().into_iter().flatten().filter_map(|(place, game)| Some((place.parse().ok()?, game.whole()?))).collect();
            }
            None => { log::warn("PlayTime.json could not be read"); std::fs::copy(&file, paths::with(&file, ".bak")).ok(); }
        }
    }

    for account in game_store::owners() { fill(&mut all, &account) }
    all
}

fn parse(saved: &Value) -> BTreeMap<String, Games> {
    let games = |games: &Value| games.as_object().into_iter().flatten().map(|(game, time)| (game.clone(), Time::read(time))).collect();
    saved["accounts"].as_object().into_iter().flatten().map(|(account, saved)| (account.clone(), games(saved))).collect()
}

/// The day of a moment, and when it ends.
fn day(at: i64) -> (NaiveDate, i64) {
    let day = Local.timestamp_millis_opt(at).single().unwrap_or_else(Local::now).date_naive();
    let end = (day + Days::new(1)).and_time(NaiveTime::MIN);
    // An hour that is skipped in spring
    let end = Local.from_local_datetime(&end).earliest().or_else(|| Local.from_local_datetime(&(end + chrono::Duration::hours(1))).earliest());
    (day, end.map_or(at + 3_600_000, |end| end.timestamp_millis()).max(at + 1000))
}

/// The saved games a place belongs to: by the place itself, by the game it is part of, or by the name.
fn matching(saved: &[game_store::Saved], place: i64, name: &str, places: &BTreeMap<i64, i64>) -> Vec<String> {
    let all = |fits: &dyn Fn(&game_store::Saved) -> bool| saved.iter().filter(|game| fits(game)).map(|game| game.id.clone()).collect::<Vec<_>>();
    let part_of = |place: i64| places.get(&place).copied().filter(|game| *game > 0);

    let mut found = if place > 0 { all(&|game| game.place == place) } else { vec![] };
    if found.is_empty() && let Some(known) = part_of(place) { found = all(&|game| part_of(game.place) == Some(known)) }
    if found.is_empty() && !name.is_empty() {
        let name = places::short(name);
        // Copies of a game can have the same name.
        let other = |game: i64| part_of(place).is_some() && part_of(game).is_some();
        found = all(&|game| !other(game.place) && same_text(&places::short(&game.name), &name))
    }
    found
}

/// What the history knows about games that were just saved.
fn fill(all: &mut All, account: &str) {
    let saved = game_store::saved(account);
    let times = all.accounts.get(account);
    let new: Vec<_> = saved.iter().map(|game| game.id.clone()).filter(|id| times.is_none_or(|times| !times.contains_key(id))).collect();
    if new.is_empty() { return }

    let times = all.accounts.entry(account.into()).or_default();
    for id in &new { times.insert(id.clone(), Time::default()); }

    for past in history::lasted(account) {
        for id in matching(&saved, past.place, &past.game, &all.places).iter().filter(|id| new.contains(id)) {
            let time = times.entry(id.clone()).or_default();
            let mut left = past.seconds.min(DAYS * 86_400);
            let mut at = past.at - left as i64 * 1000;
            while left > 0 {
                let (today, end) = day(at);
                let part = left.min(((end - at) as u64).div_ceil(1000));
                time.add(today, part);
                (left, at) = (left - part, at + part as i64 * 1000);
            }
        }
    }

    let today = day(now()).0;
    for id in &new { if let Some(time) = times.get_mut(id) { time.tidy(today) } }
    CHANGED.store(true, Ordering::Relaxed)
}

/// Adds the time of a session. Without a saved game it stays where it is.
fn put(all: &mut All, session: &mut Session, day: NaiveDate) -> bool {
    let seconds = session.time.as_secs();
    if seconds == 0 { return false }
    let name = places::known(session.place).and_then(|place| place.name).unwrap_or_default();
    let games = matching(&game_store::saved(&session.account), session.place, &name, &all.places);
    if games.is_empty() { return false }

    session.time -= Duration::from_secs(seconds);
    let times = all.accounts.entry(session.account.clone()).or_default();
    for game in games { let time = times.entry(game).or_default(); time.add(day, seconds); time.tidy(day) }
    CHANGED.store(true, Ordering::Relaxed);
    true
}

/// Adds what the open windows played until now.
fn catch_up(running: &mut Running) { if !running.open.is_empty() { with(|all| for session in running.open.values_mut() { put(all, session, running.day); }) } }
fn flush() { if let Some(running) = lock(&RUNNING).as_mut() { catch_up(running) } }

/// Midnight, or another time on the clock
fn turn_page(running: &mut Running, now: i64) { if now >= running.until || running.until - now > 26 * 3_600_000 { catch_up(running); (running.day, running.until) = day(now) } }

/// A window that is in its game since then, and counts from now on. The time until now counts too.
pub fn since(player: u32, account: &str, place: i64, at: i64) {
    let mut running = lock(&RUNNING);
    let running = running.get_or_insert_default();
    let now = now();
    turn_page(running, now);
    let mut at = at.min(now);
    // What was before midnight belongs to the days before.
    loop {
        let (date, end) = day(at);
        let mut part = Session { account: account.into(), place, time: Duration::from_millis((end.min(now) - at) as u64), asked: false };
        if end >= now { running.open.insert(player, part); return }
        with(|all| put(all, &mut part, date));
        at = end;
    }
}

/// Called every second with the windows that are in a game, and their places.
pub fn follow(playing: &[(u32, i64)], owner: impl Fn(u32) -> Option<String>) {
    let mut running = lock(&RUNNING);
    let running = running.get_or_insert_default();
    let step = running.last.replace(Instant::now()).map_or(Duration::ZERO, |last| last.elapsed()).min(STEP);
    if playing.is_empty() && running.open.is_empty() { return }

    turn_page(running, now());

    for (id, place) in playing {
        if let Some(session) = running.open.get_mut(id).filter(|session| session.place == *place) {
            session.time += step;
            if !session.asked && session.time >= SETTLED { session.asked = true; later(session.clone(), None) }
        }
    }

    let (today, before) = (running.day, running.open.len());
    running.open.retain(|id, session| {
        if playing.contains(&(*id, session.place)) { return true }
        if !with(|all| put(all, session, today)) && session.time.as_secs() > 0 { later(session.clone(), Some(today)) }
        false
    });
    // Also what was added while somebody looked at it.
    if running.open.len() < before && CHANGED.load(Ordering::Relaxed) { SAVE.after(3000) }

    for (id, place) in playing {
        if !running.open.contains_key(id) && let Some(account) = owner(*id) { running.open.insert(*id, Session { account, place: *place, time: Duration::ZERO, asked: false }); }
    }
}

/// Finds out which game a place belongs to, and adds the time of a session that is over.
fn later(mut session: Session, over: Option<NaiveDate>) {
    if game_store::saved(&session.account).is_empty() { return }
    std::thread::spawn(move || {
        if let Err(error) = learn(&session) { log::info(&format!("Play time: place {} is not known yet: {error}", session.place)) }
        if let Some(day) = over && with(|all| put(all, &mut session, day)) { SAVE.after(3000) }
    });
}

/// Asks Roblox once for each place, and only when the place itself is not saved.
fn learn(session: &Session) -> Out {
    let saved: Vec<_> = game_store::saved(&session.account).into_iter().map(|game| game.place).filter(|place| *place > 0).collect();
    if session.place <= 0 || saved.is_empty() || saved.contains(&session.place) { return Ok(()) }

    let part_of = |place: i64| -> Out<i64> {
        if let Some(game) = with(|all| all.places.get(&place).copied()) { return Ok(game) }
        let game = match places::known(place).map(|place| place.universe_id) { Some(game) if game > 0 => game, _ => places::universe(place)? };
        with(|all| all.places.insert(place, game));
        CHANGED.store(true, Ordering::Relaxed);
        Ok(game)
    };

    let game = part_of(session.place)?;
    if game > 0 { for place in saved { if part_of(place)? == game { break } } }
    Ok(())
}

/// The times of an account's games, up to now.
pub fn view(account: &str) -> Value {
    flush();
    let today = day(now()).0;
    with(|all| all.accounts.get(account).into_iter().flatten().map(|(game, time)| (game.clone(), time.view(today))).collect::<Map<_, _>>().into())
}

/// Starts again at 0.
pub fn reset(account: &str, game: &str) {
    flush();
    if with(|all| all.accounts.get_mut(account).and_then(|games| games.get_mut(game)).map(std::mem::take).is_some()) { CHANGED.store(true, Ordering::Relaxed); SAVE.after(300) }
}

/// The saved games of an account are different now.
pub fn changed(account: &str) {
    if let Some(running) = lock(&RUNNING).as_mut() { for session in running.open.values_mut().filter(|session| session.account == account) { session.asked = false } }
    let saved = game_store::saved(account);
    with(|all| {
        if let Some(games) = all.accounts.get_mut(account) {
            let before = games.len();
            games.retain(|id, _| saved.iter().any(|game| game.id == *id));
            if games.len() < before { CHANGED.store(true, Ordering::Relaxed) }
        }
        fill(all, account)
    });
    if CHANGED.load(Ordering::Relaxed) { SAVE.after(300) }
}

/// Of accounts that were removed.
pub fn take(accounts: &[String]) {
    flush();
    with(|all| for account in accounts { if let Some(games) = all.accounts.remove(account) { all.gone.insert(account.clone(), games); CHANGED.store(true, Ordering::Relaxed) } });
    if CHANGED.load(Ordering::Relaxed) { SAVE.after(300) }
}

/// Puts them back.
pub fn give_back(accounts: &[String]) {
    with(|all| for account in accounts { if let Some(games) = all.gone.remove(account) { all.accounts.entry(account.clone()).or_insert(games); CHANGED.store(true, Ordering::Relaxed) } });
    if CHANGED.load(Ordering::Relaxed) { SAVE.after(300) }
}

/// Everything, the way it is saved.
pub fn saved() -> Value {
    flush();
    with(|all| json!({
        "accounts": all.accounts.iter().filter(|(_, games)| !games.is_empty()).map(|(account, games)| (account.clone(), games.iter().map(|(game, time)| (game.clone(), time.write())).collect::<Map<_, _>>().into())).collect::<Map<_, Value>>(),
        "places": all.places.iter().map(|(place, game)| (place.to_string(), json!(game))).collect::<Map<_, _>>()
    }))
}

/// Adds the times of a backup, before the games themselves. A game that is here already keeps its own.
pub fn merge(saved: &Value) {
    with(|all| for (account, games) in parse(saved) { let here = all.accounts.entry(account).or_default(); for (game, time) in games { here.entry(game).or_insert(time); } });
    CHANGED.store(true, Ordering::Relaxed)
}
/// The games of the backup are here now.
pub fn merged() { for account in game_store::owners() { changed(&account) } }

fn save() {
    let _one = lock(&SAVING);
    if !CHANGED.swap(false, Ordering::Relaxed) { return }
    if let Err(error) = paths::write_safely(&file(), pretty(&saved()).as_bytes()) { CHANGED.store(true, Ordering::Relaxed); log::error("The play time could not be saved", &error) }
}

/// Writes down what was played until now, when the app closes.
pub fn finish() { flush(); save() }

#[cfg(test)]
pub mod checks {
    use super::*;

    /// As if the app was started again, without closing it properly.
    pub fn forget() { *lock(&RUNNING) = None; *lock(&ALL) = None; CHANGED.store(false, Ordering::Relaxed) }
    /// As if the window played for so much longer.
    pub fn pass(player: u32, seconds: u64) { if let Some(session) = lock(&RUNNING).as_mut().and_then(|running| running.open.get_mut(&player)) { session.time += Duration::from_secs(seconds) } }
    /// Moves everything that was played so many days back.
    pub fn sleep(days: u64) { flush(); with(|all| for time in all.accounts.values_mut().flat_map(|games| games.values_mut()) { time.days = std::mem::take(&mut time.days).into_iter().map(|(day, seconds)| (day - Days::new(days), seconds)).collect() }) }
    pub fn known() -> usize { with(|all| all.places.len()) }

    #[test]
    fn days() {
        let today = NaiveDate::from_ymd_opt(2026, 3, 10).unwrap();
        let mut time = Time::default();
        for back in 0..40 { time.add(today - Days::new(back), 10) }
        assert_eq!(time.view(today), json!([10, 70, 300, 400]));
        time.tidy(today);
        assert_eq!((time.days.len(), time.before, time.view(today)), (30, 100, json!([10, 70, 300, 400])));
        assert_eq!(time.view(today + Days::new(1)), json!([0, 60, 290, 400]));
        assert_eq!(Time::read(&time.write()), time);
        assert_eq!(Time::read(&json!({ "before": -5, "days": { "x": 3, "2026-03-10": "a" } })).view(today), json!([0, 0, 0, 0]));
    }

    #[test]
    fn midnight() {
        let at = Local.with_ymd_and_hms(2026, 6, 10, 23, 59, 0).unwrap().timestamp_millis();
        let (first, end) = day(at);
        assert_eq!((first.to_string().as_str(), end - at), ("2026-06-10", 60_000));
        assert_eq!(day(end).0, first + Days::new(1));
    }

    #[test]
    fn places_and_names() {
        let game = |id: &str, place: i64, name: &str| game_store::Saved { id: id.into(), place, name: name.into() };
        let saved = [game("a", 10, "Blox Fruits"), game("b", 20, "A Universal Time"), game("c", 0, "Blade Ball")];
        let places = BTreeMap::from([(10, 1), (11, 1), (20, 2), (30, 3), (40, 0)]);
        let found = |place: i64, name: &str| matching(&saved, place, name, &places).join(",");
        assert_eq!(["a", "a", "b"], [found(10, "").as_str(), &found(11, "Second Sea"), &found(20, "x")]);
        assert_eq!(["c", "b", ""], [found(99, "[UPD] Blade Ball").as_str(), &found(98, "a universal time"), &found(97, "Else")]);
        // The same name, but another game
        assert_eq!(["", "", ""], [found(30, "Blox Fruits").as_str(), &found(40, ""), &found(0, "")]);
    }
}
