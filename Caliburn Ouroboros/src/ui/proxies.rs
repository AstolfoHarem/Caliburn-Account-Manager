//! The user's proxies, and free ones from public lists.
use super::{app::{App, flag, int, list, text, thousands}, kit::*, layers::{Dialog, Field, Layer, Sheet, Toast}, menu::{BIG, Menu, Opt}, motion, paint::*, servers::{Bar, table_back}};
use egui::{Id, Rect, Sense, Ui, pos2, vec2};
use serde_json::{Value, json};
use std::{collections::{BTreeMap, HashMap, HashSet}, rc::Rc};

const TABS: [(&str, &str); 2] = [("My proxies", "list"), ("Find proxies", "search")];
const MINE: usize = 0;
pub const FIND: usize = 1;
const HIGH: f32 = 46.0;

struct Row { id: String, kind: String, address: String, country: String, login: bool }
impl Row { fn read(v: &Value) -> Row { Row { id: text(v, "id"), kind: text(v, "type"), address: text(v, "address"), country: text(v, "country"), login: flag(v, "login") } } }
/// How long the answer took, or nothing when it does not work, and which test it was.
#[derive(Clone, Copy)]
struct Test { time: Option<i64>, number: usize }
/// What runs for a tab. `total` is 0 while the lists are loading.
struct Work { tab: usize, done: i64, total: i64 }

#[derive(Default)]
pub struct ProxyView {
    tab: usize, way: f32, only_working: bool, country: String, query: String, mine: Rc<Vec<Row>>, found: Rc<Vec<Row>>, names: HashMap<String, String>, here: String,
    tests: HashMap<String, Test>, shown: Rc<Vec<usize>>, /// The ones that are in the own list
    kept: Rc<HashSet<String>>, good: usize, bad: usize, /// Working ones in sight that are not in the own list
    new: usize, stale: bool, work: Option<Work>, serial: u64, /// Closing goes back to the settings
    back: bool,
}
impl ProxyView {
    fn rows(&self) -> Rc<Vec<Row>> { if self.tab == MINE { self.mine.clone() } else { self.found.clone() } }
    fn works(&self, row: &Row) -> Option<bool> { self.tests.get(&row.id).map(|test| test.time.is_some()) }
    /// Working ones first, then what was not tested yet, then the others. Only does something after a change.
    fn sort(&mut self) {
        if !std::mem::take(&mut self.stale) { return }
        let (rows, wanted, busy) = (self.rows(), self.query.trim().to_lowercase(), self.work.is_some());
        let fits = |row: &Row| {
            (!self.only_working || self.works(row) == Some(true)) && (self.tab == MINE || self.country.is_empty() || row.country == self.country)
                && (wanted.is_empty() || row.address.to_lowercase().contains(&wanted) || row.kind.to_lowercase().contains(&wanted) || self.names.get(&row.country).is_some_and(|name| name.to_lowercase().contains(&wanted)))
        };
        let mut shown: Vec<usize> = (0..rows.len()).filter(|i| fits(&rows[*i])).collect();
        // New ones go below the others while it runs, so nothing jumps away under the mouse. The fastest are on top once it is done.
        shown.sort_by_key(|i| match self.tests.get(&rows[*i].id) { Some(Test { time: Some(time), number }) => (0, if busy { *number as i64 } else { *time }), None => (1, 0), Some(_) => (2, 0) });
        self.new = shown.iter().filter(|i| self.works(&rows[**i]) == Some(true) && !self.kept.contains(&rows[**i].id)).count();
        self.good = rows.iter().filter(|row| self.works(row) == Some(true)).count();
        self.bad = rows.iter().filter(|row| self.works(row) == Some(false)).count();
        self.shown = Rc::new(shown)
    }
}

