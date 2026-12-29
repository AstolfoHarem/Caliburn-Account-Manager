//! One saved account. The saved names match the original manager, so its files keep working in both.
use super::http::{Ask, COOKIE_NAME, Reply};
use super::presence::Presence;
use super::tools::{Json, Moment, escape, lock, pause, random, together};
use super::{Fail, Out, accounts, problem, settings};
use serde_json::{Map, Value, json};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const SAVED_PLACE: &str = "SavedPlaceId";
pub const SAVED_JOB: &str = "SavedJobId";
pub const FAVORITE: &str = "Favorite";
pub const TAGS: &str = "Tags";
pub const NO_REFRESH: &str = "NoCookieRefresh";
pub const ALIAS_LIMIT: usize = 50;
pub const DESCRIPTION_LIMIT: usize = 5000;

/// Tells who a cookie belongs to.
pub const ME: &str = "https://users.roblox.com/v1/users/authenticated";
const HOME: &str = "https://www.roblox.com/my/account";
const PRIVACY: &str = "https://apis.roblox.com/user-settings-api/v1/user-settings";
const BLOCKING: &str = "https://apis.roblox.com/user-blocking-api/v1/users";

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Session { #[default] Unknown, Good, Expired }

/// Everything about an account that can change.
#[derive(Clone)]
pub struct Data {
    pub valid: bool,
    pub token: String,
    pub username: String,
    pub last_use: Moment,
    pub alias: String,
    pub description: String,
    pub password: String,
    pub group: String,
    pub fields: Map<String, Value>,
    pub last_refresh: Moment,
    pub tracker: String,

    // Not saved
    pub csrf: Option<String>,
    pub pin_unlocked: Option<Instant>,
    pub presence: Option<Presence>,
    pub session: Session,
    pub launching: Option<&'static str>,
}

impl Default for Data {
    fn default() -> Self {
        Data { valid: true, token: String::new(), username: String::new(), last_use: Moment::default(), alias: String::new(), description: String::new(), password: String::new(), group: "Default".into(), fields: Map::new(), last_refresh: Moment::default(),
            tracker: String::new(), csrf: None, pin_unlocked: None, presence: None, session: Session::Unknown, launching: None }
    }
}

impl Data {
    /// The names of its tags.
    pub fn tags(&self) -> Vec<String> { serde_json::from_str(&self.field(TAGS)).unwrap_or_default() }
    pub fn field(&self, name: &str) -> String { self.fields.get(name).map(Json::words).unwrap_or_default() }

    /// An empty value removes the field.
    pub fn set_field(&mut self, name: &str, value: &str) {
        if value.is_empty() { self.fields.shift_remove(name); } else { self.fields.insert(name.into(), value.into()); }
    }
}

/// What to send along with a change.
pub enum With<'a> { Json(Value), Form(&'a [(&'a str, &'a str)]) }

pub struct Account { pub user_id: i64, data: Mutex<Data> }

impl Account {
    pub fn new(user_id: i64, data: Data) -> Self { Account { user_id, data: Mutex::new(data) } }

    /// Looks at the account. Nothing else may be locked or called inside.
    pub fn read<T>(&self, look: impl FnOnce(&Data) -> T) -> T { look(&lock(&self.data)) }
    pub fn edit<T>(&self, change: impl FnOnce(&mut Data) -> T) -> T { change(&mut lock(&self.data)) }

    pub fn id(&self) -> String { self.user_id.to_string() }
    pub fn username(&self) -> String { self.read(|data| data.username.clone()) }
    pub fn session(&self) -> Session { self.read(|data| data.session) }
    pub fn expired(&self) -> bool { self.session() == Session::Expired }
    pub fn field(&self, name: &str) -> String { self.read(|data| data.field(name)) }
    pub fn set_field(&self, name: &str, value: &str) { self.edit(|data| data.set_field(name, value)) }

