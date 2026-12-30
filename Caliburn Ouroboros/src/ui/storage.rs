//! Game storage: what each account owns, in slots with notes and pictures. Also the search through all of them, and the pictures in full size.
use super::{accounts::risen, app::*, drop, inspector::place_in, kit::*, layers::{Col, Dialog, Field, Form, Layer, label_text}, menu::{Drop, Menu, Opt, ROW}, motion, paint::*, servers::Bar, sound};
use egui::{Color32, CursorIcon, Id, Key, Modifiers, Rect, Sense, Ui, Vec2, pos2, vec2};
use serde_json::{Value, json};
use std::{collections::{HashMap, HashSet}, rc::Rc};

struct Found { account: Rc<Account>, game: String, game_name: String, slot: Slot, number: usize }
struct Gallery { name: String, note: String, photos: Vec<String>, index: usize, way: f32 }
#[derive(Default)]
pub struct Store { pub filter: String, find: String, hits: Vec<Found>, seen: u64, looked: String, at: Option<usize>, scroll: bool, hit: Option<(String, String)>, gallery: Option<Gallery>, last: bool, pasting: bool,
    /// How long the games were played by the account in `timed`, and when that was asked.
    times: HashMap<String, [i64; 4]>, timed: (String, f64),
    /// Which of the four times is shown.
    pub range: usize }
const RANGES: [&str; 4] = ["Today", "7 days", "30 days", "Total"];

/// Hours are enough for a long time.
fn played(seconds: i64) -> String { match seconds / 60 { m @ 0..60 => format!("{m} min"), m @ 60..6000 if m % 60 > 0 => format!("{} h {} min", m / 60, m % 60), m => format!("{} h", m / 60) } }

/// Stored photos have a name, pictures from Roblox a link.
pub fn photo_url(name: &str) -> String { if name.starts_with("data:") || name.starts_with("assets/") || name.starts_with("http") { name.to_owned() } else { format!("https://photos.example/{name}") } }
/// The whole picture inside a box.
fn contained(p: &egui::Painter, r: Rect, radius: f32, picture_: Option<(egui::TextureId, Vec2)>) {
    let Some((t, size)) = picture_ else { return };
    let s = (r.width() / size.x).min(r.height() / size.y);
    picture(p, Rect::from_center_size(r.center(), size * s), radius, t, Color32::WHITE)
}

impl App {
    /// The account and game that slots are edited in: the search hit, or what the popup shows.
    fn stored(&self) -> Option<(Rc<Account>, Option<Game>)> {
        if let Some((a, g)) = &self.store.hit { return Some((self.account(a)?, self.games_of(a).iter().find(|x| x.id == *g).cloned())) }
        let a = self.current()?;
        let games = self.games_of(&a.id);
        let chosen = self.chosen_games.get(&a.id);
        let game = games.iter().find(|g| Some(&g.id) == chosen).or(games.first()).cloned();
        Some((a, game))
    }
    fn select_game(&mut self, account: &str, game: &str) { self.chosen_games.insert(account.to_owned(), game.to_owned()); self.remember() }
    /// Changes the stored games and saves them. The change is taken back when saving fails.
    fn save_games(&mut self, account: &str, games: Vec<Game>, form: bool, done: impl FnOnce(&mut App) + 'static) -> bool {
        let before = self.games.insert(account.to_owned(), games.clone());
        let id = account.to_owned();
        let args = json!({"account": account, "games": games.iter().map(Game::write).collect::<Vec<_>>()});
        self.news += 1;
        let serial = self.dialog.as_ref().map_or(0, |d| d.form.serial);
        if form { self.dialog_busy(true) }
        self.ask("store.set", args, move |app, v| match v {
            Ok(_) => { app.store.timed.1 = 0.0; if form { app.finish_dialog(serial) } done(app) }
            Err(e) => { app.games.insert(id, before.unwrap_or_default()); if form { app.form_error(e); } else { app.bad(&e) } }
        });
        false
    }

    /// Asks for the play time when another account is shown, and once a minute while it is looked at.
    fn load_times(&mut self, account: &str) {
        let now = motion::now();
        if self.store.timed.0 != account { self.store.times.clear() } else if self.store.timed.1 > 0.0 && now - self.store.timed.1 < 60.0 { return self.ctx.request_repaint_after_secs((60.05 - (now - self.store.timed.1)) as f32) }
        self.store.timed = (account.to_owned(), now.max(0.001));
        let id = account.to_owned();
        self.ask("store.times", json!({"account": account}), move |app, v| if let Ok(v) = v && app.store.timed.0 == id {
            app.store.times = v.as_object().into_iter().flatten().map(|(game, t)| (game.clone(), std::array::from_fn(|i| t[i].as_i64().unwrap_or(0)))).collect()
        })
    }
    /// How long the game was played, in the time that is picked on the right.
    fn time_row(&mut self, ui: &mut Ui, r: Rect, a: &Account, g: &Game) {
        let c = pal();
        let p = ui.painter().clone();
        blend(&p, r, 12.0, 115.0, c.tile_a, c.tile_b);
        border(&p, r, 12.0, 1.0, c.edge);
        // Below the dropdown
        let resp = ui.interact(r, Id::new("play time"), Sense::click());
        mark(&p, pos2(r.left() + 23.0, r.center().y), "clock", 17.0, c.pink);
        let x = text_in(&p, Rect::from_min_max(pos2(r.left() + 40.0, r.top()), r.max), "Play time", outfit(14.0, 560), c.dim);
        let box_ = Rect::from_min_max(pos2(r.right() - 142.0, r.top() + 6.0), r.max - vec2(6.0, 6.0));
        if let Some(t) = self.store.times.get(&g.id) {
            // A new time pops in.
            let (text, id) = (played(t[self.store.range]), Id::new("played"));
            let shown = (g.id.clone(), text.clone());
            if ui.ctx().data(|d| d.get_temp::<(String, String)>(id)).as_ref() != Some(&shown) { ui.ctx().data_mut(|d| d.insert_temp(id, shown)); motion::start(id) }
            let s = 0.6 + 0.4 * motion::settle(motion::part(id, 0.42));
            let line = Rect::from_min_max(pos2(x + 14.0, r.top()), pos2(box_.left() - 10.0, r.bottom()));
            moved(ui, line.left_center(), s, Vec2::ZERO, |ui| { text_in(ui.painter(), line, &text, outfit(18.0, 680), c.text); })
        }
        self.dd(ui, box_, Id::new("play time range"), "", RANGES[self.store.range.min(3)], ROW, |app| {
            let options = RANGES.iter().enumerate().map(|(i, name)| Opt::new(*name, "").value(i.to_string())).collect();
            Menu::new(options, app.store.range.to_string(), |app, o| { app.store.range = o.value.parse().unwrap_or(0).min(3); app.remember() })
        });
        if resp.secondary_clicked() {
            let (a, g) = (a.id.clone(), g.clone());
            self.point_menu(vec![Opt::title(own(&g.name)), Opt::new("Reset time", "refresh").danger().run(move |app| {
                let (a, g) = (a.clone(), g.clone());
                app.confirm(Dialog::new("Reset time", own(&g.name)).text("The play time starts again at 0.").danger(), "Reset", move |app| app.call("store.resetTime", json!({"account": a, "game": g.id}), |app, _| app.store.timed.1 = 0.0))
            })])
        }
    }

