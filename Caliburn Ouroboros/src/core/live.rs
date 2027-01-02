//! What every open Roblox is doing, read from its log: which game, which server, and why it ended.
//! Brings accounts back after a disconnect or a kick.
use super::account::Account;
use super::accounts::{self, Login};
use super::destination::Destination;
use super::http::Ask;
use super::players::{self, Player};
use super::tools::{Json, lines_with, lock, now, pause, reading_time};
use super::watcher::Follower;
use super::{Fail, Out, afk, clipping, discord, history, in_use, launcher, log, places, playtime, power, problem, servers, settings, stage, ui};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Accounts with this field are brought back. The others stay where they are.
pub const COMES_BACK: &str = "Rejoin";
/// After this long in a game the tries count from the beginning again.
const SETTLED: Duration = Duration::from_secs(600);
/// How long a new window may take to get into the game.
const PATIENCE: Duration = Duration::from_secs(150);
/// After this long in the menu the game counts as left.
const AWAY: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase { Starting, Menu, Joining, Playing, Lost }

/// Why a game ended.
#[derive(Clone, Debug, PartialEq)]
pub struct Loss { pub code: u32, pub text: String }

impl Loss {
    /// The numbers are the ones Roblox shows in its error window.
    fn of(code: u32) -> Self {
        Loss { code, text: match code {
            1 => "Roblox crashed",
            264 | 273 => "The account joined from another device",
            266 | 290 | 298 => "The server stopped answering",
            267 => "Kicked by the game",
            274 | 275 => "Down for maintenance",
            277 | 279 | 296 | 297 | 1024..=1030 => "Lost the connection",
            278 => "Kicked for being idle",
            280 => "Roblox needs an update",
            282 => "This connection is blocked",
            285 => "Left the game",
            286 => "Removed from the private server",
            287 => "The game was taken down",
            288 => "The server shut down",
            289 | 292 => "The server ran out of memory",
            _ => return Loss { code, text: format!("Disconnected ({code})") },
        }.into() }
    }

    /// Reads it from a line of a log. Leaving for another part of the same game is none.
    pub fn read(line: &str) -> Option<Self> {
        if let Some(found) = regex!(r"\[FLog::Network\] Sending disconnect with reason: (\d+)").captures(line) { return Some(Loss::of(found[1].parse().ok()?)) }

        let found = regex!(r"\[FLog::Network\] (?:Client has been disconnected|Lost connection) with reason ?: *(.+)$").captures(line)?;
        let (text, small) = (found[1].trim(), found[1].to_lowercase());
        if let Ok(code) = text.parse() { return Some(Loss::of(code)) }
        let has = |words: &[&str]| words.iter().any(|word| small.contains(word));

        if has(&["teleport"]) { return None }
        let code = if has(&["same account", "different device", "another device"]) { 264 }
            else if has(&["idle"]) { 278 }
            else if has(&["shut down", "shutdown"]) { 288 }
            else if has(&["lost connection", "internet connection", "timed out", "timeout"]) { 277 }
            else if has(&["client request", "clientrequest", "user left"]) { 285 }
            else { return Some(Loss { code: 267, text: format!("Kicked: {}", text.chars().take(160).collect::<String>()) }) };
        Some(Loss::of(code))
    }

    /// Which kind of automatic clip this is, by the name of its setting. Nothing for leaving by hand.
    pub fn event(&self) -> Option<&'static str> {
        Some(match self.code { 285 => return None, 1 => "Crash", 267 | 268 | 286 | 600 => "Kick", 278 => "Idle", 274 | 275 | 280 | 287 | 288 | 289 | 292 => "Shutdown", _ => "Disconnect" })
    }

    /// Whether joining again can work. Not after leaving, after a ban, or when the account plays somewhere else now.
    pub fn can_return(&self) -> bool { !matches!(self.code, 264 | 270 | 273 | 276 | 281 | 282 | 285 | 287 | 293..=295) && !regex!(r"(?i)\bbann?ed\b").is_match(&self.text) }
}

/// One window and what its log said last.
struct Live {
    player: Arc<Player>,
    log: Follower,
    phase: Phase,
    place: i64,
    job: String,
    since: Instant,
    loss: Option<Loss>,
    /// Was open before the app, so its past is no news.
    old: bool,
    /// It was open before the app, and its log was not read to the end yet. What that says is not how it is now.
    behind: bool,
    /// The processor time at the last look, for the share it uses.
    used: Option<(u64, Instant)>,
    /// The game it was in last, until it joins one again.
    been: i64,
    /// Its log just said who joined.
    said: Option<i64>,
    /// What the list shows: who it is, and whether they are in a game.
    shown: (i64, bool),
}

