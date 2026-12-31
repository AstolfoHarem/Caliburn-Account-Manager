//! Servers, game search, favorites, private servers, recent games and avatars.
use super::{accounts::risen, app::*, inspector::{JOB, PLACE, PRIVATE, place_in}, kit::*, layers::{Col, Dialog, Field, Layer, Sheet, Toast, label_text}, menu::{BIG, Flag, Menu, Opt}, motion, paint::*, sound};
use egui::{Color32, CursorIcon, Id, Painter, Rect, Sense, Ui, Vec2, pos2, vec2};
use regex::Regex;
use serde_json::{Value, json};
use std::{collections::HashSet, rc::Rc, sync::LazyLock};

pub const TABS: [(&str, &str); 5] = [("Servers", "globe"), ("Find games", "search"), ("Favorites", "star"), ("Recent", "clock"), ("Universe", "box")];
const SERVERS: usize = 0;
const GAMES: usize = 1;
pub const FAVORITES: usize = 2;
const UNIVERSE: usize = 4;

#[derive(Clone, Default)]
pub struct Server { id: String, kind: String, name: String, playing: i64, most: i64, ping: i64, fps: i64, region: String, job: String }
impl Server {
    fn read(v: &Value) -> Server { Server { id: text(v, "id"), kind: text(v, "type"), name: text(v, "name"), playing: int(v, "playing"), most: int(v, "maxPlayers"), ping: int(v, "ping"), fps: int(v, "fps"), region: text(v, "region"), job: text(v, "job") } }
}
#[derive(Default)]
pub struct ServerView {
    tab: usize, way: f32, place: String, main: String, /* the game the rows belong to */ listed: String, rows: Vec<Server>, sorted: Vec<usize>, stale: bool, order: usize, down: bool, busy: String, found: String, player: String, status: String,
    games: Option<Vec<Rc<Place>>>, searching: bool, term: String, next: String, universe: String, inside: Option<Vec<Rc<Place>>>, pub saved: bool, find: String, count: u64, looks: u64, walks: u64,
}
#[derive(Default)]
pub struct AvatarView { user: String, outfits: Option<Vec<(String, String, String)>>, json: String, busy: bool, looks: u64 }

fn pattern(text: &str) -> Regex { Regex::new(text).expect("fixed text") }
pub fn is_private(text: &str) -> bool { static FIND: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)privateServerLinkCode=|linkCode=|roblox\.com/(?:[a-z-]+/)?share(?:-links)?\?|^\s*VIP:")); FIND.is_match(text) }
fn is_server(text: &str) -> bool { static FIND: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)[\da-f]{8}(-[\da-f]{4}){3}-[\da-f]{12}")); is_private(text) || FIND.is_match(text) }
/// What names the server in a link. The same server can be written in more than one way.
fn code_of(text: &str) -> String {
    static LINK: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)(?:linkCode|share(?:-links)?\?(?:.*&)?code)=([\w-]+)"));
    static VIP: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)^\s*VIP:\s*(\S+)"));
    LINK.captures(text).or_else(|| VIP.captures(text)).map(|c| c[1].to_lowercase()).unwrap_or_default()
}
fn state_flag(state: &str) -> Flag { match state { "active" => ("Active".into(), "good", "It can be joined".into()), "inactive" => ("Inactive".into(), "warn", "The server or its link was turned off".into()), _ => ("Invalid".into(), "bad", "Roblox does not know this link".into()) } }

/// A line of buttons and boxes that is filled from both sides.
pub struct Bar { r: Rect, left: f32, right: f32 }
impl Bar {
    pub fn new(r: Rect) -> Bar { Bar { r, left: r.left(), right: r.right() } }
    pub fn start(&mut self, ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, b: Btn) -> bool { let w = b.width(ui); let q = at(self.left, self.r.top(), w, self.r.height()); self.left += w + 9.0; b.show(ui, q, Id::new(("bar", id))) }
    pub fn end(&mut self, ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, b: Btn) -> bool { let w = b.width(ui); self.right -= w; let q = at(self.right, self.r.top(), w, self.r.height()); self.right -= 9.0; b.show(ui, q, Id::new(("bar", id))) }
    pub fn take_end(&mut self, w: f32) -> Rect { self.right -= w; let q = at(self.right, self.r.top(), w, self.r.height()); self.right -= 9.0; q }
    pub fn take_start(&mut self, w: f32) -> Rect { let q = at(self.left, self.r.top(), w, self.r.height()); self.left += w + 9.0; q }
    pub fn room(&self) -> Rect { Rect::from_min_max(pos2(self.left, self.r.top()), pos2(self.right, self.r.bottom())) }
}
/// The dark box behind long lists.
pub fn table_back(p: &Painter, r: Rect) { p.rect_filled(r, 14.0, rgba(0x140b1785)); border(p, r, 14.0, 1.0, pal().edge) }
/// The soft light behind a picture that is not there.
pub fn picture_back(p: &Painter, r: Rect, radius: f32) { p.rect_filled(r, radius, rgb(0x170f1a)); glow(&p.with_clip_rect(r.intersect(p.clip_rect())), r.center(), r.size() * 1.35, rgb(0x463044)) }

impl App {
    fn saved_servers(&self) -> impl Iterator<Item = &Rc<Place>> { self.favorites.iter().filter(|p| !p.server.is_empty()) }
    pub fn is_favorite(&self, place: &str) -> bool { let id = place_in(place); self.favorites.iter().any(|p| p.server.is_empty() && p.place.to_string() == id) }
    pub fn saved_server(&self, text: &str) -> Option<Rc<Place>> {
        let code = code_of(text);
        if code.is_empty() { return None }
        self.saved_servers().find(|p| code_of(&p.server) == code || p.code.to_lowercase() == code).cloned()
    }
    /// The notes next to a server. short = only when something is wrong.
    pub fn flags_of(&self, p: &Place, short: bool) -> Vec<Flag> {
        if self.checking.contains(&p.id) { return vec![("Checking".into(), "wait", "Asking Roblox".into())] }
        let mut out = vec![];
        if !p.state.is_empty() && (!short || p.state != "active") { out.push(state_flag(&p.state)) } else if p.state.is_empty() && !short { out.push(("Not checked".into(), "", "Roblox gave no answer yet".into())) }
        if !p.twin.is_empty() { out.push(("Duplicate".into(), "twin", format!("Same server as {}", p.twin))) }
        out
    }
    pub fn game_of(&self, p: &Place) -> String {
        if !p.game.is_empty() { return p.game.clone() }
        self.recent.iter().chain(&self.favorites).find(|x| x.server.is_empty() && x.place == p.place).map(|x| x.name.clone()).or_else(|| p.name.strip_suffix(" (VIP)").map(str::to_owned)).unwrap_or(format!("Place {}", p.place))
    }
    fn server_opt(&self, p: &Place) -> Opt { Opt { flags: self.flags_of(p, true), place: p.place.to_string(), server: p.server.clone(), ..Opt::new(p.name.clone(), "lock").note(self.game_of(p)).image(p.icon.clone()).value(p.id.clone()) } }
    fn server_label(&self, text: &str) -> String { self.saved_server(text).map_or(text.to_owned(), |p| p.name.clone()) }

