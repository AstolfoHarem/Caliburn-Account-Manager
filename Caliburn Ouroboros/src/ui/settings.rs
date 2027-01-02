//! Settings. A row changes its setting right away.
use super::{app::*, kit::*, lang, layers::{Col, Dialog, Field, Layer, Sheet, Toast, label_text, warn_box}, menu::Opt, motion, paint::*, sound};
use egui::{Color32, CursorIcon, Id, Rect, Sense, Ui, Vec2, pos2, vec2};
use serde_json::{Value, json};
use std::collections::HashSet;

/// Marks a row the search opened.
pub const FOUND: &str = "found row";
/// "Clipping" is only there with its add-on.
pub const TABS: [(&str, &str); 13] = [("General", "gear"), ("Launch", "play"), ("AFK", "clock"), ("Performance", "bolt"), ("Browser", "globe"), ("Look", "palette"), ("Language", "chat"), ("Sounds", "sound"), ("Security", "lock"), ("Add Ons", "puzzle"), ("Clipping", "video"), ("Developer", "code"), ("About", "info")];

#[derive(Clone)]
struct Browser { id: String, name: String, note: String, ready: bool, extras: bool }
#[derive(Default)]
pub struct SettingsView { pub leaving: HashSet<Layer>, tab: usize, way: f32, browsers: Option<Vec<Browser>>, browser: String, pub startup: bool, version: Option<String>, pub update: Option<Value>, color: usize }

/// A box around rows. It finds out its own height.
pub fn panel(app: &mut App, col: &mut Col, id: impl std::hash::Hash + std::fmt::Debug, draw: impl FnOnce(&mut App, &mut Col)) {
    let id = Id::new(("panel", id));
    let ctx = col.ui.ctx().clone();
    let high = ctx.data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0);
    let c = pal();
    let r = at(col.x, col.y, col.w, high);
    if high > 0.0 { gradient(col.ui.painter(), r, 15.0, 119.0, &[(0.0, c.panel_a), (1.0, c.panel_b)]); border(col.ui.painter(), r, 15.0, 1.0, c.edge) }
    let before = (col.x, col.w, col.gap, col.line);
    (col.x, col.w, col.gap, col.line) = (col.x + 15.0, col.w - 30.0, 0.0, false);
    col.y += 8.0;
    draw(app, col);
    let used = col.y + 8.0 - r.top();
    (col.x, col.w, col.gap, col.line) = before;
    col.y = r.top() + used + col.gap;
    if (used - high).abs() > 0.5 { ctx.data_mut(|d| d.insert_temp(id, used)); ctx.request_repaint() }
}
/// Two boxes next to each other, or below each other when it is narrow.
pub fn panels(app: &mut App, col: &mut Col, left: impl FnOnce(&mut App, &mut Col), right: impl FnOnce(&mut App, &mut Col)) {
    if app.ctx.content_rect().width() <= 985.0 { left(app, col); return right(app, col) }
    let (x, y, w) = (col.x, col.y, col.w);
    col.w = (w - 12.0) / 2.0;
    left(app, col);
    let end = col.y;
    (col.x, col.y) = (x + col.w + 12.0, y);
    right(app, col);
    (col.x, col.w, col.y) = (x, w, col.y.max(end));
}
/// The darker strip on the left of a sheet, for its tabs.
pub fn side_back(ui: &Ui, room: Rect) -> Rect {
    let side = Rect::from_min_size(room.min, vec2(196.0, room.height()));
    ui.painter().with_clip_rect(side.intersect(ui.clip_rect())).rect_filled(Rect::from_min_max(side.min - vec2(0.0, 30.0), side.max + vec2(30.0, -1.0)), 23.0, rgba(0x0f0912a8));
    ui.painter().vline(side.right(), side.y_range(), (1.0, pal().edge));
    side
}
/// The text of a row. Returns the whole row; controls go to its right side.
pub fn row(col: &mut Col, label: &str, note: &str) -> Rect {
    let r = col.next(if note.is_empty() { 38.0 } else { 49.0 });
    if col.line { col.ui.painter().hline(r.x_range(), r.top(), (1.0, rgba(0xffe6f30f))); }
    col.line = true;
    let t = motion::part(Id::new((FOUND, label)), 2.0);
    if t < 1.0 {
        if t < 0.3 { col.ui.scroll_to_rect(r, Some(egui::Align::Center)) }
        col.ui.painter().rect_filled(r.expand2(vec2(10.0, -1.0)), 9.0, fade(rgba(0xff95b95c), (1.0 - t).min(t * 8.0).min(1.0)));
    }
    let p = col.ui.painter();
    let room = Rect::from_min_max(r.min, pos2(r.right() - 130.0, r.bottom()));
    if note.is_empty() { label_text(p, room, label, 14.0) } else {
        label_text(p, at(r.left(), r.top() + 7.0, room.width(), 19.0), label, 14.0);
        text_in(p, at(r.left(), r.top() + 26.0, room.width(), 16.0), note, outfit(12.0, 450), pal().dim);
    }
    r
}
/// Buttons at the end of a row, given from left to right. Returns the one that was clicked.
pub fn row_buttons(col: &mut Col, r: Rect, id: impl std::hash::Hash + std::fmt::Debug + Copy, buttons: Vec<Btn>) -> Option<usize> {
    let mut x = r.right();
    let mut hit = None;
    for (i, b) in buttons.into_iter().enumerate().rev() {
        let b = b.size(13.5);
        let w = b.width(col.ui);
        if b.show(col.ui, at(x - w, r.center().y - 17.0, w, 34.0), Id::new(("row button", id, i))) { hit = Some(i) }
        x -= w + 12.0
    }
    hit
}
/// The round mark of a choice.
fn radio(p: &egui::Painter, center: egui::Pos2, id: Id, on: bool) {
    let c = pal();
    let t = motion::on(id.with("on"), on);
    p.circle_stroke(center, 8.25, (1.5, mix(rgb(0x887486), c.pink, t)));
    if on { p.circle_filled(center, 4.5 * motion::spring_from(id.with("tick"), 0.0, 1.0).max(0.0), c.pink); } else { motion::put(id.with("tick"), 0.0) }
}

