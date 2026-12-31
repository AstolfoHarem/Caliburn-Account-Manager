//! Account Control: join the same server, follow one account, limit windows and relaunch.
use super::account::{Account, Session};
use super::accounts::{self, Login};
use super::destination::{Destination, place_in};
use super::players::Player;
use super::live::{self, Loss, Seen};
use super::presence::{self, Kind, Presence};
use super::tools::{Gate, lock, same_text};
use super::{Fail, Out, afk, in_use, launcher, local, log, multi_roblox, outside, paths, problem, settings, ui};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

static JOINING: Gate = Gate::new(1);
static FOLLOWING: AtomicBool = AtomicBool::new(false);
static RELAUNCHING: AtomicBool = AtomicBool::new(false);
/// The next time for the limits and for following.
static NEXT: Mutex<[Option<Instant>; 2]> = Mutex::new([None; 2]);
/// Windows that were minimized after joining, or were open before that was turned on. Each one only once, so it can be opened again.
static MINIMIZED: Mutex<Vec<u32>> = Mutex::new(vec![]);
/// The account that is followed and the server it was in.
static FOLLOWED: Mutex<(String, Option<Presence>)> = Mutex::new((String::new(), None));
/// When Roblox can be asked about the followed account again.
static NEXT_QUESTION: Mutex<Option<Instant>> = Mutex::new(None);
static LAST_STATUS: Mutex<String> = Mutex::new(String::new());
static LAST_RELAUNCH: Mutex<String> = Mutex::new(String::new());

fn get(name: &str) -> String { settings::get("AccountControl", name) }
fn on(name: &str) -> bool { settings::on("AccountControl", name) }

fn status(text: &str) {
    { let mut last = lock(&LAST_STATUS); if *last == text { return } *last = text.into(); }
    ui::push("control", json!({ "status": text }));
}

fn targets(list: &str, source: Option<&Account>) -> Vec<Login> {
    let picked = get(list);
    let ids: HashSet<_> = picked.split(',').collect();
    accounts::all().into_iter().filter(|account| ids.contains(account.id().as_str()) && source.is_none_or(|source| source.user_id != account.user_id)).collect()
}

// Which server

/// What the window of an account on this PC says: the server it is in, or that it is in none. Nothing when only Roblox can know.
fn here(account: &Account) -> Option<Option<Presence>> {
    match live::seen(account)? {
        (Seen::InGame, place, job) if place > 0 => Some(Some(Presence { user: account.user_id, kind: Kind::InGame, text: None, place: Some(place), job: Some(job) })),
        (Seen::Out | Seen::Loading, ..) => Some(None),
        _ => None,
    }
}

/// The game an account is in on this PC, for the dot in the list. Costs no question to Roblox.
pub fn playing(account: &Account) -> Option<Presence> {
    let mut found = here(account)??;
    found.text = found.place.and_then(live::known_name);
    Some(found)
}

/// Where accounts of this PC are playing. Their windows tell it right away, and so do their logs.
/// Roblox is asked once for all the others. A single one is asked about itself, since its privacy settings may hide it from others.
pub fn find(accounts: &[Login]) -> Out<HashMap<i64, Presence>> {
    let (mut found, mut open) = (HashMap::new(), vec![]);
    for account in accounts { match here(account) { Some(Some(presence)) => { found.insert(account.user_id, presence); } Some(None) => {} None => open.push(account) } }

    let running: Vec<_> = open.iter().filter(|account| launcher::running(account)).map(|account| account.user_id).collect();
    found.extend(from_logs(&running));
    open.retain(|account| !found.contains_key(&account.user_id) && account.session() != Session::Expired);

    match open[..] {
        [] => {}
        [account] => found.extend(presence::of(account.user_id, Some(account))?.map(|own| (account.user_id, own))),
        _ => found.extend(presence::get(&open.iter().map(|account| account.user_id).collect::<Vec<_>>(), None)?),
    }

    Ok(found)
}

/// Opens a file that Roblox still writes to.
pub fn open_log(file: &Path) -> std::io::Result<File> { File::options().read(true).share_mode(7).open(file) }

/// The lines of a log. Bytes that are no text do not end it.
pub fn lines(file: &Path) -> impl Iterator<Item = String> {
    let mut reader = open_log(file).ok().map(BufReader::new);
    std::iter::from_fn(move || {
        let mut line = vec![];
        let count = reader.as_mut()?.read_until(b'\n', &mut line).ok()?;
        (count > 0).then(|| String::from_utf8_lossy(&line).trim_end().to_string())
    })
}