    /// Saved servers, and room for an own link. any = a Job ID can be used too.
    fn server_menu(&self, text: &str, any: bool, pick: impl Fn(&mut App, &Opt) + 'static) -> Menu {
        let here: i64 = place_in(&self.place).parse().unwrap_or(0);
        let chosen = self.saved_server(text);
        let mut known: HashSet<String> = self.saved_servers().flat_map(|p| [code_of(&p.server), p.code.to_lowercase()]).filter(|c| !c.is_empty()).collect();
        let mut options = vec![];
        let mut add = |title: &str, list: Vec<Opt>| if !list.is_empty() { options.push(Opt::title(title)); options.extend(list) };
        let (mine, other): (Vec<&Rc<Place>>, Vec<&Rc<Place>>) = self.saved_servers().partition(|p| p.place == here);
        if mine.is_empty() { add("Saved servers", other.iter().map(|p| self.server_opt(p)).collect()) } else { add("This game", mine.iter().map(|p| self.server_opt(p)).collect()); add("Other games", other.iter().map(|p| self.server_opt(p)).collect()) }
        add("Saved for accounts", self.accounts.iter().filter(|a| is_private(&a.saved_job) && { let code = code_of(&a.saved_job); !code.is_empty() && known.insert(code) }).map(|a| {
            let game = self.game_name(&a.saved_place);
            Opt { place: a.saved_place.clone(), server: a.saved_job.clone(), ..Opt::new(self.name(a), "user").note(if game.is_empty() { format!("Place {}", a.saved_place) } else { game }).image(self.faces.get(&a.id).cloned().unwrap_or_default()).value(a.saved_job.clone()) }
        }).collect());
        if !options.is_empty() { options.push(Opt::line()) }
        if is_private(text) && chosen.is_none() { let text = text.to_owned(); options.push(Opt::new("Save this server", "star").run(move |app| { let place = app.place.clone(); app.save_server(&text, &place, "") })) }
        if any && !text.is_empty() { options.push(Opt::new("Clear", "x")) }
        options.push(Opt::new("Add server", "plus").run(|app| app.save_server("", "", "")));
        options.push(Opt::new("Manage servers", "settings").run(|app| { app.servers.saved = true; app.open_servers(Some(FAVORITES)) }));
        let all: Vec<(String, String, Opt)> = self.saved_servers().map(|p| (code_of(&p.server), p.code.to_lowercase(), self.server_opt(p))).collect();
        let check = !all.is_empty();
        Menu {
            search: Some(true), custom: true, keep: true, width: 300.0, none: if any { "Nothing found" } else { "Paste a private server link" }, accepts: Some(if any { is_server } else { is_private }), text: Some(if chosen.is_some() { String::new() } else { text.to_owned() }),
            same: Some(Rc::new(move |text: &str| { let code = code_of(text); if code.is_empty() { None } else { all.iter().find(|x| x.0 == code || x.1 == code).map(|x| x.2.clone()) } })),
            opened: if check { Some(Rc::new(|app: &mut App| app.ask("favorites.check", json!({}), |_, _| {}))) } else { None },
            ..Menu::new(options, chosen.map_or(text.to_owned(), |p| p.id.clone()), pick)
        }
    }

    /// The box for a private server in the panel on the right.
    pub fn private_box(&mut self, col: &mut Col) {
        let saved = self.saved_server(&self.target);
        let r = at(col.x, col.y, col.w, 21.0);
        label_text(col.ui.painter(), r, "Private server", 13.0);
        if let Some(p) = &saved { let mut x = r.left() + width(col.ui.painter(), "Private server", outfit(13.0, 575)) + 8.0; for (text, kind, tip) in self.flags_of(p, false) { x += flag_note(col.ui, pos2(x, r.top() + 1.0), &text, kind, &tip) + 5.0 } }
        col.y += 27.0;
        let r = col.next(37.0);
        let label = self.server_label(&self.target);
        self.dd(col.ui, Rect::from_min_max(r.min, r.max - vec2(43.0, 0.0)), Id::new("privates"), "lock", if label.is_empty() { "Paste a link or pick a server" } else { &label }, BIG, |app| app.server_menu(&app.target, false, |app, o| {
            app.target = if o.server.is_empty() { o.value.clone() } else { o.server.clone() };
            app.place = if o.place.is_empty() { place_in(&o.value) } else { o.place.clone() };
            app.keep_now()
        }));
        if Ic::new("star", if saved.is_some() { "Rename" } else { "Save server" }).boxed().on(saved.is_some()).fill(saved.is_some()).show(col.ui, at(r.right() - 37.0, r.top(), 37.0, 37.0), Id::new("save private")) {
            match saved { Some(p) => self.rename_server(p), None => { let (link, place) = (self.target.clone(), self.place.clone()); self.save_server(&link, &place, "") } }
        }
    }
    /// The same dropdown in account control, where a Job ID works too.
    pub fn relaunch_box(&mut self, ui: &mut Ui, r: Rect) {
        let label = self.server_label(self.setting("AccountControl", "RelaunchJobId"));
        self.dd(ui, r, Id::new("relaunch server"), "lock", if label.is_empty() { "Optional" } else { &label }, super::menu::ROW, |app| app.server_menu(app.setting("AccountControl", "RelaunchJobId"), true, |app, o| {
            app.put("AccountControl", "RelaunchJobId", if o.server.is_empty() { &o.value } else { &o.server });
            let place = if o.place.is_empty() { place_in(&o.value) } else { o.place.clone() };
            if !place.is_empty() { app.put("AccountControl", "RelaunchPlaceId", place) }
        }))
    }

    // Saving and naming

    pub fn save_server(&mut self, link: &str, place: &str, name: &str) {
        let listed = link.to_lowercase().starts_with("vip:");
        if !link.is_empty() && !is_private(link) { return self.bad("This is not a private server link") }
        let known = place_in(link);
        let game = self.game_name(if known.is_empty() { place } else { &known });
        let mut d = Dialog::new("Save server", "Private servers").field(Field::new("Name", "name", name).free().max(80).hint(if game.is_empty() { "Name of the game".into() } else { game }));
        if !listed { d = d.field(Field::new("Link", "job", link).max(1000).hint("Private server link")) }
        let (link, place) = (link.to_owned(), place.to_owned());
        self.modal(d.submit("Save", move |app, form| {
            let job = if listed { link.clone() } else { form.get("job").trim().to_owned() };
            if !is_private(&job) { return app.form_error("This is not a private server link") }
            if let Some(twin) = app.saved_server(&job) { return app.form_error(format!("Already saved as {}", twin.name)) }
            let known = place_in(&job);
            app.form_call("favorites.add", json!({"place": if listed || known.is_empty() { &place } else { &known }, "job": job, "name": form.get("name")}), |app, p| { sound::play("sparkle", 1.2); app.toast(Toast::new("ok", text(&p, "name")).title("Server saved")) })
        }))
    }
    pub fn rename_server(&mut self, p: Rc<Place>) {
        let server = !p.server.is_empty();
        let d = Dialog::new(if server { "Rename server" } else { "Rename favorite" }, if server { self.game_of(&p) } else { "Games".into() }).field(Field::new("Name", "name", p.name.clone()).max(80));
        self.modal(d.submit("Rename", move |app, form| app.form_call("favorites.rename", json!({"id": p.id, "name": form.get("name")}), |app, _| app.ok("Renamed"))))
    }
    /// Without `again` only servers that were not checked for a while are asked about.
    fn check_servers(&mut self, ids: Option<Vec<String>>, again: bool) {
        self.call("favorites.check", json!({"ids": ids, "again": again}), move |app, v| {
            if !again { return }
            let bad = app.saved_servers().filter(|p| ids.as_ref().is_none_or(|i| i.contains(&p.id)) && !p.state.is_empty() && p.state != "active").count();
            let (looked, failed) = (int(&v, "looked"), int(&v, "failed") as usize);
            if failed > 0 { app.toast(Toast::new("warn", text(&v, "problem")).title(format!("{} not checked", plural(failed, "server")))) }
            else if looked > 0 { app.toast(Toast::new(if bad > 0 { "warn" } else { "ok" }, if bad > 0 { format!("{} can't be joined", plural(bad, "server")) } else if looked == 1 { "The server is active".into() } else { "All servers are active".into() })) }
        })
    }
    fn remove_twins(&mut self) {
        let twins: Vec<Rc<Place>> = self.saved_servers().filter(|p| !p.twin.is_empty()).cloned().collect();
        let shown = twins.clone();
        let d = Dialog::new("Remove duplicates", "Private servers").danger().part(move |_, col, _| { let c = pal(); for p in &shown { let r = col.next(27.0); col.y -= 8.0; super::dialogs::list_item(col.ui, Rect::from_min_max(r.min, pos2(r.right() - 160.0, r.bottom())), "lock", &p.name, ""); text_right(col.ui.painter(), r, &format!("Same as {}", p.twin), outfit(12.0, 450), c.dim); } col.y += 8.0 });
        self.confirm(d, "Remove", move |app| {
            let left = Rc::new(std::cell::Cell::new(twins.len()));
            let count = twins.len();
            for p in &twins { let left = left.clone(); app.call("favorites.remove", json!({"id": p.id}), move |app, _| { left.set(left.get() - 1); if left.get() == 0 { app.ok(format!("{} removed", plural(count, "duplicate"))) } }) }
        })
    }

    // The popup