impl App {
    pub fn toggle_row(&mut self, col: &mut Col, section: &str, name: &str, label: &str, note: &str) {
        let r = row(col, label, note);
        if toggle(col.ui, pos2(r.right() - 17.0, r.center().y), Id::new(("setting", section, name)), self.on(section, name)) { self.toggle_setting(section, name) }
    }
    /// The text of a box, which only becomes the setting when the box is left.
    fn kept(&mut self, id: Id, value: &str) -> String { if self.ctx.memory(|m| m.has_focus(id)) { self.inputs.remove(&id).unwrap_or(value.to_owned()) } else { value.to_owned() } }
    #[allow(clippy::too_many_arguments)]
    pub fn number_row(&mut self, col: &mut Col, section: &str, name: &str, label: &str, min: f64, max: f64, step: f64, unit: &str) {
        let r = row(col, label, "");
        let box_ = at(r.right() - 118.0, r.center().y - 17.0, 118.0, 34.0);
        if !unit.is_empty() { text_right(col.ui.painter(), Rect::from_min_max(r.min, pos2(box_.left() - 12.0, r.bottom())), unit, outfit(12.0, 450), pal().dim); }
        self.number_box(col, box_, section, name, min, max, step)
    }
    /// Two numbers that belong together, in one row
    pub fn two_numbers(&mut self, col: &mut Col, section: &str, label: &str, both: [(&str, f64, f64); 2], step: f64) {
        let r = row(col, label, "");
        for (i, (name, min, max)) in both.into_iter().enumerate() { self.number_box(col, at(r.right() - 118.0 - (1 - i) as f32 * 142.0, r.center().y - 17.0, 118.0, 34.0), section, name, min, max, step) }
        text_mid(col.ui.painter(), at(r.right() - 142.0, r.top(), 24.0, r.height()), "x", outfit(13.0, 500), pal().dim)
    }
    #[allow(clippy::too_many_arguments)]
    fn number_box(&mut self, col: &mut Col, box_: Rect, section: &str, name: &str, min: f64, max: f64, step: f64) {
        let id = Id::new(("setting", section, name));
        let saved = self.setting(section, name).to_owned();
        let mut text = self.kept(id, &saved);
        if let Some(n) = stepper(col.ui, box_, id, &mut text, min, max, step) { if n.is_finite() { self.put(section, name, number(n)) } else { text = saved } }
        self.inputs.insert(id, text);
    }
    /// A text box at the end of a row. Returns the text when it was changed and left.
    pub fn row_text(&mut self, col: &mut Col, r: Rect, id: Id, saved: &str, hint: &str, password: bool) -> Option<String> {
        let mut text = self.kept(id, saved);
        let typed = Text::new(hint).password(password).font(outfit(13.5, 440)).show(col.ui, at(r.right() - 190.0, r.center().y - 17.0, 190.0, 34.0), id, &mut text);
        let done = (typed.left || typed.enter).then(|| text.trim().to_owned()).filter(|t| t != saved);
        self.inputs.insert(id, text);
        done
    }
    #[allow(clippy::too_many_arguments)]
    pub fn text_row(&mut self, col: &mut Col, section: &str, name: &str, label: &str, hint: &str, password: bool) {
        let r = row(col, label, "");
        let saved = self.setting(section, name).to_owned();
        if let Some(text) = self.row_text(col, r, Id::new(("setting", section, name)), &saved, hint, password) { self.put(section, name, text) }
    }
    fn button_row(&mut self, col: &mut Col, label: &str, note: &str, buttons: Vec<Btn>) -> Option<usize> { let r = row(col, label, note); row_buttons(col, r, label, buttons) }

    /// Which browser is used, for headings.
    pub fn browser_name(&self) -> String { self.set.browsers.iter().flatten().find(|b| b.id == self.set.browser).map_or("Browser".into(), |b| b.name.clone()) }
    pub fn load_browsers(&mut self, refresh: bool) {
        self.ask("browsers", json!({"refresh": refresh}), |app, v| {
            let v = v.unwrap_or_else(|e| { app.bad(&e); json!({"list": []}) });
            app.set.browser = text(&v, "current");
            app.set.browsers = Some(list(&v["list"]).iter().map(|b| Browser { id: text(b, "id"), name: text(b, "name"), note: text(b, "note"), ready: flag(b, "ready"), extras: flag(b, "extras") }).collect())
        })
    }

