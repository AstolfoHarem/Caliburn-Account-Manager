//! Finds free proxies in public lists, tests many of them at once, and keeps the user's own list in proxies.txt.
//! The window gets addresses and results, never the login of a proxy.
use super::address;
use super::proxies::{self, Kind, Proxy, read, read_any};
use crate::core::http::Ask;
use crate::core::tools::{Json, Stop, lock, pause};
use crate::core::{Fail, Out, log, paths, problem, settings, shell, ui};
use md5::{Digest, Md5};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::net::IpAddr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

windows::core::link!("kernel32.dll" "system" fn GetUserDefaultGeoName(name: *mut u16, size: i32) -> i32);
windows::core::link!("kernel32.dll" "system" fn GetGeoInfoEx(place: *const u16, kind: i32, text: *mut u16, size: i32) -> i32);

/// Public lists that are renewed every few minutes. The second one is only used when the first one is not there.
pub const LISTS: [&str; 2] = ["https://raw.githubusercontent.com/proxyscrape/free-proxy-list/main/proxies/all/data.json", "https://raw.githubusercontent.com/proxifly/free-proxy-list/main/proxies/all/data.json"];
/// How many are tested at the same time.
const AT_ONCE: usize = 100;
/// More than this is not taken from a list, so a search takes a minute or two.
const MOST: usize = 5000;

/// One of a public list.
#[derive(Clone, Debug, PartialEq)]
struct Found { proxy: Proxy, country: String, /// The list says that it can open secure pages. Many others can too, so they only come later.
    secure: bool }

/// The last ones that were found, until the window closes.
static FOUND: Mutex<Vec<(String, Found)>> = Mutex::new(vec![]);
/// What is being tested right now.
static WORK: Mutex<Option<Stop>> = Mutex::new(None);
static WRITING: Mutex<()> = Mutex::new(());

/// Names a proxy for the window without telling its login.
fn id(proxy: &Proxy) -> String { Md5::digest(proxy.line()).iter().map(|byte| format!("{byte:02x}")).collect() }

fn view(id: &str, proxy: &Proxy, country: &str) -> Value {
    json!({ "id": id, "type": match proxy.kind { Kind::Http => "HTTP", Kind::Socks4 => "SOCKS4", Kind::Socks5 => "SOCKS5" }, "address": proxy.place(), "login": !proxy.user.is_empty(), "country": country })
}

// The public lists

/// Reads a list. Addresses inside a home network are left out, so a list can't send the app to a router or another PC there.
fn read_list(text: &str) -> Vec<Found> {
    let list: Value = serde_json::from_str(text).unwrap_or_default();
    list.items().iter().filter_map(|entry| {
        let kind = match entry["protocol"].words().to_lowercase().as_str() { "http" | "https" => Kind::Http, "socks4" | "socks4a" => Kind::Socks4, "socks5" | "socks5h" => Kind::Socks5, _ => return None };
        let place: IpAddr = entry["ip"].text()?.parse().ok().filter(public)?;
        let port = u16::try_from(entry["port"].whole()?).ok().filter(|port| *port > 0)?;
        let country = [&entry["country_code"], &entry["geolocation"]["country"]].into_iter().filter_map(Json::text).find(|code| code.len() == 2 && code.bytes().all(|letter| letter.is_ascii_alphabetic())).unwrap_or_default().to_uppercase();
        let secure = kind != Kind::Http || entry["ssl"].yes() || entry["https"].yes();
        Some(Found { proxy: Proxy { kind, host: place.to_string(), port, user: String::new(), password: String::new() }, country, secure })
    }).collect()
}

fn public(place: &IpAddr) -> bool {
    match place {
        IpAddr::V4(place) => { let [one, two, ..] = place.octets(); !(place.is_private() || place.is_loopback() || place.is_link_local() || place.is_documentation() || one == 0 || one >= 224 || one == 100 && (64..128).contains(&two)) }
        IpAddr::V6(place) => place.segments()[0] & 0xe000 == 0x2000,
    }
}

