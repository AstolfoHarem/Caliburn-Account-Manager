//! Starts Roblox for one or many accounts.
use super::account::{Account, find_user};
use super::accounts::{self, Login};
use super::destination::Destination;
use super::http::Ask;
use super::players::{self, Player};
use super::presence::{self, Kind};
use super::shell::{self, Program};
use super::tools::{Json, Stop, escape, lock, now};
use super::{Fail, Out, client_settings, log, multi_roblox, problem, servers, settings, ui};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

static QUEUE: Mutex<Option<Stop>> = Mutex::new(None);
static PREPARING: Mutex<()> = Mutex::new(());
static RUNNING: Mutex<Vec<i64>> = Mutex::new(Vec::new());
/// The installed Roblox version, or the one typed into the arguments window.
static VERSION: Mutex<String> = Mutex::new(String::new());

/// Asks Roblox for the newest one the first time somebody needs it.
pub fn version() -> String {
    static ASKING: Mutex<()> = Mutex::new(());
    let _one = lock(&ASKING);
    let missing = lock(&VERSION).is_empty();
    if missing && let Err(error) = load_version() { log::error("Roblox version", &error) }
    lock(&VERSION).clone()
}
pub fn set_version(version: &str) { *lock(&VERSION) = version.into() }

pub fn running(account: &Account) -> bool { lock(&RUNNING).contains(&account.user_id) }

/// When each account was started last.
static STARTS: Mutex<Option<HashMap<i64, Instant>>> = Mutex::new(None);

/// Accounts with this field join a random server when only a game is given.
pub const RANDOM: &str = "RandomServer";
fn random(account: &Account) -> bool { settings::on("General", "ShufflePicked") && !account.field(RANDOM).is_empty() }

pub fn last_start(account: &Account) -> Option<Instant> { lock(&STARTS).as_ref()?.get(&account.user_id).copied() }

/// Whether this account was started a moment ago, or is about to be. Its window can take a while.
pub fn just_started(account: &Account) -> bool {
    account.read(|data| data.launching.is_some()) || last_start(account).is_some_and(|start| start.elapsed() < Duration::from_secs(60))
}

pub fn busy() -> bool { lock(&QUEUE).is_some() }

/// Notes which accounts have a window now.
pub fn watch(players: &[Arc<Player>]) {
    let now: Vec<_> = players.iter().filter_map(|player| player.account()).map(|account| account.user_id).collect::<HashSet<_>>().into_iter().collect();

    let before = {
        let mut running = lock(&RUNNING);
        if now.len() == running.len() && now.iter().all(|user| running.contains(user)) { return }
        std::mem::replace(&mut *running, now.clone())
    };

    for user in now.iter().filter(|user| !before.contains(user)).chain(before.iter().filter(|user| !now.contains(user))) { accounts::changed(*user) }
}

pub fn cancel() { if let Some(queue) = lock(&QUEUE).as_ref() { queue.stop() } }

/// Starts accounts one after another and tells the window how far it is.
pub fn launch_all(accounts: &[Login], destination: impl Fn(&Account) -> Destination) -> Out<Value> {
    cancel();
    let stop = Stop::default();
    *lock(&QUEUE) = Some(stop.clone());

    let (total, mut failed, mut started) = (accounts.len(), vec![], 0);
    for account in accounts { show(account, Some("waiting")) }

    let mut run = || -> Out {
        for (done, account) in accounts.iter().enumerate() {
            if stop.stopped() { break }
            show(account, Some("starting"));
            ui::push("launch", json!({ "done": done, "total": total, "id": account.id(), "user": account.username() }));

            let mut one = || -> Out {
                launch(account, &destination(account), true)?;
                started += 1;
                if done + 1 == total { return Ok(()) }

                if settings::on("General", "AsyncJoin") { wait_for_window(account, &stop) } else { stop.sleep(Duration::from_secs_f64(settings::number("General", "AccountJoinDelay", 0.0, 3600.0))) }
            };

            let result = one();
            show(account, None);
            match result { Err(Fail::Problem(text)) => failed.push(json!({ "id": account.id(), "user": account.username(), "problem": text })), other => other? }
        }

        Ok(())
    };

    let result = ui::guarded(&mut run);
    for account in accounts { show(account, None) }
    ui::push("launch", json!({ "done": total, "total": total, "finished": true }));
    { let mut queue = lock(&QUEUE); if queue.as_ref().is_some_and(|queue| queue.same(&stop)) { *queue = None } }

    match result { Ok(()) | Err(Fail::Cancelled) => Ok(json!({ "started": started, "failed": failed, "stopped": stop.stopped() })), Err(error) => Err(error) }
}

fn show(account: &Account, state: Option<&'static str>) {
    if account.edit(|data| std::mem::replace(&mut data.launching, state)) != state { accounts::changed(account.user_id) }
}

/// The next account can go as soon as this one has its window.
fn wait_for_window(account: &Account, stop: &Stop) -> Out {
    let until = Instant::now() + Duration::from_secs(60);

    while Instant::now() < until {
        if players::of(account).iter().any(|player| player.window().is_some()) { break }
        stop.sleep(Duration::from_millis(300))?;
    }

    Ok(())
}

pub fn launch(account: &Login, destination: &Destination, close_last: bool) -> Out { start(account, destination, close_last, true) }

/// Starts an account that was in a game before, without asking anything. Nobody may be there to answer.
pub fn again(account: &Login, destination: &Destination) -> Out {
    show(account, Some("starting"));
    let result = start(account, destination, false, false);
    show(account, None);
    result
}