    pub fn has_tab(&self, tab: &str) -> bool { tab != "Clipping" || self.addons.clipping }
    pub fn open_settings(&mut self, tab: Option<&str>) {
        if let Some(i) = tab.and_then(|t| TABS.iter().position(|x| x.0 == t)) { self.set.tab = i }
        self.mark_selected();
        self.open_layer(Layer::Sheet(Sheet::Settings))
    }
    pub fn draw_settings(&mut self, ui: &mut Ui, r: Rect) {
        let room = self.sheet_frame(ui, r, "Settings", |_, _, _| 0.0);
        let side = side_back(ui, room);
        if TABS[self.set.tab].0 == "Clipping" && !self.addons.clipping { self.set.tab = TABS.iter().position(|x| x.0 == "Add Ons").unwrap_or(0) }
        let shown: Vec<usize> = (0..TABS.len()).filter(|i| self.has_tab(TABS[*i].0)).collect();
        let items: Vec<(&str, &str)> = shown.iter().map(|i| TABS[*i]).collect();
        let now = shown.iter().position(|i| *i == self.set.tab).unwrap_or(0);
        if let Some(i) = seg(ui, at(side.left() + 16.0, side.top() + 16.0, 172.0, side.height() - 32.0), Id::new("settings tabs"), &items, now, Tabs::Side).map(|i| shown[i]) { self.set.way = if i > self.set.tab { 1.0 } else { -1.0 }; self.set.tab = i; motion::start(Id::new("settings swap")) }
        let pane = Rect::from_min_max(pos2(side.right() + 1.0, room.top()), room.max - vec2(1.0, 1.0));
        let (tab, way) = (self.set.tab, self.set.way);
        App::swapped(ui, Id::new("settings swap"), way, pane, |ui| {
            Col::scroll(ui, pane, Id::new(("settings", tab)), vec2(22.0, 14.0), 12.0, |col| match TABS[tab].0 {
                "General" => self.general_tab(col), "Launch" => self.start_tab(col), "AFK" => self.away_tab(col), "Performance" => self.power_tab(col, true), "Browser" => self.browser_tab(col), "Look" => self.look_tab(col),
                "Language" => self.language_tab(col), "Sounds" => self.sounds_tab(col), "Security" => self.security_tab(col), "Developer" => self.developer_tab(col), "Add Ons" => self.addons_tab(col), "Clipping" => self.clipping_tab(col), _ => self.about_tab(col),
            });
        })
    }

    fn general_tab(&mut self, col: &mut Col) {
        panel(self, col, "g1", |app, col| {
            let r = row(col, "Start with Windows", "");
            if toggle(col.ui, pos2(r.right() - 17.0, r.center().y), Id::new("startup"), app.set.startup) { let next = !app.set.startup; app.call("settings.startup", json!({"on": next}), move |app, _| app.set.startup = next) }
            app.toggle_row(col, "Interface", "AlwaysOnTop", "Always on top", "");
            app.toggle_row(col, "General", "CheckForUpdates", "Check for updates", "");
            if app.button_row(col, "Data folder", "", vec![Btn::new("Open folder", "folder")]).is_some() { app.tell("settings.folder", json!({})) }
            if app.button_row(col, "Roblox cleanup", "", vec![Btn::new("Clean up", "trash")]).is_some() { app.clean_up() }
        });
        panel(self, col, "g2", |app, col| {
            app.toggle_row(col, "General", "ShowPresence", "Online status", "");
            app.number_row(col, "General", "PresenceUpdateRate", "Refresh", 1.0, 9999.0, 1.0, "min");
            for (name, label) in [("CheckSessions", "Check logins on start"), ("AutoCookieRefresh", "Renew old logins"), ("SavePasswords", "Save passwords"), ("DisableAgingAlert", "Hide unused dot"), ("HideUsernames", "Hide usernames"), ("DisableImages", "Hide pictures")] { app.toggle_row(col, "General", name, label, "") }
        });
        panel(self, col, "g3", |app, col| {
            app.toggle_row(col, "General", "ConfirmBatch", "Confirm bulk actions", "");
            if app.button_row(col, "Hidden questions", "", vec![Btn::new("Reset", "refresh")]).is_some() { app.call_ok("settings.prompts", json!({}), "All questions are asked again") }
        })
    }

    /// What Roblox leaves on the disk, with sizes. Everything is picked at first.
    fn clean_up(&mut self) {
        const ROWS: [(&str, &str); 4] = [("cache", "Cache"), ("versions", "Old versions"), ("logs", "Logs and crash reports"), ("browsers", "Login browsers")];
        let mut d = Dialog::new("Roblox cleanup", "General");
        for (name, label) in ROWS {
            d = d.value(name, "true").part(move |_, col, form| {
                let c = pal();
                let r = col.next(42.0);
                col.y -= 5.0;
                let size_ = form.get(&format!("{name} size")).to_owned();
                let bytes: u64 = size_.parse().unwrap_or(0);
                let blocked = name == "cache" && form.yes("open");
                let p = col.ui.painter().clone();
                p.rect_filled(r, 12.0, rgb(0x1c131e));
                border(&p, r, 12.0, 1.0, c.edge);
                let right = if blocked { "Roblox is open".into() } else if size_.is_empty() { "…".into() } else { size((bytes as f64 / 1048576.0).ceil() as i64) };
                text_right(&p, Rect::from_min_max(pos2(r.center().x, r.top()), pos2(r.right() - 14.0, r.bottom())), &right, outfit(13.0, 560), if blocked { c.warn } else { c.text });
                let mut on = form.yes(name) && !blocked;
                let was = on;
                faded(col.ui, if blocked { 0.5 } else { 1.0 }, |ui| { scope(ui, pos2(r.left() + 11.0, r.top()), r.height(), form.id(name), &mut on, label, 14.0); });
                if on != was && !blocked { form.set(name, on.to_string()) }
            })
        }
        self.modal(d.submit("Clean up", |app, form| {
            let ids: Vec<&str> = ROWS.iter().map(|row| row.0).filter(|name| form.yes(name) && !(*name == "cache" && form.yes("open"))).collect();
            if ids.is_empty() { return app.form_error("Nothing is selected") }
            let serial = form.serial;
            app.dialog_busy(true);
            app.ask("cleanup.run", json!({"ids": ids}), move |app, v| match v {
                Ok(v) => { app.finish_dialog(serial); app.ok(format!("{} freed", size((int(&v, "freed") as f64 / 1048576.0).round() as i64))) }
                Err(e) => if app.dialog.as_ref().is_some_and(|d| d.form.serial == serial) { app.form_error(e); } else { app.bad(&e) },
            });
            false
        }));
        let serial = self.dialog.as_ref().map_or(0, |d| d.form.serial);
        self.ask("cleanup.look", json!({}), move |app, v| {
            let Some(d) = app.dialog.as_mut().filter(|d| d.form.serial == serial) else { return };
            let Ok(v) = v else { return };
            d.form.set("open", flag(&v, "open").to_string());
            for (name, _) in ROWS { d.form.set(&format!("{name} size"), int(&v["sizes"], name).to_string()) }
        })
    }

