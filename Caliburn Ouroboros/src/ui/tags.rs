//! Colored tags for accounts, and the list of what happened in their games.
use super::{app::*, dialogs::list_item, kit::*, layers::{Col, Dialog, Field, Form}, menu::{Menu, Opt, BIG}, motion, paint::*, servers::{Bar, table_back}, settings::color_picker, sound};
use chrono::{Local, NaiveDate, TimeZone};
use egui::{Color32, CursorIcon, Id, Painter, Pos2, Rect, Sense, Ui, Vec2, pos2, vec2};
use serde_json::{Value, json};
use std::rc::Rc;

#[derive(Clone, PartialEq)]
pub struct Tag { pub name: String, pub color: Color32 }

const COLORS: [&str; 8] = ["#FF95B9", "#FF6B6B", "#FFB454", "#FFE066", "#7BE0A3", "#66C7FF", "#A98BFF", "#D8D0DC"];

/// A small colored name. Returns its width.
pub fn tag_chip(p: &Painter, at_: Pos2, tag: &Tag) -> f32 {
    let g = line(p, &own(&tag.name), outfit(11.0, 670), if is_day() { mix(tag.color, Color32::BLACK, 0.55) } else { mix(tag.color, Color32::WHITE, 0.3) }, 170.0);
    let r = Rect::from_min_size(at_, vec2(g.size().x + 16.0, 19.0));
    p.rect_filled(r, 9.5, fade(tag.color, if is_day() { 0.32 } else { 0.2 }));
    border(p, r, 9.5, 1.0, fade(tag.color, if is_day() { 0.75 } else { 0.42 }));
    p.galley(pos2(r.left() + 8.0, r.center().y - g.size().y / 2.0), g, Color32::WHITE);
    r.width()
}
pub fn tag_width(p: &Painter, name: &str) -> f32 { width(p, name, outfit(11.0, 670)).min(170.0) + 16.0 }