    /// The number that ties a Roblox window to this account.
    pub fn tracker(&self) -> String {
        self.edit(|data| {
            if data.tracker.is_empty() { data.tracker = format!("{}{}", random(100_000, 175_000), random(100_000, 900_000)) }
            data.tracker.clone()
        })
    }

    // The saved file

    pub fn from_json(saved: &Value) -> Option<Self> {
        let user_id = saved["UserID"].whole().filter(|id| *id > 0)?;
        let text = |name: &str| saved[name].words();
        let time = |name: &str| saved[name].as_str().and_then(Moment::read).unwrap_or_default();

        Some(Account::new(user_id, Data {
            valid: saved["Valid"].as_bool().unwrap_or(true),
            token: text("SecurityToken"),
            username: Some(text("Username")).filter(|name| !name.is_empty())?,
            last_use: time("LastUse"),
            alias: text("Alias"),
            description: text("Description"),
            password: text("Password"),
            group: Some(text("Group")).filter(|group| !group.trim().is_empty()).unwrap_or_else(|| "Default".into()),
            fields: saved["Fields"].as_object().cloned().unwrap_or_default(),
            last_refresh: time("LastAttemptedRefresh"),
            tracker: text("BrowserTrackerID"),
            ..Default::default()
        }))
    }

    pub fn to_json(&self) -> Value {
        self.read(|data| json!({
            "Valid": data.valid,
            "SecurityToken": data.token,
            "Username": data.username,
            "LastUse": data.last_use.write(),
            "Alias": data.alias,
            "Description": data.description,
            "Password": data.password,
            "Group": data.group,
            "UserID": self.user_id,
            "Fields": data.fields,
            "LastAttemptedRefresh": data.last_refresh.write(),
            "BrowserTrackerID": if data.tracker.is_empty() { None } else { Some(&data.tracker) },
        }))
    }

    fn used(&self) {
        self.edit(|data| { data.last_use = Moment::now(); data.session = Session::Good; });
        accounts::set_last_valid(self.user_id);
        accounts::changed(self.user_id);
    }

    fn set_expired(&self) {
        self.edit(|data| data.session = Session::Expired);
        accounts::note_login(self.user_id, false);
        accounts::changed(self.user_id);
    }

    pub fn expired_problem<T>(&self) -> Out<T> { problem(format!("{} is signed out. Log in again to use it", self.username())) }

    /// A problem with the name of the account in front.
    fn refused<T>(&self, reply: &Reply) -> Out<T> { problem(format!("{}: {}", self.username(), reply.reason())) }

    // Signing in

    /// Looks up who a cookie belongs to. Nothing when Roblox refuses it.
    pub fn from_cookie(cookie: &str, json: Option<&str>) -> Out<Option<Self>> {
        let token = cookie.trim().to_string();
        let mut kept = token.clone();

        let body = match json.filter(|json| !json.is_empty()) {
            Some(json) => json.to_string(),
            None => {
                let nobody = Account::new(0, Data { token, ..Default::default() });
                let reply = Ask::get(ME).by(&nobody).send()?;
                if reply.offline() || reply.status == 429 { return problem(reply.reason()) }
                if !reply.ok() { return Ok(None) }
                kept = nobody.read(|data| data.token.clone()); // it may have been renewed
                reply.body
            }
        };

        let data: Value = serde_json::from_str(&body).unwrap_or_default();
        let either = |one: &str, other: &str| if data[one].is_null() { data[other].clone() } else { data[one].clone() };
        let (id, username) = (either("id", "UserId").whole().unwrap_or(0), either("name", "Name").words());

        if id <= 0 || username.is_empty() { return Ok(None) }
        Ok(Some(Account::new(id, Data { token: kept, username, last_use: Moment::now(), session: Session::Good, ..Default::default() })))
    }

