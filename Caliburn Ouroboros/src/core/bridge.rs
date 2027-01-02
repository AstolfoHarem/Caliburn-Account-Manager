//! Answers what the window asks for. Cookies and passwords are used here but never sent to it.
use super::account::{Account, SAVED_JOB, SAVED_PLACE};
use super::accounts::{self, Login, State};
use super::destination::{Destination, place_in};
use super::tools::{Gate, Json, Stop, lock, together};
use super::{Fail, Out, account_control, addons, afk, avatars, backup, cleanup, client_settings, clipping, clips, closing, discord, engine, friends, game_store, history, in_use, inventory, launcher, live, local, log, multi_roblox, outside, packs, paths, places, players, playtime, presence, private_servers, problem, program, programs, servers, settings, setup, shell, stage, theme, ui, updater, watcher};
use crate::browsers::{self, Job, scraper};
use base64::Engine;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

const LOGIN: &str = "https://www.roblox.com/login";
const JOINING: &str = "whoCanJoinMeInExperiences";
const PRIVATE_SERVERS: &str = "privateServerPrivacy";
static LOGIN_QUEUE: Mutex<Option<Stop>> = Mutex::new(None);

/// Answers a request of the interface. It may take a while, so it is called from a worker thread.
/// The text of an error can be shown as it is; an empty one means that the user stopped it.
pub fn call(op: &str, args: &Value) -> Result<Value, String> {
    ui::guarded(|| answer(op, &Arguments(args))).map_err(|error| match error {
        Fail::Problem(text) => text,
        Fail::Cancelled => String::new(),
        Fail::Error(_) => { log::error(op, &error); "Something went wrong. Details are in log.txt".into() }
    })
}

struct Arguments<'a>(&'a Value);

impl Arguments<'_> {
    fn get(&self, name: &str) -> &Value { &self.0[name] }
    /// The text exactly as it was typed.
    fn raw(&self, name: &str) -> String { self.0[name].words() }
    fn text(&self, name: &str) -> String { self.raw(name).trim().into() }
    fn flag(&self, name: &str) -> bool { self.0[name].yes() }
    fn ids(&self) -> Vec<String> { self.0["ids"].items().iter().filter_map(Json::text).collect() }
    fn one(&self) -> Out<Login> { accounts::need(&self.raw("id")) }
    fn many(&self) -> Out<Vec<Login>> { accounts::need_all(&self.ids()) }
    /// The numbers of users or items.
    fn numbers(&self, name: &str) -> Vec<i64> { self.0[name].items().iter().filter_map(|number| number.words().parse().ok()).collect() }
    fn place(&self) -> Out<i64> { Ok(Destination::parse(&self.text("place"), "", None)?.place) }
}

fn done(result: Out) -> Out<Value> { result.map(|_| Value::Null) }

fn answer(op: &str, a: &Arguments) -> Out<Value> {
    match op.split('.').next().unwrap_or_default() {
        "answer" | "start" | "backup" | "settings" | "theme" | "themes" | "update" | "uninstall" | "addons" | "link" | "log" | "copy" | "faces" | "clipboard" | "cleanup" => app(op, a),
        "accounts" => account_list(op, a),
        "browsers" | "login" | "browse" | "proxies" => logins(op, a),
        "launch" | "players" | "timer" | "multi" | "version" | "control" | "watcher" => launching(op, a),
        "instances" | "afk" | "discord" | "history" | "clips" => windows(op, a),
        "places" | "favorites" | "servers" | "store" => games(op, a),
        _ => people(op, a),
    }
}

fn unknown(op: &str) -> Out<Value> { problem(format!("Unknown request: {op}")) }

// Settings and the app itself