#[derive(Debug, PartialEq)]
enum News { Opened, Joining, /** The same game once more, without the app */ Again, Joined, Left, Lost(Loss), Closed }

impl Live {
    fn new(player: Arc<Player>, old: bool) -> Self { Live { log: Follower::new(player.clone()), player, phase: Phase::Starting, place: 0, job: String::new(), since: Instant::now(), loss: None, old, behind: false, used: None, been: 0, said: None, shown: (0, false) } }

    fn turn(&mut self, phase: Phase) { if self.phase != phase { self.phase = phase; self.since = Instant::now(); } }

    /// What it is doing now, as far as that is known.
    fn now(&self) -> Phase { if self.behind { Phase::Starting } else { self.phase } }

    /// What an old window did before can take several looks.
    fn read(&mut self, until: Instant) -> Vec<News> {
        let mut news = vec![];
        let mut some = std::mem::take(&mut self.behind);

        while let Some(text) = self.log.read() {
            some = true;
            // Most lines are about other things.
            for line in lines_with(&text, regex!(r"! Joining game|\[FLog::Network\]|game_join_loadtime|returnToLuaApp")) {
                let user = if line.contains("game_join_loadtime") { super::account_control::user_in(line) } else { None };
                let mut later = false;
                if let Some(user) = user {
                    match self.player.started_for() {
                        // Two windows that opened at the same moment can be mixed up. The log says who really joined.
                        Some(account) if account.user_id != user => { self.not_its_log(); return vec![] }
                        Some(_) => {}
                        // Joined through the website or the Roblox app
                        None => later = self.player.set_user(user) != user && self.phase == Phase::Playing,
                    }
                    self.said = Some(user);
                }
                match self.line(line) { Some(new) => news.push(new), None if later => news.push(News::Joined), None => {} }
            }
            if self.old && Instant::now() > until { self.behind = true; return vec![] }
        }

        if some && std::mem::take(&mut self.old) { news.retain(|_| false); if let (Phase::Lost, Some(loss)) = (self.phase, &self.loss) { news.push(News::Lost(loss.clone())) } }
        news
    }

    /// The log belongs to another window.
    fn not_its_log(&mut self) {
        self.log.is_wrong();
        self.player.set_user(0);
        (self.phase, self.place, self.job, self.loss, self.been, self.said) = (Phase::Starting, 0, String::new(), None, 0, None);
    }

    fn line(&mut self, line: &str) -> Option<News> {
        if let Some(join) = regex!(r"\[FLog::Output\] ! Joining game '([\w\-]{36})' place (\d+) at").captures(line) {
            (self.job, self.place, self.loss) = (join[1].into(), join[2].parse().unwrap_or(0), None);
            let again = std::mem::take(&mut self.been) == self.place && self.place > 0 && (self.phase == Phase::Playing || self.phase == Phase::Menu && self.since.elapsed() < AWAY);
            self.turn(Phase::Joining);
            return Some(if again { News::Again } else { News::Joining });
        }

        let inside = regex!(r"\[FLog::Network\].*Connection accepted from|\[FLog::GameJoinLoadTime\] Report game_join_loadtime").is_match(line);
        if inside && self.phase == Phase::Joining { self.turn(Phase::Playing); self.been = self.place; return Some(News::Joined) }

        // The game itself sent it to another server. That is no rejoin.
        if line.contains("[FLog::Network]") && line.contains("disconnect") && line.to_lowercase().contains("teleport") { self.been = 0 }

        if let Some(loss) = Loss::read(line) {
            if self.phase == Phase::Lost { if loss.code != 285 && self.loss.as_ref().is_some_and(|known| known.code != loss.code && loss.code != 277) { self.loss = Some(loss) } return None }
            if loss.code == 285 || !matches!(self.phase, Phase::Joining | Phase::Playing) { return None }
            self.turn(Phase::Lost);
            self.loss = Some(loss.clone());
            return Some(News::Lost(loss));
        }

        // Leaving by hand. Going to another part of the game passes here too, and then joins right after.
        if self.phase != Phase::Lost && regex!(r"\[FLog::SingleSurfaceApp\] returnToLuaApp: \.\.\. App (not yet|has been) initialized, returning from game").is_match(line) { self.turn(Phase::Menu) }
        None
    }
}

/// What a window says about its account, without asking Roblox. The later ones count more when an account has two windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Seen { Out, Unsure, Loading, InGame }

