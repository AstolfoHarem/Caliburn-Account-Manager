//! Account control: open windows, joining the same server, relaunching and the watcher.
use super::{app::*, kit::*, layers::{Col, Layer, Sheet, Toast}, menu::{Menu, Opt, ROW}, motion, paint::*, servers::{Bar, table_back}, settings::{panel, panels, row, row_buttons, side_back}, sound};
use egui::{Color32, CursorIcon, Id, Rect, Sense, Ui, Vec2, pos2, vec2};
use serde_json::{Value, json};
use std::{collections::{HashMap, HashSet}, rc::Rc};

pub const TABS: [(&str, &str); 9] = [("Instances", "shrink"), ("History", "history"), ("Anti-AFK", "clock"), ("Auto Rejoin", "refresh"), ("Relaunch", "play"), ("Performance", "bolt"), ("Discord", "bell"), ("Server sync", "users"), ("Watcher", "eye")];
pub const INSTANCES: usize = 0;
pub const HISTORY: usize = 1;
pub const REJOIN: usize = 3;
pub const RELAUNCH: usize = 4;
pub const DISCORD: usize = 6;
pub const SYNC: usize = 7;
pub const WATCHER: usize = 8;

#[derive(Default)]
pub struct ControlView {
    tab: usize, way: f32, pub status: String, pub relaunch: String, pub rejoin: String, pub afk: String, pub afk_waits: String, live: HashSet<String>,
    rows: Option<Vec<Window>>, /// When the open windows were asked for, and whether the answer is still on its way
    asked: f64, asking: bool, history: bool, /// What is still to do for Handle, and when that was asked
    handle: String, handle_asked: f64, marked: HashSet<String>, /// The group each list shows
    only: HashMap<Who, String>,
}

/// An open Roblox window.
#[derive(Clone)]
struct Window { id: i64, account: String, state: String, game: String, job: String, reason: String, private: bool, away: bool, minimized: bool, limit: String, afk: Option<i64>, playing: i64, memory: i64, cpu: Option<f64>, tries: i64, next: Option<i64>, /** opened without the app, and whether the settings count for it */ outside: bool, follows: bool }
impl Window {
    fn read(v: &Value) -> Window {
        Window {
            id: int(v, "window"), account: text(v, "id"), state: text(v, "state"), game: text(v, "game"), job: text(v, "job"), reason: text(v, "reason"), private: flag(v, "private"), away: flag(v, "away"), minimized: flag(v, "minimized"),
            limit: v["limit"].as_f64().map_or(String::new(), number), afk: v["afk"].as_i64(), playing: int(v, "playing"), memory: int(v, "memory"), cpu: v["cpu"].as_f64(), tries: int(v, "tries"), next: v["next"].as_i64(), outside: flag(v, "outside"), follows: flag(v, "follows"),
        }
    }
    /// What it is doing, and the color for it.
    fn doing(&self) -> (String, Color32) {
        let c = pal();
        let game = if self.game.is_empty() { "In a game" } else { &self.game };
        match self.state.as_str() {
            "playing" => (format!("{game} · {}", spent(self.playing)), c.good),
            "joining" => (if self.game.is_empty() { "Joining".into() } else { format!("Joining {}", self.game) }, c.warn),
            "rejoining" => (match self.next { Some(n) if n > 0 => format!("Rejoining in {n} s"), _ => "Rejoining".into() } + &if self.tries > 1 { format!(", try {}", self.tries) } else { String::new() }, c.warn),
            "lost" => (if self.reason.is_empty() { "Disconnected".into() } else { self.reason.clone() }, c.bad),
            "menu" => ("Home menu".into(), c.dim),
            "open" => ("Opened".into(), c.dim),
            _ => ("Starting".into(), c.warn),
        }
    }
}
fn spent(seconds: i64) -> String { match seconds { 0..60 => "just joined".into(), 60..3600 => format!("{} min", seconds / 60), _ => format!("{} h {} min", seconds / 3600, seconds / 60 % 60) } }

/// Shows what is selected in the main list. No group can be called that.
const SELECTED: &str = "\n";

/// Which accounts a list of accounts is about.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Who { Sync, Relaunch, Afk, Rejoin, Clips, /** ticked on the page Performance, only to change several at once */ Marked }

/// The setting with the accounts of a list.
fn list_of(who: Who) -> &'static str { if who == Who::Relaunch { "RelaunchTargets" } else { "SyncTargets" } }

pub fn head(col: &mut Col, icon: &'static str, text: &str) {
    let c = pal();
    let r = col.next(32.0);
    mark(col.ui.painter(), pos2(r.left() + 8.0, r.center().y), icon, 16.0, c.pink);
    text_in(col.ui.painter(), Rect::from_min_max(r.min + vec2(25.0, 0.0), r.max), text, outfit(15.0, 670), c.rose);
}
fn note(col: &mut Col, text: &str) { if !text.is_empty() { let r = col.next(20.0); text_in(col.ui.painter(), r, text, outfit(12.5, 450), pal().dim); } }

impl App {
    pub fn open_control(&mut self, tab: Option<usize>) {
        if let Some(tab) = tab { self.control.tab = tab }
        (self.control.asked, self.control.handle_asked) = (0.0, 0.0);
        self.mark_selected();
        self.open_layer(Layer::Sheet(Sheet::Control));
        self.live_sources()
    }
    /// A main switch without an account was turned on: shows where to pick one, or picks everyone when there is no such page.
    pub fn show_picks(&mut self, section: &str, name: &str) {
        let Some(own) = OWN.iter().find(|own| own.main == (section, name)) else { return };
        let Some((tab, page)) = own.pages.filter(|_| !self.accounts.is_empty()) else {
            let all: Vec<String> = self.accounts.iter().map(|a| a.id.clone()).collect();
            if let Some(later) = own.later { self.put(section, later, true); self.put(section, name, true) } else if all.is_empty() { return self.bad("Pick an account first") }
            if !all.is_empty() { self.set_own(own, all, true) }
            return
        };
        match self.top() {
            Some(Layer::Sheet(Sheet::Settings)) => self.open_settings(Some(page)),
            Some(Layer::Sheet(Sheet::Control)) if self.control.tab == tab => {}
            _ => { self.close_layer(Layer::Search); self.open_control(Some(tab)) }
        }
        self.bad("Pick an account first")
    }
    /// Which accounts can be joined right now, for the list of main accounts.
    fn live_sources(&mut self) { if self.control.tab == SYNC { self.ask("control.sources", json!({"picked": self.setting("AccountControl", "SyncSource")}), |app, v| if let Ok(v) = v { app.control.live = list(&v).iter().map(|x| text(x, "id")).collect() }) } }

