//! The main window: header, bar and the list of accounts.
use super::{app::*, kit::*, layers::{Dialog, Layer, Sheet, stripe}, menu::{BIG, Menu, Opt}, motion, paint::*, sound, window::Window};
use egui::{Color32, CursorIcon, Id, Key, Modifiers, Order, Pos2, Rect, Sense, Ui, Vec2, pos2, vec2};
use serde_json::json;
use std::{collections::HashMap, rc::Rc};

pub struct Drag { id: String, from: Pos2, on: bool, ids: Vec<String>, group: Option<String>, target: Option<(String, bool)> }
/// Where the search text was found: the account itself, one of its games or one of the slots.
pub struct Hit { pub label: String, pub game: Option<String>, pub slot: Option<String> }

const SORTS: [(&str, &str, &str); 6] = [("manual", "Your order", "list"), ("name", "Name", "sort"), ("running", "Running first", "play"), ("favorites", "Favorites first", "star"), ("expired", "Expired first", "alert"), ("used", "Last used", "clock")];

/// The name of a group without the number that puts it in order.
pub fn group_label(name: &str) -> String {
    let digits = name.chars().take(3).take_while(|c| c.is_ascii_digit()).count();
    let rest = if digits > 0 { name[digits..].strip_prefix(char::is_whitespace).unwrap_or(&name[digits..]) } else { name };
    if rest.is_empty() { name.to_owned() } else { rest.to_owned() }
}
pub fn status_text(a: &Account) -> &'static str {
    if a.launching == "waiting" { "Queued" } else if !a.launching.is_empty() { "Starting" } else { match a.state.as_str() { "running" => "Running", "expired" => "Expired", _ => "Idle" } }
}
/// How far a part of the window is that comes in a moment after the rest.
fn entered(delay: f32, seconds: f32) -> f32 { let all = delay + seconds; ((motion::part(Id::new("shell in"), all) * all - delay) / seconds).clamp(0.0, 1.0) }
/// Fades and lifts something in.
pub fn risen(ui: &mut Ui, r: Rect, t: f32, bouncy: bool, draw: impl FnOnce(&mut Ui)) {
    if t >= 1.0 { return draw(ui) }
    let up = 22.0 * (1.0 - if bouncy { motion::bounce(t) } else { motion::settle(t) });
    faded(ui, (t * 2.5).min(1.0), |ui| moved(ui, r.center(), 1.0, vec2(0.0, up), draw))
}

struct Grid { check: f32, face: f32, name: f32, name_w: f32, desc: f32, desc_w: f32, state: f32, star: f32 }
/// `room` = for the Sync button.
fn grid(r: Rect, pad: f32, gap: f32, room: f32) -> Grid {
    let wide = r.width() - pad * 2.0 - 174.0 - gap * 5.0 - room;
    let name_w = (wide * 1.05 / 2.4).max(118.0).min(wide - 60.0);
    let desc_w = wide - name_w;
    let check = r.left() + pad;
    let face = check + 20.0 + gap;
    let name = face + 34.0 + gap;
    let desc = name + name_w + gap;
    let state = desc + desc_w + gap;
    Grid { check, face, name, name_w, desc, desc_w, state, star: state + 96.0 + gap + room }
}

impl App {
    pub fn sort_by(&self) -> &'static str { let s = self.setting("General", "Sort"); SORTS.iter().find(|x| x.0 == s).map_or("manual", |x| x.0) }
    /// The status moves aside when a row has a Sync button.
    pub fn sync_room(&self) -> f32 {
        // Every call is another step, so it moves only once in a picture, not once for every row.
        let (time, room) = self.sync_room.get();
        if time == motion::now() { return room }
        let room = motion::soft(Id::new("sync room"), if motion::running(Id::new("synced"), 0.92) || self.accounts.iter().any(|a| a.unsynced && a.running()) { 38.0 } else { 0.0 });
        self.sync_room.set((motion::now(), room));
        room
    }
    fn grouped(&self) -> bool { self.on("General", "ShowGroups") && self.group.is_empty() && self.sort_by() == "manual" }

    pub fn find_in(&self, a: &Account) -> Option<Hit> {
        let text = self.search.trim().to_lowercase();
        if let Some(tag) = self.tag_filter() { return a.tags.iter().any(|t| t == tag).then(|| Hit { label: a.desc.clone(), game: None, slot: None }) }
        let has = |values: &[&str]| values.join(" ").to_lowercase().contains(&text);
        let user = if self.on("General", "HideUsernames") { "" } else { &a.user };
        if text.is_empty() || has(&[&a.alias, user, &a.desc, &group_label(&a.group), status_text(a), &a.playing, &a.tags.join(" ")]) { return Some(Hit { label: a.desc.clone(), game: None, slot: None }) }
        for g in self.games_of(&a.id) {
            if has(&[&g.name, &g.note, &g.place]) { return Some(Hit { label: format!("{} · {}", g.name, if g.note.is_empty() { &g.place } else { &g.note }), game: Some(g.id.clone()), slot: None }) }
            if let Some(s) = g.slots.iter().find(|s| has(&[&s.name, &s.note])) { return Some(Hit { label: format!("{} › {}", g.name, s.name), game: Some(g.id.clone()), slot: Some(s.id.clone()) }) }
        }
        None
    }

    pub fn visible(&self) -> Vec<Rc<Account>> {
        let mut found: Vec<_> = self.accounts.iter().filter(|a| (self.group.is_empty() || a.group == self.group) && (!self.stars || a.fav) && self.find_in(a).is_some()).cloned().collect();
        match self.sort_by() {
            "name" => found.sort_by_cached_key(|a| natural_key(&self.name(a))),
            "running" => found.sort_by_key(|a| !a.running()),
            "favorites" => found.sort_by_key(|a| !a.fav),
            "expired" => found.sort_by_key(|a| !a.expired),
            "used" => found.sort_by(|a, b| b.used.total_cmp(&a.used)),
            _ => {}
        }
        // Every group has its place, so the names are only compared once.
        if self.grouped() { let names = self.group_names(); let places: HashMap<&str, usize> = names.iter().enumerate().map(|(i, n)| (n.as_str(), i)).collect(); found.sort_by_key(|a| places.get(a.group.as_str()).copied()) }
        found
    }

    // Actions