impl Live {
    fn seen(&self) -> Seen {
        // The window was closed, only the program is still there.
        if self.player.idle() { return Seen::Out }
        if self.behind { return Seen::Loading }
        let loading = |time: Duration| if time < PATIENCE { Seen::Loading } else { Seen::Unsure };

        match self.phase {
            Phase::Playing => Seen::InGame,
            Phase::Menu | Phase::Lost => Seen::Out,
            Phase::Joining => loading(self.since.elapsed()),
            Phase::Starting => loading(Duration::from_secs_f64(self.player.seconds())),
        }
    }
}

/// What the window of this account shows, with place and server. Nothing when it has no window on this PC.
pub fn seen(account: &Account) -> Option<(Seen, i64, String)> {
    lock(&WINDOWS).as_ref()?.values().filter(|live| live.player.belongs_to(account)).map(|live| (live.seen(), live.place, live.job.clone())).max_by_key(|seen| seen.0)
}

static WINDOWS: Mutex<Option<HashMap<u32, Live>>> = Mutex::new(None);

fn on(name: &str) -> bool { settings::on("Rejoin", name) }
fn number(name: &str, minimum: f64, maximum: f64) -> f64 { settings::number("Rejoin", name, minimum, maximum) }

/// Called every second.
pub fn tick(players: &[Arc<Player>]) {
    let (mut news, mut changed, mut over) = (vec![], vec![], vec![]);
    let playing: Vec<(u32, i64)>;

    {
        let mut windows = lock(&WINDOWS);
        let first = windows.is_none();
        let windows = windows.get_or_insert_default();

        for player in players {
            windows.entry(player.id).or_insert_with(|| { afk::repair(player); if player.started_for().is_some_and(|account| !own_game(&account)) { player.note() } if !first { news.push((player.clone(), News::Opened, Destination::default())) } Live::new(player.clone(), first) });
        }

        let until = reading_time();
        for live in windows.values_mut() {
            for new in live.read(until) { news.push((live.player.clone(), new, live.server())) }
            // Going to another part of a game also passes the menu, but only for a moment.
            if live.phase == Phase::Menu && live.since.elapsed() > AWAY && history::inside(live.player.id) { news.push((live.player.clone(), News::Left, live.server())) }
            if players.iter().any(|player| player.id == live.player.id) { continue }
            let crashed = !live.player.was_ended() && live.player.exit_code().is_some_and(|code| code >= 0x8000_0000) && matches!(live.phase, Phase::Joining | Phase::Playing);
            news.push((live.player.clone(), if crashed { News::Lost(Loss::of(1)) } else { News::Closed }, live.server()));
        }

        for id in mixed_up(windows) {
            if let Some(live) = windows.get_mut(&id) { live.not_its_log() }
            news.retain(|(player, new, _)| player.id != id || matches!(new, News::Opened | News::Closed));
        }

        for live in windows.values_mut() {
            let now = (live.player.user(), live.seen() == Seen::InGame && players.iter().any(|player| player.id == live.player.id));
            let before = std::mem::replace(&mut live.shown, now);
            if before != now && let Some(account) = live.player.account() { if before.1 && !now.1 { over.push(account) } else { changed.push(account.user_id) } }
        }
        windows.retain(|id, _| players.iter().any(|player| player.id == *id));
        playing = windows.values().filter(|live| live.now() == Phase::Playing && live.player.noted() && !live.player.left()).map(|live| (live.player.id, live.place)).collect();
    }

    playtime::follow(&playing, |id| players.iter().find(|player| player.id == id)?.account().map(|account| account.id()));
    for (player, new, server) in news { happened(&player, new, server) }
    changed.into_iter().for_each(accounts::changed);
    over.iter().for_each(|account| super::presence::left(account));
    come_back();
}

/// Windows that opened at the same moment can end up with the same log. It belongs to the one that was started here for whoever joined, or else to the older one. These are the others.
fn mixed_up(windows: &mut HashMap<u32, Live>) -> Vec<u32> {
    let said: Vec<_> = windows.values_mut().filter_map(|live| Some((live.player.id, live.said.take()?))).collect();
    let mut others = vec![];

    for (id, user) in said {
        let Some(log) = windows.get(&id).and_then(|live| live.log.path()) else { continue };
        let mut same: Vec<_> = windows.values().filter(|live| live.log.path() == Some(log)).map(|live| (live.player.started_for().map_or(1, |account| if account.user_id == user { 0 } else { 2 }), live.player.started, live.player.id)).collect();
        if same.len() < 2 { continue }
        same.sort();
        others.extend(same.drain(1..).map(|(_, _, id)| id).filter(|id| !others.contains(id)).collect::<Vec<_>>());
    }
    others
}