    /// Asks Roblox whether the saved login still works. Being offline never counts as signed out.
    pub fn check_session(&self) -> Out<Session> {
        let reply = Ask::get(ME).by(self).send()?;

        if reply.ok() {
            let name = reply.json()["name"].words();
            let renamed = self.edit(|data| {
                data.session = Session::Good;
                let renamed = !name.is_empty() && name != data.username;
                if renamed { data.username = name }
                renamed
            });
            if renamed { accounts::save() }
            accounts::note_login(self.user_id, true);
        } else if reply.status == 401 { self.edit(|data| data.session = Session::Expired); accounts::note_login(self.user_id, false) }

        accounts::changed(self.user_id);
        Ok(self.session())
    }

    /// Roblox sometimes hands out a fresh cookie. Keeping it avoids being signed out later.
    pub fn renew(&self, cookie: &str) {
        if !cookie.starts_with("_|WARNING") { return }

        let renewed = self.edit(|data| {
            if data.token == cookie { return false }
            data.token = cookie.into();
            data.csrf = None;
            true
        });
        if renewed { accounts::save() }
    }

    pub fn ticket(&self) -> Out<String> {
        let reply = Ask::post("https://auth.roblox.com/v1/authentication-ticket/").by(self).json(json!({})).referer("https://www.roblox.com/games/4924922222/Brookhaven-RP").send()?;

        if reply.status == 401 { self.set_expired(); return self.expired_problem() }

        let ticket = reply.header("rbx-authentication-ticket");
        if ticket.is_empty() { return self.refused(&reply) }

        self.used();
        Ok(ticket)
    }

    /// Sends a change to Roblox as this account and explains what went wrong if it fails.
    pub fn act(&self, method: &'static str, url: &str, with: With) -> Out<Reply> {
        let ask = Ask::new(method, url).by(self).referer(HOME);
        let reply = match with { With::Json(value) => ask.json(value), With::Form(values) => ask.form(values) }.send()?;

        if reply.status == 401 && self.check_session()? == Session::Expired { return self.expired_problem() }
        if !reply.ok() { return self.refused(&reply) }

        self.used();
        Ok(reply)
    }

    // Account settings

    pub fn pin_locked(&self) -> Out<bool> {
        if self.read(|data| data.pin_unlocked).is_some_and(|until| Instant::now() < until) { return Ok(false) }

        let reply = Ask::get("https://auth.roblox.com/v1/account/pin").by(self).referer("https://www.roblox.com/").send()?;
        if reply.status == 401 { self.set_expired(); return self.expired_problem() }

        let pin = reply.json();
        Ok(pin["isEnabled"].yes() && pin["unlockedUntil"].real().unwrap_or(0.0) <= 0.0)
    }

    fn need_pin(&self) -> Out { if self.pin_locked()? { problem(format!("Unlock the PIN of {} first", self.username())) } else { Ok(()) } }

    pub fn unlock_pin(&self, pin: &str) -> Out {
        if pin.len() != 4 || !pin.bytes().all(|digit| digit.is_ascii_digit()) { return problem("A PIN has 4 digits") }
        if !self.pin_locked()? { return Ok(()) }

        let reply = self.act("POST", "https://auth.roblox.com/v1/account/pin/unlock", With::Form(&[("pin", pin)]))?;
        let seconds = reply.json()["unlockedUntil"].real().unwrap_or(0.0);

        if seconds <= 0.0 { return problem("Roblox did not accept this PIN") }
        self.edit(|data| data.pin_unlocked = Some(Instant::now() + Duration::from_secs_f64(seconds.min(86_400.0))));
        Ok(())
    }

    pub fn change_password(&self, current: &str, next: &str) -> Out {
        if current.is_empty() || next.is_empty() { return problem("Enter the current and the new password") }
        self.need_pin()?;

        let reply = self.act("POST", "https://auth.roblox.com/v2/user/passwords/change", With::Form(&[("currentPassword", current), ("newPassword", next)]))?;
        if settings::on("General", "SavePasswords") { self.edit(|data| data.password = next.into()) }

        let cookie = reply.cookie(COOKIE_NAME);
        let checked = if cookie.is_empty() { self.check_session().map(|_| ()) } else { self.renew(&cookie); Ok(()) };

        accounts::save();
        checked?;
        if self.expired() { problem("Password changed. Log in again with the new one") } else { Ok(()) }
    }

