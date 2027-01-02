//! What the window knows, and how it talks to the rest of the program.
use super::{control::ControlView, lang, layers::{Dialog, Layer, Toast}, loading::Loading, menu::OpenMenu, motion, paint::{self, Pal}, servers::{AvatarView, ServerView}, settings::SettingsView, sound, storage::Store, tones::{self, Tones}, window::{Mode, Window}};
use egui::{Context, Id, Rect, TextureHandle, TextureId, Vec2, vec2};
use serde_json::{Value, json};
use std::{cell::Cell, collections::{HashMap, HashSet}, rc::Rc, sync::{Arc, Mutex, mpsc}, time::{SystemTime, UNIX_EPOCH}};

/// A switch of every account, with a main one for all of them. The main one is only shown as on while an account is picked for it.
pub struct Own { pub main: (&'static str, &'static str), pub name: &'static str, pub of: fn(&Account) -> bool, /// The pages to pick accounts on, in Account control and in the settings. Without one the main switch picks everyone.
    pub pages: Option<(usize, &'static str)>, /// The setting that turns it on for accounts that are added later. With one the main switch also works without any account.
    pub later: Option<&'static str> }
pub static REJOIN: Own = Own { main: ("Rejoin", "Enabled"), name: "rejoin", of: |a| a.rejoin, pages: Some((super::control::REJOIN, "AFK")), later: None };
pub static MINIMIZE: Own = Own { main: ("AccountControl", "MinimizePicked"), name: "minimize", of: |a| a.minimize, pages: None, later: Some("MinimizeNew") };
pub static RANDOM: Own = Own { main: ("General", "ShufflePicked"), name: "random", of: |a| a.random, pages: None, later: None };
pub static OWN: [&Own; 3] = [&REJOIN, &MINIMIZE, &RANDOM];

pub type Act = Box<dyn FnOnce(&mut App)>;
pub type Rep = Rc<dyn Fn(&mut App)>;
type Answer = Box<dyn FnOnce(&mut App, Result<Value, String>)>;
/// Answers requests. The second part sends news to the window.
pub type Backend = Arc<dyn Fn(&str, &Value) -> Result<Value, String> + Send + Sync>;

pub enum Msg { Reply(u64, Result<Value, String>), Event(String, Value), Picture(String, Vec<(egui::ColorImage, f32)>), Art(&'static str, super::themes::Loaded), Pack(Value, super::themes::Pictures, egui::IconData) }

pub fn text(v: &Value, key: &str) -> String { match &v[key] { Value::String(s) => s.clone(), Value::Number(n) => n.to_string(), Value::Bool(b) => b.to_string(), _ => String::new() } }
pub fn flag(v: &Value, key: &str) -> bool { v[key].as_bool().unwrap_or(false) }
pub fn int(v: &Value, key: &str) -> i64 { v[key].as_i64().or_else(|| v[key].as_f64().map(|x| x as i64)).or_else(|| v[key].as_str().and_then(|s| s.parse().ok())).unwrap_or(0) }
pub fn list(v: &Value) -> &[Value] { v.as_array().map_or(&[], |a| a) }
pub fn plural(n: usize, word: &str) -> String { format!("{} {word}{}", thousands(n as i64), if n == 1 { "" } else { "s" }) }
pub fn thousands(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() { if i > 0 && (digits.len() - i) % 3 == 0 { out.push(',') } out.push(c) }
    if n < 0 { out.insert(0, '-') }
    out
}
pub fn size(mb: i64) -> String { if mb >= 1024 { format!("{:.1} GB", mb as f64 / 1024.0) } else { format!("{mb} MB") } }
pub fn compact(n: i64) -> String {
    let short = |x: f64, unit: &str| { let s = if x < 100.0 { format!("{x:.1}") } else { format!("{x:.0}") }; format!("{}{unit}", s.trim_end_matches(".0")) };
    match n { 0..=999 => n.to_string(), 1000..=999_949 => short(n as f64 / 1e3, "K"), 999_950..=999_949_999 => short(n as f64 / 1e6, "M"), _ => short(n as f64 / 1e9, "B") }
}
pub fn millis() -> f64 { SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |t| t.as_millis() as f64) }
pub fn ago(time: f64) -> String {
    if time <= 0.0 { return "Never used".into() }
    let minutes = (millis() - time) / 60000.0;
    if minutes < 2.0 { return "Just now".into() }
    if minutes < 60.0 { return format!("{} min ago", minutes as i64) }
    if minutes < 1440.0 { return format!("{} h ago", (minutes / 60.0) as i64) }
    let days = (minutes / 1440.0) as usize;
    if days < 60 { plural(days, "day") + " ago" } else { plural(days / 30, "month") + " ago" }
}
pub fn new_id() -> String {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).ok();
    b[6] = b[6] & 15 | 64; b[8] = b[8] & 63 | 128;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}
/// Sorts names the way people do: 2 before 10.
pub fn natural(a: &str, b: &str) -> std::cmp::Ordering { natural_key(a).cmp(&natural_key(b)) }
/// The same as something to sort by, for long lists.
pub fn natural_key(text: &str) -> (Vec<(u64, String)>, String) {
    let (mut parts, lower) = (vec![], text.to_lowercase());
    let mut rest = lower.as_str();
    while !rest.is_empty() {
        let digits = &rest[..rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len())];
        let after = &rest[digits.len()..];
        let words = &after[..after.find(|c: char| c.is_ascii_digit()).unwrap_or(after.len())];
        parts.push((digits.parse().unwrap_or(if digits.is_empty() { u64::MAX } else { u64::MAX - 1 }), words.to_owned()));
        rest = &after[words.len()..];
    }
    (parts, text.to_owned())
}

#[derive(Clone, Default, PartialEq)]
pub struct Account { pub id: String, pub user: String, pub alias: String, pub desc: String, pub group: String, pub fav: bool, pub tags: Vec<String>, pub used: f64, pub aging: f32, pub state: String, pub expired: bool, pub launching: String, pub presence: i64, pub playing: String, /// Its Roblox was opened without the app and got a no
    pub unsynced: bool, pub has_password: bool, pub limit: String, pub fps: String, pub no_afk: bool, pub no_clips: bool, pub rejoin: bool, pub start_away: bool, pub minimize: bool, pub random: bool, pub saved_place: String, pub saved_job: String, pub keep_cookie: bool }
impl Account {
    fn read(v: &Value) -> Rc<Account> {
        Rc::new(Account {
            id: text(v, "id"), user: text(v, "user"), alias: text(v, "alias"), desc: text(v, "desc"), group: text(v, "group"), fav: flag(v, "fav"), used: v["used"].as_f64().unwrap_or(0.0), aging: v["aging"].as_f64().unwrap_or(-1.0) as f32,
            state: text(v, "state"), expired: flag(v, "expired"), launching: text(v, "launching"), presence: int(&v["presence"], "type"), playing: text(&v["presence"], "text"), unsynced: flag(v, "unsynced"), has_password: flag(v, "hasPassword"), limit: text(v, "limit"), fps: text(v, "fps"), no_afk: flag(v, "noAfk"), no_clips: flag(v, "noClips"), rejoin: flag(v, "rejoin"), start_away: flag(v, "startAway"), minimize: flag(v, "minimize"), random: flag(v, "random"),
            tags: list(&v["tags"]).iter().filter_map(|x| x.as_str().map(str::to_owned)).collect(), saved_place: text(v, "savedPlace"), saved_job: text(v, "savedJob"), keep_cookie: flag(v, "keepCookie"),
        })
    }
    pub fn running(&self) -> bool { self.state == "running" }
}

#[derive(Clone, Default, PartialEq)]
pub struct Place { pub id: String, pub place: i64, pub name: String, pub game: String, pub server: String, pub state: String, pub looked: f64, pub twin: String, pub code: String, pub icon: String, pub playing: Option<i64>, pub likes: Option<i64> }
impl Place {
    pub fn read(v: &Value) -> Rc<Place> {
        Rc::new(Place { id: text(v, "id"), place: int(v, "placeId"), name: text(v, "name"), game: text(v, "game"), server: text(v, "server"), state: text(v, "state"), looked: v["looked"].as_f64().unwrap_or(0.0), twin: text(v, "twin"), code: text(v, "code"), icon: text(v, "icon"), playing: v["playing"].as_i64(), likes: v["likes"].as_i64() })
    }
    pub fn key(&self) -> String { if self.id.is_empty() { self.place.to_string() } else { self.id.clone() } }
}

#[derive(Clone, Default)]
pub struct Slot { pub id: String, pub name: String, pub note: String, pub photos: Vec<String> }
#[derive(Clone, Default)]
pub struct Game { pub id: String, pub name: String, pub place: String, pub note: String, pub icon: String, pub slots: Vec<Slot> }
impl Game {
    fn read(v: &Value) -> Game {
        Game { id: text(v, "id"), name: text(v, "name"), place: text(v, "place"), note: text(v, "note"), icon: text(v, "icon"), slots: list(&v["slots"]).iter().map(|s| Slot { id: text(s, "id"), name: text(s, "name"), note: text(s, "note"), photos: list(&s["photos"]).iter().filter_map(|p| p.as_str().map(str::to_owned)).collect() }).collect() }
    }
    pub fn write(&self) -> Value {
        let mut v = json!({"id": self.id, "name": self.name, "place": self.place, "note": self.note, "slots": self.slots.iter().map(|s| json!({"id": s.id, "name": s.name, "note": s.note, "photos": s.photos})).collect::<Vec<_>>()});
        if !self.icon.is_empty() { v["icon"] = json!(self.icon) }
        v
    }
}

pub struct Queue { pub done: usize, pub total: usize, pub user: String }

/// Gone = it did not load. When to try again, and how often that was done.
pub enum Pic { Wait(u32), Gone(f64, u32), Ready { frames: Vec<(TextureHandle, f32)>, used: f64, bytes: usize } }
/// What only Roblox knows about an account: its Robux and whether a PIN is on. `again` = when it is asked next.
#[derive(Default)]
pub struct Facts { pub again: f64, pub known: Option<(Option<i64>, bool)> }

pub struct App {
    pub ctx: Context,
    pub window: Window,
    pub backend: Backend,
    pub tx: mpsc::Sender<Msg>,
    rx: mpsc::Receiver<Msg>,
    waiting: HashMap<u64, Answer>,
    last_call: u64,
    timers: Vec<(f64, Act)>,
    pictures: mpsc::Sender<String>,
    pub pics: HashMap<String, Pic>,