/// The newest player logs first.
fn logs() -> Vec<std::path::PathBuf> {
    let mut logs: Vec<_> = player_logs().into_iter().filter_map(|file| Some((std::fs::metadata(&file).ok()?.modified().ok()?, file))).collect();
    logs.sort_by(|one, other| other.0.cmp(&one.0));
    logs.into_iter().map(|log| log.1).take(64).collect()
}

pub fn player_logs() -> Vec<std::path::PathBuf> {
    let files = std::fs::read_dir(paths::roblox_data().join("logs")).into_iter().flatten().flatten().map(|entry| entry.path());
    files.filter(|file| { let name = paths::file_name(file); name.contains("_Player_") && name.ends_with("_last.log") }).collect()
}

/// How far a log was read, the server it was in then, and who was there.
#[derive(Default)]
struct Read { end: u64, server: Option<(i64, String)>, inside: HashMap<i64, (i64, String)> }

/// Logs grow to many megabytes, so only what is new since the last time is read.
static READ: Mutex<Option<HashMap<PathBuf, Read>>> = Mutex::new(None);

impl Read {
    fn go_on(&mut self, log: &Path) -> std::io::Result<()> {
        let mut file = open_log(log)?;
        let length = file.metadata()?.len();
        if length < self.end { *self = Read::default() }
        if length == self.end { return Ok(()) }
        file.seek(SeekFrom::Start(self.end))?;

        let (mut reader, mut line) = (BufReader::with_capacity(128 * 1024, file), vec![]);
        loop {
            line.clear();
            let count = reader.read_until(b'\n', &mut line)?;
            // The last line may still be written.
            if count == 0 || line.last() != Some(&b'\n') { return Ok(()) }
            self.end += count as u64;
            self.line(String::from_utf8_lossy(&line).trim_end());
        }
    }

    fn line(&mut self, line: &str) {
        if let Some(join) = regex!("! Joining game '([0-9a-fA-F-]{36})' place ([0-9]+)").captures(line) { self.server = join[2].parse().ok().map(|place| (place, join[1].to_string())); return }
        if self.server.is_none() { return }

        if let Some(user) = user_in(line) { if let Some(server) = &self.server { self.inside.insert(user, server.clone()); } return }
        if line.contains("returnToLuaApp") || line.contains("[FLog::Network]") && Loss::read(line).is_some() { self.server = None; self.inside.clear() }
    }
}

/// The servers these users are in, as the logs of Roblox say.
pub fn from_logs(users: &[i64]) -> HashMap<i64, Presence> {
    let mut found = HashMap::new();
    if users.is_empty() { return found }

    let logs = logs();
    let mut read = lock(&READ);
    let read = read.get_or_insert_default();
    read.retain(|log, _| logs.contains(log));

    for log in logs {
        if users.iter().all(|user| found.contains_key(user)) { break }
        let known = read.entry(log.clone()).or_default();
        if let Err(error) = known.go_on(&log) { log::warn(&format!("{} could not be read: {error}", paths::file_name(&log))) }

        for user in users {
            if let Some((place, job)) = known.inside.get(user) { found.entry(*user).or_insert_with(|| Presence { user: *user, kind: Kind::InGame, text: None, place: Some(*place), job: Some(job.clone()) }); }
        }
    }

    found
}

pub fn user_in(line: &str) -> Option<i64> { regex!(r"(?i)userid:(\d+)").captures(line)?[1].parse().ok() }

/// The accounts that are in a server others could join. Going back and forth between the pages asks only once.
/// The picked one is also asked about itself when nobody else can see where it is.
pub fn sources(picked: &str) -> Out<Value> {
    struct Last { time: Instant, rows: Vec<Value>, asked: HashSet<String> }
    static LAST: Mutex<Option<Last>> = Mutex::new(None);

    // Whoever comes second waits for the answer of the first.
    let mut last = lock(&LAST);
    if last.as_ref().is_none_or(|last| last.time.elapsed() >= Duration::from_secs(20)) { *last = None }
    let last = match &mut *last { Some(last) => last, none => none.insert(Last { rows: look_for_sources(accounts::all())?, time: Instant::now(), asked: HashSet::new() }) };

    if let Some(account) = accounts::find(picked) && !last.rows.iter().any(|row| row["id"] == picked) && last.asked.insert(picked.into()) { last.rows.extend(look_for_sources(vec![account])?) }
    Ok(last.rows.clone().into())
}

