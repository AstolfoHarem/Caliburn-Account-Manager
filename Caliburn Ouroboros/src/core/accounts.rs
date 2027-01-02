//! The saved accounts: loading, saving, adding, sorting and grouping.
use super::account::{ALIAS_LIMIT, Account, DESCRIPTION_LIMIT, FAVORITE, ME, NO_REFRESH, SAVED_JOB, SAVED_PLACE, Session, TAGS};
use super::tools::{Json, Later, Moment, Stop, lock, pause};
use super::{Fail, Out, cryptography, http, launcher, log, paths, places, problem, secrets, settings, ui};
use serde_json::{Map, Value, json};
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

pub type Login = Arc<Account>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State { New, Locked, Broken, Ready }

static LIST: Mutex<Vec<Login>> = Mutex::new(Vec::new());
static STATUS: Mutex<State> = Mutex::new(State::Broken); // until the file was looked at
static LOAD_PROBLEM: Mutex<Option<String>> = Mutex::new(None);
static PASSWORD: Mutex<Option<Vec<u8>>> = Mutex::new(None);
/// The account last used, for lookups that need any login.
static LAST_VALID: Mutex<Option<i64>> = Mutex::new(None);
static CHANGED: Mutex<Vec<i64>> = Mutex::new(Vec::new());
static SAVING: Mutex<()> = Mutex::new(());
static PUSH: Later = Later::new(flush);
static SAVE: Later = Later::new(save_now);

pub fn status() -> State { *lock(&STATUS) }
fn set_status(state: State) { *lock(&STATUS) = state }
pub fn load_problem() -> Option<String> { lock(&LOAD_PROBLEM).clone() }
pub fn has_password() -> bool { lock(&PASSWORD).is_some() }

pub fn all() -> Vec<Login> { lock(&LIST).clone() }
#[cfg(test)]
pub fn count() -> usize { lock(&LIST).len() }
pub fn ids() -> Vec<i64> { lock(&LIST).iter().map(|account| account.user_id).collect() }
pub fn find_user(user_id: i64) -> Option<Login> { lock(&LIST).iter().find(|account| account.user_id == user_id).cloned() }
pub fn find(id: &str) -> Option<Login> { find_user(id.parse().ok()?).filter(|account| account.id() == id) }
pub fn need(id: &str) -> Out<Login> { find(id).map_or_else(|| problem("Pick an account first"), Ok) }

/// The accounts with these ids, in the order of the list.
pub fn need_all(ids: &[String]) -> Out<Vec<Login>> {
    let mut found = all();
    found.retain(|account| ids.contains(&account.id()));
    if found.is_empty() { problem("Pick an account first") } else { Ok(found) }
}

pub fn set_last_valid(user_id: i64) { *lock(&LAST_VALID) = Some(user_id) }

pub fn any_login() -> Option<Login> {
    let last = *lock(&LAST_VALID);
    last.and_then(find_user).filter(|account| !account.expired()).or_else(|| newest(all().into_iter().filter(|account| !account.expired())))
}

fn newest(accounts: impl Iterator<Item = Login>) -> Option<Login> {
    accounts.fold(None, |best: Option<Login>, account| match best {
        Some(best) if last_use(&best) >= last_use(&account) => Some(best),
        _ => Some(account),
    })
}

/// The accounts, the one used last in front.
pub fn by_last_use() -> Vec<Login> {
    let mut accounts = all();
    accounts.sort_by_key(|account| std::cmp::Reverse(last_use(account)));
    accounts
}

fn last_use(account: &Account) -> chrono::NaiveDateTime { account.read(|data| data.last_use.time) }

// Telling the window

/// Marks an account as changed. Changes are sent together a few times a second.
pub fn changed(user_id: i64) {
    let mut changed = lock(&CHANGED);
    if !changed.contains(&user_id) { changed.push(user_id) }
    drop(changed);
    PUSH.after(60);
}

fn flush() {
    // In a line of its own, so the list is free again before anything else is locked.
    let changed = std::mem::take(&mut *lock(&CHANGED));
    let changed: Vec<_> = changed.into_iter().filter_map(find_user).map(|account| view(&account)).collect();
    if !changed.is_empty() { ui::push("accounts", json!({ "changed": changed })) }
}

#[cfg(test)]
pub fn send_changes() { flush() }

pub fn push_all() { ui::push("accounts", json!({ "all": views(), "groups": groups(), "tags": tags() })) }
pub fn views() -> Vec<Value> { all().iter().map(|account| view(account)).collect() }