    fn language_tab(&mut self, col: &mut Col) {
        panel(self, col, "la", |app, col| {
            col.y += 6.0;
            let now = app.setting("Interface", "Language").to_owned();
            for (code, name) in std::iter::once(("", "Same as Windows")).chain(lang::LANGUAGES.iter().map(|l| (l.0, l.1))) {
                let c = pal();
                let r = col.next(44.0);
                col.y += 7.0;
                let (id, on) = (Id::new(("language", code)), now == code);
                let resp = col.ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                hot(&resp);
                let was = motion::on(id.with("was"), resp.hovered());
                moved(col.ui, r.center(), press_scale(&resp, 1.0, 0.965), Vec2::ZERO, |ui| {
                    let p = ui.painter();
                    if on { blend(p, r, 12.0, 105.0, rgb(0x512c3d), rgb(0x392333)) } else { p.rect_filled(r, 12.0, rgb(0x1c131e)); }
                    border(p, r, 12.0, 1.0, if on { c.pink } else { mix(c.edge, rgba(0xff9dc290), was) });
                    radio(p, pos2(r.left() + 21.0, r.center().y), id, on);
                    text_in(p, Rect::from_min_max(pos2(r.left() + 42.0, r.top()), r.max - vec2(14.0, 0.0)), name, outfit(14.0, 670), c.text);
                });
                if resp.clicked() && !on { sound::play("press", 1.0); app.put("Interface", "Language", code) }
            }
        })
    }

    fn start_tab(&mut self, col: &mut Col) {
        if self.set.version.is_none() { self.set.version = Some(String::new()); self.ask("version", json!({}), |app, v| if let Ok(v) = v { app.set.version = v.as_str().map(str::to_owned) }) }
        panel(self, col, "s1", |app, col| {
            let note = match app.blocker.as_str() { "roblox" => "Waits until Roblox is closed", "other" => "Another program is blocking it", "manager" => "Kept on by the old account manager", _ => "" };
            app.toggle_row(col, "General", "EnableMultiRbx", "Multi Roblox", note);
            app.toggle_row(col, "General", "CloseTrayRoblox", "Close leftover Roblox", "");
            app.toggle_row(col, "General", "HideRbxAlert", "Hide Roblox warning", "");
            app.number_row(col, "General", "AccountJoinDelay", "Delay between accounts", 0.0, 3600.0, 1.0, "sec");
            app.toggle_row(col, "General", "AsyncJoin", "Skip delay when ready", "");
            app.toggle_row(col, "General", "AutoCloseLastProcess", "Replace old window", "");
            app.number_row(col, "General", "MaxRecentGames", "Recent games", 0.0, 100.0, 1.0, "")
        });
        panel(self, col, "s2", |app, col| {
            app.toggle_row(col, "General", "ShufflePicked", "Random server", "");
            app.toggle_row(col, "General", "ShuffleChoosesLowestServer", "Emptiest server", "");
            app.number_row(col, "General", "ShufflePageCount", "Server pages", 1.0, 100.0, 1.0, "")
        });
        panel(self, col, "s3", |app, col| {
            app.toggle_row(col, "General", "UnlockFPS", "Unlock FPS", "");
            app.number_row(col, "General", "MaxFPSValue", "FPS limit", 1.0, 9999.0, 10.0, "FPS");
            let used = !app.setting("General", "CustomClientSettings").is_empty();
            let mut buttons = vec![Btn::new("Pick file", "folder")];
            if used { buttons.insert(0, Btn::new("Remove", "x")) }
            if let Some(i) = app.button_row(col, "ClientAppSettings.json", if used { "In use" } else { "" }, buttons) {
                let clear = used && i == 0;
                app.call("settings.clientFile", if clear { json!({"clear": true}) } else { json!({}) }, |app, v| app.settings["General"]["CustomClientSettings"] = json!(v.as_str().unwrap_or("")))
            }
        });
        panel(self, col, "s4", |app, col| {
            app.toggle_row(col, "General", "UseOldJoin", "Old join method", "");
            app.toggle_row(col, "General", "IsTeleport", "Teleport join", "");
            let r = row(col, "Roblox version", "");
            let id = Id::new("roblox version");
            let hint = app.set.version.clone().filter(|v| !v.is_empty()).unwrap_or("Newest".into());
            let mut own = app.inputs.remove(&id).unwrap_or_default();
            let typed = Text::new(&hint).font(outfit(13.5, 440)).show(col.ui, at(r.right() - 190.0, r.center().y - 17.0, 190.0, 34.0), id, &mut own);
            if typed.left || typed.enter { app.tell("version.set", json!({"version": own.trim()})) }
            app.inputs.insert(id, own);
            app.text_row(col, "General", "ServerRegionFormat", "Region format", "", false);
            app.text_row(col, "General", "IPApiLink", "Region lookup", "", false)
        })
    }

