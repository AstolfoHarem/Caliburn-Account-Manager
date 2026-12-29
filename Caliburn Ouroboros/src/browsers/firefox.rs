//! An installed Firefox, controlled through WebDriver BiDi, in a temporary profile.
use super::process::{self, Running};
use super::wire::{Wire, connect, fail, reason};
use super::{Session, devtools::{next_year, text_of}, headless};
use crate::core::{Out, http::COOKIE_NAME, log};
use crate::browsers::Area;
use serde_json::{Value, json};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const PREFERENCES: &str = r#"user_pref("remote.prefs.recommended", true);
user_pref("browser.shell.checkDefaultBrowser", false);
user_pref("browser.aboutwelcome.enabled", false);
user_pref("datareporting.policy.dataSubmissionEnabled", false);
user_pref("signon.rememberSignons", false);
user_pref("browser.startup.page", 0);"#;

pub struct Firefox { wire: Arc<Wire>, tab: String, ended: AtomicBool, running: Arc<Running> }

impl Firefox {
    pub fn open(program: &str, area: Area) -> Out<Firefox> {
        let profile = process::profile("firefox");
        std::fs::create_dir_all(&profile).map_err(fail)?;
        std::fs::write(profile.join("user.js"), PREFERENCES).map_err(fail)?;

        let port = free_port()?;
        let mut command = std::process::Command::new(program);
        // The quotes belong around the folder, not around the whole argument.
        command.raw_arg(format!("-profile \"{}\" -no-remote -new-instance -remote-debugging-port {port} -width {} -height {}{} about:blank", profile.display(), area.width, area.height, if headless() { " -headless" } else { "" }));

        let running = Running::start(command, profile)?;
        let opened = Firefox::attach(program, port, &running);
        if opened.is_err() { let running = running.clone(); std::thread::spawn(move || running.clean(Duration::from_secs(1))); }
        opened
    }

    fn attach(program: &str, port: u16, running: &Arc<Running>) -> Out<Firefox> {
        let until = Instant::now() + Duration::from_secs(45);
        let wire = loop {
            let ending = running.clone();
            match connect(port, "/session", |_, _| {}, move || ending.clean(Duration::from_secs(10))) {
                Ok(wire) => break wire,
                Err(error) if Instant::now() > until || running.ended() && Instant::now() + Duration::from_secs(30) > until => return Err(error),
                Err(_) => std::thread::sleep(Duration::from_millis(300)),
            }
        };

        // The program that was started may only have started the real one.
        if let Some(process) = process::listener(port).filter(|process| process.program().is_some_and(|file| file.file_name() == Path::new(program).file_name())) { running.add(process); }

        wire.ask(None, "session.new", json!({ "capabilities": {} }), 60)?;
        let tree = wire.ask(None, "browsingContext.getTree", json!({}), 60)?;
        let tab = tree["contexts"][0]["context"].as_str().ok_or_else(|| fail("Firefox opened no tab"))?.to_string();
        Ok(Firefox { wire, tab, ended: AtomicBool::new(false), running: running.clone() })
    }

    fn ask(&self, method: &str, params: Value) -> Out<Value> { self.wire.ask(None, method, params, 120) }
}

fn free_port() -> Out<u16> { std::net::TcpListener::bind("127.0.0.1:0").and_then(|listener| listener.local_addr()).map(|address| address.port()).map_err(fail) }

impl Session for Firefox {
    fn closed(&self) -> bool { self.ended.load(Ordering::SeqCst) || self.wire.ended() }

    fn go(&self, url: &str) -> Out {
        match self.ask("browsingContext.navigate", json!({ "context": self.tab, "url": url, "wait": "interactive" })) {
            Err(error) if self.closed() => Err(error),
            Err(error) => { log::warn(&format!("The page did not finish loading: {}", reason(&error))); Ok(()) }
            Ok(_) => Ok(()),
        }
    }

    fn run(&self, script: &str) -> Out<String> {
        match self.ask("script.evaluate", json!({ "expression": script, "target": { "context": self.tab }, "awaitPromise": true, "userActivation": true })) {
            Ok(answer) => {
                if let Some(error) = answer["exceptionDetails"]["text"].as_str() { log::warn(&format!("Script: {error}")); }
                Ok(text_of(&answer["result"]["value"]))
            }
            Err(error) if self.closed() => Err(error),
            Err(error) => { log::warn(&format!("Script: {}", reason(&error))); Ok(String::new()) }
        }
    }

    fn set_cookie(&self, value: &str) -> Out {
        self.ask("storage.setCookie", json!({ "cookie": { "name": COOKIE_NAME, "value": { "type": "string", "value": value }, "domain": ".roblox.com", "path": "/", "httpOnly": true, "secure": true, "expiry": next_year() } })).map(|_| ())
    }

    fn cookie(&self) -> Out<Option<String>> {
        let answer = self.ask("storage.getCookies", json!({ "filter": { "name": COOKIE_NAME } }))?;
        let cookie = answer["cookies"].as_array().and_then(|cookies| cookies.iter().find(|cookie| cookie["domain"].as_str().is_some_and(|domain| domain.ends_with("roblox.com"))));
        Ok(cookie.and_then(|cookie| cookie["value"]["value"].as_str()).map(str::to_string))
    }

    fn close(&self) {
        if self.closed() { return; }
        self.ended.store(true, Ordering::SeqCst);
        let _ = self.wire.ask(None, "browser.close", json!({}), 10);
    }

    fn finish(&self) { self.running.clean(Duration::from_secs(3)); }
}