/// What the window gets to see. Cookies and passwords never leave this side.
pub fn view(account: &Account) -> Value {
    // Everything that locks something of its own comes before the account is locked.
    let (running, playing, unsynced) = (launcher::running(account), super::account_control::playing(account), super::outside::unsynced(account));

    account.read(|data| {
        let (known, unused) = (data.last_use.known(), data.last_use.days_ago());

        json!({
            "id": account.id(),
            "user": data.username,
            "alias": data.alias,
            "desc": data.description,
            "group": if data.group.trim().is_empty() { "Default" } else { &data.group },
            "fav": data.field(FAVORITE) == "true",
            "used": if known { data.last_use.millis() } else { 0 },
            "aging": if !known || unused <= 20.0 { -1.0 } else { ((unused - 20.0) / 10.0).min(1.0) },
            "state": if running { "running" } else { match data.session { Session::Expired => "expired", Session::Good => "idle", Session::Unknown => "unknown" } },
            "expired": data.session == Session::Expired,
            "launching": data.launching,
            "presence": playing.as_ref().or(data.presence.as_ref()).map(|presence| json!({ "type": presence.kind as i32, "text": presence.text, "place": presence.place.map(|place| place.to_string()), "job": presence.job })),
            "unsynced": unsynced,
            "hasPassword": !data.password.is_empty(),
            "savedPlace": data.field(SAVED_PLACE),
            "savedJob": data.field(SAVED_JOB),
            "keepCookie": data.field(NO_REFRESH) == "true",
            "limit": data.field(super::power::LIMIT),
            "fps": data.field(super::client_settings::FPS),
            "noAfk": !data.field(super::afk::LEFT_OUT).is_empty(),
            "noClips": !data.field(super::clipping::LEFT_OUT).is_empty(),
            "rejoin": !data.field(super::live::COMES_BACK).is_empty(),
            "tags": data.tags(),
            "startAway": !data.field(super::stage::START_AWAY).is_empty(),
            "minimize": !data.field(super::account_control::MINIMIZES).is_empty(),
            "random": !data.field(super::launcher::RANDOM).is_empty(),
        })
    })
}

// Loading

pub fn load() { read_list(); share_switches() }

/// These were one switch for everyone before 5.1.2. Whoever had one on keeps it for the accounts from then.
fn share_switches() {
    if !ready() { return }
    for (section, name, field) in [("AccountControl", "MinimizeJoined", super::account_control::MINIMIZES), ("General", "ShuffleJobId", super::launcher::RANDOM)] {
        if !settings::on(section, name) { continue }
        let accounts = all();
        for account in &accounts { account.edit(|data| data.set_field(field, "true")); }
        if !accounts.is_empty() { save_now() }
        settings::set(section, name, "false");
    }
}

fn read_list() {
    *lock(&LOAD_PROBLEM) = None;
    let file = paths::accounts();

    match fs::metadata(&file) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return set_status(State::New),
        Ok(data) if data.len() == 0 => return set_status(State::Ready),
        _ => {}
    }

    // Whatever goes wrong here, the list must not count as open: an empty list would be saved over the file.
    set_status(State::Broken);

    let read = || -> Out<State> {
        let data = read_file(&file)?;
        if cryptography::has_password(&data) { return Ok(State::Locked) }
        use_list(parse(&cryptography::read(&data)?)?);
        Ok(State::Ready)
    };

    match read() {
        Ok(state) => set_status(state),
        Err(error) => {
            log::error("Accounts could not be read", &error);
            let mut text = "The saved accounts could not be read".to_string();
            match keep_copy() { Ok(()) => text += ". A copy was kept as AccountData.json.bak", Err(error) => log::error("The file could not be copied", &error) }
            *lock(&LOAD_PROBLEM) = Some(text);
        }
    }
}

/// A sync program or virus scanner can hold the file for a moment.
fn read_file(file: &Path) -> Out<Vec<u8>> {
    let mut attempt = 0;
    loop {
        match fs::read(file) {
            Err(_) if attempt < 10 => { attempt += 1; pause(200) }
            read => return Ok(read?),
        }
    }
}

fn keep_copy() -> Out { fs::copy(paths::accounts(), paths::with(&paths::accounts(), ".bak"))?; Ok(()) }