    // What it shows
    pub accounts: Vec<Rc<Account>>, /// The groups that were made, also those without accounts
    pub groups: Vec<String>, pub tags: Vec<super::tags::Tag>, pub history: super::tags::HistoryView, pub timer: Option<super::timer::Timer>, pub faces: HashMap<String, String>, pub settings: Value, pub theme: Value, /// The theme that is shown, and all in the folder with their stamps
    pub pack: Value, pub packs: Vec<(String, String)>, pub pack_stamp: String,
    pub recent: Vec<Rc<Place>>, pub favorites: Vec<Rc<Place>>, pub checking: HashSet<String>, pub games: HashMap<String, Vec<Game>>,
    pub active: String, pub group: String, pub stars: bool, pub checked: HashSet<String>, pub last_checked: String, pub closed: HashSet<String>, pub chosen_games: HashMap<String, String>,
    pub tab: usize, pub join_by: usize, pub place: String, pub target: String, pub queue: Option<Queue>, pub version: String, pub blocker: String, pub locked: bool, pub problem: String,
    pub search: String, /// Removals that can be taken back
    pub undos: usize, pub facts: HashMap<String, Facts>, pub news: u64,
    pub drag: Option<super::accounts::Drag>, pub fresh: String, pub rows_top: bool, pub show_row: String,