fn app(op: &str, a: &Arguments) -> Out<Value> {
    match op {
        "answer" => ui::answer(&a.text("key"), a.get("value").text()),

        "start.settings" => {
            places::load()?;
            game_store::load()?;
            if let Err(error) = engine::repair_startup() { log::warn(&format!("Startup entry: {error}")) }

            return Ok(json!({
                "version": updater::version(),
                "addons": addons::view(),
                "updated": program::updated(),
                "data": paths::data().to_string_lossy(),
                "settings": settings::all(),
                "theme": theme::load(None)?,
                "pack": packs::view(&packs::chosen()),
                "places": places::view(),
                "games": game_store::view(),
                "gamesBroken": game_store::was_unreadable(),
                "startup": engine::runs_at_startup(),
                "multi": multi_roblox::view(),
            }));
        }

        "start.accounts" => { accounts::load(); return Ok(door()) }
        "start.ready" => {
            std::thread::spawn(|| if let Err(error) = packs::prepare() { log::warn(&format!("Themes: {error}")) });
            if matches!(accounts::status(), State::Ready | State::New) { engine::start() }
        }

        "settings.set" => {
            let (section, name) = (a.text("section"), a.text("name"));
            if !settings::known(&section, &name) { return problem("Unknown setting") }
            settings::change(&section, &name, &a.raw("value"))?;
        }

        "settings.prompts" => settings::clear("Prompts")?,
        "settings.startup" => engine::run_at_startup(a.flag("on"))?,
        "cleanup.look" => return cleanup::look(),
        "cleanup.run" => return cleanup::run(&a.ids()),
        "settings.folder" => shell::open(&paths::data().to_string_lossy())?,
        "settings.log" => { if !paths::log().exists() { return problem("The log is empty") } shell::open(&paths::log().to_string_lossy())? }

        "settings.clientFile" => {
            if a.flag("clear") { client_settings::use_file(None)?; return Ok("".into()) }
            client_settings::use_file(Some(&shell::pick("Pick a ClientAppSettings.json", &[("JSON (*.json)", "*.json"), ("All files", "*.*")])?))?;
            return Ok(settings::get("General", "CustomClientSettings").into());
        }

        "backup.save" => return Ok(backup::save(&a.raw("password"))?.into()),
        "backup.pick" => return Ok(shell::pick("Pick a backup", &[("Caliburn backup (*.caliburn)", "*.caliburn"), ("All files", "*.*")])?.to_string_lossy().into()),
        "backup.restore" => { let result = backup::restore(Path::new(&a.raw("file")), &a.raw("password"), a.flag("settings"))?; started(); return Ok(result) }

        "theme.save" => theme::save(a.0)?,
        "theme.reset" => return theme::reset(),
        "theme.import" => {
            let values = theme::load(Some(&shell::pick("Pick a RAMTheme.ini", &[("Themes (*.ini)", "*.ini"), ("All files", "*.*")])?))?;
            theme::save(&values)?;
            return Ok(values);
        }

        "themes.list" => return Ok(packs::all()),
        "themes.look" => return packs::one(&a.raw("name")),
        "themes.create" => { let name = packs::create(&a.raw("name"))?; shell::open(&packs::folder(&name).to_string_lossy())?; return Ok(name.into()) }
        "themes.folder" => { packs::prepare()?; shell::open(&paths::themes().to_string_lossy())? }

        "update.check" => return Ok(updater::check()?.unwrap_or_default()),
        "update.install" => updater::install()?,
        // A copy waits for this window to close, then asks.
        "uninstall" => { clipping::finish(); setup::start_removal(true).inspect_err(|_| clipping::go_on())?; ui::push("exit", Value::Null) }

        "addons.install" => addons::install()?,
        "addons.uninstall" => addons::uninstall()?,

        "link" => shell::open(match a.text("name").as_str() {
            "license" => "https://github.com/AstolfoHarem/Caliburn-Account-Manager/blob/main/LICENSE",
            "project" => updater::PROJECT,
            "nopecha" => "https://nopecha.com/",
            "roblox" => "https://www.roblox.com/download",
            _ => return problem("Unknown link"),
        })?,

        // Page of a game, user or item, opened in the normal browser without any login.
        "link.roblox" => {
            let Ok(id) = a.text("id").parse::<i64>() else { return problem("This page does not exist") };
            shell::open(&match a.text("kind").as_str() {
                "user" => format!("https://www.roblox.com/users/{id}/profile"),
                "item" => format!("https://www.roblox.com/catalog/{id}"),
                "pass" => format!("https://www.roblox.com/game-pass/{id}"),
                _ => format!("https://www.roblox.com/games/{id}"),
            })?
        }

        "log" => log::warn(&format!("Page: {}", a.text("text"))),
        "copy" => shell::copy(&a.raw("text"))?,
        "faces" => return avatars::headshots(&accounts::ids()),

        "clipboard.code" => {
            let text = shell::paste()?.trim().to_string();
            let code = text.encode_utf16().count() == 6 && text.chars().all(char::is_alphanumeric);
            return Ok(if code { text.to_uppercase() } else { String::new() }.into());
        }

        _ => return unknown(op),
    }

    Ok(Value::Null)
}