    /// Asks for the open windows every two seconds, only while they are shown.
    fn follow_windows(&mut self) {
        let now = motion::now();
        let rest = self.control.asked + 2.0 - now;
        if rest <= 0.0 && !self.control.asking {
            (self.control.asked, self.control.asking) = (now, true);
            self.ask("instances", json!({}), |app, v| {
                app.control.asking = false;
                if let Ok(v) = v { app.control.rows = Some(list(&v["windows"]).iter().map(Window::read).collect()); if let Some(waits) = v["afk"]["waits"].as_str() { app.control.afk_waits = waits.to_owned() } }
            });
        }
        self.ctx.request_repaint_after_secs(rest.clamp(0.2, 2.0) as f32)
    }
    /// Notices by itself when Handle was downloaded or its terms were accepted.
    fn follow_handle(&mut self) {
        let now = motion::now();
        if self.control.handle_asked + 2.0 <= now { self.control.handle_asked = now; self.ask("watcher.handle", json!({}), |app, v| if let Ok(v) = v { app.control.handle = v.as_str().unwrap_or_default().to_owned() }) }
        self.ctx.request_repaint_after_secs((self.control.handle_asked + 2.0 - now).clamp(0.2, 2.0) as f32)
    }
    /// Its Roblox counts like one that was started here from now on.
    pub fn sync(&mut self, a: &Account) { self.synced = motion::now(); self.call("instances.sync", json!({"ids": [a.id]}), |app, _| app.control.asked = 0.0) }
    /// Whether the settings count for a window that was opened without this app.
    pub fn follow_settings(&mut self, window: i64, on: bool, ignored: bool) { self.call("instances.follow", json!({"windows": [window], "on": on, "ignored": ignored}), |app, _| app.control.asked = 0.0) }
    fn windows_do(&mut self, windows: Vec<i64>, what: &'static str) {
        self.call("instances.do", json!({"windows": windows, "do": what}), move |app, n| {
            app.control.asked = 0.0;
            let n = n.as_u64().unwrap_or(0) as usize;
            match what { "close" => app.ok(plural(n, "window") + " closed"), "away" if n > 0 => app.ok(plural(n, "window") + " in the background"), _ => {} }
        })
    }

    pub fn draw_control(&mut self, ui: &mut Ui, r: Rect) {
        let running = self.accounts.iter().filter(|a| a.running()).count();
        let room = self.sheet_frame(ui, r, "Account control", |_, ui, line| {
            let c = pal();
            let beat = if running > 0 { motion::drift(ui.ctx(), 2.4, 0.0, 0.08) } else { 0.0 };
            dot(ui.painter(), pos2(line.left() + 5.0, line.center().y), c.good, running > 0, beat);
            text_in(ui.painter(), Rect::from_min_max(pos2(line.left() + 18.0, line.top()), line.max), &format!("{running} running"), outfit(13.0, 500), rgb(0xffffff)) - line.left()
        });
        let side = side_back(ui, room);
        if let Some(i) = seg(ui, at(side.left() + 16.0, side.top() + 16.0, 172.0, 330.0_f32.max(9.0 * 41.0).min(side.height() - 32.0)), Id::new("control tabs"), &TABS, self.control.tab, Tabs::Side) { self.control.way = if i > self.control.tab { 1.0 } else { -1.0 }; self.control.tab = i; self.control.asked = 0.0; motion::start(Id::new("control swap")); self.live_sources() }
        let pane = Rect::from_min_max(pos2(side.right() + 1.0, room.top()), room.max - vec2(1.0, 1.0));
        let (tab, way) = (self.control.tab, self.control.way);
        if tab == INSTANCES { self.follow_windows() }
        if tab == HISTORY && !self.control.history { self.control.history = true; self.load_history() }
        App::swapped(ui, Id::new("control swap"), way, pane, |ui| {
            Col::scroll(ui, pane, Id::new(("control", tab)), vec2(22.0, 14.0), 12.0, |col| match tab { INSTANCES => self.instances_tab(col), HISTORY => self.history_tab(col, pane), 2 => self.afk_tab(col), 3 => self.rejoin_tab(col), 4 => self.relaunch_tab(col), 5 => self.power_tab(col, false), 6 => self.discord_tab(col), SYNC => self.sync_tab(col), _ => self.watcher_tab(col) });
        })
    }