impl App {
    pub fn open_proxies(&mut self, tab: Option<usize>, back: bool) {
        self.proxies = ProxyView { tab: tab.unwrap_or(MINE), back, stale: true, serial: self.proxies.serial + 1, ..Default::default() };
        self.open_layer(Layer::Sheet(Sheet::Proxies));
        self.call("proxies.list", json!({}), move |app, v| {
            app.proxies.here = text(&v, "here");
            app.read_proxies(&v);
            if tab.is_none() && app.proxies.mine.is_empty() { app.proxies.tab = FIND }
        })
    }
    fn read_proxies(&mut self, v: &Value) {
        let mine: Vec<Row> = list(&v["saved"]).iter().map(Row::read).collect();
        self.proxies.kept = Rc::new(mine.iter().map(|row| row.id.clone()).collect());
        (self.proxies.mine, self.proxies.stale) = (Rc::new(mine), true)
    }
    /// The window is gone: the search ends and what it found is forgotten.
    pub fn leave_proxies(&mut self) {
        self.proxies = ProxyView { serial: self.proxies.serial + 1, ..Default::default() };
        self.tell("proxies.close", json!({}))
    }
    pub fn close_proxies(&mut self) { if self.proxies.back { self.open_settings(Some("Browser")) } else { self.close_layer(Layer::Sheet(Sheet::Proxies)) } }