    // Parts of the window
    /// The time of the last picture, on both clocks
    drawn: (f64, std::time::Instant),
    pub shell: Rect, pub open: bool, pub pill: bool, pub leaving: bool, pub exiting: bool,
    /// What the app still waits for before it closes, and whether somebody closed it
    pub waits: &'static str, pub finishing: bool,
    pub menu: Option<OpenMenu>, pub layers: Vec<Layer>, pub dialog: Option<Dialog>, pub toasts: Vec<Toast>, pub toast_count: u64,
    pub loading: Option<Loading>, pub servers: ServerView, pub avatars: AvatarView, pub friends: super::friends::FriendView, pub items: super::items::ItemView, pub proxies: super::proxies::ProxyView, pub find: super::find::FindView, pub icons: Icons, pub control: ControlView, /// New questions about Roblox that was opened without the app
    pub outside: Option<Value>, /// When somebody last pressed Sync
    pub synced: f64, /** When the room for the Sync button moved last, and how much it is */ pub sync_room: Cell<(f64, f32)>, pub set: SettingsView, pub addons: super::addons::AddonsView, pub clips: super::clips::ClipsView, pub desk: Option<super::editor::Desk>, pub store: Store,
    pub look_from: (Pal, Tones), pub look_to: (Pal, Tones), pub look_key: String, pub inputs: HashMap<Id, String>,
    remember_at: f64, had_focus: bool, saved_bounds: Option<[i32; 4]>, /** The screens changed, until when it adapts */ screens: f64, pub dropped: Arc<Mutex<Vec<super::drop::Dropped>>>, pub shots: Vec<(f64, String)>, pub steps: Vec<(f64, String)>, pub swap_way: f32, pub keep_count: u64,
}

/// Pictures whose address is only asked for when they come into sight, many at once.
#[derive(Default)]
pub struct Icons { known: HashMap<(&'static str, String), String>, wanted: Vec<(&'static str, String)>, asked: HashSet<(&'static str, String)> }
impl App {
    /// The picture of a user or an item. `op` is the request that knows its address.
    pub fn icon(&mut self, op: &'static str, id: &str) -> Option<(TextureId, Vec2)> {
        let key = (op, id.to_owned());
        if let Some(url) = self.icons.known.get(&key).cloned() { return self.pic(&url) }
        if !id.is_empty() && id != "0" && self.icons.asked.insert(key.clone()) { self.icons.wanted.push(key) }
        None
    }
    /// Asks for the ones that came into sight.
    fn ask_icons(&mut self) {
        for (op, name) in [("friends.faces", "users"), ("inventory.pictures", "items")] {
            let ids: Vec<String> = self.icons.wanted.iter().filter(|x| x.0 == op).map(|x| x.1.clone()).collect();
            if ids.is_empty() { continue }
            self.icons.wanted.retain(|x| x.0 != op);
            self.ask(op, json!({name: ids}), move |app, v| match v {
                Ok(v) => for (id, url) in v.as_object().into_iter().flatten() { app.icons.known.insert((op, id.clone()), url.as_str().unwrap_or("").to_owned()); },
                // Another try when they are shown the next time.
                Err(_) => for id in ids { app.icons.asked.remove(&(op, id)); },
            })
        }
    }
}

pub fn read_games(v: &Value) -> HashMap<String, Vec<Game>> { v.as_object().map(|o| o.iter().map(|(k, v)| (k.clone(), list(v).iter().map(Game::read).collect())).collect()).unwrap_or_default() }

impl App {
    pub fn new(ctx: Context, window: Window, backend: Backend, tx: mpsc::Sender<Msg>, rx: mpsc::Receiver<Msg>) -> App {
        // A few threads that load pictures
        let (pictures, wanted) = mpsc::channel::<String>();
        let wanted = Arc::new(Mutex::new(wanted));
        for _ in 0..6 {
            let (wanted, tx, ctx) = (wanted.clone(), tx.clone(), ctx.clone());
            std::thread::spawn(move || loop {
                let Ok(url) = wanted.lock().map_err(|_| ()).and_then(|w| w.recv().map_err(|_| ())) else { return };
                let frames = std::panic::catch_unwind(|| load_picture(&url)).unwrap_or_default();
                if tx.send(Msg::Picture(url, frames)).is_err() { return }
                ctx.request_repaint();
            });
        }
        App {
            ctx, window, backend, tx, rx, waiting: HashMap::new(), last_call: 0, timers: vec![], pictures, pics: HashMap::new(),
            accounts: vec![], groups: vec![], tags: vec![], history: Default::default(), timer: None, faces: HashMap::new(), settings: json!({}), theme: json!({}), pack: json!({}), packs: vec![], pack_stamp: String::new(), recent: vec![], favorites: vec![], checking: HashSet::new(), games: HashMap::new(),
            active: String::new(), group: String::new(), stars: false, checked: HashSet::new(), last_checked: String::new(), closed: HashSet::new(), chosen_games: HashMap::new(),
            tab: 0, join_by: 0, place: String::new(), target: String::new(), queue: None, version: String::new(), blocker: String::new(), locked: false, problem: String::new(),
            search: String::new(), undos: 0, facts: HashMap::new(), news: 1, drag: None, fresh: String::new(), rows_top: false, show_row: String::new(),
            drawn: (0.0, std::time::Instant::now()),
            shell: Rect::NOTHING, open: false, pill: false, leaving: false, exiting: false, waits: "", finishing: false, menu: None, layers: vec![], dialog: None, toasts: vec![], toast_count: 0,
            loading: None, servers: Default::default(), avatars: Default::default(), friends: Default::default(), items: Default::default(), proxies: Default::default(), find: Default::default(), addons: Default::default(), clips: super::clips::ClipsView::new(), desk: None, icons: Default::default(), control: Default::default(), outside: None, synced: -9.0, sync_room: Cell::new((-1.0, 0.0)), set: Default::default(), store: Default::default(),
            look_from: (Pal::day(), tones::NONE), look_to: (Pal::day(), tones::NONE), look_key: String::new(), inputs: HashMap::new(), remember_at: 0.0, had_focus: false, saved_bounds: None, screens: 0.0, dropped: Default::default(), shots: vec![], steps: vec![], swap_way: 1.0, keep_count: 0,
        }
    }

    // Requests

    /// Asks for something on another thread. The answer comes back to this one.
    pub fn ask(&mut self, op: &str, args: Value, answer: impl FnOnce(&mut App, Result<Value, String>) + 'static) {
        self.last_call += 1;
        let (id, op, tx, ctx, backend) = (self.last_call, op.to_owned(), self.tx.clone(), self.ctx.clone(), self.backend.clone());
        self.waiting.insert(id, Box::new(answer));
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| backend(&op, &args))).unwrap_or_else(|_| Err("Something went wrong. Details are in log.txt".into()));
            tx.send(Msg::Reply(id, result)).ok();
            ctx.request_repaint();
        });
    }
    /// Like `ask`, and shows what went wrong.
    pub fn call(&mut self, op: &str, args: Value, done: impl FnOnce(&mut App, Value) + 'static) {
        self.ask(op, args, |app, result| match result { Ok(v) => done(app, v), Err(e) => app.bad(&e) })
    }
    pub fn tell(&mut self, op: &str, args: Value) { self.call(op, args, |_, _| {}) }
    /// Like `call`, with a short message when it worked.
    pub fn call_ok(&mut self, op: &str, args: Value, message: impl Into<String>) { let message = message.into(); self.call(op, args, move |app, _| app.ok(message)) }
    pub fn later(&mut self, seconds: f64, act: impl FnOnce(&mut App) + 'static) { self.timers.push((motion::now() + seconds, Box::new(act))) }

    pub fn receive(&mut self) {
        while let Ok(message) = self.rx.try_recv() {
            match message {
                Msg::Reply(id, result) => if let Some(answer) = self.waiting.remove(&id) { self.news += 1; answer(self, result) },
                Msg::Event(name, data) => { self.news += 1; self.event(&name, data) }
                Msg::Art(name, picture) => self.art_in(name, picture),
                Msg::Pack(pack, pictures, icon) => self.pack_loaded(pack, pictures, icon),
                // Nobody waits for it anymore when the gallery was closed in between.
                Msg::Picture(url, _) if of_clip(&url) && !self.pics.contains_key(&url) => {}
                Msg::Picture(url, frames) => {
                    if of_clip(&url) { self.drop_covers() }
                    let tries = if let Some(Pic::Wait(tries)) = self.pics.get(&url) { *tries } else { 0 };
                    let pic = if frames.is_empty() { Pic::Gone(motion::now() + 15.0 * 4f64.powi(tries.min(5) as i32), tries + 1) } else { Pic::Ready { used: motion::now(), bytes: frames.iter().map(|(p, _)| p.width() * p.height() * 4).sum(), frames: frames.into_iter().map(|(p, t)| (paint::upload(&self.ctx, "picture", p), t)).collect() } };
                    self.pics.insert(url, pic);
                }
            }
        }
        self.ask_outside();
        let now = motion::now();
        while let Some(i) = self.timers.iter().position(|t| t.0 <= now) { let (_, act) = self.timers.remove(i); act(self) }
        if let Some(next) = self.timers.iter().map(|t| t.0).min_by(f64::total_cmp) { self.ctx.request_repaint_after_secs((next - now).max(0.0) as f32) }
    }

    fn event(&mut self, name: &str, data: Value) {
        match name {
            "accounts" => self.accounts_news(data),
            "faces" => { if let Some(o) = data.as_object() { for (id, url) in o { self.faces.insert(id.clone(), url.as_str().unwrap_or("").to_owned()); } } }
            "launch" => self.queue = if flag(&data, "finished") { None } else { Some(Queue { done: int(&data, "done") as usize, total: int(&data, "total") as usize, user: text(&data, "user") }) },
            "multi" => self.blocker = text(&data, "blocker"),
            "places" => self.read_places(&data),
            "servers" => self.servers_news(data),
            "proxies" => self.proxies_news(data),
            "control" => for (key, place) in [("status", &mut self.control.status), ("relaunch", &mut self.control.relaunch), ("rejoin", &mut self.control.rejoin), ("afk", &mut self.control.afk), ("afkWaits", &mut self.control.afk_waits)] { if let Some(now) = data[key].as_str() { *place = now.to_owned() } },
            "toast" => { let kind = match text(&data, "kind").as_str() { "ok" => "ok", "warn" => "warn", "bad" => "bad", _ => "info" }; self.toast(Toast::new(kind, text(&data, "text")).title(text(&data, "title"))) }
            "history" => self.history_news(&data),
            "outside" => self.outside_news(data),
            "answered" => self.answered(&data),
            "addons" => self.read_addons(&data),
            "clip" => { self.clip_news(&data); if text(&data, "kind") == "saved" { self.load_clips() } }
            "watch" => self.watch_clip(data.as_str().unwrap_or("")),
            "timer" => self.timer_news(&data),
            "prompt" => self.question(data),
            "progress" => self.progress(&data),
            "update" => self.update_news(data),
            "browser" => self.browser_news(data),
            "maximize" => if self.window.mode == Mode::Full { let top = self.on("Interface", "AlwaysOnTop"); self.window.toggle_maximized(top) },
            "screens" => { super::closed::look(); self.screens = motion::now() + 3.0; motion::stop(Id::new("screens")) }
            "reveal" => { self.window.show(); self.leave_pill() }
            "closing" => self.closing_news(data.as_str().unwrap_or_default()),
            "exit" => { self.finishing = false; self.forget_edits(); self.leave_app() }
            _ => {}
        }
    }

    pub fn read_accounts(&mut self, v: &Value) { self.accounts = list(v).iter().map(Account::read).collect() }
    pub fn read_groups(&mut self, v: &Value) { if let Some(all) = v.as_array() { self.groups = all.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect() } }
    fn accounts_news(&mut self, data: Value) {
        self.read_groups(&data["groups"]);
        self.read_tags(&data["tags"]);
        if data["all"].is_array() {
            let known: HashSet<String> = self.accounts.iter().map(|a| a.id.clone()).collect();
            self.read_accounts(&data["all"]);
            let added = if known.is_empty() { None } else { self.accounts.iter().find(|a| !known.contains(&a.id)).map(|a| a.id.clone()) };
            if let Some(id) = &added { self.fresh = id.clone(); motion::start(Id::new("new row")) }
            let ids: HashSet<String> = self.accounts.iter().map(|a| a.id.clone()).collect();
            self.checked.retain(|id| ids.contains(id));
            if !ids.contains(&self.active) { self.active = added.or_else(|| self.visible().first().map(|a| a.id.clone())).or_else(|| self.accounts.first().map(|a| a.id.clone())).unwrap_or_default() }
            if !self.group.is_empty() && !self.group_names().contains(&self.group) { self.group.clear() }
        } else {
            for v in list(&data["changed"]) { let a = Account::read(v); if let Some(old) = self.accounts.iter_mut().find(|b| b.id == a.id) { *old = a } }
        }
    }
    pub fn read_places(&mut self, v: &Value) {
        self.recent = list(&v["recent"]).iter().map(Place::read).collect();
        self.favorites = list(&v["favorites"]).iter().map(Place::read).collect();
        self.checking = list(&v["checking"]).iter().filter_map(|x| x.as_str().map(str::to_owned)).collect();
    }

    // Settings

    pub fn setting(&self, section: &str, name: &str) -> &str { self.settings[section][name].as_str().unwrap_or("") }
    pub fn on(&self, section: &str, name: &str) -> bool { self.setting(section, name).eq_ignore_ascii_case("true") && !self.nobody_picked(section, name) }
    /// Whether this is a main switch without an account.
    pub fn nobody_picked(&self, section: &str, name: &str) -> bool { OWN.iter().any(|own| own.main == (section, name) && !self.accounts.iter().any(|a| (own.of)(a)) && !(self.accounts.is_empty() && own.later.is_some_and(|later| self.setting(section, later) == "true"))) }
    /// Whether an account does this: it was picked for it, and the main switch is on.
    pub fn does(&self, own: &Own, a: &Account) -> bool { (own.of)(a) && self.on(own.main.0, own.main.1) }
    /// Turns the main switch on for accounts that were just picked. The ones from before were shown as off, so they stay off.
    pub fn resume(&mut self, own: &Own, ids: &[String]) {
        if self.on(own.main.0, own.main.1) { return }
        let others: Vec<String> = self.accounts.iter().filter(|a| (own.of)(a) && !ids.contains(&a.id)).map(|a| a.id.clone()).collect();
        if !others.is_empty() { self.not_everyone(own); self.tell("accounts.window", json!({"ids": others, "values": {own.name: false}})) }
        self.put(own.main.0, own.main.1, true)
    }
    /// Somebody was left out by hand. Accounts that are added later start without it again.
    pub fn not_everyone(&mut self, own: &Own) { if let Some(later) = own.later { self.put(own.main.0, later, false) } }
    pub fn set_own(&mut self, own: &Own, ids: Vec<String>, on: bool) {
        if on { self.resume(own, &ids) } else { self.not_everyone(own) }
        self.tell("accounts.window", json!({"ids": ids, "values": {own.name: on}}))
    }
    pub fn number(&self, section: &str, name: &str, default: f32) -> f32 { self.setting(section, name).trim().parse().unwrap_or(default) }
    pub fn put(&mut self, section: &str, name: &str, value: impl ToString) {
        let value = value.to_string();
        if self.setting(section, name) == value { return }
        if !self.settings[section].is_object() { self.settings[section] = json!({}) }
        self.settings[section][name] = json!(value);
        self.news += 1;
        self.tell("settings.set", json!({"section": section, "name": name, "value": value}));
        match name {
            "WindowScale" => { let before = self.ctx.zoom_factor(); let now = self.number("General", "WindowScale", 1.0).clamp(0.5, 3.0); if self.window.mode == Mode::Full && self.window.before.is_none() && (now - before).abs() > 0.001 { let top = self.on("Interface", "AlwaysOnTop"); self.window.grow(now / before, top) } }
            "AlwaysOnTop" => self.window.set_top(self.window.mode == Mode::Pill || self.on("Interface", "AlwaysOnTop")),
            // Pausing and pressing in full screen can't go together.
            "NotFullScreen" | "LeaveFullScreen" if self.on("AntiAfk", name) => {
                let other = if name == "NotFullScreen" { "LeaveFullScreen" } else { "NotFullScreen" };
                if self.on("AntiAfk", other) { self.put("AntiAfk", other, false) }
            }
            "Language" => lang::choose(self.setting("Interface", "Language")),
            "Sounds" => sound::volume(self.number("Interface", "Sounds", 50.0)),
            "HideCapture" => self.window.hide_from_capture(self.on("General", "HideCapture")),
            _ => {}
        }
    }
    /// All settings at once, at the start and from a backup.
    pub fn use_settings(&mut self, all: Value) {
        self.settings = all;
        self.news += 1;
        lang::choose(self.setting("Interface", "Language"));
        sound::volume(self.number("Interface", "Sounds", 50.0));
        if self.on("General", "HideCapture") { self.window.hide_from_capture(true) }
    }

    // Accounts

    pub fn account(&self, id: &str) -> Option<Rc<Account>> { self.accounts.iter().find(|a| a.id == id).cloned() }
    pub fn current(&self) -> Option<Rc<Account>> { self.account(&self.active) }
    pub fn shown(&self, a: &Account) -> String { if self.on("General", "HideUsernames") { if a.alias.is_empty() { "•".repeat(8) } else { a.alias.clone() } } else { a.user.clone() } }
    pub fn name(&self, a: &Account) -> String { if a.alias.is_empty() { self.shown(a) } else { a.alias.clone() } }
    /// What an action applies to: every checked account, or the open one.
    pub fn targets(&self) -> Vec<Rc<Account>> { if self.checked.is_empty() { self.current().into_iter().collect() } else { self.accounts.iter().filter(|a| self.checked.contains(&a.id)).cloned().collect() } }
    pub fn group_names(&self) -> Vec<String> { let mut names: Vec<String> = self.accounts.iter().map(|a| a.group.clone()).chain(self.groups.iter().cloned()).collect::<HashSet<_>>().into_iter().collect(); names.sort_by(|a, b| natural(a, b)); names }
    pub fn games_of(&self, id: &str) -> &[Game] { self.games.get(id).map_or(&[], |g| g) }

    // Pictures

    /// A picture from Roblox or the game storage. Nothing while it loads or when it is gone.
    pub fn pic(&mut self, url: &str) -> Option<(TextureId, Vec2)> {
        if url.is_empty() { return None }
        if let Some(name) = url.strip_prefix("assets/") { return paint::art(name.trim_end_matches(".png")) }
        let now = motion::now();
        match self.pics.get_mut(url) {
            Some(Pic::Ready { frames, used, .. }) => {
                *used = now;
                let mut i = 0;
                if frames.len() > 1 {
                    let all: f32 = frames.iter().map(|f| f.1).sum();
                    let mut t = (now % all as f64) as f32;
                    while i + 1 < frames.len() && t >= frames[i].1 { t -= frames[i].1; i += 1 }
                    self.ctx.request_repaint_after_secs((frames[i].1 - t).max(0.02));
                }
                Some((frames[i].0.id(), frames[i].0.size_vec2()))
            }
            Some(Pic::Gone(again, tries)) => {
                let (rest, tries) = (*again - now, *tries);
                if rest > 0.0 { self.ctx.request_repaint_after_secs(rest as f32) } else if !self.crowded(url) { self.pics.insert(url.to_owned(), Pic::Wait(tries)); self.pictures.send(url.to_owned()).ok(); }
                None
            }
            Some(Pic::Wait(_)) => None,
            None => { if !self.crowded(url) { self.pics.insert(url.to_owned(), Pic::Wait(0)); self.pictures.send(url.to_owned()).ok(); } None }
        }
    }
    /// Only a few pictures of clips are made at a time. Each one costs memory for a whole video, and the ones that can be seen come first when somebody scrolls.
    fn crowded(&self, url: &str) -> bool { of_clip(url) && self.pics.iter().filter(|(url, pic)| matches!(pic, Pic::Wait(_)) && of_clip(url)).count() >= 5 }
    /// Keeps the pictures of the clips that were seen last.
    fn drop_covers(&mut self) {
        const MOST: usize = 60;
        let mut all: Vec<(f64, String)> = self.pics.iter().filter_map(|(url, pic)| if let Pic::Ready { used, .. } = pic && of_clip(url) { Some((*used, url.clone())) } else { None }).collect();
        if all.len() < MOST { return }
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        // What was drawn last is on the screen and stays, however much that is.
        let (last, more) = (all.last().map_or(0.0, |one| one.0), all.len() + 1 - MOST);
        for (_, url) in all.into_iter().take(more).filter(|old| last - old.0 > 0.1) { self.pics.remove(&url); }
    }
    /// A stored picture, as large as it is shown there. Until that one is loaded another size of it is shown.
    pub fn photo(&mut self, name: &str, room: Vec2) -> Option<(TextureId, Vec2)> {
        let url = super::storage::photo_url(name);
        if url.starts_with("assets/") { return self.pic(&url) }
        let wanted = room.max_elem() * self.ctx.pixels_per_point() * 1.04;
        let size = PHOTO_SIZES.into_iter().find(|size| *size as f32 >= wanted).unwrap_or(PHOTO_SIZES[7]);
        let sized = |size: u32| format!("photo:{size}:{url}");
        self.pic(&sized(size)).or_else(|| PHOTO_SIZES.into_iter().rev().filter(|other| *other != size).find_map(|other| match self.pics.get(&sized(other)) { Some(Pic::Ready { frames, .. }) => frames.first().map(|f| (f.0.id(), f.0.size_vec2())), _ => None }))
    }
    pub fn face(&mut self, a: &Account) -> Option<(TextureId, Vec2)> { let url = self.faces.get(&a.id).cloned().unwrap_or_default(); self.pic(&url).or_else(|| paint::art("Face")) }

    // Look

    pub fn wanted_look(&self) -> (Pal, Tones) {
        match self.setting("Interface", "Theme") {
            "midnight" => Pal::theme(&self.pack, true),
            "custom" => (Pal::custom(|name| text(&self.theme, name), Pal::theme(&self.pack, false), Pal::theme(&self.pack, true).0), Pal::own_tones(&text(&self.theme, "ButtonsBC"))),
            _ => Pal::theme(&self.pack, false),
        }
    }
    fn apply_look(&mut self) {
        let key = format!("{}/{}\n{}", self.setting("Interface", "Theme"), self.pack["stamp"].as_str().unwrap_or(""), if self.setting("Interface", "Theme") == "custom" { self.theme.to_string() } else { String::new() });
        if key != self.look_key {
            let first = self.look_key.is_empty();
            // Colours that are being picked follow the mouse, a new theme fades in.
            let same = self.look_key.split('\n').next() == key.split('\n').next();
            self.look_key = key;
            self.look_from = (paint::pal(), self.look_to.1);
            self.look_to = self.wanted_look();
            if first || same { self.look_from = self.look_to } else { motion::start(Id::new("look")) }
        }
        let t = motion::part(Id::new("look"), 0.35);
        let t = t * t * (3.0 - 2.0 * t);
        let now = if t >= 1.0 { self.look_to.0 } else { Pal::between(&self.look_from.0, &self.look_to.0, t) };
        paint::look(|l| l.pal = now);
        if tones::choose(self.look_from.1, self.look_to.1, t) { paint::bars(&self.ctx) }
        self.swap_art();
        let scale = self.number("General", "WindowScale", 1.0).clamp(0.5, 3.0);
        if (self.ctx.zoom_factor() - scale).abs() > 0.001 { self.ctx.set_zoom_factor(scale) }
        paint::text_size(if self.setting("General", "ScaleFonts").eq_ignore_ascii_case("false") { 1.0 / scale } else { 1.0 });
    }

    // Window

    pub fn pixels(&self) -> f32 { self.window.dpi() * self.number("General", "WindowScale", 1.0).clamp(0.5, 3.0) }
    pub fn set_mode(&mut self, mode: Mode) {
        self.remember_bounds();
        self.ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(if mode == Mode::Full { vec2(860.0, 640.0) } else { vec2(1.0, 1.0) }));
        let (scale, bounds, pill, top) = (self.pixels(), self.setting("Interface", "Bounds").to_owned(), self.setting("Interface", "PillPosition").to_owned(), self.on("Interface", "AlwaysOnTop"));
        self.window.set_mode(mode, scale, &bounds, &pill, top);
        self.saved_bounds = Some(self.window.bounds());
    }
    /// Screens that change report it before everything is in place, so it looks again for a moment. Drawing again also brings back what the graphics card forgot.
    fn fit_screens(&mut self) {
        let now = motion::now();
        if self.screens == 0.0 || self.window.minimized() { return }
        self.ctx.request_repaint();
        if motion::over(Id::new("screens"), 0.5) {
            motion::start(Id::new("screens"));
            let (scale, bounds, pill, top) = (self.pixels(), self.setting("Interface", "Bounds").to_owned(), self.setting("Interface", "PillPosition").to_owned(), self.on("Interface", "AlwaysOnTop"));
            self.window.fit(scale, &bounds, &pill, top);
            self.saved_bounds = Some(self.window.bounds());
        }
        if now >= self.screens { self.screens = 0.0; crate::core::log::info(&format!("The screens changed: {}", self.window.about())) }
    }
    fn remember_bounds(&mut self) {
        if self.screens > 0.0 { return }
        if self.window.away.is_some() || self.window.minimized() || self.window.before.is_some() || !self.open && !self.pill { return }
        let now = self.window.bounds();
        if self.saved_bounds == Some(now) { return }
        self.saved_bounds = Some(now);
        match self.window.mode { Mode::Full => self.put("Interface", "Bounds", format!("{},{},{},{}", now[0], now[1], now[2], now[3])), Mode::Pill => self.put("Interface", "PillPosition", format!("{},{}", now[0], now[1])), Mode::Card => {} }
    }
    pub fn open_shell(&mut self) {
        self.open = true;
        // Plans of a test that count from here, see `checks::plan`
        let now = motion::now();
        for time in self.shots.iter_mut().map(|s| &mut s.0).chain(self.steps.iter_mut().map(|s| &mut s.0)).filter(|t| **t >= 10_000.0) { *time += now - 10_000.0 }
        self.leaving = false;
        motion::start(Id::new("shell in"));
        sound::play("open", 1.0);
        sound::play_in("pop", 1.0, 0.15);
    }
    pub fn show_pill(&mut self) {
        if self.pill || self.leaving || !self.open { return }
        self.close_menu(true);
        sound::play("close", 1.0);
        self.leaving = true;
        motion::start(Id::new("shell out"));
        self.later(if motion::still() { 0.0 } else { 0.19 }, |app| {
            app.set_mode(Mode::Pill);
            app.open = false;
            app.leaving = false;
            app.pill = true;
            app.rest_clips();
            app.rest_editor();
            motion::start(Id::new("pill in"));
            sound::play("pop", 1.2);
        });
    }
    pub fn leave_pill(&mut self) {
        if !self.pill { return }
        self.set_mode(Mode::Full);
        self.pill = false;
        self.open_shell();
    }
    /// A clip that is still being saved is finished first. After that it closes by itself.
    fn waits_for_clips(&mut self) -> bool {
        use crate::core::{clipping, ui};
        if !clipping::working() { return false }
        if !std::mem::replace(&mut self.finishing, true) { std::thread::spawn(|| { clipping::finish(); ui::push("exit", Value::Null) }); }
        true
    }
    fn closing_news(&mut self, step: &str) {
        let text = match step { "saving" => "Saving clip", "sending" => "Sending clip", "lost" => "The clip was not saved", _ => { self.waits = ""; return self.close_layer(Layer::Closing) } };
        if std::mem::replace(&mut self.waits, text) == text { return }
        motion::start(Id::new("closing text"));
        if self.open { self.open_layer(Layer::Closing) }
        if step == "lost" { sound::play("bad", 1.0) }
    }
    pub fn leave_app(&mut self) {
        if self.exiting || self.editor_holds() || self.waits_for_clips() { return }
        self.exiting = true;
        self.leaving = true;
        if self.top() == Some(Layer::Closing) { self.close_layer(Layer::Closing) } else { sound::play("close", 1.0) }
        motion::start(Id::new("shell out"));
        self.later(if motion::still() || self.window.minimized() { 0.0 } else { 0.21 }, |app| { app.remember_bounds(); app.ctx.send_viewport_cmd(egui::ViewportCommand::Close) });
    }

    /// Things the page kept in the browser: the open account, closed groups, the open game of every account.
    pub fn remember(&mut self) { self.remember_at = motion::now() + 0.5; self.ctx.request_repaint_after_secs(0.55) }
    fn memory(&self) -> Value {
        json!({"active": self.active, "closed": self.closed.iter().collect::<Vec<_>>(), "games": self.chosen_games, "playTime": self.store.range, "volume": self.clips.volume, "muted": self.clips.muted})
    }
    fn write_memory(&self) { if let Some(path) = super::MEMORY.get() { std::fs::write(path, self.memory().to_string()).ok(); } }
    pub fn read_memory(&mut self) {
        let v: Value = super::MEMORY.get().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        self.take_memory(&v)
    }
    fn take_memory(&mut self, v: &Value) {
        self.active = text(v, "active");
        self.closed = list(&v["closed"]).iter().filter_map(|x| x.as_str().map(str::to_owned)).collect();
        self.store.range = v["playTime"].as_u64().unwrap_or(0).min(3) as usize;
        self.clips.volume = v["volume"].as_f64().unwrap_or(1.0).clamp(0.0, 1.0) as f32;
        self.clips.muted = flag(v, "muted");
        self.chosen_games = v["games"].as_object().map(|o| o.iter().map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_owned())).collect()).unwrap_or_default();
    }

    fn quiet_down(&mut self) {
        let now = motion::now();
        if self.remember_at > 0.0 && now >= self.remember_at { self.remember_at = 0.0; self.write_memory() }
        // Pictures nobody looked at for two minutes are dropped when they are many or big. A very big one, like a long GIF, goes after a few seconds.
        let size = |p: &Pic| if let Pic::Ready { bytes, .. } = p { *bytes } else { 0 };
        let many = self.pics.len() > 60 || self.pics.values().map(size).sum::<usize>() > 40 << 20;
        if many || self.pics.values().any(|p| size(p) > VERY_BIG) { self.pics.retain(|_, p| match p { Pic::Ready { used, bytes, .. } => now - *used < if *bytes > VERY_BIG { 10.0 } else if many { 120.0 } else { f64::MAX }, _ => true }) }
        let focus = self.ctx.input(|i| i.viewport().focused.unwrap_or(true));
        if self.had_focus && !focus { self.close_menu(false) }
        // Somebody may have worked on a theme in the meantime.
        if !self.had_focus && focus && self.open && self.loading.is_none() { self.look_at_themes(); self.load_clips() }
        self.had_focus = focus;
        if !self.ctx.input(|i| i.pointer.any_down()) && motion::over(Id::new("bounds"), 1.0) && (self.open || self.pill) && self.saved_bounds != Some(self.window.bounds()) { motion::start(Id::new("bounds")); self.later(1.1, |app| app.remember_bounds()) }
    }
}

