//! What several accounts own, side by side.
use super::{app::{Act, App, flag, int, list, plural, text, thousands}, kit::*, layers::{Col, Layer, Sheet}, menu::{BIG, Menu, Opt}, motion, paint::*, servers::{Bar, picture_back, table_back}};
use egui::{Color32, Id, Rect, Sense, Ui, Vec2, pos2, vec2};
use serde_json::json;
use std::{collections::HashMap, rc::Rc};

const KINDS: [(&str, &str, &str); 9] = [
    ("accessories", "Accessories", "star"), ("hair", "Hair", "spark"), ("clothing", "Clothing", "shirt"), ("heads", "Heads and faces", "user"), ("gear", "Gear", "box"),
    ("emotes", "Emotes", "play"), ("animations", "Animations", "pulse"), ("limiteds", "Limiteds", "robux"), ("passes", "Game passes", "game"),
];
/// More columns than this do not fit.
const MOST: usize = 8;

struct Item { id: String, name: String, picture: String, price: Option<i64>, have: HashMap<String, i64> }
struct Owner { id: String, count: usize, more: bool, worth: i64, problem: String }
#[derive(Default)]
pub struct ItemView { who: Vec<String>, kind: usize, show: usize, find: String, items: Option<Rc<Vec<Item>>>, owners: Rc<Vec<Owner>>, wrong: String, loading: bool, serial: u64 }

const ALL: usize = 0;
const SHARED: usize = 1;

impl App {
    /// Starts with the picked accounts, or with the ones from the last time.
    pub fn open_items(&mut self) {
        let picked: Vec<String> = self.targets().iter().filter(|a| !a.expired).map(|a| a.id.clone()).take(MOST).collect();
        self.items.who.retain(|id| self.accounts.iter().any(|a| a.id == *id));
        if picked.len() > 1 || !picked.iter().all(|id| self.items.who.contains(id)) { self.items.who = picked }
        if self.items.who.is_empty() { return self.bad("Pick an account first") }
        self.open_layer(Layer::Sheet(Sheet::Items));
        self.load_items()
    }
    fn load_items(&mut self) {
        let v = &mut self.items;
        (v.serial, v.loading) = (v.serial + 1, !v.who.is_empty());
        v.wrong.clear();
        if v.who.is_empty() { (v.items, v.owners) = (None, Default::default()); return }
        let serial = v.serial;
        let args = json!({"ids": v.who, "kind": KINDS[v.kind].0});
        self.ask("inventory", args, move |app, v| {
            if app.items.serial != serial { return }
            app.items.loading = false;
            match v {
                Ok(v) => {
                    app.items.owners = Rc::new(list(&v["accounts"]).iter().map(|o| Owner { id: text(o, "id"), count: int(o, "count") as usize, more: flag(o, "more"), worth: int(o, "worth"), problem: text(o, "problem") }).collect());
                    app.items.items = Some(Rc::new(list(&v["items"]).iter().map(|i| Item { id: text(i, "id"), name: text(i, "name"), picture: text(i, "picture"), price: i["price"].as_i64(), have: i["have"].as_object().into_iter().flatten().map(|(id, n)| (id.clone(), n.as_i64().unwrap_or(1))).collect() }).collect()));
                    motion::start(Id::new("items in"));
                }
                Err(e) => { (app.items.items, app.items.owners) = (None, Default::default()); app.items.wrong = e.clone(); app.bad(&e) }
            }
        })
    }

