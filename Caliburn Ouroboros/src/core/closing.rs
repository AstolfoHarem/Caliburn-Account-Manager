//! Closes Roblox at a set time, and turns the PC off afterwards when that was picked. It lives as long as the app is open.
use super::accounts::{self, Login};
use super::tools::{lock, now, pause};
use super::{Out, account_control, clipping, launcher, live, log, players, problem, program, shell, ui};
use chrono::{Duration as Span, Local, NaiveTime, TimeZone};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long before the end it is said, in milliseconds.
const NOTICE: i64 = 60_000;
/// When it is later than this, the PC was asleep.
const LATE: i64 = 10_000;
/// The longest time ahead, in minutes.
const MOST: i64 = 24 * 60;

/// Without accounts it is about every Roblox.
#[derive(Clone)]
struct Timer { at: i64, set: i64, ids: Vec<String>, off: bool, told: bool }
static TIMER: Mutex<Option<Timer>> = Mutex::new(None);

fn show(timer: Option<&Timer>) {
    shell::flash(timer.is_some_and(|timer| timer.told));
    ui::push("timer", timer.map_or(Value::Null, |timer| json!({ "at": timer.at, "ids": timer.ids, "off": timer.off, "soon": timer.told })))
}

/// Replaces the one that is running.
pub fn set(at: i64, ids: Vec<String>, off: bool) -> Out {
    let set = now();
    if at <= set || at > set + (MOST + 1) * 60_000 { return problem("Pick a time in the next 24 hours") }
    let timer = Timer { at, set, ids, off, told: false };
    log::info(&format!("Close timer: {} in {} min{}", if timer.ids.is_empty() { "every Roblox".into() } else { ui::plural(timer.ids.len(), "account") }, (at - set + 59_999) / 60_000, if off { ", then the PC turns off" } else { "" }));
    show(Some(&timer));
    *lock(&TIMER) = Some(timer);
    Ok(())
}

pub fn stop() { if lock(&TIMER).take().is_some() { log::info("Close timer: stopped"); show(None) } }

/// Called twice a second.
pub fn tick() { if let Some(timer) = look(now()) { ui::background("Close timer", move || end(&timer)) } }

/// The timer that is over now.
fn look(now: i64) -> Option<Timer> {
    let mut all = lock(&TIMER);
    let timer = all.as_mut()?;

    // The PC slept through it. Whoever woke it up wants to use it, so it stays on, and there is still a minute to say no.
    if now > timer.at + LATE { (timer.at, timer.off, timer.told) = (now + NOTICE, false, false) }
    if !timer.told && timer.at - now <= NOTICE {
        if timer.at - now < NOTICE - LATE && timer.set < now - NOTICE { timer.at = now + NOTICE }
        timer.told = true;
        show(Some(timer));
    }
    if now < timer.at { return None }
    show(None);
    all.take()
}

/// Whether a window of this account is still on its way, after the last one was closed.
fn coming(account: &Login, closed: Option<&Instant>) -> bool {
    account.read(|data| data.launching.is_some()) || launcher::last_start(account).is_some_and(|start| start.elapsed() < Duration::from_secs(30) && closed.is_none_or(|closed| *closed < start))
}