impl Live {
    /// The server it is in, with the codes of a private one.
    fn server(&self) -> Destination {
        let goal = &self.player.goal;
        let place = if self.place > 0 { self.place } else { goal.place };
        if goal.private() { return Destination { place: if goal.place > 0 { goal.place } else { place }, follow: 0, ..goal.clone() } }
        Destination { place, job: self.job.clone(), ..Default::default() }
    }
}

fn happened(player: &Arc<Player>, new: News, server: Destination) {
    let (account, noted) = (player.account(), player.noted());

    match &new {
        News::Again => clipping::happened(player, "Rejoin", "Rejoined"),
        // With this Anti-AFK it is kicked on purpose.
        News::Lost(loss) if !player.was_ended() && !(loss.code == 278 && afk::enabled() && afk::only_rejoins() && afk::takes(account.as_deref())) => if let Some(event) = loss.event() { clipping::happened(player, event, &loss.text) },
        _ => {}
    }

    match new {
        News::Opened => if noted && let Some(account) = &account && !coming_back(account.user_id) { discord::tell(discord::Kind::Opened, account, "Roblox was started".into()) },

        News::Joining | News::Again => if let Some(account) = &account && let Some(again) = lock(&AGAIN).get_or_insert_default().get_mut(&account.user_id) && !again.busy {
            // Somebody pressed Reconnect, or it is the window that was started for it.
            again.next = None;
            again.until = Some(Instant::now() + PATIENCE);
        },

        News::Joined => {
            afk::joined(player.id);
            if noted { history::enter(player.id, Instant::now()) }
            let Some(account) = account else { return };
            let at = now();
            let back = lock(&AGAIN).get_or_insert_default().get_mut(&account.user_id).filter(|again| again.good.is_none()).map(|again| { (again.next, again.until, again.good) = (None, None, Some(Instant::now())); again.tries });
            if !noted { if back.is_some() { status(&format!("{} is back", shown(&account))) } return }

            entered(account, server.place, at, back.is_some())
        }

        News::Lost(loss) => {
            if loss.code == 278 { afk::was_kicked(player.id) }
            log::info(&format!("Roblox {} left its game: {} ({})", player.id, loss.text, loss.code));
            if let Some(account) = account { if noted { history::ended(player.id, &account, server.place, Some(loss.text.clone())) } lost(player, &account, &loss, server) }
        }

        News::Left => if noted && let Some(account) = &account { history::ended(player.id, account, server.place, None) },

        News::Closed => {
            let Some(account) = account else { return };
            if noted { history::ended(player.id, &account, server.place, None) }
            // Closed by hand: then nobody wants it back.
            let given_up = { let mut all = lock(&AGAIN); let all = all.get_or_insert_default(); let ours = all.get(&account.user_id).is_none_or(|again| again.busy || again.old == player.id && !player.closed_by_hand()); if !ours { all.remove(&account.user_id); } !ours };
            if given_up { status("") }
            if noted && (given_up || !coming_back(account.user_id)) { discord::tell(discord::Kind::Closed, &account, "Roblox was closed".into()) }
        }
    }
}

/// Writes down that an account is in a game, once its name is known.
fn entered(account: Login, place: i64, at: i64, back: bool) {
    ui::background("Game name", move || {
        let known = name_of(place);
        accounts::changed(account.user_id);
        history::joined(&account, at, place, known.as_deref().unwrap_or_default(), back);
        let game = known.unwrap_or_else(|| "a game".into());
        if back { status(&format!("{} is back", shown(&account))); discord::tell(discord::Kind::Rejoined, &account, format!("Back in {game}")) } else { discord::tell(discord::Kind::Joined, &account, format!("Joined {game}")) }
        Ok(())
    });
}

/// A window from outside counts like one that was started here from now on, with the game it is in. `whole` = also what it played in there until now.
pub fn synced(player: &Arc<Player>, whole: bool) {
    let Some(account) = player.account() else { return };
    started_here(&account);
    player.note();
    let inside = lock(&WINDOWS).as_ref().and_then(|windows| windows.get(&player.id)).filter(|live| live.now() == Phase::Playing).map(|live| (live.since, live.server().place));
    let Some((since, place)) = inside else { return };
    let since = if whole { since } else { Instant::now() };
    let at = now() - since.elapsed().as_millis() as i64;
    history::enter(player.id, since);
    playtime::since(player.id, &account.id(), place, at);
    entered(account, place, at, false)
}

// Coming back