/// The longest side a stored picture is loaded with.
const PHOTO_SIZES: [u32; 8] = [160, 240, 320, 480, 640, 800, 1200, 1600];
const VERY_BIG: usize = 12 << 20;

/// Reads a picture. More than one part = it moves.
fn of_clip(url: &str) -> bool { url.starts_with("clip:") }
fn load_picture(url: &str) -> Vec<(egui::ColorImage, f32)> {
    let (url, largest) = url.strip_prefix("photo:").and_then(|rest| rest.split_once(':')).map_or((url, PHOTO_SIZES[7]), |(size, url)| (url, size.parse().unwrap_or(PHOTO_SIZES[7])));
    let moving = largest.min(700);
    let Some(bytes) = super::PICTURES.get().and_then(|load| load(url)) else { return vec![] };
    if let Some((head, colors)) = bytes.strip_prefix(crate::core::shell::PLAIN).and_then(|rest| rest.split_at_checked(8)) {
        let side = |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]) as usize;
        return if colors.len() == side(0) * side(4) * 4 { vec![(egui::ColorImage::from_rgba_unmultiplied([side(0), side(4)], colors), 1.0)] } else { vec![] }
    }
    if bytes.starts_with(b"GIF8") {
        use image::AnimationDecoder;
        if let Ok(gif) = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(&bytes)) {
            let frames: Vec<_> = gif.into_frames().take(120).filter_map(|f| f.ok()).map(|f| {
                let (top, bottom) = f.delay().numer_denom_ms();
                let mut picture = image::DynamicImage::ImageRgba8(f.into_buffer());
                if picture.width().max(picture.height()) > moving { picture = picture.thumbnail(moving, moving) }
                let picture = picture.into_rgba8();
                (egui::ColorImage::from_rgba_unmultiplied([picture.width() as usize, picture.height() as usize], picture.as_raw()), (top as f32 / bottom.max(1) as f32 / 1000.0).max(0.02))
            }).collect();
            if !frames.is_empty() { return frames }
        }
    }
    paint::decode(&bytes, largest).map(|p| vec![(p, 1.0)]).unwrap_or_default()
}

