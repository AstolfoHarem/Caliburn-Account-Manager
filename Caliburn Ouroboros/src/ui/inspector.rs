//! The panel on the right: starting the open account, its games and its tools.
use super::{app::*, kit::*, layers::{Col, Dialog, Toast, label_text}, menu::{Drop, Menu, Opt}, motion, paint::*, sound};
use egui::{CursorIcon, Id, Rect, Sense, Ui, Vec2, pos2, vec2};
use serde_json::{Value, json};
use std::{rc::Rc, sync::LazyLock};

pub const MODES: [(&str, &str); 5] = [("Place", "pin"), ("Job ID", "link"), ("Private server", "lock"), ("Username", "user"), ("Saved game", "bookmark")];
pub const PLACE: usize = 0;
pub const JOB: usize = 1;
pub const PRIVATE: usize = 2;
pub const FOLLOW: usize = 3;
/// Every account goes to the game that is saved for it.
pub const SAVED: usize = 4;
const BOX: Drop = Drop { radius: 11.0, size: 14.0, color: None };

/// A line with a switch at its end. Says when it was clicked.
fn switch_line(col: &mut Col, text: &str, name: &str, on: bool) -> bool {
    let r = col.next(19.0);
    label_text(col.ui.painter(), r, text, 14.0);
    toggle(col.ui, pos2(r.right() - 17.0, r.center().y), Id::new(("line", name)), on)
}

/// The number of a game in what was typed: the number itself or a link.
pub fn place_in(text: &str) -> String {
    static FIND: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"(?i)^\s*(\d+)\s*$|/games/(\d+)|placeId=(\d+)").expect("fixed text"));
    FIND.captures(text).and_then(|c| (1..4).find_map(|i| c.get(i))).map(|m| m.as_str().to_owned()).unwrap_or_default()
}

/// How to join a server that is saved like this.
fn way_to(job: &str) -> usize { if job.is_empty() { PLACE } else if super::servers::is_private(job) { PRIVATE } else { JOB } }

impl App {
    /// Content comes in from the side it lies on.
    pub fn swap(&mut self, right: bool) { self.swap_way = if right { 1.0 } else { -1.0 }; motion::start(Id::new("swap")) }
    pub fn swapped(ui: &mut Ui, id: Id, way: f32, r: Rect, draw: impl FnOnce(&mut Ui)) {
        let t = motion::part(id, 0.45);
        if t >= 1.0 { return draw(ui) }
        faded(ui, (t * 2.5).min(1.0), |ui| moved(ui, r.center(), 1.0, vec2(46.0 * way * (1.0 - motion::settle(t)), 0.0), draw))
    }

    /// Puts the game that was saved for an account into the Place ID box.
    pub fn fill_place(&mut self) {
        let Some(a) = self.current().filter(|a| !a.saved_place.is_empty()) else { return };
        self.place = a.saved_place.clone();
        self.target = a.saved_job.clone();
        if self.join_by != SAVED { self.join_by = way_to(&a.saved_job) }
    }
    /// The game that is saved for an account, by its name when it is known.
    pub fn saved_name(&self, a: &Account) -> Option<String> {
        if a.saved_place.is_empty() { return None }
        if let Some(server) = Some(&a.saved_job).filter(|job| !job.is_empty()).and_then(|job| self.saved_server(job)) { return Some(own(&server.name)) }
        let own_name = self.games_of(&a.id).iter().find(|g| g.place == a.saved_place).map(|g| g.name.clone());
        Some(own_name.unwrap_or_else(|| self.game_name(&a.saved_place))).filter(|name| !name.is_empty()).map(|name| own(&name)).or_else(|| Some(format!("Place {}", a.saved_place)))
    }
    pub fn game_name(&self, place: &str) -> String {
        let id = place_in(place);
        let id = if id.is_empty() { place.to_owned() } else { id };
        if id.is_empty() { return String::new() }
        self.games_of(&self.active).iter().find(|g| g.place == id).map(|g| g.name.clone())
            .or_else(|| self.favorites.iter().chain(&self.recent).find(|p| p.place.to_string() == id && p.server.is_empty()).map(|p| p.name.clone()))
            .or_else(|| self.favorites.iter().find(|p| p.place.to_string() == id).map(|p| p.game.clone())).unwrap_or_default()
    }
    pub fn job(&self) -> String { if matches!(self.join_by, JOB | PRIVATE) { self.target.clone() } else { String::new() } }
    /// Remembers what is typed, a moment later.
    fn keep(&mut self) {
        self.keep_count += 1;
        let n = self.keep_count;
        self.later(0.6, move |app| if app.keep_count == n { app.keep_now() })
    }
    pub fn keep_now(&mut self) {
        let (place, target) = (self.place.clone(), if self.join_by == PLACE { String::new() } else { self.target.clone() });
        self.put("General", "SavedPlaceId", place);
        self.put("General", if self.join_by == FOLLOW { "SavedFollowUser" } else { "SavedJobId" }, target)
    }

