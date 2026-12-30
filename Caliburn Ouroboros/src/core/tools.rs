//! Small helpers for threads, time and JSON.
use super::{Fail, Out};
use chrono::{DateTime, Local, NaiveDateTime, SubsecRound};
use serde_json::Value;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// A lock that keeps working after another thread failed while holding it.
pub fn lock<T: ?Sized>(what: &Mutex<T>) -> MutexGuard<'_, T> { what.lock().unwrap_or_else(PoisonError::into_inner) }

pub fn pause(milliseconds: u64) { std::thread::sleep(Duration::from_millis(milliseconds)) }

/// Runs the work for every item at the same time and waits for all of it.
pub fn together<I: Sync, T: Send>(items: &[I], work: impl Fn(&I) -> T + Sync) -> Vec<T> {
    let work = &work;
    std::thread::scope(|threads| {
        let running: Vec<_> = items.iter().map(|item| threads.spawn(move || work(item))).collect();
        running.into_iter().map(|one| one.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))).collect()
    })
}

/// Lets another thread stop something, also while it waits.
#[derive(Clone, Default)]
pub struct Stop(Arc<(Mutex<bool>, Condvar)>);

impl Stop {
    pub fn stop(&self) { *lock(&self.0.0) = true; self.0.1.notify_all(); }
    pub fn stopped(&self) -> bool { *lock(&self.0.0) }
    pub fn check(&self) -> Out { if self.stopped() { Err(Fail::Cancelled) } else { Ok(()) } }
    pub fn same(&self, other: &Stop) -> bool { Arc::ptr_eq(&self.0, &other.0) }

    pub fn sleep(&self, time: Duration) -> Out {
        let until = Instant::now() + time;
        let mut stopped = lock(&self.0.0);

        while !*stopped {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() { return Ok(()) }
            stopped = self.0.1.wait_timeout(stopped, left).unwrap_or_else(PoisonError::into_inner).0;
        }

        Err(Fail::Cancelled)
    }
}

/// Lets only a few in at a time.
pub struct Gate { room: Mutex<usize>, left: Condvar }

impl Gate {
    pub const fn new(room: usize) -> Self { Gate { room: Mutex::new(room), left: Condvar::new() } }

    pub fn enter(&self) -> Inside<'_> {
        let mut room = lock(&self.room);
        while *room == 0 { room = self.left.wait(room).unwrap_or_else(PoisonError::into_inner) }
        *room -= 1;
        Inside(self)
    }

    pub fn try_enter(&self) -> Option<Inside<'_>> {
        let mut room = lock(&self.room);
        if *room == 0 { return None }
        *room -= 1;
        Some(Inside(self))
    }
}

pub struct Inside<'a>(&'a Gate);
impl Drop for Inside<'_> { fn drop(&mut self) { *lock(&self.0.room) += 1; self.0.left.notify_one(); } }

/// How long one look may read logs. After a start of the app there can be hundreds of megabytes. The rest comes at the next look.
pub fn reading_time() -> Instant { Instant::now() + Duration::from_millis(if cfg!(test) { 10 } else { 200 }) }

/// The lines that have what is looked for. Going through the whole text at once is many times faster than line by line.
pub fn lines_with<'a>(text: &'a str, wanted: &'a regex::Regex) -> impl Iterator<Item = &'a str> {
    let mut from = 0;
    std::iter::from_fn(move || {
        let found = wanted.find_at(text, from)?;
        let start = text[from..found.start()].rfind('\n').map_or(from, |line| from + line + 1);
        let end = text[found.end()..].find('\n').map_or(text.len(), |line| found.end() + line);
        from = (end + 1).min(text.len());
        Some(text[start..end].trim_end_matches('\r'))
    })
}

/// Work that runs a moment after it was asked for the last time, so a burst becomes one run.
pub struct Later { due: Mutex<(bool, Option<Instant>)>, wake: Condvar, work: fn() }

impl Later {
    pub const fn new(work: fn()) -> Self { Later { due: Mutex::new((false, None)), wake: Condvar::new(), work } }

    pub fn after(&'static self, milliseconds: u64) { self.at(milliseconds, false) }
    /// The same, but what is asked for meanwhile does not put it off.
    pub fn within(&'static self, milliseconds: u64) { self.at(milliseconds, true) }

    fn at(&'static self, milliseconds: u64, keep: bool) {
        let mut due = lock(&self.due);
        if !keep || due.1.is_none() { due.1 = Some(Instant::now() + Duration::from_millis(milliseconds)) }
        if !std::mem::replace(&mut due.0, true) { std::thread::spawn(move || self.run()); }
        self.wake.notify_one();
    }

    /// Whether it was ever asked for.
    pub fn used(&self) -> bool { lock(&self.due).0 }

    fn run(&self) {
        let mut due = lock(&self.due);

        loop {
            due = match due.1 {
                None => self.wake.wait(due).unwrap_or_else(PoisonError::into_inner),
                Some(at) if at > Instant::now() => self.wake.wait_timeout(due, at - Instant::now()).unwrap_or_else(PoisonError::into_inner).0,
                Some(_) => {
                    due.1 = None;
                    drop(due);
                    if std::panic::catch_unwind(self.work).is_err() { super::log::warn("Work that was put off failed") }
                    lock(&self.due)
                }
            };
        }
    }
}

// Numbers and names

pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).expect("Windows gives random numbers");
    bytes
}