impl eframe::App for App {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] { [0.0; 4] }
    fn persist_egui_memory(&self) -> bool { false }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) { self.write_memory() }
    #[cfg(any(debug_assertions, feature = "checks"))]
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) { super::demo::steps(self, ctx, input) }
    /// The only thing that runs while the window is minimized. News, timers and closing still have to work then.
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if !self.window.minimized() { return }
        motion::pass_time(self.drawn.0 + self.drawn.1.elapsed().as_secs_f64());
        self.receive();
        self.rest_clips();
        self.rest_editor();
        self.tell_editor();
        self.stop_picking();
        // Nobody sees the closing animation, so it closes right away.
        if ctx.input(|i| i.viewport().close_requested()) { if !self.exiting && (self.editor_holds() || self.waits_for_clips()) { ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose) } else { self.exiting = true } }
        if self.remember_at > 0.0 && motion::now() >= self.remember_at { self.remember_at = 0.0; self.write_memory() }
    }
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let waited = super::screen::pace(self.window.handle, motion::calm());
        #[cfg(any(debug_assertions, feature = "checks"))]
        super::demo::count(self, ui.ctx(), frame);
        let ctx = self.ctx.clone();
        // Behind other windows nothing has to move. It looks again every second.
        let behind = (self.open || self.pill) && self.loading.is_none() && !self.leaving && self.window.behind();
        if behind { ctx.request_repaint_after_secs(1.0) }
        let asleep = self.window.minimized() || behind;
        motion::begin(&ctx, self.setting("Interface", "Animations").eq_ignore_ascii_case("false"), asleep, waited);
        self.drawn = (motion::now(), std::time::Instant::now());
        super::kit::begin(&ctx);
        super::paint::more_fonts(&ctx);
        self.receive();
        self.apply_look();
        self.fit_screens();
        self.tend_editor(frame);
        self.tend_clips(frame);
        // Windows asked to close it, for example from the taskbar.
        if ctx.input(|i| i.viewport().close_requested()) && !self.exiting { ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose); self.leave_app() }

        let screen = ctx.content_rect();
        self.shell = if self.window.before.is_some() { screen } else { screen.shrink(12.0) };
        self.take_drops();
        self.keys();
        if self.loading.is_some() { self.draw_loading(ui, screen) }
        // Between two sizes nothing is drawn, so nothing jumps.
        let there = self.window.settled(screen.size() * ctx.pixels_per_point());
        if !there { ctx.request_repaint() }
        if self.pill && there { self.draw_pill(ui) }
        if self.open && there && screen.width() > 300.0 { self.draw_shell(ui); self.draw_layers(); self.ask_icons() }
        self.draw_menu();
        self.draw_toasts(screen);
        self.draw_ghost();
        self.text_menu();
        super::closed::paint(&ctx, self.window.handle);
        self.quiet_down();
        let now = motion::now();
        while let Some(i) = self.shots.iter().position(|s| s.0 <= now) { let (_, path) = self.shots.remove(i); super::gallery::shoot(&ctx, path, false) }
        motion::end(&ctx);
    }
}

#[cfg(test)]
pub mod check {
    use super::*;
    use crate::ui::servers::is_private;
    use std::{sync::Mutex, time::{Duration, Instant}};

    #[test]
    fn names_sort_like_people_do() {
        let mut names = ["Alt 10", "alt 2", "Alt 2", "2 Farm", "10 Trade", "", "\u{dc}n\u{ef} 3", "Alt", "99999999999999999999999 x", "Alt 2b"];
        names.sort_by(|a, b| natural(a, b));
        let mut keys = names;
        keys.reverse();
        keys.sort_by_cached_key(|a| natural_key(a));
        assert_eq!(names, keys);
        assert_eq!(names, ["", "2 Farm", "10 Trade", "99999999999999999999999 x", "Alt", "Alt 2", "alt 2", "Alt 2b", "Alt 10", "\u{dc}n\u{ef} 3"]);
    }

    pub type Asked = Arc<Mutex<Vec<(String, Value)>>>;
    /// The window without a screen, with answers from the test.
    pub fn app(answer: impl Fn(usize, &str, &Value) -> Result<Value, String> + Send + Sync + 'static) -> (App, Asked) {
        let (tx, rx) = mpsc::channel();
        let asked: Asked = Default::default();
        let list = asked.clone();
        crate::ui::sound::volume(0.0);
        let backend: Backend = Arc::new(move |op: &str, a: &Value| { let n = { let mut l = list.lock().unwrap(); l.push((op.to_owned(), a.clone())); l.iter().filter(|x| x.0 == op).count() }; answer(n, op, a) });
        (App::new(Context::default(), Window::new(Default::default()), backend, tx, rx), asked)
    }
    pub fn settle(app: &mut App) { let from = Instant::now(); while !app.waiting.is_empty() && from.elapsed() < Duration::from_secs(5) { app.receive(); std::thread::sleep(Duration::from_millis(3)) } }
    fn count(asked: &Asked, op: &str) -> usize { asked.lock().unwrap().iter().filter(|x| x.0 == op).count() }