    fn browser_tab(&mut self, col: &mut Col) {
        if self.set.browsers.is_none() { self.set.browsers = Some(vec![]); self.load_browsers(false) }
        panel(self, col, "b1", |app, col| {
            let c = pal();
            let r = col.next(34.0);
            mark(col.ui.painter(), pos2(r.left() + 8.0, r.center().y + 1.0), "globe", 16.0, c.pink);
            text_in(col.ui.painter(), Rect::from_min_max(r.min + vec2(25.0, 1.0), r.max), "Browser", outfit(15.0, 670), c.rose);
            if Ic::new("refresh", "Look again").show(col.ui, at(r.right() - 30.0, r.center().y - 15.0, 30.0, 30.0), Id::new("find browsers")) { app.load_browsers(true) }
            col.y += 3.0;
            for b in app.set.browsers.clone().unwrap_or_default() {
                let r = col.next(55.0);
                col.y += 7.0;
                let on = b.id == app.set.browser;
                let id = Id::new(("browser", &b.id));
                let again = Btn::new("Install again", "refresh").small();
                let aw = again.width(col.ui);
                let extra = matches!(b.id.as_str(), "chromium" | "cefsharp") && b.ready;
                let resp = col.ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                hot(&resp);
                let s = press_scale(&resp, 1.0, 0.965);
                let was = motion::on(id.with("was"), resp.hovered());
                moved(col.ui, r.center(), s, Vec2::ZERO, |ui| {
                    let p = ui.painter();
                    if on { blend(p, r, 12.0, 105.0, rgb(0x512c3d), rgb(0x392333)) } else { p.rect_filled(r, 12.0, rgb(0x1c131e)); }
                    border(p, r, 12.0, 1.0, if on { c.pink } else { mix(c.edge, rgba(0xff9dc290), was) });
                    radio(p, pos2(r.left() + 21.0, r.center().y), id, on);
                    let room = Rect::from_min_max(pos2(r.left() + 42.0, r.top() + 9.0), pos2(r.right() - 20.0 - if extra { aw } else { 0.0 }, r.bottom()));
                    text_in(p, at(room.left(), room.top(), room.width(), 19.0), &b.name, outfit(14.0, 670), c.text);
                    text_in(p, at(room.left(), room.top() + 19.0, room.width(), 16.0), &b.note, outfit(12.0, 450), c.dim);
                });
                if extra && again.show(col.ui, at(r.right() - 12.0 - aw, r.center().y - 16.0, aw, 32.0), id.with("again")) { app.reinstall_browser(b.id.clone()) } else if resp.clicked() { sound::play("press", 1.0); app.set.browser = b.id.clone(); app.tell("browsers.pick", json!({"id": b.id})) }
            }
        });
        if self.set.browsers.iter().flatten().any(|b| b.id == self.set.browser && !b.extras) { warn_box(col, "info", "Stealth, extensions, proxies and NopeCHA need Chromium, Edge, Chrome or Opera.") }
        panel(self, col, "b2", |app, col| {
            app.toggle_row(col, "General", "Stealth", "Stealth mode", "Hides automation");
            app.toggle_row(col, "General", "UseProxies", "Proxies", "proxies.txt");
            if app.button_row(col, "Proxy list", "", vec![Btn::new("Open", "list")]).is_some() { app.open_proxies(None, true) }
            app.number_row(col, "General", "ProxyTimeout", "Proxy timeout", 100.0, 120_000.0, 500.0, "ms");
            app.number_row(col, "General", "ProxyTestLimit", "Proxies tested", 1.0, 1000.0, 1.0, "")
        });
        panel(self, col, "b3", |app, col| {
            app.text_row(col, "General", "NopechaKey", "NopeCHA key", "", true);
            app.toggle_row(col, "General", "NopechaAutoSolve", "Auto solve", "");
            if app.button_row(col, "NopeCHA", "", vec![Btn::new("Website", "link")]).is_some() { app.tell("link", json!({"name": "nopecha"})) }
        });
        panel(self, col, "b4", |app, col| if app.button_row(col, "Extensions and proxies", "", vec![Btn::new("Open folder", "folder")]).is_some() { app.tell("settings.folder", json!({})) })
    }
    fn reinstall_browser(&mut self, id: String) {
        if self.top() == Some(Layer::Popup) { self.close_dialog() }
        self.tell("browsers.reinstall", json!({"id": id}))
    }
    pub fn browser_news(&mut self, v: Value) {
        if flag(&v, "failed") || flag(&v, "broken") {
            self.toast_leave("browser");
            if !flag(&v, "stopped") { self.later(0.25, move |app| app.browser_problem(v)) }
            return
        }
        let name = text(&v, "name");
        if flag(&v, "done") { self.toast_leave("browser"); self.ok(name + " is ready"); return self.load_browsers(false) }
        let share = v["share"].as_f64().unwrap_or(0.0) as f32;
        if !self.toast_share("browser", share) { self.toast(Toast::new("info", "").title(format!("Downloading {name}")).id("browser").stay().share(share).button("Stop", "x", false, |app| app.tell("browsers.stop", json!({})))) }
    }
    fn browser_problem(&mut self, v: Value) {
        let (id, name, broken) = (text(&v, "id"), text(&v, "name"), flag(&v, "broken"));
        let title = if broken { format!("{name} did not open") } else { format!("{name} did not download") };
        if !matches!(id.as_str(), "chromium" | "cefsharp") { return self.modal(Dialog::new(title, "Browser").cancel("Close").text("Close its other windows and try again, or pick another browser.").extra_pink("Pick browser", "globe", |app| { app.close_dialog(); app.open_settings(Some("Browser")) })) }
        self.call("browsers.manual", json!({"id": id}), move |app, m| {
            let (inside, folder) = (text(&m, "inside"), text(&m, "folder"));
            let (a, b) = (id.clone(), id);
            app.modal(Dialog::new(title, "Browser").cancel("Close").text(format!("Try again, pick another browser, or install it yourself: download it, open the zip and copy what is in {inside} into this folder.")).part(move |_, col, _| {
                let c = pal();
                let h = block_height(col.ui.painter(), col.w - 34.0, &folder, outfit(14.0, 500));
                let r = col.next(h + 8.0);
                mark(col.ui.painter(), pos2(r.left() + 15.0, r.center().y), "folder", 18.0, c.rose);
                text_block(col.ui.painter(), r.min + vec2(33.0, 4.0), col.w - 34.0, &folder, outfit(14.0, 500), c.text);
            }).extra("Download", "drop", move |app| app.tell("browsers.manualLink", json!({"id": a}))).extra_pink(if broken { "Install again" } else { "Try again" }, "refresh", move |app| app.reinstall_browser(b.clone())))
        })
    }