/// Before a file that could not be read is replaced.
fn keep_unreadable() -> Out {
    if status() != State::Broken || !paths::accounts().exists() { return Ok(()) }
    keep_copy().or_else(|_| problem("AccountData.json is in use by another program. Try again in a moment"))
}

pub fn unlock(password: &str) -> Out {
    check_password(password)?;
    let hash = cryptography::hash(password);

    use_list(parse(&open(&fs::read(paths::accounts())?, &hash)?)?);
    *lock(&PASSWORD) = Some(cryptography::hide(&hash)?);
    set_status(State::Ready);
    share_switches();
    Ok(())
}

/// Starts with an empty list after a file could not be read. The unreadable file stays as .bak.
pub fn start_over() -> Out {
    if status() != State::Broken { return problem("The accounts are already open") }
    keep_unreadable()?;
    use_list(vec![]);
    set_status(State::Ready);
    Ok(())
}

fn open(data: &[u8], hash: &[u8]) -> Out<String> { cryptography::unlock(data, hash)?.map_or_else(|| problem("Wrong password"), Ok) }

fn parse(text: &str) -> Out<Vec<Login>> {
    parse_value(&serde_json::from_str(text)?)
}

pub fn parse_value(saved: &Value) -> Out<Vec<Login>> {
    if !saved.is_array() && !saved.is_null() { return Err(Fail::Error("This is not a list of accounts".into())) }
    Ok(saved.items().iter().filter_map(Account::from_json).map(Arc::new).collect())
}

fn use_list(accounts: Vec<Login>) {
    *lock(&LAST_VALID) = newest(accounts.iter().cloned()).map(|account| account.user_id);
    *lock(&LIST) = accounts;
    learn_groups();
    learn_tags();
}

// Saving

/// Saves a moment later, so a burst of changes is written once.
pub fn save() { SAVE.after(400) }

pub fn save_now() {
    let saving = lock(&SAVING);
    if status() != State::Ready { return } // never write over a file that has not been opened

    let done = write();
    drop(saving);

    if let Err(error) = done {
        log::error("Accounts could not be saved", &error);
        ui::bad("The accounts could not be saved. Check that the folder is not read-only");
    }
}

/// All accounts with their logins, the way they are saved. This must never leave the program without a lock.
pub fn saved() -> Value { Value::Array(all().iter().map(|account| account.to_json()).collect()) }
pub fn ready() -> bool { matches!(status(), State::New | State::Ready) }

fn write() -> Out {
    let text = saved().to_string();
    let password = lock(&PASSWORD).clone();

    let data = match password {
        Some(hidden) => cryptography::lock(&text, &cryptography::show(&hidden)?)?,
        None if paths::no_encryption().exists() => text.into_bytes(),
        None => cryptography::protect(&text)?,
    };

    let (file, backup) = (paths::accounts(), backup());
    let old = |time: SystemTime| time.elapsed().is_ok_and(|age| age > Duration::from_secs(8 * 3600));

    if fs::metadata(&file).is_ok_and(|file| file.len() > 0) && fs::metadata(&backup).map_or(true, |backup| backup.modified().is_ok_and(old)) {
        fs::copy(&file, &backup)?;
        let _ = fs::File::options().write(true).open(&backup).and_then(|backup| backup.set_modified(SystemTime::now()));
    }

    paths::write_safely(&file, &data)
}

/// Writes a pending save right away, when the app closes.
pub fn finish() { if SAVE.used() { save_now() } if SAVE_CHECKS.used() { save_checks() } }

// Protection

pub fn check_password(password: &str) -> Out { if password.encode_utf16().count() < 4 { problem("The password needs 4 or more characters") } else { Ok(()) } }

/// Chooses how the file is protected: an empty password means by Windows.
pub fn protect(password: &str, current: &str) -> Out {
    if matches!(status(), State::Locked | State::Broken) { return problem("Open the accounts first") }
    let file = paths::accounts();

    if has_password() && file.exists() {
        check_password(current)?;
        open(&fs::read(&file)?, &cryptography::hash(current))?;
    }

    let hidden = if password.is_empty() { None } else {
        check_password(password)?;
        Some(cryptography::hide(&cryptography::hash(password))?)
    };

    *lock(&PASSWORD) = hidden;
    set_status(State::Ready);
    save_now();

    // The old backup would still open the old way.
    if backup().exists() { fs::copy(&file, backup())?; }
    Ok(())
}

fn backup() -> std::path::PathBuf { paths::with(&paths::accounts(), ".backup") }