fn end(timer: &Timer) -> Out {
    let all = timer.ids.is_empty();
    let until = Instant::now() + Duration::from_secs(180);
    let (mut windows, mut closed) = (0, HashMap::new());
    if all { launcher::cancel() }

    // One that is just starting is closed as soon as it is there.
    loop {
        let mut accounts = accounts::all();
        accounts.retain(|account| all || timer.ids.contains(&account.id()));
        let users: HashSet<_> = accounts.iter().map(|account| account.user_id).collect();
        account_control::leave_closed(&users);
        live::leave_out(&users);

        let mut found = players::every();
        found.retain(|player| all || player.account().is_some_and(|account| users.contains(&account.user_id)));
        if found.is_empty() && !accounts.iter().any(|account| coming(account, closed.get(&account.user_id))) || Instant::now() > until { break }

        if !found.is_empty() {
            windows += found.iter().filter(|player| player.window().is_some()).count();
            let owners: Vec<_> = found.iter().filter_map(|player| Some(player.account()?.user_id)).collect();
            if all { players::close_all(); } else { players::close(&found) }
            for user in owners { closed.insert(user, Instant::now()); }
        }
        pause(500);
    }

    log::info(&format!("Close timer: {} closed", ui::plural(windows, "window")));
    if windows > 0 { ui::toast("ok", &format!("{} closed", ui::plural(windows, "window")), Some("Close timer")) } else { ui::toast("info", "Roblox is not running", Some("Close timer")) }
    if !timer.off { return Ok(()) }

    clipping::finish();
    program::save();
    let done = turn_off();
    // It is still open when something else holds Windows up.
    clipping::go_on();
    done
}

/// Without force: a program with unsaved work can still hold it up.
#[cfg(not(any(test, debug_assertions, feature = "checks")))]
fn turn_off() -> Out {
    use std::os::windows::process::CommandExt;
    let folder = std::env::var_os("SystemRoot").map_or_else(|| r"C:\Windows".into(), std::path::PathBuf::from);
    log::info("Close timer: turning the PC off");
    let done = std::process::Command::new(folder.join(r"System32\shutdown.exe")).args(["/s", "/t", "0"]).creation_flags(0x0800_0000).status()?;
    if done.success() { Ok(()) } else { problem("The PC could not be turned off") }
}

/// Only counted while the app is checked.
#[cfg(any(test, debug_assertions, feature = "checks"))]
static OFF: Mutex<usize> = Mutex::new(0);
#[cfg(any(test, debug_assertions, feature = "checks"))]
fn turn_off() -> Out { *lock(&OFF) += 1; log::info("Close timer: the PC would be turned off now"); Ok(()) }

// What people type

/// "45", "45 min", "2 h", "1.5h", "1 h 30", "1:30". In minutes.
pub fn minutes(text: &str) -> Option<i64> {
    let text = text.trim().to_lowercase().replace(',', ".");
    let part = |found: &regex::Captures, at: usize| found.get(at).and_then(|part| part.as_str().parse::<f64>().ok()).unwrap_or(0.0);
    let all = if let Some(found) = regex!(r"^(\d{1,2}):([0-5]\d)$").captures(&text) { part(&found, 1) * 60.0 + part(&found, 2) }
        else if let Some(found) = regex!(r"^(\d{1,4}(?:\.\d+)?)\s*(?:h|std|ч|j)[a-zа-я]*\.?\s*(?:(\d{1,3})\s*(?:[mм][a-zа-я]*\.?)?)?$").captures(&text) { part(&found, 1) * 60.0 + part(&found, 2) }
        else { part(&regex!(r"^(\d{1,4})\s*(?:[mм][a-zа-я]*\.?)?$").captures(&text)?, 1) };
    let all = all.round() as i64;
    (1..=MOST).contains(&all).then_some(all)
}

/// "6", "6:00", "6.30 pm", "18:30". As hour and minute.
pub fn clock(text: &str) -> Option<(u32, u32)> {
    let text = text.trim().to_lowercase();
    let found = regex!(r"^(\d{1,2})(?:[:.h]([0-5]\d))?\s*(?:([ap])\.?\s?m\.?)?$").captures(&text)?;
    let (hour, minute) = (found[1].parse::<u32>().ok()?, found.get(2).map_or(0, |minute| minute.as_str().parse().unwrap_or(0)));
    let hour = match found.get(3).map(|half| half.as_str()) { Some(_) if !(1..=12).contains(&hour) => return None, Some("a") => hour % 12, Some(_) => hour % 12 + 12, None => hour };
    (hour < 24).then_some((hour, minute))
}

