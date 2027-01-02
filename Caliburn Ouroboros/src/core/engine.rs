//! Everything that runs by itself while the app is open.
use super::tools::{Stop, lock, pause};
use super::{Fail, Out, account_control, accounts, addons, afk, avatars, cleanup, clipping, discord, launcher, live, log, multi_roblox, paths, players, power, presence, settings, setup, shell, stage, ui, updater, watcher};
use serde_json::json;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{LazyLock, Mutex, TryLockError};
use std::time::{Duration, Instant};

static STOP: LazyLock<Stop> = LazyLock::new(Stop::default);
static STARTED: AtomicBool = AtomicBool::new(false);
/// Held while the windows are looked at.
static TURN: Mutex<()> = Mutex::new(());

/// Starts once the accounts are open.
pub fn start() {
    if STARTED.swap(true, Ordering::AcqRel) { return }

    std::thread::spawn(watch);
    repeat("Presence", || Duration::from_secs_f64(settings::number("General", "PresenceUpdateRate", 1.0, 9999.0) * 60.0), || presence::update(&accounts::all(), false));
    repeat("Cookies", || Duration::from_secs(300), accounts::refresh_cookies);

    ui::background("Sessions", || if settings::on("General", "CheckSessions") { accounts::check_old_sessions(&STOP) } else { Ok(()) });
    let started = std::time::SystemTime::now();
    ui::background("Login browsers", move || cleanup::after_crash(started));
    faces();
    ui::background("Update", || {
        updater::clean();
        setup::clean();
        if let Err(error) = setup::refresh(&setup::Places::real(), &paths::app()) { log::warn(&format!("The list of installed apps: {error}")) }
        if settings::on("General", "CheckForUpdates") && let Some(update) = updater::check()? { ui::push("update", update) }
        Ok(())
    });

    ui::background("Add-ons", || { addons::refresh(); Ok(()) });

    settings::on_change(|section, name| match (section, name) {
        ("General", "ShowPresence") => ui::background("Presence", || presence::update(&accounts::all(), false)),
        ("General", "EnableMultiRbx") => ui::background("Multi Roblox", || check_multi(false)),
        ("Clipping", name) => clipping::changed(name),
        ("AccountControl", "Opacity") => stage::fade(&players::all(), stage::opacity()),
        ("AccountControl", "WindowSize" | "WindowWidth" | "WindowHeight") => stage::new_size(),
        _ => {}
    });

    ui::background("Multi Roblox", || check_multi(false));
}

/// Loads the pictures of the accounts and sends them to the window. The ones that are missing are asked for again a few times, for example when the internet was not there yet.
pub fn faces() {
    static ROUND: AtomicU32 = AtomicU32::new(0);
    let round = ROUND.fetch_add(1, Ordering::AcqRel) + 1;

    ui::background("Pictures", move || {
        for wait in [20, 60, 300, 1800] {
            let (ids, result) = (accounts::ids(), avatars::headshots(&accounts::ids()));
            let missing = result.as_ref().map_or(ids.len(), |found| ids.len().saturating_sub(found.as_object().map_or(0, |found| found.len())));
            match result { Ok(found) => ui::push("faces", found), Err(error) => log::error("Pictures", &error) }
            if missing == 0 || settings::on("General", "DisableImages") { break }
            STOP.sleep(Duration::from_secs(wait))?;
            // A newer round has taken over.
            if ROUND.load(Ordering::Acquire) != round { break }
        }
        Ok(())
    })
}

/// Offers to close the Roblox that keeps Multi Roblox from working.
pub fn check_multi(asked: bool) -> Out {
    // One in the tray is closed without asking, which takes a moment.
    let until = Instant::now() + Duration::from_secs(4);
    while !multi_roblox::update() {
        if asked || Instant::now() > until { break }
        pause(400);
    }

    if multi_roblox::update() || !asked && settings::on("General", "HideRbxAlert") { return Ok(()) }
    if multi_roblox::blocker() != "roblox" { ui::toast("warn", multi_roblox::reason(), Some("Multi Roblox is not on")); return Ok(()) }

    let question = json!({ "title": "Roblox is already open", "text": "Multi Roblox turns on when this Roblox is closed. Close it now?", "yes": "Close Roblox", "no": "Later", "remember": !asked, "icon": "alert" });
    let answer = ui::prompt(question).unwrap_or_default();
    if answer.ends_with('!') { settings::set("General", "HideRbxAlert", "true") }
    if answer != "yes" && answer != "yes!" { return Ok(()) }

    players::close_all();
    if !multi_roblox::update() { ui::toast("bad", multi_roblox::reason(), Some("Multi Roblox is not on")) }
    Ok(())
}