/// An account that should be in a game again.
#[derive(Default)]
struct Again { goal: Destination, tries: u32, next: Option<Instant>, until: Option<Instant>, good: Option<Instant>, busy: bool, old: u32, reason: String }

static AGAIN: Mutex<Option<HashMap<i64, Again>>> = Mutex::new(None);
/// Accounts with this field were put into their game without this app, and Auto Rejoin brought them back. That is still their own game, also after the app was closed.
const OWN_GAME: &str = "OwnGame";
fn own_game(account: &Account) -> bool { !account.field(OWN_GAME).is_empty() }
/// Now it is started with this app.
pub fn started_here(account: &Account) { if own_game(account) { account.set_field(OWN_GAME, ""); accounts::save() } }
static WORKING: AtomicBool = AtomicBool::new(false);
/// There is no internet. Until then nobody tries it, and then one asks for all.
static OFFLINE: Mutex<Option<Instant>> = Mutex::new(None);

/// Whether this account is on its way back into a game.
pub fn coming_back(user: i64) -> bool { lock(&AGAIN).as_ref().and_then(|all| all.get(&user)).is_some_and(|again| again.good.is_none()) }

/// These accounts are not brought back.
pub fn leave_out(users: &HashSet<i64>) {
    let known = { let mut all = lock(&AGAIN); let all = all.get_or_insert_default(); let before = all.len(); all.retain(|user, _| !users.contains(user)); before != all.len() };
    if known { status("") }
}

/// How an account is called outside of the list.
pub fn shown(account: &Account) -> String { let (user, alias) = account.read(|data| (data.username.clone(), data.alias.trim().to_string())); if !alias.is_empty() { alias } else if settings::on("General", "HideUsernames") { "An account".into() } else { user } }
fn status(text: &str) { ui::push("control", json!({ "rejoin": text })) }

fn lost(player: &Player, account: &Login, loss: &Loss, server: Destination) {
    let idle = loss.code == 278 && afk::enabled() && afk::only_rejoins() && afk::takes(Some(account));
    let wanted = (on("Enabled") && !account.field(COMES_BACK).is_empty() || idle) && loss.can_return() && server.place > 0 && player.obeys();
    if player.noted() { started_here(account) } else if wanted && !own_game(account) { account.set_field(OWN_GAME, "true"); accounts::save() }
    if player.noted() { discord::tell(discord::Kind::Lost, account, if wanted { format!("{}. Joining again", loss.text) } else { loss.text.clone() }) }

    let mut all = lock(&AGAIN);
    let all = all.get_or_insert_default();
    if !wanted { all.remove(&account.user_id); return }

    let again = all.entry(account.user_id).or_default();
    if again.good.take().is_some_and(|good| good.elapsed() > SETTLED) { again.tries = 0 }
    (again.goal, again.old, again.reason, again.until) = (server, player.id, loss.text.clone(), None);
    if !plan(again) { all.remove(&account.user_id); give_up(account, &loss.text) }
}

/// Decides when the next try is. Each one waits twice as long as the one before. False after the last one.
fn plan(again: &mut Again) -> bool {
    let most = number("Tries", 0.0, 1000.0) as u32;
    if most > 0 && again.tries >= most { return false }
    let wait = (number("Wait", 2.0, 3600.0) * f64::from(1 << again.tries.min(10))).min(number("Wait", 300.0, 3600.0));
    again.next = Some(Instant::now() + Duration::from_secs_f64(wait));
    true
}

fn give_up(account: &Login, reason: &str) {
    let name = shown(account);
    log::warn(&format!("{} is not brought back anymore: {reason}", account.username()));
    status(&format!("{name}: {reason}"));
    ui::toast("bad", &format!("{name}: {reason}"), Some("Rejoin stopped"));
    if own_game(account) { return }
    history::failed(account, reason);
    discord::tell(discord::Kind::Failed, account, format!("Could not join again. {reason}"));
}