    /// Somebody who scrolls through a thousand clips doesn't get a thousand pictures into the memory, and the ones that are seen come first.
    #[test]
    fn covers_stay_few() {
        let (mut app, _) = app(|_, _, _| Ok(Value::Null));
        let cover = |i: usize| format!("clip:C:\\{i}.mp4");
        let picture = || Pic::Ready { frames: vec![], used: 0.0, bytes: 1 };
        motion::pass_time(1000.0);
        for i in 0..50 { app.pic(&cover(i)); }
        assert_eq!(app.pics.len(), 5, "only a few at a time");
        assert!(app.pic("other").is_none() && app.pics.contains_key("other"), "everything else is loaded as always");
        app.pics.clear();
        app.tx.send(Msg::Picture(cover(1), vec![])).unwrap();
        app.receive();
        assert!(!app.pics.contains_key(&cover(1)), "one that comes after the gallery was closed is dropped");
        app.pics.clear();
        for i in 0..300 { app.pics.insert(cover(i), if let Pic::Ready { frames, bytes, .. } = picture() { Pic::Ready { frames, used: i as f64, bytes } } else { unreachable!() }); }
        app.pics.insert("other".into(), picture());
        app.drop_covers();
        assert_eq!(app.pics.len(), 60);
        assert!(app.pics.contains_key("other") && app.pics.contains_key(&cover(299)) && !app.pics.contains_key(&cover(240)));
        for pic in app.pics.values_mut() { if let Pic::Ready { used, .. } = pic { *used = motion::now() } }
        for i in 400..440 { app.pics.insert(cover(i), if let Pic::Ready { frames, bytes, .. } = picture() { Pic::Ready { frames, used: motion::now(), bytes } } else { unreachable!() }); }
        app.drop_covers();
        assert_eq!(app.pics.len(), 100, "what is on the screen stays");
    }

    /// The rows make room for the Sync button at the same speed, no matter how many there are.
    #[test]
    fn room_for_sync() {
        let took = |rows: usize| {
            let (mut app, _) = app(|_, _, _| Ok(Value::Null));
            let ctx = app.ctx.clone();
            let mut there = None;
            for picture in 0..200 {
                app.accounts = vec![Account::read(&json!({"id": "1", "state": "running", "unsynced": picture >= 100}))];
                let input = egui::RawInput { time: Some(picture as f64 / 60.0), ..Default::default() };
                ctx.run_ui(input, |_| {
                    motion::begin(&ctx, false, false, 0.0);
                    let rooms: Vec<f32> = (0..rows).map(|_| app.sync_room()).collect();
                    assert!(rooms.iter().all(|room| *room == rooms[0]), "all rows stand below each other");
                    if picture >= 100 && there.is_none() && rooms[0] > 37.0 { there = Some(picture - 100) }
                    motion::end(&ctx)
                }).textures_delta.clear();
            }
            there
        };
        let one = took(1);
        assert!(one.is_some_and(|pictures| pictures >= 8), "{one:?}");
        assert_eq!(took(12), one);
    }

    /// Slow answers to an older question do not replace the newer one.
    #[test]
    fn late_answers() {
        let (mut app, _) = app(|_, op, a| {
            let slow = ["old", "1"].iter().any(|w| text(a, "term") == *w || text(a, "user") == *w || text(a, "place") == *w || text(a, "universe") == *w);
            std::thread::sleep(Duration::from_millis(if slow { 250 } else { 20 }));
            Ok(match op {
                "places.search" => json!({"games": [{"placeId": 1, "name": text(a, "term")}], "next": text(a, "term")}),
                "outfits" => json!([{"id": "1", "name": text(a, "user"), "icon": ""}]),
                "places.universe" => json!(text(a, "place")),
                _ => json!([{"placeId": 1, "name": text(a, "universe")}]),
            })
        });
        for word in ["old", "new"] { app.look_for(word); std::thread::sleep(Duration::from_millis(10)) }
        for place in ["1", "2"] { app.look_inside(place); std::thread::sleep(Duration::from_millis(10)) }
        settle(&mut app);
        assert_eq!(app.looked_up(), ["new", "new", "new", "2", "2"].map(str::to_owned));
    }

    /// The open account, the open games and the picked play time are the same after a restart.
    #[test]
    fn choices_stay() {
        let (mut app, _) = self::app(|_, _, _| Ok(Value::Null));
        app.active = "2".into();
        app.store.range = 2;
        app.chosen_games.insert("2".into(), "g1".into());
        (app.clips.volume, app.clips.muted) = (0.35, true);
        let kept: Value = serde_json::from_str(&app.memory().to_string()).unwrap();
        let (mut next, _) = self::app(|_, _, _| Ok(Value::Null));
        assert_eq!(next.store.range, 0, "today at first");
        assert_eq!((next.clips.volume, next.clips.muted), (1.0, false), "loud at first");
        next.take_memory(&kept);
        assert_eq!((next.clips.volume, next.clips.muted), (0.35, true));
        assert_eq!((next.active.as_str(), next.store.range, next.chosen_games["2"].as_str()), ("2", 2, "g1"));
        next.take_memory(&json!({"playTime": 99}));
        assert_eq!(next.store.range, 3);
        next.take_memory(&json!({"active": "1"}));
        assert_eq!(next.store.range, 0, "a file from before");
    }

    /// With "Saved game" everyone goes to its own one, whatever the box says and whoever is open.
    #[test]
    fn saved_games_join() {
        let (mut app, asked) = app(|_, _, _| Ok(json!({"started": 2, "failed": []})));
        let one = |id: &str, place: &str, job: &str| Rc::new(Account { id: id.into(), user: format!("User{id}"), saved_place: place.into(), saved_job: job.into(), ..Default::default() });
        app.accounts = vec![one("1", "11", ""), one("2", "22", "VIP:abc"), one("3", "", "")];
        app.settings = json!({"General": {"ConfirmBatch": "false"}});
        for id in ["1", "2", "3"] { app.checked.insert(id.into()); }
        app.join_by = 4;
        app.active = "2".into();
        app.fill_place();
        assert_eq!((app.join_by, app.place.as_str()), (4, "22"), "another account does not change how to join");
        app.join(None);
        settle(&mut app);
        let last = |asked: &Asked| asked.lock().unwrap().iter().rfind(|x| x.0 == "launch").unwrap().1.clone();
        assert_eq!(last(&asked), json!({"ids": ["1", "2"], "place": "", "job": "", "follow": ""}), "the one without a game stays");
        assert_eq!([0, 1, 2].map(|i| { let a = app.accounts[i].clone(); app.saved_name(&a) }), [Some("Place 11".to_owned()), Some("Place 22".to_owned()), None]);

        app.checked = ["3".to_owned()].into();
        app.join(None);
        assert_eq!(count(&asked, "launch"), 1, "nothing to join");

        // The other ways use the box for everyone, like before.
        app.join_by = 0;
        app.checked = ["1".to_owned(), "2".to_owned()].into();
        app.join(None);
        settle(&mut app);
        assert_eq!(last(&asked)["place"], "22");
    }

    /// Pausing in full screen and pressing there turn each other off.
    #[test]
    fn one_way_in_full_screen() {
        let (mut app, asked) = app(|_, _, _| Ok(json!({})));
        let both = |app: &App| (app.on("AntiAfk", "NotFullScreen"), app.on("AntiAfk", "LeaveFullScreen"));
        assert_eq!(both(&app), (false, false));
        for (name, now) in [("NotFullScreen", (true, false)), ("LeaveFullScreen", (false, true)), ("NotFullScreen", (true, false)), ("NotFullScreen", (false, false)), ("LeaveFullScreen", (false, true)), ("LeaveFullScreen", (false, false))] {
            app.toggle_setting("AntiAfk", name);
            assert_eq!(both(&app), now);
        }
        settle(&mut app);
        assert_eq!(count(&asked, "settings.set"), 8);
    }

    /// The list, and joining from it, belong to the game it was loaded for.
    #[test]
    fn servers_of_one_game() {
        let (mut app, asked) = app(|_, _, _| Ok(json!({})));
        let add = |app: &mut App, place: &str, id: &str| app.servers_news(json!({"place": place, "add": [{"id": id, "type": "Public", "playing": 1, "maxPlayers": 2, "job": id}]}));
        app.place = "11".into();
        app.open_servers(None);
        add(&mut app, "11", "a");
        assert_eq!(app.servers_shown(), ("11".to_owned(), vec!["a".to_owned()]));
        settle(&mut app);
        // The same game again asks nothing new.
        app.close_servers();
        app.open_servers(None);
        settle(&mut app);
        assert_eq!(count(&asked, "servers.list"), 1);
        // Another game empties the list, and what is late for the first one is not put into it.
        app.place = "22".into();
        app.open_servers(None);
        add(&mut app, "11", "b");
        add(&mut app, "22", "c");
        assert_eq!(app.servers_shown(), ("22".to_owned(), vec!["c".to_owned()]));
        settle(&mut app);
        assert_eq!(count(&asked, "servers.list"), 2);
        assert_eq!(asked.lock().unwrap().iter().rfind(|x| x.0 == "servers.list").unwrap().1["place"], "22");
        // On another tab a list that is not done waits, and it goes on when somebody looks again.
        use crate::core::servers::held;
        app.open_servers(Some(1));
        assert!(held());
        app.open_servers(None);
        assert!(!held());
        // However the page closes, nothing is loaded for it any more.
        assert_eq!(count(&asked, "servers.stop"), 0);
        for (i, close) in [App::close_servers, App::close_sheet, |app: &mut App| app.open_control(Some(0))].into_iter().enumerate() {
            app.place = (33 + i).to_string();
            app.open_servers(None);
            close(&mut app);
            settle(&mut app);
            assert_eq!(count(&asked, "servers.stop"), i + 1);
        }
    }

    #[test]
    fn robux_is_asked_again() {
        let (mut app, asked) = app(|n, _, _| if n == 1 { Err("no".into()) } else { Ok(json!({"robux": n, "pin": false})) });
        let a = Account { id: "5".into(), ..Default::default() };
        for (time, asks, robux) in [(10.0, 1, None), (100.0, 1, None), (131.0, 2, Some(2)), (700.0, 2, Some(2)), (735.0, 3, Some(3)), (736.0, 3, Some(3))] {
            motion::pass_time(time);
            app.ask_facts(&a);
            app.ask_facts(&a);
            settle(&mut app);
            assert_eq!((count(&asked, "me.info"), app.facts["5"].known.and_then(|k| k.0)), (asks, robux), "at {time}");
        }
        app.ask_facts(&Account { id: "6".into(), expired: true, ..Default::default() });
        assert_eq!(count(&asked, "me.info"), 3);
    }