/// An older copy that can be opened when the saved file is missing, empty or broken.
pub fn has_backup() -> bool { fs::metadata(backup()).is_ok_and(|file| file.len() > 0) }

pub fn use_backup() -> Out {
    if !has_backup() { return problem("There is no backup") }
    let file = paths::accounts();

    if file.exists() {
        fs::copy(&file, paths::with(&file, ".old"))?;
        fs::remove_file(&file)?;
    }

    fs::copy(backup(), &file)?;
    *lock(&PASSWORD) = None;
    load();
    push_all();
    Ok(())
}

// Another manager's folder

/// Copies accounts, favorites and recent games from the folder of another account manager. That folder is only read.
pub fn import(folder: &str, password: &str) -> Out<Value> {
    let file = if Path::new(folder).is_dir() { Path::new(folder).join("AccountData.json") } else { folder.into() };
    if !file.is_file() { return problem("There is no AccountData.json in that folder") }

    let whole = |path: &Path| std::path::absolute(path).unwrap_or_default().to_string_lossy().to_lowercase();
    if whole(&file) == whole(&paths::accounts()) { return problem("These accounts are already open") }
    if status() == State::Locked { return problem("Unlock the accounts first") }

    let data = fs::read(&file)?;

    let found = if cryptography::has_password(&data) {
        if password.is_empty() { return Ok(json!({ "locked": true })) }
        check_password(password)?;
        parse(&open(&data, &cryptography::hash(password))?)?
    } else {
        cryptography::read(&data).and_then(|text| parse(&text)).or_else(|_| problem("These accounts were saved by another Windows user or PC, so they can't be opened here"))?
    };

    let (added, updated) = merge(found)?;
    let games = places::import(file.parent().unwrap_or(Path::new("")))?;
    Ok(json!({ "added": added, "updated": updated, "games": games }))
}

/// Puts accounts next to the ones that are here. For an account that is here, the login that was used last stays.
pub fn merge(found: Vec<Login>) -> Out<(usize, usize)> {
    keep_unreadable()?;
    let (mut added, mut updated) = (0, 0);

    {
        let mut list = lock(&LIST);

        for account in found {
            let Some(existing) = list.iter().find(|existing| existing.user_id == account.user_id) else { super::account_control::welcome(&account); list.push(account); added += 1; continue };
            let new = account.read(Clone::clone);

            updated += existing.edit(|data| {
                if new.last_use.time <= data.last_use.time { return 0 }
                data.token = new.token;
                if !new.password.is_empty() { data.password = new.password }
                data.last_use = new.last_use;
                data.session = Session::Unknown;
                1
            });
        }
    }

    set_status(State::Ready);
    *lock(&LAST_VALID) = newest(all().into_iter()).map(|account| account.user_id);
    learn_groups();
    learn_tags();
    save_now();
    push_all();
    Ok((added, updated))
}

/// The groups and tags of a backup, also those no account has.
pub fn bring_names(new_groups: &[Value], new_tags: &[Value]) {
    let (mut groups, mut tags) = (groups(), tags());
    for group in new_groups.iter().filter_map(Json::text) { if !group.trim().is_empty() && !groups.contains(&group) { groups.push(group) } }
    for tag in new_tags { if tag["name"].text().is_some_and(|name| !name.trim().is_empty() && !tags.iter().any(|known| known["name"] == name)) { tags.push(json!({ "name": tag["name"], "color": tag["color"] })) } }
    keep_groups(&groups);
    keep_tags(tags);
}

// Changing the list

/// Adds the owner of a cookie and returns the username. Nothing when the cookie does not work.
pub fn add(cookie: &str, password: Option<&str>, json: Option<&str>) -> Out<Option<String>> { Ok(add_account(cookie, password, json)?.map(|account| account.username())) }