/// Starts the next account that is due. One at a time, so the windows do not get in each other's way.
fn come_back() {
    let now = Instant::now();
    let (mut due, mut ended) = (None, vec![]);

    {
        let mut all = lock(&AGAIN);
        let Some(all) = all.as_mut().filter(|all| !all.is_empty()) else { return };
        all.retain(|_, again| again.good.is_none_or(|good| good.elapsed() < SETTLED));

        for (user, again) in all.iter_mut().filter(|(_, again)| !again.busy) {
            if again.until.is_some_and(|until| now > until) {
                again.until = None;
                again.reason = "The game did not load".into();
                if !plan(again) { ended.push((*user, again.reason.clone())) }
            }
        }
        for (user, _) in &ended { all.remove(user); }

        let offline = lock(&OFFLINE).is_some_and(|until| now < until);
        if !offline && !WORKING.load(Ordering::Acquire) && !launcher::busy() && !afk::pressing() {
            due = all.iter().filter_map(|(user, again)| Some((again.next.filter(|next| *next <= now)?, *user))).min().map(|due| due.1);
            if let Some(again) = due.and_then(|user| all.get_mut(&user)) { (again.busy, again.next) = (true, None); WORKING.store(true, Ordering::Release); }
        }
    }

    for (user, reason) in ended { if let Some(account) = accounts::find_user(user) { give_up(&account, &reason) } }
    let Some(user) = due else { return };

    std::thread::spawn(move || {
        let result = ui::guarded(|| rejoin(user));
        let mut stopped = None;

        {
            let mut all = lock(&AGAIN);
            let all = all.get_or_insert_default();
            if let Some(again) = all.get_mut(&user) {
                again.busy = false;
                match result {
                    Ok(Step::Started) => if again.good.is_none() && again.until.is_none() { again.until = Some(Instant::now() + PATIENCE) },
                    Ok(Step::Wait(seconds)) => again.next = Some(Instant::now() + Duration::from_secs(seconds)),
                    Ok(Step::Stop(reason)) => { all.remove(&user); if !reason.is_empty() { stopped = Some(reason) } }
                    Err(error) => {
                        let reason = match error { Fail::Problem(text) => text, error => { log::error("Rejoin", &error); "Something went wrong".into() } };
                        again.reason = reason.clone();
                        if !plan(again) { all.remove(&user); stopped = Some(reason) }
                    }
                }
            }
        }

        WORKING.store(false, Ordering::Release);
        if let Some(reason) = stopped && let Some(account) = accounts::find_user(user) { give_up(&account, &reason) }
    });
}

enum Step { Started, Wait(u64), Stop(String) }

fn rejoin(user: i64) -> Out<Step> {
    let Some(account) = accounts::find_user(user) else { return Ok(Step::Stop(String::new())) };
    if account.expired() { return Ok(Step::Stop("It needs a new login".into())) }
    let name = shown(&account);

    let (goal, tries, old) = { let all = lock(&AGAIN); let Some(again) = all.as_ref().and_then(|all| all.get(&user)) else { return Ok(Step::Stop(String::new())) }; (again.goal.clone(), again.tries, again.old) };

    // Without internet nothing can start, and that is no reason to use up the tries.
    if Ask::get("https://clientsettingscdn.roblox.com/v2/client-version/WindowsPlayer").send()?.offline() {
        *lock(&OFFLINE) = Some(Instant::now() + Duration::from_secs(10));
        status(&format!("{name} waits for the internet"));
        return Ok(Step::Wait(10))
    }
    *lock(&OFFLINE) = None;

    // The same server first, then any other one, and in the end the place it was started with.
    let mut target = goal.clone();
    let started_with = lock(&WINDOWS).as_ref().and_then(|windows| windows.get(&old)).map_or(0, |live| live.player.goal.place);
    if !goal.private() {
        if tries > 0 || !on("SameServer") || goal.job.is_empty() || !servers::has_room(&account, goal.place, &goal.job)? { target.job = String::new() }
        if tries > 1 && started_with > 0 { target.place = started_with }
    }

    if let Some(again) = lock(&AGAIN).as_mut().and_then(|all| all.get_mut(&user)) { again.tries += 1 }
    status(&format!("{name} joins again{}", if tries > 0 { format!(", try {}", tries + 1) } else { String::new() }));

    let before = players::focused();
    let mut aside = Aside::default();
    if let Some(player) = players::every().into_iter().find(|player| player.id == old) {
        aside = Aside { away: stage::is_away(&player), minimized: player.is_minimized(), was_in_front: player.window() == Some(before) };
        player.kill("joins again");
        player.wait(5000);
    }

    // It may have been told to stay closed in the meantime.
    if lock(&AGAIN).as_ref().is_none_or(|all| !all.contains_key(&user)) { return Ok(Step::Stop(String::new())) }
    launcher::again(&account, &target)?;
    settle(&account, old, before, aside);
    Ok(Step::Started)
}

#[derive(Default)]
struct Aside { away: bool, minimized: bool, was_in_front: bool }

