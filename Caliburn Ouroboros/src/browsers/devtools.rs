//! One page, driven through the DevTools protocol. Chromium browsers and CefSharp share it.
use super::wire::{Wire, lock, reason};
use crate::core::{Out, http::COOKIE_NAME, log};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// How a script is run in every browser with DevTools.
pub fn evaluate(script: &str) -> Value { json!({ "expression": script, "awaitPromise": true, "returnByValue": true, "userGesture": true }) }

/// The result of a script as text.
pub fn text_of(value: &Value) -> String {
    match value { Value::Null => String::new(), Value::String(text) => text.clone(), other => other.to_string() }
}

/// The result of `Runtime.evaluate`. A script that failed counts as no result.
pub fn result(answer: &Value) -> String {
    let error = &answer["exceptionDetails"];
    if !error.is_null() { log::warn(&format!("Script: {}", error["exception"]["description"].as_str().or(error["text"].as_str()).unwrap_or("failed"))); return String::new(); }
    text_of(&answer["result"]["value"])
}

/// One year from now, in seconds since 1970.
pub fn next_year() -> u64 { std::time::UNIX_EPOCH.elapsed().map_or(0, |time| time.as_secs()) + 365 * 24 * 60 * 60 }

pub fn cookie(value: &str) -> Value { json!({ "name": COOKIE_NAME, "value": value, "domain": ".roblox.com", "path": "/", "httpOnly": true, "secure": true, "expires": next_year() }) }
pub fn cookies() -> Value { json!({ "urls": ["https://www.roblox.com/"] }) }
pub fn cookie_in(answer: &Value) -> Option<String> {
    answer["cookies"].as_array()?.iter().find(|cookie| cookie["name"] == COOKIE_NAME)?["value"].as_str().map(str::to_string)
}

/// Which document the page shows and how far it is.
#[derive(Default)]
struct Loading { frame: String, loader: String, done: HashSet<String> }

pub struct Page { pub wire: Arc<Wire>, pub session: Option<String>, loading: Mutex<Loading>, changed: Condvar, gone: AtomicBool }

impl Page {
    pub fn new(wire: Arc<Wire>, session: Option<String>) -> Page { Page { wire, session, loading: Mutex::default(), changed: Condvar::new(), gone: AtomicBool::new(false) } }

    pub fn ask(&self, method: &str, params: Value, seconds: u64) -> Out<Value> { self.wire.ask(self.session.as_deref(), method, params, seconds) }

    pub fn closed(&self) -> bool { self.gone.load(Ordering::SeqCst) || self.wire.ended() }
    pub fn close(&self) { self.gone.store(true, Ordering::SeqCst); }

    /// Starts listening to the page. Its events have to go to `hear`.
    pub fn start(&self) -> Out {
        self.ask("Page.enable", json!({}), 30)?;
        let tree = self.ask("Page.getFrameTree", json!({}), 30)?;
        lock(&self.loading).frame = tree["frameTree"]["frame"]["id"].as_str().unwrap_or_default().into();
        self.ask("Page.setLifecycleEventsEnabled", json!({ "enabled": true }), 30)?;
        Ok(())
    }

    pub fn hear(&self, event: &Value) {
        if event["method"] != "Page.lifecycleEvent" { return; }
        let (event, mut loading) = (&event["params"], lock(&self.loading));
        if event["frameId"] != loading.frame.as_str() { return; }

        let (name, loader) = (event["name"].as_str().unwrap_or_default(), event["loaderId"].as_str().unwrap_or_default());
        if name == "init" || loading.loader.is_empty() { loading.loader = loader.into(); loading.done.clear(); }
        if loader == loading.loader { loading.done.insert(name.into()); }
        self.changed.notify_all();
    }

    /// Opens a page and waits until it got as far as `state`. A page that does not load is no failure, the user sees it.
    pub fn go(&self, url: &str, referrer: Option<&str>, state: &str, seconds: u64) -> Out {
        let (until, before) = (Instant::now() + Duration::from_secs(seconds), lock(&self.loading).loader.clone());
        let mut params = json!({ "url": url });
        if let Some(referrer) = referrer { params["referrer"] = referrer.into(); }

        let problem = match self.ask("Page.navigate", params, seconds) {
            Err(error) if self.closed() => return Err(error),
            Err(error) => reason(&error),
            Ok(answer) => match (answer["errorText"].as_str(), answer["loaderId"].as_str()) {
                (Some(error), _) if !error.is_empty() => error.to_string(),
                (_, None) => return Ok(()), // only jumped to another part of the same page
                _ => {
                    let mut loading = lock(&self.loading);
                    loop {
                        if self.closed() || loading.loader != before && loading.done.contains(state) { return Ok(()); }
                        let left = until.saturating_duration_since(Instant::now());
                        if left.is_zero() { break "it takes too long".to_string(); }
                        loading = self.changed.wait_timeout(loading, left.min(Duration::from_millis(500))).unwrap_or_else(|poisoned| poisoned.into_inner()).0;
                    }
                }
            },
        };
        log::warn(&format!("The page did not finish loading: {problem}"));
        Ok(())
    }

    /// Runs JavaScript and returns its result as text. A script that fails, for example because the page changed while it ran, returns nothing.
    pub fn run(&self, script: &str, seconds: u64) -> Out<String> {
        match self.ask("Runtime.evaluate", evaluate(script), seconds) {
            Ok(answer) => Ok(result(&answer)),
            Err(error) if self.closed() => Err(error),
            Err(error) => { log::warn(&format!("Script: {}", reason(&error))); Ok(String::new()) }
        }
    }

    pub fn set_cookie(&self, value: &str) -> Out { self.ask("Network.setCookie", cookie(value), 30).map(|_| ()) }
    pub fn cookie(&self) -> Out<Option<String>> { Ok(cookie_in(&self.ask("Network.getCookies", cookies(), 30)?)) }
}