/// The next time the clock shows this.
pub fn next(hour: u32, minute: u32) -> i64 { next_after(now(), hour, minute) }
fn next_after(now: i64, hour: u32, minute: u32) -> i64 {
    let today = Local.timestamp_millis_opt(now).single().unwrap_or_else(Local::now).date_naive();
    let time = NaiveTime::from_hms_opt(hour, minute, 0).unwrap_or_default();
    (0..3).filter_map(|days| {
        let wanted = (today + Span::days(days)).and_time(time);
        // An hour that is skipped in spring
        let found = Local.from_local_datetime(&wanted);
        found.earliest().or_else(|| Local.from_local_datetime(&(wanted + Span::hours(1))).earliest()).map(|time| time.timestamp_millis())
    }).find(|time| *time > now).unwrap_or(now + 60_000)
}

/// The time on the clock.
pub fn shown(at: i64) -> String { Local.timestamp_millis_opt(at).single().map(|time| time.format("%H:%M").to_string()).unwrap_or_default() }

#[cfg(test)]
pub mod checks {
    use super::*;

    pub fn look_at(time: i64) -> bool { look(time).is_some() }
    pub fn left() -> Option<(i64, bool, bool)> { lock(&TIMER).as_ref().map(|timer| (timer.at - now(), timer.off, timer.told)) }
    /// Moves it, as if time had passed.
    pub fn pass(milliseconds: i64) { if let Some(timer) = lock(&TIMER).as_mut() { timer.at -= milliseconds; timer.set -= milliseconds } }
    pub fn turned_off() -> usize { *lock(&OFF) }

    #[test]
    fn typed_times() {
        for (text, wanted) in [("45", 45), ("45 min", 45), ("45m", 45), ("2 h", 120), ("2h", 120), ("1.5h", 90), ("1,5 h", 90), ("1 h 30", 90), ("1h30m", 90), ("1 h 30 min", 90), ("1:30", 90), ("2 hours", 120), ("2 std", 120), ("3 ч 5 мин", 185), ("2 jam 5 mnt", 125), ("24 h", 1440)] { assert_eq!(minutes(text), Some(wanted), "{text}") }
        for text in ["", "0", "-5", "h", "25 h", "1:75", "soon", "1441", "2 x"] { assert_eq!(minutes(text), None, "{text}") }
        for (text, wanted) in [("6", (6, 0)), ("6:00", (6, 0)), ("06:05", (6, 5)), ("18.30", (18, 30)), ("6 am", (6, 0)), ("6pm", (18, 0)), ("6:30 p.m.", (18, 30)), ("12 am", (0, 0)), ("12 pm", (12, 0)), ("0:00", (0, 0)), ("23:59", (23, 59))] { assert_eq!(clock(text), Some(wanted), "{text}") }
        for text in ["", "24", "24:00", "6:60", "13 pm", "0 am", "x", "6:5"] { assert_eq!(clock(text), None, "{text}") }
    }

    #[test]
    fn next_time() {
        let at = |day: u32, hour: u32, minute: u32| Local.with_ymd_and_hms(2026, 6, day, hour, minute, 0).unwrap().timestamp_millis();
        assert_eq!(next_after(at(10, 5, 0), 6, 0), at(10, 6, 0));
        assert_eq!(next_after(at(10, 22, 30), 6, 0), at(11, 6, 0), "tomorrow");
        assert_eq!(next_after(at(10, 6, 0), 6, 0), at(11, 6, 0), "not right now");
        assert_eq!(next_after(at(30, 23, 0), 0, 15), at(30, 23, 0) + 75 * 60_000, "into the next month");

        assert_eq!(shown(at(10, 6, 5)), "06:05");
        // Every hour of a year, also around the days when the clock changes: always ahead, and never more than a day and an hour.
        let mut time = Local.with_ymd_and_hms(2026, 1, 1, 0, 30, 0).unwrap().timestamp_millis();
        for step in 0..8760 { let ahead = next_after(time, step % 24, 0) - time; assert!(ahead > 0 && ahead <= 25 * 3_600_000, "{} {}", shown(time), step % 24); time += 3_600_000 }
    }
}