    pub fn open_library(&mut self) {
        if self.current().is_none() { return }
        self.store.timed.1 = 0.0;
        self.store.filter.clear();
        self.store.hit = None;
        motion::start(Id::new("slots in"));
        self.open_layer(Layer::Library)
    }
    pub fn draw_library(&mut self, ui: &mut Ui, r: Rect) {
        let Some((a, g)) = self.stored() else { return };
        let name = self.shown(&a);
        let room = self.sheet_frame(ui, r, "Game storage", |app, ui, line| {
            let x = text_in(ui.painter(), Rect::from_min_max(line.min, line.max - vec2(110.0, 0.0)), &format!("@{name}"), outfit(13.0, 580), rgb(0xffffff));
            ui.painter().vline(x + 9.0, line.center().y - 9.0..=line.center().y + 9.0, (1.0, rgba(0xffffff35)));
            app.status(ui, pos2(x + 19.0, line.center().y), &a, false) - line.left()
        });
        let c = pal();
        let Some(g) = g else {
            let q = room.center();
            mark(ui.painter(), q - vec2(0.0, 52.0), "game", 25.0, c.pink);
            text_mid(ui.painter(), Rect::from_center_size(q - vec2(0.0, 18.0), vec2(300.0, 26.0)), "No games yet", outfit(17.0, 680), c.text);
            let b = Btn::new("Add game", "plus").pink();
            let w = b.width(ui);
            if b.show(ui, Rect::from_center_size(q + vec2(0.0, 24.0), vec2(w, 38.0)), Id::new("first game")) { self.edit_game(true) }
            return
        };
        let narrow = self.ctx.content_rect().width() <= 900.0;
        self.load_times(&a.id);

        // The game
        let mut bar = Bar::new(at(room.left() + 22.0, room.top() + if narrow { 8.0 } else { 16.0 }, room.width() - 44.0, 38.0));
        if !g.place.is_empty() && bar.end(ui, "use game", Btn::new("Use for launch", "play")) { self.use_game(&g) }
        let mut low = 0.0;
        let note = if g.note.is_empty() { "Add notes" } else { &g.note };
        let first = note.lines().next().unwrap_or("");
        let note_button = Btn::new(first, "note").bare().left().pad(8.0);
        let (add, edit) = (Btn::new("Add game", "plus"), 34.0);
        let wide = if narrow { bar.room().width() - add.width(ui) - edit - 18.0 } else { (room.width() * 0.29).max(200.0) };
        let q = bar.take_start(wide);
        self.dd(ui, q, Id::new("stored game"), "game", &g.name, Drop { radius: 11.0, size: 16.0, color: Some(c.rose) }, |app| {
            let Some((a, g)) = app.stored() else { return Menu::default() };
            let mut o: Vec<Opt> = app.games_of(&a.id).iter().map(|x| Opt::new(x.name.clone(), "game").image(x.icon.clone()).value(x.id.clone()).note(app.store.times.get(&x.id).map(|t| played(t[app.store.range])).unwrap_or_default()).count(x.slots.len())).collect();
            o.push(Opt::line());
            o.push(Opt::new("Add game", "plus").run(|app| app.edit_game(true)));
            Menu::new(o, g.map(|g| g.id).unwrap_or_default(), move |app, o| { app.select_game(&a.id, &o.value); app.store.filter.clear(); motion::start(Id::new("slots in")) })
        });
        let q = bar.take_start(edit);
        if Ic::new("edit", "Edit game").show(ui, Rect::from_center_size(q.center(), Vec2::splat(34.0)), Id::new("edit game")) { self.edit_game(false) }
        if bar.start(ui, "add game", add) { self.edit_game(true) }
        let q = if narrow { low = 34.0; at(room.left() + 22.0, room.top() + 48.0, room.width() - 44.0, 30.0) } else { bar.room() };
        if note_button.show(ui, q, Id::new("game note")) { self.edit_game(false) }
        if !g.note.is_empty() { tooltip(ui, q, &g.note) }
        let line_y = room.top() + if narrow { 54.0 } else { 67.0 } + low;
        ui.painter().hline(room.left() + 22.0..=room.right() - 22.0, line_y, (1.0, c.edge));
        self.time_row(ui, at(room.left() + 22.0, line_y + 12.0, room.width() - 44.0, 46.0), &a, &g);
        let line_y = line_y + 58.0;

        // Slots
        let text = self.store.filter.trim().to_lowercase();
        let found: Vec<(usize, Slot)> = g.slots.iter().enumerate().filter(|(_, s)| format!("{} {}", s.name, s.note).to_lowercase().contains(&text)).map(|(i, s)| (i, s.clone())).collect();
        let mut bar = Bar::new(at(room.left() + 22.0, line_y + 12.0, room.width() - 44.0, 36.0));
        if bar.end(ui, "add slot", Btn::new("Add slot", "plus").pink()) { self.edit_slot("") }
        let q = bar.take_end(scope_width(ui, "Search all slots", 13.0));
        let mut all = false;
        if scope(ui, q.min, 36.0, Id::new("all slots"), &mut all, "Search all slots", 13.0).0 { let text = self.store.filter.clone(); self.open_finder(text) }
        let q = bar.take_end(245f32.min(room.width() * 0.32));
        let mut filter = std::mem::take(&mut self.store.filter);
        let typed = Text::new("Search slots").icon("search").radius(10.0).key(if narrow { "" } else { "Ctrl F" }).show(ui, q, Id::new("slot query"), &mut filter);
        self.store.filter = filter;
        _ = typed;
        let left = bar.room();
        mark(ui.painter(), pos2(left.left() + 9.0, left.center().y), "box", 18.0, c.pink);
        let x = text_in(ui.painter(), Rect::from_min_max(pos2(left.left() + 27.0, left.top()), left.max), "Slots", outfit(17.0, 680), c.text);
        let b = badge(ui.painter(), pos2(x + 9.0, left.center().y - 10.0), &if text.is_empty() { g.slots.len().to_string() } else { format!("{} / {}", found.len(), g.slots.len()) }, "", 90.0);
        rule(ui.painter(), b.right() + 12.0..=left.right() - 4.0, left.center().y, true);

        // Cards
        let cards = Rect::from_min_max(pos2(room.left() + 16.0, line_y + 60.0), room.max - vec2(8.0, 1.0));
        let end = std::mem::take(&mut self.store.last);
        Col::scroll(ui, cards, Id::new(("slots", &a.id, &g.id)), vec2(2.0, 2.0), 0.0, |col| {
            let w = col.w - 8.0;
            let n = if narrow { 2 } else { 3 };
            let one = (w - 14.0 * (n as f32 - 1.0)) / n as f32;
            let cover_h = ((r.height() - (room.top() - r.top()) - 419.0) / 2.0).clamp(126.0, 235.0);
            let info = |ui: &Ui, s: &Slot| block_height(ui.painter(), one - 32.0, if s.note.is_empty() { "Add notes" } else { &s.note }, outfit(14.0, 440));
            if found.is_empty() && !text.is_empty() {
                let r = col.next(150.0);
                text_mid(col.ui.painter(), at(r.left(), r.top() + 40.0, r.width(), 24.0), "No slots found", outfit(14.0, 500), c.dim);
                let b = Btn::new("Clear search", "");
                let w = b.width(col.ui);
                if b.show(col.ui, Rect::from_center_size(pos2(r.center().x, r.top() + 90.0), vec2(w, 36.0)), Id::new("clear slots")) { self.store.filter.clear() }
                return
            }
            let count = found.len() + text.is_empty() as usize;
            let part = motion::part(Id::new("slots in"), 0.45 + 9.0 * 0.035);
            let mut act = None;
            for line in (0..count).step_by(n) {
                let row = &found[line.min(found.len())..(line + n).min(found.len())];
                let h = row.iter().map(|(_, s)| cover_h + 38.0 + info(col.ui, s).min(118.0) + 16.0).fold(if line + n >= count && text.is_empty() { 154.0 } else { 0.0 }, f32::max);
                let y = col.y;
                for k in 0..n {
                    let i = line + k;
                    if i >= count { break }
                    let r = at(col.x + k as f32 * (one + 14.0), y, one, h);
                    if !r.expand(30.0).intersects(col.ui.clip_rect()) { continue }
                    let t = ((part * (0.45 + 9.0 * 0.035) - i.min(9) as f32 * 0.035) / 0.45).clamp(0.0, 1.0);
                    risen(col.ui, r, t, false, |ui| match row.get(k) {
                        Some((number, s)) => if let Some(x) = self.slot_card(ui, r, cover_h, *number, s) { act = Some((s.clone(), x)) },
                        None => if add_tile(ui, r) { act = Some((Slot::default(), 0)) }
                    });
                }
                col.y = y + h + 14.0;
            }
            if end { col.ui.scroll_to_rect(at(col.x, col.y - 40.0, 10.0, 30.0), None) }
            col.y += 1.0;
            match act {
                Some((s, 0)) => self.edit_slot(&s.id),
                Some((s, 1)) => self.remove_slot(&s.id),
                Some((s, _)) => self.open_gallery(&s.name, &s.note, s.photos.clone(), 0),
                None => {}
            }
        });
    }
    /// Returns what was clicked: 0 = edit, 1 = remove, 2 = pictures.
    fn slot_card(&mut self, ui: &mut Ui, r: Rect, cover_h: f32, number: usize, s: &Slot) -> Option<u8> {
        let c = pal();
        let id = Id::new(("slot", &s.id));
        let was = motion::on(id.with("was"), ui.rect_contains_pointer(r));
        let p = ui.painter().clone();
        let mut act = None;
        shadow(&p, r, 16.0, 6.0, 14.0, rgba(0x0d071334));
        blend(&p, r, 16.0, 115.0, c.tile_a, c.tile_b);

        // Its first picture
        let pic = at(r.left() + 1.0, r.top() + 1.0, r.width() - 2.0, cover_h);
        let q = p.with_clip_rect(pic.intersect(p.clip_rect()));
        q.rect_filled(Rect::from_min_max(pic.min, pic.max + vec2(0.0, 20.0)), 15.0, rgb(0x170f1a));
        glow(&q, pic.center(), vec2(pic.width() * 1.3, pic.height() * 1.3), rgb(0x463044));
        let some = !s.photos.is_empty();
        let resp = ui.interact(pic, id.with("cover"), Sense::click()).on_hover_cursor(if some { CursorIcon::ZoomIn } else { CursorIcon::PointingHand });
        hot(&resp);
        let over = motion::on(id.with("over"), resp.hovered());
        if some {
            let grow = motion::spring(id.with("grow"), if resp.hovered() { 1.04 } else { 1.0 });
            let shown = self.photo(&s.photos[0], pic.size());
            contained(&q, Rect::from_center_size(pic.center(), pic.size() * grow), 0.0, shown)
        } else {
            let text = "Add pictures";
            let w = width(&p, text, outfit(14.0, 560)) + 27.0;
            let color = mix(c.pink, c.rose, over);
            mark(&p, pos2(pic.center().x - w / 2.0 + 9.0, pic.center().y), "image", 18.0, color);
            text_in(&p, at(pic.center().x - w / 2.0 + 27.0, pic.center().y - 10.0, w, 20.0), text, outfit(14.0, 560), color);
        }
        p.hline(pic.x_range(), pic.bottom() - 0.5, (1.0, rgba(0xffcadd1f)));
        let tag = |r: Rect| { p.rect_filled(r, 9.0, rgba(0x140b17d9)); border(&p, r, 9.0, 1.0, rgba(0xffceea36)) };
        let text = format!("{:02}", number + 1);
        let w = width(&p, &text, exo(13.0, 800)) + 18.0;
        let q = at(pic.left() + 10.0, pic.top() + 10.0, w, 24.0);
        tag(q);
        text_mid(&p, q, &text, exo(13.0, 800), c.rose);
        if some {
            let text = s.photos.len().to_string();
            let w = width(&p, &text, outfit(12.0, 580)) + 37.0;
            let q = at(pic.right() - 10.0 - w, pic.top() + 10.0, w, 24.0);
            tag(q);
            mark(&p, pos2(q.left() + 16.0, q.center().y), "image", 14.0, c.rose);
            text_in(&p, Rect::from_min_max(pos2(q.left() + 28.0, q.top()), q.max), &text, outfit(12.0, 580), rgb(0xffffff));
        }
        if resp.on_hover_text(tr(if some { "View pictures" } else { "Add pictures" })).clicked() { sound::play("press", 1.0); act = Some(if some { 2 } else { 0 }) }

        // Name and buttons
        let y = pic.bottom() + 7.0;
        let name = Rect::from_min_max(pos2(r.left() + 15.0, y), pos2(r.right() - 73.0, y + 30.0));
        let resp = ui.interact(name, id.with("name"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        hot(&resp);
        text_in(&p, name, &own(&s.name), outfit(17.0, 680), mix(c.text, c.rose, motion::on(id.with("named"), resp.hovered())));
        if resp.clicked() { sound::play("press", 1.0); act = Some(0) }
        if Ic::new("edit", "Edit").color(c.rose).show(ui, at(r.right() - 71.0, y, 30.0, 30.0), id.with("edit")) { act = Some(0) }
        if Ic::new("trash", "Remove").color(rgb(0xc5aebe)).show(ui, at(r.right() - 40.0, y, 30.0, 30.0), id.with("remove")) { act = Some(1) }

        // Notes. Long ones can be scrolled.
        let note = if s.note.is_empty() { "Add notes" } else { &s.note };
        let font = outfit(14.0, 440);
        let h = block_height(&p, r.width() - 32.0, note, font.clone());
        let view = Rect::from_min_max(pos2(r.left() + 1.0, y + 31.0), pos2(r.right() - 1.0, (y + 31.0 + 118.0).min(r.bottom() - 12.0)));
        let resp = ui.interact(Rect::from_min_max(view.min, r.max), id.with("note"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        hot(&resp);
        let color = mix(rgb(0xdecfdf), rgb(0xffffff), motion::on(id.with("noted"), resp.hovered()));
        if h <= view.height() + 1.0 { text_block(&p, pos2(r.left() + 16.0, view.top()), r.width() - 32.0, &note, font, color); } else {
            Col::scroll(ui, view, id.with("scroll"), vec2(15.0, 0.0), 0.0, |col| { let h = text_block(col.ui.painter(), pos2(col.x, col.y), col.w, &note, font, color); col.next(h); });
        }
        if resp.clicked() { sound::play("press", 1.0); act = Some(0) }
        border(&p, r, 16.0, 1.0, mix(c.edge, rgba(0xff97be9e), was));
        act
    }

    fn use_game(&mut self, g: &Game) {
        self.place = g.place.clone();
        self.join_by = super::inspector::PLACE;
        self.target.clear();
        self.put("General", "SavedPlaceId", &g.place);
        self.put("General", "SavedJobId", "");
        self.tab = 0;
        self.close_layer(Layer::Library);
        self.ok(format!("{} is ready to launch", g.name))
    }

    // Games

    fn edit_game(&mut self, fresh: bool) {
        let Some((a, g)) = self.stored() else { return };
        let old = if fresh { None } else { g };
        let known: Vec<Rc<Place>> = self.favorites.iter().chain(&self.recent).cloned().collect();
        let mut d = Dialog::new(if old.is_some() { "Edit game" } else { "Add game" }, format!("@{}", self.shown(&a)));
        d = match &old {
            Some(g) => d.field(Field::new("Game", "name", g.name.clone())),
            None => {
                let mut seen = HashSet::new();
                let options = known.iter().filter(|p| p.server.is_empty() && seen.insert(p.name.clone())).map(|p| Opt::new(p.name.clone(), "game").image(p.icon.clone()).value(p.name.clone())).collect();
                let places: Vec<(String, String)> = known.iter().map(|p| (p.name.clone(), p.place.to_string())).collect();
                let mut last = String::new();
                d.choice("Game", "name", options, "", true, "Pick or type a game").part(move |_, _, form| {
                    // A known game brings its Place ID along.
                    let name = form.get("name").to_owned();
                    if name != last { if let Some((_, place)) = places.iter().find(|p| p.0 == name) { form.set("place", place.clone()) } last = name }
                })
            }
        };
        let (place, note) = old.as_ref().map(|g| (g.place.clone(), g.note.clone())).unwrap_or_default();
        d = d.field(Field::new("Place ID", "place", place).free().hint("Optional")).field(Field::new("Notes", "note", note).area().max(4000));
        if old.is_some() { d = d.extra_danger("Remove", "trash", |app| app.remove_game()) }
        self.modal(d.submit(if old.is_some() { "Save" } else { "Add" }, move |app, form| {
            let (name, typed) = (form.get("name").trim().to_owned(), form.get("place").trim().to_owned());
            let id = place_in(&typed);
            if name.is_empty() { return app.form_error("Enter a game") }
            if !typed.is_empty() && id.is_empty() { return app.form_error("The Place ID only has numbers") }
            let mut games = app.games_of(&a.id).to_vec();
            let mine = old.as_ref().map_or("", |g| &g.id);
            if games.iter().any(|x| x.id != mine && x.name.to_lowercase() == name.to_lowercase()) { return app.form_error("This game is already here") }
            let at_ = games.iter().position(|x| x.id == mine && !mine.is_empty()).unwrap_or_else(|| { games.push(Game { id: new_id(), ..Default::default() }); games.len() - 1 });
            let game = &mut games[at_];
            (game.name, game.place, game.note) = (name.clone(), id.clone(), form.get("note").trim().to_owned());
            if let Some(p) = known.iter().find(|p| p.place.to_string() == id && !p.icon.is_empty()) { game.icon = p.icon.clone() }
            let (account, game, new) = (a.id.clone(), game.id.clone(), old.is_none());
            app.save_games(&a.id, games, true, move |app| { if new { app.select_game(&account, &game); motion::start(Id::new("slots in")) } app.ok(if new { format!("{name} was added") } else { "Saved".into() }) })
        }))
    }
    fn remove_game(&mut self) {
        let Some((a, Some(g))) = self.stored() else { return };
        let d = Dialog::new("Remove game", "Caliburn").text(format!("{} and its {} will be removed from {}.", g.name, plural(g.slots.len(), "slot"), self.name(&a))).danger();
        self.confirm(d, "Remove", move |app| { let games = app.games_of(&a.id).iter().filter(|x| x.id != g.id).cloned().collect(); app.save_games(&a.id, games, false, |app| app.ok("Removed")); })
    }

    // Slots

    /// Changes one game in place and saves.
    fn change_slots(&mut self, form: bool, change: impl FnOnce(&mut Vec<Slot>), done: impl FnOnce(&mut App) + 'static) -> bool {
        let Some((a, Some(g))) = self.stored() else { return true };
        let mut games = self.games_of(&a.id).to_vec();
        if let Some(game) = games.iter_mut().find(|x| x.id == g.id) { change(&mut game.slots) }
        self.save_games(&a.id, games, form, done)
    }
    fn remove_slot(&mut self, id: &str) {
        let Some((_, Some(g))) = self.stored() else { return };
        let Some(s) = g.slots.iter().find(|s| s.id == id).cloned() else { return };
        let pictures = if s.photos.is_empty() { String::new() } else { format!(" and its {}", plural(s.photos.len(), "picture")) };
        self.confirm(Dialog::new("Remove slot", "Caliburn").text(format!("{}{pictures} will be removed.", s.name)).danger(), "Remove", move |app| { app.change_slots(false, |slots| slots.retain(|x| x.id != s.id), |app| app.ok("Removed")); })
    }
    /// Opens a slot, or a new one when the id is empty.
    pub fn edit_slot(&mut self, id: &str) {
        let Some((a, Some(g))) = self.stored() else { return };
        let old = g.slots.iter().find(|s| s.id == id && !id.is_empty()).cloned();
        let (name, note, photos) = old.as_ref().map(|s| (s.name.clone(), s.note.clone(), s.photos.clone())).unwrap_or_default();
        let mut d = Dialog::new(if old.is_some() { "Edit slot" } else { "Add slot" }, format!("{} / {}", self.name(&a), g.name)).field(Field::new("Name", "name", name.clone())).field(Field::new("Notes", "note", note).area().max(4000)).value("photos", json!(photos).to_string());
        let title = if name.is_empty() { "Pictures".to_owned() } else { name };
        d = d.part(move |app, col, form| app.photo_part(col, form, &title));
        if let Some(s) = &old {
            let (a, b) = (s.id.clone(), s.id.clone());
            d = d.extra_icon("Remove", "trash", true, move |app| app.remove_slot(&a)).extra_icon("Duplicate slot", "copy", false, move |app| app.copy_slot(&b))
        }
        self.modal(d.submit(if old.is_some() { "Save" } else { "Add" }, move |app, form| {
            let new = old.is_none();
            let slot = Slot { id: old.as_ref().map_or_else(new_id, |s| s.id.clone()), name: form.get("name").trim().to_owned(), note: form.get("note").trim().to_owned(), photos: photos_in(form) };
            app.change_slots(true, |slots| match slots.iter_mut().find(|s| s.id == slot.id) { Some(s) => *s = slot, None => slots.push(slot) }, move |app| { if new { app.store.last = true } app.ok("Saved") })
        }))
    }
    fn copy_slot(&mut self, id: &str) {
        let Some((_, Some(g))) = self.stored() else { return };
        let Some(i) = g.slots.iter().position(|s| s.id == id) else { return };
        let mut copy = g.slots[i].clone();
        copy.id = new_id();
        copy.name += " (copy)";
        let next = copy.id.clone();
        self.change_slots(false, move |slots| slots.insert((i + 1).min(slots.len()), copy), move |app| app.edit_slot(&next));
    }

    /// The pictures of a slot in its form.
    fn photo_part(&mut self, col: &mut Col, form: &mut Form, title_: &str) {
        let c = pal();
        label_text(col.ui.painter(), at(col.x, col.y, col.w, 18.0), "Pictures", 13.0);
        col.y += 24.0;
        let mut photos = photos_in(form);
        let mut remove = None;
        if !photos.is_empty() {
            let n = ((col.w + 8.0) / 80.0).floor() as usize;
            let y = col.y;
            for (i, name) in photos.iter().enumerate() {
                let r = at(col.x + (i % n) as f32 * 80.0, y + (i / n) as f32 * 80.0, 72.0, 72.0);
                let id = Id::new(("photo", name, i));
                let x = Rect::from_center_size(r.right_top() + vec2(-6.0, 6.0), Vec2::splat(22.0));
                let resp = col.ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::ZoomIn);
                let gone = col.ui.interact(x, id.with("x"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                hot(&resp);
                hot(&gone);
                let s = press_scale(&resp, 1.04, 0.95) * motion::spring_from(id.with("in"), 0.6, 1.0);
                let shown = self.photo(name, r.size() * 1.8);
                moved(col.ui, r.center(), s, Vec2::ZERO, |ui| { let p = ui.painter(); p.rect_filled(r, 10.0, rgb(0x170f1a)); if let Some((t, size)) = shown { cover(p, r, 10.0, t, size, Color32::WHITE) } border(p, r, 10.0, 1.0, c.edge) });
                let s = press_scale(&gone, 1.12, 0.85);
                moved(col.ui, x.center(), s, Vec2::ZERO, |ui| { let p = ui.painter(); p.circle_filled(x.center(), 10.0, rgb(0x231420)); p.circle_stroke(x.center(), 9.5, (1.0, c.pink)); mark(p, x.center(), "x", 14.0, c.rose) });
                if gone.on_hover_text(tr("Remove")).clicked() { sound::play("delete", 1.0); remove = Some(i) } else if resp.clicked() { sound::play("press", 1.0); let all = photos.clone(); let title = title_.to_owned(); self.later(0.0, move |app| app.open_gallery(&title, "", all, i)) }
            }
            col.y = y + photos.len().div_ceil(n) as f32 * 80.0
        }
        if let Some(i) = remove { photos.remove(i); form.set("photos", json!(photos).to_string()) }
        let r = at(col.x, col.y, col.w, 54.0);
        let id = form.id("attach");
        let busy_ = self.inputs.contains_key(&id);
        let resp = col.ui.interact(r, id, if busy_ { Sense::hover() } else { Sense::click() }).on_hover_cursor(CursorIcon::PointingHand);
        hot(&resp);
        let over = drop::over();
        let lit = motion::on(id.with("lit"), over || resp.hovered());
        let s = press_scale(&resp, 1.01, 0.97);
        moved(col.ui, r.center(), s, Vec2::ZERO, |ui| {
            let p = ui.painter();
            p.rect_filled(r, 10.0, mix(c.wash, rgba(0xff91b736), lit));
            if over { border(p, r, 10.0, 1.5, c.pink) } else { dashed(p, r, 10.0, rgba(0xff97b993)) }
            if busy_ { return busy(p, r.center(), 20.0, c.pink) }
            let text = "Pick, drop or paste";
            let w = width(p, text, outfit(14.0, 560)) + 26.0;
            mark(p, pos2(r.center().x - w / 2.0 + 9.0, r.center().y), "image", 18.0, c.pink);
            text_in(p, Rect::from_min_max(pos2(r.center().x - w / 2.0 + 26.0, r.top()), r.max), text, outfit(14.0, 560), c.pink);
        });
        if resp.clicked() { sound::play("press", 1.0); drop::pick(self.dropped.clone(), self.ctx.clone(), self.window.handle) }
        col.y += 60.0;
        text_in(col.ui.painter(), at(col.x, col.y, col.w, 16.0), "Up to 6, 5 MB each", outfit(12.0, 430), c.dim);
        col.y += 16.0 + col.gap
    }
    /// Puts pictures into the open slot form, one after the other.
    fn attach(&mut self, mut files: Vec<Vec<u8>>) {
        let Some(d) = self.dialog.as_ref().filter(|d| d.form.values.contains_key("photos")) else { return };
        if files.is_empty() { return }
        let (id, serial) = (d.form.id("attach"), d.form.serial);
        if photos_in(&d.form).len() >= 6 { self.form_error("A slot holds up to 6 pictures"); return }
        let bytes = files.remove(0);
        let known = [&b"\x89PNG"[..], b"\xff\xd8\xff", b"GIF8"].iter().any(|m| bytes.starts_with(m)) || bytes.len() > 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP";
        if !known || bytes.len() > 5 * 1024 * 1024 { self.form_error("Use a PNG, JPG, WebP or GIF of up to 5 MB"); return }
        use base64::Engine;
        let data = base64::engine::general_purpose::STANDARD.encode(&bytes);
        self.inputs.insert(id, String::new());
        self.ask("store.photo", json!({"data": data}), move |app, v| {
            app.inputs.remove(&id);
            match v {
                Ok(v) => if let Some(d) = app.dialog.as_mut().filter(|d| d.form.serial == serial) {
                    let mut photos = photos_in(&d.form);
                    photos.push(v.as_str().unwrap_or("").to_owned());
                    d.form.set("photos", json!(photos).to_string());
                    sound::play("pop", 1.0);
                    app.attach(files)
                },
                Err(e) => { app.form_error(e); }
            }
        })
    }
    /// Files and text that were dropped, pasted or picked.
    pub fn take_drops(&mut self) {
        let new: Vec<drop::Dropped> = self.dropped.lock().map(|mut d| std::mem::take(&mut *d)).unwrap_or_default();
        let slot = self.top() == Some(Layer::Popup) && self.dialog.as_ref().is_some_and(|d| d.form.values.contains_key("photos"));
        for d in new {
            match d {
                drop::Dropped::Text(text) => if text.contains("_|WARNING") && self.open { self.add_cookies(&text) },
                drop::Dropped::Files(files) => if slot { self.attach(files) },
            }
        }
        // The toolkit keeps Ctrl V to itself, so the key is looked at here.
        let down = slot && self.window.paste_key();
        if down && !self.store.pasting { drop::paste(self.dropped.clone(), self.ctx.clone(), self.window.handle) }
        self.store.pasting = down;
        if slot { for e in self.ctx.input(|i| i.events.clone()) { if let egui::Event::PasteImage(picture) = e { drop::paste_picture(&picture, self.dropped.clone(), self.ctx.clone()) } } }
    }

    // Pictures in full size

    fn open_gallery(&mut self, name: &str, note: &str, photos: Vec<String>, index: usize) { self.store.gallery = Some(Gallery { name: name.into(), note: note.into(), photos, index, way: 1.0 }); self.open_layer(Layer::Viewer) }
    pub fn viewer_rect(&self, ui: &Ui) -> Rect {
        let w = (self.shell.width() * 0.94).min(1150.0);
        let note = self.store.gallery.as_ref().filter(|g| !g.note.is_empty()).map_or(0.0, |g| (block_height(ui.painter(), w - 36.0, &g.note, outfit(14.0, 430))).min(self.shell.height() * 0.15) + 24.0);
        Rect::from_center_size(self.shell.center(), vec2(w, 54.0 + self.shell.height() * 0.69 + note))
    }
    pub fn turn_photo(&mut self, step: i32) {
        let Some(g) = self.store.gallery.as_mut().filter(|g| g.photos.len() > 1) else { return };
        let n = g.photos.len() as i32;
        g.index = ((g.index as i32 + step + n) % n) as usize;
        g.way = step as f32;
        motion::start(Id::new("photo"));
        sound::play("slide", if step > 0 { 1.1 } else { 0.9 })
    }
    pub fn draw_viewer(&mut self, ui: &mut Ui, r: Rect) {
        let c = pal();
        let Some(g) = &self.store.gallery else { return };
        let (name, note, n, index, way) = (g.name.clone(), g.note.clone(), g.photos.len(), g.index, g.way);
        let photo = g.photos[index.min(n - 1)].clone();
        let p = ui.painter().clone();
        p.rect_filled(r, 16.0, rgb(0x19101c));
        if Ic::new("x", "Close").mute().show(ui, at(r.right() - 48.0, r.top() + 12.0, 30.0, 30.0), Id::new("close viewer")) { self.close_top() }
        let text = format!("{} / {n}", index + 1);
        let w = badge_width(&p, &text);
        badge(&p, pos2(r.right() - 57.0 - w, r.top() + 17.0), &text, "", 100.0);
        text_in(&p, at(r.left() + 18.0, r.top(), r.width() - 90.0 - w, 54.0), &own(&name), outfit(17.0, 680), c.text);
        let light = at(r.left() + 1.0, r.top() + 54.0, r.width() - 2.0, self.shell.height() * 0.69);
        p.rect_filled(light, 0.0, rgb(0x0f0810));
        let t = motion::part(Id::new("photo"), 0.38);
        let e = motion::settle(t);
        let shown = self.photo(&photo, light.size());
        faded(ui, if t < 1.0 { t } else { 1.0 }, |ui| contained(&ui.painter().with_clip_rect(light.intersect(ui.clip_rect())), light.translate(vec2(way * 80.0 * (1.0 - e), 0.0)), 0.0, shown));
        if n > 1 {
            for (icon, tip, x, step) in [("left", "Previous", light.left() + 10.0, -1), ("right", "Next", light.right() - 52.0, 1)] {
                let q = at(x, light.center().y - 21.0, 42.0, 42.0);
                let resp = ui.interact(q, Id::new(("turn", step)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                hot(&resp);
                let s = press_scale(&resp, 1.08, 0.88);
                moved(ui, q.center(), s, Vec2::ZERO, |ui| { let p = ui.painter(); p.circle_filled(q.center(), 21.0, rgba(0x2c182af0)); p.circle_stroke(q.center(), 20.5, (1.0, c.edge)); mark(p, q.center(), icon, 18.0, c.rose) });
                if resp.on_hover_text(tr(tip)).clicked() { self.turn_photo(step) }
            }
        }
        if !note.is_empty() {
            let view = Rect::from_min_max(pos2(r.left(), light.bottom()), r.max);
            Col::scroll(ui, view, Id::new("photo note"), vec2(18.0, 12.0), 0.0, |col| { let h = text_block(col.ui.painter(), pos2(col.x, col.y), col.w, &own(&note), outfit(14.0, 430), c.dim); col.next(h); });
        }
        border(&p, r, 16.0, 1.0, c.edge)
    }

    // Search in every slot

    pub fn open_finder(&mut self, text: String) {
        self.store.find = text;
        self.store.seen = 0;
        self.store.at = None;
        self.open_layer(Layer::Finder);
        self.later(0.02, |app| app.focus_text(Id::new("item query")))
    }
    pub fn close_finder(&mut self) { self.store.hit = None; self.close_layer(Layer::Finder) }
    fn find_items(&mut self) {
        let wanted = self.store.find.trim().to_lowercase();
        if self.store.seen == self.news && self.store.looked == wanted { return }
        if self.store.looked != wanted { self.store.at = None; self.store.scroll = true }
        self.store.seen = self.news;
        self.store.looked = wanted.clone();
        let mut hits = vec![];
        if !wanted.is_empty() { for a in &self.accounts { for g in self.games_of(&a.id) { for (i, s) in g.slots.iter().enumerate() { if s.name.to_lowercase().contains(&wanted) || s.note.to_lowercase().contains(&wanted) { hits.push(Found { account: a.clone(), game: g.id.clone(), game_name: g.name.clone(), slot: s.clone(), number: i }) } } } } }
        self.store.hits = hits
    }
    fn open_hit(&mut self, i: usize) {
        let Some(h) = self.store.hits.get(i) else { return };
        let (place, slot) = ((h.account.id.clone(), h.game.clone()), h.slot.id.clone());
        self.store.hit = Some(place);
        self.edit_slot(&slot)
    }
    pub fn finder_keys(&mut self) -> bool {
        let ctx = self.ctx.clone();
        let hit = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        if hit(Modifiers::COMMAND, Key::F) { self.focus_text(Id::new("item query")); return true }
        let n = self.store.hits.len();
        if hit(Modifiers::NONE, Key::Enter) { self.open_hit(self.store.at.unwrap_or(0)); return true }
        let (down, up) = (hit(Modifiers::NONE, Key::ArrowDown), hit(Modifiers::NONE, Key::ArrowUp));
        if (down || up) && n > 0 {
            self.store.at = match self.store.at { None if down => Some(0), None => None, Some(0) if up => None, Some(i) => Some(if down { (i + 1).min(n - 1) } else { i - 1 }) };
            self.store.scroll = true;
            sound::play("hover", 1.0);
            return true
        }
        false
    }
    pub fn draw_finder(&mut self, ui: &mut Ui, r: Rect) {
        self.find_items();
        let c = pal();
        let room = self.sheet_frame(ui, r, "Item search", |_, ui, line| { mark(ui.painter(), pos2(line.left() + 9.0, line.center().y), "box", 18.0, rgb(0xffffff)); text_in(ui.painter(), Rect::from_min_max(pos2(line.left() + 27.0, line.top()), line.max), "All accounts and games", outfit(13.0, 500), rgb(0xffffff)) - line.left() });
        let p = ui.painter().clone();
        let bar = at(room.left() + 23.0, room.top() + 18.0, room.width() - 46.0, 43.0);
        let sw = scope_width(ui, "Search all slots", 14.0);
        let mut on = true;
        if scope(ui, pos2(bar.right() - sw, bar.top()), 43.0, Id::new("only here"), &mut on, "Search all slots", 14.0).0 { self.close_finder() }
        let mut find = std::mem::take(&mut self.store.find);
        Text::new("Search slot names and notes").icon("search").radius(10.0).font(outfit(15.0, 450)).key("Ctrl F").show(ui, Rect::from_min_max(bar.min, pos2(bar.right() - sw - 20.0, bar.bottom())), Id::new("item query"), &mut find);
        self.store.find = find;
        let text = self.store.find.trim().to_owned();
        let wanted = self.store.looked.clone();

        // How much was found
        let line_ = at(room.left() + 24.0, bar.bottom() + 18.0, room.width() - 48.0, 28.0);
        let mut right = line_.right();
        if !text.is_empty() {
            let accounts = self.store.hits.iter().map(|h| &h.account.id).collect::<HashSet<_>>().len();
            let games = self.store.hits.iter().map(|h| h.game_name.to_lowercase()).collect::<HashSet<_>>().len();
            for (icon, text) in [("game", plural(games, "game")), ("users", plural(accounts, "account"))] {
                let w = width(&p, &text, outfit(13.0, 430)) + 46.0;
                right -= w;
                let q = at(right, line_.top(), w, 28.0);
                p.rect_filled(q, 14.0, c.wash);
                mark(&p, pos2(q.left() + 20.0, q.center().y), icon, 16.0, c.pink);
                text_in(&p, Rect::from_min_max(pos2(q.left() + 34.0, q.top()), q.max), &text, outfit(13.0, 430), rgb(0xffe9f2));
                right -= 10.0
            }
        }
        mark(&p, pos2(line_.left() + 9.0, line_.center().y), "box", 18.0, c.pink);
        let x = text_in(&p, Rect::from_min_max(pos2(line_.left() + 28.0, line_.top()), line_.max), &if text.is_empty() { "Find an item".into() } else { plural(self.store.hits.len(), "slot") }, outfit(17.0, 680), c.text);
        rule(&p, x + 10.0..=right - 2.0, line_.center().y, true);

        let cols = |r: Rect| { let w = r.width() - 20.0 - 72.0; let mut x = r.left(); let mut out = [(0.0, 0.0); 4]; for (i, f) in [1.05, 1.05, 1.32, 1.8].into_iter().enumerate() { let own = w * f / 5.22; out[i] = (x, own); x += own + 18.0 } out };
        let head = at(room.left() + 1.0, line_.bottom() + 14.0, room.width() - 2.0, 34.0);
        p.rect_filled(head, 0.0, rgba(0xffb6d40b));
        for y in [head.top(), head.bottom()] { p.hline(head.x_range(), y, (1.0, rgba(0xffb8d51c))); }
        for ((x, w), text) in cols(Rect::from_min_max(head.min + vec2(29.0, 0.0), head.max - vec2(35.0, 0.0))).into_iter().zip(["Account", "Game", "Slot", "Notes"]) { text_in(&p, at(x, head.top(), w, 34.0), text, outfit(12.0, 560), c.dim); }

        // The lines at the bottom
        let foot = Rect::from_min_max(pos2(room.left(), room.bottom() - 46.0), room.max);
        let low = p.with_clip_rect(foot.intersect(p.clip_rect()));
        low.rect_filled(Rect::from_min_max(foot.min - vec2(0.0, 30.0), foot.max - vec2(1.0, 1.0)), 22.0, rgba(0x180e19bf));
        p.hline(foot.x_range(), foot.top(), (1.0, c.edge));
        mark(&p, pos2(foot.left() + 32.0, foot.center().y), "edit", 16.0, c.pink);
        text_in(&p, Rect::from_min_max(pos2(foot.left() + 46.0, foot.top()), foot.max), "Open a slot to view or edit it", outfit(12.0, 430), c.dim);
        let mut x = foot.right() - 24.0;
        for (key, text) in [("Esc", "Back"), ("Enter", "Open"), ("↓", "Move"), ("↑", "")] {
            if !text.is_empty() { x -= width(&p, text, outfit(12.0, 430)); text_in(&p, at(x, foot.top(), 60.0, 46.0), text, outfit(12.0, 430), c.dim); x -= 6.0 }
            x -= width(&p, key, outfit(12.0, 540)) + 14.0;
            key_cap(&p, pos2(x, foot.center().y - 11.0), key);
            x -= if key == "↓" { 4.0 } else { 9.0 }
        }

        let view = Rect::from_min_max(pos2(room.left() + 12.0, head.bottom()), pos2(room.right() - 4.0, foot.top()));
        if self.store.hits.is_empty() {
            mark(&p, view.center() - vec2(0.0, 22.0), "search", 30.0, c.pink);
            return text_mid(&p, Rect::from_center_size(view.center() + vec2(0.0, 18.0), vec2(400.0, 26.0)), if text.is_empty() { "Search every slot" } else { "No slots found" }, outfit(17.0, 680), rgb(0xffffff))
        }
        let hits = std::mem::take(&mut self.store.hits);
        let mut open = None;
        let scroll = std::mem::take(&mut self.store.scroll);
        Col::scroll(ui, view, Id::new(("hits", &wanted)), vec2(0.0, 4.0), 0.0, |col| {
            let w = col.w - 8.0;
            for (k, h) in hits.iter().enumerate() {
                let r = at(col.x, col.y, w, 74.0);
                col.y += 74.0;
                let on = self.store.at == Some(k);
                if on && scroll { col.ui.scroll_to_rect(r, None) }
                if !r.intersects(col.ui.clip_rect()) { continue }
                let id = Id::new(("hit", k));
                let resp = col.ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                hot(&resp);
                let s = press_scale(&resp, 1.0, 0.985);
                let lit = motion::on(id.with("was"), on || resp.hovered());
                let photo = h.slot.photos.first().and_then(|x| self.photo(x, Vec2::splat(44.0)));
                let (name, shown) = (self.name(&h.account), self.shown(&h.account));
                moved(col.ui, r.center(), s, Vec2::ZERO, |ui| {
                    let p = ui.painter().clone();
                    p.rect_filled(r, 0.0, rgba(0x140b1755));
                    if lit > 0.0 { gradient(&p, r, 12.0, 105.0, &[(0.0, fade(rgba(0x612f47af), lit)), (1.0, fade(rgba(0x33192cc7), lit))]); border(&p, r, 12.0, 1.0, fade(rgba(0xff91b783), lit)) }
                    if lit < 1.0 { p.hline(r.x_range(), r.bottom() - 0.5, (1.0, rgba(0xffb4d027))); }
                    let [(x0, w0), (x1, w1), (x2, w2), (x3, w3)] = cols(Rect::from_min_max(r.min + vec2(16.0, 0.0), r.max - vec2(16.0, 0.0)));
                    let two = |x: f32, w: f32| (at(x, r.center().y - 19.0, w, 20.0), at(x, r.center().y + 2.0, w, 17.0));
                    let (a, b) = two(x0, w0);
                    text_in(&p, a, &own(&name), outfit(15.0, 670), c.text);
                    text_in(&p, b, &format!("@{shown}"), outfit(12.0, 450), c.dim);
                    mark(&p, pos2(x1 + 9.0, r.center().y), "game", 18.0, c.pink);
                    text_in(&p, at(x1 + 28.0, r.top(), w1 - 28.0, r.height()), &own(&h.game_name), outfit(14.0, 510), rgb(0xf8e5f0));
                    let pic = at(x2, r.center().y - 22.0, 44.0, 44.0);
                    p.rect_filled(pic, 10.0, rgb(0x150c17));
                    if h.slot.photos.is_empty() { mark(&p, pic.center(), "box", 18.0, c.pink) } else { contained(&p, pic.shrink(1.0), 9.0, photo) }
                    border(&p, pic, 10.0, 1.0, c.edge);
                    let (a, b) = two(x2 + 54.0, w2 - 54.0);
                    marked(&p, a, &h.slot.name, &wanted, outfit(15.0, 670), c.text, 1, false);
                    text_in(&p, b, &format!("Slot {:02}", h.number + 1), outfit(12.0, 450), c.dim);
                    marked(&p, at(x3, r.top() + 6.0, w3, r.height() - 12.0), if h.slot.note.is_empty() { "—" } else { &h.slot.note }, &wanted, outfit(14.0, 440), rgb(0xddd1df), 3, true);
                    mark(&p, pos2(r.right() - 26.0, r.center().y), "right", 18.0, c.pink);
                });
                if resp.clicked() { sound::play("press", 1.0); open = Some(k) }
            }
            col.y += 4.0
        });
        self.store.hits = hits;
        if let Some(k) = open { self.store.at = Some(k); self.open_hit(k) }
    }
}
fn photos_in(form: &Form) -> Vec<String> { serde_json::from_str::<Value>(form.get("photos")).ok().map(|v| list(&v).iter().filter_map(|x| x.as_str().map(str::to_owned)).collect()).unwrap_or_default() }

fn add_tile(ui: &mut Ui, r: Rect) -> bool {
    let c = pal();
    let id = Id::new("add tile");
    let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    hot(&resp);
    let was = motion::on(id.with("was"), resp.hovered());
    let s = press_scale(&resp, 1.012, 0.96);
    let turn = motion::spring(id.with("turn"), if resp.hovered() { 90.0 } else { 0.0 });
    moved(ui, r.center(), s, Vec2::ZERO, |ui| {
        let p = ui.painter();
        p.rect_filled(r, 16.0, mix(rgba(0xff91b608), rgba(0xff95ba18), was));
        dashed(p, r, 16.0, mix(rgba(0xff95ba66), rgba(0xff97be9e), was));
        let q = r.center() - vec2(0.0, 16.0);
        p.circle_filled(q, 24.5, rgba(0xff91b620));
        Mark::new("plus", 25.0, c.rose).turn(turn).draw(p, q);
        text_mid(p, Rect::from_center_size(r.center() + vec2(0.0, 32.0), vec2(r.width(), 22.0)), "Add slot", outfit(16.0, 540), c.rose);
    });
    if resp.clicked() { sound::play("press", 1.0) }
    resp.clicked()
}

/// Text with the part that was searched for in pink.
#[allow(clippy::too_many_arguments)]
fn marked(p: &egui::Painter, r: Rect, text: &str, wanted: &str, font: egui::FontId, color: Color32, rows: usize, short: bool) {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    super::paint::read_letters(&text);
    let chars: Vec<char> = text.chars().collect();
    let low: Vec<char> = chars.iter().map(|c| c.to_lowercase().next().unwrap_or(*c)).collect();
    let want: Vec<char> = wanted.split_whitespace().collect::<Vec<_>>().join(" ").chars().collect();
    let found = if want.is_empty() { None } else { low.windows(want.len()).position(|w| w == want) };
    let start = match found { Some(i) if short && i > 28 => i - 19, _ => 0 };
    let part = |a: usize, b: usize| chars[a..b].iter().collect::<String>();
    let mut job = egui::text::LayoutJob::default();
    let plain = egui::TextFormat { font_id: font.clone(), color, ..Default::default() };
    if start > 0 { job.append("…", 0.0, plain.clone()) }
    match found {
        Some(i) => {
            job.append(&part(start, i), 0.0, plain.clone());
            job.append(&part(i, i + want.len()), 0.0, egui::TextFormat { font_id: font, color: rgb(0xffc1d8), background: rgba(0xfd7da22e), ..Default::default() });
            job.append(&part(i + want.len(), chars.len()), 0.0, plain)
        }
        None => job.append(&part(start, chars.len()), 0.0, plain),
    }
    job.wrap = egui::text::TextWrapping { max_width: r.width(), max_rows: rows, break_anywhere: rows == 1, overflow_character: Some('…') };
    let g = p.layout_job(job);
    p.galley(pos2(r.left(), r.center().y - g.size().y / 2.0), g, color)
}