    pub fn open_servers(&mut self, tab: Option<usize>) {
        let tab = tab.unwrap_or(SERVERS);
        self.servers.tab = tab;
        let here = place_in(&self.place);
        if self.servers.place.is_empty() || !here.is_empty() && here != self.servers.main { self.servers.place = here.clone(); self.servers.main = here }
        self.open_layer(Layer::Sheet(Sheet::Servers));
        self.enter_tab()
    }
    fn enter_tab(&mut self) {
        // A list that is still loading waits until it is shown again.
        crate::core::servers::hold(self.servers.tab != SERVERS);
        match self.servers.tab {
            SERVERS if !self.servers.place.is_empty() && (self.servers.rows.is_empty() || self.servers.listed != self.servers.place.trim()) => self.load_servers(),
            GAMES if self.servers.games.is_none() => self.find_games(false),
            FAVORITES if self.servers.saved => self.check_servers(None, false),
            _ => {}
        }
    }
    pub fn close_servers(&mut self) { self.close_layer(Layer::Sheet(Sheet::Servers)) }
    /// Whichever way it closes, nothing goes on loading for it.
    pub fn leave_servers(&mut self) { if !self.servers.busy.is_empty() { self.tell("servers.stop", json!({})) } }
    /// The box that Ctrl F goes to.
    pub fn server_search(&self) -> &'static str { match self.servers.tab { SERVERS => "server player", GAMES => "game term", FAVORITES if self.servers.saved => "saved find", _ => "" } }

    pub fn draw_servers(&mut self, ui: &mut Ui, r: Rect) {
        let name = self.game_name(&self.servers.place);
        let name = if !name.is_empty() { name } else if self.servers.place.is_empty() { "No game".into() } else { format!("Place {}", self.servers.place) };
        let room = self.sheet_frame(ui, r, "Servers & games", |_, ui, line| {
            mark(ui.painter(), pos2(line.left() + 9.0, line.center().y), "game", 18.0, rgb(0xffffff));
            text_in(ui.painter(), Rect::from_min_max(pos2(line.left() + 27.0, line.top()), line.max), &name, outfit(13.0, 500), rgb(0xffffff)) - line.left()
        });
        let tabs = at(room.left() + 22.0, room.top() + 14.0, room.width() - 44.0, 44.0);
        if let Some(i) = seg(ui, tabs, Id::new("server tabs"), &TABS, self.servers.tab, Tabs::Wide) { self.servers.way = if i > self.servers.tab { 1.0 } else { -1.0 }; self.servers.tab = i; motion::start(Id::new("server swap")); motion::start(Id::new("cards in")); self.enter_tab() }
        let pane = Rect::from_min_max(pos2(room.left(), tabs.bottom()), room.max - vec2(0.0, 1.0));
        let way = self.servers.way;
        App::swapped(ui, Id::new("server swap"), way, pane, |ui| match self.servers.tab {
            SERVERS => self.servers_tab(ui, pane),
            tab => { Col::scroll(ui, pane, Id::new(("servers", tab, self.servers.saved)), vec2(22.0, 14.0), 12.0, |col| match tab { GAMES => self.games_tab(col), FAVORITES => self.favorites_tab(col), UNIVERSE => self.universe_tab(col), _ => self.recent_tab(col) }); }
        })
    }

    // Servers