/// Puts the new window where the old one was and gives the focus back to whatever the person was doing.
fn settle(account: &Account, old: u32, before: windows::Win32::Foundation::HWND, aside: Aside) {
    let until = Instant::now() + Duration::from_secs(60);
    let new = loop {
        if let Some(player) = players::of(account).into_iter().find(|player| player.id != old && player.window().is_some()) { break player }
        if Instant::now() > until { return }
        pause(100);
    };

    let watch = Instant::now();
    while !aside.was_in_front && watch.elapsed() < Duration::from_secs(4) && !new.gone() {
        if new.window() == Some(players::focused()) { afk::focus(before); break }
        pause(50);
    }

    if aside.away { stage::send_away(&new); } else if aside.minimized && !in_use::using(new.id) { new.minimize(); }
}

// For the page

/// False only when it is sure that this window can't be kicked for being idle now.
pub fn could_be_kicked(id: u32) -> bool { lock(&WINDOWS).as_ref().and_then(|windows| windows.get(&id)).is_none_or(|live| matches!(live.phase, Phase::Playing | Phase::Joining) || live.behind || !live.log.found()) }

static NAMES: Mutex<Option<HashMap<i64, String>>> = Mutex::new(None);
/// The windows that are in a game or on the way into one, with the game.
pub fn games() -> Vec<(u32, i64)> {
    let mut games: Vec<_> = lock(&WINDOWS).iter().flat_map(|windows| windows.values()).filter(|live| matches!(live.now(), Phase::Joining | Phase::Playing | Phase::Lost) && !live.player.left()).map(|live| (live.player.id, live.place)).collect();
    games.sort();
    games
}

/// The name of a game, if it was asked for already.
pub fn known_name(place: i64) -> Option<String> { lock(&NAMES).as_ref()?.get(&place).cloned() }

/// The name of a game. Asked for once.
pub fn name_of(place: i64) -> Option<String> {
    if place <= 0 { return None }
    if let Some(name) = known_name(place) { return Some(name) }
    let name = places::get(place).ok()??.name?;
    lock(&NAMES).get_or_insert_default().insert(place, name.clone());
    Some(name)
}

/// Every window for the Instances page.
pub fn view() -> Value {
    let (players, front) = (players::all(), players::in_front());
    let cores = std::thread::available_parallelism().map_or(1.0, |count| count.get() as f64);
    let mut unknown = vec![];

    let rows: Vec<_> = players.iter().map(|player| {
        let account = player.account();
        let again = account.as_ref().and_then(|account| lock(&AGAIN).as_ref().and_then(|all| all.get(&account.user_id)).filter(|again| again.good.is_none()).map(|again| (again.tries, again.next.map(|next| next.saturating_duration_since(Instant::now()).as_secs()))));

        // Everything that locks something of its own comes before the windows are locked. The other way around, this and the Anti-AFK would wait for each other forever.
        let mut row = json!({
            "window": player.id,
            "id": account.as_ref().map(|account| account.id()),
            "memory": player.memory(),
            "open": player.seconds() as u64,
            "front": player.id == front,
            "minimized": player.is_minimized(),
            "away": stage::is_away(player),
            "limit": account.as_ref().filter(|_| player.obeys()).map(|account| power::limit_of(account)).filter(|limit| *limit > 0.0),
            "afk": afk::left(player).map(|minutes| minutes.ceil() as u64),
            "outside": player.outside(),
            "follows": player.obeys(),
            "state": "starting",
        });

        let mut windows = lock(&WINDOWS);
        if let Some(live) = windows.as_mut().and_then(|windows| windows.get_mut(&player.id)) {
            let phase = live.now();
            let state = match phase { Phase::Starting => if player.seconds() > 60.0 { "open" } else { "starting" }, Phase::Menu => "menu", Phase::Joining => "joining", Phase::Playing => "playing", Phase::Lost => "lost" };
            row["state"] = state.into();
            if live.place > 0 && matches!(phase, Phase::Joining | Phase::Playing | Phase::Lost) { (row["place"], row["job"]) = (live.place.to_string().into(), live.job.as_str().into()); }
            row["private"] = player.goal.private().into();
            if phase == Phase::Playing { row["playing"] = live.since.elapsed().as_secs().into() }
            if phase == Phase::Lost { row["reason"] = live.loss.as_ref().map(|loss| loss.text.as_str()).into() }

            let used = player.processor_time().map(|used| (used, Instant::now()));
            if let (Some((before, then)), Some((used, now))) = (live.used, used) {
                let time = now.duration_since(then).as_secs_f64();
                if time > 0.2 { row["cpu"] = json!((used.saturating_sub(before) as f64 / 1e7 / time / cores * 1000.0).round() / 10.0) }
            }
            live.used = used;
        }
        drop(windows);

        if let Some(place) = row["place"].whole() { match KNOWN.with(place) { Some(name) => row["game"] = name.into(), None => unknown.push(place) } }
        if let Some((tries, next)) = again { (row["state"], row["tries"], row["next"]) = ("rejoining".into(), tries.into(), next.into()); }
        row
    }).collect();

    unknown.sort();
    unknown.dedup();
    if !unknown.is_empty() { KNOWN.look_up(unknown) }
    json!({ "windows": rows, "afk": afk::view() })
}

