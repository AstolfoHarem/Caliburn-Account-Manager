//! Every request to Roblox goes through here. Cookies are only ever attached to roblox.com addresses.
use super::account::Account;
use super::tools::{Json, Stop, escape, lock};
use super::{Fail, Out, log, problem, shell};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};
use ureq::http::Uri;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::{Agent, Proxy, ProxyProtocol};

pub const COOKIE_NAME: &str = ".ROBLOSECURITY";
pub const BROWSER: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// What came back. Status 0 means that nothing did.
#[derive(Clone, Default)]
pub struct Reply { pub status: u16, pub body: String, pub problem: Option<String>, pub headers: Vec<(String, String)> }

impl Reply {
    pub fn ok(&self) -> bool { (200..300).contains(&self.status) }
    pub fn offline(&self) -> bool { self.status == 0 }
    /// The answer as JSON, or null when it is something else.
    pub fn json(&self) -> Value { serde_json::from_str(self.body.trim_start_matches('\u{FEFF}')).unwrap_or_default() }
    fn all<'a>(&'a self, name: &'a str) -> impl DoubleEndedIterator<Item = &'a str> { self.headers.iter().filter(move |header| header.0.eq_ignore_ascii_case(name)).map(|header| header.1.as_str()) }
    pub fn header(&self, name: &str) -> String { self.all(name).next().unwrap_or_default().into() }

    pub fn cookie(&self, name: &str) -> String {
        let value = |cookie: &str| { let (found, rest) = cookie.split_once('=')?; found.eq_ignore_ascii_case(name).then(|| rest.split(';').next().unwrap_or_default().to_string()) };
        self.all("Set-Cookie").rev().find_map(value).unwrap_or_default()
    }

    /// A short reason that can be shown to the user.
    pub fn reason(&self) -> String {
        if self.offline() { return self.problem.clone().unwrap_or_else(|| "No connection to Roblox".into()) }
        if self.status == 429 { return "Roblox is limiting requests. Try again in a minute".into() }

        let error = &self.json()["errors"][0];
        let message = error["userFacingMessage"].text().or_else(|| error["message"].text()).unwrap_or_default();
        if message.trim().is_empty() { format!("Roblox answered {}", self.status) } else { format!("{message} ({})", self.status) }
    }
}

#[derive(Clone, Default)]
enum Body { #[default] None, Json(String), Form(String) }

/// A request that is put together step by step and then sent.
#[derive(Clone, Default)]
pub struct Ask<'a> { method: &'static str, url: String, by: Option<&'a Account>, body: Body, referer: Option<&'a str>, agent: Option<&'a str>, stop: Option<&'a Stop>, quietly: bool }