    fn instances_tab(&mut self, col: &mut Col) {
        let c = pal();
        let rows = self.control.rows.clone();
        let count = rows.as_ref().map_or(0, |rows| rows.len());
        let mut bar = Bar::new(col.next(38.0));
        if bar.end(col.ui, "close all", Btn::new("Close all", "stop").white()) { self.close_all() }
        if bar.end(col.ui, "minimize all", Btn::new("Minimize all", "minus")) { self.windows_do(vec![], "minimize") }
        if bar.end(col.ui, "grid", Btn::new("Grid", "grid").tip("Put all windows next to each other")) { self.call("instances.grid", json!({}), |app, n| { app.control.asked = 0.0; let n = n.as_u64().unwrap_or(0) as usize; if n > 0 { app.ok(plural(n, "window") + " arranged") } else { app.bad("No window to arrange") } }) }
        let timer = self.timer_button();
        if bar.end(col.ui, "close timer", timer) { self.close_timer(None) }
        let room = bar.room();
        // Between long buttons there is only room for the number.
        let fits = width(col.ui.painter(), "Open windows", outfit(17.0, 680)) <= room.width();
        let x = if fits { text_in(col.ui.painter(), room, "Open windows", outfit(17.0, 680), c.text) } else { room.left() - 9.0 };
        if count > 0 && x + 40.0 < room.right() { badge(col.ui.painter(), pos2(x + 9.0, room.center().y - 10.0), &count.to_string(), "", 60.0); }

        let r = col.next((count as f32 * 58.0 + 2.0).clamp(116.0, 408.0));
        table_back(col.ui.painter(), r);
        match rows.as_deref() {
            None => blank(col.ui, r, "shrink", "Loading"),
            Some([]) => blank(col.ui, r, "shrink", "Roblox is not running"),
            Some(rows) => {
                let mut act = None;
                Col::scroll(col.ui, r.shrink(1.0), Id::new("window rows"), Vec2::ZERO, 0.0, |col| for (i, w) in rows.iter().enumerate() {
                    let r = col.next(58.0);
                    if !r.intersects(col.ui.clip_rect()) { continue }
                    if let Some(n) = self.window_row(col.ui, r, w, i > 0) { act = Some((w.clone(), n)) }
                });
                if let Some((w, n)) = act { match n { 0 => self.window_menu(w), 1 => self.windows_do(vec![w.id], "close"), 2 => self.windows_do(vec![w.id], "minimize"), 3 => self.windows_do(vec![w.id], if w.away { "back" } else { "away" }), _ => self.windows_do(vec![w.id], "show") } }
            }
        }
        panel(self, col, "c1", |app, col| {
            app.toggle_row(col, "AccountControl", "AutoGrid", "Auto Arrange", "");
            app.size_rows(col);
            app.toggle_row(col, "General", "WindowNames", "Name in title", "");
            app.toggle_row(col, "AccountControl", "AutoMinimize", "Keep minimized", "");
            app.toggle_row(col, "AccountControl", "AutoCloseExcess", "Close over limit", "");
            app.opacity_row(col);
            app.number_row(col, "AccountControl", "MaximumInstances", "Window limit", 0.0, 100.0, 1.0, "0 = off");
            app.toggle_row(col, "AccountControl", "StartOnLaunch", "Show this page on start", "")
        })
    }
    /// One open window. Returns the number of the button that was clicked, counted from the right.
    fn window_row(&mut self, ui: &mut Ui, r: Rect, w: &Window, line: bool) -> Option<usize> {
        let c = pal();
        let p = ui.painter().clone();
        if line { p.hline(r.x_range(), r.top(), (1.0, rgba(0xffb4d01c))); }
        if ui.rect_contains_pointer(r) { p.rect_filled(r, 0.0, rgba(0xff95b914)); }
        let account = self.account(&w.account);
        let face = account.as_ref().and_then(|a| self.face(a)).or_else(|| art("Face"));
        avatar(&p, at(r.left() + 12.0, r.center().y - 18.0, 36.0, 36.0), face);
        let mut hit = None;
        let mut x = r.right() - 10.0;
        let buttons = [("dots", "More"), ("x", "Close"), ("minus", "Minimize"), ("layers", if w.away { "Bring back" } else { "Move to the background" }), ("maximize", "Show")];
        for (n, (icon, tip)) in buttons.into_iter().enumerate() { x -= 30.0; if Ic::new(icon, tip).on(n == 3 && w.away).show(ui, at(x, r.center().y - 15.0, 30.0, 30.0), Id::new(("window", w.id, n))) { hit = Some(n) } x -= 3.0 }
        let used = Rect::from_min_max(pos2(x - 80.0, r.top() + 10.0), pos2(x - 8.0, r.top() + 29.0));
        text_right(&p, used, &w.cpu.map_or("–".into(), |n| format!("{n:.1}% CPU")), outfit(12.5, 600), c.rose);
        text_right(&p, used.translate(vec2(0.0, 18.0)), &size(w.memory), outfit(12.0, 450), c.dim);

        let name = account.as_ref().map_or("Other account".into(), |a| self.name(a));
        let (doing, color) = w.doing();
        let (left, right) = (r.left() + 59.0, used.left() - 8.0);
        let mut chips: Vec<(String, &str, &str)> = vec![];
        if w.away { chips.push(("Background".into(), "twin", "Off the screen, but still running")) } else if w.minimized { chips.push(("Minimized".into(), "", "")) }
        if w.private { chips.push(("Private".into(), "", "In a private server")) }
        if !w.limit.is_empty() { chips.push((format!("Limit {}%", w.limit), "warn", "CPU limit")) }
        if let Some(n) = w.afk { chips.push((format!("AFK {n} min"), "good", "Next key press")) }
        let wide = width(&p, &name, outfit(14.0, 670)).min((right - left) * 0.6);
        let mut x = text_in(&p, Rect::from_min_max(pos2(left, r.top() + 9.0), pos2(left + wide + 1.0, r.top() + 29.0)), &own(&name), outfit(14.0, 670), c.text) + 8.0;
        for (text, kind, tip) in chips { if x + flag_width(ui, &text) > right { break } x += chip(ui, pos2(x, r.top() + 9.0), &text, kind, tip) + 5.0 }
        dot(&p, pos2(left + 4.0, r.top() + 39.0), color, false, 0.0);
        text_in(&p, Rect::from_min_max(pos2(left + 14.0, r.top() + 29.0), pos2(right, r.top() + 48.0)), &doing, outfit(12.0, 450), c.dim);
        hit
    }
    fn window_menu(&mut self, w: Window) {
        let account = self.account(&w.account);
        let others: Vec<String> = self.targets().iter().filter(|a| a.id != w.account).map(|a| a.id.clone()).collect();
        let mut o = vec![Opt::title(account.as_ref().map_or("Other account".into(), |a| own(&self.name(a))))];
        if matches!(w.state.as_str(), "playing" | "joining" | "lost") {
            if !others.is_empty() { let id = w.id; let n = others.len(); o.push(Opt::new(if n > 1 { format!("Send {n} accounts here") } else { format!("Send {} here", self.account(&others[0]).map(|a| self.name(&a)).unwrap_or_default()) }, "users").run(move |app| app.call("instances.join", json!({"window": id, "ids": others}), |app, v| app.report_launch(&v)))) }
            if !w.job.is_empty() { let job = w.job.clone(); o.push(Opt::new("Copy Job ID", "copy").run(move |app| { app.ctx.copy_text(job.clone()); app.ok("Copied") })) }
        }
        if w.outside { let (id, on) = (w.id, !w.follows); o.push(Opt::new(if on { "Apply Caliburn settings" } else { "Don't apply settings" }, if on { "check" } else { "x" }).run(move |app| app.follow_settings(id, on, false))) }
        if let Some(a) = account { o.push(Opt::new("Window settings", "settings").run(move |app| app.window_settings(vec![a.clone()]))) }
        if o.len() == 1 { return self.toast(super::layers::Toast::new("info", "This window belongs to no account in the list")) }
        self.point_menu(o)
    }