/// Everything from a list, each only once: first the user's own country, and first those that are most likely to work.
fn load() -> Out<Vec<Found>> {
    let here = own_country();
    for list in LISTS {
        let mut all = match Ask::get(address(list)).send() {
            Ok(reply) if reply.ok() => read_list(&reply.body),
            Ok(reply) => { log::warn(&format!("A proxy list answered {}", reply.status)); continue }
            Err(error) => { log::warn(&format!("A proxy list: {error}")); continue }
        };
        let mut known = HashSet::new();
        all.retain(|found| known.insert(found.proxy.line()));
        all.sort_by_key(|found| (found.country != here, !found.secure));
        all.truncate(MOST);
        if !all.is_empty() { return Ok(all) }
    }
    problem("No proxy list could be loaded")
}

/// Loads the lists and tests everything in them. The window hears about each one with the event "proxies".
pub fn find() -> Out<Value> {
    let stop = begin();
    let all = load()?;
    stop.check()?;

    let all: Vec<(String, Found)> = all.into_iter().map(|found| (id(&found.proxy), found)).collect();
    let rows: Vec<_> = all.iter().map(|(id, found)| view(id, &found.proxy, &found.country)).collect();
    let codes: HashSet<String> = all.iter().map(|(_, found)| found.country.clone()).filter(|code| !code.is_empty()).collect();
    let countries: HashMap<String, String> = codes.into_iter().map(|code| { let name = country_name(&code); (code, name) }).collect();
    let list: Vec<_> = all.iter().map(|(id, found)| (id.clone(), found.proxy.clone())).collect();
    { let work = lock(&WORK); if !work.as_ref().is_some_and(|now| now.same(&stop)) { return Err(Fail::Cancelled) } *lock(&FOUND) = all; }
    ui::push("proxies", json!({ "found": rows, "countries": countries }));

    let working = try_all(&list, &stop);
    log::info(&format!("Proxies: {} found, {working} working", list.len()));
    stop.check()?;
    Ok(json!({ "working": working }))
}

/// Tests the user's own ones.
pub fn check() -> Out<Value> {
    let stop = begin();
    let list: Vec<_> = saved()?.into_iter().map(|proxy| (id(&proxy), proxy)).collect();
    let working = try_all(&list, &stop);
    stop.check()?;
    Ok(json!({ "working": working }))
}

/// Ends what is running and starts something new.
fn begin() -> Stop {
    let stop = Stop::default();
    if let Some(old) = lock(&WORK).replace(stop.clone()) { old.stop() }
    stop
}

pub fn cancel() { if let Some(work) = lock(&WORK).take() { work.stop() } }
/// The window was closed, so nothing of the search is needed any more.
pub fn close() { cancel(); *lock(&FOUND) = vec![]; }

/// Tests a list and tells the window every moment what is new. Returns how many work.
fn try_all(list: &[(String, Proxy)], stop: &Stop) -> usize {
    let time = Duration::from_millis(settings::number("General", "ProxyTimeout", 100.0, 10000.0) as u64);
    let (next, fresh) = (AtomicUsize::new(0), Mutex::new(vec![]));
    let (mut done, mut working) = (0, 0);

    std::thread::scope(|scope| {
        let hands: Vec<_> = (0..AT_ONCE.min(list.len())).filter_map(|_| std::thread::Builder::new().stack_size(1024 * 1024).spawn_scoped(scope, || {
            while let (false, Some((id, proxy))) = (stop.stopped(), list.get(next.fetch_add(1, Ordering::Relaxed))) {
                let time = proxies::steady(proxy, time).ok().map(|time| time.as_millis().max(1) as u64);
                lock(&fresh).push((id, time));
            }
        }).ok()).collect();

        loop {
            let over = hands.iter().all(|hand| hand.is_finished());
            let news = std::mem::take(&mut *lock(&fresh));
            done += news.len();
            working += news.iter().filter(|(_, time)| time.is_some()).count();
            if !news.is_empty() && !stop.stopped() { ui::push("proxies", json!({ "tested": news, "done": done, "total": list.len() })) }
            if over { break }
            pause(200)
        }
    });
    working
}

// Countries