/// Adds the owner of a cookie, or refreshes the account when it is already here.
pub fn add_account(cookie: &str, password: Option<&str>, json: Option<&str>) -> Out<Option<Login>> {
    let Some(account) = Account::from_cookie(cookie, json)? else { return Ok(None) };
    let password = password.filter(|password| !password.is_empty() && settings::on("General", "SavePasswords"));
    if let Some(password) = password { account.edit(|data| data.password = password.into()) }

    let account = {
        let mut list = lock(&LIST);
        let existing = list.iter().find(|saved| saved.user_id == account.user_id).cloned();

        if let Some(existing) = existing {
            let new = account.read(Clone::clone);
            existing.edit(|data| {
                data.token = new.token;
                data.csrf = None;
                data.username = new.username;
                data.last_use = Moment::now();
                data.session = Session::Good;
                if !new.password.is_empty() { data.password = new.password }
            });
            existing
        } else {
            super::account_control::welcome(&account);
            let account = Arc::new(account);
            list.push(account.clone());
            account
        }
    };

    { let mut status = lock(&STATUS); if *status == State::New { *status = State::Ready } }

    set_last_valid(account.user_id);
    save_now();
    push_all();
    ui::push("added", json!({ "id": account.id(), "user": account.username() }));

    Ok(Some(account))
}

/// Adds every cookie found in a text. One bad cookie does not stop the rest.
pub fn add_cookies(text: &str) -> Out<Value> {
    let mut cookies = secrets::find(text);

    if cookies.is_empty() { // allow cookies pasted without the warning in front
        cookies = text.split('\n').map(str::trim).filter(|line| line.len() > 100 && !line.contains(' ')).collect();
    }

    let mut seen = std::collections::HashSet::new();
    cookies.retain(|cookie| seen.insert(*cookie));
    if cookies.is_empty() { return problem("There is no Roblox cookie in this text") }

    let (total, mut added, mut failed, mut reason) = (cookies.len(), vec![], 0, None);

    for (done, cookie) in cookies.into_iter().enumerate() {
        ui::push("progress", json!({ "name": "cookies", "done": done, "total": total }));

        match add(cookie, None, None) {
            Ok(Some(username)) => added.push(username),
            Ok(None) => failed += 1,
            Err(Fail::Problem(text)) => { failed += 1; reason = Some(text) }
            Err(error) => return Err(error),
        }
    }

    ui::push("progress", json!({ "name": "cookies", "done": total, "total": total }));
    Ok(json!({ "added": added, "failed": failed, "problem": reason }))
}

/// The accounts that were removed since the start, each time with their places in the list and their games.
static REMOVED: Mutex<Vec<(Vec<(usize, Login)>, Games)>> = Mutex::new(Vec::new());
type Games = serde_json::Map<String, Value>;

pub fn remove(ids: &[String]) {
    let gone: Vec<_> = {
        let mut list = lock(&LIST);
        let gone = list.iter().enumerate().filter(|(_, account)| ids.contains(&account.id())).map(|(index, account)| (index, account.clone())).collect();
        list.retain(|account| !ids.contains(&account.id()));
        gone
    };
    if !gone.is_empty() { super::playtime::take(ids); let games = super::game_store::take(ids); let mut removed = lock(&REMOVED); removed.push((gone, games)); if removed.len() > 20 { removed.remove(0); } }

    { let mut last = lock(&LAST_VALID); if last.is_some_and(|last| ids.contains(&last.to_string())) { *last = None } }

    save();
    push_all();
}

/// Brings the accounts of the last removal back to where they were. Their ids are returned.
pub fn undo_remove() -> Out<Vec<String>> {
    let Some((gone, games)) = lock(&REMOVED).pop() else { return problem("There is nothing to undo") };
    super::game_store::give_back(games);
    super::playtime::give_back(&gone.iter().map(|(_, account)| account.id()).collect::<Vec<_>>());
    let mut back = vec![];
    {
        let mut list = lock(&LIST);
        for (index, account) in gone {
            // Added again in the meantime: the newer login stays.
            if list.iter().any(|other| other.user_id == account.user_id) { continue }
            let place = index.min(list.len());
            back.push(account.id());
            list.insert(place, account);
        }
    }

    save();
    push_all();
    Ok(back)
}

/// How many removals can be undone.
pub fn undos() -> usize { lock(&REMOVED).len() }

/// The settings an account has for its window.
pub const WINDOW: [(&str, &str); 8] = [("limit", super::power::LIMIT), ("fps", super::client_settings::FPS), ("noAfk", super::afk::LEFT_OUT), ("rejoin", super::live::COMES_BACK), ("startAway", super::stage::START_AWAY), ("minimize", super::account_control::MINIMIZES), ("random", super::launcher::RANDOM), ("noClips", super::clipping::LEFT_OUT)];

/// Whether an account has settings of its own for its window. Being left out of the clips changes nothing about the window.
pub fn has_own(account: &Account) -> bool { account.read(|data| WINDOW.iter().any(|(_, field)| *field != super::clipping::LEFT_OUT && !data.field(field).is_empty())) }