fn look_for_sources(mut accounts: Vec<Login>) -> Out<Vec<Value>> {
    let found = find(&accounts)?;
    accounts.retain(|account| found.get(&account.user_id).is_some_and(Presence::joinable));
    accounts.sort_by(|one, other| local::compare(&one.username(), &other.username()));

    Ok(accounts.iter().filter_map(|account| {
        let mut now = found.get(&account.user_id)?.clone();
        let view = json!({ "id": account.id(), "place": now.place.map(|place| place.to_string()), "job": now.job });

        account.edit(|data| {
            if now.text.is_none() { now.text = data.presence.as_ref().filter(|old| old.place == now.place).and_then(|old| old.text.clone()) }
            data.presence = Some(now);
        });
        accounts::changed(account.user_id);
        Some(view)
    }).collect())
}

// Join the same server

pub fn join_source() -> Out<Value> {
    let source = accounts::need(&get("SyncSource"))?;
    let targets = targets("SyncTargets", Some(&source));
    if targets.is_empty() { return problem("Pick the accounts that should join") }
    check_multi()?;

    let server = find(std::slice::from_ref(&source))?.remove(&source.user_id).filter(Presence::joinable);
    let Some(server) = server else { return problem(format!("{} is not in a server others can join", source.username())) };

    let _one = JOINING.enter();
    send(&targets, &server)
}

fn check_multi() -> Out {
    if !settings::on("General", "EnableMultiRbx") { return problem("Turn on Multi Roblox in Settings first") }
    if !multi_roblox::update() { return problem(format!("Multi Roblox is not on. {}", multi_roblox::reason())) }
    Ok(())
}

fn send(targets: &[Login], server: &Presence) -> Out<Value> {
    let destination = Destination { place: server.place.unwrap_or(0), job: server.job.clone().unwrap_or_default(), ..Default::default() };
    let result = Mutex::new((0, vec![])); // how many started, and what went wrong
    let order: Vec<_> = targets.iter().enumerate().collect();

    // Half a second apart: Windows drops links that arrive all at once.
    super::tools::together(&order, |(index, account)| -> Out {
        std::thread::sleep(Duration::from_millis(500) * *index as u32);
        let problem = match launcher::launch(account, &destination, false) { Ok(()) => None, Err(Fail::Problem(text)) => Some(text), Err(error) => return Err(error) };

        let finished = {
            let mut result = lock(&result);
            match problem { None => result.0 += 1, Some(text) => result.1.push(json!({ "id": account.id(), "user": account.username(), "problem": text })) }
            result.0 + result.1.len()
        };
        status(&format!("Sent {finished} of {}", targets.len()));
        Ok(())
    }).into_iter().collect::<Out<Vec<_>>>()?;

    let (started, failed) = &*lock(&result);
    Ok(json!({ "started": started, "failed": failed }))
}

// Timers

/// Called every second.
pub fn tick(players: &[Arc<Player>]) {
    in_use::look(players, super::players::in_front());
    if due(0, 2) { limit(players) }
    minimize_joined(players);

    if due(1, 2) {
        if !on("PersistenceFollow") { lock(&FOLLOWED).1 = None } else { alone("Follow", &FOLLOWING, follow) }
    }

    look_who_is_gone(players);
}

fn due(which: usize, seconds: u64) -> bool {
    let next = &mut lock(&NEXT)[which];
    if next.is_some_and(|next| Instant::now() < next) { return false }
    *next = Some(Instant::now() + Duration::from_secs(seconds));
    true
}

/// Runs in the background, unless it still runs from the last time.
fn alone(name: &str, busy: &'static AtomicBool, work: impl FnOnce() -> Out + Send + 'static) {
    if busy.swap(true, Ordering::AcqRel) { return }
    ui::background(name, move || { let result = ui::guarded(work); busy.store(false, Ordering::Release); result });
}

/// Accounts with this field are minimized once they are in a game.
pub const MINIMIZES: &str = "MinimizeJoined";
/// Whether a window is minimized once it is in its game. One that was opened without this app takes what counts for the others when its account has no settings of its own.
pub fn minimizes(player: &Player) -> bool {
    if !on("MinimizePicked") || !player.obeys() { return false }
    let account = player.account();
    let picked = |account: &Account| !account.field(MINIMIZES).is_empty();
    if account.as_deref().is_some_and(picked) { return true }
    player.outside() && !account.is_some_and(|account| accounts::has_own(&account)) && { let all = accounts::all(); if all.is_empty() { on(FOR_NEW) } else { all.iter().any(|account| picked(account)) } }
}
/// On when it was turned on for everyone. Whoever is added later gets it too.
const FOR_NEW: &str = "MinimizeNew";
pub fn welcome(account: &Account) { if on(FOR_NEW) && !accounts::has_own(account) { account.edit(|data| data.set_field(MINIMIZES, "true")); } }