    pub fn draw_items(&mut self, ui: &mut Ui, r: Rect) {
        let v = &self.items;
        let (kind, all) = (v.kind, v.items.clone());
        let room = self.sheet_frame(ui, r, "Compare items", |_, ui, line| {
            let Some(all) = &all else { return 0.0 };
            mark(ui.painter(), pos2(line.left() + 8.0, line.center().y), "compare", 16.0, Color32::WHITE);
            text_in(ui.painter(), Rect::from_min_max(pos2(line.left() + 23.0, line.top()), line.max), &plural(all.len(), "item"), outfit(13.0, 500), Color32::WHITE) - line.left()
        });
        let room = room.shrink2(vec2(22.0, 16.0));
        let mut col = Col { x: room.left(), y: room.top(), w: room.width(), gap: 12.0, line: false, ui };
        let col = &mut col;

        let mut bar = Bar::new(col.next(38.0));
        let r = bar.take_start(210.0);
        self.dd(col.ui, r, Id::new("items kind"), KINDS[kind].2, KINDS[kind].1, BIG, |app| Menu { search: Some(false), ..Menu::new(KINDS.iter().map(|k| Opt::new(k.1, k.2).value(k.0)).collect(), KINDS[app.items.kind].0, |app, o| { app.items.kind = KINDS.iter().position(|k| k.0 == o.value).unwrap_or(0); app.items.items = None; app.load_items() }) });
        let full = self.items.who.len() >= MOST;
        let r = bar.take_end(170.0);
        if full { col.ui.disable() }
        self.dd(col.ui, r, Id::new("items add"), "plus", "Add account", BIG, |app| {
            let options = app.accounts.iter().filter(|a| !a.expired && !app.items.who.contains(&a.id)).map(|a| Opt::new(app.name(a), "user").image(app.faces.get(&a.id).cloned().unwrap_or_default()).value(a.id.clone())).collect();
            Menu { none: "No more accounts", ..Menu::new(options, "", |app, o| { app.items.who.push(o.value.clone()); app.load_items() }) }
        });
        if bar.end(col.ui, "refresh items", Btn::new("Refresh", "refresh").busy(self.items.loading)) { self.load_items() }
        let mut find = std::mem::take(&mut self.items.find);
        Text::new("Search").icon("search").radius(11.0).max(60).show(col.ui, bar.room(), Id::new("item query"), &mut find);
        self.items.find = find;

        let who = self.items.who.clone();
        let shows = [("All", ""), ("Shared", ""), ("Different", "")];
        let line = col.next(34.0);
        if who.len() > 1 && let Some(i) = seg(col.ui, at(line.left(), line.top(), seg_width(col.ui, &shows), 34.0), Id::new("items show"), &shows, self.items.show, Tabs::Small) { self.items.show = i }
        if who.len() < 2 { col.y -= 46.0 }

        let r = Rect::from_min_max(pos2(room.left(), col.y), room.max);
        table_back(col.ui.painter(), r);
        let head = Rect::from_min_size(r.min, vec2(r.width(), 86.0));
        let wide = ((r.width() - 250.0) / who.len().max(1) as f32).clamp(56.0, 118.0);
        let columns = Rect::from_min_max(pos2(r.right() - 14.0 - wide * who.len() as f32, head.top()), pos2(r.right() - 14.0, head.bottom()));
        if let Some(act) = self.item_owners(col.ui, columns, wide, &who, kind) { act(self) }
        col.ui.painter().hline(head.x_range(), head.bottom(), (1.0, pal().edge));

        let body = Rect::from_min_max(pos2(r.left() + 1.0, head.bottom() + 1.0), r.max - vec2(1.0, 1.0));
        let Some(all) = all else { return blank(col.ui, body, "compare", if !self.items.wrong.is_empty() { &self.items.wrong } else if who.is_empty() { "Add an account" } else { "Loading" }) };
        let find = self.items.find.trim().to_lowercase();
        let show = if who.len() > 1 { self.items.show } else { ALL };
        // An account that could not be read is left out.
        let failed: Vec<&String> = self.items.owners.iter().filter(|o| !o.problem.is_empty()).map(|o| &o.id).collect();
        let everyone = |item: &Item| who.iter().filter(|id| !failed.contains(id)).all(|id| item.have.contains_key(id));
        let rows: Vec<&Item> = all.iter().filter(|item| (find.is_empty() || item.name.to_lowercase().contains(&find)) && (show == ALL || everyone(item) == (show == SHARED))).collect();
        if rows.is_empty() { return blank(col.ui, body, "compare", if all.is_empty() { "No items" } else { "Nothing found" }) }

        Col::scroll(col.ui, body, Id::new(("items", kind, show)), Vec2::ZERO, 0.0, |col| {
            // Only the rows in sight are drawn, so thousands of items cost nothing.
            let (top, high) = (col.y, 52.0);
            let sight = col.ui.clip_rect();
            let first = (((sight.top() - top) / high).floor().max(0.0) as usize).min(rows.len());
            let last = (((sight.bottom() - top) / high).ceil().max(0.0) as usize).min(rows.len());
            for (i, item) in rows.iter().enumerate().take(last).skip(first) { self.item_row(col.ui, at(col.x, top + i as f32 * high, col.w, high), columns, wide, item, &who, i) }
            col.y = top + rows.len() as f32 * high
        });
    }
    /// The accounts above the columns, with how much they have.
    fn item_owners(&mut self, ui: &mut Ui, r: Rect, wide: f32, who: &[String], kind: usize) -> Option<Act> {
        let c = pal();
        let owners = self.items.owners.clone();
        let mut act: Option<Act> = None;
        for (i, id) in who.iter().enumerate() {
            let cell = at(r.left() + i as f32 * wide, r.top(), wide, r.height());
            let Some(a) = self.account(id) else { continue };
            let over = ui.rect_contains_pointer(cell);
            let face = self.face(&a);
            let round = Rect::from_center_size(pos2(cell.center().x, cell.top() + 26.0), Vec2::splat(34.0));
            avatar(ui.painter(), round, face);
            text_center(ui.painter(), at(cell.left() + 3.0, cell.top() + 46.0, wide - 6.0, 17.0), &own(&self.name(&a)), outfit(12.5, 640), c.text);
            let owner = owners.iter().find(|o| o.id == *id);
            let (note, color) = match owner { None => ("…".into(), c.dim), Some(o) if !o.problem.is_empty() => ("Failed".into(), c.rose), Some(o) if KINDS[kind].0 == "limiteds" && o.worth > 0 => (format!("{} Robux", thousands(o.worth)), c.dim), Some(o) => (format!("{}{}", o.count, if o.more { "+" } else { "" }), c.dim) };
            let line = at(cell.left() + 3.0, cell.top() + 63.0, wide - 6.0, 15.0);
            text_center(ui.painter(), line, &note, outfit(11.5, 520), color);
            if let Some(o) = owner && !o.problem.is_empty() { tooltip(ui, line, &o.problem) }
            if over && who.len() > 1 && Ic::new("x", "Remove").round().size(11.0).show(ui, Rect::from_center_size(pos2(round.right() + 3.0, round.top() + 3.0), Vec2::splat(20.0)), Id::new(("item owner", id))) {
                let id = id.clone();
                act = Some(Box::new(move |app| { app.items.who.retain(|x| *x != id); app.load_items() }))
            }
        }
        act
    }
    #[allow(clippy::too_many_arguments)]
    fn item_row(&mut self, ui: &mut Ui, r: Rect, columns: Rect, wide: f32, item: &Item, who: &[String], i: usize) {
        let c = pal();
        let id = Id::new(("item", &item.id));
        let resp = ui.interact(r, id, Sense::click());
        let p = ui.painter().clone();
        if ui.rect_contains_pointer(r) { p.rect_filled(r, 0.0, rgba(0xff95b914)); }
        if i > 0 { p.hline(r.x_range(), r.top(), (1.0, rgba(0xffb4d01c))); }
        let pic = at(r.left() + 13.0, r.center().y - 19.0, 38.0, 38.0);
        picture_back(&p, pic, 9.0);
        match self.icon("inventory.pictures", &item.picture) { Some((t, size)) => { cover(&p, pic, 9.0, t, size, Color32::WHITE); } None => mark(&p, pic.center(), "image", 16.0, rgba(0xff95b97a)) }
        let left = pic.right() + 12.0;
        let room = columns.left() - left - 8.0;
        let price = item.price.filter(|n| *n > 0).map(|n| format!("{} Robux", thousands(n)));
        text_in(&p, at(left, if price.is_some() { r.top() + 8.0 } else { r.center().y - 10.0 }, room, 20.0), &own(&item.name), outfit(13.5, 600), c.text);
        if let Some(price) = price { text_in(&p, at(left, r.top() + 27.0, room, 16.0), &price, outfit(12.0, 450), c.dim); }
        for (n, id) in who.iter().enumerate() {
            let center = pos2(columns.left() + (n as f32 + 0.5) * wide, r.center().y);
            match item.have.get(id) {
                Some(1) => { p.circle_filled(center, 11.0, fade(c.good, 0.18)); mark(&p, center, "check", 14.0, c.good) }
                Some(n) => text_center(&p, Rect::from_center_size(center, vec2(wide, 20.0)), &format!("×{n}"), outfit(13.0, 680), c.good),
                None => mark(&p, center, "minus", 12.0, rgba(0xffc8dc38)),
            }
        }
        if resp.clicked() || resp.secondary_clicked() {
            let (link, name, item_id) = (item.id.clone(), item.name.clone(), item.id.clone());
            let pass = KINDS[self.items.kind].0 == "passes";
            self.point_menu(vec![Opt::title(own(&item.name)),
                Opt::new("Open on Roblox", "link").run(move |app| app.tell("link.roblox", json!({"id": link, "kind": if pass { "pass" } else { "item" }}))),
                Opt::new("Copy name", "copy").run(move |app| app.call_ok("copy", json!({"text": name}), "Copied")), Opt::new("Copy ID", "code").run(move |app| app.call_ok("copy", json!({"text": item_id}), "Copied"))])
        }
    }
}