    fn look_tab(&mut self, col: &mut Col) {
        panel(self, col, "l1", |app, col| {
            app.theme_rows(col);
            if app.setting("Interface", "Theme") == "custom" && app.button_row(col, "Colors", "", vec![Btn::new("Edit", "palette")]).is_some() { app.edit_theme() }
        });
        panel(self, col, "l2", |app, col| {
            app.slider_row(col, "General", "WindowScale", "Window size", 0.6, 2.0, 0.05, |v| format!("{}%", (v * 100.0).round()), false);
            app.toggle_row(col, "General", "ScaleFonts", "Scale text", "");
            app.toggle_row(col, "Interface", "Animations", "Animations", "");
            app.toggle_row(col, "Interface", "LoadingScreen", "Loading screen", "")
        })
    }
    /// `live` = the setting follows while the slider moves.
    #[allow(clippy::too_many_arguments)]
    pub fn slider_row(&mut self, col: &mut Col, section: &str, name: &str, label: &str, min: f32, max: f32, step: f32, show: fn(f32) -> String, live: bool) {
        let r = row(col, label, "");
        let id = Id::new(("setting", section, name));
        let held = self.ctx.data(|d| d.get_temp::<f32>(id));
        let mut value = held.unwrap_or(self.number(section, name, min));
        let (changed, done) = slider(col.ui, at(r.right() - 58.0 - 190.0, r.center().y - 11.0, 190.0, 22.0), id, &mut value, min, max, step);
        text_right(col.ui.painter(), r, &show(value), outfit(14.0, 670), pal().rose);
        let text = number((value / step).round() as f64 * step as f64);
        if changed && live { self.put(section, name, &text) }
        // The window must not grow under the mouse, so its size waits until the slider is let go.
        if done { self.put(section, name, text); self.ctx.data_mut(|d| d.remove_temp::<f32>(id)); } else if changed { self.ctx.data_mut(|d| { d.insert_temp(id, value); }) }
    }
    fn sounds_tab(&mut self, col: &mut Col) {
        panel(self, col, "o1", |app, col| {
            app.slider_row(col, "Interface", "Sounds", "Volume", 0.0, 100.0, 5.0, |v| if v > 0.0 { format!("{v}%") } else { "Off".into() }, true);
            if app.button_row(col, "Test", "", vec![Btn::new("Play", "play").mute()]).is_some() { sound::play("pop", 1.0); sound::play_in("ok", 1.0, 0.25); sound::play_in("sparkle", 1.2, 0.7) }
        })
    }
    fn security_tab(&mut self, col: &mut Col) {
        let locked = self.locked;
        panel(self, col, "e1", |app, col| {
            let r = row(col, "Protection", "");
            text_right(col.ui.painter(), r, if locked { "Password" } else { "Windows" }, outfit(14.0, 670), pal().pink);
            let buttons = if locked { vec![Btn::new("Remove", "x"), Btn::new("Change", "key")] } else { vec![Btn::new("Set password", "key").pink()] };
            if let Some(i) = app.button_row(col, "Password", "", buttons) { app.set_password(locked && i == 0) }
        });
        panel(self, col, "e3", |app, col| {
            app.toggle_row(col, "General", "HideCapture", "Hide from screenshots", "Also streams and recordings");
            if let Some(i) = app.button_row(col, "Backup", "Accounts, games and settings", vec![Btn::new("Restore", "undo"), Btn::new("Save", "save").pink()]) { if i == 0 { app.restore_backup() } else { app.save_backup() } }
            if app.button_row(col, "Import accounts", "AccountData.json", vec![Btn::new("Import", "drop")]).is_some() { app.import_accounts() }
        })
    }
    fn developer_tab(&mut self, col: &mut Col) {
        panel(self, col, "d1", |app, col| {
            app.toggle_row(col, "Developer", "DevMode", "Developer mode", "");
            if app.button_row(col, "Log", "", vec![Btn::new("Open", "note")]).is_some() { app.tell("settings.log", json!({})) }
        })
    }
    fn about_tab(&mut self, col: &mut Col) {
        let c = pal();
        let mid = col.x + col.w / 2.0;
        let bob = motion::drift(col.ui.ctx(), 3.2, 0.0, 0.04);
        let p = col.ui.painter().clone();
        if let Some((t, _)) = art("Chibi") { turned(&p, pos2(mid, col.y + 64.0 - 7.0 * bob), Vec2::splat(104.0), t, WHOLE, (3.0 * bob).to_radians(), Color32::WHITE) }
        col.y += 124.0;
        let g = title(&p, "Caliburn", exo(27.0, 900), 0.0, 400.0, 1);
        let q = pos2(mid - g.size().x / 2.0, col.y - 4.0);
        Slant { pivot: q + g.size() / 2.0, skew: -9.0, turn: 0.0 }.text(&p, q, &g, c.rose, &[]);
        col.y += 35.0;
        text_mid(&p, at(col.x, col.y, col.w, 19.0), &format!("Account Manager {}", self.version), outfit(14.0, 500), c.text);
        col.y += 27.0;
        let (a, b) = (Btn::new("Check for updates", "refresh").pink(), Btn::new("GitHub", "link"));
        let (wa, wb) = (a.width(col.ui), b.width(col.ui));
        let x = mid - (wa + wb + 9.0) / 2.0;
        if a.show(col.ui, at(x, col.y, wa, 38.0), Id::new("check update")) { self.check_update() }
        if b.show(col.ui, at(x + wa + 9.0, col.y, wb, 38.0), Id::new("project")) { self.tell("link", json!({"name": "project"})) }
        col.y += 62.0;
        panel(self, col, "a1", |app, col| {
            if app.button_row(col, "License", "GNU GPL v3", vec![Btn::new("Open", "link")]).is_some() { app.tell("link", json!({"name": "license"})) }
            if app.button_row(col, "Uninstall", "", vec![Btn::new("Remove", "trash").danger()]).is_some() && !app.editor_busy() { app.tell("uninstall", json!({})) }
        })
    }