    pub fn open_account(&mut self, id: &str) {
        if id == self.active { return }
        let place = |id: &str| self.accounts.iter().position(|a| a.id == id);
        self.swap(place(id) > place(&self.active));
        self.active = id.to_owned();
        motion::start(Id::new(("row in", id)));
        motion::start(Id::new("player in"));
        self.fill_place();
        self.remember()
    }
    /// A click on a row. When the search found a game or slot, that opens too.
    pub fn choose_account(&mut self, id: &str) {
        let hit = self.account(id).and_then(|a| self.find_in(&a));
        sound::play("press", 1.0);
        self.open_account(id);
        if let Some(Hit { game: Some(game), slot, .. }) = hit {
            self.chosen_games.insert(id.to_owned(), game);
            self.remember();
            self.open_library();
            if let Some(slot) = slot { self.edit_slot(&slot) }
        }
    }
    pub fn check(&mut self, id: &str, range: bool) {
        let rows: Vec<String> = self.visible().iter().map(|a| a.id.clone()).collect();
        let (last, now) = (rows.iter().position(|x| *x == self.last_checked), rows.iter().position(|x| x == id));
        if let (true, Some(a), Some(b)) = (range, last, now) { self.checked.extend(rows[a.min(b)..=a.max(b)].iter().cloned()) }
        else if !self.checked.remove(id) { self.checked.insert(id.to_owned()); }
        self.last_checked = id.to_owned();
        sound::play("switch", if self.checked.contains(id) { 1.12 } else { 0.88 })
    }
    pub fn check_all(&mut self) {
        let found = self.visible();
        let all = found.iter().all(|a| self.checked.contains(&a.id));
        for a in found { if all { self.checked.remove(&a.id); } else { self.checked.insert(a.id.clone()); } }
        sound::play("switch", if all { 0.88 } else { 1.12 })
    }
    /// The menu of a group in the list. Only who the list shows is selected, also when the group is folded.
    pub fn group_menu(&mut self, name: &str) {
        let ids: Vec<String> = self.visible().iter().filter(|a| a.group == name).map(|a| a.id.clone()).collect();
        let all = ids.iter().all(|id| self.checked.contains(id));
        self.point_menu(vec![Opt::new(if all { "Deselect Group" } else { "Select Group" }, if all { "x" } else { "check" }).run(move |app| for id in &ids { if all { app.checked.remove(id); } else { app.checked.insert(id.clone()); } })])
    }
    fn favorite(&mut self, id: &str) {
        let Some(a) = self.accounts.iter_mut().find(|a| a.id == id) else { return };
        let mut changed = (**a).clone();
        changed.fav = !changed.fav;
        let fav = changed.fav;
        *a = Rc::new(changed);
        sound::play(if fav { "sparkle" } else { "switch" }, if fav { 1.2 } else { 0.88 });
        self.tell("accounts.edit", json!({"ids": [id], "values": {"fav": fav}}))
    }
    pub fn clear_search(&mut self) { self.search.clear(); self.group.clear(); self.stars = false }
    pub fn toggle_setting(&mut self, section: &str, name: &str) {
        if self.nobody_picked(section, name) { return self.show_picks(section, name) }
        if self.no_webhook(section, name) { return }
        let on = !self.on(section, name);
        self.put(section, name, on)
    }
    pub fn set_theme(&mut self, theme: &str) {
        if self.setting("Interface", "Theme") != theme { sound::play("theme", 1.0); self.put("Interface", "Theme", theme) }
    }
    fn list_menu(&mut self) {
        let mut o = vec![
            Opt::new("Check all logins", "pulse").run(|app| { let all = app.accounts.clone(); app.check_logins(all) }),
            Opt::new("Refresh online status", "refresh").run(|app| app.call_ok("accounts.presence", json!({}), "Online status refreshed")),
            Opt::new("Sort list by name", "sort").run(|app| app.confirm(Dialog::new("Sort by name", "Caliburn").text("Your own order will be replaced."), "Sort", |app| app.call("accounts.sort", json!({}), |app, _| app.put("General", "Sort", "manual")))),
            Opt::line(),
            Opt::new("Select all", "check").run(|app| for a in app.visible() { app.checked.insert(a.id.clone()); }),
            Opt::new("Clear saved games", "bookmark").run(|app| app.clear_saved_games()),
            Opt::new("Import from another manager", "drop").run(|app| app.import_accounts()),
        ];
        if self.undos > 0 { o.insert(0, Opt::new("Undo remove", "undo").note("Ctrl Z").run(|app| app.undo_remove())) }
        self.point_menu(o)
    }
    pub fn check_logins(&mut self, accounts: Vec<Rc<Account>>) {
        let ids: Vec<String> = accounts.iter().map(|a| a.id.clone()).collect();
        self.call("accounts.check", json!({"ids": ids}), move |app, _| {
            let expired = ids.iter().filter(|id| app.account(id).is_some_and(|a| a.expired)).count();
            let text = if expired > 0 { plural(expired, "account") + " expired" } else if ids.len() == 1 { "The login works".into() } else { "All logins work".into() };
            app.toast(super::layers::Toast::new(if expired > 0 { "warn" } else { "ok" }, text))
        })
    }
    pub fn close_all(&mut self) {
        let close = |app: &mut App| app.call("players.closeAll", json!({}), |app, v| {
            let (windows, left, still) = (int(&v, "windows") as usize, int(&v, "left"), int(&v, "still"));
            if still > 0 { return app.bad(&format!("{still} could not be closed")) }
            if windows == 0 && left == 0 { return app.toast(super::layers::Toast::new("info", "Roblox is not running")) }
            let parts: Vec<String> = [(windows > 0).then(|| plural(windows, "window")), (left > 0).then(|| format!("{left} without a window"))].into_iter().flatten().collect();
            app.toast(super::layers::Toast::new("ok", parts.join(", ")).title("Roblox closed"))
        });
        self.call("players.windows", json!({}), move |app, v| match v.as_u64().unwrap_or(0) as usize {
            0 => close(app),
            n => app.confirm(Dialog::new("Close all Roblox", "Caliburn").text(format!("{} will close, also those not started here.", plural(n, "window"))).danger(), "Close all", close),
        })
    }
    pub fn multi_off(&self) -> bool { matches!(self.blocker.as_str(), "roblox" | "other") }

    // Window

    pub fn draw_shell(&mut self, ui: &mut Ui) {
        let shell = self.shell;
        let whole = self.window.before.is_some();
        let (radius, inner) = if whole { (0.0, shell) } else { (24.0, shell.shrink(1.0)) };
        self.edges(ui);
        let (scale, alpha) = if self.leaving { let t = motion::part(Id::new("shell out"), 0.2); (1.0 - 0.12 * t * t, 1.0 - t * t) } else { let t = motion::part(Id::new("shell in"), 0.7); (0.8 + 0.2 * motion::settle(t), (t / 0.35).min(1.0)) };
        ui.set_opacity(alpha);
        moved(ui, pos2(shell.center().x, shell.top() + shell.height() * 0.45), scale, Vec2::ZERO, |ui| {
            let c = pal();
            if !whole { shadow(ui.painter(), shell, radius, 4.0, 12.0, rgba(0x05040799)) }
            ui.painter().rect_filled(shell, radius, c.shell);
            if !self.player_covers() {
                let top = self.draw_header(ui, inner, (radius - 1.0).max(0.0));
                self.draw_work(ui, Rect::from_min_max(pos2(inner.left(), top), inner.max), (radius - 1.0).max(0.0))
            }
            if !whole { border(ui.painter(), shell, radius, 1.0, rgba(0xffb4ce6b)) }
        });
        ui.set_opacity(1.0)
    }