fn text_of(read: impl Fn(*mut u16, i32) -> i32) -> String {
    let mut text = [0u16; 128];
    let length = read(text.as_mut_ptr(), text.len() as i32).max(1) as usize - 1; // counts the zero at the end
    String::from_utf16_lossy(&text[..length.min(text.len())])
}
/// The two letters of the country Windows is set to.
fn own_country() -> String { text_of(|text, size| unsafe { GetUserDefaultGeoName(text, size) }) }
/// The name Windows has for a country.
fn country_name(code: &str) -> String {
    const NAME: i32 = 8;
    let place: Vec<u16> = code.encode_utf16().chain([0]).collect();
    let name = text_of(|text, size| unsafe { GetGeoInfoEx(place.as_ptr(), NAME, text, size) });
    if name.is_empty() { code.into() } else { name }
}

// The user's own list

fn file() -> Out<String> {
    match std::fs::read_to_string(paths::proxies()) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(_) => problem("proxies.txt could not be read"), // it is not replaced then
    }
}

fn proxy_in(line: &str) -> Option<Proxy> { let line = line.trim_start_matches('\u{feff}').trim(); if line.is_empty() || line.starts_with('#') { None } else { read(line) } }

fn saved() -> Out<Vec<Proxy>> {
    let mut all: Vec<Proxy> = vec![];
    for proxy in file()?.lines().filter_map(proxy_in) { if !all.contains(&proxy) { all.push(proxy) } }
    Ok(all)
}

pub fn list() -> Out<Value> {
    let known: HashMap<String, String> = lock(&FOUND).iter().map(|(id, found)| (id.clone(), found.country.clone())).collect();
    let rows: Vec<_> = saved()?.iter().map(|proxy| { let id = id(proxy); view(&id, proxy, known.get(&id).map_or("", |code| code)) }).collect();
    Ok(json!({ "saved": rows, "here": own_country() }))
}

/// Puts new ones at the end. Everything else in the file stays as it is. Returns how many were new.
fn put(new: Vec<Proxy>) -> Out<usize> {
    let _one = lock(&WRITING);
    let mut text = file()?;
    let mut known: HashSet<String> = text.lines().filter_map(proxy_in).map(|proxy| proxy.line()).collect();
    let lines: Vec<String> = new.iter().map(Proxy::line).filter(|line| known.insert(line.clone())).collect();
    if lines.is_empty() { return Ok(0) }

    if !text.is_empty() && !text.ends_with('\n') { text.push_str("\r\n") }
    for line in &lines { text.push_str(line); text.push_str("\r\n") }
    paths::write_safely(&paths::proxies(), text.as_bytes())?;
    Ok(lines.len())
}

/// Keeps some of the found ones.
pub fn save(ids: &[String]) -> Out<Value> {
    let new = lock(&FOUND).iter().filter(|(id, _)| ids.contains(id)).map(|(_, found)| found.proxy.clone()).collect();
    put(new)?;
    list()
}

/// Adds typed ones, one per line.
pub fn add(text: &str) -> Out<Value> {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#')).collect();
    let new: Vec<Proxy> = lines.iter().filter_map(|line| read_any(line)).filter(|proxy| proxy.host.contains(['.', ':']) || proxy.host == "localhost").collect();
    if new.is_empty() { return problem("There is no proxy in this text") }
    let wrong = lines.len() - new.len();
    let added = put(new)?;
    let mut answer = list()?;
    answer["added"] = added.into();
    answer["wrong"] = wrong.into();
    Ok(answer)
}

pub fn remove(ids: &[String]) -> Out<Value> {
    {
        let _one = lock(&WRITING);
        let text = file()?;
        let left: String = text.split_inclusive('\n').filter(|line| !proxy_in(line).is_some_and(|proxy| ids.contains(&id(&proxy)))).collect();
        if left != text { paths::write_safely(&paths::proxies(), left.as_bytes())? }
    }
    list()
}

/// Copies them as they are written in proxies.txt.
pub fn copy(ids: &[String]) -> Out {
    let mut lines: Vec<String> = saved()?.iter().filter(|proxy| ids.contains(&id(proxy))).map(Proxy::line).collect();
    for (_, found) in lock(&FOUND).iter().filter(|(id, _)| ids.contains(id)) { let line = found.proxy.line(); if !lines.contains(&line) { lines.push(line) } }
    shell::copy(&lines.join("\r\n"))
}

#[cfg(test)]
#[path = "scraper_checks.rs"]
mod checks;