    /// Big pictures leave the memory when nobody looks at them any more. Small ones stay.
    #[test]
    fn big_pictures_leave() {
        let (mut app, _) = app(|_, _, _| Ok(Value::Null));
        let put = |app: &mut App, name: &str, size: usize, used: f64| { let p = egui::ColorImage::filled([size, size], egui::Color32::RED); let bytes = p.width() * p.height() * 4; let t = paint::upload(&app.ctx, "picture", p); app.pics.insert(name.into(), Pic::Ready { frames: vec![(t, 1.0)], used, bytes }); };
        motion::pass_time(500.0);
        put(&mut app, "small", 150, 1.0);
        put(&mut app, "seen", 1600, 499.0);
        put(&mut app, "old", 1600, 1.0);
        app.quiet_down();
        assert_eq!(app.pics.len(), 3, "20 MB are fine");
        for i in 0..4 { put(&mut app, &format!("old {i}"), 1600, 1.0) }
        app.quiet_down();
        assert_eq!(app.pics.keys().collect::<Vec<_>>(), ["seen"]);
        app.pics.clear();
        put(&mut app, "small", 150, 1.0);
        put(&mut app, "large", 2000, 480.0);
        put(&mut app, "large seen", 2000, 495.0);
        app.quiet_down();
        assert_eq!(app.pics.keys().collect::<std::collections::BTreeSet<_>>().into_iter().collect::<Vec<_>>(), ["large seen", "small"], "a very big one does not wait two minutes");
    }

    /// A picture of a slot takes as much memory as the place it is shown in needs.
    #[test]
    fn photos_fit_their_place() {
        let (mut app, _) = app(|_, _, _| Ok(Value::Null));
        let sizes = |app: &App| { let mut all: Vec<u32> = app.pics.keys().filter_map(|name| name.strip_prefix("photo:")?.split_once(':')?.0.parse().ok()).collect(); all.sort(); all };
        let ready = |app: &mut App, size: u32| { let name = app.pics.keys().find(|name| name.starts_with(&format!("photo:{size}:"))).unwrap().clone(); let p = egui::ColorImage::filled([size as usize, 10], egui::Color32::RED); let t = paint::upload(&app.ctx, "picture", p); app.pics.insert(name, Pic::Ready { frames: vec![(t, 1.0)], used: 0.0, bytes: 1 }); };
        let wide = |shown: Option<(TextureId, egui::Vec2)>| shown.map(|(_, size)| size.x);
        assert!(app.photo("a.png", egui::vec2(100.0, 60.0)).is_none());
        assert_eq!(sizes(&app), [160]);
        ready(&mut app, 160);
        assert_eq!(wide(app.photo("a.png", egui::vec2(100.0, 60.0))), Some(160.0));
        assert_eq!(wide(app.photo("a.png", egui::vec2(700.0, 60.0))), Some(160.0), "the small one is shown until the large one is there");
        assert_eq!(sizes(&app), [160, 800]);
        ready(&mut app, 800);
        assert_eq!(wide(app.photo("a.png", egui::vec2(700.0, 60.0))), Some(800.0));
        assert_eq!(wide(app.photo("a.png", egui::vec2(100.0, 60.0))), Some(160.0));
        app.photo("a.png", egui::vec2(5000.0, 60.0));
        assert_eq!(sizes(&app), [160, 800, 1600]);

        // What is really loaded
        fn made(url: &str) -> Option<Vec<u8>> {
            let mut out = std::io::Cursor::new(vec![]);
            let picture = image::DynamicImage::new_rgba8(1000, 500);
            match url {
                "check:still" => picture.write_to(&mut out, image::ImageFormat::Png).unwrap(),
                "check:moving" => image::codecs::gif::GifEncoder::new(&mut out).encode_frames((0..3).map(|_| image::Frame::new(picture.to_rgba8()))).unwrap(),
                _ => return None,
            }
            Some(out.into_inner())
        }
        super::super::PICTURES.set(made).ok();
        let loaded = |url: &str| load_picture(url).iter().map(|part| part.0.size()).collect::<Vec<_>>();
        assert_eq!((loaded("photo:160:check:still"), loaded("photo:1600:check:still"), loaded("check:still")), (vec![[160, 80]], vec![[1000, 500]], vec![[1000, 500]]));
        assert_eq!((loaded("photo:160:check:moving"), loaded("photo:1200:check:moving")), (vec![[160, 80]; 3], vec![[700, 350]; 3]));
    }