    pub fn draw_inspector(&mut self, ui: &mut Ui, r: Rect, small: bool) {
        let c = pal();
        let p = ui.painter().clone();
        gradient(&p, r, 16.0, 150.0, &[(0.0, c.side_a), (0.75, c.side_b), (1.0, c.side_c)]);
        border(&p, r, 16.0, 1.0, c.edge);
        let Some(a) = self.current() else { return blank(ui, r, "user", "Pick an account") };
        let inner = Rect::from_min_max(r.min + vec2(if small { 13.0 } else { 17.0 }, 16.0), r.max - vec2(if small { 13.0 } else { 17.0 }, 17.0));

        // Who it is
        let row = Rect::from_min_size(inner.min, vec2(inner.width(), 50.0));
        let t = motion::part(Id::new("player in"), 0.45);
        super::accounts::risen(ui, row, t, false, |ui| {
            let p = ui.painter().clone();
            let mid = row.center().y;
            let face = at(row.left(), mid - 22.5, 45.0, 45.0);
            p.circle_filled(face.center(), 25.5, rgba(0xff9cb019));
            let picture = self.face(&a);
            avatar(&p, face, picture);
            if Ic::new("edit", "Edit account").show(ui, at(row.right() - 30.0, mid - 15.0, 30.0, 30.0), Id::new("edit account")) { self.edit_account() }
            let group = super::accounts::group_label(&a.group);
            let w = badge_width(&p, &group).min(row.width() * 0.28);
            badge(&p, pos2(row.right() - 41.0 - w, mid - 10.0), &group, "", w + 1.0);
            let (x, right) = (face.right() + 11.0, row.right() - 52.0 - w);
            text_in(&p, Rect::from_min_max(pos2(x, mid - 24.0), pos2(right, mid + 2.0)), &own(&self.name(&a)), outfit(19.0, 735), c.text);
            let handle = format!("@{}", self.shown(&a));
            let hw = (width(&p, &handle, outfit(13.0, 430)) + 20.0).min(right - x);
            let hr = at(x, mid + 4.0, hw, 20.0);
            let id = Id::new("copy name");
            let resp = ui.interact(hr, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            hot(&resp);
            let s = press_scale(&resp, 1.0, 0.95);
            moved(ui, hr.center(), s, Vec2::ZERO, |ui| {
                let color = mix(c.rose, rgb(0xffffff), 0.4 * motion::on(id.with("was"), resp.hovered()));
                let end = text_in(ui.painter(), Rect::from_min_max(hr.min, hr.max - vec2(20.0, 0.0)), &handle, outfit(13.0, 430), color);
                mark(ui.painter(), pos2(end + 13.0, hr.center().y), "copy", 13.0, color)
            });
            if resp.on_hover_text(tr("Copy username")).clicked() { sound::play("press", 1.0); self.copy_of("username", vec![a.clone()]) }
        });

        // Tabs
        let tabs = at(inner.left(), row.bottom() + 13.0, inner.width(), 42.0);
        let n = self.games_of(&a.id).len();
        let games = if n > 0 { format!("Games · {n}") } else { "Games".to_owned() };
        if let Some(i) = seg(ui, tabs, Id::new("tabs"), &[("Launch", "play"), (&games, "game"), ("Tools", "settings")], self.tab, Tabs::Wide) {
            if i == 1 { self.open_library() } else { self.swap(i > self.tab); self.tab = i }
        }

        let body = Rect::from_min_max(pos2(inner.left(), tabs.bottom() + 13.0), inner.max);
        let way = self.swap_way;
        App::swapped(ui, Id::new("swap"), way, body, |ui| if self.tab == 0 { self.launch_tab(ui, body, &a) } else { self.tools_tab(ui, body, &a) })
    }

    fn launch_tab(&mut self, ui: &mut Ui, r: Rect, a: &Rc<Account>) {
        let n = self.checked.len();
        let stopped = a.expired && n == 0;
        let room = Rect::from_min_max(r.min - vec2(6.0, 0.0), pos2(r.right() + 6.0, r.bottom() - 46.0));
        Col::scroll(ui, room.expand2(vec2(6.0, 0.0)), Id::new("launch"), vec2(12.0, 0.0), 10.0, |col| {
            if self.on("General", "JoinSaved") != (self.join_by == SAVED) { self.put("General", "JoinSaved", self.join_by == SAVED) }
            let c = pal();
            let label = |col: &mut Col, text: &str| { label_text(col.ui.painter(), at(col.x, col.y, col.w, 18.0), text, 13.0); col.y += 24.0 };

            label(col, "Game");
            let name = if self.join_by == SAVED { String::new() } else { self.game_name(&self.place) };
            let r = col.next(37.0);
            self.dd(col.ui, r, Id::new("games"), "game", if name.is_empty() { "Pick a game".into() } else { own(&name) }.as_str(), BOX, games_menu);

            label(col, "Join by");
            let r = col.next(37.0);
            let (text, icon) = MODES[self.join_by];
            self.dd(col.ui, r, Id::new("mode"), icon, text, BOX, |app| Menu { search: Some(false), ..Menu::new(MODES.iter().map(|(t, i)| Opt::new(*t, i).value(*t)).collect(), MODES[app.join_by].0, |app, o| {
                let next = MODES.iter().position(|m| m.0 == o.value).unwrap_or(0);
                if next == app.join_by { return }
                app.join_by = next;
                app.target = if next == FOLLOW { app.setting("General", "SavedFollowUser").to_owned() } else { String::new() };
                if matches!(next, JOB | FOLLOW) { app.ctx.memory_mut(|m| m.request_focus(Id::new("target"))) }
            }) });

            let mut go = false;
            if self.join_by == SAVED { self.saved_games(col) } else if self.join_by != FOLLOW {
                label(col, "Place ID");
                let r = col.next(37.0);
                let mut text = self.place.clone();
                let typed = Text::new("Place ID or game link").show(col.ui, Rect::from_min_max(r.min, r.max - vec2(86.0, 0.0)), Id::new("place"), &mut text);
                if typed.changed { self.place = text.trim().to_owned(); self.keep() }
                if typed.left || typed.enter {
                    // A private server link holds both, the game and the code.
                    let link = self.place.to_lowercase();
                    if link.contains("privateserverlinkcode") || link.contains("/share") { self.target = std::mem::take(&mut self.place); self.place = place_in(&self.target); self.join_by = PRIVATE; self.keep(); sound::play("switch", 1.12) }
                }
                go |= typed.enter;
                let starred = self.is_favorite(&self.place);
                if Ic::new("star", if starred { "Remove favorite" } else { "Add to favorites" }).boxed().on(starred).fill(starred).show(col.ui, at(r.right() - 80.0, r.top(), 37.0, 37.0), Id::new("star place")) { self.favorite_place() }
                let saved = !a.saved_place.is_empty() && a.saved_place == self.place && a.saved_job == if self.join_by == PLACE { "" } else { self.target.as_str() };
                if Ic::new("bookmark", if saved { "Saved for this account" } else { "Save for this account" }).boxed().on(saved).fill(saved).show(col.ui, at(r.right() - 37.0, r.top(), 37.0, 37.0), Id::new("save place")) {
                    if col.ui.input(|i| i.modifiers.shift) { self.clear_saved_games() }
                    else if saved { self.call_ok("accounts.edit", json!({"ids": [a.id], "values": {"savedPlace": "", "savedJob": ""}}), "No longer saved") }
                    else { let all = self.targets(); self.save_place(all) }
                }
            }
            if self.join_by == PRIVATE { self.private_box(col) } else if matches!(self.join_by, JOB | FOLLOW) {
                label(col, if self.join_by == FOLLOW { "Username" } else { "Job ID" });
                let r = col.next(37.0);
                let mut text = self.target.clone();
                let typed = Text::new(if self.join_by == FOLLOW { "Who to follow" } else { "Server Job ID" }).show(col.ui, r, Id::new("target"), &mut text);
                if typed.changed { self.target = text.trim().to_owned(); self.keep() }
                go |= typed.enter;
            }

            if stopped {
                let r = col.next(52.0);
                let p = col.ui.painter().clone();
                p.rect_filled(r, 11.0, signa(0xa735321c));
                border(&p, r, 11.0, 1.0, signa(0xff857850));
                mark(&p, pos2(r.left() + 20.0, r.center().y), "alert", 18.0, c.bad);
                text_in(&p, at(r.left() + 39.0, r.top() + 7.0, r.width() - 120.0, 19.0), "Login expired", outfit(14.0, 670), c.bad);
                text_in(&p, at(r.left() + 39.0, r.top() + 26.0, r.width() - 120.0, 17.0), "Log in again to join", outfit(12.0, 430), c.dim);
                let b = Btn::new("Log in", "").small();
                let w = b.width(col.ui);
                if b.show(col.ui, at(r.right() - 11.0 - w, r.center().y - 16.0, w, 32.0), Id::new("login again")) { self.login_again(a.clone()) }
            } else {
                let all = self.targets();
                let clips = self.addons.clipping && self.on("Clipping", "Enabled");
                for (own, text) in [(&RANDOM, "Random server"), (&MINIMIZE, "Auto Minimize"), (&REJOIN, "Auto Rejoin")] {
                    if own.name == RANDOM.name && !matches!(self.join_by, PLACE | SAVED) { continue }
                    let on = !all.is_empty() && all.iter().all(|a| self.does(own, a));
                    if switch_line(col, text, own.name, on) { self.set_own(own, App::ids(&all), !on) }
                    // With one more of them they still fit without scrolling.
                    if clips { col.y -= 4.0 }
                }
                if clips {
                    let on = !all.is_empty() && all.iter().all(|a| !a.no_clips);
                    if switch_line(col, "Clipping", "clips", on) { self.tell("accounts.window", json!({"ids": App::ids(&all), "values": {"noClips": on}})) }
                }
            }
            if go { self.join(None) }
        });

        // Buttons stay in sight
        let running = self.targets().iter().any(|t| t.running());
        let y = r.bottom() - 38.0;
        let stop = Btn::new(if running { "Close Roblox" } else { "Close" }, "stop").white().off(!running);
        let wide = ((r.width() - 9.0) * 0.585).min(r.width() - 9.0 - stop.width(ui));
        let left = at(r.left(), y, wide, 38.0);
        if self.queue.is_some() { if Btn::new("Stop launching", "stop").pink().show(ui, left, Id::new("join")) { self.tell("launch.cancel", json!({})) } } else {
            let text = if n > 1 { format!("Join with {n}") } else { "Join server".into() };
            // A short word when the window is small.
            let text = if Btn::new(&*text, "play").width(ui) > wide + 14.0 { "Join".into() } else { text };
            if Btn::new(text, "play").pink().off(n == 0 && (a.expired || !a.launching.is_empty())).show(ui, left, Id::new("join")) { self.join(None) }
        }
        if stop.show(ui, Rect::from_min_max(pos2(left.right() + 9.0, y), r.max), Id::new("close roblox")) { let all = self.targets(); self.players("close", all) }
    }

    /// Where each of the picked accounts goes.
    fn saved_games(&mut self, col: &mut Col) {
        let c = pal();
        for a in self.targets() {
            let r = col.next(38.0);
            if !r.intersects(col.ui.clip_rect()) { continue }
            let p = col.ui.painter().clone();
            let face = self.face(&a);
            avatar(&p, at(r.left() + 2.0, r.center().y - 15.0, 30.0, 30.0), face);
            let line = Rect::from_min_max(pos2(r.left() + 42.0, r.top()), r.max);
            text_in(&p, Rect::from_min_size(line.min, vec2(line.width(), 20.0)), &own(&self.name(&a)), outfit(14.0, 560), c.text);
            let game = self.saved_name(&a);
            let (icon, color) = if game.is_some() { (MODES[way_to(&a.saved_job)].1, c.dim) } else { ("alert", c.warn) };
            mark(&p, pos2(line.left() + 7.0, r.top() + 28.0), if icon == "pin" { "game" } else { icon }, 13.0, color);
            text_in(&p, Rect::from_min_max(pos2(line.left() + 19.0, r.top() + 19.0), r.max), game.as_deref().unwrap_or("Nothing saved"), outfit(12.0, 450), color);
        }
    }

    fn favorite_place(&mut self) {
        let id = place_in(&self.place);
        if let Some(saved) = self.favorites.iter().find(|p| p.place.to_string() == id && p.server.is_empty()) {
            sound::play("switch", 0.88);
            return self.tell("favorites.remove", json!({"id": saved.id}))
        }
        self.call("favorites.add", json!({"place": self.place}), |app, p| { sound::play("sparkle", 1.2); app.toast(Toast::new("ok", own(&text(&p, "name"))).title("Favorite added")) })
    }

    // Starting and closing

    pub fn join(&mut self, accounts: Option<Vec<Rc<Account>>>) {
        let accounts = accounts.unwrap_or_else(|| self.targets());
        if self.queue.is_some() { return }
        if accounts.is_empty() { return self.bad("Pick an account first") }
        let expired = accounts.iter().filter(|a| a.expired).count();
        let ready: Vec<_> = accounts.into_iter().filter(|a| !a.expired).collect();
        if ready.is_empty() { return self.bad("Log in again first") }
        // Whoever has no game of its own stays, the others go.
        let count = ready.len();
        let ready: Vec<_> = if self.join_by == SAVED { ready.into_iter().filter(|a| !a.saved_place.is_empty()).collect() } else { ready };
        if ready.is_empty() { return self.bad("Nothing saved") }
        let without = (count > ready.len()).then(|| format!("{} without a saved game will be skipped.", plural(count - ready.len(), "account")));
        let follow = self.join_by == FOLLOW;
        let focus = |app: &App, name: &str| app.ctx.memory_mut(|m| m.request_focus(Id::new(name)));
        if follow && self.target.is_empty() { focus(self, "target"); return self.bad("Enter a username") }
        if !follow && self.join_by != SAVED && self.place.is_empty() && !(self.join_by == PRIVATE && !self.target.is_empty()) && !ready.iter().all(|a| !a.saved_place.is_empty()) { focus(self, "place"); return self.bad("Enter a Place ID") }

        if ready.len() > 1 && self.on("General", "ConfirmBatch") {
            let game = if self.join_by == SAVED { "Saved game".into() } else { self.game_name(&self.place) };
            let mut d = Dialog::new(format!("Join with {} accounts", ready.len()), if game.is_empty() { "Launch".into() } else { game }).names(ready.iter().map(|a| self.shown(a)).collect());
            if expired > 0 { d = d.text(format!("{} will be skipped.", plural(expired, "expired account"))) }
            if let Some(without) = without { d = d.text(without) }
            return self.confirm(d, "Join", move |app| app.launch(ready))
        }
        if let Some(without) = without { self.toast(Toast::new("info", without)) }
        self.launch(ready)
    }
    fn launch(&mut self, ready: Vec<Rc<Account>>) {
        let follow = self.join_by == FOLLOW;
        let args = json!({"ids": ready.iter().map(|a| &a.id).collect::<Vec<_>>(), "place": if follow || self.join_by == SAVED { "" } else { &self.place }, "job": self.job(), "follow": if follow { &self.target } else { "" }});
        self.call("launch", args, |app, v| app.report_launch(&v))
    }
    pub fn report_launch(&mut self, v: &Value) {
        let (started, failed, stopped) = (int(v, "started") as usize, list(&v["failed"]), flag(v, "stopped"));
        if !failed.is_empty() {
            let lines: Vec<String> = failed.iter().take(4).map(|f| { let (user, problem) = (text(f, "user"), text(f, "problem")); if problem.contains(&user) { problem } else { format!("{user}: {problem}") } }).collect();
            self.toast(Toast::new("bad", lines.join("\n")).title(format!("{} did not start", plural(failed.len(), "account"))))
        }
        if started > 0 { let n = plural(started, "account"); self.ok(if stopped { format!("Stopped. {n} started") } else { format!("{n} started") }) } else if stopped { self.toast(Toast::new("info", "Stopped")) }
    }
    pub fn players(&mut self, what: &'static str, accounts: Vec<Rc<Account>>) {
        let ids: Vec<String> = accounts.iter().map(|a| a.id.clone()).collect();
        let go = move |app: &mut App| app.call("players", json!({"ids": ids, "do": what}), move |app, n| if what != "show" { let n = n.as_u64().unwrap_or(0) as usize; app.ok(format!("{} {}", plural(n, "window"), if what == "close" { "closed" } else { "minimized" })) });
        if what == "close" && accounts.len() > 1 && self.on("General", "ConfirmBatch") {
            let d = Dialog::new(format!("Close {} windows", accounts.len()), "Caliburn").names(accounts.iter().map(|a| self.shown(a)).collect()).danger();
            return self.confirm(d, "Close", go)
        }
        go(self)
    }

    // Tools

    /// Asks Roblox about an account. Again after ten minutes, or two when it did not work, but only while somebody looks.
    pub fn ask_facts(&mut self, a: &Account) {
        if a.expired || motion::asleep() || self.facts.get(&a.id).is_some_and(|f| motion::now() < f.again) { return }
        self.facts.entry(a.id.clone()).or_default().again = f64::INFINITY;
        let id = a.id.clone();
        self.ask("me.info", json!({"id": a.id}), move |app, v| {
            let f = app.facts.entry(id).or_default();
            f.again = motion::now() + if v.is_ok() { 600.0 } else { 120.0 };
            if let Ok(v) = v { f.known = Some((v["robux"].as_i64(), flag(&v, "pin"))) }
        })
    }
    fn tools_tab(&mut self, ui: &mut Ui, r: Rect, a: &Rc<Account>) {
        self.ask_facts(a);
        Col::scroll(ui, r.expand2(vec2(12.0, 0.0)), Id::new("tools"), vec2(12.0, 0.0), 7.0, |col| {
            let mut facts: Vec<(String, &'static str)> = vec![(ago(a.used), "clock")];
            if let Some((robux, pin)) = self.facts.get(&a.id).and_then(|f| f.known.as_ref()) { if let Some(n) = robux { facts.push((format!("{} Robux", thousands(*n)), "robux")) } if *pin { facts.push(("PIN locked".into(), "lock")) } }
            if a.presence > 1 && !a.playing.is_empty() { facts.push((a.playing.clone(), "game")) }
            let (mut x, mut y) = (col.x, col.y);
            for (text, icon) in facts {
                let w = (badge_width(col.ui.painter(), &text) + 23.0).min(col.w);
                if x + w > col.x + col.w && x > col.x { x = col.x; y += 31.0 }
                badge(col.ui.painter(), pos2(x, y), &text, icon, col.w);
                x += w + 7.0;
            }
            col.y = y + 34.0;
            let mut tools = vec![("Browser", "globe"), ("Quick Log In", "phone"), ("Avatar", "shirt"), ("Friends", "users"), ("Compare items", "compare"), ("Tags", "tag"), ("Private servers", "game"), ("Window", "shrink"), ("Password", "key"), ("Email", "mail"), ("Display name", "edit"), ("Account PIN", "lock"), ("Sign out others", "out"), ("Copy", "copy"), ("Details", "list"), ("Check login", "pulse")];
            if self.on("Developer", "DevMode") { tools.push(("Fields", "code")) }
            for pair in tools.chunks(2) {
                let r = col.next(41.0);
                let w = (r.width() - 7.0) / 2.0;
                for (i, (text, icon)) in pair.iter().enumerate() { if tile(col.ui, at(r.left() + (w + 7.0) * i as f32, r.top(), w, 41.0), Id::new(("tool", *text)), icon, text) { self.tool_clicked(text) } }
            }
        });
    }
    /// One account has its own page. With several, something is done for all of them.
    pub fn friends_tool(&mut self) { let all = self.targets(); if all.len() > 1 { self.friends_dialog(all) } else { self.open_friends(None) } }
    fn tool_clicked(&mut self, name: &str) {
        match name {
            "Browser" => { let m = browser_kinds(); self.point_menu(m) }
            "Copy" => { let m = self.copy_kinds(); self.point_menu(m) }
            "Avatar" => self.open_avatars(),
            "Friends" => self.friends_tool(),
            "Compare items" => self.open_items(),
            "Tags" => self.manage_tags(),
            "Private servers" => self.private_servers(),
            "Window" => { let all = self.targets(); self.window_settings(all) }
            "Details" => { let ids: Vec<_> = self.targets().iter().map(|a| a.id.clone()).collect(); self.tell("accounts.dump", json!({"ids": ids})) }
            "Check login" => { let all = self.targets(); self.check_logins(all) }
            "Fields" => self.show_fields(),
            _ => if let Some(a) = self.one_account() { match name { "Quick Log In" => self.quick_login(a), "Password" => self.change_password(a), "Email" => self.change_email(a), "Display name" => self.change_name(a), "Account PIN" => self.unlock_pin(a), _ => self.sign_out_others(a) } },
        }
    }

    pub fn copy_kinds(&self) -> Vec<Opt> {
        let copy = |label: &'static str, icon: &'static str, what: &'static str| Opt::new(label, icon).run(move |app| { let all = app.targets(); app.copy_of(what, all) });
        let mut out = vec![copy("Username", "user", "username"), copy("Password", "key", "password"), copy("User:Password", "key", "combo"), copy("User ID", "code", "userId"), copy("Profile link", "link", "profile"), copy("Group", "folder", "group")];
        if self.on("Developer", "DevMode") { out.extend([Opt::line(), copy("Security token", "lock", "token").danger(), copy("Auth ticket", "lock", "ticket").danger(), copy("roblox-player link", "link", "playerLink").danger(), copy("App link", "link", "appLink").danger()]) }
        out
    }
    pub fn copy_of(&mut self, what: &str, accounts: Vec<Rc<Account>>) {
        let args = json!({"ids": accounts.iter().map(|a| &a.id).collect::<Vec<_>>(), "what": what, "place": self.place, "job": self.job()});
        self.call("accounts.copy", args, |app, n| { let n = n.as_i64().unwrap_or(1); app.ok(if n > 1 { format!("{n} copied") } else { "Copied".into() }) })
    }

    /// Everything an account can do, for a right click or the three dots.
    pub fn account_menu(&mut self) {
        let accounts = self.targets();
        let one = if accounts.len() == 1 { Some(accounts[0].clone()) } else { None };
        let running = accounts.iter().any(|a| a.running());
        let all = Rc::new(accounts);
        let with = |act: fn(&mut App, Vec<Rc<Account>>)| { let all = all.clone(); move |app: &mut App| act(app, all.to_vec()) };
        let mut o = vec![Opt::title(one.as_ref().map(|a| own(&self.name(a))).unwrap_or_else(|| plural(all.len(), "account"))), Opt::new("Join server", "play").fill().run(with(|app, a| app.join(Some(a))))];
        if running { o.extend([Opt::new("Show window", "maximize").run(with(|app, a| app.players("show", a))), Opt::new("Minimize window", "minus").run(with(|app, a| app.players("minimize", a))), Opt::new("Close Roblox", "stop").run(with(|app, a| app.players("close", a)))]) }
        else { o.push(Opt::new("Open Roblox app", "phone").run(with(|app, a| app.tell("launch.app", json!({"ids": a.iter().map(|a| &a.id).collect::<Vec<_>>()}))))) }
        o.extend([Opt::line(), Opt::new("Copy", "copy").sub(self.copy_kinds()), Opt::new("Browser", "globe").sub(browser_kinds()), Opt::new("Avatar", "shirt").run(|app| app.open_avatars()), Opt::new("Friends", "users").run(|app| app.friends_tool()), Opt::new("Compare items", "compare").run(|app| app.open_items()), Opt::new("Private servers", "game").run(|app| app.private_servers()), Opt::new("Window settings", "shrink").run(with(|app, a| app.window_settings(a))), Opt::new("Close timer", "clock").run(with(|app, a| app.close_timer(Some(a))))]);
        if one.is_some() { o.push(Opt::new("Quick Log In", "phone").run(|app| app.tool_clicked("Quick Log In"))) }
        o.push(Opt::line());
        if one.is_some() { o.push(Opt::new("Edit", "edit").run(|app| app.edit_account())) } else { o.push(Opt::new("Description", "note").run(with(|app, a| app.describe_many(a)))) }
        o.extend([Opt::new("Move to group", "move").run(|app| app.move_accounts()), Opt::new("Tags", "tag").sub(self.tag_options()), Opt::new("Save current game", "bookmark").run(with(|app, a| app.save_place(a))), Opt::new("Check login", "pulse").run(with(|app, a| app.check_logins(a)))]);
        if one.is_some() { o.push(Opt::new("Log in again", "user").run(with(|app, a| app.login_again(a[0].clone())))) }
        o.extend([Opt::line(), Opt::new("Remove", "trash").danger().run(with(|app, a| app.remove_accounts(a)))]);
        self.point_menu(o)
    }

    pub fn save_place(&mut self, accounts: Vec<Rc<Account>>) {
        if self.place.is_empty() || self.join_by == SAVED { return self.bad("Enter a Place ID first") }
        let Some(first) = accounts.first() else { return self.bad("Pick an account first") };
        let done = if accounts.len() > 1 { format!("Saved for {} accounts", accounts.len()) } else { format!("Saved for {}", self.name(first)) };
        self.call_ok("accounts.edit", json!({"ids": accounts.iter().map(|a| &a.id).collect::<Vec<_>>(), "values": {"savedPlace": self.place, "savedJob": self.job()}}), done)
    }
    pub fn clear_saved_games(&mut self) {
        let count = self.accounts.iter().filter(|a| !a.saved_place.is_empty() || !a.saved_job.is_empty()).count();
        if count == 0 { return self.toast(Toast::new("info", "No account has a saved game")) }
        self.confirm(Dialog::new("Clear saved games", "Caliburn").text(format!("Forget the saved game of {}?", plural(count, "account"))).danger(), "Clear", |app| app.call_ok("accounts.clearSaved", json!({}), "Saved games cleared"))
    }
    pub fn browse(&mut self, mut values: Value, accounts: &[Rc<Account>]) { values["ids"] = json!(accounts.iter().map(|a| &a.id).collect::<Vec<_>>()); self.tell("browse", values) }
}

fn browser_kinds() -> Vec<Opt> {
    vec![
        Opt::new("Home page", "globe").run(|app| { let all = app.targets(); app.browse(json!({}), &all) }), Opt::new("Link", "link").run(|app| app.browse_dialog("url")), Opt::new("Link and script", "code").run(|app| app.browse_dialog("script")), Opt::new("Join group", "users").run(|app| app.browse_dialog("group")),
        Opt::line(), Opt::new("Pick browser", "settings").run(|app| app.open_settings(Some("Browser"))),
    ]
}

fn games_menu(app: &App) -> Menu {
    let mut seen = std::collections::HashSet::new();
    let mut options: Vec<Opt> = vec![];
    let mut add = |title: String, games: Vec<Opt>| {
        let list: Vec<Opt> = games.into_iter().filter(|g| !g.value.is_empty() && seen.insert(g.value.clone())).collect();
        if !list.is_empty() { options.push(Opt::title(title)); options.extend(list) }
    };
    if let Some(a) = app.current() { add(own(&app.name(&a)), app.games_of(&a.id).iter().map(|g| Opt::new(g.name.clone(), "game").image(g.icon.clone()).value(g.place.clone())).collect()) }
    add("Favorites".into(), app.favorites.iter().filter(|p| p.server.is_empty()).map(|p| Opt::new(p.name.clone(), "star").image(p.icon.clone()).value(p.place.to_string())).collect());
    add("Private servers".into(), app.favorites.iter().filter(|p| !p.server.is_empty()).map(|p| Opt { place: p.place.to_string(), server: p.server.clone(), flags: app.flags_of(p, true), ..Opt::new(p.name.clone(), "lock").image(p.icon.clone()).value(p.id.clone()) }).collect());
    add("Recent".into(), app.recent.iter().map(|p| Opt::new(p.name.clone(), "clock").image(p.icon.clone()).value(p.place.to_string())).collect());
    if !options.is_empty() { options.push(Opt::line()) }
    options.push(Opt::new("Find games", "search").run(|app| app.open_servers(Some(1))));
    Menu { search: Some(true), width: 260.0, ..Menu::new(options, place_in(&app.place), |app, o| {
        app.place = if o.place.is_empty() { o.value.clone() } else { o.place.clone() };
        if !o.server.is_empty() { app.join_by = PRIVATE; app.target = o.server.clone() } else if app.join_by != PLACE { app.join_by = PLACE; app.target.clear() }
        app.put("General", "SavedPlaceId", app.place.clone());
        app.put("General", "SavedJobId", app.target.clone())
    }) }
}