pub fn edit_window(ids: &[String], values: &Value) -> Out {
    let limit = match values.get("limit").map(|limit| limit.words().trim().replace(['%', ','], "")) {
        None => None,
        Some(text) if text.is_empty() || text == "0" => Some(String::new()),
        Some(text) => match text.parse::<f64>() { Ok(limit) if (0.5..=100.0).contains(&limit) => Some(if limit >= 100.0 { String::new() } else { limit.to_string() }), _ => return problem("Enter a limit from 1 to 100") },
    };

    let fps = match values.get("fps").map(|fps| fps.words().trim().to_lowercase().replace("fps", "").trim().to_string()) {
        None => None,
        Some(text) if text.is_empty() || text == "0" => Some(String::new()),
        Some(text) => match text.parse::<u32>() { Ok(fps) if (1..=9999).contains(&fps) => Some(fps.to_string()), _ => return problem("Enter a whole number") },
    };

    for account in need_all(ids)? {
        account.edit(|data| for (name, field) in WINDOW {
            if name == "limit" { if let Some(limit) = &limit { data.set_field(field, limit) } }
            else if name == "fps" { if let Some(fps) = &fps { data.set_field(field, fps) } }
            else if let Some(value) = values.get(name) { data.set_field(field, if value.yes() { "true" } else { "" }) }
        });
        changed(account.user_id);
    }

    save();
    Ok(())
}

/// Changes the given values of several accounts.
pub fn edit(ids: &[String], values: &Value) -> Out {
    let accounts = need_all(ids)?;
    let short = |name: &str, limit: usize| match values.get(name) {
        None => Ok(None),
        Some(value) => { let text = value.words(); if text.encode_utf16().count() > limit { problem(format!("This is too long. The limit is {limit} characters")) } else { Ok(Some(text)) } }
    };
    let (alias, description, password) = (short("alias", ALIAS_LIMIT)?, short("desc", DESCRIPTION_LIMIT)?, short("password", 5000)?);
    let group = values.get("group").map(|group| group_name(&group.words()));
    let new = group.as_ref().is_some_and(|group| !groups().contains(group));
    let marks = [("fav", FAVORITE), ("keepCookie", NO_REFRESH)].map(|(name, field)| (field, values.get(name).map(|value| if value.yes() { "true".to_string() } else { String::new() })));
    let saved = [("savedPlace", SAVED_PLACE), ("savedJob", SAVED_JOB)].map(|(name, field)| (field, values.get(name).map(|value| value.words().trim().to_string())));

    for account in accounts {
        account.edit(|data| {
            if let Some(alias) = &alias { data.alias = alias.clone() }
            if let Some(description) = &description { data.description = description.clone() }
            if let Some(group) = &group { data.group = group.clone() }
            if let Some(password) = &password { data.password = password.clone() }
            for (field, value) in marks.iter().chain(&saved) { if let Some(value) = value { data.set_field(field, value) } }
        });

        changed(account.user_id);
    }

    if new { learn_groups(); push_all() }
    save();
    Ok(())
}

// Groups

/// The groups that were made. They stay when their last account leaves.
pub fn groups() -> Vec<String> { serde_json::from_str(&settings::get("General", "Groups")).unwrap_or_default() }
fn keep_groups(groups: &[String]) { settings::set("General", "Groups", &json!(groups).to_string()) }

/// Accounts can bring groups that were not made here, like after an import.
fn learn_groups() {
    let mut known = groups();
    let before = known.len();
    for account in all() { let group = account.read(|data| group_name(&data.group)); if group != "Default" && !known.contains(&group) { known.push(group) } }
    if known.len() != before { keep_groups(&known) }
}

pub fn add_group(name: &str) -> Out {
    let name = name.trim();
    if name.is_empty() { return problem("Enter a name") }
    if name.encode_utf16().count() > 60 { return problem("This is too long. The limit is 60 characters") }
    let mut known = groups();
    if name.eq_ignore_ascii_case("Default") || known.iter().any(|group| group.to_lowercase() == name.to_lowercase()) { return problem("This group already exists") }
    known.push(name.into());
    keep_groups(&known);
    push_all();
    Ok(())
}

fn group_name(name: &str) -> String { if name.trim().is_empty() { "Default".into() } else { name.trim().into() } }