    /// Resizing at the sides. Each part lies over everything else.
    fn edges(&mut self, _: &mut Ui) {
        if self.window.before.is_some() || self.leaving { return }
        use egui::ResizeDirection::*;
        let s = self.ctx.content_rect();
        let (l, t, r, b) = (s.left(), s.top(), s.right(), s.bottom());
        for (i, (box_, way, cursor)) in [
            (Rect::from_min_max(pos2(l + 14.0, t), pos2(r - 14.0, t + 12.0)), North, CursorIcon::ResizeVertical), (Rect::from_min_max(pos2(l + 14.0, b - 12.0), pos2(r - 14.0, b)), South, CursorIcon::ResizeVertical),
            (Rect::from_min_max(pos2(l, t + 14.0), pos2(l + 12.0, b - 14.0)), West, CursorIcon::ResizeHorizontal), (Rect::from_min_max(pos2(r - 12.0, t + 14.0), pos2(r, b - 14.0)), East, CursorIcon::ResizeHorizontal),
            (at(l, t, 16.0, 16.0), NorthWest, CursorIcon::ResizeNwSe), (at(r - 16.0, b - 16.0, 16.0, 16.0), SouthEast, CursorIcon::ResizeNwSe), (at(r - 16.0, t, 16.0, 16.0), NorthEast, CursorIcon::ResizeNeSw), (at(l, b - 16.0, 16.0, 16.0), SouthWest, CursorIcon::ResizeNeSw),
        ].into_iter().enumerate() {
            let id = Id::new(("edge", i));
            layer(id, Order::Foreground, box_).show(&self.ctx, |ui| {
                let resp = ui.allocate_rect(box_, Sense::drag()).on_hover_cursor(cursor);
                if resp.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed()) && Window::button_down() { ui.ctx().send_viewport_cmd(egui::ViewportCommand::BeginResize(way)) }
            });
        }
    }
    fn drag_window(&mut self) {
        if !Window::button_down() { return }
        if self.window.before.is_some() { let top = self.on("Interface", "AlwaysOnTop"); self.window.free_under_mouse(top) }
        self.ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag)
    }

    fn draw_header(&mut self, ui: &mut Ui, inner: Rect, radius: f32) -> f32 {
        let c = pal();
        let page = self.ctx.content_rect();
        let (low, narrow) = (page.height() <= 720.0, page.width() <= 970.0);
        let band = Rect::from_min_size(inner.min, vec2(inner.width(), if low { 118.0 } else { 146.0 }));
        let tall = Rect::from_min_size(band.min, vec2(band.width(), band.height() + 40.0));
        let p = ui.painter().with_clip_rect(band.intersect(ui.clip_rect()));

        let resp = ui.interact(band, Id::new("header"), Sense::click_and_drag());
        if resp.double_clicked() { let top = self.on("Interface", "AlwaysOnTop"); self.window.toggle_maximized(top) } else if resp.drag_started_by(egui::PointerButton::Primary) { self.drag_window() }

        gradient(&p, tall, radius, 105.0, &[(0.0, c.light), (0.51, c.light), (1.0, c.band_end)]);
        if c.night < 1.0 && !c.plain { glow(&p, pos2(band.left() + band.width() * 0.99, band.top() + band.height() * 1.08), vec2(band.width() * 0.9, band.height() * 0.98), fade(rgba(0xff72aa73), 1.0 - c.night)) }
        let slide = entered(0.0, 0.9);
        let mut art_p = p.clone();
        art_p.multiply_opacity((slide * 2.0).min(1.0));
        let shift = 60.0 * (1.0 - motion::settle(slide));
        if narrow { self.banner(&art_p, band.expand2(vec2(0.0, 3.0)).translate(vec2(shift, 0.0)), tall, 1.01, 15.0, 0.5, [0.32, 0.56], [120.0, 19.0], radius) } else { self.banner(&art_p, band.expand2(vec2(0.0, 3.0)).translate(vec2(shift, 0.0)), tall, 1.02, 130.0, 0.7, [0.36, 0.55], [190.0, 130.0], radius) }

        // Below the logo: how many run, how many there are
        let running = self.accounts.iter().filter(|a| a.running()).count();
        let font = outfit(13.0, 620);
        let y = band.bottom() - if low { 12.0 } else { 18.0 } - 30.0;
        let mut x = band.left() + 29.0;
        let first = [format!("{running} running"), plural(self.accounts.len(), "account")];
        let w = width(&p, &first[0], font.clone()) + 41.0;
        let r = at(x, y, w, 30.0);
        if c.plain { p.rect_filled(r, 15.0, c.btn_b); border(&p, r, 15.0, 1.0, c.edge) } else {
            shadow(&p, r, 15.0, 3.0, 9.0, rgba(0x41092233));
            p.rect_filled(r, 15.0, rgba(0x1a101df2));
        }
        let beat = if running > 0 { motion::drift(ui.ctx(), 2.2, 0.0, 0.08) } else { 0.0 };
        dot(&p, pos2(r.left() + 16.5, r.center().y), if running > 0 { c.live() } else { rgb(0x948295) }, running > 0, beat);
        text_in(&p, Rect::from_min_max(pos2(r.left() + 28.0, r.top()), r.max), &first[0], font.clone(), if c.plain { c.btn_text } else { rgb(0xffffff) });
        x += w + 7.0;
        let w = width(&p, &first[1], font.clone()) + 49.0;
        let r = at(x, y, w, 30.0);
        p.rect_filled(r, 15.0, if c.plain { c.btn_b } else { rgba(0xff90b839) });
        border(&p, r, 15.0, 1.0, if c.plain { c.edge } else { rgba(0xe975a14a) });
        mark(&p, pos2(r.left() + 21.0, r.center().y), "users", 14.0, if c.plain { c.btn_icon } else { c.summary_icon });
        text_in(&p, Rect::from_min_max(pos2(r.left() + 36.0, r.top()), r.max), &first[1], font.clone(), if c.plain { c.btn_text } else { c.ink });
        x += w + 7.0;
        if self.multi_off() {
            let w = width(&p, "Multi Roblox is off", outfit(13.0, 670)) + 51.0;
            let r = at(x, y, w, 30.0);
            let id = Id::new("multi off");
            let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            hot(&resp);
            let s = press_scale(&resp, 1.05, 0.93);
            moved(ui, r.center(), s, Vec2::ZERO, |ui| {
                let p = ui.painter();
                shadow(p, r, 15.0, 3.0, 9.0, rgba(0x41092233));
                p.rect_filled(r, 15.0, raw(0xffcf78));
                mark(p, pos2(r.left() + 22.0, r.center().y), "alert", 14.0, raw(0xa35200));
                text_in(p, Rect::from_min_max(pos2(r.left() + 38.0, r.top()), r.max), "Multi Roblox is off", outfit(13.0, 670), raw(0x4d2b00));
            });
            if resp.clicked() { sound::play("press", 1.0); self.tell("multi.fix", json!({})) }
            x += w + 7.0;
        }

        // The dots that fade in and out over the whole header
        let field = Rect::from_min_max(pos2(band.left() - 3.0, y - 107.0), pos2((x - 7.0 + 900.0).max(band.right() + 28.0), y + 55.0));
        let tone = rgba(0xed679d62);
        let veil = NONE;
        dots_in(&p.with_clip_rect(band.intersect(field).intersect(p.clip_rect())), Rect::from_min_max(band.min, band.max + vec2(0.0, 40.0)), radius, field, 6.0, 116.0, &[(0.37, veil), (0.47, fade(tone, 0.4)), (0.53, veil), (0.89, veil), (0.98, tone)]);
        stripe(&p, band);

        if !narrow && !c.plain {
            for (x, y, size, color, delay, strong) in [(band.left() + band.width() * 0.49 + 15.0, 0.34, 30.0, c.pink, 0.0, 1.0), (band.left() + band.width() * 0.46 + 7.5, 0.65, 15.0, c.pink, 1.3, 0.65), (band.right() - 36.0 - 11.5, 0.61, 23.0, Color32::WHITE, 2.4, 1.0)] {
                let t = motion::drift(ui.ctx(), 4.2, delay, 0.08);
                Mark::new("spark", size, fade(color, strong)).fill(true).turn(9.0 + 14.0 * t).grow(1.0 + 0.16 * t).draw(&p, pos2(x, band.top() + band.height() * y + size / 2.0))
            }
        }

        // Logo
        let (size, top, gap) = if low { (38.0, 8.0, 3.0) } else { (50.0, 20.0, 5.0) };
        let come = entered(0.06, 0.8);
        let left = band.left() + 34.0 - 60.0 * (1.0 - motion::bounce(come));
        let mut p = p.clone();
        p.multiply_opacity((come * 3.0).min(1.0));
        logo(ui, &p, pos2(left, band.top() + top), size, gap);

        // Buttons of the window
        let night = c.night > 0.5;
        let mut x = band.right() - 14.0 - 32.0;
        for (icon, tip) in [("x", "Close"), ("minus", "Minimize"), ("shrink", "Small window"), ("gear", "Settings"), if night { ("sun", "Light") } else { ("moon", "Dark") }, ("search", "Search (Ctrl K)")] {
            let b = Ic::new(icon, tip).dark();
            let b = if matches!(icon, "x" | "sun" | "moon") { b.mute() } else { b };
            if b.show(ui, at(x, band.top() + 13.0, 32.0, 32.0), Id::new(("window", tip))) {
                match icon { "x" => self.leave_app(), "minus" => self.window.minimize(), "shrink" => self.show_pill(), "gear" => self.open_settings(None), "search" => self.open_find(), _ => self.set_theme(if night { "sakura" } else { "midnight" }) }
            }
            x -= 38.0
        }
        band.bottom()
    }

    fn draw_work(&mut self, ui: &mut Ui, r: Rect, radius: f32) {
        let c = pal();
        let page = self.ctx.content_rect();
        let small = page.width() <= 1050.0;
        let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        let tall = Rect::from_min_max(pos2(r.left(), r.top() - 40.0), r.max);
        for (name, alpha) in [("Background-Light", 1.0 - c.night), ("Background-Dark", c.night)] {
            if alpha <= 0.0 { continue }
            for (t, size, part, [zoom, x, y]) in arts(name) {
                // It always fills everything. Faces are mostly in the upper half.
                let w = (r.width() * zoom.unwrap_or(100.0).max(100.0) / 100.0).max(r.height() / size.y * size.x);
                let h = w * size.y / size.x;
                let white = Color32::from_white_alpha((alpha * part * 255.0) as u8);
                let (x, y) = (x.unwrap_or(50.0) / 100.0, y.unwrap_or(30.0) / 100.0);
                picture_mask(&p, tall, radius, t, at(r.left() + (r.width() - w) * x, r.top() + (r.height() - h) * y, w, h), 0.0, &[(0.0, white), (1.0, white)])
            }
        }
        gradient(&p, tall, radius, 180.0, &[(0.0, c.work_a), (40.0 / tall.height(), c.work_a), (0.40, c.work_b), (0.80, c.work_c), (1.0, c.work_d)]);

        let pad = if small { 12.0 } else { 18.0 };
        let gap = if small { 8.0 } else { 11.0 };
        let (left, right, y) = (r.left() + pad, r.right() - pad, r.top() + 16.0);

        // Bar
        let gw = if small { 188.0 } else { 221.0 };
        let g = at(left, y, gw, 40.0);
        let label = if self.group.is_empty() { "All groups".to_owned() } else { own(&group_label(&self.group)) };
        risen(ui, g, entered(0.0, 0.6), true, |ui| self.dd(ui, g, Id::new("groups"), "folder", &label, BIG, |app| {
            let mut options = vec![Opt::new("All groups", "folder").count(app.accounts.len())];
            options.extend(app.group_names().into_iter().map(|n| Opt::new(group_label(&n), "folder").mine().count(app.accounts.iter().filter(|a| a.group == n).count()).value(n)));
            options.push(Opt::line());
            options.push(Opt::new("Manage groups", "settings").run(|app| app.manage_groups()));
            options.push(Opt::title("Tags"));
            options.extend(app.tags.iter().map(|t| { let name = t.name.clone(); Opt::new(t.name.clone(), if app.tag_filter() == Some(&t.name) { "check" } else { "tag" }).tint(t.color).count(app.accounts.iter().filter(|a| a.tags.contains(&t.name)).count()).run(move |app| { app.search = if app.tag_filter() == Some(&name) { String::new() } else { format!("#{name}") }; app.rows_top = true }) }));
            options.push(Opt::new("Manage tags", "settings").run(|app| app.manage_tags()));
            Menu::new(options, app.group.clone(), |app, o| { app.group = o.value.clone(); app.rows_top = true })
        }));
        let mut x = right;
        for (i, (b, id)) in [(Btn::new("Add account", "plus").pink(), 4), (Btn::new("Account control", "settings"), 3), (Btn::new("Servers", "globe"), 2)].into_iter().enumerate() {
            let b = b.pad(if small { 10.0 } else { 14.0 });
            let w = b.width(ui);
            x -= w;
            let r = at(x, y, w, 40.0);
            risen(ui, r, entered(0.2 - 0.05 * i as f32, 0.6), true, |ui| if b.show(ui, r, Id::new(("bar", id))) { match id { 4 => self.add_account(), 3 => self.open_control(None), _ => self.open_servers(None) } });
            x -= gap;
        }
        let find = Rect::from_min_max(pos2(left + gw + gap, y), pos2(x, y + 40.0));
        risen(ui, find, entered(0.05, 0.6), true, |ui| {
            let mut text = std::mem::take(&mut self.search);
            let more = !text.is_empty();
            let typed = Text::new("Search names, descriptions, games…").icon("search").key(if small || more { "" } else { "Ctrl F" }).radius(11.0).show(ui, find, Id::new("query"), &mut text);
            self.search = text;
            if typed.changed { self.rows_top = true }
            if more && Ic::new("x", "Clear").size(14.0).show(ui, at(find.right() - 36.0, find.center().y - 14.0, 28.0, 28.0), Id::new("query clear")) { self.search.clear(); self.rows_top = true }
        });

        // Two cards
        let (top, bottom) = (y + 55.0, r.bottom() - 48.0);
        let space = if small { 10.0 } else { 15.0 };
        let wide = right - left - space;
        let side = if small { 322.0 } else { (wide / 2.81).max(333.0) };
        let list = Rect::from_min_max(pos2(left, top), pos2(right - side - space, bottom));
        let panel = Rect::from_min_max(pos2(right - side, top), pos2(right, bottom));
        risen(ui, list, entered(0.12, 0.6), false, |ui| self.draw_list(ui, list, small));
        risen(ui, panel, entered(0.2, 0.6), false, |ui| self.draw_inspector(ui, panel, small));

        // Footer
        let foot = Rect::from_min_max(pos2(left + 5.0, bottom), pos2(right - 5.0, r.bottom()));
        let p = ui.painter().clone();
        let (icon, text) = if self.problem.is_empty() { ("lock", "Saved on this PC".to_owned()) } else { ("alert", self.problem.clone()) };
        mark(&p, pos2(foot.left() + 7.5, foot.center().y), icon, 15.0, c.pink);
        text_in(&p, Rect::from_min_max(pos2(foot.left() + 24.0, foot.top()), foot.max), &text, outfit(12.5, 500), c.dim);
        let mut x = foot.right();
        for (text, icon) in [("Shortcuts", "help"), ("Manage groups", "folder"), ("Search · Ctrl K", "search")] {
            let b = Btn::new(text, icon).bare().small().pad(7.0);
            let w = b.width(ui);
            x -= w;
            if b.show(ui, Rect::from_center_size(pos2(x + w / 2.0, foot.center().y), vec2(w, 26.0)), Id::new(("foot", text))) { match icon { "help" => self.help(), "folder" => self.manage_groups(), _ => self.open_find() } }
            x -= 9.0;
        }
    }

    // List

    fn draw_list(&mut self, ui: &mut Ui, r: Rect, small: bool) {
        let c = pal();
        let page = self.ctx.content_rect();
        let found = self.visible();
        let p = ui.painter().clone();
        gradient(&p, r, 16.0, 119.0, &[(0.0, c.card_a), (0.8, c.card_b), (1.0, c.card_b)]);

        // Heading
        let bar = at(r.left() + 16.0, r.top() + 1.0, r.width() - 32.0, 58.0);
        let mid = bar.center().y;
        mark(&p, pos2(bar.left() + 9.0, mid), "users", 18.0, c.pink);
        let x = text_in(&p, Rect::from_min_max(pos2(bar.left() + 27.0, bar.top()), bar.max), "Accounts", outfit(18.0, 735), c.text) + 9.0;
        let b = badge(&p, pos2(x, mid - 10.0), &found.len().to_string(), "", 100.0);
        let sort = self.sort_by();
        let sort_text = if sort == "manual" { "Sort" } else { SORTS.iter().find(|s| s.0 == sort).map_or("Sort", |s| s.1) };
        let sort_wide = (width(&p, sort_text, outfit(13.0, 620)) + 32.0).min(145.0);
        let two = page.width() <= 880.0 || b.right() + 12.0 > bar.right() - 131.0 - sort_wide - scope_width(ui, "Search all slots", 13.0);
        let mut x = bar.right() - 29.0;
        if Ic::new("dots", "More").show(ui, at(x, mid - 14.0, 29.0, 28.0), Id::new("list more")) { self.list_menu() }
        x -= 9.0;
        x -= sort_wide;
        self.sort_button(ui, at(x, mid - 15.0, sort_wide, 30.0), sort_text);
        let hide = self.on("General", "HideUsernames");
        x -= 38.0;
        if Ic::new(if hide { "hidden" } else { "eye" }, if hide { "Show usernames" } else { "Hide usernames" }).on(hide).mute().show(ui, at(x, mid - 14.0, 29.0, 28.0), Id::new("hide names")) { sound::play("switch", 1.0); self.toggle_setting("General", "HideUsernames") }
        x -= 38.0;
        if Ic::new("star", "Favorites only").on(self.stars).fill(self.stars).mute().show(ui, at(x, mid - 14.0, 29.0, 28.0), Id::new("stars only")) { self.stars = !self.stars; sound::play("switch", if self.stars { 1.12 } else { 0.88 }) }
        let sw = scope_width(ui, "Search all slots", 13.0);
        let spot = if two { pos2(bar.left(), bar.bottom() - 6.0) } else { x -= 17.0 + sw; pos2(x, mid - 14.0) };
        if scope(ui, spot, 28.0, Id::new("list scope"), &mut false, "Search all slots", 13.0).0 { let text = self.search.clone(); self.open_finder(text) }
        rule(&p, b.right() + 13.0..=x - 9.0, mid, true);

        // Heads of the columns
        let mut y = r.top() + 59.0 + if two { 26.0 } else { 0.0 };
        let (pad, gap) = if small { (8.0, 6.0) } else { (13.0, 9.0) };
        let lines = Rect::from_min_max(pos2(r.left() + 7.0, y), pos2(r.right() - 7.0, y));
        if c.heads {
            let head = at(r.left() + 1.0, y, r.width() - 2.0, 34.0);
            p.rect_filled(head, 0.0, rgba(0x0d08104f));
            for y in [head.top() + 0.5, head.bottom() - 0.5] { p.hline(head.x_range(), y, (1.0, rgba(0xffe6f314))); }
            let g = grid(lines, pad, gap, self.sync_room());
            let all = !found.is_empty() && found.iter().all(|a| self.checked.contains(&a.id));
            if check(ui, at(g.check + 2.0, head.center().y - 8.0, 16.0, 16.0), Id::new("check all"), all).on_hover_text(tr("Select all")).clicked() { self.check_all() }
            for (x, w, text) in [(g.name, g.name_w, "Account"), (g.desc + 4.0, g.desc_w, "Description"), (g.state + 10.0, 96.0, "Status")] { text_in(&p, at(x, head.top(), w, 34.0), text, outfit(12.0, 540), c.dim); }
            y += 34.0;
        }

        // Rows
        let low = r.bottom() - 56.0;
        let view = Rect::from_min_max(pos2(r.left() + 1.0, y), pos2(r.right() - 1.0, low));
        p.rect_filled(view, 0.0, rgba(0x140e161a));
        self.draw_rows(ui, view, &found, pad, gap, page.height() <= 720.0);

        // Range
        let range = Rect::from_min_max(pos2(r.left() + 1.0, low), pos2(r.right() - 1.0, r.bottom() - 1.0));
        let q = p.with_clip_rect(range.intersect(p.clip_rect()));
        q.rect_filled(Rect::from_min_max(pos2(range.left(), range.top() - 20.0), range.max), 15.0, rgba(0x1a111c61));
        p.hline(range.x_range(), range.top() + 0.5, (1.0, c.edge));
        border(&p, r, 16.0, 1.0, c.edge);
        self.draw_range(ui, range.shrink2(vec2(13.0, 0.0)), found.len());
    }

    fn sort_button(&mut self, ui: &mut Ui, r: Rect, text: &str) {
        self.dd_with(ui, r, Id::new("sort"), |app| {
            let mut options: Vec<Opt> = SORTS.iter().map(|(value, label, icon)| Opt::new(*label, icon).value(*value)).collect();
            options.push(Opt::line());
            options.push(Opt::new(if app.on("General", "ShowGroups") { "Hide group headings" } else { "Show group headings" }, "folder").run(|app| app.toggle_setting("General", "ShowGroups")));
            Menu { width: 210.0, search: Some(false), ..Menu::new(options, app.sort_by(), |app, o| app.put("General", "Sort", &o.value)) }
        }, |ui, resp, open| {
            let c = pal();
            let was = motion::on(resp.id.with("was"), resp.hovered() || open);
            let s = press_scale(resp, 1.0, 0.93);
            moved(ui, r.center(), s, Vec2::ZERO, |ui| {
                if was > 0.0 { ui.painter().rect_filled(r, 9.0, fade(rgba(0xffbad011), was)); }
                let color = mix(c.dim, c.rose, was);
                mark(ui.painter(), pos2(r.left() + 13.0, r.center().y), "sort", 16.0, color);
                text_in(ui.painter(), Rect::from_min_max(pos2(r.left() + 27.0, r.top()), r.max), text, outfit(13.0, 620), color);
            })
        })
    }

    fn draw_rows(&mut self, ui: &mut Ui, view: Rect, found: &[Rc<Account>], pad: f32, gap: f32, low: bool) {
        let c = pal();
        if found.is_empty() { return self.draw_empty(ui, view) }
        let high = if low { 48.0 } else { 54.0 };
        // What stands where
        enum Line { Group(String, usize, bool), Row(Rc<Account>) }
        let mut lines: Vec<(f32, f32, Line)> = vec![];
        let mut y = 5.0;
        let grouped = self.grouped();
        let searching = !self.search.trim().is_empty();
        let mut rest = found;
        for group in if grouped { self.group_names().into_iter().map(Some).collect() } else { vec![None] } {
            let n = rest.iter().position(|a| group.as_ref().is_some_and(|g| *g != a.group)).unwrap_or(rest.len());
            let (rows, after) = rest.split_at(n);
            rest = after;
            if let Some(name) = group {
                // Empty groups are there to drop accounts on.
                if rows.is_empty() && (searching || self.stars) { continue }
                let closed = self.closed.contains(&name) && !searching;
                lines.push((y + 7.0, 28.0, Line::Group(name, rows.len(), closed)));
                y += 38.0;
                if closed { continue }
            }
            for a in rows { lines.push((y, high, Line::Row(a.clone()))); y += high + 2.0 }
        }
        let all = y + 5.0;

        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(view).id_salt("rows"));
        child.set_clip_rect(view.intersect(ui.clip_rect()));
        let mut area = egui::ScrollArea::vertical().id_salt("rows").auto_shrink([false, false]).max_height(view.height());
        if std::mem::take(&mut self.rows_top) { area = area.vertical_scroll_offset(0.0) }
        let q = self.ctx.input(|i| i.pointer.interact_pos());
        let mut over: (Option<String>, Option<(String, bool)>, f32) = (None, None, 0.0);
        area.show(&mut child, |ui| {
            let (room, _) = ui.allocate_exact_size(vec2(view.width(), all), Sense::hover());
            let wide = view.width() - 12.0 - if all > view.height() { 5.0 } else { 0.0 };
            let left = view.left() + 6.0;
            for (y, h, line) in &lines {
                match line {
                    Line::Group(name, count, closed) => {
                        let id = Id::new(("group", name));
                        let y = motion::soft(id.with("y"), *y);
                        let r = at(left + 2.0, room.top() + y, wide - 4.0, *h);
                        if !r.intersects(ui.clip_rect()) { continue }
                        let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                        hot(&resp);
                        let held = self.drag.as_ref().is_some_and(|d| d.on) && q.is_some_and(|q| r.contains(q));
                        if held { over.0 = Some(name.clone()) }
                        let p = ui.painter();
                        if held { p.rect_filled(r, 9.0, rgba(0xff95b930)); border(p, r, 9.0, 1.0, c.pink) } else if resp.hovered() { p.rect_filled(r, 9.0, rgba(0xffbad011)); }
                        let turn = motion::spring(id.with("turn"), if *closed { -90.0 } else { 0.0 });
                        let b = Rect::from_center_size(pos2(r.left() + 18.0, r.center().y), Vec2::splat(18.0));
                        p.rect_filled(b, 6.0, rgba(0xff88b41c));
                        Mark::new("down", 12.0, c.pink).thick(2.5).turn(turn).draw(p, b.center());
                        let x = text_in(p, Rect::from_min_max(pos2(b.right() + 8.0, r.top()), r.max), &own(&group_label(name)), outfit(12.5, 670), c.rose) + 8.0;
                        let x = text_in(p, Rect::from_min_max(pos2(x, r.top()), r.max), &count.to_string(), outfit(12.0, 430), rgb(0xb79fb4)) + 12.0;
                        rule(p, x..=r.right() - 9.0, r.center().y, false);
                        if resp.secondary_clicked() && *count > 0 { self.group_menu(name) }
                        if resp.clicked() {
                            if *closed { self.closed.remove(name); } else { self.closed.insert(name.clone()); }
                            sound::play("fold", if *closed { 1.15 } else { 0.9 });
                            self.remember()
                        }
                    }
                    Line::Row(a) => {
                        let id = Id::new(("row", &a.id));
                        let y = motion::soft(id.with("y"), *y);
                        let r = at(left, room.top() + y, wide, *h);
                        if self.show_row == a.id { self.show_row.clear(); ui.scroll_to_rect(r.expand2(vec2(0.0, 5.0)), None) }
                        if !r.intersects(ui.clip_rect()) { continue }
                        if let Some(d) = self.drag.as_ref().filter(|d| d.on) && !d.ids.contains(&a.id) && let Some(q) = q.filter(|q| r.expand2(vec2(0.0, 1.0)).contains(*q)) { let after = q.y > r.center().y; over.1 = Some((a.id.clone(), after)); over.2 = if after { r.bottom() + 1.0 } else { r.top() - 1.0 } }
                        self.draw_row(ui, r, a, id, pad, gap)
                    }
                }
            }
            // Near the edges the list moves along.
            if let (Some(d), Some(q)) = (&self.drag, q) && d.on {
                let step = 540.0 * ui.input(|i| i.stable_dt).min(0.05);
                if q.y < view.top() + 36.0 { ui.scroll_with_delta(vec2(0.0, step)) }
                if q.y > view.bottom() - 36.0 { ui.scroll_with_delta(vec2(0.0, -step)) }
                ui.ctx().request_repaint()
            }
        });

        let Some(d) = &mut self.drag else { return };
        d.group = over.0;
        d.target = over.1;
        if d.on && d.target.is_some() {
            let y = motion::soft(Id::new("insert"), over.2);
            let r = Rect::from_min_max(pos2(view.left() + 11.0, y - 1.5), pos2(view.right() - 11.0, y + 1.5));
            shadow(ui.painter(), r, 1.5, 0.0, 10.0, rgb(0xff6d9e));
            ui.painter().rect_filled(r, 1.5, c.pink);
        }
        if !self.ctx.input(|i| i.pointer.primary_down()) {
            let Some(d) = self.drag.take().filter(|d| d.on) else { return };
            if d.target.is_none() && d.group.is_none() { return }
            sound::play("switch", 1.0);
            let group = d.group.or_else(|| if grouped { d.target.as_ref().and_then(|t| self.account(&t.0)).map(|a| a.group.clone()) } else { None });
            self.tell("accounts.move", json!({"ids": d.ids, "target": d.target.as_ref().map(|t| &t.0), "after": d.target.as_ref().is_some_and(|t| t.1), "group": group}))
        }
    }

    fn draw_empty(&mut self, ui: &mut Ui, view: Rect) {
        let c = pal();
        let p = ui.painter().clone();
        if !self.accounts.is_empty() {
            let empty = self.search.trim().is_empty() && !self.stars;
            text_mid(&p, at(view.left(), view.top() + 32.0, view.width(), 20.0), if empty { "This group is empty" } else { "No accounts found" }, outfit(14.0, 500), c.dim);
            let b = Btn::new(if empty { "Show all groups" } else { "Clear search" }, "");
            let w = b.width(ui);
            if b.show(ui, at(view.center().x - w / 2.0, view.top() + 68.0, w, 40.0), Id::new("clear search")) { self.clear_search() }
            return
        }
        let bob = motion::drift(ui.ctx(), 3.2, 0.0, 0.04);
        if let Some((t, _)) = art("Chibi") { turned(&p, pos2(view.center().x, view.top() + 78.0 - 7.0 * bob), Vec2::splat(92.0), t, WHOLE, (3.0 * bob).to_radians(), Color32::WHITE) }
        text_mid(&p, at(view.left(), view.top() + 140.0, view.width(), 20.0), "No accounts yet", outfit(14.0, 500), c.dim);
        let (a, b) = (Btn::new("Add account", "plus").pink(), Btn::new("Import from another manager", "drop"));
        let (wa, wb) = (a.width(ui), b.width(ui));
        let x = view.center().x - (wa + wb + 10.0) / 2.0;
        if a.show(ui, at(x, view.top() + 176.0, wa, 40.0), Id::new("empty add")) { self.add_account() }
        if b.show(ui, at(x + wa + 10.0, view.top() + 176.0, wb, 40.0), Id::new("empty import")) { self.import_accounts() }
    }

    fn draw_row(&mut self, ui: &mut Ui, r: Rect, a: &Rc<Account>, id: Id, pad: f32, gap: f32) {
        let c = pal();
        let active = a.id == self.active;
        let resp = ui.interact(r, id, Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
        hot(&resp);
        let g = grid(r, pad, gap, self.sync_room());
        // Over the buttons of the row it still counts as the row.
        let over = ui.rect_contains_pointer(r) && self.drag.is_none();
        let dragged = self.drag.as_ref().is_some_and(|d| d.on && d.ids.contains(&a.id));
        let mut scale = 0.985 + 0.015 * motion::bounce(motion::part(Id::new(("row in", &a.id)), 0.45));
        let mut shift = 0.0;
        let mut alpha = if dragged { 0.35 } else { 1.0 };
        let mut fresh = 0.0;
        if self.fresh == a.id { let t = motion::part(Id::new("new row"), 0.8); if t < 1.0 { shift = -40.0 * (1.0 - motion::bounce(t)); alpha *= (t * 3.0).min(1.0); fresh = 1.0 - t; } }
        if scale > 0.9999 { scale = 1.0 }
        faded(ui, alpha, |ui| moved(ui, r.center(), scale, vec2(shift, 0.0), |ui| {
            let p = ui.painter().clone();
            let on = motion::on(id.with("active"), active);
            if on > 0.0 {
                gradient(&p, r, 10.0, 105.0, &[(0.0, fade(rgb(0x512c3d), on)), (1.0, fade(rgba(0x392333e6), on))]);
                border(&p, r, 10.0, 1.0, fade(rgba(0xff9db880), on));
                let bar = Rect::from_min_max(pos2(r.left() - 1.0, r.top() + 11.0), pos2(r.left() + 2.0, r.bottom() - 11.0));
                shadow(&p, bar, 1.5, 0.0, 9.0, fade(rgba(0xff81a984), on));
                p.rect_filled(bar, 1.5, fade(c.pink, on));
            } else {
                if over { p.rect_filled(r, 10.0, rgba(0xffffff0a)); }
                p.hline(r.left() + 8.0..=r.right() - 8.0, r.bottom() - 0.5, (1.0, rgba(0xfff0fc12)));
            }
            if fresh > 0.0 { p.rect_filled(r, 10.0, fade(rgba(0xff95b955), fresh)); }

            let mid = r.center().y;
            let hit = check(ui, at(g.check + 2.0, mid - 8.0, 16.0, 16.0), id.with("check"), self.checked.contains(&a.id));
            if hit.clicked() { let shift = ui.input(|i| i.modifiers.shift); self.check(&a.id, shift) }

            // Picture
            let grown = motion::spring(id.with("face"), if over { 1.07 } else { 1.0 });
            let face = Rect::from_center_size(pos2(g.face + 17.0, mid), Vec2::splat(34.0 * grown));
            let picture = self.face(a);
            avatar(&p, face, picture);
            if self.on("General", "ShowPresence") && a.presence > 0 {
                let s = motion::spring_from(id.with("here"), 0.4, 1.0);
                let at_ = pos2(g.face + 34.0 - 4.5, mid + 17.0 - 4.5);
                p.circle_filled(at_, 5.5 * s, rgb(0x1c121d));
                p.circle_filled(at_, 3.2 * s, match a.presence { 2 => raw(0x02b757), 3 => raw(0x7a4cf0), _ => raw(0x00a2ff) });
                let tip = if a.playing.is_empty() { ["", "Online", "In game", "In Studio"][a.presence.clamp(0, 3) as usize] } else { &a.playing };
                tooltip(ui, Rect::from_center_size(at_, Vec2::splat(12.0)), tip)
            }

            // Name
            let name = self.name(a);
            let end = text_in(&p, at(g.name, mid - 18.5, g.name_w, 19.0), &own(&name), outfit(14.5, 670), c.text);
            text_in(&p, at(g.name, mid + 2.0, g.name_w, 16.0), &format!("@{}", self.shown(a)), outfit(12.0, 430), if active { rgb(0xf3bbd2) } else { rgb(0xbca9bf) });
            if a.aging >= 0.0 && !self.on("General", "DisableAgingAlert") {
                let q = pos2((end + 9.5).min(g.name + g.name_w - 4.0), mid - 9.0);
                p.circle_filled(q, 3.5, Color32::from_rgb((255.0 - 5.0 * a.aging) as u8, (204.0 - 178.0 * a.aging) as u8, (77.0 - 64.0 * a.aging) as u8));
                tooltip(ui, Rect::from_center_size(q, Vec2::splat(12.0)), "Not used for more than 20 days")
            }

            // Description, or where the search was found
            let hit = self.find_in(a).unwrap_or(Hit { label: a.desc.clone(), game: None, slot: None });
            let label = hit.label.replace('\n', " ");
            let mut d = at(g.desc, r.top(), g.desc_w, r.height());
            if !a.tags.is_empty() { d.min.x = self.draw_tags(ui, d, a).min(d.right()) }
            text_in(&p, d, if label.is_empty() && a.tags.is_empty() { "—".into() } else { own(&label) }.as_str(), outfit(13.5, 430), if hit.game.is_some() { c.rose } else { rgb(0xe1d5e0) });
            if !label.is_empty() && width(&p, &label, outfit(13.5, 430)) > d.width() { tooltip(ui, d.shrink2(vec2(0.0, 14.0)), &hit.label) }

            // Status
            self.status(ui, pos2(g.state, mid), a, true);
            if a.running() {
                let show = motion::on(id.with("close"), over);
                let grown = motion::spring(id.with("close size"), if over { 1.0 } else { 0.6 });
                if show > 0.0 {
                    let b = Rect::from_center_size(pos2(g.star - gap - 12.0, mid), Vec2::splat(28.0));
                    let resp = ui.interact(b, id.with("stop"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                    hot(&resp);
                    let s = press_scale(&resp, 1.14, 0.88);
                    faded(ui, show, |ui| moved(ui, b.center(), s * grown, Vec2::ZERO, |ui| { ui.painter().rect_filled(b, 9.0, raw(0xd8436f)); mark(ui.painter(), b.center(), "x", 14.0, Color32::WHITE) }));
                    if resp.on_hover_text(tr("Close Roblox")).clicked() { sound::play("press", 1.0); self.players("close", vec![a.clone()]) }
                }
            }
            self.sync_button(ui, pos2(g.star - gap - 42.0, mid), a, id);
            if star(ui, at(g.star, mid - 13.0, 24.0, 26.0), id.with("star"), a.fav) { self.favorite(&a.id) }
        }));

        if resp.clicked() { self.choose_account(&a.id) }
        // The second click of two quick ones on Sync is not meant for the row.
        if resp.double_clicked() && motion::now() - self.synced > 0.8 { self.join(None) }
        if resp.secondary_clicked() {
            if !self.checked.is_empty() && !self.checked.contains(&a.id) { self.checked.clear() }
            self.open_account(&a.id);
            self.account_menu()
        }
        if resp.is_pointer_button_down_on() && self.drag.is_none() && self.sort_by() == "manual" && ui.input(|i| i.pointer.primary_pressed()) && let Some(q) = resp.interact_pointer_pos() { self.drag = Some(Drag { id: a.id.clone(), from: q, on: false, ids: vec![], group: None, target: None }) }
    }

    /// Only for a Roblox that was opened without the app and got a no. It turns once, shows a check for a moment and goes away.
    fn sync_button(&mut self, ui: &mut Ui, middle: Pos2, a: &Account, id: Id) {
        const SECONDS: f32 = 1.0;
        let out = id.with("synced");
        let t = motion::part(out, SECONDS);
        let open = a.unsynced && a.running();
        if !open && t >= 1.0 { motion::put(id.with("sync size"), 0.4); return }

        let c = pal();
        let b = Rect::from_center_size(middle, Vec2::splat(27.0));
        let resp = ui.interact(b, id.with("sync"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        hot(&resp);
        let over = motion::on(id.with("sync over"), resp.hovered());
        let left = if t < 1.0 { ((1.0 - t) * 5.0).min(1.0) } else { 1.0 };
        let grown = motion::spring_from(id.with("sync size"), 0.4, 1.0) * press_scale(&resp, 1.1, 0.86) * (0.5 + 0.5 * left);
        faded(ui, left, |ui| moved(ui, middle, grown, Vec2::ZERO, |ui| {
            let p = ui.painter();
            p.rect_filled(b, 9.0, mix(rgb(0x2b1a28), c.wash, over));
            border(p, b, 9.0, 1.0, mix(c.edge, c.pink, 0.45 + 0.55 * over));
            let turned = (t * 2.2).min(1.0);
            if t < 1.0 && turned >= 1.0 { Mark::new("check", 15.0 * (0.5 + 0.5 * motion::bounce((t * 2.2 - 1.0).min(1.0))), c.pink).thick(2.6).draw(p, middle) }
            else { Mark::new("refresh", 14.5, c.pink).turn(if t < 1.0 { 40.0 + 320.0 * turned * (2.0 - turned) } else { 40.0 * over }).draw(p, middle) }
        }));
        if resp.on_hover_text(tr("Sync")).clicked() && open && t >= 1.0 { motion::start(out); motion::start(Id::new("synced")); sound::play("switch", 1.12); self.sync(a) }
    }

    /// The status of an account with its dot.
    pub fn status(&self, ui: &mut Ui, at_: Pos2, a: &Account, times: bool) -> f32 {
        let c = pal();
        let p = ui.painter().clone();
        let text = status_text(a);
        let color = match text { "Running" => if c.plain { c.good } else { rgb(0xffb2ce) }, "Expired" => sign(0xff958f), "Starting" | "Queued" => c.warn, _ => rgb(0xbcacbf) };
        let q = pos2(at_.x + 3.5, at_.y);
        let x = match text {
            "Expired" => { Mark::new("alert", 15.0, color).thick(2.3).draw(&p, pos2(at_.x + 7.5, at_.y)); 22.0 }
            "Starting" => { Mark::new("refresh", 16.0, color).turn(360.0 * motion::cycle(1.0)).draw(&p, pos2(at_.x + 8.0, at_.y)); 23.0 }
            "Running" => { dot(&p, q, c.live(), true, motion::drift(ui.ctx(), 2.2, 0.0, 0.08)); 14.0 }
            _ if a.state == "unknown" => { p.circle_stroke(q, 2.8, (1.5, rgb(0x948295))); 14.0 }
            _ => { p.circle_filled(q, 3.5, if text == "Queued" { c.warn } else { rgb(0x948295) }); 14.0 }
        };
        let x = at_.x + x;
        let end = if times {
            text_in(&p, at(x, at_.y - 15.5, 82.0, 17.0), text, outfit(12.5, 500), color);
            text_in(&p, at(x, at_.y + 1.0, 82.0, 14.0), &ago(a.used), outfit(11.0, 430), if text == "Running" { rgb(0xd99ab4) } else { rgb(0xa893a6) })
        } else { text_in(&p, at(x, at_.y - 9.0, 90.0, 18.0), text, outfit(13.0, 500), color) };
        let tip = if a.state == "unknown" { "Login not checked yet" } else if a.state == "expired" { "Log in again to use this account" } else if !a.playing.is_empty() { &a.playing } else { "" };
        if !tip.is_empty() { tooltip(ui, Rect::from_min_max(pos2(at_.x, at_.y - 15.0), pos2(end, at_.y + 15.0)), tip) }
        end
    }

    fn draw_range(&mut self, ui: &mut Ui, r: Rect, found: usize) {
        let c = pal();
        let p = ui.painter().clone();
        let mid = r.center().y;
        let mut right = r.right();
        let mut buttons = |app: &mut App, ui: &mut Ui, list: Vec<(Btn, fn(&mut App))>| {
            for (i, (b, act)) in list.into_iter().enumerate() {
                let b = b.small();
                let w = b.width(ui);
                right -= w;
                if b.show(ui, at(right, mid - 16.0, w, 32.0), Id::new(("range", i, app.checked.is_empty(), app.queue.is_some()))) { act(app) }
                right -= 6.0;
            }
            right
        };
        let n = self.checked.len();
        if let Some(q) = &self.queue {
            let (done, total, user) = (q.done, q.total, if self.on("General", "HideUsernames") { String::new() } else { q.user.clone() });
            let right = buttons(self, ui, vec![(Btn::new("Stop", "stop"), |app| app.tell("launch.cancel", json!({})))]);
            let x = text_in(&p, r, &format!("{} / {total}", done + 1), outfit(13.0, 670), c.pink) + 10.0;
            let x = text_in(&p, Rect::from_min_max(pos2(x, r.top()), pos2((right - 60.0).max(x), r.bottom())), &own(&user), outfit(13.0, 500), c.dim) + 10.0;
            let share = motion::soft(Id::new("queue"), done as f32 / total.max(1) as f32);
            meter(&p, Rect::from_min_max(pos2(x, mid - 3.5), pos2(right - 6.0, mid + 3.5)), share)
        } else if n > 0 {
            let mut list: Vec<(Btn, fn(&mut App))> = vec![(Btn::new("Join", "play").pink(), |app| app.join(None)), (Btn::new("Move to", "move"), |app| app.move_accounts()), (Btn::new("Actions", "dots"), |app| app.account_menu())];
            if self.accounts.iter().any(|a| a.running() && self.checked.contains(&a.id)) { list.push((Btn::new("Close", "stop"), |app| { let all = app.targets(); app.players("close", all) })) }
            buttons(self, ui, list);
            let s = motion::spring_from(Id::new(("selected", n)), 0.86, 1.0);
            let text = format!("{n} selected");
            let w = width(&p, &text, outfit(13.0, 670));
            moved(ui, pos2(r.left() + w / 2.0, mid), s, Vec2::ZERO, |ui| { text_in(ui.painter(), r, &text, outfit(13.0, 670), c.pink); });
            if Ic::new("x", "Clear selection").show(ui, at(r.left() + w + 6.0, mid - 15.0, 30.0, 30.0), Id::new("clear checked")) { self.checked.clear() }
        } else {
            let end = buttons(self, ui, vec![(Btn::new("Edit", "edit"), |app| app.edit_account()), (Btn::new("Move to", "move"), |app| app.move_accounts()), (Btn::new("Close all Roblox", "stop"), |app| app.close_all())]);
            let (font, count) = (outfit(13.0, 500), format!("Showing {found} of {}", self.accounts.len()));
            let count = if width(&p, &count, font.clone()) > end - r.left() { format!("{found} / {}", self.accounts.len()) } else { count };
            text_in(&p, Rect::from_min_max(r.min, pos2(end, r.bottom())), &count, font, c.dim);
        }
    }

    /// What is held while rows are moved.
    pub fn draw_ghost(&mut self) {
        let Some(q) = self.ctx.input(|i| i.pointer.interact_pos()) else { self.drag = None; return };
        let Some(d) = &self.drag else { return };
        if !self.ctx.input(|i| i.pointer.primary_down()) && !d.on { self.drag = None; return }
        if !d.on {
            if q.distance(d.from) < 7.0 { return }
            let ids = if self.checked.contains(&d.id) { self.visible().iter().filter(|a| self.checked.contains(&a.id)).map(|a| a.id.clone()).collect() } else { vec![d.id.clone()] };
            if let Some(d) = &mut self.drag { d.on = true; d.ids = ids }
            motion::start(Id::new("ghost"));
            sound::play("pop", 1.1)
        }
        let Some(d) = &self.drag else { return };
        let text = if d.ids.len() > 1 { plural(d.ids.len(), "account") } else { self.account(&d.id).map(|a| self.name(&a)).unwrap_or_default() };
        let p = self.ctx.layer_painter(egui::LayerId::new(Order::Tooltip, Id::new("ghost")));
        let g = line(&p, &text, outfit(14.0, 670), pal().over, 260.0);
        let s = 0.86 + 0.14 * motion::bounce(motion::part(Id::new("ghost"), 0.35));
        let r = Rect::from_min_size(q + vec2(12.0, 6.0), (g.size() + vec2(28.0, 16.0)) * s);
        shadow(&p, r, 12.0, 8.0, 22.0, rgba(0x00000088));
        gradient(&p, r, 12.0, 108.0, &[(0.0, pal().pink_a), (1.0, pal().pink_c)]);
        p.galley(r.center() - g.size() / 2.0, g, pal().over);
        self.ctx.set_cursor_icon(CursorIcon::Grabbing)
    }

    // Small window

    pub fn draw_pill(&mut self, ui: &mut Ui) {
        let r = self.shell;
        let id = Id::new("pill");
        let resp = ui.interact(r, id, Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
        hot(&resp);
        if resp.drag_started_by(egui::PointerButton::Primary) { self.drag_window() } else if resp.clicked() { sound::play("press", 1.0); return self.leave_pill() }
        let running = self.accounts.iter().filter(|a| a.running()).count();
        let t = motion::part(Id::new("pill in"), 0.5);
        let (out, alpha) = if self.leaving { let t = motion::part(Id::new("shell out"), 0.2); (1.0 - 0.12 * t * t, 1.0 - t * t) } else { (1.0, (t / 0.3).min(1.0)) };
        let scale = press_scale(&resp, 1.02, 0.95) * (0.86 + 0.14 * motion::bounce(t)) * out;
        let turn = motion::spring(id.with("turn"), if resp.hovered() { 90.0 } else { 0.0 });
        faded(ui, alpha, |ui| moved(ui, r.center(), scale, Vec2::ZERO, |ui| {
            let c = pal();
            let p = ui.painter().clone();
            shadow(&p, r, 25.5, 4.0, 12.0, rgba(0x00000077));
            p.rect_filled(r, 25.5, c.light);
            dots(&p, r.shrink(2.0), 23.5, 5.0, 115.0, &[(0.62, NONE), (1.0, rgba(0xff75a57a))]);
            border(&p, r, 25.5, 2.0, c.pink);
            let face = at(r.left() + 6.0, r.center().y - 21.5, 43.0, 43.0);
            p.circle_filled(face.center(), 21.5, c.pink);
            if let Some((t, size)) = art("Face") { cover(&p, face, 21.5, t, size, Color32::WHITE) }
            if !self.waits.is_empty() {
                // The app closes as soon as this is done.
                let room = Rect::from_min_max(pos2(face.right() + 8.0, r.top()), pos2(r.right() - 38.0, r.bottom()));
                let size = 14.0 * (room.width() / width(&p, self.waits, outfit(14.0, 670)).max(1.0)).clamp(0.66, 1.0);
                text_in(&p, room, self.waits, outfit(size, 670), c.ink);
                let end = pos2(r.right() - 23.0, r.center().y);
                return if self.waits == "The clip was not saved" { Mark::new("alert", 17.0, sign(0xff91ad)).draw(&p, end) } else { busy(&p, end, 17.0, c.pink) }
            }
            let text = format!("{running} running");
            let w = width(&p, &text, outfit(14.0, 670));
            let x = r.center().x - w / 2.0 + 3.0;
            let beat = if running > 0 { motion::drift(ui.ctx(), 2.2, 0.0, 0.08) } else { 0.0 };
            dot(&p, pos2(x - 11.0, r.center().y), if running > 0 { c.live() } else { rgb(0x948295) }, running > 0, beat);
            text_in(&p, Rect::from_min_max(pos2(x, r.top()), r.max), &text, outfit(14.0, 670), c.ink);
            let b = pos2(r.right() - 10.0 - 13.0, r.center().y);
            p.circle_filled(b, 13.0, c.pink);
            Mark::new("plus", 18.0, rgb(0x19121f)).thick(2.5).turn(turn).draw(&p, b);
        }))
    }

    // Keys

    pub fn keys(&mut self) {
        if self.picks_hotkey() || self.top() == Some(Layer::Closing) { return }
        if self.top() == Some(Layer::Search) { return self.find_keys() }
        if self.ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::K)) { self.close_menu(true); return self.open_find() }
        if self.menu_open() { return self.menu_keys() }
        if self.naming_keys() { return }
        let ctx = self.ctx.clone();
        let hit = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        let plain = Modifiers::NONE;
        let typing = typing();
        let now = ctx.memory(|m| m.focused());

        if let Some(top) = self.top() {
            if top == Layer::Finder && self.finder_keys() { return }
            if top == Layer::Player { self.player_keys(); return }
            if top == Layer::Editor { self.editor_keys(); return }
            if top == Layer::Clips && self.gallery_keys() { return }
            if top == Layer::Viewer { if hit(plain, Key::ArrowRight) { return self.turn_photo(1) } if hit(plain, Key::ArrowLeft) { return self.turn_photo(-1) } }
            if hit(Modifiers::COMMAND, Key::F) {
                let box_ = match top { Layer::Library => "slot query", Layer::Clips => "clip query", Layer::Sheet(Sheet::Servers) => self.server_search(), Layer::Sheet(Sheet::Avatars) => "outfit user", Layer::Sheet(Sheet::Friends) => "friend query", Layer::Sheet(Sheet::Items) => "item query", Layer::Sheet(Sheet::Proxies) => "proxy query", _ => "" };
                if !box_.is_empty() { self.focus_text(Id::new(box_)) }
            }
            if hit(plain, Key::Escape) { if top == Layer::Library && !self.store.filter.is_empty() { self.store.filter.clear() } else { self.close_top() } }
            return
        }
        if !self.open { return }
        let query = Id::new("query");
        if hit(Modifiers::COMMAND, Key::F) { self.close_menu(false); return self.focus_text(query) }
        // Escape already took the focus away from the box.
        let search = now == Some(query) || typing == Some(query) && now.is_none();
        if search {
            if hit(plain, Key::Escape) { if !self.search.is_empty() { self.search.clear(); ctx.memory_mut(|m| m.request_focus(query)) } return }
            if hit(plain, Key::Enter) { if let Some(first) = self.visible().first() { ctx.memory_mut(|m| m.surrender_focus(query)); let id = first.id.clone(); self.choose_account(&id) } return }
            if !ctx.input(|i| i.key_pressed(Key::ArrowDown)) { return }
        } else if typing.is_some() { return }

        if hit(Modifiers::COMMAND, Key::A) { return self.check_all() }
        if hit(Modifiers::COMMAND, Key::Z) { return self.undo_remove() }
        let (down, up) = (hit(plain, Key::ArrowDown), hit(plain, Key::ArrowUp));
        if down || up {
            let grouped = self.grouped();
            let rows: Vec<String> = self.visible().iter().filter(|a| !grouped || !self.closed.contains(&a.group) || !self.search.trim().is_empty()).map(|a| a.id.clone()).collect();
            if rows.is_empty() { return }
            let next = match rows.iter().position(|x| *x == self.active) { Some(i) if down => (i + 1).min(rows.len() - 1), Some(i) => i.saturating_sub(1), None => 0 };
            ctx.memory_mut(|m| m.surrender_focus(query));
            sound::play("hover", 1.0);
            self.open_account(&rows[next]);
            self.show_row = rows[next].clone();
        }
        if !self.checked.is_empty() && hit(plain, Key::Escape) { self.checked.clear() }
        if hit(plain, Key::Delete) { let all = self.targets(); self.remove_accounts(all) }
        if hit(plain, Key::F2) { self.edit_account() }
        if now.is_some() || self.active.is_empty() { return }
        if hit(plain, Key::Space) { let id = self.active.clone(); self.check(&id, false) }
        if hit(plain, Key::Enter) { self.join(None) }
    }
    pub fn focus_text(&mut self, id: Id) { self.ctx.memory_mut(|m| m.request_focus(id)); select_all(&self.ctx, id, 100_000) }
}

/// The name of the app with its star, which a plain theme leaves out.
pub fn logo(ui: &Ui, p: &egui::Painter, q: egui::Pos2, size: f32, gap: f32) {
    let c = pal();
    let name = title(p, "Caliburn", exo(size, 900), -2.3, 400.0, 1);
    let small = title(p, "ACCOUNT MANAGER", exo(12.0, 900), 4.2, 400.0, 1);
    let wide = small.size().x + 50.0;
    let box_ = at(q.x, q.y, wide.max(name.size().x), size * 0.98 + gap + 14.4);
    let slant = Slant { pivot: box_.center(), skew: -11.0, turn: -3.0 };
    let shadows: &[(f32, f32, Color32)] = if c.plain { &[] } else { &if c.night > 0.5 { [(1.0, 2.0, c.logo_a), (2.0, 3.0, c.logo_b), (2.0, 3.0, NONE)] } else { [(1.0, 1.0, c.logo_a), (-1.0, -1.0, c.logo_a), (2.0, 3.0, c.logo_b)] } };
    slant.text(p, pos2(box_.left(), box_.top() + (size * 0.98 - name.size().y) / 2.0), &name, c.ink, shadows);
    let y = box_.bottom() - 7.2;
    slant.text(p, pos2(box_.left() + 25.0, y - small.size().y / 2.0), &small, c.ink, &[]);
    slant.bar(p, at(box_.left(), y - 1.0, 16.0, 2.0), rgb(0xf65a91));
    slant.bar(p, at(box_.left() + wide - 16.0, y - 1.0, 16.0, 2.0), rgb(0xf65a91));
    if c.plain { return }
    let t = motion::drift(ui.ctx(), 3.4, 0.0, 0.08);
    Mark::new("logo", 34.0, rgb(0xff5090)).fill(true).thick(0.1).turn(-3.0 + 14.0 * t).grow(1.0 + 0.16 * t).draw(p, slant.place(pos2(box_.right() + 11.5, box_.top() + 8.0)));
}