    pub fn change_email(&self, password: &str, email: &str) -> Out {
        if password.is_empty() || !regex!(r"^\S+@\S+\.\S+$").is_match(email) { return problem("Enter the password and the new email") }
        self.need_pin()?;
        self.act("POST", "https://accountsettings.roblox.com/v1/email", With::Form(&[("password", password), ("emailAddress", email)])).map(|_| ())
    }

    pub fn set_display_name(&self, name: &str) -> Out {
        if name.trim().is_empty() { return problem("Enter a display name") }
        self.act("PATCH", &format!("https://users.roblox.com/v1/users/{}/display-names", self.user_id), With::Json(json!({ "newDisplayName": name.trim() }))).map(|_| ())
    }

    /// Signs out every other device. Also how an old cookie is renewed.
    pub fn sign_out_others(&self) -> Out {
        self.need_pin()?;

        let cookie = self.act("POST", "https://auth.roblox.com/v1/logoutfromallsessionsandreauthenticate", With::Json(json!({})))?.cookie(COOKIE_NAME);
        if !cookie.is_empty() { self.renew(&cookie); return Ok(()) }

        if self.check_session()? == Session::Expired { problem(format!("{} was signed out everywhere. Log in again", self.username())) } else { Ok(()) }
    }

    /// The current value of a privacy setting and the values Roblox offers this account.
    pub fn privacy(&self, name: &str) -> Out<(String, Vec<String>)> {
        fn text(value: &Value) -> Option<String> {
            if !value.is_object() { return value.text() }
            ["optionValue", "option", "value"].iter().map(|name| &value[name]).find(|value| !value.is_null()).and_then(text)
        }

        let reply = Ask::get(format!("{PRIVACY}/settings-and-options")).by(self).referer(HOME).send()?;
        if reply.status == 401 { return if self.check_session()? == Session::Expired { self.expired_problem() } else { problem(reply.reason()) } }

        let setting = &reply.json()[name];
        if !setting.is_object() { return problem(if reply.ok() { "Roblox no longer offers this setting".into() } else { reply.reason() }) }

        let mut options = vec![];
        for option in setting["options"].items().iter().filter_map(text) { if !option.is_empty() && !options.contains(&option) { options.push(option) } }
        Ok((text(&setting["currentValue"]).unwrap_or_default(), options))
    }

    pub fn set_privacy(&self, name: &str, value: &str) -> Out {
        self.need_pin()?;
        self.act("POST", PRIVACY, With::Json(json!({ name: value }))).map(|_| ())
    }

    // Other people

    pub fn add_friend(&self, name: &str) -> Out {
        let user = find_user(name)?;
        self.act("POST", &format!("https://friends.roblox.com/v1/users/{user}/request-friendship"), With::Json(json!({}))).map(|_| ())
    }

    fn block(&self, user: i64, block: bool) -> Out { self.act("POST", &format!("{BLOCKING}/{user}/{}", if block { "block-user" } else { "unblock-user" }), With::Json(json!({}))).map(|_| ()) }

    pub fn blocked(&self) -> Out<Vec<i64>> {
        let mut users = vec![];
        let mut cursor = String::new();

        loop {
            let reply = Ask::get(format!("{BLOCKING}/get-blocked-users?count=50&cursor={}", escape(&cursor))).by(self).send()?;
            if !reply.ok() { return self.refused(&reply) }

            let all = reply.json();
            let list = if all["data"].is_null() { &all } else { &all["data"] };
            let found = if list["blockedUserIds"].is_null() { &list["blockedUsers"] } else { &list["blockedUserIds"] };

            for user in found.items() {
                let id = if user.is_object() { ["userId", "blockedUserId", "id"].iter().find_map(|name| user[name].whole()) } else { user.whole() };
                if let Some(id) = id && !users.contains(&id) { users.push(id) }
            }

            cursor = list["cursor"].words();
            if cursor.is_empty() || users.len() >= 5000 { return Ok(users) }
        }
    }