    pub fn afk_tab(&mut self, col: &mut Col) {
        let presses = self.setting("AntiAfk", "Way") != "rejoin";
        panel(self, col, "a1", |app, col| {
            app.toggle_row(col, "AntiAfk", "Enabled", "Anti-AFK", "");
            app.pick_row(col, "AntiAfk", "Way", "Method", &[("press", "Press a key", "clock"), ("rejoin", "Rejoin after kick", "refresh")])
        });
        if presses {
            panel(self, col, "a2", |app, col| {
                app.pick_row(col, "AntiAfk", "Key", "Key", &[("zoom", "Zoom", "search"), ("jump", "Jump", "up"), ("walk", "Walk", "move")]);
                app.number_row(col, "AntiAfk", "Minutes", "Interval", 3.0, 18.0, 1.0, "min");
                app.toggle_row(col, "AntiAfk", "Reset", "Reset character", "Every round: Esc, R, Enter");
                app.toggle_row(col, "AntiAfk", "NotFullScreen", "Pause Anti-AFK in full screen", "No key presses while a game or video is full screen");
                app.toggle_row(col, "AntiAfk", "LeaveFullScreen", "Press in exclusive full screen", "Minimizes your game for a moment, right before a kick");
                let r = row(col, "Test", "");
                if row_buttons(col, r, "press now", vec![Btn::new("Press now", "play")]).is_some() { app.call_ok("afk.now", json!({}), "The keys are pressed when you stop typing") }
            })
        }
        self.target_list(col, "afk", Who::Afk);
        let text = if self.control.afk_waits.is_empty() { if self.control.afk.is_empty() { String::new() } else { format!("Last press: {}", self.control.afk) } } else { self.control.afk_waits.clone() };
        note(col, &text)
    }

    /// The page in the settings. Whatever is under Performance there is not repeated here.
    pub fn away_tab(&mut self, col: &mut Col) { self.afk_tab(col); self.rejoin_tab(col) }
    /// How large the small windows are, in the grid and after Auto Minimize
    fn size_rows(&mut self, col: &mut Col) {
        self.pick_row(col, "AccountControl", "WindowSize", "Roblox window size", &[("Auto", "Auto", "spark"), ("Custom", "Custom", "edit")]);
        if self.setting("AccountControl", "WindowSize") == "Custom" { self.two_numbers(col, "AccountControl", "Width and height", [("WindowWidth", 200.0, 7680.0), ("WindowHeight", 150.0, 4320.0)], 10.0) }
    }
    fn opacity_row(&mut self, col: &mut Col) { self.slider_row(col, "AccountControl", "Opacity", "Window opacity", 20.0, 100.0, 5.0, |v| format!("{v}%"), false) }

    fn rejoin_tab(&mut self, col: &mut Col) {
        panel(self, col, "r1", |app, col| {
            app.toggle_row(col, "Rejoin", "Enabled", "Auto Rejoin", "");
            app.toggle_row(col, "Rejoin", "SameServer", "Same server", "");
            app.number_row(col, "Rejoin", "Wait", "Delay", 2.0, 3600.0, 1.0, "sec");
            let r = row(col, "Tries", "");
            let now = app.setting("Rejoin", "Tries").to_owned();
            let label = super::dialogs::tries(&now).iter().find(|o| o.value == now).map_or(String::new(), |o| o.label.clone());
            app.dd(col.ui, at(r.right() - 150.0, r.center().y - 17.0, 150.0, 34.0), Id::new("rejoin tries"), "refresh", &label.clone(), ROW, move |_| Menu {
                custom: true, search: Some(true), text: Some(label.clone()), accepts: Some(|text| text.trim().parse::<u32>().is_ok_and(|n| (1..=1000).contains(&n))),
                ..Menu::new(super::dialogs::tries(&now), now.clone(), |app, o| app.put("Rejoin", "Tries", o.value.trim()))
            })
        });
        self.target_list(col, "rejoin", Who::Rejoin);
        let text = self.control.rejoin.clone();
        note(col, &text)
    }