    /// What was typed into a form, also a password, is gone with the form. The boxes of the window itself stay.
    #[test]
    fn closed_forms_are_forgotten() {
        use egui::text_edit::TextEditState;
        use super::super::{kit::Text, layers::Dialog, layers::Field};
        let (mut app, _) = app(|_, _, _| Ok(Value::Null));
        let ctx = app.ctx.clone();
        super::super::paint::install(&ctx);
        let (mut time, mut search) = (0.0, String::from("abc"));
        let mut draw = |app: &mut App, events: Vec<egui::Event>| for events in [events, vec![], vec![]] {
            time += 0.3;
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1144.0, 804.0))), time: Some(time), events, ..Default::default() };
            let mut shown = ctx.run_ui(input, |ui| {
                motion::begin(&app.ctx.clone(), false, false, 0.0);
                super::super::kit::begin(&app.ctx.clone());
                app.shell = app.ctx.content_rect();
                Text::new("Search").show(ui, Rect::from_min_size(egui::pos2(20.0, 20.0), egui::vec2(200.0, 36.0)), Id::new("search"), &mut search);
                app.draw_layers()
            });
            shown.textures_delta.clear();
        };
        let kept = |app: &App| app.ctx.data(|data| (data.count::<TextEditState>(), data.count::<egui::scroll_area::State>()));

        draw(&mut app, vec![]);
        let before = kept(&app);
        assert_eq!(before, (1, 0));
        for round in 0..3 {
            app.modal(Dialog::new("Password", "Test").field(Field::new("Password", "password", "").password()).field(Field::new("Note", "note", "").area()));
            draw(&mut app, vec![]);
            draw(&mut app, vec![egui::Event::Text("secret".into())]);
            assert_eq!(kept(&app), (3, 2), "the form is there in round {round}");
            if round == 1 { app.modal(Dialog::new("Another", "Test").field(Field::new("Name", "name", ""))); draw(&mut app, vec![]); assert_eq!(kept(&app), (2, 1), "only the new form is there") }
            app.close_dialog();
            draw(&mut app, vec![]);
            assert!(app.dialog.is_none() && app.layers.is_empty());
            assert_eq!(kept(&app), before, "nothing of the form stays in round {round}");
        }
    }
    /// A click next to a popup closes it like Escape. One inside, a pulled mouse, the rest of a double click and a popup that needs an answer leave it open.
    #[test]
    fn a_click_beside_a_popup() {
        use super::super::layers::{Dialog, Field};
        let (mut app, _) = app(|_, _, _| Ok(Value::Null));
        let ctx = app.ctx.clone();
        super::super::paint::install(&ctx);
        let mut time = 0.0;
        // A press at one place, let go at another
        let mut mouse = |app: &mut App, from: [f32; 2], to: [f32; 2], wait: f64| {
            let button = |at: egui::Pos2, pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
            let (from, to) = (egui::Pos2::from(from), egui::Pos2::from(to));
            for (step, events) in [(wait, vec![egui::Event::PointerMoved(from)]), (0.02, vec![button(from, true)]), (0.02, vec![egui::Event::PointerMoved(to)]), (0.02, vec![button(to, false)]), (0.02, vec![])] {
                time += step;
                let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1144.0, 804.0))), time: Some(time), events, ..Default::default() };
                let mut shown = ctx.run_ui(input, |_| { motion::begin(&app.ctx.clone(), false, false, 0.0); super::super::kit::begin(&app.ctx.clone()); app.shell = app.ctx.content_rect(); app.draw_layers() });
                shown.textures_delta.clear();
            }
        };
        let form = || Dialog::new("Edit account", "Test").field(Field::new("Alias", "alias", "")).submit("Save", |_, _| true);
        let (beside, inside, free) = ([60.0, 60.0], [572.0, 402.0], [900.0, 700.0]);

        app.modal(form());
        mouse(&mut app, inside, inside, 1.0);
        mouse(&mut app, inside, beside, 1.0);
        assert_eq!(app.top(), Some(Layer::Popup), "inside, and pulled out of it");
        let asked = Rc::new(std::cell::Cell::new(0));
        let told = asked.clone();
        app.modal(form().on_close(move |_| told.set(told.get() + 1)));
        mouse(&mut app, inside, inside, 1.0);
        mouse(&mut app, beside, beside, 1.0);
        assert_eq!((app.top(), asked.get()), (None, 1), "beside it");

        mouse(&mut app, free, free, 1.0);
        app.modal(form());
        mouse(&mut app, free, free, 0.05);
        assert_eq!(app.top(), Some(Layer::Popup), "the second half of a double click");
        mouse(&mut app, free, free, 1.0);
        assert_eq!(app.top(), None, "a click of its own");

        app.modal(form().fixed());
        mouse(&mut app, inside, inside, 1.0);
        mouse(&mut app, beside, beside, 1.0);
        assert_eq!(app.top(), Some(Layer::Popup), "one that needs an answer");
    }
    /// An entry with an arrow opens its menu beside it: with the mouse, a click or the keyboard.
    #[test]
    fn menus_open_to_the_side() {
        use super::super::menu::Opt;
        use egui::{Key, Pos2, pos2, vec2};
        let (mut app, _) = app(|_, _, _| Ok(Value::Null));
        let ctx = app.ctx.clone();
        super::super::paint::install(&ctx);
        let (time, size) = (std::cell::Cell::new(0.0), std::cell::Cell::new(vec2(1144.0, 804.0)));
        // One step of the mouse or a key, then some time without anything
        let pass = |app: &mut App, events: Vec<egui::Event>, wait: f64| {
            for (i, events) in std::iter::once(events).chain((0..(wait / 0.02) as usize).map(|_| vec![])).enumerate() {
                time.set(time.get() + if i == 0 { 0.016 } else { 0.02 });
                let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size.get())), time: Some(time.get()), events, ..Default::default() };
                let mut shown = ctx.run_ui(input, |_| { motion::begin(&app.ctx.clone(), false, false, 0.0); super::super::kit::begin(&app.ctx.clone()); app.shell = app.ctx.content_rect(); if app.menu_open() { app.menu_keys() } app.draw_menu() });
                shown.textures_delta.clear();
            }
        };
        let go = |app: &mut App, x: f32, y: f32, wait: f64| pass(app, vec![egui::Event::PointerMoved(pos2(x, y))], wait);
        let click = |app: &mut App, x: f32, y: f32| {
            go(app, x, y, 0.04);
            for pressed in [true, false] { pass(app, vec![egui::Event::PointerButton { pos: pos2(x, y), button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }], 0.0) }
            pass(app, vec![], 0.3)
        };
        let key = |app: &mut App, key: Key| { for pressed in [true, false] { pass(app, vec![egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Default::default() }], 0.0) } pass(app, vec![], 0.3) };
        let ran = Rc::new(std::cell::RefCell::new(String::new()));
        let open = |app: &mut App, x: f32, y: f32| {
            let entry = |name: &'static str| { let ran = ran.clone(); Opt::new(name, "copy").run(move |_| ran.borrow_mut().push_str(name)) };
            go(app, x, y, 0.5);
            app.point_menu(vec![entry("a"), Opt::new("Copy", "copy").sub(vec![entry("b"), Opt::line(), entry("c"), entry("d")]), entry("e"), Opt::new("Tags", "tag").sub(vec![entry("f")]), entry("g")]);
            pass(app, vec![], 0.6);
        };
        let side = |app: &App| app.menus().and_then(|m| m.1).map(|s| s.0);
        // Where an entry is: every one is 36 high
        let row = |n: usize| 306.0 + 24.0 + 36.0 * n as f32;

        open(&mut app, 300.0, 306.0);
        assert_eq!(app.menus().map(|m| (m.0.min, m.1.is_some())), Some((pos2(300.0, 306.0), false)));
        go(&mut app, 350.0, row(1), 0.02);
        assert_eq!(side(&app), None, "not while the mouse only passes");
        pass(&mut app, vec![], 0.3);
        assert_eq!(side(&app), Some(1), "after a moment");
        let (main, Some((_, beside))) = app.menus().unwrap() else { panic!() };
        assert!(beside.left() > main.right() && beside.left() < main.right() + 8.0 && (beside.top() + 24.0 - row(1)).abs() < 2.0, "right beside its entry: {main:?} {beside:?}");

        for (x, y) in [(380.0, 0.4), (430.0, 0.8), (480.0, 1.1), (520.0, 1.3), (560.0, 1.4)] { go(&mut app, x, row(1) + 36.0 * y, 0.0) }
        pass(&mut app, vec![], 1.0);
        assert_eq!(side(&app), Some(1), "over other entries on the way there");
        go(&mut app, 600.0, row(1), 0.6);
        go(&mut app, 420.0, row(3), 0.6);
        assert_eq!(side(&app), Some(3), "the next one");
        go(&mut app, 400.0, row(4), 0.6);
        assert_eq!((side(&app), app.menu_open()), (None, true), "an entry without an arrow closes it");
        go(&mut app, 400.0, row(1), 0.6);
        click(&mut app, 600.0, beside.top() + 24.0 + 36.0 + 11.0);
        assert_eq!((ran.take(), app.menu_open()), ("c".to_owned(), false));

        open(&mut app, 300.0, 306.0);
        click(&mut app, 350.0, row(3));
        assert_eq!((side(&app), app.menu_open()), (Some(3), true), "a click opens it too");
        click(&mut app, 350.0, row(3));
        assert_eq!((side(&app), app.menu_open()), (Some(3), true), "and never closes it");
        click(&mut app, 900.0, 700.0);
        assert_eq!((app.menu_open(), ran.take()), (false, String::new()), "beside both");

        open(&mut app, 300.0, 306.0);
        for k in [Key::ArrowDown, Key::ArrowRight] { key(&mut app, k) }
        assert_eq!(side(&app), None, "the first entry has none");
        for k in [Key::ArrowDown, Key::ArrowRight] { key(&mut app, k) }
        assert_eq!(side(&app), Some(1));
        key(&mut app, Key::ArrowLeft);
        assert_eq!((side(&app), app.menu_open()), (None, true));
        for k in [Key::Enter, Key::Escape] { key(&mut app, k) }
        assert_eq!((side(&app), app.menu_open()), (None, true), "Escape closes only the last one");
        for k in [Key::Enter, Key::ArrowDown, Key::ArrowDown, Key::Enter] { key(&mut app, k) }
        assert_eq!((ran.take(), app.menu_open()), ("d".to_owned(), false));
        open(&mut app, 300.0, 306.0);
        key(&mut app, Key::Escape);
        assert!(!app.menu_open());

        // On the left without room on the right, and never outside the window
        for (wide, x, left) in [(1144.0, 880.0, true), (1144.0, 640.0, false), (700.0, 250.0, false), (700.0, 220.0, false), (520.0, 140.0, false)] {
            size.set(vec2(wide, 560.0));
            open(&mut app, x, 306.0);
            let (main, _) = app.menus().unwrap();
            go(&mut app, main.left() + 60.0, main.top() + 24.0 + 36.0, 0.6);
            let (main, Some((_, beside))) = app.menus().unwrap() else { panic!("{wide} {x}") };
            assert!(beside.left() >= 19.0 && beside.right() <= wide - 19.0 && beside.top() >= 19.0 && beside.bottom() <= 541.0, "{wide} {x}: {beside:?}");
            assert!(!left || beside.right() < main.left(), "{wide} {x}: {main:?} {beside:?}");
            app.close_menu(true);
        }
    }
    #[test]
    fn the_history_has_an_end() {
        let (mut app, _) = app(|_, _, _| Ok(Value::Null));
        app.history_news(&json!({"at": 1, "kind": "joined"}));
        assert!(app.history.rows.is_none(), "it is read when the page opens");
        app.history.rows = Some(vec![]);
        for at in 1..=1300 { app.history_news(&json!({"at": at, "kind": "joined"})) }
        let rows = app.history.rows.as_ref().unwrap();
        assert_eq!((rows.len(), rows[0].at, rows[999].at), (1000, 1300, 301), "the newest ones stay");
        let today = chrono::Local::now().date_naive();
        assert_eq!([0, 1, 2].map(|days| super::super::tags::day_name(today - chrono::Days::new(days), today))[..2], ["Today", "Yesterday"]);
    }

    #[test]
    fn switches_are_the_same_everywhere() { for own in OWN { one_switch(own) } }
    fn one_switch(own: &Own) {
        let (mut app, asked) = app(|_, _, _| Ok(Value::Null));
        let (section, name) = own.main;
        let picked = |app: &mut App, who: [bool; 2]| app.accounts = ["1", "2"].iter().zip(who).map(|(id, rejoin)| Rc::new(Account { id: id.to_string(), rejoin, minimize: rejoin, random: rejoin, ..Default::default() })).collect();
        let shown = |app: &App| (app.on(section, name), app.does(own, &app.accounts[0]), app.does(own, &app.accounts[1]));
        app.settings = json!({section: {name: "true"}});

        picked(&mut app, [false, false]);
        assert_eq!(shown(&app), (false, false, false), "nobody is picked");
        app.toggle_setting(section, name);
        assert_eq!(app.setting(section, name), "true", "it stays ready");
        let everyone = asked.lock().unwrap().iter().any(|(op, a)| op == "accounts.window" && a["ids"] == json!(["1", "2"]) && a["values"][own.name] == true);
        if own.pages.is_some() { assert_eq!((app.top(), everyone), (Some(Layer::Sheet(super::super::layers::Sheet::Control)), false), "it shows where to pick an account") } else { settle(&mut app); assert!(asked.lock().unwrap().iter().any(|(op, a)| op == "accounts.window" && a["ids"] == json!(["1", "2"]) && a["values"][own.name] == true), "it picks everyone") }
        picked(&mut app, [true, false]);
        assert_eq!(shown(&app), (true, true, false), "one account turns the main switch on");
        app.toggle_setting(section, name);
        assert_eq!(shown(&app), (false, false, false), "the main switch turns the account off");
        app.toggle_setting(section, name);
        assert_eq!(shown(&app), (true, true, false), "and on again");

        app.toggle_setting(section, name);
        if let Some(later) = own.later { app.settings[section][later] = json!("false") }
        app.last_call = 0;
        app.resume(own, &["2".into()]);
        assert_eq!((app.setting(section, name), app.last_call), ("true", 2), "the account from before is turned off, the main switch on");
        app.resume(own, &["2".into()]);
        assert_eq!(app.last_call, 2, "only once");

        // A fresh PC without any account
        let Some(later) = own.later else { return };
        app.settings = json!({section: {name: "true", later: "false"}});
        app.accounts = vec![];
        assert!(!app.on(section, name));
        app.toggle_setting(section, name);
        assert_eq!((app.on(section, name), app.setting(section, later)), (true, "true"), "it can be turned on without an account");
        app.toggle_setting(section, name);
        assert!(!app.on(section, name), "and off");
        app.toggle_setting(section, name);
        picked(&mut app, [true, true]);
        assert_eq!(shown(&app), (true, true, true));
        app.set_own(own, vec!["1".into()], false);
        assert_eq!(app.setting(section, later), "false", "somebody was left out, so new accounts start without it");

        // Accounts are there, but it was never turned on.
        app.settings = json!({section: {name: "true", later: "false"}});
        picked(&mut app, [false, false]);
        app.toggle_setting(section, name);
        settle(&mut app);
        assert_eq!((app.top(), app.setting(section, later)), (None, "true"), "nothing has to be picked first");
    }

    #[test]
    fn share_links_are_private_servers() {
        let (mut app, _) = app(|_, _, _| Ok(Value::Null));
        for (job, how) in [("https://www.roblox.com/share?code=0123456789abcdef&type=Server", 2), ("https://www.roblox.com/games/1/x?privateServerLinkCode=1234", 2), ("VIP:abc", 2), ("8a6b1c2d-0000-4000-8000-123456789abc", 1), ("", 0)] {
            app.accounts = vec![Rc::new(Account { id: "5".into(), saved_place: "1".into(), saved_job: job.into(), ..Default::default() })];
            app.active = "5".into();
            app.fill_place();
            assert_eq!(app.join_by, how, "{job} {}", is_private(job));
        }
    }
}