impl<'a> Ask<'a> {
    pub fn new(method: &'static str, url: impl Into<String>) -> Self { Ask { method, url: url.into(), ..Default::default() } }
    pub fn get(url: impl Into<String>) -> Self { Self::new("GET", url) }
    pub fn post(url: impl Into<String>) -> Self { Self::new("POST", url) }
    /// With the cookie of this account.
    pub fn by(mut self, account: &'a Account) -> Self { self.by = Some(account); self }
    pub fn maybe_by(mut self, account: Option<&'a Account>) -> Self { self.by = account; self }
    pub fn json(mut self, value: Value) -> Self { self.body = Body::Json(value.to_string()); self }
    pub fn form(mut self, values: &[(&str, &str)]) -> Self {
        let escaped = |text| escape(text).replace("%20", "+");
        self.body = Body::Form(values.iter().map(|(name, value)| format!("{}={}", escaped(name), escaped(value))).collect::<Vec<_>>().join("&"));
        self
    }
    pub fn referer(mut self, referer: &'a str) -> Self { self.referer = Some(referer); self }
    pub fn agent(mut self, agent: &'a str) -> Self { self.agent = Some(agent); self }
    pub fn stop(mut self, stop: &'a Stop) -> Self { self.stop = Some(stop); self }

    /// The app asks this by itself. When Roblox wants fewer requests it is not sent at all, so there is room for what somebody waits for.
    pub fn quietly(mut self, yes: bool) -> Self { self.quietly = yes; self }

    pub fn send(self) -> Out<Reply> {
        if self.quietly && resting(&self.url).is_some() { return Ok(Reply { status: 429, ..Default::default() }) }
        let reply = self.once(self.by.and_then(|account| account.read(|data| data.csrf.clone())))?;
        let token = reply.header("x-csrf-token");
        if self.method == "GET" || reply.status != 403 || token.is_empty() { return Ok(reply) }

        // Roblox answers the first write of a session with the token it wants to see.
        if let Some(account) = self.by { account.edit(|data| data.csrf = Some(token.clone())) }
        self.once(Some(token))
    }

    fn once(&self, csrf: Option<String>) -> Out<Reply> {
        let address: Uri = self.url.parse().map_err(|_| Fail::Error("This address can't be used".into()))?;
        let mut headers = vec![("User-Agent", self.agent.unwrap_or(BROWSER).to_string()), ("Accept", "application/json, text/plain, */*".into())];

        if let Some(account) = self.by {
            if address.scheme_str() != Some("https") || !is_roblox(address.host().unwrap_or_default()) { return Err(Fail::Error("Cookies are only sent to roblox.com".into())) }
            headers.push(("Cookie", format!("{COOKIE_NAME}={}", account.read(|data| data.token.clone()))));
        }

        if let Some(csrf) = csrf.filter(|csrf| !csrf.is_empty()) { headers.push(("X-CSRF-TOKEN", csrf)) }
        if let Some(referer) = self.referer { headers.push(("Referer", referer.into())) }

        let (kind, body) = match &self.body {
            Body::None if self.method == "GET" => (None, None),
            Body::None => (Some("application/json; charset=utf-8"), Some(String::new())),
            Body::Json(text) => (Some("application/json; charset=utf-8"), Some(text.clone())),
            Body::Form(text) => (Some("application/x-www-form-urlencoded"), Some(text.clone())),
        };
        if let Some(kind) = kind { headers.push(("Content-Type", kind.into())) }

        let request = Request { method: self.method, url: self.url.clone(), headers, body: body.map(String::into_bytes) };

        let answer = match self.stop {
            None => answer(&request),
            Some(stop) => stoppable(request, stop)?,
        };

        let mut reply = Reply::default();

        match answer {
            Ok(answer) => {
                if lock(&UNREACHED).as_mut().is_some_and(|all| all.remove(address.host().unwrap_or_default())) { log::info(&format!("{} answers again", address.host().unwrap_or_default())) }
                note_limit(address.host().unwrap_or_default(), &answer);
                reply = Reply { status: answer.status, body: String::from_utf8_lossy(&answer.body).into_owned(), problem: None, headers: answer.headers };
                if let Some(account) = self.by.filter(|_| reply.ok()) { account.renew(&reply.cookie(COOKIE_NAME)) }
            }
            Err(Trouble::Slow) => reply.problem = Some("Roblox took too long to answer".into()),
            Err(Trouble::Offline(reason)) => {
                reply.problem = Some("No connection to Roblox".into());
                // Once is enough until it answers again.
                if lock(&UNREACHED).get_or_insert_default().insert(address.host().unwrap_or_default().into()) { log::warn(&format!("{} {}{}: {reason}", self.method, address.host().unwrap_or_default(), address.path())) }
            }
        }

        Ok(reply)
    }
}

/// The addresses that could not be reached the last time.
static UNREACHED: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// The parts of Roblox that asked for fewer requests: until when, and how often in a row.
static LIMITS: Mutex<Option<HashMap<String, (Instant, u32)>>> = Mutex::new(None);

/// How long nothing should be asked there.
pub fn resting(url: &str) -> Option<Duration> { let host = host(url)?.1; lock(&LIMITS).as_ref()?.get(&host)?.0.checked_duration_since(Instant::now()) }

/// A minute the first time, twice as long each time after that, or what Roblox says.
fn note_limit(host: &str, answer: &Answer) {
    let mut limits = lock(&LIMITS);
    if answer.status != 429 { if let Some(limits) = limits.as_mut() { limits.remove(host); } return }

    let limit = limits.get_or_insert_default().entry(host.into()).or_insert((Instant::now(), 0));
    if limit.1 > 0 && limit.0 > Instant::now() { return }
    let wanted = answer.headers.iter().find(|header| header.0.eq_ignore_ascii_case("retry-after")).and_then(|header| header.1.trim().parse::<u64>().ok()).unwrap_or(0);
    let seconds = (60 << limit.1.min(3)).max(wanted).min(900);
    *limit = (Instant::now() + Duration::from_secs(seconds), limit.1 + 1);
    log::warn(&format!("{host} is limiting requests, the app waits {seconds} s before it asks by itself again"));
}

/// Waits for the answer on another thread, so it can be given up right away.
fn stoppable(request: Request, stop: &Stop) -> Out<Result<Answer, Trouble>> {
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || send.send(answer(&request)));

    loop {
        stop.check()?;
        match receive.recv_timeout(Duration::from_millis(50)) {
            Ok(answer) => return Ok(answer),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(_) => return Ok(Err(Trouble::Offline("the request failed".into()))),
        }
    }
}

pub fn is_roblox(host: &str) -> bool { let host = host.to_ascii_lowercase(); host == "roblox.com" || host.ends_with(".roblox.com") }

/// The body of a page that needs no login.
pub fn get(url: &str) -> Out<String> {
    let reply = Ask::get(url).send()?;
    if reply.ok() { Ok(reply.body) } else { problem(reply.reason()) }
}

/// The bytes behind an address. No login, no redirects.
pub fn bytes(url: &str) -> Out<Vec<u8>> {
    let request = Request { method: "GET", url: url.into(), headers: vec![("User-Agent", BROWSER.into()), ("Accept", "image/*".into())], body: None };

    match answer(&request) {
        Ok(answer) if answer.status == 200 => Ok(answer.body),
        Ok(answer) => problem(format!("The server answered {}", answer.status)),
        Err(Trouble::Slow) => problem("The server took too long to answer"),
        Err(Trouble::Offline(_)) => problem("No connection"),
    }
}

/// The address a redirect leads to.
pub fn follow(from: &str, to: &str) -> Option<String> {
    let base: Uri = from.parse().ok()?;
    let origin = format!("{}://{}", base.scheme_str()?, base.authority()?);

    let next = if to.is_empty() { return None }
        else if to.contains("://") { to.to_string() }
        else if to.starts_with("//") { format!("{}:{to}", base.scheme_str()?) }
        else if to.starts_with('/') { origin + to }
        else { format!("{origin}{}/{to}", base.path().rsplit_once('/').map_or("", |path| path.0)) };

    next.parse::<Uri>().ok().map(|_| next)
}

pub fn host(url: &str) -> Option<(String, String)> { let uri: Uri = url.parse().ok()?; Some((uri.scheme_str()?.into(), uri.host()?.into())) }

// The network itself

pub struct Request { pub method: &'static str, pub url: String, pub headers: Vec<(&'static str, String)>, pub body: Option<Vec<u8>> }
#[derive(Default)]
pub struct Answer { pub status: u16, pub headers: Vec<(String, String)>, pub body: Vec<u8> }
pub enum Trouble { Slow, Offline(String) }

type Handler = Arc<dyn Fn(&Request) -> Result<Answer, Trouble> + Send + Sync>;
type Downloads = Arc<dyn Fn(&str) -> Option<Vec<u8>> + Send + Sync>;
static HANDLER: Mutex<Option<Handler>> = Mutex::new(None);
static DOWNLOADS: Mutex<Option<Downloads>> = Mutex::new(None);

/// Tests answer requests themselves, so no real one is made.
pub fn answer_with(handler: impl Fn(&Request) -> Result<Answer, Trouble> + Send + Sync + 'static) { *lock(&HANDLER) = Some(Arc::new(handler)) }
/// The same for downloaded files. Nothing means that a file does not exist.
pub fn download_with(files: impl Fn(&str) -> Option<Vec<u8>> + Send + Sync + 'static) { *lock(&DOWNLOADS) = Some(Arc::new(files)) }
#[cfg(test)]
pub fn download_from_network() { *lock(&DOWNLOADS) = None }

pub fn answer(request: &Request) -> Result<Answer, Trouble> {
    let handler = lock(&HANDLER).clone();
    match handler { Some(handler) => handler(request), None => network(request) }
}

/// Sends a request over the network.
pub fn network(request: &Request) -> Result<Answer, Trouble> {
    let trouble = |error: ureq::Error| if matches!(error, ureq::Error::Timeout(_)) { Trouble::Slow } else { Trouble::Offline(error.to_string()) };

    let mut ready = ureq::http::Request::builder().method(request.method).uri(&request.url);
    for (name, value) in &request.headers { ready = ready.header(*name, value) }
    let broken = |error: ureq::http::Error| Trouble::Offline(error.to_string());

    let reply = match &request.body {
        // A clip takes longer on a slow line.
        Some(body) if body.len() > 1_000_000 => { let agent = agent(); let time = Duration::from_secs(30 + body.len() as u64 / 25_000); agent.run(agent.configure_request(ready.body(body.as_slice()).map_err(broken)?).timeout_global(Some(time)).build()) }
        Some(body) => agent().run(ready.body(body.as_slice()).map_err(broken)?),
        None => agent().run(ready.body(()).map_err(broken)?),
    };

    let (head, body) = reply.map_err(trouble)?.into_parts();
    let headers = head.headers.iter().map(|(name, value)| (name.to_string(), String::from_utf8_lossy(value.as_bytes()).into_owned())).collect();
    Ok(Answer { status: head.status.as_u16(), headers, body: body.into_with_config().limit(64 * 1024 * 1024).read_to_vec().map_err(trouble)? })
}

/// The connections stay open for the next request. Another proxy in the Windows settings needs new ones.
fn agent() -> Agent {
    static KEPT: Mutex<Option<(String, Agent)>> = Mutex::new(None);
    let proxy = proxy_setting();
    let mut kept = lock(&KEPT);
    if let Some((_, agent)) = kept.as_ref().filter(|kept| kept.0 == proxy) { return agent.clone() }

    let agent = settings().max_redirects(0).timeout_global(Some(Duration::from_secs(30))).build().new_agent();
    *kept = Some((proxy, agent.clone()));
    agent
}

fn settings() -> ureq::config::ConfigBuilder<ureq::typestate::AgentScope> {
    let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
    Agent::config_builder().http_status_as_error(false).tls_config(tls).proxy(read_proxy(&proxy_setting()))
}

const INTERNET: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";

/// The proxy from the Windows settings and the addresses it is not used for, or nothing.
fn proxy_setting() -> String {
    if shell::user_number(INTERNET, "ProxyEnable") != Some(1) { return String::new() }
    let read = |name| shell::user_text(INTERNET, name).unwrap_or_default();
    format!("{}\n{}", read("ProxyServer"), read("ProxyOverride"))
}

/// Either one address for everything, or one per protocol: http=host:port;https=host:port
fn read_proxy(setting: &str) -> Option<Proxy> {
    let (server, direct) = setting.split_once('\n')?;
    let part = |name: &str| server.split(';').find_map(|part| part.trim().strip_prefix(name)?.strip_prefix('='));
    let (address, protocol) = if !server.contains('=') { (server, ProxyProtocol::Http) } else if let Some(address) = part("https").or_else(|| part("http")) { (address, ProxyProtocol::Http) } else { (part("socks")?, ProxyProtocol::Socks4) };
    let address = address.rsplit("://").next()?.trim_end_matches('/');
    let (host, port) = address.rsplit_once(':').and_then(|(host, port)| Some((host, port.parse().ok()?))).unwrap_or((address, 80));
    if host.is_empty() { return None }

    let proxy = direct.split(';').map(str::trim).filter(|name| !name.is_empty() && *name != "<local>").fold(Proxy::builder(protocol).host(host).port(port), |proxy, name| proxy.no_proxy(name));
    proxy.build().ok()
}

/// Downloads a file and reports how much of it has arrived, 0 to 1.
pub fn download(url: &str, file: &Path, progress: &(dyn Fn(f64) + Sync), stop: &AtomicBool) -> Out {
    let ready = lock(&DOWNLOADS).clone();

    if let Some(files) = ready {
        std::fs::write(file, files(url).ok_or_else(|| Fail::Error("The server answered 404".into()))?)?;
        progress(1.0);
        return if stop.load(Ordering::Relaxed) { Err(Fail::Cancelled) } else { Ok(()) };
    }

    // The network is read on another thread, so stopping does not have to wait for it.
    enum Step { Share(f64), End(Out) }
    let (send, receive) = mpsc::channel();
    let (url, file, given_up) = (url.to_string(), file.to_path_buf(), Arc::new(AtomicBool::new(false)));
    let up = given_up.clone();

    std::thread::spawn(move || {
        let end = fetch(&url, &file, &|share| { let _ = send.send(Step::Share(share)); }, &up);
        let _ = send.send(Step::End(end));
    });

    loop {
        if stop.load(Ordering::Relaxed) { given_up.store(true, Ordering::Relaxed); return Err(Fail::Cancelled) }

        match receive.recv_timeout(Duration::from_millis(100)) {
            Ok(Step::Share(share)) => progress(share),
            Ok(Step::End(end)) => return end,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(_) => return Err(Fail::Error("The download failed".into())),
        }
    }
}

fn fetch(url: &str, file: &Path, progress: &dyn Fn(f64), given_up: &AtomicBool) -> Out {
    let failed = |error: ureq::Error| Fail::Error(error.to_string());
    let agent = settings().user_agent("CaliburnAccountManager").accept_encoding("identity").timeout_connect(Some(Duration::from_secs(30))).timeout_per_read(Some(Duration::from_secs(60))).build().new_agent();

    let reply = agent.get(url).call().map_err(failed)?;
    if !reply.status().is_success() { return Err(Fail::Error(format!("The server answered {}", reply.status()))) }

    let total = reply.body().content_length().unwrap_or(0);
    let mut source = reply.into_body().into_with_config().limit(u64::MAX).reader();
    let mut target = std::fs::File::create(file)?;
    let mut buffer = vec![0; 128 * 1024];
    let mut done = 0;

    loop {
        let count = source.read(&mut buffer)?;
        if count == 0 { break }
        if given_up.load(Ordering::Relaxed) { return Err(Fail::Cancelled) }
        target.write_all(&buffer[..count])?;
        done += count as u64;
        if total > 0 { progress(done as f64 / total as f64) }
    }

    if total > 0 && done != total { return Err(Fail::Error("The download stopped early".into())) }
    Ok(())
}