    pub fn proxies_news(&mut self, v: Value) {
        let view = &mut self.proxies;
        let Some(work) = &mut view.work else { return };
        if v["found"].is_array() {
            view.found = Rc::new(list(&v["found"]).iter().map(Row::read).collect());
            view.names = v["countries"].as_object().into_iter().flatten().map(|(code, name)| (code.clone(), name.as_str().unwrap_or(code).to_owned())).collect();
            work.total = view.found.len() as i64;
            motion::start(Id::new("proxies in"))
        }
        if v["tested"].is_array() {
            (work.done, work.total) = (int(&v, "done"), int(&v, "total"));
            for one in list(&v["tested"]) { let number = view.tests.len(); view.tests.insert(one[0].as_str().unwrap_or_default().to_owned(), Test { time: one[1].as_i64(), number }); }
        }
        view.stale = true
    }
    /// Starts the tests of the open tab.
    fn test_proxies(&mut self) {
        let view = &mut self.proxies;
        if view.tab == MINE && view.mine.is_empty() { return self.bad("No proxies yet") }
        view.serial += 1;
        let (serial, tab, rows) = (view.serial, view.tab, view.rows());
        for row in rows.iter() { view.tests.remove(&row.id); }
        if tab == FIND { (view.found, view.country) = (Rc::default(), String::new()) }
        (view.work, view.stale) = (Some(Work { tab, done: 0, total: if tab == MINE { rows.len() as i64 } else { 0 } }), true);
        self.ask(if tab == MINE { "proxies.check" } else { "proxies.find" }, json!({}), move |app, v| {
            if app.proxies.serial != serial { return }
            (app.proxies.work, app.proxies.stale) = (None, true);
            match v {
                Ok(v) => { let n = int(&v, "working"); if n > 0 { app.ok(format!("{} working", thousands(n))) } else { app.toast(Toast::new("info", "No proxy works")) } }
                Err(e) => if !e.is_empty() { app.bad(&e) },
            }
        })
    }
    fn stop_proxies(&mut self) {
        let view = &mut self.proxies;
        view.serial += 1;
        (view.work, view.stale) = (None, true);
        self.tell("proxies.stop", json!({}))
    }
    fn keep_proxies(&mut self, op: &str, ids: Vec<String>, done: impl FnOnce(&mut App) + 'static) { self.call(op, json!({"ids": ids}), move |app, v| { app.read_proxies(&v); done(app) }) }
    fn add_proxies(&mut self) {
        self.modal(Dialog::new("Add proxies", "Proxies").wide().field(Field::new("Proxies, one per line", "text", "").area().need().max(1_000_000).code().tall().hint("socks5://1.2.3.4:1080")).submit("Add", |app, form| {
            let serial = form.serial;
            app.dialog_busy(true);
            app.ask("proxies.add", json!({"text": form.get("text")}), move |app, v| match v {
                Err(e) => { app.form_error(e); }
                Ok(v) => {
                    app.finish_dialog(serial);
                    app.read_proxies(&v);
                    let (added, wrong) = (int(&v, "added"), int(&v, "wrong"));
                    if wrong > 0 { app.toast(Toast::new("warn", format!("{} added, {} not readable", thousands(added), thousands(wrong)))) } else { app.ok(format!("{} added", thousands(added))) }
                }
            });
            false
        }))
    }

    pub fn draw_proxies(&mut self, ui: &mut Ui, r: Rect) {
        self.proxies.sort();
        let view = &self.proxies;
        let working = view.good;
        let line_ = match &view.work { Some(work) if work.total == 0 => "Loading…".into(), Some(work) => format!("{} of {} tested", thousands(work.done), thousands(work.total)), None if working > 0 => format!("{} working", thousands(working as i64)), None => format!("{} saved", thousands(view.mine.len() as i64)) };
        let room = self.sheet_frame(ui, r, "Proxies", |_, ui, line| {
            mark(ui.painter(), pos2(line.left() + 9.0, line.center().y), "globe", 17.0, egui::Color32::WHITE);
            text_in(ui.painter(), Rect::from_min_max(pos2(line.left() + 27.0, line.top()), line.max), &line_, outfit(13.0, 500), egui::Color32::WHITE) - line.left()
        });
        let tabs = at(room.left() + 22.0, room.top() + 14.0, room.width() - 44.0, 44.0);
        if let Some(i) = seg(ui, tabs, Id::new("proxy tabs"), &TABS, self.proxies.tab, Tabs::Wide) && i != self.proxies.tab {
            self.proxies.way = if i > self.proxies.tab { 1.0 } else { -1.0 };
            (self.proxies.tab, self.proxies.stale) = (i, true);
            self.proxies.sort();
            motion::start(Id::new("proxy swap"))
        }
        let pane = Rect::from_min_max(pos2(room.left(), tabs.bottom()), room.max - vec2(0.0, 1.0));
        let way = self.proxies.way;
        App::swapped(ui, Id::new("proxy swap"), way, pane, |ui| self.proxy_tab(ui, Rect::from_min_max(pane.min + vec2(22.0, 14.0), pane.max - vec2(22.0, 20.0))))
    }

    fn proxy_tab(&mut self, ui: &mut Ui, r: Rect) {
        let c = pal();
        let tab = self.proxies.tab;
        let busy = self.proxies.work.is_some();
        let (good, bad) = (self.proxies.good, self.proxies.bad);

        let mut bar = Bar::new(at(r.left(), r.top(), r.width(), 38.0));
        if busy { if bar.end(ui, "stop proxies", Btn::new("Stop", "stop").white()) { self.stop_proxies() } }
        else if bar.end(ui, "test proxies", if tab == MINE { Btn::new("Check", "pulse") } else { Btn::new("Find", "search") }.pink()) { self.test_proxies() }
        if tab == MINE {
            if bar.end(ui, "add proxies", Btn::new("Add", "plus")) { self.add_proxies() }
            if bar.end(ui, "remove failed", Btn::new("Remove failed", "trash").off(bad == 0 || busy)) {
                let ids: Vec<String> = self.proxies.mine.iter().filter(|row| self.proxies.works(row) == Some(false)).map(|row| row.id.clone()).collect();
                self.confirm(Dialog::new("Remove failed", "Proxies").text(format!("Failed proxies: {}", thousands(ids.len() as i64))).danger(), "Remove", move |app| app.keep_proxies("proxies.remove", ids, |_| {}))
            }
        } else {
            if bar.end(ui, "add working", Btn::new("Add working", "plus").off(self.proxies.new == 0)) {
                // Only what the country and the search leave.
                let rows = self.proxies.found.clone();
                let ids: Vec<String> = self.proxies.shown.iter().map(|i| &rows[*i]).filter(|row| self.proxies.works(row) == Some(true)).map(|row| row.id.clone()).collect();
                let before = self.proxies.mine.len();
                self.keep_proxies("proxies.save", ids, move |app| { let n = app.proxies.mine.len().saturating_sub(before); app.ok(format!("{} added", thousands(n as i64))) })
            }
            let picked = &self.proxies.country;
            let label = if picked.is_empty() { "All countries".to_owned() } else { own(self.proxies.names.get(picked).unwrap_or(picked)) };
            let box_ = bar.take_end((r.width() * 0.22).clamp(140.0, 210.0));
            self.dd(ui, box_, Id::new("proxy country"), "pin", &label, BIG, |app| {
                let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
                for row in app.proxies.found.iter().filter(|row| !row.country.is_empty()) { *counts.entry(&row.country).or_default() += 1 }
                let mut options: Vec<Opt> = counts.iter().map(|(code, n)| Opt::new(app.proxies.names.get(*code).map_or(*code, |name| name), "").mine().count(*n).value(*code)).collect();
                options.sort_by_key(|o| (o.value != app.proxies.here, o.label.to_lowercase()));
                options.insert(0, Opt::new("All countries", "globe").count(app.proxies.found.len()));
                Menu::new(options, app.proxies.country.clone(), |app, o| { app.proxies.country = o.value.clone(); app.proxies.stale = true })
            });
        }
        let mut query = std::mem::take(&mut self.proxies.query);
        if Text::new("Search").icon("search").radius(11.0).max(60).show(ui, bar.room(), Id::new("proxy query"), &mut query).changed { self.proxies.stale = true }
        self.proxies.query = query;

        // How far it is
        let mut bar = Bar::new(at(r.left(), r.top() + 50.0, r.width(), 34.0));
        let items = [("All", ""), ("Working", "")];
        let w = seg_width(ui, &items);
        if let Some(i) = seg(ui, bar.take_end(w), Id::new("proxy show"), &items, self.proxies.only_working as usize, Tabs::Small) { self.proxies.only_working = i == 1; self.proxies.stale = true }
        let line = bar.room();
        let mut left = line.left();
        if let Some(work) = self.proxies.work.as_ref().filter(|work| work.tab == tab && work.total > 0) {
            let share = motion::glide(Id::new("proxy share"), work.done as f32 / work.total as f32, 0.3);
            meter(ui.painter(), at(left, line.center().y - 3.0, 190.0, 6.0), share);
            left += 204.0
        }
        let note = if good + bad > 0 { format!("{} working, {} failed", thousands(good as i64), thousands(bad as i64)) } else { String::new() };
        text_in(ui.painter(), Rect::from_min_max(pos2(left, line.top()), line.max), &note, outfit(12.5, 450), c.dim);

        // The table
        self.proxies.sort();
        let table = Rect::from_min_max(pos2(r.left(), r.top() + 96.0), r.max);
        let p = ui.painter().clone();
        table_back(&p, table);
        let narrow = table.width() < 760.0;
        let cols = |r: Rect| { let end = r.right() - 12.0; let status = end - if tab == MINE || narrow { 68.0 } else { 150.0 } - 104.0; let speed = status - 84.0; let country = speed - if narrow { 96.0 } else { 178.0 }; let kind = country - 84.0; (r.left() + 14.0, kind, country, speed, status, end) };
        let head = at(table.left() + 1.0, table.top() + 1.0, table.width() - 2.0, 32.0);
        p.with_clip_rect(head.intersect(p.clip_rect())).rect_filled(Rect::from_min_max(head.min, head.max + vec2(0.0, 20.0)), 13.0, rgb(0x241826));
        p.hline(head.x_range(), head.bottom() - 0.5, (1.0, rgba(0xffb4d01c)));
        let (x0, x1, x2, x3, x4, _) = cols(head);
        for (x, end, text) in [(x0, x1, "Address"), (x1, x2, "Type"), (x2, x3, "Country"), (x3, x4, "Speed"), (x4, x4 + 90.0, "Status")] { text_in(&p, at(x, head.top(), end - x - 6.0, 32.0), text, outfit(12.0, 560), c.dim); }
        let view = Rect::from_min_max(pos2(table.left() + 1.0, head.bottom()), table.max - vec2(1.0, 1.0));

        let (rows, shown) = (self.proxies.rows(), self.proxies.shown.clone());
        if shown.is_empty() {
            let loading = self.proxies.work.as_ref().is_some_and(|work| work.total == 0);
            return blank(ui, view, "globe", if loading { "Loading…" } else if !rows.is_empty() { "Nothing found" } else { "No proxies yet" })
        }
        let kept = self.proxies.kept.clone();
        let mut act: Option<(usize, u8)> = None;
        faded(ui, (motion::part(Id::new("proxies in"), 0.3) * 1.5).min(1.0), |ui| {
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(view).id_salt("proxy rows"));
            child.set_clip_rect(view.intersect(ui.clip_rect()));
            // Only the rows in sight are drawn.
            egui::ScrollArea::vertical().id_salt(("proxy rows", tab)).auto_shrink([false, false]).max_height(view.height()).show_rows(&mut child, HIGH, shown.len(), |ui, range| for i in range {
                let row = &rows[shown[i]];
                let (r, _) = ui.allocate_exact_size(vec2(view.width(), HIGH), Sense::hover());
                let p = ui.painter().clone();
                if ui.rect_contains_pointer(r) { gradient(&p, r, 0.0, 105.0, &[(0.0, rgba(0x612f4766)), (1.0, rgba(0x33192c80))]) }
                p.hline(r.x_range(), r.bottom() - 0.5, (1.0, rgba(0xffb4d01c)));
                let (x0, x1, x2, x3, x4, end) = cols(r);
                let font = outfit(13.5, 500);
                let id = Id::new(("proxy", &row.id));
                let mut left = x0;
                if row.login { mark(&p, pos2(left + 7.0, r.center().y), "lock", 14.0, c.pink); tooltip(ui, at(left, r.center().y - 9.0, 16.0, 18.0), "Has a login"); left += 21.0 }
                text_in(&p, at(left, r.top(), x1 - left - 8.0, HIGH), &own(&row.address), outfit(13.5, 600), c.text);
                badge(&p, pos2(x1, r.center().y - 10.0), &own(&row.kind), "", 78.0);
                text_in(&p, at(x2, r.top(), x3 - x2 - 8.0, HIGH), &if row.country.is_empty() { "—".into() } else if narrow { own(&row.country) } else { own(self.proxies.names.get(&row.country).unwrap_or(&row.country)) }, font.clone(), c.text);
                let test = self.proxies.tests.get(&row.id);
                text_in(&p, at(x3, r.top(), 80.0, HIGH), &test.and_then(|test| test.time).map_or("—".into(), |time| format!("{} ms", thousands(time))), font, c.text);
                let state = match test { Some(Test { time: Some(_), .. }) => ("Working", "good"), Some(_) => ("Failed", "bad"), None if self.proxies.work.as_ref().is_some_and(|work| work.tab == tab) => ("Testing", "wait"), None => ("Not tested", "") };
                chip(ui, pos2(x4, r.center().y - 9.5), state.0, state.1, "");
                let mut x = end;
                if tab == MINE { x -= 30.0; if Ic::new("trash", "Remove").show(ui, at(x, r.center().y - 15.0, 30.0, 30.0), id.with("remove")) { act = Some((shown[i], 1)) } } else {
                    let there = kept.contains(&row.id);
                    if narrow {
                        x -= 30.0;
                        let r = at(x, r.center().y - 15.0, 30.0, 30.0);
                        if there { mark(&p, r.center(), "check", 17.0, c.pink) } else if Ic::new("plus", "Add").show(ui, r, id.with("add")) { act = Some((shown[i], 0)) }
                    } else {
                    let b = if there { Btn::new("Added", "check").small().off(true) } else { Btn::new("Add", "plus").small().pink() };
                    let w = b.width(ui);
                    x -= w;
                    if b.show(ui, at(x, r.center().y - 16.0, w, 32.0), id.with("add")) { act = Some((shown[i], 0)) }
                    }
                }
                x -= 34.0;
                if Ic::new("copy", "Copy").show(ui, at(x, r.center().y - 15.0, 30.0, 30.0), id.with("copy")) { act = Some((shown[i], 2)) }
            });
        });
        let Some((i, what)) = act else { return };
        let (ids, address) = (vec![rows[i].id.clone()], own(&rows[i].address));
        match what {
            0 => self.keep_proxies("proxies.save", ids, |app| app.ok("Added")),
            // A login can't be found again, so it is asked for.
            1 if rows[i].login => self.confirm(Dialog::new("Remove proxy", "Proxies").text(address).danger(), "Remove", move |app| app.keep_proxies("proxies.remove", ids, |_| {})),
            1 => self.keep_proxies("proxies.remove", ids, |_| {}),
            _ => self.call_ok("proxies.copy", json!({"ids": ids}), "Copied"),
        }
    }
}