/// Whether the accounts are open, locked or could not be read.
fn door() -> Value {
    let status = accounts::status();
    let state = match status { State::New => "new", State::Locked => "locked", State::Broken => "broken", State::Ready => "ready" };
    json!({ "state": state, "problem": accounts::load_problem(), "backup": accounts::has_backup(), "password": accounts::has_password(), "accounts": (status == State::Ready).then(accounts::views), "groups": accounts::groups(), "tags": accounts::tags() })
}

// Accounts

/// The engine only starts once, and new accounts need their pictures.
fn started() { engine::start(); engine::faces() }

fn account_list(op: &str, a: &Arguments) -> Out<Value> {
    match op {
        "accounts.unlock" => { accounts::unlock(&a.raw("password"))?; engine::start(); return Ok(door()) }
        "accounts.startOver" => { accounts::start_over()?; engine::start(); return Ok(door()) }
        "accounts.useBackup" => { accounts::use_backup()?; if accounts::status() == State::Ready { engine::start() } return Ok(door()) }
        "accounts.protect" => accounts::protect(&a.raw("password"), &a.raw("current"))?,

        "accounts.import" => {
            let mut folder = a.text("folder");
            if folder.is_empty() { folder = shell::pick("Pick AccountData.json of the other account manager", &[("AccountData.json", "AccountData.json*"), ("All files", "*.*")])?.to_string_lossy().into() }

            let result = accounts::import(&folder, &a.raw("password"))?;
            started();
            return Ok(json!({ "folder": folder, "result": result }));
        }

        "accounts.addCookies" => { let result = accounts::add_cookies(&a.raw("text"))?; started(); return Ok(result) }

        "accounts.edit" => accounts::edit(&a.ids(), a.get("values"))?,
        "accounts.remove" => accounts::remove(&a.ids()),
        "accounts.undoRemove" => return Ok(json!({ "ids": accounts::undo_remove()?, "left": accounts::undos(), "games": game_store::view() })),
        "accounts.window" => accounts::edit_window(&a.ids(), a.get("values"))?,
        "accounts.move" => accounts::move_to(&a.ids(), &a.raw("target"), a.flag("after"), a.get("group").text().as_deref())?,
        "accounts.addGroup" => accounts::add_group(&a.text("name"))?,
        "accounts.saveTag" => accounts::save_tag(&a.raw("old"), &a.text("name"), &a.text("color"))?,
        "accounts.deleteTag" => accounts::delete_tag(&a.raw("name")),
        "accounts.tag" => accounts::tag(&a.ids(), &a.raw("name"), a.flag("on"))?,
        "accounts.renameGroup" => accounts::rename_group(&a.text("from"), &a.text("to")),
        "accounts.sort" => accounts::sort_by_name(),
        "accounts.clearSaved" => return Ok(accounts::clear_saved_games().into()),
        "accounts.check" => accounts::check_sessions(&a.many()?, &Stop::default())?,
        "accounts.presence" => presence::update(&accounts::all(), true)?,

        "accounts.fields" => {
            let mut fields: Vec<_> = a.one()?.read(|data| data.fields.iter().map(|(name, value)| (name.clone(), value.words())).collect());
            fields.sort_by(|one, other| local::compare(&one.0, &other.0));
            return Ok(fields.iter().map(|(name, value)| json!({ "name": name, "value": value })).collect());
        }

        "accounts.setField" => {
            let name = a.text("name");
            if name.is_empty() { return problem("Enter a name") }
            a.one()?.set_field(&name, &a.raw("value"));
            accounts::save();
        }

        "accounts.dump" => {
            std::fs::create_dir_all(paths::dumps())?;

            for account in a.many()? {
                let file = paths::dumps().join(regex!(r#"[<>:"/\\|?*\x00-\x1F]"#).replace_all(&account.username(), "_").into_owned() + ".txt");
                std::fs::write(&file, account.details()?)?;
                shell::open(&file.to_string_lossy())?;
            }
        }

        "accounts.copy" => {
            let (accounts, what) = (a.many()?, a.text("what"));
            if ["token", "ticket", "playerLink", "appLink"].contains(&what.as_str()) && !settings::on("Developer", "DevMode") { return problem("Turn on developer mode first") }
            if (what == "password" || what == "combo") && accounts.iter().all(|account| account.read(|data| data.password.is_empty())) { return problem("No password is saved for this account") }

            let lines = accounts.iter().map(|account| copied(account, &what, a)).collect::<Out<Vec<_>>>()?;
            shell::copy(&lines.join("\r\n"))?;
            return Ok(lines.len().into());
        }

        _ => return unknown(op),
    }

    Ok(Value::Null)
}

fn copied(account: &Account, what: &str, a: &Arguments) -> Out<String> {
    Ok(match what {
        "username" => account.username(),
        "password" => account.read(|data| data.password.clone()),
        "combo" => account.read(|data| format!("{}:{}", data.username, data.password)),
        "userId" => account.id(),
        "profile" => format!("https://www.roblox.com/users/{}/profile", account.user_id),
        "group" => account.read(|data| data.group.clone()),
        "token" => account.read(|data| data.token.clone()),
        "ticket" => account.ticket()?,
        "appLink" => launcher::link(&account.ticket()?, None, &account.tracker()),
        "playerLink" => {
            let ticket = account.ticket()?;
            launcher::link(&ticket, Some(&Destination::parse(&a.text("place"), &a.text("job"), Some(account))?.url(&account.tracker())), &account.tracker())
        }
        _ => return problem("Nothing to copy"),
    })
}

// Browsers and logging in

fn full_link(url: &str) -> Out { if regex!(r"(?i)^https?://[^\s/?#]+").is_match(url) { Ok(()) } else { problem("Enter a full link, starting with https://") } }

fn logins(op: &str, a: &Arguments) -> Out<Value> {
    match op {
        "browsers" => {
            let list: Vec<_> = browsers::list(a.flag("refresh")).iter().map(|browser| json!({ "id": browser.id, "name": browser.name, "note": browser.note, "ready": browser.ready, "extras": browser.extras })).collect();
            return Ok(json!({ "list": list, "current": browsers::current().id }));
        }

        "browsers.pick" => {
            let id = a.text("id");
            if browsers::list(false).iter().all(|browser| browser.id != id) { return problem("This browser is no longer installed") }
            settings::set("General", "Browser", &id);
            browsers::prepare(&id)?;
        }

        "proxies.list" => return scraper::list(),
        "proxies.find" => return scraper::find(),
        "proxies.check" => return scraper::check(),
        "proxies.stop" => scraper::cancel(),
        "proxies.close" => scraper::close(),
        "proxies.save" => return scraper::save(&a.ids()),
        "proxies.add" => return scraper::add(&a.raw("text")),
        "proxies.remove" => return scraper::remove(&a.ids()),
        "proxies.copy" => scraper::copy(&a.ids())?,

        "browsers.stop" => browsers::stop_download(),
        "browsers.reinstall" => browsers::reinstall(&a.text("id"))?,
        "browsers.manual" => return Ok(browsers::manual(&a.text("id"))),
        "browsers.manualLink" => {
            let links = browsers::manual(&a.text("id"));
            for link in links["link"].text().into_iter().chain(links["more"].items().iter().filter_map(Json::text)) { shell::open(&link)? }
        }

        "login" => {
            let user = browsers::open(Job { login: true, url: LOGIN.into(), ..Default::default() })?;
            if user.is_some() { started() }
            return Ok(user.into());
        }

        "login.again" => {
            let (user, password) = a.one()?.read(|data| (data.username.clone(), data.password.clone()));
            return Ok(browsers::open(Job { login: true, url: LOGIN.into(), user: Some(user), password: Some(password), ..Default::default() })?.into());
        }

        "login.bulk" => return login_many(&a.raw("text")),
        "login.stop" => if let Some(queue) = lock(&LOGIN_QUEUE).as_ref() { queue.stop() },

        "login.custom" => {
            let (url, script) = (a.text("url"), a.get("script").text());
            full_link(&url)?;
            let count = a.get("count").whole().unwrap_or(1).clamp(1, 15) as usize;
            browsers::prepare(&browsers::current().id)?;

            let areas = browsers::grid(550, 440);
            let windows: Vec<_> = (0..count).map(|index| areas.get(index % areas.len().max(1)).copied()).collect();
            let users = together(&windows, |area| browsers::open(Job { login: true, url: url.clone(), script: script.clone(), area: *area, ..Default::default() })).into_iter().collect::<Out<Vec<_>>>()?;

            let added = users.iter().flatten().count();
            if added > 0 { started() }
            return Ok(added.into());
        }

        // Opens a page while signed in. The answer comes once the page is there, not when it closes.
        "browse" => {
            let (mut url, group) = (a.text("url"), a.text("group"));

            if !group.is_empty() {
                let Some(found) = regex!(r"(?:groups|communities)/(\d+)|^(\d+)$").captures(&group) else { return problem("Enter a group link or its ID") };
                url = format!("https://www.roblox.com/groups/{}", found.get(1).or(found.get(2)).map_or("", |id| id.as_str()));
            } else if url.is_empty() { url = "https://www.roblox.com/home".into() } else { full_link(&url)? }

            for account in a.many()? {
                browsers::open(Job { cookie: Some(account.read(|data| data.token.clone())), url: url.clone(), script: a.get("script").text(), join_group: !group.is_empty(), ..Default::default() })?;
            }
        }

        _ => return unknown(op),
    }

    Ok(Value::Null)
}

/// Logs in with one name and password per line.
fn login_many(text: &str) -> Out<Value> {
    let logins: Vec<_> = text.lines().filter_map(|line| { let (user, password) = line.trim().split_once(':')?; Some((user.trim().to_string(), password.to_string())) }).filter(|(user, password)| !user.is_empty() && !password.is_empty()).collect();
    if logins.is_empty() { return problem("Enter one login per line, as User:Password") }

    let stop = Stop::default();
    if let Some(before) = lock(&LOGIN_QUEUE).replace(stop.clone()) { before.stop() }
    browsers::prepare(&browsers::current().id)?;

    // Two windows at a time, each in its own place on the screen.
    let areas = browsers::grid(455, 485);
    let (finished, added) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let numbered: Vec<_> = logins.iter().enumerate().collect();

    for pair in numbered.chunks(2) {
        if stop.stopped() { break }

        together(pair, |(index, (user, password))| -> Out {
            let area = areas.get(index % areas.len().max(1)).copied();
            let result = browsers::open(Job { login: true, url: LOGIN.into(), user: Some(user.clone()), password: Some(password.clone()), area, ..Default::default() });
            ui::push("progress", json!({ "name": "logins", "done": finished.fetch_add(1, Ordering::Relaxed) + 1, "total": logins.len() }));

            match result {
                Ok(Some(_)) => { added.fetch_add(1, Ordering::Relaxed); }
                Ok(None) => {}
                Err(Fail::Problem(text)) => ui::bad(&format!("{user}: {text}")),
                Err(error) => return Err(error),
            }
            Ok(())
        }).into_iter().collect::<Out<Vec<_>>>()?;
    }

    let added = added.into_inner();
    if added > 0 { started() }
    Ok(json!({ "added": added, "total": logins.len(), "stopped": stop.stopped() }))
}

// Starting Roblox

fn launching(op: &str, a: &Arguments) -> Out<Value> {
    match op {
        "launch" => return launch(a),
        "launch.cancel" => launcher::cancel(),
        "launch.app" => for account in a.many()? { launcher::open_app(&account)? },

        "players" => {
            let (ids, what) = (a.ids(), a.text("do"));

            let mut found = if what == "close" { players::every() } else { players::all() };
            found.retain(|player| if ids.is_empty() { what != "minimize" || player.obeys() } else { player.account().is_some_and(|account| ids.contains(&account.id())) });
            if found.is_empty() { return problem("Roblox is not running") }

            match what.as_str() {
                "close" => { account_control::stay_closed(&found); players::close(&found) }
                "minimize" => for player in &found { player.minimize(); },
                "show" => for player in &found { in_use::opened(player.id); player.show(); },
                "count" => {}
                _ => return problem("Unknown request"),
            }

            return Ok(found.len().into());
        }

        "players.windows" => return Ok(players::every().iter().filter(|player| player.window().is_some()).count().into()),
        "players.closeAll" => { account_control::stay_closed(&players::every()); return Ok(players::close_all()) }
        "timer.set" => closing::set(a.get("at").whole().unwrap_or(0), a.ids(), a.flag("off"))?,
        "timer.stop" => closing::stop(),
        "multi.fix" => engine::check_multi(true)?,

        "version" => return Ok(launcher::version().into()),
        "version.set" => { let version = a.text("version"); launcher::set_version(&version); if version.is_empty() { launcher::load_version()? } }

        "control.sources" => return account_control::sources(&a.text("picked")),
        "control.join" => return account_control::join_source(),

        "watcher.logs" => return Ok(watcher::open_logs()?.into()),
        "watcher.handle" => { if a.flag("open") { watcher::open_handle()? } return Ok(watcher::handle_state().into()) }

        _ => return unknown(op),
    }

    Ok(Value::Null)
}

/// Everything about windows that are open.
fn windows(op: &str, a: &Arguments) -> Out<Value> {
    match op {
        "instances" => return Ok(live::view()),
        "history" => return Ok(history::view()),
        "history.clear" => history::clear()?,

        "instances.do" => {
            let wanted: Vec<_> = a.get("windows").items().iter().filter_map(Json::whole).collect();
            let mut found = players::all();
            // Without a pick it means every window the settings count for. Only closing and showing are for all.
            let all = matches!(a.text("do").as_str(), "close" | "show" | "back");
            found.retain(|player| if wanted.is_empty() { all || player.obeys() } else { wanted.contains(&i64::from(player.id)) });
            if found.is_empty() { return problem(if wanted.is_empty() { "Roblox is not running" } else { "This window is closed already" }) }

            let done = match a.text("do").as_str() {
                "show" => found.iter().filter(|player| { in_use::opened(player.id); player.show() }).count(),
                "minimize" => found.iter().filter(|player| player.minimize()).count(),
                "away" => found.iter().filter(|player| stage::send_away(player)).count(),
                "back" => found.iter().filter(|player| stage::bring_back(player)).count(),
                "close" => { account_control::stay_closed(&found); players::close(&found); found.len() }
                _ => return problem("Unknown request"),
            };
            return Ok(done.into());
        }

        // Windows that were opened without this app and have a no
        "instances.sync" => {
            let done = outside::sync(&a.many()?);
            if done == 0 { return problem("This window is closed already") }
            return Ok(done.into());
        }

        "instances.follow" => {
            let wanted: Vec<_> = a.get("windows").items().iter().filter_map(Json::whole).map(|id| id as u32).collect();
            return Ok(outside::answer(&wanted, a.flag("on"), a.flag("ignored")).into());
        }

        "instances.grid" => return Ok(stage::grid(&players::all(), windows::Win32::Foundation::HWND(shell::owner() as _))?.into()),

        // Sends other accounts to the server of a window.
        "instances.join" => {
            let id = a.get("window").whole().unwrap_or(0) as u32;
            let (target, own) = (live::server_of(id)?, players::all().iter().find(|player| player.id == id).and_then(|player| player.account()));
            let mut accounts = a.many()?;
            accounts.retain(|account| own.as_ref().is_none_or(|own| own.user_id != account.user_id));
            if accounts.is_empty() { return problem("Pick the accounts that should join") }
            return launcher::launch_all(&accounts, |_| target.clone());
        }

        "afk.now" => {
            if !afk::enabled() || afk::only_rejoins() { return problem("Turn on Anti-AFK with key presses first") }
            if players::all().is_empty() { return problem("Roblox is not running") }
            afk::press_now();
        }

        "discord.set" => {
            let link = a.text("link");
            let link = if link.is_empty() { link } else { discord::check(&link)? };
            settings::change("Discord", "Webhook", &link)?;
            return Ok(link.into());
        }
        "discord.test" => discord::test()?,

        "clips.folder" => clipping::open_folder()?,
        "clips.picking" => clipping::picking(a.flag("on")),
        "clips.open" => clipping::open(&a.text("file"))?,
        "clips.list" => return Ok(clips::list()),
        "clips.show" => clips::show(&a.text("file"))?,
        "clips.rename" => return clips::rename(&a.text("file"), &a.text("name"), &a.text("tag")),
        "clips.delete" => return clips::delete(a.get("files").items()),
        "clips.programs" => return Ok(programs::list()),
        "clips.browse" => return programs::browse(),
        "discord.report" => discord::report(true)?,

        _ => return unknown(op),
    }

    Ok(Value::Null)
}

fn launch(a: &Arguments) -> Out<Value> {
    let accounts = a.many()?;
    let (place, job, follow) = (a.text("place"), a.text("job"), a.text("follow"));

    let target = if !follow.is_empty() { Some(launcher::follow_user(&follow, accounts.first().map(|account| &**account))?) }
        else if place.is_empty() && job.is_empty() { None }
        else { Some(Destination::parse(&place, &job, accounts.first().map(|account| &**account))?) };

    // Without a place, every account goes to the game saved for it.
    let mut each = HashMap::new();

    for account in &accounts {
        let destination = match &target {
            Some(target) => target.clone(),
            None if account.field(SAVED_PLACE).is_empty() => return problem("Enter a Place ID"),
            None => Destination::parse(&account.field(SAVED_PLACE), &account.field(SAVED_JOB), Some(account))?,
        };
        each.insert(account.user_id, destination);
    }

    if let Some(target) = target.filter(|target| target.place > 0 && target.follow == 0) { ui::background("Recent game", move || places::remember(target.place)) }
    launcher::launch_all(&accounts, |account| each.get(&account.user_id).cloned().unwrap_or_default())
}

// Games and servers

fn games(op: &str, a: &Arguments) -> Out<Value> {
    const NO_PLACE: &str = "Enter a Place ID or a game link";

    match op {
        "places.search" => return places::search(&a.raw("term"), &a.raw("page")),
        "places.universe" => {
            let Some(place) = place_in(&a.text("place")) else { return problem(NO_PLACE) };
            let universe = places::universe(place)?;
            return if universe > 0 { Ok(universe.to_string().into()) } else { problem("Roblox does not know this game") };
        }
        "places.inside" => {
            let Ok(universe) = a.text("universe").parse() else { return problem("Enter a Universe ID") };
            return Ok(places::in_universe(universe)?.iter().map(places::Place::view).collect());
        }
        "places.forget" => places::forget(a.get("place").whole().unwrap_or(0))?,

        "favorites.add" => {
            let job = a.text("job");
            let target = Destination::parse(&a.text("place"), &job, None)?;
            let server = (target.private() || job.starts_with("VIP:")).then_some(job.as_str());
            return Ok(places::add_favorite(target.place, server, Some(&a.text("name")), Some(&target.link_code))?.view());
        }
        "favorites.rename" => places::rename_favorite(&a.text("id"), &a.text("name"))?,
        "favorites.remove" => places::remove_favorite(&a.text("id"))?,
        "favorites.check" => { let ids = a.get("ids").is_array().then(|| a.ids()); return private_servers::check(ids.as_deref(), a.flag("again")) }

        "servers.list" => { let place = a.place()?; return servers::list(place, accounts::find(&a.raw("id")).or_else(accounts::any_login).as_deref()) }
        "servers.find" => return Ok(servers::find_player(a.place()?, &a.text("user"))?.unwrap_or_default()),
        "servers.stop" => servers::cancel(),
        "servers.regions" => servers::regions(&a.ids(), place_in(&a.text("main")).unwrap_or(0))?,

        "store.set" => game_store::set(&a.text("account"), a.get("games"))?,
        "store.times" => return Ok(playtime::view(&a.text("account"))),
        "store.resetTime" => playtime::reset(&a.text("account"), &a.text("game")),
        "store.photo" => {
            let text: String = a.raw("data").split_whitespace().collect();
            let Ok(data) = base64::engine::general_purpose::STANDARD.decode(text) else { return problem("This picture could not be read") };
            return Ok(game_store::add_photo(&data)?.into());
        }

        _ => return unknown(op),
    }

    Ok(Value::Null)
}

// Friends, avatar and account settings

fn people(op: &str, a: &Arguments) -> Out<Value> {
    match op {
        "me.info" => {
            let account = a.one()?;
            let (robux, pin) = std::thread::scope(|threads| { let robux = threads.spawn(|| account.robux()); (robux.join(), account.pin_locked()) });
            let robux = robux.unwrap_or_else(|_| Err(Fail::Error("A request stopped".into())))?;
            Ok(json!({ "robux": robux, "pin": pin? }))
        }

        "me.privacy" => { let (value, options) = a.one()?.privacy(JOINING)?; Ok(json!({ "value": value, "options": options })) }
        "me.setPrivacy" => done(a.one()?.set_privacy(JOINING, &a.text("value"))),

        // Who may add an account to a private server. Only the first one is asked for the choices.
        "me.private" => { let (value, options) = a.many()?[0].privacy(PRIVATE_SERVERS)?; Ok(json!({ "value": value, "options": options })) }
        "me.setPrivate" => {
            let (accounts, value) = (a.many()?, a.text("value"));
            // Roblox refuses too many at once.
            static FEW: Gate = Gate::new(4);
            let results = together(&accounts, |account| { let _inside = FEW.enter(); account.set_privacy(PRIVATE_SERVERS, &value) });
            let failed = accounts.iter().zip(results).filter_map(|(account, result)| Some(json!({ "id": account.id(), "user": account.username(), "problem": match result { Ok(()) => return None, Err(Fail::Problem(text)) => text, Err(error) => { log::error("Private servers", &error); "Something went wrong".into() } } }))).collect::<Vec<_>>();
            Ok(json!({ "changed": accounts.len() - failed.len(), "failed": failed }))
        }
        "me.pin" => done(a.one()?.unlock_pin(&a.text("pin"))),
        "me.password" => done(a.one()?.change_password(&a.raw("current"), &a.raw("next"))),
        "me.email" => done(a.one()?.change_email(&a.raw("password"), &a.text("email"))),
        "me.displayName" => done(a.one()?.set_display_name(&a.text("name"))),
        "me.signOutOthers" => done(a.one()?.sign_out_others()),

        "me.friend" => {
            let (mut sent, mut wrong) = (0, None);

            for account in a.many()? {
                match account.add_friend(&a.text("user")) { Ok(()) => sent += 1, Err(Fail::Problem(text)) => wrong = Some(format!("{}: {text}", account.username())), Err(error) => return Err(error) }
            }

            if sent > 0 { Ok(json!({ "sent": sent, "problem": wrong })) } else { problem(wrong.unwrap_or_default()) }
        }

        "me.block" => Ok(a.one()?.toggle_block(&a.text("user"))?.into()),
        "me.unblockAll" => Ok(a.one()?.unblock_all()?.into()),

        "me.enterCode" => {
            let code = a.text("code").to_uppercase();
            if code.encode_utf16().count() != 6 { return problem("The code has 6 letters or digits") }
            let (device, location) = a.one()?.enter_code(&code)?;
            Ok(json!({ "device": device, "location": location }))
        }
        "me.confirmCode" => done(a.one()?.confirm_code(&a.text("code").to_uppercase())),

        "friends.list" => friends::list(&*a.one()?),
        "friends.requests" => friends::requests(&*a.one()?),
        "friends.accept" => friends::accept(&*a.one()?, &a.numbers("users"), &Stop::default()),
        "friends.decline" => { let account = a.one()?; if a.flag("all") { friends::decline_all(&account)? } else { for user in a.numbers("users") { friends::decline(&account, user)? } } Ok(Value::Null) }
        "friends.remove" => { let account = a.one()?; for user in a.numbers("users") { friends::remove(&account, user)? } Ok(Value::Null) }
        "friends.faces" => avatars::headshots(&a.numbers("users")),

        "inventory" => inventory::compare(&a.many()?, &a.text("kind")),
        "inventory.pictures" => inventory::pictures(&a.numbers("items")),

        "outfits" => avatars::outfits(&a.text("user")),
        "outfits.get" => Ok(avatars::outfit(&a.text("id"))?.into()),
        "avatar.get" => Ok(avatars::wearing(&*a.one()?)?.into()),
        "avatar.wear" => {
            let avatar = match a.get("json").text() { Some(avatar) => avatar, None => avatars::outfit(&a.text("outfit"))? };
            let mut missing = vec![];
            for account in a.many()? { missing.extend(avatars::wear(&account, &avatar)?.into_iter().map(|item| json!({ "id": account.id(), "item": item }))) }
            Ok(missing.into())
        }
        "avatar.buy" => Ok(avatars::buy(&*a.one()?, &a.text("item"))?.into()),

        _ => unknown(op),
    }
}