    fn servers_tab(&mut self, ui: &mut Ui, r: Rect) {
        let c = pal();
        let r = Rect::from_min_max(r.min + vec2(22.0, 14.0), r.max - vec2(22.0, 20.0));
        let mut bar = Bar::new(at(r.left(), r.top(), r.width(), 38.0));
        if bar.end(ui, "regions", Btn::new("Regions", "pin")) { self.load_regions(None) }
        let mut find = bar.end(ui, "find", Btn::new("Find", "user"));
        let q = bar.take_end((r.width() * 0.25).min(245.0));
        let mut player = std::mem::take(&mut self.servers.player);
        find |= Text::new("Find a player").icon("search").radius(10.0).show(ui, q, Id::new("server player"), &mut player).enter;
        self.servers.player = player;
        let mut load = false;
        if self.servers.busy.is_empty() { load = bar.end(ui, "load", Btn::new("Load", "refresh").pink()) } else if bar.end(ui, "stop", Btn::new("Stop", "stop").white()) { self.tell("servers.stop", json!({})) }
        let mut place = std::mem::take(&mut self.servers.place);
        let typed = Text::new("Place ID or game link").radius(10.0).show(ui, bar.room(), Id::new("server place"), &mut place);
        if typed.changed { let id = place_in(&place); if !id.is_empty() && !place.trim().chars().all(|c| c.is_ascii_digit()) { place = id } self.servers.main = place.trim().to_owned() }
        self.servers.place = place;
        if load || typed.enter { self.load_servers() }
        if find { self.find_player() }

        let mut bar = Bar::new(at(r.left(), r.top() + 50.0, r.width(), 34.0));
        if Ic::new("sort", "Turn the order around").mute().show(ui, bar.take_end(30.0).shrink2(vec2(0.0, 2.0)), Id::new("server down")) { self.servers.down = !self.servers.down; self.servers.stale = true; sound::play("switch", 1.0) }
        let items = [("Players", ""), ("Ping", ""), ("Region", "")];
        let w = seg_width(ui, &items);
        if let Some(i) = seg(ui, bar.take_end(w), Id::new("server order"), &items, self.servers.order, Tabs::Small) { self.servers.order = i; self.servers.stale = true }
        text_in(ui.painter(), bar.room(), &self.servers.status, outfit(12.5, 450), c.dim);

        // The table
        let table = Rect::from_min_max(pos2(r.left(), r.top() + 96.0), r.max);
        let p = ui.painter().clone();
        table_back(&p, table);
        let narrow = self.ctx.content_rect().width() <= 985.0;
        let cols = |r: Rect| { let r = r.shrink2(vec2(12.0, 0.0)); let (a, b, f) = if narrow { (112.0, 56.0, 0.0) } else { (150.0, 66.0, 60.0) }; let x1 = r.left() + a + 12.0; let x2 = x1 + b + 12.0; let x3 = if f > 0.0 { x2 + f + 12.0 } else { x2 }; let x5 = r.right() - 158.0; let x4 = x5 - 12.0 - 74.0; (r.left(), a, x1, x2, x3, x4 - 12.0 - x3, x4, x5, r.right()) };
        let head = at(table.left() + 1.0, table.top() + 1.0, table.width() - 2.0, 32.0);
        p.with_clip_rect(head.intersect(p.clip_rect())).rect_filled(Rect::from_min_max(head.min, head.max + vec2(0.0, 20.0)), 13.0, rgb(0x241826));
        p.hline(head.x_range(), head.bottom() - 0.5, (1.0, rgba(0xffb4d01c)));
        let (x0, _, x1, x2, x3, _, x4, _, _) = cols(head);
        for (x, text) in [(x0, "Players"), (x1, "Ping"), (x2, if narrow { "" } else { "FPS" }), (x3, "Region"), (x4, "Type")] { text_in(&p, at(x, head.top(), 100.0, 32.0), text, outfit(12.0, 560), c.dim); }
        let view = Rect::from_min_max(pos2(table.left() + 1.0, head.bottom()), table.max - vec2(1.0, 1.0));
        self.sort_servers();
        if self.servers.rows.is_empty() { return blank(ui, view, "globe", if !self.servers.busy.is_empty() { "Loading…" } else if self.servers.place.is_empty() { "Enter a Place ID" } else { "No servers loaded" }) }
        let mut act = None;
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(view).id_salt("server rows"));
        child.set_clip_rect(view.intersect(ui.clip_rect()));
        egui::ScrollArea::vertical().id_salt("server rows").auto_shrink([false, false]).max_height(view.height()).show_rows(&mut child, 46.0, self.servers.sorted.len(), |ui, range| {
            for i in range {
                let s = self.servers.rows[self.servers.sorted[i]].clone();
                let (r, _) = ui.allocate_exact_size(vec2(view.width(), 46.0), Sense::hover());
                let r = r.translate(vec2(0.0, 0.0));
                let p = ui.painter().clone();
                if s.id == self.servers.found { p.rect_filled(r, 0.0, rgba(0xff95b92e)); p.rect_filled(at(r.left(), r.top(), 3.0, r.height()), 0.0, c.pink); } else if ui.rect_contains_pointer(r) { gradient(&p, r, 0.0, 105.0, &[(0.0, rgba(0x612f4766)), (1.0, rgba(0x33192c80))]) }
                p.hline(r.x_range(), r.bottom() - 0.5, (1.0, rgba(0xffb4d01c)));
                let (x0, w0, x1, x2, x3, w3, x4, _, end) = cols(r);
                let font = outfit(13.5, 500);
                text_in(&p, at(x0, r.top() + 8.0, w0, 18.0), &format!("{} / {}", s.playing, if s.most > 0 { s.most.to_string() } else { "?".into() }), font.clone(), c.text);
                meter(&p, at(x0, r.top() + 30.0, w0, 5.0), if s.most > 0 { s.playing as f32 / s.most as f32 } else { 0.0 });
                text_in(&p, at(x1, r.top(), 66.0, 46.0), &if s.ping > 0 { format!("{} ms", s.ping) } else { "—".into() }, font.clone(), c.text);
                if !narrow { text_in(&p, at(x2, r.top(), 60.0, 46.0), &if s.fps > 0 { s.fps.to_string() } else { "—".into() }, font.clone(), c.text); }
                text_in(&p, at(x3, r.top(), w3, 46.0), &if s.region == "Loading" { "Loading…".into() } else if !s.region.is_empty() { s.region.clone() } else if !s.name.is_empty() { own(&s.name) } else { "—".to_owned() }, font, c.text);
                badge(&p, pos2(x4, r.center().y - 10.0), &s.kind, "", 74.0);
                let id = Id::new(("server", &s.id));
                let b = Btn::new("Join", "play").pink().small();
                let w = b.width(ui);
                let mut x = end - w;
                if b.show(ui, at(x, r.center().y - 16.0, w, 32.0), id.with("join")) { act = Some((s.clone(), 0)) }
                x -= 34.0;
                if s.kind == "Public" { if Ic::new("pin", "Load region").show(ui, at(x, r.center().y - 15.0, 30.0, 30.0), id.with("region")) { act = Some((s.clone(), 1)) } } else {
                    let on = self.saved_server(&s.job).is_some();
                    if Ic::new("star", if on { "Rename" } else { "Save server" }).on(on).fill(on).show(ui, at(x, r.center().y - 15.0, 30.0, 30.0), id.with("save")) { act = Some((s.clone(), 2)) }
                }
                x -= 34.0;
                if Ic::new("copy", "Copy Job ID").show(ui, at(x, r.center().y - 15.0, 30.0, 30.0), id.with("copy")) { act = Some((s.clone(), 3)) }
            }
        });
        match act {
            Some((s, 0)) => { let (place, all) = (self.servers.listed.clone(), self.targets()); self.join_place(&place, &s.job, all) }
            Some((s, 1)) => self.load_regions(Some(vec![s.id])),
            Some((s, 2)) => match self.saved_server(&s.job) { Some(p) => self.rename_server(p), None => { let place = self.servers.listed.clone(); self.save_server(&s.job, &place, &s.name) } },
            Some((s, _)) => self.call_ok("copy", json!({"text": s.job}), "Job ID copied"),
            None => {}
        }
    }
    fn sort_servers(&mut self) {
        let s = &mut self.servers;
        if !std::mem::take(&mut s.stale) && s.sorted.len() == s.rows.len() { return }
        let mut order: Vec<usize> = (0..s.rows.len()).collect();
        let (rows, down) = (&s.rows, s.down);
        order.sort_by(|a, b| {
            let (a, b) = (&rows[*a], &rows[*b]);
            let ping = |s: &Server| if s.ping > 0 { s.ping } else { 9999 };
            let o = match s.order { 0 => a.playing.cmp(&b.playing), 1 => ping(a).cmp(&ping(b)), _ => (a.region.is_empty(), &a.region).cmp(&(b.region.is_empty(), &b.region)) };
            if down { o.reverse() } else { o }
        });
        order.sort_by_key(|i| (rows[*i].id != s.found, rows[*i].kind != "Private"));
        s.sorted = order
    }
    fn count_servers(&mut self) { let s = &mut self.servers; s.status = if s.rows.is_empty() { String::new() } else { format!("{}, {}", plural(s.rows.len(), "server"), plural(s.rows.iter().map(|x| x.playing).sum::<i64>() as usize, "player")) } }
    fn server_work(&mut self, op: &str, args: Value, done: impl FnOnce(&mut App, Value) + 'static) {
        if !self.servers.busy.is_empty() { self.tell("servers.stop", json!({})) }
        self.servers.count += 1;
        let name = format!("{op} {}", self.servers.count);
        self.servers.busy = name.clone();
        self.ask(op, args, move |app, v| {
            if app.servers.busy == name { app.servers.busy.clear(); app.count_servers() }
            match v { Ok(v) => done(app, v), Err(e) => app.bad(&e) }
        })
    }
    fn load_servers(&mut self) {
        crate::core::servers::hold(false);
        if self.servers.place.trim().is_empty() { self.ctx.memory_mut(|m| m.request_focus(Id::new("server place"))); return self.bad("Enter a Place ID") }
        self.servers.rows.clear();
        self.servers.found.clear();
        self.servers.stale = true;
        self.servers.status.clear();
        self.servers.listed = self.servers.place.trim().to_owned();
        let args = json!({"place": self.servers.listed, "id": self.active});
        self.server_work("servers.list", args, |_, _| {})
    }
    fn find_player(&mut self) {
        let user = self.servers.player.trim().to_owned();
        if user.is_empty() { self.ctx.memory_mut(|m| m.request_focus(Id::new("server player"))); return self.bad("Enter a username") }
        let place = self.servers.place.trim().to_owned();
        self.server_work("servers.find", json!({"place": place, "user": user}), move |app, v| {
            if !v.is_object() { return app.toast(Toast::new("info", format!("{user} is not in a public server of this game"))) }
            let s = Server::read(&v);
            if app.servers.listed != place { app.servers.rows.clear(); app.servers.listed = place }
            app.servers.found = s.id.clone();
            app.servers.rows.retain(|x| x.id != s.id);
            app.servers.rows.insert(0, s);
            app.servers.stale = true;
            app.count_servers();
            app.ok(format!("{user} was found"))
        })
    }
    pub fn servers_news(&mut self, v: Value) {
        let place = text(&v, "place");
        if v["add"].is_array() && place == self.servers.listed {
            let known: HashSet<String> = self.servers.rows.iter().map(|s| s.id.clone()).collect();
            self.servers.rows.extend(list(&v["add"]).iter().map(Server::read).filter(|s| !known.contains(&s.id)));
            self.servers.stale = true;
            self.servers.status = format!("Loading… {}", plural(self.servers.rows.len(), "server"))
        }
        for s in list(&v["update"]) { let new = Server::read(s); if let Some(old) = self.servers.rows.iter_mut().find(|x| x.id == new.id) { *old = new; if self.servers.order == 2 { self.servers.stale = true } } }
        if flag(&v, "waiting") { self.servers.status = "Roblox asks to wait a moment…".into() }
        let searched = int(&v, "searched");
        if searched > 0 { self.servers.status = format!("Searched {}", plural(searched as usize, "server")) }
    }
    fn load_regions(&mut self, ids: Option<Vec<String>>) {
        let ids = ids.unwrap_or_else(|| self.servers.sorted.iter().map(|i| &self.servers.rows[*i]).filter(|s| s.kind == "Public" && (s.region.is_empty() || s.region == "Failed")).take(16).map(|s| s.id.clone()).collect());
        if ids.is_empty() { return self.bad(if self.servers.rows.is_empty() { "Load the servers first" } else { "All regions are loaded" }) }
        let main = self.servers.main.clone();
        self.tell("servers.regions", json!({"ids": ids, "main": main}))
    }
    fn join_place(&mut self, place: &str, job: &str, accounts: Vec<Rc<Account>>) {
        self.place = place.to_owned();
        self.join_by = if job.is_empty() { PLACE } else if is_private(job) { PRIVATE } else { JOB };
        self.target = job.to_owned();
        self.put("General", "SavedPlaceId", place);
        self.put("General", "SavedJobId", job);
        self.join(Some(accounts))
    }

    // Games

    fn view_list(&self) -> bool { self.setting("Interface", "ServerView") == "list" }
    fn view_switch(&mut self, ui: &mut Ui, bar: &mut Bar) {
        let q = bar.take_end(seg_width(ui, &[("", "grid"), ("", "list")]));
        let q = Rect::from_center_size(q.center(), vec2(q.width(), 34.0));
        if let Some(i) = seg(ui, q, Id::new("game view"), &[("", "grid"), ("", "list")], self.view_list() as usize, Tabs::Small) { self.put("Interface", "ServerView", ["grid", "list"][i]); motion::start(Id::new("cards in")) }
    }
    /// Cards for games. `corner`: 0 = star, 1 = menu, 2 = remove.
    fn cards(&mut self, col: &mut Col, games: &[Rc<Place>], empty: &str, corner: u8) {
        if games.is_empty() { let r = col.next(150.0); return blank(col.ui, r, "game", empty) }
        let c = pal();
        let as_list = self.view_list();
        let n = if as_list { 1 } else { ((col.w + 12.0) / 170.0).floor().max(1.0) as usize };
        let gap = if as_list { 6.0 } else { 12.0 };
        let w = (col.w - gap * (n as f32 - 1.0)) / n as f32;
        let h = if as_list { 48.0 } else { w + 53.0 + 39.0 };
        let top = col.y;
        for (i, p) in games.iter().enumerate() {
            let r = at(col.x + (i % n) as f32 * (w + gap), top + (i / n) as f32 * (h + gap), w, h);
            if !r.expand(20.0).intersects(col.ui.clip_rect()) { continue }
            let t = motion::part(Id::new("cards in"), 0.75);
            let t = ((t * 0.75 - i.min(14) as f32 * 0.025) / 0.4).clamp(0.0, 1.0);
            let id = Id::new(("game", p.key(), i));
            let over = col.ui.rect_contains_pointer(r);
            let s = motion::spring(id.with("size"), if over { if as_list { 1.005 } else { 1.03 } } else { 1.0 });
            let was = motion::on(id.with("was"), over);
            let mut act = 0;
            risen(col.ui, r, t, false, |ui| moved(ui, r.center(), s, Vec2::ZERO, |ui| {
                let painter = ui.painter().clone();
                let radius = if as_list { 12.0 } else { 15.0 };
                blend(&painter, r, radius, 115.0, c.tile_a, c.tile_b);
                let pic = if as_list { at(r.left() + 1.0, r.top() + 1.0, 46.0, 46.0) } else { at(r.left() + 1.0, r.top() + 1.0, w - 2.0, w - 2.0) };
                // Only the upper corners are round
                let q = painter.with_clip_rect(pic.intersect(painter.clip_rect()));
                let tall = if as_list { Rect::from_min_max(pic.min, pic.max + vec2(20.0, 0.0)) } else { Rect::from_min_max(pic.min, pic.max + vec2(0.0, 20.0)) };
                q.rect_filled(tall, radius - 1.0, rgb(0x170f1a));
                match self.pic(&p.icon) { Some((t, _)) => { let g = 1.0 + 0.06 * was; picture_mask(&q, tall, radius - 1.0, t, Rect::from_center_size(pic.center(), pic.size() * g), 0.0, &[(0.0, Color32::WHITE), (1.0, Color32::WHITE)]) } None => { glow(&q, pic.center(), pic.size() * 1.35, rgb(0x463044)); mark(&painter, pic.center(), "game", if as_list { 22.0 } else { 34.0 }, rgba(0xff95b97a)) } }
                border(&painter, r, radius, 1.0, mix(c.edge, rgba(0xff97be9e), was));
                let small: Vec<String> = if let (Some(n), true, true) = (p.playing, p.server.is_empty(), self.servers.tab == GAMES) { [Some(format!("{} playing", compact(n))), p.likes.map(|l| format!("{l}% like it"))].into_iter().flatten().collect() } else if p.server.is_empty() { vec![p.place.to_string()] } else { vec!["Private server".into()] };
                let right = if as_list { r.right() - 230.0 } else { r.right() - 11.0 };
                let (x, y) = if as_list { (pic.right() + 12.0, r.center().y - 19.0) } else { (r.left() + 11.0, pic.bottom() + 8.0) };
                text_in(&painter, Rect::from_min_max(pos2(x, y), pos2(right, y + 19.0)), &own(&p.name), outfit(13.5, 650), c.text);
                if width(&painter, &p.name, outfit(13.5, 650)) > right - x { tooltip(ui, at(x, y, right - x, 19.0), &p.name) }
                let mut sx = x;
                for s in &small { sx = text_in(&painter, Rect::from_min_max(pos2(sx, y + 21.0), pos2(right, y + 37.0)), s, outfit(12.0, 450), c.dim) + 9.0 }
                // Buttons
                let end = if as_list { r.right() - 48.0 } else { r.right() - 9.0 };
                let by = if as_list { r.center().y - 15.0 } else { r.bottom() - 39.0 };
                let from = if as_list { end - 130.0 } else { r.left() + 9.0 };
                if Btn::new("Pick", "play").pink().small().size(12.5).show(ui, Rect::from_min_max(pos2(from, by), pos2(end - 35.0, by + 30.0)), id.with("pick")) { act = 1 }
                if Ic::new("globe", "Servers").boxed().show(ui, at(end - 30.0, by, 30.0, 30.0), id.with("servers")) { act = 2 }
                let q = if as_list { at(r.right() - 39.0, r.center().y - 15.0, 30.0, 30.0) } else { at(r.right() - 37.0, r.top() + 7.0, 30.0, 30.0) };
                painter.rect_filled(q, 9.0, rgba(0x140b17d9));
                border(&painter, q, 9.0, 1.0, rgba(0xffceea36));
                let starred = corner == 0 && self.favorites.iter().any(|f| f.place == p.place && f.server.is_empty());
                let b = match corner { 0 => Ic::new("star", if starred { "Remove favorite" } else { "Favorite" }).color(if starred { c.pink } else { c.dim }).fill(starred), 1 => Ic::new("dots", "More"), _ => Ic::new("x", "Remove") };
                if b.show(ui, q, id.with("corner")) { act = 3 + corner }
            }));
            match act { 1 => self.pick_game(p.clone()), 2 => self.show_servers(p), 3 => self.star_game(p), 4 => self.favorite_menu(p.clone()), 5 => self.tell("places.forget", json!({"place": p.place})), _ => {} }
        }
        col.y = top + games.len().div_ceil(n) as f32 * (h + gap) - gap + col.gap
    }
    pub fn pick_game(&mut self, p: Rc<Place>) {
        self.place = p.place.to_string();
        self.join_by = if p.server.is_empty() { PLACE } else { PRIVATE };
        self.target = p.server.clone();
        self.put("General", "SavedPlaceId", p.place);
        self.put("General", "SavedJobId", &p.server);
        self.tab = 0;
        self.close_servers();
        self.toast(Toast::new("ok", own(&p.name)).title("Game picked"))
    }
    fn show_servers(&mut self, p: &Place) {
        let id = p.place.to_string();
        if self.servers.tab != UNIVERSE { self.servers.main = id.clone() } else if self.servers.main.is_empty() { self.servers.main = self.servers.place.clone() }
        self.servers.place = id;
        self.servers.rows.clear();
        self.servers.tab = SERVERS;
        self.servers.way = -1.0;
        motion::start(Id::new("server swap"));
        self.load_servers()
    }
    fn star_game(&mut self, p: &Place) {
        match self.favorites.iter().find(|f| f.place == p.place && f.server.is_empty()) { Some(old) => self.tell("favorites.remove", json!({"id": old.id})), None => self.tell("favorites.add", json!({"place": p.place.to_string()})) }
    }
    fn favorite_menu(&mut self, p: Rc<Place>) {
        let with = |act: fn(&mut App, Rc<Place>)| { let p = p.clone(); move |app: &mut App| act(app, p.clone()) };
        let mut o = vec![Opt::new("Join now", "play").run(with(|app, p| app.join_saved(p))), Opt::new("Rename", "edit").run(with(|app, p| app.rename_server(p)))];
        if !p.server.is_empty() { o.extend([Opt::new("Check again", "refresh").run(with(|app, p| app.check_servers(Some(vec![p.id.clone()]), true))), Opt::new("Copy link", "link").run(with(|app, p| app.call_ok("copy", json!({"text": p.server}), "Link copied")))]) }
        o.extend([
            Opt::new("Copy Place ID", "copy").run(with(|app, p| app.call_ok("copy", json!({"text": p.place.to_string()}), "Copied"))), Opt::new("Open its page", "link").run(with(|app, p| app.tell("link.roblox", json!({"id": p.place.to_string(), "kind": "game"})))), Opt::line(),
            Opt::new("Remove", "trash").danger().run(with(|app, p| app.confirm(Dialog::new(if p.server.is_empty() { "Remove favorite" } else { "Remove server" }, "Caliburn").text(p.name.clone()).danger(), "Remove", move |app| app.tell("favorites.remove", json!({"id": p.id}))))),
        ]);
        self.point_menu(o)
    }
    fn join_saved(&mut self, p: Rc<Place>) { self.close_servers(); let all = self.targets(); self.join_place(&p.place.to_string(), &p.server, all) }

    fn games_tab(&mut self, col: &mut Col) {
        let mut bar = Bar::new(col.next(38.0));
        self.view_switch(col.ui, &mut bar);
        let mut go = bar.end(col.ui, "search", Btn::new("Search", "search").pink());
        let mut term = std::mem::take(&mut self.servers.term);
        go |= Text::new("Search Roblox games").icon("search").radius(10.0).show(col.ui, bar.room(), Id::new("game term"), &mut term).enter;
        self.servers.term = term;
        if go { self.find_games(false) }
        let Some(games) = self.servers.games.clone().filter(|g| !self.servers.searching || !g.is_empty()) else { let r = col.next(150.0); return text_mid(col.ui.painter(), r, "Loading…", outfit(14.0, 500), pal().dim) };
        self.cards(col, &games, "No games found", 0);
        if !self.servers.next.is_empty() {
            let r = col.next(38.0);
            let b = Btn::new("More games", "down").busy(self.servers.searching);
            let w = b.width(col.ui);
            if b.show(col.ui, Rect::from_center_size(r.center(), vec2(w, 38.0)), Id::new("more games")) { self.find_games(true) }
        }
    }
    fn find_games(&mut self, more: bool) {
        self.servers.term = self.servers.term.trim().to_owned();
        self.servers.searching = true;
        if !more { self.servers.games = Some(vec![]); self.servers.next.clear() }
        // An older search that answers late is not wanted any more.
        self.servers.looks += 1;
        let look = self.servers.looks;
        let args = json!({"term": self.servers.term, "page": if more { self.servers.next.as_str() } else { "" }});
        self.ask("places.search", args, move |app, v| {
            if app.servers.looks != look { return }
            app.servers.searching = false;
            let v = match v { Ok(v) => v, Err(e) => return app.bad(&e) };
            let mut games = if more { app.servers.games.take().unwrap_or_default() } else { motion::start(Id::new("cards in")); vec![] };
            for p in list(&v["games"]).iter().map(Place::read) { if !games.iter().any(|g| g.place == p.place) { games.push(p) } }
            app.servers.games = Some(games);
            app.servers.next = text(&v, "next")
        })
    }

    fn favorites_tab(&mut self, col: &mut Col) {
        let games: Vec<Rc<Place>> = self.favorites.iter().filter(|p| p.server.is_empty()).cloned().collect();
        let saved: Vec<Rc<Place>> = self.saved_servers().cloned().collect();
        let mut bar = Bar::new(col.next(38.0));
        let count = |name: &str, n: usize| if n > 0 { format!("{name} · {n}") } else { name.to_owned() };
        let (a, b) = (count("Games", games.len()), count("Private servers", saved.len()));
        let items = [(a.as_str(), "game"), (b.as_str(), "lock")];
        let w = seg_width(col.ui, &items);
        let q = bar.take_start(w);
        if let Some(i) = seg(col.ui, Rect::from_center_size(q.center(), vec2(w, 36.0)), Id::new("favorite tabs"), &items, self.servers.saved as usize, Tabs::Small) { self.servers.saved = i == 1; self.servers.way = if i == 1 { 1.0 } else { -1.0 }; motion::start(Id::new("server swap")); motion::start(Id::new("cards in")); if i == 1 { self.check_servers(None, false) } }
        if !self.servers.saved {
            self.view_switch(col.ui, &mut bar);
            if bar.end(col.ui, "add game", Btn::new("Add game", "plus").pink()) { self.add_favorite() }
            return self.cards(col, &games, "No favorites yet", 1)
        }
        if bar.end(col.ui, "add server", Btn::new("Add server", "plus").pink()) { self.save_server("", "", "") }
        if !saved.is_empty() && bar.end(col.ui, "check servers", Btn::new("Check all", "refresh")) { self.check_servers(None, true) }
        if saved.iter().any(|p| !p.twin.is_empty()) && bar.end(col.ui, "twins", Btn::new("Remove duplicates", "trash")) { self.remove_twins() }
        if saved.is_empty() { let r = col.next(150.0); return blank(col.ui, r, "lock", "No private servers saved") }
        let r = col.next(38.0);
        let mut find = std::mem::take(&mut self.servers.find);
        Text::new("Search servers").icon("search").radius(10.0).show(col.ui, r, Id::new("saved find"), &mut find);
        self.servers.find = find;
        self.saved_list(col, &saved)
    }
    fn add_favorite(&mut self) {
        let d = Dialog::new("Add game", "Favorites").field(Field::new("Place ID or game link", "place", place_in(&self.place)).max(1000));
        self.modal(d.submit("Add", |app, form| { let place = form.get("place"); app.form_call("favorites.add", if is_private(place) { json!({"place": place, "job": place}) } else { json!({"place": place}) }, |app, p| app.ok(format!("{} was added", text(&p, "name")))) }))
    }
    /// One block for each game, with its servers below.
    fn saved_list(&mut self, col: &mut Col, saved: &[Rc<Place>]) {
        let c = pal();
        let wanted = self.servers.find.trim().to_lowercase();
        let mut games: Vec<(i64, Vec<Rc<Place>>)> = vec![];
        for p in saved { if format!("{} {}", p.name, self.game_of(p)).to_lowercase().contains(&wanted) { match games.iter_mut().find(|g| g.0 == p.place) { Some(g) => g.1.push(p.clone()), None => games.push((p.place, vec![p.clone()])) } } }
        if games.is_empty() { let r = col.next(120.0); return text_mid(col.ui.painter(), r, "No servers found", outfit(14.0, 500), c.dim) }
        for (n, (place, rows)) in games.iter().enumerate() {
            let r = col.next(54.0 + rows.len() as f32 * 62.0);
            let t = ((motion::part(Id::new("cards in"), 0.75) * 0.75 - n.min(9) as f32 * 0.035) / 0.4).clamp(0.0, 1.0);
            let mut act: Option<(Rc<Place>, u8)> = None;
            risen(col.ui, r, t, false, |ui| {
                let p = ui.painter().clone();
                blend(&p, r, 15.0, 115.0, c.tile_a, c.tile_b);
                let head = at(r.left(), r.top(), r.width(), 53.0);
                p.with_clip_rect(head.intersect(p.clip_rect())).rect_filled(Rect::from_min_max(head.min, head.max + vec2(0.0, 20.0)), 15.0, rgba(0xff95b912));
                p.hline(head.x_range(), head.bottom() - 0.5, (1.0, c.edge));
                let pic = at(r.left() + 14.0, head.center().y - 17.0, 34.0, 34.0);
                picture_back(&p, pic, 9.0);
                let icon = rows.iter().find(|p| !p.icon.is_empty()).map(|p| p.icon.clone()).unwrap_or_default();
                match self.pic(&icon) { Some((t, size)) => cover(&p, pic, 9.0, t, size, Color32::WHITE), None => mark(&p, pic.center(), "game", 18.0, rgba(0xff95b97a)) }
                text_in(&p, Rect::from_min_max(pos2(pic.right() + 11.0, head.top()), head.max - vec2(110.0, 0.0)), &own(&self.game_of(&rows[0])), outfit(14.5, 700), c.text);
                text_right(&p, head.shrink2(vec2(14.0, 0.0)), &plural(rows.len(), "server"), outfit(12.0, 450), c.dim);
                for (i, s) in rows.iter().enumerate() {
                    let q = at(r.left(), head.bottom() + i as f32 * 62.0, r.width(), 62.0);
                    if !q.intersects(ui.clip_rect()) { continue }
                    let id = Id::new(("saved", &s.id));
                    let over = ui.rect_contains_pointer(q);
                    if i > 0 { p.hline(q.x_range(), q.top(), (1.0, rgba(0xffb4d01c))); }
                    if over { if i + 1 == rows.len() { p.with_clip_rect(q.intersect(p.clip_rect())).rect_filled(Rect::from_min_max(q.min - vec2(0.0, 20.0), q.max), 15.0, rgba(0xff95b914)); } else { p.rect_filled(q, 0.0, rgba(0xff95b914)); } }
                    let mid = q.center().y;
                    let checking = self.checking.contains(&s.id);
                    let color = if checking { fade(c.pink, 1.0 - 0.55 * motion::drift(ui.ctx(), 1.4, 0.0, 0.06)) } else { match s.state.as_str() { "active" => c.good, "inactive" => c.warn, "invalid" => c.bad, _ => rgb(0x8a7b88) } };
                    if s.state == "active" && !checking { glow(&p, pos2(q.left() + 18.5, mid), Vec2::splat(26.0), signa(0x8fe3b480)) }
                    p.circle_filled(pos2(q.left() + 18.5, mid), 4.5, color);
                    let off = !s.state.is_empty() && s.state != "active";
                    let font = outfit(14.5, 700);
                    // The name can be clicked to change it
                    let nw = width(&p, &s.name, font.clone()).min(q.width() * 0.4);
                    let nr = at(q.left() + 29.0, mid - 22.0, nw + 31.0, 24.0);
                    let resp = ui.interact(nr, id.with("name"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                    hot(&resp);
                    if resp.hovered() { p.rect_filled(nr, 7.0, rgba(0xff9fc021)); }
                    text_in(&p, at(nr.left() + 6.0, nr.top(), nw + 1.0, 24.0), &own(&s.name), font, if off { c.dim } else { c.text });
                    let shown = motion::on(id.with("edit"), over);
                    if shown > 0.0 { mark(&p, pos2(nr.right() - 12.5, nr.center().y), "edit", 13.0, fade(c.pink, shown)) }
                    if resp.on_hover_text(tr("Rename")).clicked() { sound::play("press", 1.0); act = Some((s.clone(), 0)) }
                    let mut x = nr.right() + 7.0;
                    for (text, kind, tip) in self.flags_of(s, false) { x += flag_note(ui, pos2(x, nr.center().y - 9.5), &text, kind, &tip) + 5.0 }
                    text_in(&p, at(nr.left() + 6.0, mid + 3.0, 300.0, 17.0), &if s.looked > 0.0 { format!("Checked {}", ago(s.looked).to_lowercase()) } else { "Never checked".into() }, outfit(12.5, 450), c.dim);
                    let mut x = q.right() - 14.0;
                    for (n, b) in [(1, Btn::new("Join", "play").pink()), (2, Btn::new("Pick", ""))] { let b = b.small().pad(13.0); let w = b.width(ui); x -= w; if b.show(ui, at(x, mid - 16.0, w, 32.0), id.with(n)) { act = Some((s.clone(), n)) } x -= 5.0 }
                    x -= 30.0;
                    if Ic::new("dots", "More").show(ui, at(x, mid - 15.0, 30.0, 30.0), id.with("more")) { act = Some((s.clone(), 3)) }
                    x -= 35.0;
                    if Ic::new("copy", "Copy link").show(ui, at(x, mid - 15.0, 30.0, 30.0), id.with("copy")) { act = Some((s.clone(), 4)) }
                }
                border(&p, r, 15.0, 1.0, c.edge)
            });
            if let Some((s, what)) = act { match what { 0 => self.rename_server(s), 1 => self.join_saved(s), 2 => self.pick_game(s), 3 => self.favorite_menu(s), _ => self.call_ok("copy", json!({"text": s.server}), "Link copied") } }
            _ = place
        }
    }
    fn recent_tab(&mut self, col: &mut Col) {
        let mut bar = Bar::new(col.next(38.0));
        self.view_switch(col.ui, &mut bar);
        text_in(col.ui.painter(), bar.room(), &plural(self.recent.len(), "recent game"), outfit(12.5, 450), pal().dim);
        let games = self.recent.clone();
        self.cards(col, &games, "No recent games", 2)
    }
    fn universe_tab(&mut self, col: &mut Col) {
        let mut bar = Bar::new(col.next(38.0));
        self.view_switch(col.ui, &mut bar);
        let mut go = bar.end(col.ui, "places", Btn::new("Show places", "box").pink());
        let mut place = std::mem::take(&mut self.servers.place);
        go |= Text::new("Place ID or game link").radius(10.0).show(col.ui, bar.room(), Id::new("universe place"), &mut place).enter;
        self.servers.place = place;
        if go { self.load_universe() }
        if self.servers.universe.is_empty() { return }
        let r = col.next(30.0);
        let b = badge(col.ui.painter(), pos2(r.left(), r.center().y - 10.0), &format!("Universe {}", self.servers.universe), "", 300.0);
        if Ic::new("copy", "Copy universe ID").show(col.ui, at(b.right() + 9.0, r.top(), 30.0, 30.0), Id::new("copy universe")) { let id = self.servers.universe.clone(); self.call_ok("copy", json!({"text": id}), "Copied") }
        let text = self.servers.inside.as_ref().map_or("Loading…".into(), |i| plural(i.len(), "place"));
        text_in(col.ui.painter(), Rect::from_min_max(pos2(b.right() + 48.0, r.top()), r.max), &text, outfit(12.5, 450), pal().dim);
        if let Some(inside) = self.servers.inside.clone() { self.cards(col, &inside, "No places found", 0) }
    }
    fn load_universe(&mut self) {
        let typed = self.servers.place.trim().to_owned();
        let id = place_in(&typed);
        self.servers.place = if id.is_empty() { typed.clone() } else { id };
        if self.servers.main.is_empty() { self.servers.main = self.servers.place.clone() }
        self.servers.inside = None;
        self.servers.walks += 1;
        let walk = self.servers.walks;
        self.call("places.universe", json!({"place": typed}), move |app, v| {
            if app.servers.walks != walk { return }
            app.servers.universe = v.as_str().map(str::to_owned).unwrap_or(v.to_string());
            app.call("places.inside", json!({"universe": app.servers.universe}), move |app, v| { if app.servers.walks != walk { return } motion::start(Id::new("cards in")); app.servers.inside = Some(list(&v).iter().map(Place::read).collect()) })
        })
    }

    // Avatars

    pub fn open_avatars(&mut self) {
        let accounts = self.targets();
        let Some(first) = accounts.first() else { return self.bad("Pick an account first") };
        if self.avatars.user.is_empty() { self.avatars.user = first.user.clone() }
        self.open_layer(Layer::Sheet(Sheet::Avatars))
    }
    pub fn draw_avatars(&mut self, ui: &mut Ui, r: Rect) {
        let names = self.targets().iter().map(|a| self.shown(a)).collect::<Vec<_>>().join(", ");
        let room = self.sheet_frame(ui, r, "Avatar", |_, ui, line| { mark(ui.painter(), pos2(line.left() + 9.0, line.center().y), "users", 18.0, rgb(0xffffff)); text_in(ui.painter(), Rect::from_min_max(pos2(line.left() + 27.0, line.top()), line.max), &names, outfit(13.0, 500), rgb(0xffffff)) - line.left() });
        Col::scroll(ui, room, Id::new("avatars"), vec2(22.0, 14.0), 12.0, |col| {
            let c = pal();
            let mut bar = Bar::new(col.next(38.0));
            if bar.end(col.ui, "wear json", Btn::new("Wear JSON", "code")) { self.wear_json() }
            if bar.end(col.ui, "copy avatar", Btn::new("Copy own avatar", "copy")) && let Some(a) = self.one_account() { self.call("avatar.get", json!({"id": a.id}), |app, v| app.call_ok("copy", json!({"text": plain(&v)}), "Avatar JSON copied")) }
            let mut go = bar.end(col.ui, "outfits", Btn::new("Show outfits", "shirt").pink().busy(self.avatars.busy));
            let mut user = std::mem::take(&mut self.avatars.user);
            go |= Text::new("Username or ID").icon("search").radius(10.0).show(col.ui, bar.room(), Id::new("outfit user"), &mut user).enter;
            self.avatars.user = user;
            if go { self.load_outfits() }
            let Some(outfits) = self.avatars.outfits.clone() else { return };
            if outfits.is_empty() { let r = col.next(150.0); return blank(col.ui, r, "shirt", "No outfits") }
            let n = ((col.w + 12.0) / 170.0).floor().max(1.0) as usize;
            let w = (col.w - 12.0 * (n as f32 - 1.0)) / n as f32;
            let h = w + 37.0 + 39.0;
            let top = col.y;
            for (i, (oid, name, icon)) in outfits.iter().enumerate() {
                let r = at(col.x + (i % n) as f32 * (w + 12.0), top + (i / n) as f32 * (h + 12.0), w, h);
                if !r.expand(20.0).intersects(col.ui.clip_rect()) { continue }
                let id = Id::new(("outfit", oid));
                let over = col.ui.rect_contains_pointer(r);
                let s = motion::spring(id.with("size"), if over { 1.03 } else { 1.0 });
                let was = motion::on(id.with("was"), over);
                let t = ((motion::part(Id::new("cards in"), 0.75) * 0.75 - i.min(14) as f32 * 0.025) / 0.4).clamp(0.0, 1.0);
                let mut act = 0;
                risen(col.ui, r, t, false, |ui| moved(ui, r.center(), s, Vec2::ZERO, |ui| {
                    let p = ui.painter().clone();
                    blend(&p, r, 15.0, 115.0, c.tile_a, c.tile_b);
                    let pic = at(r.left() + 1.0, r.top() + 1.0, w - 2.0, w - 2.0);
                    let q = p.with_clip_rect(pic.intersect(p.clip_rect()));
                    let tall = Rect::from_min_max(pic.min, pic.max + vec2(0.0, 20.0));
                    q.rect_filled(tall, 14.0, rgb(0x170f1a));
                    glow(&q, pic.center(), pic.size() * 1.35, rgb(0x463044));
                    match self.pic(icon) { Some((t, _)) => picture_mask(&q, tall, 14.0, t, pic, 0.0, &[(0.0, Color32::WHITE), (1.0, Color32::WHITE)]), None => mark(&p, pic.center(), "shirt", 34.0, rgba(0xff95b97a)) }
                    border(&p, r, 15.0, 1.0, mix(c.edge, rgba(0xff97be9e), was));
                    text_in(&p, at(r.left() + 11.0, pic.bottom() + 8.0, w - 22.0, 19.0), &own(name), outfit(13.5, 650), c.text);
                    let half = (w - 23.0) / 2.0;
                    if Btn::new("Wear", "shirt").pink().small().size(12.5).pad(8.0).show(ui, at(r.left() + 9.0, r.bottom() - 39.0, half, 30.0), id.with("wear")) { act = 1 }
                    if Btn::new("JSON", "copy").small().size(12.5).pad(8.0).show(ui, at(r.left() + 14.0 + half, r.bottom() - 39.0, half, 30.0), id.with("json")) { act = 2 }
                }));
                if act == 1 { self.wear(json!({"outfit": oid}), false); }
                if act == 2 { self.call("outfits.get", json!({"id": oid}), |app, v| app.call_ok("copy", json!({"text": plain(&v)}), "Avatar JSON copied")) }
            }
            col.y = top + outfits.len().div_ceil(n) as f32 * (h + 12.0)
        });
    }
    fn load_outfits(&mut self) {
        let user = self.avatars.user.trim().to_owned();
        if user.is_empty() { self.ctx.memory_mut(|m| m.request_focus(Id::new("outfit user"))); return self.bad("Enter a username") }
        self.avatars.busy = true;
        self.avatars.looks += 1;
        let look = self.avatars.looks;
        self.ask("outfits", json!({"user": user}), move |app, v| {
            if app.avatars.looks != look { return }
            app.avatars.busy = false;
            match v { Ok(v) => { motion::start(Id::new("cards in")); app.avatars.outfits = Some(list(&v).iter().map(|o| (text(o, "id"), text(o, "name"), text(o, "icon"))).collect()) } Err(e) => app.bad(&e) }
        })
    }
    fn wear(&mut self, mut values: Value, form: bool) -> bool {
        let ids: Vec<String> = self.targets().iter().filter(|a| !a.expired).map(|a| a.id.clone()).collect();
        if ids.is_empty() { if form { return self.form_error("Log in again first") } self.bad("Log in again first"); return false }
        values["ids"] = json!(ids);
        let done = |app: &mut App, v: Value| {
            let missing = list(&v).to_vec();
            if missing.is_empty() { return app.ok("Avatar changed") }
            app.toast(Toast::new("warn", format!("{} missing", plural(missing.len(), "item"))));
            app.later(0.2, move |app| app.show_missing(missing))
        };
        if form { return self.form_call("avatar.wear", values, done) }
        self.call("avatar.wear", values, done);
        false
    }
    fn wear_json(&mut self) {
        let d = Dialog::new("Wear avatar JSON", plural(self.targets().len(), "account")).wide().field(Field::new("Avatar JSON", "json", self.avatars.json.clone()).area().need().max(200_000).code().tall());
        self.modal(d.submit("Wear", |app, form| { app.avatars.json = form.get("json").to_owned(); app.wear(json!({"json": form.get("json")}), true) }))
    }
    fn show_missing(&mut self, missing: Vec<Value>) {
        self.modal(Dialog::new("Missing items", "Avatar").wide().part(move |app, col, _| {
            let c = pal();
            for m in &missing {
                let (owner, item) = (text(m, "id"), &m["item"]);
                let r = col.next(50.0);
                col.y -= 5.0;
                let p = col.ui.painter().clone();
                let pic = at(r.left() + 6.0, r.center().y - 21.0, 42.0, 42.0);
                match app.pic(&text(item, "icon")) { Some((t, size)) => cover(&p, pic, 9.0, t, size, Color32::WHITE), None => mark(&p, pic.center(), "shirt", 18.0, c.rose) }
                let price = item["price"].as_i64();
                let mut right = r.right() - 6.0;
                if let Some(n) = price {
                    let b = Btn::new(if n > 0 { "Buy" } else { "Get" }, "");
                    let w = b.width(col.ui);
                    right -= w;
                    // Roblox still asks before anything is bought.
                    if b.show(col.ui, at(right, r.center().y - 18.0, w, 36.0), Id::new(("buy", &owner, text(item, "id")))) { app.call("avatar.buy", json!({"id": owner, "item": text(item, "id")}), |app, v| if v.as_bool().unwrap_or(false) { app.ok("Item added") }) }
                    right -= 9.0
                }
                right -= 30.0;
                if Ic::new("link", "Open its page").show(col.ui, at(right, r.center().y - 15.0, 30.0, 30.0), Id::new(("item page", &owner, text(item, "id")))) { app.tell("link.roblox", json!({"id": text(item, "id"), "kind": "item"})) }
                let name = app.account(&owner).map(|a| app.shown(&a)).unwrap_or_default();
                let room = Rect::from_min_max(pos2(pic.right() + 9.0, r.center().y - 18.0), pos2(right - 9.0, r.center().y + 1.0));
                text_in(&p, room, &own(&text(item, "name")), outfit(14.0, 670), c.text);
                text_in(&p, room.translate(vec2(0.0, 19.0)), &format!("@{name} · {}", match price { None => "Not for sale".into(), Some(0) => "Free".into(), Some(n) => format!("{} Robux", thousands(n)) }), outfit(12.0, 450), c.dim);
            }
            col.y += 5.0
        }))
    }
}
#[cfg(test)]
impl App {
    pub fn look_for(&mut self, word: &str) { self.servers.term = word.into(); self.find_games(false); self.avatars.user = word.into(); self.load_outfits() }
    pub fn look_inside(&mut self, place: &str) { self.servers.place = place.into(); self.load_universe() }
    pub fn looked_up(&self) -> [String; 5] { [self.servers.games.as_ref().unwrap()[0].name.clone(), self.servers.next.clone(), self.avatars.outfits.as_ref().unwrap()[0].1.clone(), self.servers.universe.clone(), self.servers.inside.as_ref().unwrap()[0].name.clone()] }
    pub fn servers_shown(&self) -> (String, Vec<String>) { (self.servers.listed.clone(), self.servers.rows.iter().map(|s| s.id.clone()).collect()) }
}
pub fn plain(v: &Value) -> String { v.as_str().map(str::to_owned).unwrap_or(v.to_string()) }
fn flag_note(ui: &Ui, at_: egui::Pos2, text: &str, kind: &str, tip: &str) -> f32 { super::kit::chip(ui, at_, text, kind, tip) }