/// Renames a group. With an empty new name its accounts move to Default.
pub fn rename_group(from: &str, to: &str) {
    for account in all() { account.edit(|data| if data.group == from { data.group = group_name(to) }) }
    let (to, mut known) = (group_name(to), groups());
    match known.iter().position(|group| group == from) { Some(place) if to != "Default" && !known.contains(&to) => known[place] = to, Some(place) => { known.remove(place); } None => {} }
    keep_groups(&known);
    learn_groups();
    save();
    push_all();
}

// Tags

/// The tags that were made: names with a color.
pub fn tags() -> Vec<Value> { serde_json::from_str(&settings::get("General", "Tags")).unwrap_or_default() }
fn keep_tags(tags: Vec<Value>) { settings::set("General", "Tags", &Value::Array(tags).to_string()) }
fn set_tags(account: &Account, tags: &[String]) { account.set_field(TAGS, &if tags.is_empty() { String::new() } else { json!(tags).to_string() }) }

/// Accounts of another manager or a backup can bring their own.
fn learn_tags() {
    let mut known = tags();
    let before = known.len();
    for name in all().iter().flat_map(|account| account.read(|data| data.tags())) { if !known.iter().any(|tag| tag["name"] == name) { known.push(json!({ "name": name, "color": "#FF95B9" })) } }
    if known.len() != before { keep_tags(known) }
}

/// Makes a tag, or changes the one with the old name.
pub fn save_tag(old: &str, name: &str, color: &str) -> Out {
    let name = name.trim();
    if name.is_empty() { return problem("Enter a name") }
    if name.encode_utf16().count() > 24 { return problem("This is too long. The limit is 24 characters") }
    if !regex!(r"^#[0-9A-Fa-f]{6}$").is_match(color) { return problem("This is not a color") }

    let mut known = tags();
    if known.iter().any(|tag| tag["name"] != old && tag["name"].words().to_lowercase() == name.to_lowercase()) { return problem("This tag already exists") }
    let tag = json!({ "name": name, "color": color.to_uppercase() });
    match known.iter().position(|tag| tag["name"] == old) { Some(place) => known[place] = tag, None => known.push(tag) }
    keep_tags(known);

    if !old.is_empty() && old != name { change_tags(|tags| for tag in tags { if tag == old { *tag = name.into() } }) }
    push_all();
    Ok(())
}

fn change_tags(change: impl Fn(&mut Vec<String>)) {
    for account in all() {
        let before = account.read(|data| data.tags());
        let mut tags = before.clone();
        change(&mut tags);
        if tags != before { set_tags(&account, &tags) }
    }
    save();
}

pub fn delete_tag(name: &str) {
    keep_tags(tags().into_iter().filter(|tag| tag["name"] != name).collect());
    change_tags(|tags| tags.retain(|tag| tag != name));
    push_all();
}

/// Gives a tag to accounts, or takes it away.
pub fn tag(ids: &[String], name: &str, on: bool) -> Out {
    if !tags().iter().any(|tag| tag["name"] == name) { return problem("This tag does not exist anymore") }

    for account in need_all(ids)? {
        let mut own = account.read(|data| data.tags());
        own.retain(|tag| tag != name);
        if on { own.push(name.into()) }
        set_tags(&account, &own);
        changed(account.user_id);
    }

    save();
    Ok(())
}

/// Moves accounts in front of or behind another one, into its group.
pub fn move_to(ids: &[String], target: &str, after: bool, group: Option<&str>) -> Out {
    let moving = need_all(ids)?;
    if moving.iter().any(|account| account.id() == target) { return Ok(()) }

    {
        let mut list = lock(&LIST);
        let anchor = list.iter().find(|account| account.id() == target).cloned();
        list.retain(|account| !moving.iter().any(|moving| moving.user_id == account.user_id));

        let index = list.iter().position(|account| account.id() == target).map_or(list.len(), |index| index + after as usize);
        list.splice(index..index, moving.iter().cloned());

        let group = group.map(str::to_string).or_else(|| anchor.map(|anchor| anchor.read(|data| data.group.clone())));
        for account in &moving { account.edit(|data| data.group = group_name(group.as_ref().unwrap_or(&data.group))) }
    }

    learn_groups();
    save();
    push_all();
    Ok(())
}

pub fn sort_by_name() {
    lock(&LIST).sort_by_cached_key(|account| {
        let name = account.username();
        (!name.chars().all(char::is_numeric), !name.chars().any(char::is_alphabetic), name.to_uppercase())
    });

    save();
    push_all();
}

