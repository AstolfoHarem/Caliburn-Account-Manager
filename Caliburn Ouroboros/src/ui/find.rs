//! Ctrl K: finds accounts, actions, pages and single settings, and does them right away.
use super::{app::{Act, App, Rep}, control, kit::*, layers::Layer, motion, paint::*, servers, settings::FOUND, sound};
use egui::{Color32, CursorIcon, Id, Key, Modifiers, Rect, Sense, Ui, Vec2, pos2, vec2};
use serde_json::json;
use std::rc::Rc;

/// One thing that can be found. `also` holds more words it can be found by.
#[derive(Clone)]
struct Entry { label: String, note: String, icon: &'static str, image: String, also: String, keys: &'static str, flips: Option<(&'static str, &'static str)>, run: Rep }
impl Entry {
    fn new(label: impl Into<String>, note: impl Into<String>, icon: &'static str, run: impl Fn(&mut App) + 'static) -> Entry { Entry { label: label.into(), note: note.into(), icon, image: String::new(), also: String::new(), keys: "", flips: None, run: Rc::new(run) } }
    fn also(self, words: impl Into<String>) -> Entry { Entry { also: words.into(), ..self } }
    fn keys(self, keys: &'static str) -> Entry { Entry { keys, ..self } }
    /// How well it fits: smaller is better. Every word has to be somewhere.
    fn fits(&self, words: &[&str], whole: &str) -> Option<u32> {
        // In English and in the language of the app.
        [&*self.label, &tr(&self.label)].into_iter().filter_map(|label| self.fits_as(&label.to_lowercase(), words, whole)).min()
    }
    fn fits_as(&self, label: &str, words: &[&str], whole: &str) -> Option<u32> {
        let all = format!("{label} {} {} {}", self.note, tr(&self.note), self.also).to_lowercase();
        if !words.iter().all(|word| all.contains(word)) { return None }
        Some(if label == whole { 0 } else if label.starts_with(whole) { 1 } else if words.iter().all(|word| label.split([' ', '-']).any(|part| part.starts_with(word))) { 2 } else if words.iter().all(|word| label.contains(word)) { 3 } else { 4 })
    }
}

#[derive(Default)]
pub struct FindView { text: String, at: usize, shown: Rc<Vec<Entry>>, built: Option<(String, u64)>, /// What was used last, the newest first
    used: Vec<String>, scroll: bool }

/// Where a setting is: a tab of the settings or of the account control.
#[derive(Clone, Copy)]
pub enum Home { Settings(&'static str), Control(usize) }
/// Every single setting: its label, where it is, its name for a switch, and more words for it.
type Setting = (&'static str, Home, Option<(&'static str, &'static str)>, &'static str);
const fn s(label: &'static str, tab: &'static str, section: &'static str, name: &'static str, also: &'static str) -> Setting { (label, Home::Settings(tab), Some((section, name)), also) }
const fn c(label: &'static str, tab: usize, section: &'static str, name: &'static str, also: &'static str) -> Setting { (label, Home::Control(tab), Some((section, name)), also) }
const fn o(label: &'static str, tab: &'static str, also: &'static str) -> Setting { (label, Home::Settings(tab), None, also) }
const fn oc(label: &'static str, tab: usize, also: &'static str) -> Setting { (label, Home::Control(tab), None, also) }
pub const SETTINGS: &[Setting] = &[
    o("Start with Windows", "General", "autostart boot"), s("Always on top", "General", "Interface", "AlwaysOnTop", "pin"), s("Check for updates", "General", "General", "CheckForUpdates", ""), o("Data folder", "General", "files"), o("Roblox cleanup", "General", "disk space cache storage logs old versions delete clear junk"),
    s("Online status", "General", "General", "ShowPresence", "presence dot"), o("Refresh", "General", "online status minutes"), s("Check logins on start", "General", "General", "CheckSessions", "expired"), s("Renew old logins", "General", "General", "AutoCookieRefresh", "cookie"), s("Save passwords", "General", "General", "SavePasswords", ""),
    s("Hide unused dot", "General", "General", "DisableAgingAlert", "old"), s("Hide usernames", "General", "General", "HideUsernames", "streamer privacy"), s("Hide pictures", "General", "General", "DisableImages", "images"), s("Confirm bulk actions", "General", "General", "ConfirmBatch", "ask several"), o("Hidden questions", "General", "reset ask again"),
    s("Multi Roblox", "Launch", "General", "EnableMultiRbx", "several windows at once"), s("Close leftover Roblox", "Launch", "General", "CloseTrayRoblox", "tray background"), s("Hide Roblox warning", "Launch", "General", "HideRbxAlert", ""), o("Delay between accounts", "Launch", "launch wait seconds"), s("Skip delay when ready", "Launch", "General", "AsyncJoin", ""), s("Replace old window", "Launch", "General", "AutoCloseLastProcess", "close"), o("Recent games", "Launch", "number"),
    s("Random server", "Launch", "General", "ShufflePicked", "shuffle"), s("Emptiest server", "Launch", "General", "ShuffleChoosesLowestServer", "small low players"), o("Server pages", "Launch", ""), s("Unlock FPS", "Launch", "General", "UnlockFPS", "framerate"), o("FPS limit", "Launch", "framerate"), o("ClientAppSettings.json", "Launch", "fflags flags"),
    s("Old join method", "Launch", "General", "UseOldJoin", ""), s("Teleport join", "Launch", "General", "IsTeleport", ""), o("Roblox version", "Launch", ""), o("Region format", "Launch", "server"), o("Region lookup", "Launch", "server ip"),
    s("Anti-AFK", "AFK", "AntiAfk", "Enabled", "idle kick 20 minutes"), o("Method", "AFK", "anti-afk press key rejoin kick"), o("Key", "AFK", "anti-afk zoom jump walk"), o("Interval", "AFK", "anti-afk minutes"), s("Reset character", "AFK", "AntiAfk", "Reset", "anti-afk respawn"), s("Pause Anti-AFK in full screen", "AFK", "AntiAfk", "NotFullScreen", "fullscreen borderless"), s("Press in exclusive full screen", "AFK", "AntiAfk", "LeaveFullScreen", "anti-afk fullscreen ignore minimize game"),
    s("Auto Rejoin", "AFK", "Rejoin", "Enabled", "reconnect disconnect kick"), s("Same server", "AFK", "Rejoin", "SameServer", "rejoin"), o("Tries", "AFK", "rejoin unlimited"),
    s("Mute in background", "Performance", "Performance", "MuteBackground", "sound windows"), s("Efficiency mode in background", "Performance", "Performance", "SavePower", "cpu power eco"), s("Auto Minimize", "Performance", "AccountControl", "MinimizePicked", "after joining efficiency"), s("Keep minimized", "Performance", "AccountControl", "AutoMinimize", ""), s("Auto Arrange", "Performance", "AccountControl", "AutoGrid", "grid tile windows"), o("Roblox window size", "Performance", "small scale width height dimensions pixels auto arrange grid minimize"), o("Window opacity", "Performance", "see-through transparent"),
    s("Stealth mode", "Browser", "General", "Stealth", "automation"), s("Proxies", "Browser", "General", "UseProxies", ""), o("Proxy list", "Browser", "proxies socks http"), o("Proxy timeout", "Browser", ""), o("Proxies tested", "Browser", ""), o("NopeCHA key", "Browser", "captcha"), s("Auto solve", "Browser", "General", "NopechaAutoSolve", "captcha"), o("Extensions and proxies", "Browser", "folder"),
    o("Theme", "Look", "pack folder skin pictures astolfo"), o("Mode", "Look", "light dark sakura midnight colors theme"), o("Window size", "Look", "scale zoom"), s("Scale text", "Look", "General", "ScaleFonts", "font"), s("Animations", "Look", "Interface", "Animations", "motion"), s("Loading screen", "Look", "Interface", "LoadingScreen", ""),
    o("Caliburn Clipping", "Add Ons", "add-on addon install uninstall clips record video"),
    s("Clipping", "Clipping", "Clipping", "Enabled", "clips record video replay"), o("Saved clips", "Clipping", "clip folder gallery videos player watch open"), s("Other games", "Clipping", "Clipping", "Others", "clip programs experimental add"), o("Hotkey", "Clipping", "clip key shortcut"), o("Clip length", "Clipping", "duration seconds minutes"), o("Clip quality", "Clipping", "resolution 720p 1080p"), o("Clip FPS", "Clipping", "framerate"),
    s("Game audio", "Clipping", "Clipping", "Game", "clip sound"), s("System audio", "Clipping", "Clipping", "System", "clip sound desktop"), s("Microphone", "Clipping", "Clipping", "Microphone", "clip voice mic"),
    s("Auto Clipping", "Clipping", "Clipping", "Auto", "kick disconnect crash rejoin"), o("Auto length", "Clipping", "clip duration seconds"), o("Auto quality", "Clipping", "clip resolution"), s("Send to webhook", "Clipping", "Clipping", "Send", "discord clips"), s("Auto Delete", "Clipping", "Clipping", "Delete", "clips sent webhook"),
    s("Kicks", "Clipping", "Clipping", "Kick", "auto clip events"), s("Idle kicks", "Clipping", "Clipping", "Idle", "auto clip events afk"), s("Disconnects", "Clipping", "Clipping", "Disconnect", "auto clip events connection"),
    s("Server shutdowns", "Clipping", "Clipping", "Shutdown", "auto clip events update"), s("Crashes", "Clipping", "Clipping", "Crash", "auto clip events"), s("Rejoins", "Clipping", "Clipping", "Rejoin", "auto clip events"),
    o("Uninstall", "About", "remove delete app"), o("Volume", "Sounds", "sounds mute"), o("Protection", "Security", "password lock encryption"), s("Hide from screenshots", "Security", "General", "HideCapture", "stream obs discord recording capture"), s("Developer mode", "Developer", "Developer", "DevMode", ""), o("Log", "Developer", "errors"),
    c("Name in title", control::INSTANCES, "General", "WindowNames", "window rename"), c("Close over limit", control::INSTANCES, "AccountControl", "AutoCloseExcess", "maximum"), oc("Window limit", control::INSTANCES, "maximum instances"), c("Show this page on start", control::INSTANCES, "AccountControl", "StartOnLaunch", "account control"),
    c("Save history", control::HISTORY, "General", "History", "log"), oc("Webhook", control::DISCORD, "discord"), c("Follow server changes", control::SYNC, "AccountControl", "PersistenceFollow", "server sync"), oc("Main account", control::SYNC, "server sync follow"),
    c("Auto Relaunch", control::RELAUNCH, "AccountControl", "AutoRelaunch", "crash"), oc("Retry delay", control::RELAUNCH, "relaunch"), c("Watcher", control::WATCHER, "Watcher", "Enabled", "close"), c("Ignore open windows", control::WATCHER, "Watcher", "IgnoreExistingProcesses", "watcher"), c("Save positions", control::WATCHER, "Watcher", "SaveWindowPositions", "window place"),
    c("Home menu", control::WATCHER, "Watcher", "ExitOnBeta", "watcher close"), c("Ignore teleports", control::WATCHER, "Watcher", "VerifyDataModel", "watcher"), c("No connection", control::WATCHER, "Watcher", "ExitIfNoConnection", "watcher close"), c("Low memory", control::WATCHER, "Watcher", "CloseRbxMemory", "watcher close ram"), c("Other title", control::WATCHER, "Watcher", "CloseRbxWindowTitle", "watcher close"), oc("Handle by Sysinternals", control::WATCHER, "watcher"),
];

const BOX: &str = "find everything";
const HIGH: f32 = 42.0;

impl App {
    pub fn open_find(&mut self) {
        if !self.open || self.loading.is_some() || matches!(self.top(), Some(Layer::Popup | Layer::Search)) { return }
        (self.find.text, self.find.at, self.find.built) = (String::new(), 0, None);
        self.open_layer(Layer::Search);
        self.ctx.memory_mut(|m| m.request_focus(Id::new(BOX)))
    }
    /// Keys while it is open. The text box gets the others.
    pub fn find_keys(&mut self) {
        let hit = |app: &App, m: Modifiers, k: Key| app.ctx.input_mut(|i| i.consume_key(m, k));
        let n = self.find.shown.len();
        if hit(self, Modifiers::COMMAND, Key::K) || hit(self, Modifiers::NONE, Key::Escape) { return self.close_layer(Layer::Search) }
        let (down, up) = (hit(self, Modifiers::NONE, Key::ArrowDown), hit(self, Modifiers::NONE, Key::ArrowUp));
        if (down || up) && n > 0 { self.find.at = (self.find.at + if down { 1 } else { n - 1 }) % n; self.find.scroll = true; sound::play("tick", 1.0) }
        if hit(self, Modifiers::NONE, Key::Enter) && let Some(e) = self.find.shown.get(self.find.at).cloned() { self.use_entry(e) }
    }
    fn use_entry(&mut self, e: Entry) {
        self.find.used.retain(|used| *used != e.label);
        self.find.used.insert(0, e.label.clone());
        self.find.used.truncate(6);
        // A switch is flipped in place, so it can be seen and flipped back.
        if let Some((section, name)) = e.flips { sound::play("switch", if self.on(section, name) { 0.88 } else { 1.12 }); return (e.run)(self) }
        self.close_layer(Layer::Search);
        self.later(0.0, move |app| (e.run)(app))
    }
    fn go_to(&mut self, home: Home, label: &'static str) {
        match home { Home::Settings(tab) => self.open_settings(Some(tab)), Home::Control(tab) => self.open_control(Some(tab)) }
        if !label.is_empty() { motion::start(Id::new((FOUND, label))) }
    }

    fn entries(&self) -> Vec<Entry> {
        let one = self.current();
        let mut all: Vec<Entry> = vec![];
        // Actions
        let act = |label: &str, icon: &'static str, also: &str, run: fn(&mut App)| Entry::new(label, "", icon, run).also(also);
        if let Some(a) = &one {
            let on = |label: &str, icon: &'static str, also: &str, run: fn(&mut App)| Entry::new(label, self.name(a), icon, run).also(also);
            all.extend([on("Join server", "play", "launch start play", |app| app.join(None)).keys("Enter"), on("Friends", "users", "online requests join", |app| app.friends_tool()), on("Compare items", "compare", "inventory limiteds", |app| app.open_items()), on("Tags", "tag", "color label", |app| app.manage_tags()),
                on("Edit account", "edit", "alias description password", |app| app.edit_account()).keys("F2"), on("Move to group", "move", "", |app| app.move_accounts()), on("Avatar", "shirt", "outfit wear", |app| app.open_avatars()), on("Private servers", "game", "vip who can invite", |app| app.private_servers()),
                on("Window settings", "shrink", "cpu fps limit framerate anti-afk minimize background rejoin", |app| { let all = app.targets(); app.window_settings(all) }), on("Open in browser", "globe", "website", |app| { let all = app.targets(); app.browse(json!({}), &all) }), on("Log in again", "user", "expired cookie", |app| if let Some(a) = app.one_account() { app.login_again(a) }),
                on("Quick Log In", "phone", "code", |app| if let Some(a) = app.one_account() { app.quick_login(a) }), on("Change password", "key", "", |app| if let Some(a) = app.one_account() { app.change_password(a) }), on("Change email", "mail", "", |app| if let Some(a) = app.one_account() { app.change_email(a) }), on("Display name", "edit", "rename", |app| if let Some(a) = app.one_account() { app.change_name(a) }),
                on("Sign out others", "out", "logout sessions", |app| if let Some(a) = app.one_account() { app.sign_out_others(a) }), on("Remove account", "trash", "delete", |app| { let all = app.targets(); app.remove_accounts(all) }).keys("Delete")]);
            if a.running() { all.extend([on("Close Roblox", "stop", "kill", |app| { let all = app.targets(); app.players("close", all) }), on("Show window", "maximize", "", |app| { let all = app.targets(); app.players("show", all) }), on("Minimize window", "minus", "", |app| { let all = app.targets(); app.players("minimize", all) })]) }
        }
        all.extend([act("Add account", "plus", "login new cookie", |app| app.add_account()), act("Close all Roblox", "stop", "kill end processes", |app| app.close_all()), act("Manage groups", "folder", "new create delete rename group", |app| app.manage_groups()), act("Select all", "check", "accounts", |app| app.check_all()).keys("Ctrl A"),
            act("Close timer", "clock", "sleep shutdown turn off pc later stop", |app| app.close_timer(None)), act("Arrange windows", "grid", "grid tile", |app| app.call("instances.grid", json!({}), |app, n| { let n = n.as_u64().unwrap_or(0) as usize; app.ok(format!("{} arranged", super::app::plural(n, "window"))) })), act("Press Anti-AFK now", "clock", "keys test", |app| app.call_ok("afk.now", json!({}), "The keys are pressed when you stop typing")),
            act("Check all logins", "pulse", "expired cookie", |app| { let all = app.accounts.clone(); app.check_logins(all) }), act("Refresh online status", "refresh", "presence", |app| app.call_ok("accounts.presence", json!({}), "Online status refreshed")), act("Fix Multi Roblox", "layers", "several", |app| app.tell("multi.fix", json!({}))),
            act("Save backup", "save", "export", |app| app.save_backup()), act("Restore backup", "undo", "import", |app| app.restore_backup()), act("Find proxies", "globe", "scraper free socks http list", |app| app.open_proxies(Some(super::proxies::FIND), false)), act("Import accounts", "drop", "other manager", |app| app.import_accounts()), act("Clear saved games", "bookmark", "", |app| app.clear_saved_games()),
            act("Light or dark", "moon", "theme night day sakura midnight", |app| { let dark = app.setting("Interface", "Theme") == "midnight"; app.set_theme(if dark { "sakura" } else { "midnight" }) }), act("Small window", "shrink", "compact pill mini", |app| app.show_pill()), act("Shortcuts", "help", "keys help", |app| app.help()),
            act("Open data folder", "folder", "files", |app| app.tell("settings.folder", json!({}))), act("New theme", "palette", "create make pack", |app| app.new_theme()), act("Open theme folder", "folder", "packs skins", |app| app.tell("themes.folder", json!({}))), act("Open log", "note", "errors", |app| app.tell("settings.log", json!({}))), act("Update", "refresh", "new version check", |app| app.check_update()), act("GitHub", "link", "project", |app| app.tell("link", json!({"name": "project"})))]);
        if self.undos > 0 { all.push(act("Undo remove", "undo", "restore account", |app| app.undo_remove()).keys("Ctrl Z")) }

        for a in &self.accounts {
            let id = a.id.clone();
            let mut e = Entry::new(self.name(a), if self.on("General", "HideUsernames") { String::new() } else { format!("@{}", a.user) }, "user", move |app| { app.close_sheet(); app.clear_search(); app.open_account(&id) }).also(format!("{} {} {}", a.desc, a.group, a.tags.iter().map(|t| format!("#{t}")).collect::<Vec<_>>().join(" ")));
            e.image = self.faces.get(&a.id).cloned().unwrap_or_else(|| "assets/Face.png".into());
            all.push(e)
        }
        for (tab, icon) in super::settings::TABS.into_iter().filter(|tab| self.has_tab(tab.0)) { all.push(Entry::new(tab, "Settings", icon, move |app| app.go_to(Home::Settings(tab), ""))) }
        for (i, (tab, icon)) in control::TABS.into_iter().enumerate() { all.push(Entry::new(tab, "Account control", icon, move |app| app.go_to(Home::Control(i), ""))) }
        for (i, (tab, icon)) in servers::TABS.into_iter().enumerate() { all.push(Entry::new(tab, "Servers", icon, move |app| app.open_servers(Some(i)))) }

        for &(label, home, flips, also) in SETTINGS {
            let clips = matches!(home, Home::Settings("Clipping"));
            if clips && !self.addons.clipping { continue }
            // What is greyed out on the page can't be switched here either.
            let needs: &[&str] = match flips { Some((_, "Enabled")) => &[], Some((_, "Send" | "Kick" | "Idle" | "Disconnect" | "Shutdown" | "Crash" | "Rejoin")) => &["Enabled", "Auto"], Some((_, "Delete")) => &["Enabled", "Auto", "Send"], _ => &["Enabled"] };
            let flips = flips.filter(|_| !clips || needs.iter().all(|name| self.on("Clipping", name)));
            let (place, icon) = match home { Home::Settings(tab) => (tab, super::settings::TABS.iter().find(|t| t.0 == tab).map_or("gear", |t| t.1)), Home::Control(tab) => control::TABS[tab] };
            let run: Rep = match flips { Some((section, name)) => Rc::new(move |app| app.toggle_setting(section, name)), None => Rc::new(move |app| app.go_to(home, label)) };
            all.push(Entry { run, flips, ..Entry::new(label, place, icon, |_| {}).also(also) })
        }
        for (note, icon, places) in [("Favorites", "star", &self.favorites), ("Recent", "clock", &self.recent)] {
            for p in places.iter().take(60) { let game = p.clone(); let mut e = Entry::new(p.name.clone(), note, icon, move |app| app.pick_game(game.clone())); e.image = p.icon.clone(); all.push(e) }
        }
        all
    }
    fn search_everything(&mut self) {
        let key = (self.find.text.clone(), self.news);
        if self.find.built.as_ref() == Some(&key) { return }
        let fresh = self.find.built.as_ref().is_none_or(|b| b.0 != key.0);
        let whole = key.0.trim().to_lowercase();
        let words: Vec<&str> = whole.split_whitespace().collect();
        let all = self.entries();
        let shown: Vec<Entry> = if words.is_empty() {
            let mut first: Vec<Entry> = self.find.used.iter().filter_map(|used| all.iter().find(|e| e.label == *used).cloned()).collect();
            for e in &all { if first.len() >= 24 { break } if e.flips.is_none() && !first.iter().any(|f| f.label == e.label) { first.push(e.clone()) } }
            first
        } else {
            let mut found: Vec<(u32, Entry)> = all.into_iter().filter_map(|e| Some((e.fits(&words, &whole)?, e))).collect();
            found.sort_by_key(|f| f.0);
            found.truncate(40);
            found.into_iter().map(|f| f.1).collect()
        };
        self.find.at = if fresh { 0 } else { self.find.at.min(shown.len().saturating_sub(1)) };
        self.find.scroll |= fresh;
        self.find.shown = Rc::new(shown);
        self.find.built = Some(key)
    }

    pub fn find_rect(&self) -> Rect {
        let (w, h) = (self.shell.width(), self.shell.height());
        let rows = ((h * 0.72 - 70.0) / HIGH).floor().clamp(3.0, 10.0);
        let n = (self.find.shown.len() as f32).clamp(1.0, rows);
        let high = motion::spring(Id::new("find height"), 70.0 + n * HIGH);
        Rect::from_min_size(pos2(self.shell.center().x - (w * 0.92).min(600.0) / 2.0, self.shell.top() + (h * 0.1).min(90.0)), vec2((w * 0.92).min(600.0), high))
    }
    pub fn draw_find(&mut self, ui: &mut Ui, r: Rect) {
        let c = pal();
        let p = ui.painter().clone();
        shadow(&p, r, 18.0, 14.0, 50.0, rgba(0x08030bd0));
        p.rect_filled(r, 18.0, Color32::from_rgb(c.lib_a.r(), c.lib_a.g(), c.lib_a.b()));
        gradient(&p, r, 18.0, 160.0, &[(0.0, c.lib_a), (1.0, c.lib_b)]);
        border(&p, r, 18.0, 1.0, rgba(0xffb8d476));

        let top = at(r.left() + 16.0, r.top() + 8.0, r.width() - 32.0, 44.0);
        mark(&p, pos2(top.left() + 10.0, top.center().y), "search", 20.0, c.pink);
        let mut text = std::mem::take(&mut self.find.text);
        let id = Id::new(BOX);
        Text::new("Search anything").bare().max(80).font(outfit(17.0, 500)).show(ui, Rect::from_min_max(pos2(top.left() + 32.0, top.top()), pos2(top.right() - 40.0, top.bottom())), id, &mut text);
        self.find.text = text;
        key_cap(&p, pos2(top.right() - 32.0, top.center().y - 11.0), "Esc");
        p.hline(r.x_range(), r.top() + 58.0, (1.0, c.edge));
        // The box keeps the keys, wherever somebody clicks.
        if self.top() == Some(Layer::Search) && !ui.memory(|m| m.has_focus(id)) { ui.memory_mut(|m| m.request_focus(id)) }

        self.search_everything();
        let shown = self.find.shown.clone();
        let body = Rect::from_min_max(pos2(r.left() + 6.0, r.top() + 64.0), r.max - vec2(6.0, 6.0));
        if shown.is_empty() { return text_center(&p, body, "Nothing found", outfit(14.0, 500), c.dim) }
        let mut act: Option<Act> = None;
        let (at_, scroll) = (self.find.at, std::mem::take(&mut self.find.scroll));
        super::layers::Col::scroll(ui, body, Id::new("find rows"), Vec2::ZERO, 0.0, |col| {
            let row = |i: usize, top: f32| at(col.x, top + i as f32 * HIGH, col.w, HIGH);
            let start = col.y;
            if scroll { let r = row(at_, start); col.ui.scroll_to_rect(r, None) }
            let y = motion::spring(Id::new("find at"), at_ as f32 * HIGH);
            let mark_ = at(col.x + 2.0, start + y + 1.0, col.w - 4.0, HIGH - 2.0);
            blend(col.ui.painter(), mark_, 11.0, 100.0, rgba(0xff95b93a), rgba(0xff6ba620));
            border(col.ui.painter(), mark_, 11.0, 1.0, rgba(0xff97be70));
            for (i, e) in shown.iter().enumerate() {
                let r = row(i, start);
                if !r.intersects(col.ui.clip_rect()) { continue }
                let resp = col.ui.interact(r, Id::new(("find row", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                // Only a mouse that moves picks a row, or the arrow keys would fight with one that rests there.
                if resp.hovered() && col.ui.input(|i| i.pointer.delta() != Vec2::ZERO) && self.find.at != i { self.find.at = i }
                let flipped = self.find_row(col.ui, r, e);
                if resp.clicked() || flipped { let e = e.clone(); act = Some(Box::new(move |app| app.use_entry(e))) }
            }
            col.y = start + shown.len() as f32 * HIGH
        });
        if let Some(act) = act { act(self) }
    }
    fn find_row(&mut self, ui: &mut Ui, r: Rect, e: &Entry) -> bool {
        let c = pal();
        let p = ui.painter().clone();
        let mid = pos2(r.left() + 25.0, r.center().y);
        match (!e.image.is_empty()).then(|| self.pic(&e.image)).flatten() { Some(picture) => avatar(&p, Rect::from_center_size(mid, Vec2::splat(26.0)), Some(picture)), None => mark(&p, mid, e.icon, 17.0, c.pink) }
        let mut right = r.right() - 14.0;
        let mut flipped = false;
        if let Some((section, name)) = e.flips { flipped = toggle(ui, pos2(right - 17.0, r.center().y), Id::new(("find", section, name)), self.on(section, name)); right -= 44.0 }
        if !e.keys.is_empty() { let w = width(&p, e.keys, outfit(11.0, 620)) + 14.0; key_cap(&p, pos2(right - w, r.center().y - 11.0), e.keys); right -= w + 10.0 }
        if !e.note.is_empty() { right = text_right(&p, Rect::from_min_max(pos2(r.center().x, r.top()), pos2(right, r.bottom())), &e.note, outfit(12.0, 450), c.dim) - 10.0 }
        text_in(&p, Rect::from_min_max(pos2(r.left() + 48.0, r.top()), pos2(right, r.bottom())), &if e.image.is_empty() { e.label.clone() } else { own(&e.label) }, outfit(14.0, 600), c.text);
        flipped
    }
}

/// Every setting that has a row must be findable. The rows are read from the source.
#[cfg(test)]
#[test]
fn finds_every_setting() {
    let source = concat!(include_str!("settings.rs"), include_str!("control.rs"), include_str!("addons.rs"));
    let rows = regex::Regex::new(r#"toggle_row\(col, "([A-Za-z]+)", "([A-Za-z]+)", "([^"]+)""#).unwrap();
    let missing: Vec<String> = rows.captures_iter(source).filter(|row| &row[1] != "Discord" && !SETTINGS.iter().any(|known| known.2 == Some((&row[1], &row[2])) && known.0 == &row[3])).map(|row| row[3].to_owned()).collect();
    assert!(missing.is_empty(), "missing: {missing:?}");
    for (label, _, flips, _) in SETTINGS { if let Some((section, name)) = flips { assert!(crate::core::settings::known(section, name), "{label} has no setting") } }
    // And every label is one that is really shown, or opening it could not point at it.
    for (label, ..) in SETTINGS { assert!(concat!(include_str!("settings.rs"), include_str!("control.rs"), include_str!("tags.rs"), include_str!("themes.rs"), include_str!("addons.rs")).contains(&format!("\"{label}\"")), "{label} is not on a page") }
}
#[cfg(test)]
#[test]
fn the_best_match_is_on_top() {
    let e = |label: &str, also: &str| Entry::new(label, "AFK", "clock", |_| {}).also(also);
    let fit = |e: &Entry, text: &str| { let words: Vec<&str> = text.split_whitespace().collect(); e.fits(&words, text) };
    assert_eq!(fit(&e("Anti-AFK", ""), "anti-afk"), Some(0));
    assert_eq!(fit(&e("Anti-AFK", ""), "anti"), Some(1));
    assert_eq!(fit(&e("Press Anti-AFK now", ""), "afk now"), Some(2));
    assert_eq!(fit(&e("Auto Rejoin", "reconnect"), "reconnect"), Some(4));
    assert_eq!(fit(&e("Auto Rejoin", "reconnect"), "rejoin x"), None);
}