    // Colors

    fn read_theme(form: &super::layers::Form) -> Value {
        let mut v = json!({});
        for (key, _) in COLORS { v[key] = json!(form.get(key).to_uppercase()) }
        for (key, _) in SWITCHES { v[key] = json!(if form.yes(key) { "True" } else { "False" }) }
        v["ButtonStyle"] = json!(form.get("ButtonStyle"));
        v
    }
    fn edit_theme(&mut self) {
        let before = self.theme.clone();
        let mut d = Dialog::new("Own colors", "Theme").wide();
        for (key, _) in COLORS { d = d.value(key, text(&self.theme, key)) }
        for (key, _) in SWITCHES { d = d.value(key, text(&self.theme, key).to_lowercase()) }
        self.set.color = 0;
        let d = d.part(|app, col, form| {
            let half = (col.w - 18.0) / 2.0;
            let (x, y) = (col.x, col.y);
            for (i, (key, label)) in COLORS.iter().enumerate() {
                let r = at(x + (i % 2) as f32 * (half + 18.0), y + (i / 2) as f32 * 38.0, half, 38.0);
                if i > 1 { col.ui.painter().hline(r.x_range(), r.top(), (1.0, rgba(0xffe6f30f))); }
                label_text(col.ui.painter(), r, label, 14.0);
                let b = at(r.right() - 44.0, r.center().y - 15.0, 44.0, 30.0);
                let id = Id::new(("swatch", key));
                let resp = col.ui.interact(b, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                hot(&resp);
                if resp.clicked() { app.set.color = i; sound::play("press", 1.0) }
                let s = press_scale(&resp, 1.06, 0.9);
                let on = app.set.color == i;
                moved(col.ui, b.center(), s, Vec2::ZERO, |ui| { let c = pal(); ui.painter().rect_filled(b, 9.0, c.field); border(ui.painter(), b, 9.0, if on { 2.0 } else { 1.0 }, if on { c.pink } else { c.edge }); ui.painter().rect_filled(b.shrink(4.0), 6.0, parse_color(form.get(key))); });
            }
            col.y = y + 6.0 * 38.0 + 8.0;
            let (key, _) = COLORS[app.set.color.min(COLORS.len() - 1)];
            color_picker(col, form, key);
            let y = col.y;
            for (i, (key, label)) in SWITCHES.iter().enumerate() {
                let mut on = form.yes(key);
                if scope(col.ui, pos2(x + (i % 2) as f32 * (half + 18.0), y + (i / 2) as f32 * 30.0), 28.0, form.id(key), &mut on, label, 13.5).0 { form.set(key, on.to_string()) }
            }
            col.y = y + 60.0 + 8.0
        }).choice("Button style", "ButtonStyle", [("Flat", "Flat"), ("Popup", "Raised on hover"), ("Standard", "Raised"), ("System", "Square")].into_iter().map(|(v, l)| Opt::new(l, "palette").value(v)).collect(), text(&self.theme, "ButtonStyle"), false, "")
            .live(|app, form| app.theme = App::read_theme(form)).on_close(move |app| app.theme = before)
            .extra("Open theme", "folder", |app| app.call("theme.import", json!({}), |app, v| { app.close_dialog(); app.theme = v; app.ok("Theme loaded") }))
            .extra("Reset", "refresh", |app| app.call("theme.reset", json!({}), |app, v| { app.close_dialog(); app.theme = v }))
            .submit("Save", |app, form| { app.theme = App::read_theme(form); let theme = app.theme.clone(); app.form_call("theme.save", theme, |app, _| app.ok("Colors saved")) });
        self.modal(d)
    }

    fn set_password(&mut self, drop: bool) {
        let locked = self.locked;
        let mut d = Dialog::new(if drop { "Remove password" } else if locked { "Change password" } else { "Set password" }, "Security");
        if locked { d = d.field(Field::new("Current password", "current", "").password()) }
        d = if drop { d.text("Your accounts will be protected by Windows again.") } else { d.field(Field::new("New password", "password", "").password()).field(Field::new("New password again", "again", "").password()).warn("Without this password the accounts can't be opened.") };
        self.modal(d.submit(if drop { "Remove" } else { "Save" }, move |app, form| {
            if form.get("password") != form.get("again") { return app.form_error("The new passwords are not the same") }
            app.form_call("accounts.protect", json!({"password": form.get("password"), "current": form.get("current")}), move |app, _| { app.locked = !drop; app.ok(if drop { "Password removed" } else { "Password saved" }) })
        }))
    }

    // Updates and progress

    pub fn update_news(&mut self, v: Value) {
        let line = format!("Version {}", text(&v, "version"));
        self.set.update = Some(v);
        self.toast(Toast::new("info", line).title("Update available").id("update").stay().button("Update", "drop", true, |app| app.install_update()))
    }
    pub fn check_update(&mut self) {
        self.call("update.check", json!({}), |app, v| {
            if v.is_null() { return app.ok("This is the latest version") }
            let (version, notes) = (text(&v, "version"), text(&v, "notes"));
            app.set.update = Some(v);
            let mut d = Dialog::new(format!("Version {version}"), "Update").text(if notes.is_empty() { "No notes".into() } else { notes });
            d = d.cancel("Later");
            app.confirm(d, "Update", |app| app.install_update())
        })
    }
    fn install_update(&mut self) {
        if self.editor_busy() { return }
        self.toast(Toast::new("info", "").title("Downloading update").id("update").stay().share(0.0));
        self.ask("update.install", json!({}), |app, v| if let Err(e) = v { app.toast_leave("update"); app.bad(&e) })
    }
    /// Moves the line of a notification. False when there is none with this name.
    pub fn toast_share(&mut self, id: &str, share: f32) -> bool { match self.toasts.iter_mut().find(|t| t.id == id && !t.leaving) { Some(t) => { t.share = Some(share); true } None => false } }
    pub fn progress(&mut self, v: &Value) {
        let (done, total) = (v["done"].as_f64().unwrap_or(0.0) as f32, v["total"].as_f64().unwrap_or(0.0) as f32);
        let (id, title) = match text(v, "name").as_str() { "update" => { self.toast_share("update", done); return } "clipping" => return self.addon_share(done), "cookies" => ("cookies", "Adding accounts"), "logins" => ("logins", "Logging in"), _ => return };
        if done >= total { return self.toast_leave(id) }
        if total < 2.0 || self.toast_share(id, done / total) { return }
        let mut t = Toast::new("info", "").title(title).id(id).stay().share(done / total);
        if id == "logins" { t = t.button("Stop", "x", false, |app| app.tell("login.stop", json!({}))) }
        self.toast(t)
    }
}

const COLORS: [(&str, &str); 12] = [("FormsBG", "Window"), ("FormsFG", "Window text"), ("AccountsBG", "Lists and panels"), ("AccountsFG", "List text"), ("ButtonsBG", "Buttons"), ("ButtonsFG", "Button text"), ("ButtonsBC", "Accent and borders"), ("TextBoxesBG", "Text boxes"), ("TextBoxesFG", "Text box text"), ("TextBoxesBC", "Text box borders"), ("LabelsBC", "Label background"), ("LabelsFC", "Label text")];
const SWITCHES: [(&str, &str); 4] = [("LabelsTransparent", "Labels without background"), ("DarkTopBar", "Dark header"), ("ShowHeaders", "Show column names"), ("LightImages", "Light icons")];

fn to_hsv(c: Color32) -> (f32, f32, f32) {
    let (r, g, b) = (c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    let h = if d < 1e-6 { 0.0 } else if max == r { ((g - b) / d).rem_euclid(6.0) } else if max == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 } / 6.0;
    (h, if max < 1e-6 { 0.0 } else { d / max }, max)
}
fn from_hsv(h: f32, s: f32, v: f32) -> Color32 { let f = |n: f32| { let k = (n + h * 6.0).rem_euclid(6.0); ((v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)) * 255.0).round() as u8 }; Color32::from_rgb(f(5.0), f(3.0), f(1.0)) }