/// Forgets the saved game of every account. Returns how many had one.
pub fn clear_saved_games() -> usize {
    let mut saved = all();
    saved.retain(|account| !account.field(SAVED_PLACE).is_empty() || !account.field(SAVED_JOB).is_empty());

    for account in &saved {
        account.edit(|data| { data.set_field(SAVED_PLACE, ""); data.set_field(SAVED_JOB, ""); });
        changed(account.user_id);
    }

    save();
    saved.len()
}

// Looking after sessions

/// Checks which logins still work, one after another so Roblox is not flooded.
pub fn check_sessions(accounts: &[Login], stop: &Stop) -> Out {
    for (index, account) in accounts.iter().enumerate() {
        if stop.stopped() { break }
        account.check_session()?;
        ui::push("progress", json!({ "name": "sessions", "done": index + 1, "total": accounts.len() }));
        if index + 1 < accounts.len() { stop.sleep(Duration::from_millis(400))? }
    }

    Ok(())
}

/// A login that worked in this many hours counts as good at the next start.
const GOOD_FOR: f64 = 12.0;

/// When each login was seen working last. 0 = it did not work anymore.
static CHECKS: Mutex<Option<Map<String, Value>>> = Mutex::new(None);
static SAVE_CHECKS: Later = Later::new(save_checks);

fn checks<T>(work: impl FnOnce(&mut Map<String, Value>) -> T) -> T {
    let read = || std::fs::read_to_string(paths::login_checks()).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
    work(lock(&CHECKS).get_or_insert_with(read))
}

fn save_checks() {
    let known = ids();
    let text = checks(|checks| { checks.retain(|id, _| id.parse().is_ok_and(|id| known.contains(&id))); Value::Object(checks.clone()).to_string() });
    if let Err(error) = paths::write_safely(&paths::login_checks(), text.as_bytes()) { log::warn(&format!("Login checks could not be saved: {error}")) }
}

pub fn note_login(user: i64, works: bool) {
    checks(|checks| checks.insert(user.to_string(), if works { Moment::now().millis() } else { 0 }.into()));
    SAVE_CHECKS.after(1500);
}

/// At the start of the app: only the logins that were not used or checked lately. Slows down when Roblox asks for it.
pub fn check_old_sessions(stop: &Stop) -> Out {
    let now = Moment::now().millis();
    let recent = |time: i64| (0..(GOOD_FOR * 3_600_000.0) as i64).contains(&(now - time));

    let (fresh, due): (Vec<_>, Vec<_>) = all().into_iter().partition(|account| {
        let checked = checks(|checks| checks.get(&account.id()).and_then(Value::as_i64));
        checked != Some(0) && account.read(|data| data.session != Session::Expired && (data.last_use.known() && recent(data.last_use.millis()) || checked.is_some_and(recent)))
    });
    for account in &fresh { account.edit(|data| if data.session == Session::Unknown { data.session = Session::Good }) }

    for (index, account) in due.iter().enumerate() {
        loop {
            account.check_session()?;
            // The same one again after the wait, because it was not answered.
            let Some(rest) = http::resting(ME) else { break };
            stop.sleep(rest)?;
        }
        ui::push("progress", json!({ "name": "sessions", "done": index + 1, "total": due.len() }));
        stop.sleep(Duration::from_millis(400))?;
    }

    Ok(())
}

/// Renews cookies of accounts that were not used for 20 days, at most once a week each.
pub fn refresh_cookies() -> Out {
    if !settings::on("General", "AutoCookieRefresh") { return Ok(()) }

    for account in all() {
        let due = account.read(|data| data.session != Session::Expired && data.field(NO_REFRESH) != "true" && data.last_use.days_ago() > 20.0 && data.last_refresh.days_ago() >= 7.0);
        if !due { continue }

        log::info(&format!("Renewing the cookie of {}, last used {}", account.username(), account.read(|data| data.last_use.time.format("%Y-%m-%d %H:%M"))));
        account.edit(|data| data.last_refresh = Moment::now());
        save();

        if let Err(error) = account.sign_out_others() {
            // It is tried again tomorrow, not in a week.
            account.edit(|data| data.last_refresh = Moment::days_before_now(6));
            save();
            match error { Fail::Problem(text) => log::warn(&text), error => return Err(error) }
        }
        pause(5000);
    }

    Ok(())
}