/// Whether a Roblox is in its game. Without a log to read it takes a minute.
pub fn joined(player: &Player) -> bool { match live::phase_of(player.id) { Some(live::Phase::Playing) => true, Some(live::Phase::Starting) | None => player.seconds() > 60.0, _ => false } }

/// Minimizes every window nobody is using.
pub fn keep_minimized(players: &[Arc<Player>]) { for player in players { if !player.is_minimized() && player.obeys() && !in_use::using(player.id) && player.minimize() { in_use::minimized(player.id) } } }

/// Minimizes a Roblox once it is in its game.
fn minimize_joined(players: &[Arc<Player>]) {
    if super::stage::peeking() || afk::pressing() { return }
    let mut done = lock(&MINIMIZED);
    done.retain(|id| players.iter().any(|player| player.id == *id));
    for player in players.iter().filter(|player| !player.tray) {
        if done.contains(&player.id) { continue }
        // Without an answer it is not over yet.
        if !player.obeys() || !joined(player) || player.window().is_none() { continue }
        if minimizes(player) {
            // Whoever plays in it already keeps it open. It is minimized once they are done.
            if in_use::using(player.id) { continue }
            super::stage::shrink(player, players);
            if player.minimize() { in_use::minimized(player.id) }
        }
        done.push(player.id)
    }
}

pub fn limit(players: &[Arc<Player>]) {
    if on("AutoMinimize") && !super::stage::peeking() && !afk::pressing() { keep_minimized(players) }

    let limit = settings::number("AccountControl", "MaximumInstances", 0.0, 100.0) as usize;

    if on("AutoCloseExcess") && limit > 0 {
        let mut newest: Vec<_> = players.iter().filter(|player| player.obeys()).cloned().collect();
        newest.sort_by_key(|player| std::cmp::Reverse(player.started));
        for player in newest.iter().take(newest.len().saturating_sub(limit)) { player.kill(&format!("more than {limit} windows")) }
    }
}

/// Where the followed account is. Its window on this PC costs nothing to look at. When it plays somewhere else only Roblox knows, which is asked every ten seconds.
fn followed(source: &Login) -> Out<Option<Option<Presence>>> {
    if let Some(known) = here(source) { return Ok(Some(known)) }

    {
        let mut next = lock(&NEXT_QUESTION);
        if next.is_some_and(|next| Instant::now() < next) { return Ok(None) }
        *next = Some(Instant::now() + Duration::from_secs(10));
    }

    if launcher::running(source) && let Some(presence) = from_logs(&[source.user_id]).remove(&source.user_id) { return Ok(Some(Some(presence))) }
    let (mut found, trouble) = presence::look(&[source.user_id], Some(source), true)?;
    Ok(if trouble.is_some() { None } else { Some(found.remove(&source.user_id).filter(Presence::joinable)) })
}

/// Sends the picked accounts along whenever the source account changes servers.
fn follow() -> Out {
    let Some(source) = accounts::find(&get("SyncSource")) else { status("Pick an account to follow"); return Ok(()) };
    { let mut followed = lock(&FOLLOWED); if followed.0 != source.id() { *followed = (source.id(), None); *lock(&NEXT_QUESTION) = None } }

    // Without an answer nothing changes.
    let Some(server) = followed(&source)? else { return Ok(()) };
    let Some(server) = server else { status(&format!("Waiting for {} to join a server", source.username())); return Ok(()) };

    let last = lock(&FOLLOWED).1.clone();
    let keep = |server: &Presence| lock(&FOLLOWED).1 = Some(server.clone());
    let Some(last) = last else { keep(&server); status(&format!("Following {}", source.username())); return Ok(()) };
    if last.place == server.place && same_text(&last.job.unwrap_or_default(), server.job.as_deref().unwrap_or_default()) { return Ok(()) }

    let mut targets = targets("SyncTargets", Some(&source));
    if targets.is_empty() { keep(&server); status("No accounts are picked to follow"); return Ok(()) }
    let open = super::players::all();
    targets.retain(|account| !lock(&ENDED).contains(&account.user_id) && !outside::own(&open, account));
    if targets.is_empty() { keep(&server); return Ok(()) }

    let Some(_one) = JOINING.try_enter() else { return Ok(()) };

    let moved = || -> Out {
        check_multi()?;
        keep(&server);
        log::info(&format!("{} moved to place {}, sending {}", source.username(), server.place.unwrap_or(0), targets.len()));
        send(&targets, &server)?;
        status(&format!("{} moved. Sent {}", source.username(), ui::plural(targets.len(), "account")));
        Ok(())
    };

    match moved() { Err(Fail::Problem(text)) => { status(&text); Ok(()) } done => done }
}