/// From the first number up to, but not including, the second.
pub fn random(from: u64, to: u64) -> u64 { from + u64::from_le_bytes(random_bytes()) % (to - from).max(1) }

/// 32 letters and digits that never come twice.
pub fn new_id() -> String { random_bytes::<16>().iter().map(|byte| format!("{byte:02x}")).collect() }

/// The same in the form Roblox expects for a session.
pub fn new_guid() -> String {
    let id = new_id();
    format!("{}-{}-4{}-a{}-{}", &id[..8], &id[8..12], &id[13..16], &id[17..20], &id[20..])
}

/// Milliseconds since 1970.
pub fn now() -> i64 { SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_millis() as i64) }

/// Only letters, digits and - _ . ~ stay as they are.
pub fn escape(text: &str) -> String {
    text.bytes().map(|byte| if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) { (byte as char).to_string() } else { format!("%{byte:02X}") }).collect()
}

pub fn same_text(one: &str, other: &str) -> bool { one.to_uppercase() == other.to_uppercase() }

pub fn cut_off(text: String) -> Option<String> { if text.trim().is_empty() { None } else { Some(text) } }

// Time

/// A point in time the way the account file keeps it: with the time zone, for UTC, or with neither.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moment { pub time: NaiveDateTime, zone: Zone }

#[derive(Clone, Copy, Debug, PartialEq)]
enum Zone { Unknown, Local, Utc }

impl Default for Moment { fn default() -> Self { Moment { time: chrono::NaiveDate::from_ymd_opt(1, 1, 1).unwrap_or_default().into(), zone: Zone::Unknown } } }

impl Moment {
    /// The file has room for 7 digits after the second.
    pub fn now() -> Self { Moment { time: Local::now().naive_local().trunc_subsecs(7), zone: Zone::Local } }
    pub fn known(&self) -> bool { chrono::Datelike::year(&self.time) >= 2000 }
    pub fn days_ago(&self) -> f64 { (Local::now().naive_local() - self.time).num_milliseconds() as f64 / 86_400_000.0 }

    pub fn read(text: &str) -> Option<Self> {
        if let Some(utc) = text.strip_suffix(['Z', 'z']) { return Some(Moment { time: naive(utc)?, zone: Zone::Utc }) }
        if let Ok(time) = DateTime::parse_from_rfc3339(text) { return Some(Moment { time: time.with_timezone(&Local).naive_local(), zone: Zone::Local }) }
        Some(Moment { time: naive(text)?, zone: Zone::Unknown })
    }

    /// Like 2026-01-02T03:04:05.1234567+01:00, without zeros at the end of the fraction.
    pub fn write(&self) -> String {
        let mut text = self.time.format("%Y-%m-%dT%H:%M:%S").to_string();
        let fraction = format!("{:07}", chrono::Timelike::nanosecond(&self.time) % 1_000_000_000 / 100);
        let fraction = fraction.trim_end_matches('0');
        if !fraction.is_empty() { text += &format!(".{fraction}") }

        match self.zone {
            Zone::Unknown => text,
            Zone::Utc => text + "Z",
            Zone::Local => text + &self.local().map_or("+00:00".into(), |time| time.format("%:z").to_string()),
        }
    }

    fn local(&self) -> Option<DateTime<Local>> { self.time.and_local_timezone(Local).earliest() }

    /// Milliseconds since 1970.
    pub fn millis(&self) -> i64 {
        let utc = self.time.and_utc().timestamp_millis();
        if self.zone == Zone::Utc { utc } else { self.local().map_or(utc, |time| time.timestamp_millis()) }
    }

    pub fn days_before_now(days: i64) -> Self { let now = Self::now(); Moment { time: now.time - chrono::Duration::days(days), ..now } }
}

fn naive(text: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S%.f").ok().or_else(|| Some(chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()?.into()))
}

// JSON

/// Reads values the forgiving way: a number may be written as text and the other way round.
pub trait Json {
    fn text(&self) -> Option<String>;
    fn words(&self) -> String;
    fn whole(&self) -> Option<i64>;
    fn real(&self) -> Option<f64>;
    fn yes(&self) -> bool;
    fn items(&self) -> &[Value];
}

impl Json for Value {
    fn text(&self) -> Option<String> {
        match self {
            Value::String(text) => Some(text.clone()),
            Value::Number(number) => Some(number.to_string()),
            Value::Bool(yes) => Some(if *yes { "True" } else { "False" }.into()),
            _ => None,
        }
    }

    /// The text, or an empty one.
    fn words(&self) -> String { self.text().unwrap_or_default() }

    fn whole(&self) -> Option<i64> {
        match self {
            Value::Number(number) => number.as_i64().or_else(|| number.as_f64().map(|value| value.round_ties_even() as i64)),
            Value::String(text) => text.trim().parse().ok(),
            _ => None,
        }
    }

    fn real(&self) -> Option<f64> { match self { Value::String(text) => text.trim().parse().ok(), other => other.as_f64() } }
    fn yes(&self) -> bool { match self { Value::Bool(yes) => *yes, Value::String(text) => text.trim().eq_ignore_ascii_case("true"), Value::Number(number) => number.as_f64() != Some(0.0), _ => false } }
    fn items(&self) -> &[Value] { self.as_array().map_or(&[], Vec::as_slice) }
}

/// Written over several lines, the way every file of the app is.
pub fn pretty(value: &Value) -> String { serde_json::to_string_pretty(value).unwrap_or_default().replace('\n', "\r\n") }