    /// `windows`: with what Account control has under Instances
    pub fn power_tab(&mut self, col: &mut Col, windows: bool) {
        panel(self, col, "p1", |app, col| {
            app.toggle_row(col, "AccountControl", "MinimizePicked", "Auto Minimize", "With efficiency mode");
            app.toggle_row(col, "AccountControl", "AutoMinimize", "Keep minimized", "");
            app.toggle_row(col, "Performance", "MuteBackground", "Mute in background", "");
            app.toggle_row(col, "Performance", "SavePower", "Efficiency mode in background", "");
            if windows { app.toggle_row(col, "AccountControl", "AutoGrid", "Auto Arrange", ""); app.size_rows(col); app.opacity_row(col) }
        });
        panel(self, col, "p2", |app, col| {
            let c = pal();
            let marked = app.picked(Who::Marked);
            if app.list_head(col, "limits", Who::Marked, Some(Btn::new("Edit selected", "edit").small())) { let all = app.accounts.iter().filter(|a| marked.contains(&a.id)).cloned().collect(); app.window_settings(all) }
            col.y += 4.0;
            let mut r = col.next(20.0);
            // The names keep their room in a small window.
            let tight = r.width() < 700.0;
            let (limit, start, small) = if tight { (100.0, 80.0, 80.0) } else { (118.0, 126.0, 106.0) };
            // "Default" is a long word in some languages.
            let fps = (width(col.ui.painter(), "Default", outfit(13.5, 560)) + 82.0).clamp(118.0, if tight { 128.0 } else { 180.0 });
            // Room for the scroll bar
            if app.shown_in(Who::Marked).len() > 8 { r.max.x -= 14.0 }
            let right = r.right();
            // How far the right side of each column is from the edge
            let (fps_at, start_at, small_at) = (limit + 10.0, limit + fps + 20.0, limit + fps + start + 26.0);
            for (text, end, wide) in [("CPU limit", 0.0, limit), ("FPS limit", fps_at, fps), ("Start in background", start_at, start), ("Auto Minimize", small_at, small)] {
                text_mid(col.ui.painter(), Rect::from_min_max(pos2(r.right() - end - wide, r.top()), pos2(r.right() - end, r.bottom())), text, outfit(12.0, 450), c.dim)
            }
            let faces = r.width() - small_at - small > 150.0;
            let all = app.shown_in(Who::Marked);
            let r = col.next((all.len() as f32 * 44.0).clamp(44.0, 352.0));
            Col::scroll(col.ui, r, Id::new("limits"), Vec2::ZERO, 0.0, |col| for a in &all {
                let mut r = col.next(44.0);
                if !r.intersects(col.ui.clip_rect()) { continue }
                r.max.x = right;
                let p = col.ui.painter().clone();
                p.hline(r.x_range(), r.top(), (1.0, rgba(0xffe6f30f)));
                // The name belongs to the tick.
                let (room, key, on) = (Rect::from_min_max(r.min, pos2(r.right() - small_at - small - 8.0, r.bottom())), Id::new(("marked", &a.id)), marked.contains(&a.id));
                let resp = col.ui.interact(room, key, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                hot(&resp);
                moved(col.ui, pos2(r.left() + 8.5, r.center().y), press_scale(&resp, 1.0, 0.7), Vec2::ZERO, |ui| check_mark(ui.painter(), at(r.left(), r.center().y - 8.5, 17.0, 17.0), key, on));
                if resp.clicked() { sound::play("switch", if on { 0.88 } else { 1.12 }); if !app.control.marked.remove(&a.id) { app.control.marked.insert(a.id.clone()); } }
                if faces { let face = app.face(a); avatar(&p, at(r.left() + 27.0, r.center().y - 14.0, 28.0, 28.0), face) }
                text_in(&p, Rect::from_min_max(pos2(r.left() + if faces { 65.0 } else { 27.0 }, r.top()), room.max), &own(&app.name(a)), outfit(14.0, 560), c.text);
                let on = app.does(&MINIMIZE, a);
                if toggle(col.ui, pos2(r.right() - small_at - small / 2.0, r.center().y), Id::new(("minimize", &a.id)), on) { app.set_own(&MINIMIZE, vec![a.id.clone()], !on) }
                if toggle(col.ui, pos2(r.right() - start_at - start / 2.0, r.center().y), Id::new(("start away", &a.id)), a.start_away) { app.window_value(a, "startAway", json!(!a.start_away)) }
                let shown = |options: Vec<Opt>, now: &str| options.into_iter().find(|o| o.value == now).map_or(String::new(), |o| o.label);
                let now = if a.fps.is_empty() { "0".to_owned() } else { a.fps.clone() };
                let label = shown(super::dialogs::frames(&a.fps), &now);
                let who = a.clone();
                app.dd(col.ui, at(r.right() - fps_at - fps, r.center().y - 16.0, fps, 32.0), Id::new(("fps", &a.id)), "pulse", &label.clone(), ROW, move |_| { let who = who.clone(); Menu { custom: true, search: Some(true), text: Some(label.clone()), ..Menu::new(super::dialogs::frames(&who.fps), now.clone(), move |app, o| { app.window_value(&who, "fps", json!(o.value)); if who.running() { app.toast(Toast::new("info", super::dialogs::FPS_LATER)) } }) } });
                let now = if a.limit.is_empty() { "0".to_owned() } else { a.limit.clone() };
                let label = shown(super::dialogs::limits(&a.limit), &now);
                let who = a.clone();
                app.dd(col.ui, at(r.right() - limit, r.center().y - 16.0, limit, 32.0), Id::new(("limit", &a.id)), "gauge", &label.clone(), ROW, move |_| { let who = who.clone(); Menu { custom: true, search: Some(true), text: Some(label.clone()), ..Menu::new(super::dialogs::limits(&who.limit), now.clone(), move |app, o| app.window_value(&who, "limit", json!(o.value))) } });
            });
        })
    }
    fn window_value(&mut self, a: &Account, name: &str, value: Value) { self.tell("accounts.window", json!({"ids": [a.id], "values": {name: value}})) }

    fn discord_tab(&mut self, col: &mut Col) {
        panel(self, col, "d1", |app, col| {
            let r = row(col, "Webhook", "Channel settings > Integrations");
            let saved = app.setting("Discord", "Webhook").to_owned();
            if let Some(link) = app.row_text(col, r, Id::new("webhook"), &saved, "Paste the link", true) {
                app.call("discord.set", json!({"link": link}), move |app, v| {
                    if !app.settings["Discord"].is_object() { app.settings["Discord"] = json!({}) }
                    app.settings["Discord"]["Webhook"] = json!(v.as_str().unwrap_or(""));
                    app.ok(if link.is_empty() { "Webhook removed" } else { "Webhook saved" })
                })
            }
            let r = row(col, "Test", "");
            if row_buttons(col, r, "discord test", vec![Btn::new("Send", "play").off(saved.is_empty())]).is_some() { app.call_ok("discord.test", json!({}), "Sent") }
        });
        panels(self, col, |app, col| panel(app, col, "d2", |app, col| {
            head(col, "bell", "Messages");
            for (name, label) in [("Joined", "Joined"), ("Lost", "Disconnected"), ("Rejoined", "Rejoined"), ("Failed", "Rejoin failed"), ("Opened", "Roblox opened"), ("Closed", "Roblox closed")] { app.toggle_row(col, "Discord", name, label, "") }
        }), |app, col| panel(app, col, "d3", |app, col| {
            head(col, "clock", "Reports");
            app.toggle_row(col, "Discord", "Report", "Status", "");
            app.toggle_row(col, "Discord", "Pictures", "Screenshots", "");
            app.number_row(col, "Discord", "Minutes", "Every", 1.0, 10_080.0, 5.0, "min");
            let r = row(col, "Send now", "");
            let none = app.setting("Discord", "Webhook").is_empty();
            if row_buttons(col, r, "discord report", vec![Btn::new("Send", "play").off(none)]).is_some() { app.call_ok("discord.report", json!({}), "Sent") }
        }))
    }

    /// A few choices next to each other at the end of a row.
    pub fn pick_row(&mut self, col: &mut Col, section: &str, name: &str, label: &str, choices: &[(&'static str, &'static str, &'static str)]) {
        let r = row(col, label, "");
        let items: Vec<(&str, &'static str)> = choices.iter().map(|x| (x.1, x.2)).collect();
        let now = choices.iter().position(|x| x.0 == self.setting(section, name)).unwrap_or(0);
        let w = seg_width(col.ui, &items);
        if let Some(i) = seg(col.ui, at(r.right() - w, r.center().y - 17.0, w, 34.0), Id::new(("pick", section, name)), &items, now, Tabs::Small) { self.put(section, name, choices[i].0) }
    }

    /// What is selected in the list is also ticked on the page Performance when it opens.
    pub fn mark_selected(&mut self) { if !matches!(self.top(), Some(Layer::Sheet(Sheet::Control | Sheet::Settings))) { self.control.marked = self.checked.clone(); self.control.only.clear() } }
    fn picked(&self, who: Who) -> HashSet<String> {
        match who { Who::Marked => self.control.marked.clone(), Who::Sync | Who::Relaunch => self.setting("AccountControl", list_of(who)).split(',').filter(|x| !x.is_empty()).map(str::to_owned).collect(), Who::Afk => self.accounts.iter().filter(|a| !a.no_afk).map(|a| a.id.clone()).collect(), Who::Clips => self.accounts.iter().filter(|a| !a.no_clips).map(|a| a.id.clone()).collect(), Who::Rejoin => self.accounts.iter().filter(|a| a.rejoin).map(|a| a.id.clone()).collect() }
    }
    fn pick(&mut self, who: Who, ids: HashSet<String>) {
        let name = match who { Who::Marked => { self.control.marked = ids; return } Who::Sync | Who::Relaunch => { let mut ids: Vec<String> = ids.into_iter().collect(); ids.sort(); return self.put("AccountControl", list_of(who), ids.join(",")) }, Who::Afk => "noAfk", Who::Clips => "noClips", Who::Rejoin => "rejoin" };
        let leaves = matches!(who, Who::Afk | Who::Clips);
        let before = self.picked(who);
        let more = ids.difference(&before).next().is_some();
        for (value, changed) in [(leaves, before.difference(&ids).cloned().collect::<Vec<_>>()), (!leaves, ids.difference(&before).cloned().collect())] { if !changed.is_empty() { self.tell("accounts.window", json!({"ids": changed, "values": {name: value}})) } }
        if who == Who::Rejoin && more { self.put("Rejoin", "Enabled", true) }
    }
    /// The head of a list of accounts. Picking works the same on every page. Returns whether the additional button was pressed.
    fn list_head(&mut self, col: &mut Col, id: &'static str, who: Who, more: Option<Btn>) -> bool {
        let (picked, shown) = (self.picked(who), self.shown_in(who));
        let n = self.accounts.iter().filter(|a| picked.contains(&a.id)).count();
        let mut bar = Bar::new(col.next(34.0));
        // Above the ticks of the list
        let left = bar.take_start(if who == Who::Marked { 18.0 } else { 28.0 });
        let all = !shown.is_empty() && shown.iter().all(|a| picked.contains(&a.id));
        if check(col.ui, at(left.right() - 18.0, left.center().y - 8.5, 17.0, 17.0), Id::new((id, "all")), all).on_hover_text(tr("Select all")).clicked() { sound::play("switch", if all { 0.88 } else { 1.12 }); self.pick_shown(who) }
        let only = self.only(who);
        let label = match only { "" => "All groups".to_owned(), SELECTED => "Selected in the list".to_owned(), name => own(&super::accounts::group_label(name)) };
        let wide = if col.w < 600.0 { 178.0 } else { 214.0 };
        self.dd(col.ui, bar.take_end(wide), Id::new((id, "groups")), "folder", &label, ROW, move |app| app.group_filter(who));
        let hit = more.is_some_and(|b| bar.end(col.ui, (id, "more"), b.off(n == 0)));
        let room = bar.room();
        let x = text_in(col.ui.painter(), room, "Accounts", outfit(15.0, 670), pal().rose);
        // Long words in a small window leave no room for the number.
        let n = n.to_string();
        if x + 8.0 + badge_width(col.ui.painter(), &n) <= room.right() { badge(col.ui.painter(), pos2(x + 8.0, room.center().y - 10.0), &n, "", 60.0); }
        hit
    }
    /// The group a list shows, or nothing for everyone. Also when nobody is left in it.
    fn only(&self, who: Who) -> &str { if self.accounts.iter().any(|a| self.fits(who, a)) { self.control.only.get(&who).map_or("", String::as_str) } else { "" } }
    fn fits(&self, who: Who, a: &Account) -> bool { match self.control.only.get(&who).map_or("", String::as_str) { "" => true, SELECTED => self.checked.contains(&a.id), name => a.group == name } }
    fn shown_in(&self, who: Who) -> Vec<Rc<Account>> { let all = self.only(who).is_empty(); self.accounts.iter().filter(|a| all || self.fits(who, a)).cloned().collect() }
    /// Ticks everyone a list shows, or nobody of them when all of them are ticked.
    fn pick_shown(&mut self, who: Who) {
        let (mut next, shown) = (self.picked(who), self.shown_in(who));
        let all = shown.iter().all(|a| next.contains(&a.id));
        for a in shown { if all { next.remove(&a.id); } else { next.insert(a.id.clone()); } }
        self.pick(who, next)
    }
    fn group_filter(&self, who: Who) -> Menu {
        let mut options = vec![Opt::new("All groups", "folder").count(self.accounts.len())];
        options.extend(self.group_names().into_iter().filter_map(|name| { let n = self.accounts.iter().filter(|a| a.group == name).count(); (n > 0).then(|| Opt::new(super::accounts::group_label(&name), "folder").mine().count(n).value(name)) }));
        let selected = self.accounts.iter().filter(|a| self.checked.contains(&a.id)).count();
        if selected > 0 { options.extend([Opt::line(), Opt::new("Selected in the list", "check").count(selected).value(SELECTED)]) }
        Menu { width: 250.0, ..Menu::new(options, self.only(who), move |app, o| { app.control.only.insert(who, o.value.clone()); }) }
    }
    /// The accounts something counts for.
    pub fn target_list(&mut self, col: &mut Col, id: &'static str, who: Who) {
        panel(self, col, id, |app, col| {
            let c = pal();
            let picked = app.picked(who);
            app.list_head(col, id, who, None);
            col.y += 9.0;
            let n = ((col.w + 8.0) / 178.0).floor().max(1.0) as usize;
            let w = (col.w - 8.0 * (n as f32 - 1.0)) / n as f32;
            let all = app.shown_in(who);
            let r = col.next((all.len().div_ceil(n) as f32 * 48.0 - 8.0).clamp(0.0, 210.0));
            col.y += 6.0;
            Col::scroll(col.ui, r, Id::new(("targets", id)), Vec2::ZERO, 0.0, |inner| {
                let (x0, y0) = (inner.x, inner.y);
                for (i, a) in all.iter().enumerate() {
                    let r = at(x0 + (i % n) as f32 * (w + 8.0), y0 + (i / n) as f32 * 48.0, w, 40.0);
                    if !r.intersects(inner.ui.clip_rect()) { continue }
                    let on = picked.contains(&a.id);
                    let key = Id::new(("target", id, &a.id));
                    let resp = inner.ui.interact(r, key, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                    hot(&resp);
                    let s = press_scale(&resp, 1.0, 0.95);
                    let (t, was) = (motion::on(key.with("lit"), on), motion::on(key.with("was"), resp.hovered()));
                    let face = app.face(a);
                    let name = app.name(a);
                    moved(inner.ui, r.center(), s, Vec2::ZERO, |ui| {
                        let p = ui.painter();
                        p.rect_filled(r, 11.0, mix(rgb(0x1a121c), rgb(0x482839), t));
                        border(p, r, 11.0, 1.0, mix(mix(c.edge, rgba(0xff9dc290), was), rgba(0xff95b9a0), t));
                        check_mark(p, at(r.left() + 10.0, r.center().y - 8.5, 17.0, 17.0), key, on);
                        avatar(p, at(r.left() + 35.0, r.center().y - 13.0, 26.0, 26.0), face);
                        text_in(p, Rect::from_min_max(pos2(r.left() + 69.0, r.top()), pos2(r.right() - 9.0, r.bottom())), &own(&name), outfit(13.5, 560), c.text);
                    });
                    if resp.clicked() { sound::play("switch", if on { 0.88 } else { 1.12 }); let mut next = picked.clone(); if !next.remove(&a.id) { next.insert(a.id.clone()); } app.pick(who, next) }
                }
                inner.y = y0 + all.len().div_ceil(n) as f32 * 48.0 - 8.0
            });
        })
    }

    fn sync_tab(&mut self, col: &mut Col) {
        panel(self, col, "c2", |app, col| {
            let r = row(col, "Main account", "");
            let source = app.account(app.setting("AccountControl", "SyncSource"));
            let label = source.map_or("Pick an account".into(), |a| app.name(&a));
            app.dd(col.ui, at(r.right() - 260.0, r.center().y - 17.0, 260.0, 34.0), Id::new("sync source"), "user", &label, ROW, |app| {
                let options = app.accounts.iter().map(|a| Opt::new(app.name(a), "user").note(if app.control.live.contains(&a.id) { "In a server now".into() } else if a.presence == 2 { if a.playing.is_empty() { "In game".into() } else { a.playing.clone() } } else { String::new() }).image(app.faces.get(&a.id).cloned().unwrap_or_default()).value(a.id.clone())).collect();
                Menu { search: Some(true), ..Menu::new(options, app.setting("AccountControl", "SyncSource"), |app, o| { app.put("AccountControl", "SyncSource", &o.value); app.live_sources() }) }
            });
            app.toggle_row(col, "AccountControl", "PersistenceFollow", "Follow server changes", "")
        });
        self.target_list(col, "sync", Who::Sync);
        let mut bar = Bar::new(col.next(38.0));
        if bar.end(col.ui, "sync now", Btn::new("Join its server", "play").pink()) { self.call("control.join", json!({}), |app, v| app.report_launch(&v)) }
        text_in(col.ui.painter(), bar.room(), &self.control.status, outfit(12.5, 450), pal().dim);
    }

    fn relaunch_tab(&mut self, col: &mut Col) {
        panel(self, col, "c3", |app, col| {
            app.toggle_row(col, "AccountControl", "AutoRelaunch", "Auto Relaunch", "");
            let r = row(col, "Place ID", "");
            let saved = app.setting("AccountControl", "RelaunchPlaceId").to_owned();
            if let Some(typed) = app.row_text(col, r, Id::new("relaunch place"), &saved, "Place ID or link", false) {
                let id = super::inspector::place_in(&typed);
                app.put("AccountControl", "RelaunchPlaceId", if id.is_empty() { typed } else { id })
            }
            let r = row(col, "Job ID or private server", "");
            app.relaunch_box(col.ui, at(r.right() - 260.0, r.center().y - 17.0, 260.0, 34.0));
            app.number_row(col, "AccountControl", "RelaunchWait", "Delay", 5.0, 3600.0, 5.0, "sec");
            app.number_row(col, "AccountControl", "RelaunchDelay", "Retry delay", 10.0, 3600.0, 5.0, "sec")
        });
        self.target_list(col, "relaunch", Who::Relaunch);
        let r = col.next(24.0);
        text_in(col.ui.painter(), r, &self.control.relaunch, outfit(12.5, 450), pal().dim);
    }

    fn watcher_tab(&mut self, col: &mut Col) {
        self.follow_handle();
        panel(self, col, "w1", |app, col| {
            app.toggle_row(col, "Watcher", "Enabled", "Watcher", "");
            app.toggle_row(col, "Watcher", "IgnoreExistingProcesses", "Ignore open windows", "");
            app.toggle_row(col, "Watcher", "SaveWindowPositions", "Save positions", "")
        });
        panels(self, col, |app, col| panel(app, col, "w2", |app, col| {
            head(col, "x", "Close a window when");
            app.toggle_row(col, "Watcher", "ExitOnBeta", "Home menu", "");
            app.toggle_row(col, "Watcher", "VerifyDataModel", "Ignore teleports", "");
            app.toggle_row(col, "Watcher", "ExitIfNoConnection", "No connection", "");
            app.number_row(col, "Watcher", "NoConnectionTimeout", "After", 1.0, 100_000.0, 5.0, "sec")
        }), |app, col| panel(app, col, "w3", |app, col| {
            head(col, "x", "Or when");
            app.toggle_row(col, "Watcher", "CloseRbxMemory", "Low memory", "");
            app.number_row(col, "Watcher", "MemoryLowValue", "Less than", 1.0, 100_000.0, 50.0, "MB");
            app.toggle_row(col, "Watcher", "CloseRbxWindowTitle", "Other title", "");
            app.text_row(col, "Watcher", "ExpectedWindowTitle", "Expected title", "", false)
        }));
        panel(self, col, "w4", |app, col| {
            app.number_row(col, "Watcher", "ScanInterval", "Check windows", 1.0, 3600.0, 1.0, "sec");
            app.number_row(col, "Watcher", "ReadInterval", "Read logs", 50.0, 60_000.0, 50.0, "ms");
            let r = row(col, "Roblox logs", "");
            if row_buttons(col, r, "logs", vec![Btn::new("Open", "folder")]).is_some() { app.call("watcher.logs", json!({}), |app, v| if let Some(n) = v.as_u64().filter(|n| *n > 0) { app.ok(format!("{} opened", plural(n as usize, "log"))) }) }
            let missing = app.control.handle == "missing";
            let r = row(col, "Handle by Sysinternals", if app.control.handle == "ready" { "Installed" } else { "" });
            if (missing || app.control.handle == "terms") && row_buttons(col, r, "handle", vec![if missing { Btn::new("Download", "link") } else { Btn::new("Terms", "note") }]).is_some() {
                app.call("watcher.handle", json!({"open": true}), move |app, _| if missing { app.toast(super::layers::Toast::new("info", "Unzip Handle into the folder that opened")) })
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{super::app::{check::{app, settle}, *}, *};

    /// A right click on a group in the list
    #[test]
    fn selecting_a_group() {
        let (mut app, _) = app(|_, _, _| Ok(Value::Null));
        let account = |id: &str, group: &str, fav| Rc::new(Account { id: id.into(), group: group.into(), fav, ..Default::default() });
        app.accounts = vec![account("1", "Farm", true), account("2", "Farm", false), account("3", "Default", false)];
        app.checked = ["1".to_owned(), "3".to_owned()].into();
        let click = |app: &mut App| { app.group_menu("Farm"); let shown = app.menu.take().unwrap().shown; assert_eq!(shown.len(), 1); shown[0].run.as_ref().unwrap()(app); shown[0].label.clone() };
        let checked = |app: &App| { let mut ids: Vec<String> = app.checked.iter().cloned().collect(); ids.sort(); ids.join(",") };
        assert_eq!((click(&mut app).as_str(), checked(&app).as_str()), ("Select Group", "1,2,3"), "the rest of the group too, others stay");
        assert_eq!((click(&mut app).as_str(), checked(&app).as_str()), ("Deselect Group", "3"), "only this group");
        app.closed.insert("Farm".into());
        assert_eq!((click(&mut app).as_str(), checked(&app).as_str()), ("Select Group", "1,2,3"), "also when it is folded");
        app.checked.clear();
        app.stars = true;
        assert_eq!((click(&mut app).as_str(), checked(&app).as_str()), ("Select Group", "1"), "nobody the list does not show");
    }

    /// The groups on every page with a list of accounts
    #[test]
    fn picking_by_group() {
        let (mut app, asked) = app(|_, _, _| Ok(Value::Null));
        let account = |id: &str, group: &str| Rc::new(Account { id: id.into(), group: group.into(), ..Default::default() });
        app.accounts = vec![account("1", "Farm"), account("2", "Farm"), account("3", "Default")];
        app.groups = vec!["Farm".into(), "Empty".into()];
        app.settings = json!({"AccountControl": {"RelaunchTargets": "3"}});
        let show = |app: &mut App, who: Who, label: &str| { let menu = app.group_filter(who); let entry = menu.options.iter().find(|o| o.label == label).unwrap(); menu.pick.as_ref().unwrap()(app, entry) };
        let sorted = |app: &App, who: Who| { let mut ids: Vec<String> = app.picked(who).into_iter().collect(); ids.sort(); ids.join(",") };
        let shown = |app: &App, who: Who| app.shown_in(who).iter().map(|a| a.id.clone()).collect::<Vec<_>>().join(",");

        let mut names: Vec<_> = app.group_filter(Who::Marked).options.iter().map(|o| (o.label.clone(), o.count.unwrap())).collect();
        names[1..].sort();
        assert_eq!(names, [("All groups".into(), 3), ("Default".into(), 1), ("Farm".into(), 2)], "an empty group is left out");
        assert_eq!(shown(&app, Who::Marked), "1,2,3");
        show(&mut app, Who::Marked, "Farm");
        assert_eq!((shown(&app, Who::Marked).as_str(), shown(&app, Who::Relaunch).as_str(), sorted(&app, Who::Marked).as_str()), ("1,2", "1,2,3", ""), "a group only changes what this list shows");
        app.pick_shown(Who::Marked);
        show(&mut app, Who::Marked, "Default");
        app.pick_shown(Who::Marked);
        assert_eq!(sorted(&app, Who::Marked), "1,2,3", "several groups after each other");
        app.pick_shown(Who::Marked);
        assert_eq!(sorted(&app, Who::Marked), "1,2", "only who is shown is taken out");

        show(&mut app, Who::Relaunch, "Farm");
        app.pick_shown(Who::Relaunch);
        assert_eq!(sorted(&app, Who::Relaunch), "1,2,3", "who is not shown stays picked");
        show(&mut app, Who::Rejoin, "Farm");
        app.pick_shown(Who::Rejoin);
        settle(&mut app);
        assert!(asked.lock().unwrap().iter().any(|(op, a)| op == "accounts.window" && a["values"]["rejoin"] == true && a["ids"].as_array().unwrap().len() == 2), "everyone of the group");
        app.accounts.remove(2);
        assert_eq!((app.only(Who::Marked), shown(&app, Who::Marked).as_str()), ("", "1,2"), "everyone again when nobody is left in the group");

        // What is selected in the list
        app.checked = ["2".to_owned()].into();
        app.open_control(Some(5));
        assert_eq!((sorted(&app, Who::Marked).as_str(), app.only(Who::Relaunch)), ("2", ""), "it is ticked from the start, and everyone is shown");
        show(&mut app, Who::Marked, "Selected in the list");
        assert_eq!(shown(&app, Who::Marked), "2");
        app.pick_shown(Who::Marked);
        assert_eq!((sorted(&app, Who::Marked).as_str(), app.checked.len()), ("", 1), "ticks on a page do not change the list");
    }
}