/// Names for the page. They are looked up in the background, so the page never waits for them. One that was not found is tried again after a few minutes.
struct Known { names: Mutex<Option<HashMap<i64, (Option<String>, Instant)>>> }
static KNOWN: Known = Known { names: Mutex::new(None) };

impl Known {
    fn with(&self, place: i64) -> Option<String> { lock(&self.names).get_or_insert_default().get(&place).filter(|(name, asked)| name.is_some() || asked.elapsed() < Duration::from_secs(300)).map(|(name, _)| name.clone().unwrap_or_default()) }

    fn look_up(&'static self, places: Vec<i64>) {
        { let mut names = lock(&self.names); for place in &places { names.get_or_insert_default().insert(*place, (None, Instant::now())); } }
        ui::background("Game names", move || { for place in places { let name = name_of(place); lock(&self.names).get_or_insert_default().insert(place, (name, Instant::now())); } Ok(()) });
    }
}

/// The server of a window, to send other accounts there.
pub fn server_of(id: u32) -> Out<Destination> {
    let windows = lock(&WINDOWS);
    let Some(live) = windows.as_ref().and_then(|windows| windows.get(&id)).filter(|live| live.now() == Phase::Playing || live.player.goal.private()) else { return problem("This window is not in a game") };
    Ok(live.server())
}

/// One line for each window that was started here, for the report on Discord.
pub fn lines() -> Vec<(Arc<Player>, String)> {
    players::all().into_iter().filter(|player| player.noted()).map(|player| {
        let name = player.account().map_or("No account".into(), |account| shown(&account));
        let (phase, place, since, loss) = lock(&WINDOWS).as_ref().and_then(|windows| windows.get(&player.id)).map_or((Phase::Starting, 0, 0, None), |live| (live.now(), live.place, live.since.elapsed().as_secs() / 60, live.loss.clone()));
        let text = match phase {
            Phase::Playing => format!("{}, {}", name_of(place).unwrap_or_else(|| "in a game".into()), if since >= 60 { format!("{} h {} min", since / 60, since % 60) } else { format!("{since} min") }),
            Phase::Lost => loss.map_or("Disconnected".into(), |loss| loss.text),
            Phase::Joining => "Joining".into(),
            Phase::Menu => "In the menu".into(),
            Phase::Starting => "Open".into(),
        };
        (player, format!("{name}: {text}"))
    }).collect()
}

#[cfg(test)]
pub fn has_log(id: u32) -> bool { lock(&WINDOWS).as_ref().and_then(|windows| windows.get(&id)).is_some_and(|live| live.log.found()) }

/// As if the app had just been started.
#[cfg(test)]
pub fn forget() { *lock(&WINDOWS) = None }

pub fn phase_of(id: u32) -> Option<Phase> { lock(&WINDOWS).as_ref().and_then(|windows| windows.get(&id)).map(|live| live.now()) }

#[cfg(test)]
#[test]
fn reasons() {
    let read = |text: &str| Loss::read(&format!("2026-12-28T10:00:00.000Z,1.0,1a2b,6,Warning [FLog::Network] {text}")).map(|loss| (loss.code, loss.can_return()));
    for (text, expected) in [
        ("Sending disconnect with reason: 277", Some((277, true))),
        ("Sending disconnect with reason: 285", Some((285, false))),
        ("Client has been disconnected with reason: Lost connection to the game server, please reconnect", Some((277, true))),
        ("Lost connection with reason : Lost connection to the game server, please reconnect", Some((277, true))),
        ("Client has been disconnected with reason: Teleport", None),
        ("Client has been disconnected with reason: You were disconnected for being idle 20 minutes", Some((278, true))),
        ("Client has been disconnected with reason: Same account launched experience from different device.", Some((264, false))),
        ("Client has been disconnected with reason: AFK chamber full, come back later", Some((267, true))),
        ("Client has been disconnected with reason: You are banned from this game", Some((267, false))),
        ("Client has been disconnected with reason: Bandage pack is broken", Some((267, true))),
        ("NetworkClient:Remove", None),
    ] { assert_eq!(read(text), expected, "{text}") }
}