// Relaunch

/// An account that is out of its game: since when, when the next try may be, how often Roblox gave no answer, and why the last try did not work.
#[derive(Default)]
struct Gone { since: Option<Instant>, next: Option<Instant>, elsewhere: bool, unanswered: u32, trouble: String }

static GONE: Mutex<Option<HashMap<i64, Gone>>> = Mutex::new(None);

/// Accounts that were closed with a button of this app. They stay closed until someone starts them again.
pub static CLOSED: Mutex<Option<HashMap<i64, Instant>>> = Mutex::new(None);

pub fn stay_closed(players: &[Arc<Player>]) { for player in players { if let Some(account) = player.account() { lock(&CLOSED).get_or_insert_default().insert(account.user_id, Instant::now()); } } }
/// Closed by the timer: these also do not follow anyone until they are started again.
static ENDED: Mutex<Vec<i64>> = Mutex::new(vec![]);
pub fn leave_closed(users: &HashSet<i64>) {
    lock(&CLOSED).get_or_insert_default().extend(users.iter().map(|user| (*user, Instant::now())));
    let mut ended = lock(&ENDED);
    for user in users { if !ended.contains(user) { ended.push(*user) } }
}

pub fn wanted(user: i64) { if let Some(closed) = lock(&CLOSED).as_mut() { closed.remove(&user); } lock(&ENDED).retain(|ended| *ended != user) }

fn tell(text: &str) {
    { let mut last = lock(&LAST_RELAUNCH); if *last == text { return } *last = text.into(); }
    ui::push("control", json!({ "relaunch": text }));
}

/// Watches the windows of the picked accounts. Nothing is asked or started before an account is out of its game for a while:
/// it may only change servers, and one that shuts down needs a moment before a new one takes its place.
fn look_who_is_gone(players: &[Arc<Player>]) {
    if !on("AutoRelaunch") { *lock(&GONE) = None; *lock(&CLOSED) = None; lock(&LAST_RELAUNCH).clear(); return }
    if RELAUNCHING.load(Ordering::Acquire) { return }
    if place_in(&get("RelaunchPlaceId")).is_none() { return tell("Enter a Place ID to relaunch into") }

    let accounts = targets("RelaunchTargets", None);
    if accounts.is_empty() { return tell("Pick the accounts to relaunch") }

    let wait = Duration::from_secs_f64(settings::number("AccountControl", "RelaunchWait", 5.0, 3600.0));
    let now = Instant::now();
    let (mut due, mut waiting, mut loading, mut signed_out, mut shut) = (vec![], vec![], false, None, None);

    {
        let mut gone = lock(&GONE);
        let gone = gone.get_or_insert_default();
        gone.retain(|user, _| accounts.iter().any(|account| account.user_id == *user));
        let mut closed = lock(&CLOSED);
        let closed = closed.get_or_insert_default();
        closed.retain(|user, _| accounts.iter().any(|account| account.user_id == *user));

        for account in accounts {
            let entry = gone.entry(account.user_id).or_default();

            let inside = match live::seen(&account).map(|seen| seen.0) {
                Some(Seen::InGame) => true,
                Some(Seen::Loading) => { loading = true; true }
                Some(Seen::Out | Seen::Unsure) => false,
                None => { let starting = launcher::just_started(&account); loading |= starting; starting }
            };
            let back = live::coming_back(account.user_id);
            loading |= back;

            if let Some(time) = closed.get(&account.user_id) {
                // In a game again without this app
                if inside && time.elapsed() > Duration::from_secs(10) { closed.remove(&account.user_id); } else { *entry = Gone::default(); shut = Some(account); continue }
            }
            // It is open without this app, so it stays the way it is.
            if !inside && outside::own(players, &account) { *entry = Gone::default(); loading = true; continue }
            if inside || back || account.expired() {
                *entry = Gone { next: entry.next, ..Default::default() };
                if !inside && !back { signed_out = Some(account) }
                continue;
            }

            let since = *entry.since.get_or_insert(now);
            let time = entry.next.map_or(since + wait, |next| next.max(since + wait));
            if time <= now { due.push(account) } else if !entry.elsewhere { waiting.push((time, entry.trouble.clone(), account)) }
        }
    }

    // One at a time: not while others are started or a key is pressed.
    if !due.is_empty() { if !launcher::busy() && !afk::pressing() { alone("Relaunch", &RELAUNCHING, move || relaunch(&due)) } return }

    if let Some((time, trouble, account)) = waiting.iter().min_by_key(|waiting| waiting.0) {
        let seconds = time.duration_since(now).as_secs() + 1;
        tell(&if !trouble.is_empty() { format!("{trouble}, next try in {seconds} s") } else if waiting.len() == 1 { format!("{} starts again in {seconds} s", live::shown(account)) } else { format!("{} start again, the next one in {seconds} s", ui::plural(waiting.len(), "account")) });
    } else if let Some(account) = signed_out { tell(&format!("{} is signed out. Log in again to use it", live::shown(&account)))
    } else if let Some(account) = shut { tell(&format!("{} stays closed", live::shown(&account)))
    } else if !loading { tell("Everyone is in a game") }
}