fn start(account: &Login, destination: &Destination, close_last: bool, may_ask: bool) -> Out {
    let (mut destination, begun) = (destination.clone(), Instant::now());

    {
        let _one = lock(&PREPARING);
        if let Err(error) = client_settings::apply() { log::error("Client settings could not be written", &error) }
    }

    let tracker = account.tracker();
    if may_ask { super::live::started_here(account) }

    if destination.job.is_empty() && destination.follow == 0 && !destination.private() && random(account) { destination.job = servers::shuffle(destination.place)?.unwrap_or_default() }

    if destination.private() {
        destination.find_access_code(account)?;
        if may_ask { check_private_servers(account)? }
    }

    let mut turn = client_settings::turn();
    let ticket = account.ticket()?;

    if close_last && settings::on("General", "AutoCloseLastProcess") { for player in players::of(account) { player.close() } }

    multi_roblox::prepare();

    let url = destination.url(&tracker);

    let program = if settings::on("General", "UseOldJoin") {
        let version = version();
        let Some(folder) = client_settings::roblox_folder(Some(&version)).or_else(|| client_settings::roblox_folder(None)) else { return problem("Roblox was not found. Install it first") };
        let arguments = format!("--app -t {ticket} -j \"{url}\" -b {tracker} --launchtime={} --rloc en_us --gloc en_us", now());
        Program { file: folder.join("RobloxPlayerBeta.exe").to_string_lossy().into(), arguments, shell: false, folder: Some(folder) }
    } else {
        Program { file: link(&ticket, Some(&url), &tracker), shell: true, ..Default::default() }
    };

    if let Some(turn) = &mut turn { turn.write(account) }

    if let Err(error) = shell::start(&program) {
        log::error(&format!("{} could not be started", account.username()), &error);
        return problem("Roblox could not be started. Try installing it again");
    }

    lock(&STARTS).get_or_insert_default().insert(account.user_id, Instant::now());
    super::account_control::wanted(account.user_id);
    let following = if destination.follow > 0 { format!(", following {}", destination.follow) } else { String::new() };
    log::info(&format!("Started {} for place {}{following} {} after {:.1} s", account.username(), destination.place, destination.job, begun.elapsed().as_secs_f64()));
    accounts::save();

    read_in_turn(account, turn);
    let account = account.clone();
    ui::background("Window position", move || { players::restore_position(&account); Ok(()) });
    Ok(())
}

/// The next account waits until this one has its frame rate, everything else goes on.
fn read_in_turn(account: &Login, turn: Option<client_settings::Turn>) {
    let Some(turn) = turn else { return };
    let account = account.clone();
    ui::background("Frame rate", move || { turn.until_read(&account); Ok(()) })
}

/// The link that starts Roblox. Without an address it only opens the app.
pub fn link(ticket: &str, url: Option<&str>, tracker: &str) -> String {
    let (mode, place) = match url { Some(url) => ("play", format!("+placelauncherurl:{}", escape(url))), None => ("app", String::new()) };
    format!("roblox-player:1+launchmode:{mode}+gameinfo:{ticket}+launchtime:{}{place}+browsertrackerid:{tracker}+robloxLocale:en_us+gameLocale:en_us+channel:+LaunchExp:InApp", now())
}

/// Offers to change the setting that would stop an account from joining a private server.
fn check_private_servers(account: &Account) -> Out {
    let check = || -> Out {
        let (value, options) = account.privacy("privateServerPrivacy")?;
        let Some(everyone) = options.iter().find(|option| regex!("(?i)^(all|everyone)").is_match(option)) else { return Ok(()) };
        if value.is_empty() || value == *everyone { return Ok(()) }

        let text = format!("The privacy settings of {} may stop it from joining private servers. Allow everyone to invite it?", account.username());
        if ui::ask(ui::Question { title: "Private servers", text: &text, yes: "Change", no: "Keep", icon: Some("lock"), ..Default::default() }) { account.set_privacy("privateServerPrivacy", everyone)? }
        Ok(())
    };

    match check() { Err(Fail::Problem(text)) => { log::warn(&format!("Private server setting: {text}")); Ok(()) } done => done }
}

/// Whether a user can be followed into a game right now.
/// Finds the user to follow. Friends can see each other when others cannot, so the account that joins is the one that looks.
pub fn follow_user(name: &str, by: Option<&Account>) -> Out<Destination> {
    let user = find_user(name)?;
    let playing = presence::of(user, by)?.is_some_and(|presence| presence.kind == Kind::InGame && presence.place.is_some_and(|place| place > 0));

    let text = format!("{name} is not in a game or has joins turned off. Try to join anyway?");
    if !playing && !ui::ask(ui::Question { title: "Not in a game", text: &text, yes: "Join", no: "Cancel", icon: Some("user"), ..Default::default() }) { return Err(Fail::Cancelled) }

    Ok(Destination { follow: user, ..Default::default() })
}

pub fn load_version() -> Out {
    let mut reply = Ask::get("https://clientsettingscdn.roblox.com/v2/client-version/WindowsPlayer").send()?;
    if !reply.ok() { reply = Ask::get("https://clientsettings.roblox.com/v1/client-version/WindowsPlayer").send()? }

    let mut version = lock(&VERSION);
    if version.is_empty() { *version = reply.json()["clientVersionUpload"].words() }
    Ok(())
}

/// Opens the Roblox app itself, signed in as this account.
pub fn open_app(account: &Login) -> Out {
    let mut turn = client_settings::turn();
    let program = Program { file: link(&account.ticket()?, None, &account.tracker()), shell: true, ..Default::default() };
    if let Some(turn) = &mut turn { turn.write(account) }
    shell::start(&program)?;
    read_in_turn(account, turn);
    Ok(())
}