    /// Blocks a user, or unblocks them when they already are. Returns true when now blocked.
    pub fn toggle_block(&self, name: &str) -> Out<bool> {
        self.need_pin()?;

        let user = find_user(name)?;
        let block = !self.blocked()?.contains(&user);

        self.block(user, block)?;
        Ok(block)
    }

    pub fn unblock_all(&self) -> Out<usize> {
        self.need_pin()?;
        let users = self.blocked()?;

        for user in &users {
            match self.block(*user, false) {
                Err(Fail::Problem(_)) => {
                    pause(20_000); // Roblox limits how fast this can go
                    self.block(*user, false)?;
                }
                done => done?,
            }

            pause(250);
        }

        Ok(users.len())
    }

    // Quick Log In

    /// The device and the place that want to sign in.
    pub fn enter_code(&self, code: &str) -> Out<(String, String)> {
        let reply = self.act("POST", "https://apis.roblox.com/auth-token-service/v1/login/enterCode", With::Json(json!({ "code": code })))?.json();
        let read = |name: &str| reply[name].text().unwrap_or_else(|| "Unknown".into());
        Ok((read("deviceInfo"), read("location")))
    }

    pub fn confirm_code(&self, code: &str) -> Out { self.act("POST", "https://apis.roblox.com/auth-token-service/v1/login/validateCode", With::Json(json!({ "code": code }))).map(|_| ()) }

    // Details

    pub fn robux(&self) -> Out<Option<i64>> { Ok(Ask::get(format!("https://economy.roblox.com/v1/users/{}/currency", self.user_id)).by(self).send()?.json()["robux"].whole()) }

    pub fn details(&self) -> Out<String> {
        let id = self.user_id;
        let addresses = [
            format!("https://users.roblox.com/v1/users/{id}"),
            "https://accountsettings.roblox.com/v1/email".into(),
            format!("https://premiumfeatures.roblox.com/v1/users/{id}/validate-membership"),
            format!("https://economy.roblox.com/v1/users/{id}/currency"),
        ];
        let replies = together(&addresses, |url| Ask::get(url).by(self).send()).into_iter().collect::<Out<Vec<_>>>()?;
        let [user, email, premium, robux] = replies.as_slice() else { return Err(Fail::Error("An answer is missing".into())) };

        let info = user.json();
        let created = info["created"].as_str().and_then(|text| chrono::DateTime::parse_from_rfc3339(text).ok());
        let age = created.map_or("UNKNOWN".into(), |created| format!("{:.1}", (chrono::Utc::now() - created.to_utc()).num_minutes() as f64 / 1440.0));
        let (username, fields) = self.read(|data| (data.username.clone(), Value::Object(data.fields.clone())));

        Ok([
            format!("Username: {username}"),
            format!("UserId: {id}"),
            format!("Robux: {}", robux.json()["robux"].text().unwrap_or_else(|| "UNKNOWN".into())),
            format!("Account Age: {age}"),
            format!("Email Status: {}", email.body),
            format!("User Info: {}", if info.is_object() { super::tools::pretty(&info) } else { String::new() }),
            format!("Other: {{\"IsPremium\": {}}}", if premium.ok() { premium.body.as_str() } else { "null" }),
            format!("Fields: {fields}"),
            String::new(),
        ].join("\r\n"))
    }
}

pub fn find_user(name: &str) -> Out<i64> {
    let name = name.trim().trim_start_matches('@');
    if name.is_empty() { return problem("Enter a username") }

    let reply = Ask::post("https://users.roblox.com/v1/usernames/users").json(json!({ "usernames": [name], "excludeBannedUsers": false })).send()?;
    if !reply.ok() { return problem(reply.reason()) }

    reply.json()["data"][0]["id"].whole().map_or_else(|| problem(format!("No user is called {name}")), Ok)
}