/// Starts accounts that are out of their game, unless Roblox says that they play on another device.
fn relaunch(accounts: &[Login]) -> Out {
    let delay = Duration::from_secs_f64(settings::number("AccountControl", "RelaunchDelay", 10.0, 3600.0));
    let long = delay.max(Duration::from_secs(60));
    let note = |account: &Login, change: &dyn Fn(&mut Gone)| if let Some(gone) = lock(&GONE).as_mut() { change(gone.entry(account.user_id).or_default()) };
    // Whatever goes wrong from here on, it is not tried again right away.
    for account in accounts { note(account, &|gone| gone.next = Some(Instant::now() + long)) }

    let destination = match Destination::parse(&get("RelaunchPlaceId"), &get("RelaunchJobId"), None) {
        Err(Fail::Problem(text)) => { for account in accounts { note(account, &|gone| gone.trouble = text.clone()) } return Ok(()) }
        destination => destination?,
    };
    let in_game = |found: &HashMap<i64, Presence>, account: &Login| found.get(&account.user_id).is_some_and(|presence| presence.kind == Kind::InGame);

    // One question for everyone. What privacy settings hide in it, only the account itself is told.
    let found = if accounts.len() > 1 { presence::look(&accounts.iter().map(|account| account.user_id).collect::<Vec<_>>(), None, true)?.0 } else { HashMap::new() };
    let mut started = 0;

    for account in accounts {
        if !on("AutoRelaunch") { return Ok(()) }
        // Closed on purpose in the meantime
        let stays = || lock(&CLOSED).as_ref().is_some_and(|closed| closed.contains_key(&account.user_id));
        if stays() { continue }

        let mut elsewhere = in_game(&found, account);
        if !elsewhere {
            let (own, trouble) = presence::look(&[account.user_id], Some(account), true)?;
            elsewhere = in_game(&own, account);

            // Without an answer it could be in a game. After a few times without one it is started anyway, but not without internet.
            if let Some(reply) = trouble {
                let mut tries = 0;
                if let Some(gone) = lock(&GONE).as_mut() { let gone = gone.entry(account.user_id).or_default(); gone.unanswered += 1; tries = gone.unanswered }
                if reply.offline() || tries < 3 { note(account, &|gone| (gone.next, gone.trouble) = (Some(Instant::now() + long), "Roblox does not answer".into())); continue }
            }
        }

        note(account, &|gone| *gone = Gone { since: gone.since, next: Some(Instant::now() + if elsewhere { long } else { delay }), elsewhere, ..Default::default() });
        if elsewhere { continue }

        if started > 0 { std::thread::sleep(Duration::from_secs_f64(settings::number("General", "AccountJoinDelay", 0.0, 3600.0))) }
        if stays() || outside::own(&super::players::all(), account) { continue }
        match launcher::launch(account, &destination, true) { Ok(()) => started += 1, Err(Fail::Problem(text)) => { log::warn(&text); note(account, &|gone| gone.trouble = text.clone()) } Err(error) => return Err(error) }
    }

    if started > 0 { tell(&format!("Relaunched {} at {}", ui::plural(started, "account"), local::clock())) }
    Ok(())
}