/// Leaves every Roblox the way it was found.
pub fn end() {
    STOP.stop();
    if !STARTED.load(Ordering::Acquire) { return }
    let until = Instant::now() + Duration::from_secs(3);
    while (afk::pressing() || super::stage::peeking()) && Instant::now() < until { pause(20) }
    // A round that is still going on would hide, mute or slow down again what is given back here.
    let _turn = loop {
        match TURN.try_lock() { Err(TryLockError::WouldBlock) if Instant::now() < until => pause(10), Ok(turn) => break Some(turn), Err(_) => break None }
    };

    let players = players::all();
    clipping::finish();
    power::end(&players);
    stage::end(&players);
    discord::end();
}

/// Windows shuts down and keeps in mind who is muted. The note about it stays, in case that comes too late.
pub fn windows_ends() {
    let muted = settings::on("Performance", "Muted");
    power::end(&players::all());
    if muted { settings::set("Performance", "Muted", "true") }
}

fn repeat(name: &'static str, time: fn() -> Duration, work: fn() -> Out) {
    std::thread::spawn(move || loop {
        if STOP.stopped() { return }
        match ui::guarded(work) { Ok(()) | Err(Fail::Cancelled) => {} Err(Fail::Problem(text)) => log::warn(&format!("{name}: {text}")), Err(error) => log::error(name, &error) }
        if STOP.sleep(time()).is_err() { return }
    });
}

fn watch() {
    let mut next = Instant::now();
    let mut players = vec![];

    while !STOP.stopped() {
        super::closing::tick();
        let turn = lock(&TURN);
        if STOP.stopped() { return }
        let step = ui::guarded(|| {
            if Instant::now() >= next {
                next = Instant::now() + Duration::from_secs(1);
                players = players::all();
                launcher::watch(&players);
                multi_roblox::close_tray();
                live::tick(&players);
                super::outside::tick(&players);
                account_control::tick(&players);
                power::tick(&players);
                super::client_settings::tick();
                stage::tick(&players);
                discord::tick();
                clipping::tick(&players);
            }

            afk::tick(&players);

            watcher::tick(&players);
            Ok(())
        });

        drop(turn);
        if let Err(error) = step { log::error("Watching Roblox", &error); next = Instant::now() + Duration::from_secs(5) }
        let wait = if watcher::running() { settings::number("Watcher", "ReadInterval", 50.0, 1000.0).min(250.0) as u64 } else { 500 };
        let _ = STOP.sleep(Duration::from_millis(wait));
    }
}

// Starting with Windows

const NAME: &str = "Caliburn Account Manager";
/// Where Windows keeps what it starts by itself. Tests use another place.
static KEY: Mutex<&str> = Mutex::new(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run");

#[cfg(test)]
pub fn use_startup_key(key: &'static str) { *lock(&KEY) = key }
fn key() -> &'static str { *lock(&KEY) }
fn command() -> Out<String> { Ok(format!("\"{}\"", std::env::current_exe()?.display())) }

pub fn runs_at_startup() -> bool { shell::user_text(key(), NAME).is_some() }

pub fn run_at_startup(on: bool) -> Out {
    if on { shell::set_user_text(key(), NAME, Some(&command()?)) } else { shell::set_user_text(key(), NAME, None) }
}

/// When this program is removed, Windows must not look for it any more.
pub fn forget_startup(program: &std::path::Path) -> Out {
    match shell::user_text(key(), NAME) { Some(saved) if saved.trim().trim_matches('"').eq_ignore_ascii_case(&program.to_string_lossy()) => run_at_startup(false), _ => Ok(()) }
}

/// Fixes the entry after the folder was moved. An entry for a copy that still exists stays as it is.
pub fn repair_startup() -> Out {
    let Some(saved) = shell::user_text(key(), NAME) else { return Ok(()) };
    if starts_nothing(&saved) { run_at_startup(true) } else { Ok(()) }
}

/// Whether the program of a saved command is gone.
pub fn starts_nothing(saved: &str) -> bool { !std::path::Path::new(saved.trim().trim_matches('"')).is_file() }