/// Colors to click, with the chosen one marked.
fn swatches(ui: &mut Ui, r: Rect, form: &mut Form) {
    let step = r.width() / COLORS.len() as f32;
    for (i, color) in COLORS.iter().enumerate() {
        let b = Rect::from_center_size(pos2(r.left() + step * (i as f32 + 0.5), r.center().y), Vec2::splat(24.0));
        let id = form.id("color").with(i);
        let resp = ui.interact(b.expand(4.0), id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        hot(&resp);
        let on = form.get("color").eq_ignore_ascii_case(color);
        let s = press_scale(&resp, 1.12, 0.86) * motion::spring(id.with("on"), if on { 1.12 } else { 1.0 });
        moved(ui, b.center(), s, Vec2::ZERO, |ui| {
            let p = ui.painter();
            p.circle_filled(b.center(), 11.0, parse_color(color));
            if on { p.circle_stroke(b.center(), 13.5, (2.0, rgb(0xffffff))); }
        });
        if resp.clicked() { sound::play("press", 1.0 + i as f32 * 0.04); form.set("color", *color) }
    }
}

impl App {
    pub fn read_tags(&mut self, v: &Value) { if let Some(all) = v.as_array() { self.tags = all.iter().map(|x| Tag { name: text(x, "name"), color: parse_color(&text(x, "color")) }).collect() } }
    fn tag_of(&self, name: &str) -> Tag { self.tags.iter().find(|t| t.name == name).cloned().unwrap_or(Tag { name: name.to_owned(), color: pal().pink }) }
    /// The tag the search asks for, like #Main.
    pub fn tag_filter(&self) -> Option<&str> { let name = self.search.trim().strip_prefix('#')?.to_lowercase(); self.tags.iter().find(|t| t.name.to_lowercase() == name).map(|t| t.name.as_str()) }
    /// Draws the tags of an account. Returns where the room after them starts.
    pub fn draw_tags(&self, ui: &Ui, r: Rect, a: &Account) -> f32 {
        let p = ui.painter();
        let (mut x, y) = (r.left(), r.center().y - 9.5);
        for (i, name) in a.tags.iter().enumerate() {
            let left = a.tags.len() - i;
            let more = if left > 1 { flag_width(ui, &format!("+{}", left - 1)) + 5.0 } else { 0.0 };
            if x + tag_width(p, name) + more > r.right() { x += chip(ui, pos2(x, y), &format!("+{left}"), "", &a.tags[i..].join(", ")) + 5.0; break }
            x += tag_chip(p, pos2(x, y), &self.tag_of(name)) + 5.0
        }
        if a.tags.is_empty() { x } else { x + 4.0 }
    }

    /// Tags to put on the picked accounts or take off again.
    pub fn tag_options(&self) -> Vec<Opt> {
        let all = self.targets();
        let ids = App::ids(&all);
        let mut out: Vec<Opt> = self.tags.iter().map(|t| {
            let on = !all.is_empty() && all.iter().all(|a| a.tags.contains(&t.name));
            let (ids, name) = (ids.clone(), t.name.clone());
            Opt::new(t.name.clone(), if on { "check" } else { "tag" }).tint(t.color).run(move |app| app.put_tag(&ids, &name, !on))
        }).collect();
        if !out.is_empty() { out.push(Opt::line()) }
        out.push(Opt::new("Manage tags", "settings").run(|app| app.manage_tags()));
        out
    }
    fn put_tag(&mut self, ids: &[String], name: &str, on: bool) { sound::play("switch", if on { 1.12 } else { 0.88 }); self.tell("accounts.tag", json!({"ids": ids, "name": name, "on": on})) }

    pub fn manage_tags(&mut self) {
        let all = self.targets();
        let who = match all.len() { 0 => "Accounts".into(), 1 => self.name(&all[0]), n => plural(n, "account") };
        let ids = App::ids(&all);
        self.modal(Dialog::new("Tags", who).value("color", COLORS[self.tags.len() % COLORS.len()]).part(move |app, col, form| {
            let r = col.next(37.0);
            let id = form.id("new");
            let mut name = form.get("new").to_owned();
            let add = Btn::new("Add", "plus").pink();
            let w = add.width(col.ui);
            let typed = Text::new("New tag").max(24).show(col.ui, Rect::from_min_max(r.min, pos2(r.right() - w - 9.0, r.bottom())), id, &mut name);
            if typed.changed { form.values.insert("new".into(), name.clone()); }
            if add.show(col.ui, at(r.right() - w, r.top(), w, 37.0), Id::new("add tag")) || typed.enter {
                let (serial, color, ids) = (form.serial, form.get("color").to_owned(), ids.clone());
                app.later(0.0, move |app| app.ask("accounts.saveTag", json!({"old": "", "name": name, "color": color}), move |app, result| match result {
                    Ok(_) => {
                        sound::play("sparkle", 1.0);
                        let next = COLORS[app.tags.len() % COLORS.len()];
                        if let Some(d) = app.dialog.as_mut().filter(|d| d.form.serial == serial) { d.clear_error(); d.form.values.remove("new"); d.form.values.insert("color".into(), next.into()); }
                        if !ids.is_empty() { app.tell("accounts.tag", json!({"ids": ids, "name": name.trim(), "on": true})) }
                        app.ctx.memory_mut(|m| m.request_focus(id))
                    }
                    Err(e) => { app.form_error(e); }
                }))
            }
            let r = col.next(34.0);
            swatches(col.ui, r, form);
            for t in app.tags.clone() {
                let r = col.next(32.0);
                col.y -= 6.0;
                let mine: Vec<Rc<Account>> = app.accounts.iter().filter(|a| ids.contains(&a.id)).cloned().collect();
                let on = !mine.is_empty() && mine.iter().all(|a| a.tags.contains(&t.name));
                tag_chip(col.ui.painter(), pos2(r.left(), r.center().y - 9.5), &t);
                let n = app.accounts.iter().filter(|a| a.tags.contains(&t.name)).count();
                text_right(col.ui.painter(), Rect::from_min_max(r.min, pos2(r.right() - 128.0, r.bottom())), &n.to_string(), outfit(12.0, 430), pal().dim);
                if !mine.is_empty() && toggle(col.ui, pos2(r.right() - 93.0, r.center().y), Id::new(("tag", &t.name)), on) { app.tell("accounts.tag", json!({"ids": ids, "name": t.name, "on": !on})) }
                if Ic::new("edit", "Edit").show(col.ui, at(r.right() - 66.0, r.top() + 1.0, 30.0, 30.0), Id::new(("edit tag", &t.name))) { let t = t.clone(); app.later(0.0, move |app| app.edit_tag(t)) }
                if Ic::new("trash", "Delete").show(col.ui, at(r.right() - 32.0, r.top() + 1.0, 30.0, 30.0), Id::new(("delete tag", &t.name))) { let t = t.clone(); app.later(0.0, move |app| app.delete_tag(t.name, n)) }
            }
            if app.tags.is_empty() { let r = col.next(28.0); list_item(col.ui, r, "tag", "No tags yet", "") }
            col.y += 6.0
        }))
    }
    fn edit_tag(&mut self, t: Tag) {
        let old = t.name.clone();
        self.modal(Dialog::new("Edit tag", "Tags").wide().value("color", format!("#{:02X}{:02X}{:02X}", t.color.r(), t.color.g(), t.color.b())).field(Field::new("Name", "name", t.name.clone()).max(24)).part(|_, col, form| {
            let r = col.next(34.0);
            swatches(col.ui, r, form);
            color_picker(col, form, "color")
        }).submit("Save", move |app, form| {
            let new = form.get("name").trim().to_owned();
            if app.tag_filter() == Some(&old) { app.search = format!("#{new}") }
            app.form_call("accounts.saveTag", json!({"old": old, "name": new, "color": form.get("color")}), |app, _| app.later(0.2, |app| app.manage_tags()))
        }))
    }
    fn delete_tag(&mut self, name: String, used: usize) {
        let gone = name.clone();
        let remove = move |app: &mut App| { app.tell("accounts.deleteTag", json!({"name": gone})); app.later(0.2, |app| app.manage_tags()) };
        if used == 0 { sound::play("delete", 1.0); return remove(self) }
        self.confirm(Dialog::new("Delete tag", name).text(format!("{} will lose this tag.", plural(used, "account"))).danger(), "Delete", remove)
    }
}

// History

/// Something that happened to an account.
#[derive(Clone)]
pub struct Event { pub at: i64, day: Option<NaiveDate>, time: String, id: String, name: String, kind: String, reason: String, game: String, place: String, seconds: Option<i64> }
impl Event {
    pub fn read(v: &Value) -> Event {
        let when = Local.timestamp_millis_opt(int(v, "at")).single();
        let (day, time) = (when.map(|t| t.date_naive()), when.map(|t| t.format("%H:%M").to_string()).unwrap_or_default());
        Event { at: int(v, "at"), day, time, id: text(v, "id"), name: text(v, "name"), kind: text(v, "kind"), reason: text(v, "text"), game: text(v, "game"), place: text(v, "place"), seconds: v["seconds"].as_i64() }
    }
    fn bad(&self) -> bool { matches!(self.kind.as_str(), "lost" | "failed") }
    /// What to write, its icon and its color.
    fn shown(&self) -> (String, &'static str, Color32) {
        let c = pal();
        let game = if !self.game.is_empty() { self.game.clone() } else if !self.place.is_empty() && self.place != "0" { format!("Place {}", self.place) } else { "a game".into() };
        let after = self.seconds.map(|n| format!(" · {}", lasted(n))).unwrap_or_default();
        match self.kind.as_str() {
            "joined" => (format!("Joined {game}"), "play", c.good),
            "back" => (format!("Rejoined {game}"), "refresh", c.good),
            "left" => (format!("Left {game}{after}"), "out", c.dim),
            "failed" => (format!("Could not rejoin: {}", self.reason), "x", c.bad),
            _ => (format!("{}{after}", self.reason), "alert", c.bad),
        }
    }
}
fn lasted(seconds: i64) -> String { match seconds { 0..60 => format!("{seconds} s"), 60..3600 => format!("{} min", seconds / 60), _ => format!("{} h {} min", seconds / 3600, seconds / 60 % 60) } }
pub fn day_name(day: NaiveDate, today: NaiveDate) -> String { match (today - day).num_days() { 0 => "Today".into(), 1 => "Yesterday".into(), _ => day.format("%Y-%m-%d").to_string() } }

#[derive(Default)]
pub struct HistoryView { pub rows: Option<Vec<Event>>, who: String, kind: usize }

impl App {
    pub fn load_history(&mut self) { self.ask("history", json!({}), |app, v| if let Ok(v) = v { app.history.rows = Some(list(&v).iter().map(Event::read).collect()) }) }
    pub fn history_news(&mut self, v: &Value) {
        let Some(rows) = &mut self.history.rows else { return };
        let new = Event::read(v);
        let place = rows.iter().position(|e| e.at <= new.at).unwrap_or(rows.len());
        rows.insert(place, new);
        rows.truncate(crate::core::history::KEPT)
    }
    pub fn history_tab(&mut self, col: &mut Col, room: Rect) {
        let c = pal();
        let mut bar = Bar::new(col.next(38.0));
        if bar.end(col.ui, "clear history", Btn::new("Clear", "trash").off(self.history.rows.as_ref().is_none_or(|r| r.is_empty()))) {
            self.confirm(Dialog::new("Clear history", "Account control").text("Every entry is deleted.").danger(), "Clear", |app| app.call("history.clear", json!({}), |app, _| app.history.rows = Some(vec![])))
        }
        let on = self.on("General", "History");
        let r = bar.take_end(width(col.ui.painter(), "Save history", outfit(13.5, 560)) + 46.0);
        text_in(col.ui.painter(), r, "Save history", outfit(13.5, 560), c.text);
        if toggle(col.ui, pos2(r.right() - 17.0, r.center().y), Id::new("save history"), on) { self.toggle_setting("General", "History") }

        let who = self.account(&self.history.who.clone()).map_or("All accounts".to_owned(), |a| self.name(&a));
        let r = bar.take_start(200.0);
        self.dd(col.ui, r, Id::new("history of"), "user", &who, BIG, |app| {
            let mut options = vec![Opt::new("All accounts", "users")];
            options.extend(app.accounts.iter().map(|a| Opt::new(app.name(a), "user").image(app.faces.get(&a.id).cloned().unwrap_or_default()).value(a.id.clone())));
            Menu::new(options, app.history.who.clone(), |app, o| app.history.who = o.value.clone())
        });
        let kinds = [("All", ""), ("Games", ""), ("Disconnects", "")];
        let r = col.next(34.0);
        if let Some(i) = seg(col.ui, at(r.left(), r.top(), seg_width(col.ui, &kinds), 34.0), Id::new("history kinds"), &kinds, self.history.kind, Tabs::Small) { self.history.kind = i }

        let r = col.next((room.bottom() - 16.0 - col.y).max(150.0));
        let rows = self.history.rows.take();
        self.history_rows(col, r, on, rows.as_deref());
        self.history.rows = rows
    }
    fn history_rows(&mut self, col: &mut Col, r: Rect, on: bool, rows: Option<&[Event]>) {
        let c = pal();
        table_back(col.ui.painter(), r);
        let Some(rows) = rows else { return blank(col.ui, r, "history", "Loading") };
        let (who, kind) = (self.history.who.clone(), self.history.kind);
        let wanted = |e: &Event| (who.is_empty() || e.id == who) && match kind { 1 => !e.bad(), 2 => e.bad(), _ => true };
        if !rows.iter().any(wanted) { return blank(col.ui, r, "history", if on { "Nothing yet" } else { "History is off" }) }
        let hide = self.on("General", "HideUsernames");
        Col::scroll(col.ui, r.shrink(1.0), Id::new("history rows"), Vec2::ZERO, 0.0, |col| {
            let (today, mut day) = (Local::now().date_naive(), None);
            for (i, e) in rows.iter().enumerate().filter(|(_, e)| wanted(e)) {
                if let Some(new) = e.day.filter(|new| day != Some(*new)) {
                    let r = col.next(30.0);
                    if r.intersects(col.ui.clip_rect()) { text_in(col.ui.painter(), Rect::from_min_max(r.min + vec2(14.0, 4.0), r.max), &day_name(new, today), outfit(12.0, 670), c.rose); }
                    day = Some(new)
                }
                let r = col.next(46.0);
                if !r.intersects(col.ui.clip_rect()) { continue }
                let p = col.ui.painter().clone();
                if col.ui.rect_contains_pointer(r) { p.rect_filled(r, 0.0, rgba(0xff95b914)); }
                p.hline(r.x_range(), r.top(), (1.0, rgba(0xffb4d01c)));
                let account = self.account(&e.id);
                let face = account.as_ref().and_then(|a| self.face(a)).or_else(|| art("Face"));
                avatar(&p, at(r.left() + 12.0, r.center().y - 15.0, 30.0, 30.0), face);
                let name = account.map_or_else(|| if hide { "Account".into() } else { e.name.clone() }, |a| self.name(&a));
                let (what, icon, color) = e.shown();
                text_right(&p, Rect::from_min_max(r.min, pos2(r.right() - 14.0, r.bottom())), &e.time, outfit(12.5, 560), c.dim);
                let room = Rect::from_min_max(pos2(r.left() + 53.0, r.top()), pos2(r.right() - 62.0, r.bottom()));
                text_in(&p, at(room.left(), r.top() + 5.0, room.width(), 18.0), &own(&name), outfit(13.5, 660), c.text);
                mark(&p, pos2(room.left() + 6.0, r.top() + 32.0), icon, 12.0, color);
                let line_ = at(room.left() + 18.0, r.top() + 23.0, room.width() - 18.0, 17.0);
                text_in(&p, line_, &what, outfit(12.0, 450), if e.bad() { color } else { c.dim });
                let more = if e.kind == "lost" && !e.game.is_empty() { format!("{what}\n{}", e.game) } else { what.clone() };
                if more != what || width(&p, &what, outfit(12.0, 450)) > line_.width() { col.ui.interact(line_, Id::new(("event", i)), Sense::hover()).on_hover_text(tr(&more)); }
            }
        });
    }
}