/// A field of shades, a line with every colour, and the number.
pub fn color_picker(col: &mut Col, form: &mut super::layers::Form, key: &'static str) {
    let r = col.next(118.0);
    let id = form.id("picker").with(key);
    let now = parse_color(form.get(key));
    // Black and white have no hue of their own, so the last one stays.
    let (mut h, mut s, mut v) = col.ui.data(|d| d.get_temp::<(f32, f32, f32)>(id)).filter(|x| from_hsv(x.0, x.1, x.2) == now).unwrap_or(to_hsv(now));
    let field = Rect::from_min_max(r.min, pos2(r.right() - 190.0, r.bottom()));
    let bar = at(field.right() + 14.0, r.top(), 176.0, 20.0);
    let p = col.ui.painter().clone();
    p.rect_filled(field, 10.0, from_hsv(h, 1.0, 1.0));
    gradient(&p, field, 10.0, 90.0, &[(0.0, Color32::WHITE), (1.0, NONE)]);
    gradient(&p, field, 10.0, 180.0, &[(0.0, NONE), (1.0, Color32::BLACK)]);
    let stops: Vec<(f32, Color32)> = (0..=6).map(|i| (i as f32 / 6.0, from_hsv(i as f32 / 6.0, 1.0, 1.0))).collect();
    gradient(&p, bar, 10.0, 90.0, &stops);
    let mut moved_ = false;
    let a = col.ui.interact(field, id.with("field"), Sense::click_and_drag()).on_hover_cursor(CursorIcon::Crosshair);
    if a.is_pointer_button_down_on() && let Some(q) = a.interact_pointer_pos() { s = ((q.x - field.left()) / field.width()).clamp(0.0, 1.0); v = 1.0 - ((q.y - field.top()) / field.height()).clamp(0.0, 1.0); moved_ = true }
    let b = col.ui.interact(bar, id.with("bar"), Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
    if b.is_pointer_button_down_on() && let Some(q) = b.interact_pointer_pos() { h = ((q.x - bar.left()) / bar.width()).clamp(0.0, 0.999); moved_ = true }
    for q in [pos2(field.left() + s * field.width(), field.bottom() - v * field.height()), pos2(bar.left() + h * bar.width(), bar.center().y)] { p.circle_stroke(q, 7.0, (3.0, Color32::from_black_alpha(120))); p.circle_stroke(q, 7.0, (2.0, Color32::WHITE)); }
    p.rect_filled(at(bar.left(), r.top() + 34.0, 176.0, 30.0), 9.0, now);
    border(&p, at(bar.left(), r.top() + 34.0, 176.0, 30.0), 9.0, 1.0, pal().edge);
    let mut number = form.get(key).to_owned();
    let typed = Text::new("#FF95B9").max(7).font(code(13.0)).show(col.ui, at(bar.left(), r.bottom() - 37.0, 176.0, 37.0), id.with("number"), &mut number);
    if moved_ {
        let c = from_hsv(h, s, v);
        col.ui.data_mut(|d| d.insert_temp(id, (h, s, v)));
        form.set(key, format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b()))
    } else if typed.changed { form.set(key, number) }
}
