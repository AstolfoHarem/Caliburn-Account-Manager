//! The saved clips inside of the window: a gallery, and the player that opens from it.
use super::{app::*, kit::*, lang::own, layers::{Col, Dialog, Field, Layer}, menu::{Menu, Opt, ROW}, motion, paint::*, player::{Now, Player, Screen}, servers::{Bar, picture_back}, sound, tags::{Tag, tag_chip, tag_width}};
use egui::{text::CCursor, Color32, CursorIcon, Id, Key, Modifiers, Rect, Sense, Ui, Vec2, pos2, vec2};
use serde_json::{Value, json};
use std::{collections::HashSet, path::Path, rc::Rc};

#[derive(Clone)]
pub struct Clip { file: String, name: String, /// What made it, and how that is called
    program: String, game: String, /// For Roblox the game inside of it
    tag: String, size: u64, seconds: f64 }
impl Clip {
    fn read(v: &Value) -> Clip { Clip { file: text(v, "file"), name: text(v, "name"), program: text(v, "program"), game: text(v, "game"), tag: text(v, "tag"), size: v["size"].as_u64().unwrap_or(0), seconds: v["seconds"].as_f64().unwrap_or(0.0) } }
    /// Where its picture comes from.
    fn cover(&self) -> String { cover_of(&self.file) }
    /// Under its name: the game and how large the file is.
    fn about(&self) -> String { [own(&self.game), if self.size > 0 { weight(self.size) } else { String::new() }].into_iter().filter(|part| !part.trim_matches(|c: char| !c.is_alphanumeric()).is_empty()).collect::<Vec<_>>().join(" · ") }
    /// Whether it belongs to a game ("game:Roblox") or has a tag ("tag:Blox Fruits").
    fn is(&self, only: &str) -> bool { match only.split_once(':') { Some(("game", name)) => self.game == name, Some((_, name)) => self.tag == name, None => true } }
}
/// Every name once with how often it is there, the most used ones first.
fn counted<'a>(names: impl Iterator<Item = &'a str>) -> Vec<(&'a str, usize)> {
    let mut all: Vec<(&str, usize)> = vec![];
    for name in names.filter(|name| !name.is_empty()) { match all.iter_mut().find(|other| other.0 == name) { Some(other) => other.1 += 1, None => all.push((name, 1)) } }
    all.sort_by_key(|(name, count)| (std::cmp::Reverse(*count), name.to_lowercase()));
    all
}
pub fn name_of(file: &str) -> String { Path::new(file).file_stem().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default() }
pub fn cover_of(file: &str) -> String { format!("clip:{}", Path::new(file).file_name().map(|name| name.to_string_lossy()).unwrap_or_default()) }

/// The name or tag of a clip while somebody types it. `sent` = on its way, and already shown.
struct Naming { file: String, name: String, tag: String, text: String, tags: bool, large: bool, /// Where the cursor starts
    start: Option<CCursor>, seen: bool, sent: bool }

#[derive(Default)]
pub struct ClipsView {
    all: Option<Rc<Vec<Clip>>>, serial: u64, find: String, /// Only the clips of a game or with a tag
    only: String, picked: HashSet<String>, deleting: bool,
    player: Option<Player>, pub screen: Option<Screen>, /// How high the video is shown, in pixels
    high: u32, /// The file in the player
    playing: String, /// The card under the mouse, and since when
    over: Option<(String, f64)>, /// The cards play with sound too
    loud: bool, /// The file that is shown large
    pub open: String, pub volume: f32, pub muted: bool, speed: usize, /// Whether it played before somebody took hold of its line
    held: Option<bool>, /// When the mouse moved last, and where it was
    moved: (f64, egui::Pos2),
    naming: Option<Naming>, /// The click that ends the typing does nothing else.
    spent: bool, /// When and where the list was drawn last, and whether it is scrolled so fast that nobody can see a picture
    spot: (f64, f32), rushing: bool,
}

impl ClipsView {
    pub fn new() -> ClipsView { ClipsView { volume: 1.0, speed: USUAL, ..Default::default() } }
    /// The editor wants the file for itself.
    pub fn let_player_go(&mut self) { self.playing.clear(); self.over = None; if let Some(player) = &mut self.player { player.close() } }
    /// Every clip with its file, its name and how long it is
    pub fn named(&self) -> Vec<(String, String, f64)> { self.all.iter().flat_map(|all| all.iter()).map(|clip| (clip.file.clone(), clip.name.clone(), clip.seconds)).collect() }
}

pub const SPEEDS: [(f64, &str); 8] = [(0.25, "0.25×"), (0.5, "0.5×"), (0.75, "0.75×"), (1.0, "1×"), (1.25, "1.25×"), (1.5, "1.5×"), (2.0, "2×"), (3.0, "3×")];
const USUAL: usize = 3;
/// The mouse has to stay on a card this long before it plays, so that nothing starts on the way to another one.
const STAYS: f64 = 0.16;
const TEXT: f32 = 81.0;

/// 0:07, 12:30 or 1:02:03
pub fn clock(seconds: f64) -> String {
    let all = if seconds.is_finite() { seconds.max(0.0) as u64 } else { 0 };
    if all >= 3600 { format!("{}:{:02}:{:02}", all / 3600, all / 60 % 60, all % 60) } else { format!("{}:{:02}", all / 60, all % 60) }
}
fn weight(bytes: u64) -> String { let mb = bytes as f64 / 1_048_576.0; if mb >= 1024.0 { format!("{:.2} GB", mb / 1024.0) } else { format!("{mb:.1} MB") } }

impl App {
    // The gallery

    pub fn open_clips(&mut self) {
        self.clips.picked.clear();
        self.clips.find.clear();
        self.clips.only.clear();
        self.open_layer(Layer::Clips);
        self.load_clips()
    }
    /// Reads the folder again, when it is shown.
    pub fn load_clips(&mut self) {
        if !self.layers.contains(&Layer::Clips) && !self.layers.contains(&Layer::Player) { return }
        self.clips.serial += 1;
        let serial = self.clips.serial;
        self.call("clips.list", json!({}), move |app, v| {
            if app.clips.serial != serial { return }
            let first = app.clips.all.is_none();
            let all: Vec<Clip> = list(&v).iter().map(Clip::read).collect();
            app.clips.picked.retain(|file| all.iter().any(|clip| clip.file == *file));
            if !all.iter().any(|clip| clip.is(&app.clips.only)) { app.clips.only.clear() }
            app.clips.all = Some(Rc::new(all));
            if first { motion::start(Id::new("clips in")) }
        })
    }
    fn found_clips(&self) -> Vec<usize> {
        let find = self.clips.find.trim().to_lowercase();
        self.clips.all.iter().flat_map(|all| all.iter().enumerate()).filter(|(_, clip)| clip.is(&self.clips.only) && (find.is_empty() || [&clip.name, &clip.game, &clip.tag].iter().any(|text| text.to_lowercase().contains(&find)))).map(|(i, _)| i).collect()
    }
    /// Shows only the clips of a game or with a tag. Nothing = all of them.
    fn only_clips(&mut self, only: &str) {
        self.clips.only = only.into();
        // What is out of sight must not be deleted with the rest.
        self.clips.picked.clear();
        motion::start(Id::new("clips in"))
    }
    fn clip_filter(&mut self, ui: &mut Ui, r: Rect) {
        let (icon, label) = match self.clips.only.split_once(':') { Some(("game", name)) => ("game", own(name)), Some((_, name)) => ("tag", own(name)), None => ("game", "All games".into()) };
        self.dd(ui, r, Id::new("clip filter"), icon, &label, ROW, |app| {
            let all = app.clips.all.clone().unwrap_or_default();
            let mut options = vec![Opt::new("All games", "game").value("").count(all.len())];
            for (name, count) in counted(all.iter().map(|clip| clip.game.as_str())) {
                let program = all.iter().find(|clip| clip.game == name).map(|clip| format!("program:{}", clip.program)).unwrap_or_default();
                options.push(Opt::new(name, "game").mine().image(program).value(format!("game:{name}")).count(count))
            }
            let tags = counted(all.iter().map(|clip| clip.tag.as_str()));
            if !tags.is_empty() { options.extend([Opt::line(), Opt::title("Tags")]) }
            options.extend(tags.into_iter().map(|(name, count)| Opt::new(name, "tag").mine().value(format!("tag:{name}")).count(count)));
            Menu { width: 250.0, ..Menu::new(options, app.clips.only.clone(), |app, o| { let only = o.value.clone(); app.only_clips(&only) }) }
        })
    }
    fn pick_all_clips(&mut self) {
        let Some(all) = self.clips.all.clone() else { return };
        let found = self.found_clips();
        let whole = !found.is_empty() && found.iter().all(|i| self.clips.picked.contains(&all[*i].file));
        for i in found { if whole { self.clips.picked.remove(&all[i].file); } else { self.clips.picked.insert(all[i].file.clone()); } }
        sound::play("switch", if whole { 0.88 } else { 1.12 })
    }

    pub fn draw_clips(&mut self, ui: &mut Ui, r: Rect) {
        let all = self.clips.all.clone();
        let room = self.sheet_frame(ui, r, "Clips", |_, ui, line| {
            let Some(all) = &all else { return 0.0 };
            mark(ui.painter(), pos2(line.left() + 8.0, line.center().y), "video", 16.0, rgb(0xffffff));
            text_in(ui.painter(), Rect::from_min_max(pos2(line.left() + 23.0, line.top()), line.max), &plural(all.len(), "clip"), outfit(13.0, 500), rgb(0xffffff)) - line.left()
        });
        let room = room.shrink2(vec2(22.0, 16.0));
        let mut col = Col { x: room.left(), y: room.top(), w: room.width(), gap: 14.0, line: false, ui };
        let col = &mut col;
        let found = self.found_clips();
        let empty = vec![];
        let clips: &Vec<Clip> = all.as_deref().unwrap_or(&empty);

        let mut bar = Bar::new(col.next(38.0));
        let picked = self.clips.picked.len();
        let label = if picked > 0 { format!("{picked} selected") } else { "Select all".into() };
        let wide = scope_width(col.ui, &label, 13.5).max(118.0);
        let box_ = bar.take_start(wide);
        let mut whole = !found.is_empty() && found.iter().all(|i| self.clips.picked.contains(&clips[*i].file));
        col.ui.add_enabled_ui(!found.is_empty(), |ui| if scope(ui, box_.min, box_.height(), Id::new("all clips"), &mut whole, &label, 13.5).0 { self.pick_all_clips() });
        if bar.end(col.ui, "clip folder", Btn::new("Open folder", "folder")) { self.tell("clips.folder", json!({})) }
        if bar.end(col.ui, "delete clips", Btn::new("Delete", "trash").danger().off(picked == 0).busy(self.clips.deleting)) { self.ask_delete_clips() }
        let wide = (bar.room().width() * 0.42).clamp(120.0, 190.0);
        let filter = bar.take_end(wide);
        self.clip_filter(col.ui, filter);
        let mut find = std::mem::take(&mut self.clips.find);
        Text::new("Search").icon("search").radius(11.0).max(60).show(col.ui, bar.room(), Id::new("clip query"), &mut find);
        self.clips.find = find;

        let body = Rect::from_min_max(pos2(room.left() - 6.0, col.y - 4.0), pos2(room.right() + 15.0, r.bottom() - 6.0));
        let mut over = None;
        if found.is_empty() { blank(col.ui, body, "video", if all.is_none() { "Loading" } else if clips.is_empty() { "No clips yet" } else { "Nothing found" }) } else {
            let gap = 14.0;
            let inner = body.width() - 21.0;
            let across = (((inner + gap) / (236.0 + gap)).floor() as usize).max(2);
            let wide = (inner - gap * (across - 1) as f32) / across as f32;
            let high = (wide * 9.0 / 16.0).round() + TEXT;
            Col::scroll(col.ui, body, Id::new("clips"), vec2(6.0, 6.0), 0.0, |col| {
                // Only the rows in sight are drawn, and only their pictures are loaded.
                let (top, rows, sight) = (col.y, found.len().div_ceil(across), col.ui.clip_rect());
                let row = |y: f32| ((y - top) / (high + gap)).floor().max(0.0) as usize;
                // No pictures are made for clips that only fly past.
                let (now, spot) = (motion::now(), sight.top() - top);
                if now > self.clips.spot.0 { self.clips.rushing = ((spot - self.clips.spot.1).abs() as f64) > 2000.0 * (now - self.clips.spot.0); self.clips.spot = (now, spot) }
                if self.clips.rushing { self.ctx.request_repaint_after_secs(0.05) }
                for n in row(sight.top())..(row(sight.bottom()) + 1).min(rows) {
                    for (k, i) in found.iter().skip(n * across).take(across).enumerate() {
                        let card = at(col.x + k as f32 * (wide + gap), top + n as f32 * (high + gap), wide, high);
                        if self.clip_card(col.ui, card, &clips[*i], n * across + k) { over = Some(clips[*i].file.clone()) }
                    }
                }
                col.y = top + rows as f32 * (high + gap) - gap
            });
        }
        self.hover_clip(over.filter(|_| self.top() == Some(Layer::Clips) && self.clips.open.is_empty() && !self.menu_open()))
    }

    /// Returns whether the mouse is on it.
    fn clip_card(&mut self, ui: &mut Ui, r: Rect, clip: &Clip, n: usize) -> bool {
        let c = pal();
        let id = Id::new(("clip", &clip.file));
        let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let over = resp.contains_pointer() && self.top() == Some(Layer::Clips);
        let picked = self.clips.picked.contains(&clip.file);
        let t = motion::on(id.with("over"), over);
        // The first ones come in one after the other.
        let come = motion::settle(((motion::part(Id::new("clips in"), 0.7) * 0.7 - n.min(12) as f32 * 0.025) / 0.4).clamp(0.0, 1.0));
        let scale = press_scale(&resp, 1.018, 0.97) * (0.9 + 0.1 * come);
        let mut act: Option<Act> = None;

        faded(ui, come.clamp(0.0, 1.0), |ui| moved(ui, r.center(), scale, Vec2::ZERO, |ui| {
            let p = ui.painter().clone();
            if t > 0.0 { shadow(&p, r, 15.0, 8.0, 22.0, fade(rgba(0x0000007a), t)) }
            gradient(&p, r, 15.0, 119.0, &[(0.0, c.panel_a), (1.0, c.panel_b)]);
            let pic = Rect::from_min_max(r.min + vec2(7.0, 7.0), pos2(r.right() - 7.0, r.bottom() - TEXT + 4.0));
            picture_back(&p, pic, 10.0);
            let picture = clip.cover();
            match if self.clips.rushing && !self.pics.contains_key(&picture) { None } else { self.pic(&picture) } { Some((t, size)) => cover(&p, pic, 10.0, t, size, Color32::WHITE), None => mark(&p, pic.center(), "video", 26.0, rgba(0xff95b97a)) }

            // It plays while the mouse is on it.
            let own_ = self.clips.playing == clip.file && self.clips.open.is_empty();
            let now = self.clips.player.as_ref().filter(|_| own_).map(Player::now).unwrap_or_default();
            let moving = self.clips.player.as_ref().filter(|_| own_).and_then(|player| player.picture(&self.clips.screen));
            let seen = motion::on(id.with("plays"), moving.is_some());
            if let Some((texture, size)) = moving {
                cover(&p, pic, 10.0, texture, size, Color32::from_white_alpha((seen * 255.0) as u8));
                if now.long > 0.0 {
                    let line = Rect::from_min_max(pos2(pic.left() + 10.0, pic.bottom() - 6.0), pos2(pic.right() - 10.0, pic.bottom() - 3.0));
                    p.rect_filled(line, 1.5, rgba(0xffffff4d));
                    p.rect_filled(Rect::from_min_max(line.min, pos2(line.left() + line.width() * (now.time / now.long) as f32, line.bottom())), 1.5, c.pink);
                }
            }
            if t < 1.0 && clip.seconds > 0.0 {
                let long = clock(clip.seconds.max(1.0).round());
                let w = width(&p, &long, outfit(12.0, 670)) + 14.0;
                let tag = at(pic.right() - w - 7.0, pic.bottom() - 27.0, w, 20.0);
                p.rect_filled(tag, 6.0, fade(rgba(0x0b060ecc), 1.0 - t));
                text_center(&p, tag, &own(&long), outfit(12.0, 670), fade(Color32::WHITE, 1.0 - t));
            }

            self.clip_title(ui, at(r.left() + 13.0, pic.bottom() + 7.0, r.width() - 26.0, 21.0), clip, false, outfit(13.5, 640), t);
            self.clip_about(&p, at(r.left() + 13.0, pic.bottom() + 28.0, r.width() - 26.0, 17.0), clip, 12.0, c.dim);
            if !clip.tag.is_empty() {
                // A click on the tag shows all clips with it.
                let place = at(r.left() + 12.0, pic.bottom() + 50.0, tag_width(&p, &clip.tag), 19.0);
                let chip = ui.interact(place, id.with("tag"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                hot(&chip);
                let lit = motion::on(id.with("tag over"), chip.hovered());
                tag_chip(&p, place.min, &Tag { name: clip.tag.clone(), color: mix(c.pink, c.text, lit * 0.3) });
                if chip.clicked() { let tag = format!("tag:{}", clip.tag); act = Some(Box::new(move |app| { sound::play("press", 1.1); let same = app.clips.only == tag; app.only_clips(if same { "" } else { &tag }) })) }
            }
            border(&p, r, 15.0, if picked { 2.0 } else { 1.0 }, if picked { c.pink } else { mix(c.edge, c.pink, t * 0.6) });

            let some = !self.clips.picked.is_empty();
            let box_ = motion::on(id.with("box"), over || some);
            if box_ > 0.0 {
                faded(ui, box_, |ui| {
                    let b = at(pic.left() + 9.0, pic.top() + 9.0, 19.0, 19.0);
                    ui.painter().rect_filled(b, 5.0, rgba(0x160d18cc));
                    if check(ui, b, id.with("pick"), picked).clicked() { sound::play("switch", if picked { 0.88 } else { 1.12 }); if picked { self.clips.picked.remove(&clip.file); } else { self.clips.picked.insert(clip.file.clone()); } }
                })
            }
            if t > 0.0 && over {
                faded(ui, t, |ui| {
                    let side = Vec2::splat(30.0);
                    let corner = |right: bool, low: bool| Rect::from_min_size(pos2(if right { pic.right() - 37.0 } else { pic.left() + 7.0 }, if low { pic.bottom() - 41.0 } else { pic.top() + 7.0 }), side);
                    if Ic::new("folder", "Show in folder").dark().size(15.0).show(ui, corner(true, false), id.with("folder")) { let file = clip.file.clone(); act = Some(Box::new(move |app| app.tell("clips.show", json!({"file": file})))) }
                    let loud = self.clips.loud;
                    if Ic::new(if loud { "sound" } else { "mute" }, if loud { "Mute" } else { "Unmute" }).dark().size(15.0).show(ui, corner(false, true), id.with("sound")) { self.clips.loud = !loud; if let Some(player) = &self.clips.player { player.sound(self.clips.volume, loud) } }
                    if Ic::new("full", "Open").dark().size(15.0).show(ui, corner(true, true), id.with("large")) { let file = clip.file.clone(); act = Some(Box::new(move |app| app.open_clip(&file))) }
                })
            }
        }));

        if let Some(act) = act { act(self) } else if resp.clicked() { if !self.clips.spent { self.open_clip(&clip.file) } } else if resp.secondary_clicked() {
            let (play, name, show, gone) = (clip.file.clone(), clip.file.clone(), clip.file.clone(), clip.file.clone());
            self.point_menu(vec![Opt::title(own(&clip.name)), Opt::new("Play", "play").run(move |app| app.open_clip(&play)), Opt::new("Rename", "edit").run(move |app| app.rename_clip(&name)), Opt::new("Show in folder", "folder").run(move |app| app.tell("clips.show", json!({"file": show}))),
                Opt::new("Delete", "trash").danger().run(move |app| app.delete_clips(vec![gone.clone()]))])
        }
        over
    }
    /// The icon of its game, then the name and how large the file is. Returns where it ends.
    fn clip_about(&mut self, p: &egui::Painter, r: Rect, clip: &Clip, size: f32, color: Color32) -> f32 {
        let mut x = r.left();
        if !clip.program.is_empty() {
            let box_ = Rect::from_center_size(pos2(x + 8.0, r.center().y), Vec2::splat(16.0));
            match self.pic(&format!("program:{}", clip.program)) { Some((texture, size)) => cover(p, box_, 3.5, texture, size, Color32::WHITE), None => mark(p, box_.center(), "game", 14.0, color) }
            x += 22.0
        }
        text_in(p, Rect::from_min_max(pos2(x, r.top()), r.max), &clip.about(), outfit(size, 450), color)
    }
    fn rename_clip(&mut self, file: &str) {
        let Some(all) = self.clips.all.clone() else { return };
        let Some(clip) = all.iter().find(|clip| clip.file == file) else { return };
        let old = file.to_owned();
        self.clips.naming = None;
        let form = Dialog::new("Rename clip", "Clips").field(Field::new("Name", "name", clip.name.clone()).max(120)).field(Field::new("Tag", "tag", clip.tag.clone()).max(60).free());
        self.modal(form.submit("Rename", move |app, form| {
            let (args, done) = app.let_go(&old, form.get("name"), form.get("tag"));
            app.form_ask("clips.rename", args, move |app, v| { let ok = v.is_some(); done(app, v); if ok { app.ok("Renamed") } })
        }))
    }
    /// A file that plays can't get another name, so the player lets go of it for a moment. Returns what to ask for, and what to do after that.
    fn let_go(&mut self, old: &str, name: &str, tag: &str) -> (Value, impl FnOnce(&mut App, Option<Value>) + 'static) {
        let now = self.clips.player.as_ref().filter(|_| self.clips.playing == old).map(|player| (player.now().time, player.plays()));
        if let (Some(_), Some(player)) = (now, &mut self.clips.player) { player.close(); self.clips.playing.clear() }
        let (args, old, tag) = (json!({"file": old, "name": name, "tag": tag}), old.to_owned(), tag.trim().to_owned());
        (args, move |app: &mut App, v: Option<Value>| {
            let new = v.as_ref().map_or(old.clone(), |v| text(v, "file"));
            // One that is still loaded comes with the old name, so it is asked for again.
            if let Some(picture @ super::app::Pic::Ready { .. }) = app.pics.remove(&cover_of(&old)) { app.pics.insert(cover_of(&new), picture); }
            if app.clips.picked.remove(&old) { app.clips.picked.insert(new.clone()); }
            // Until the folder was read again
            if v.is_some() && let Some(clip) = app.clips.all.as_mut().and_then(|all| Rc::make_mut(all).iter_mut().find(|clip| clip.file == old)) { clip.name = name_of(&new); clip.tag = tag; clip.file = new.clone() }
            app.clips.naming.take_if(|naming| naming.sent && naming.file == old);
            app.clips.over = None;
            if app.clips.open == old {
                app.clips.open = new.clone();
                if let (Some((time, plays)), Some(player)) = (now, &mut app.clips.player) { player.open(Path::new(&new), time, false); player.rate(SPEEDS[app.clips.speed].0); player.sound(app.clips.volume, app.clips.muted); player.play(plays); app.clips.playing = new }
            }
            app.load_clips()
        })
    }

    // Typing a name where it stands

    fn type_name(&mut self, file: &str, tags: bool, large: bool, start: Option<CCursor>) {
        self.save_name();
        let Some(clip) = self.clips.all.as_ref().and_then(|all| all.iter().find(|clip| clip.file == file)) else { return };
        let text = if tags { &clip.tag } else { &clip.name }.clone();
        let start = start.unwrap_or(CCursor::new(text.chars().count()));
        self.clips.naming = Some(Naming { file: file.into(), name: clip.name.clone(), tag: clip.tag.clone(), text, tags, large, start: Some(start), seen: true, sent: false })
    }
    fn names(&self, file: &str, tags: bool, large: bool) -> Option<&Naming> { self.clips.naming.as_ref().filter(|naming| naming.file == file && naming.tags == tags && (naming.large == large || naming.sent)) }
    fn types_name(&self) -> bool { self.clips.naming.as_ref().is_some_and(|naming| !naming.sent) }
    /// The name counts as soon as somebody presses Enter or clicks somewhere else. An empty one leaves the old one.
    fn save_name(&mut self) {
        let Some(naming) = self.clips.naming.as_mut().filter(|naming| !naming.sent) else { return };
        let text = naming.text.trim().to_owned();
        let (name, tag) = if naming.tags { (naming.name.clone(), text) } else { (text, naming.tag.clone()) };
        if name.is_empty() || name == naming.name && tag == naming.tag { self.clips.naming = None; return }
        naming.sent = true;
        let file = naming.file.clone();
        let (args, done) = self.let_go(&file, &name, &tag);
        self.ask("clips.rename", args, move |app, result| { let v = result.map_err(|error| app.bad(&error)).ok(); done(app, v) })
    }
    /// Once for every picture of the window, before it is drawn.
    fn tend_names(&mut self) {
        // A name that went out of sight is done.
        if self.clips.naming.as_ref().is_some_and(|naming| !naming.seen) { self.save_name() }
        let held = self.ctx.input(|i| i.pointer.any_down() || i.pointer.any_released());
        self.clips.spent = self.types_name() || self.clips.spent && held;
        if let Some(naming) = &mut self.clips.naming { naming.seen = naming.sent }
    }
    /// Every key belongs to the name while it is typed. Returns whether it is.
    pub fn naming_keys(&mut self) -> bool {
        if !self.types_name() || !matches!(self.top(), Some(Layer::Clips | Layer::Player)) { return false }
        if self.ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) { self.clips.naming = None }
        true
    }
    /// The text stays where it was, and only gets a cursor.
    fn name_box(&mut self, ui: &mut Ui, r: Rect, font: egui::FontId) {
        let Some(mut naming) = self.clips.naming.take() else { return };
        let id = Id::new("clip name");
        if let Some(start) = naming.start.take() {
            // What was typed before belongs to another name.
            self.ctx.data_mut(|data| data.remove::<egui::text_edit::TextEditState>(id));
            self.ctx.memory_mut(|m| m.request_focus(id));
            put_cursor(&self.ctx, id, start)
        }
        naming.seen = true;
        let typed = Text::new(if naming.tags { "Tag" } else { "Name" }).bare().font(font).max(if naming.tags { 60 } else { 120 }).show(ui, r, id, &mut naming.text);
        self.clips.naming = Some(naming);
        if typed.enter { ui.memory_mut(|m| m.surrender_focus(id)); sound::play("press", 1.1) }
        if typed.enter || typed.left { self.save_name() }
    }
    /// The name of a clip with a pencil behind it. A click on one of them makes it a text box. Returns where it ends.
    fn clip_title(&mut self, ui: &mut Ui, r: Rect, clip: &Clip, large: bool, font: egui::FontId, pencil: f32) -> f32 {
        const PENCIL: f32 = 21.0;
        let c = pal();
        let mut name = clip.name.clone();
        if let Some(naming) = self.names(&clip.file, false, large) {
            if !naming.sent {
                let wide = if large { (ui.painter().layout_no_wrap(naming.text.clone(), font.clone(), c.text).size().x + PENCIL).max(60.0).min(r.width()) } else { r.width() };
                self.name_box(ui, Rect::from_min_size(r.min, vec2(wide, r.height())), font);
                return r.left() + wide
            }
            name = naming.text.trim().into()
        }
        let end = text_in(ui.painter(), Rect::from_min_max(r.min, pos2(r.right() - PENCIL, r.bottom())), &own(&name), font.clone(), c.text);
        let id = Id::new(("clip title", &clip.file, large));
        let resp = ui.interact(Rect::from_min_max(pos2(r.left() - 4.0, r.top()), pos2(end + PENCIL, r.bottom())), id, Sense::click()).on_hover_cursor(CursorIcon::Text);
        hot(&resp);
        let lit = motion::on(id.with("over"), resp.hovered());
        let size = motion::spring(id.with("size"), if resp.is_pointer_button_down_on() { 0.8 } else if resp.hovered() { 1.18 } else { 1.0 });
        if pencil > 0.0 { mark(ui.painter(), pos2(end + 12.0, r.center().y), "edit", if large { 15.0 } else { 13.0 } * size, fade(mix(c.dim, c.pink, lit), pencil)) }
        if resp.clicked() {
            let start = resp.interact_pointer_pos().filter(|q| q.x < end).map(|q| ui.painter().layout_no_wrap(name, font, c.text).cursor_from_pos(vec2(q.x - r.left(), 1.0)));
            self.type_name(&clip.file, false, large, start)
        }
        end + PENCIL
    }
    /// The tag in the player. A click on it makes it a text box. Without one there is a place for it while the mouse is near.
    fn clip_tag(&mut self, ui: &mut Ui, left: f32, r: Rect, clip: &Clip, near: bool) {
        let c = pal();
        let mut tag = clip.tag.clone();
        if let Some(naming) = self.names(&clip.file, true, true) {
            if !naming.sent {
                let font = outfit(11.0, 670);
                let wide = (ui.painter().layout_no_wrap(naming.text.clone(), font.clone(), c.text).size().x + 20.0).clamp(46.0, (r.right() - left).max(46.0));
                let place = at(left, r.center().y - 9.0, wide, 19.0);
                ui.painter().rect_filled(place, 9.5, fade(c.pink, 0.2));
                border(ui.painter(), place, 9.5, 1.0, fade(c.pink, 0.75));
                return self.name_box(ui, Rect::from_min_max(place.min + vec2(8.0, 0.0), pos2(place.right() - 6.0, place.bottom())), font)
            }
            tag = naming.text.trim().into()
        }
        let id = Id::new(("clip tag", &clip.file));
        let none = tag.is_empty();
        let seen = if none { motion::on(id.with("near"), near) } else { 1.0 };
        let wide = if none { width(ui.painter(), "Tag", outfit(11.0, 670)) + 30.0 } else { tag_width(ui.painter(), &tag) };
        if seen <= 0.0 || left + wide >= r.right() { return }
        let place = at(left, r.center().y - 9.0, wide, 19.0);
        let resp = ui.interact(place, id, Sense::click()).on_hover_cursor(CursorIcon::Text);
        hot(&resp);
        let lit = motion::on(id.with("over"), resp.hovered());
        if none {
            let color = fade(mix(c.dim, c.pink, lit), seen);
            border(ui.painter(), place, 9.5, 1.0, fade(color, 0.6));
            mark(ui.painter(), pos2(place.left() + 12.0, place.center().y), "plus", 11.0, color);
            text_in(ui.painter(), Rect::from_min_max(pos2(place.left() + 21.0, place.top()), place.max), "Tag", outfit(11.0, 670), color);
        } else { tag_chip(ui.painter(), place.min, &Tag { name: tag, color: mix(c.pink, c.text, lit * 0.3) }); }
        if resp.clicked() { self.type_name(&clip.file, true, true, None) }
    }

    /// Starts the clip under the mouse, and stops it when the mouse leaves.
    fn hover_clip(&mut self, over: Option<String>) {
        if !self.clips.open.is_empty() { return }
        let now = motion::now();
        // Nothing may hold a file that is just being deleted or gets another name.
        let busy = self.clips.deleting || self.clips.naming.as_ref().is_some_and(|naming| naming.sent) || motion::asleep();
        let over = over.filter(|_| !busy);
        if self.clips.over.as_ref().map(|over| &over.0) != over.as_ref() {
            self.clips.over = over.map(|file| (file, now));
            if !self.clips.playing.is_empty() { self.clips.playing.clear(); if let Some(player) = &mut self.clips.player { player.close() } }
        }
        let Some((file, since)) = self.clips.over.clone() else { return };
        if self.clips.playing == file { return }
        if now - since >= STAYS { self.play_clip(&file, false) } else { self.ctx.request_repaint_after_secs((STAYS - (now - since)) as f32) }
    }

    fn ask_delete_clips(&mut self) { let files: Vec<String> = self.clips.picked.iter().cloned().collect(); self.delete_clips(files) }
    fn delete_clips(&mut self, files: Vec<String>) {
        if files.is_empty() || self.clips.deleting { return }
        let (title, note) = if files.len() == 1 { ("Delete this clip?".to_owned(), "It goes to the Recycle Bin.") } else { (format!("Delete {} clips?", files.len()), "They go to the Recycle Bin.") };
        self.confirm(Dialog::new(title, "Clips").text(note).danger(), "Delete", move |app| {
            // The large one goes on with its neighbour.
            let next = if files.contains(&app.clips.open) { app.beside(1).or_else(|| app.beside(-1)).filter(|next| !files.contains(next)) } else { None };
            if files.contains(&app.clips.open) { match next { Some(next) => app.open_clip(&next), None => app.close_player() } }
            if files.contains(&app.clips.playing) { app.clips.playing.clear(); app.clips.over = None; if let Some(player) = &mut app.clips.player { player.close() } }
            app.clips.deleting = true;
            app.ask("clips.delete", json!({"files": files}), |app, v| {
                app.clips.deleting = false;
                match v { Ok(v) => if let Some(left) = v.as_u64().filter(|left| *left > 0) { app.bad(&if left == 1 { "1 clip could not be deleted".to_owned() } else { format!("{left} clips could not be deleted") }) }, Err(e) => app.bad(&e) }
                app.load_clips()
            })
        })
    }

    // The player

    fn play_clip(&mut self, file: &str, large: bool) {
        // Checks stay silent.
        let quiet = self.window.away.is_some();
        let view = &mut self.clips;
        if view.player.is_none() { view.player = Player::new(&self.ctx, quiet) }
        let Some(player) = &mut view.player else { return };
        if view.playing != file { view.playing = file.into(); player.open(Path::new(file), 0.0, !large) }
        player.again(!large);
        player.sound(view.volume, if large { view.muted } else { !view.loud });
        if large { player.rate(SPEEDS[view.speed].0); player.play(true) }
    }
    /// Shows a clip large. One that already plays goes on where it is.
    pub fn open_clip(&mut self, file: &str) {
        let first = !self.layers.contains(&Layer::Player) || self.set.leaving.contains(&Layer::Player) || self.covered(Layer::Player);
        self.clips.speed = USUAL;
        self.clips.held = None;
        self.clips.open = file.into();
        self.play_clip(file, true);
        motion::stop(Id::new("player pop"));
        if first { self.open_layer(Layer::Player) } else { motion::start(Id::new("next clip")) }
        if self.clips.all.is_none() { self.load_clips() }
    }
    /// From the card that says that a clip was saved. A locked app shows nothing of itself.
    pub fn watch_clip(&mut self, file: &str) {
        if self.locked || self.loading.is_some() || self.leaving || self.exiting || self.layers.contains(&Layer::Popup) || self.layers.contains(&Layer::Editor) { return self.tell("clips.open", json!({"file": file})) }
        self.window.show();
        self.leave_pill();
        if !self.open { return self.tell("clips.open", json!({"file": file})) }
        self.open_clip(file)
    }
    pub fn close_player(&mut self) {
        self.leave_cinema();
        if let Some(player) = &self.clips.player { player.play(false) }
        self.close_layer(Layer::Player)
    }
    pub fn close_clips(&mut self) { if let Some(player) = &self.clips.player { player.play(false) } self.close_layer(Layer::Clips) }

    /// Once for every picture of the window, before it is drawn.
    pub fn tend_clips(&mut self, frame: &mut eframe::Frame) {
        let shown = |layer: Layer| self.layers.contains(&layer);
        let (gallery, large) = (shown(Layer::Clips), shown(Layer::Player));
        self.tend_names();
        // What nobody can see doesn't play.
        if motion::asleep() || self.finishing || self.covered(if large { Layer::Player } else { Layer::Clips }) { self.rest_clips() }
        let view = &mut self.clips;
        if !large { view.high = 0 }
        if !large && !view.open.is_empty() { view.open.clear(); view.playing.clear(); view.over = None; if let Some(player) = &mut view.player { player.close() } }
        if !gallery && !large {
            // Out of sight nothing of it stays.
            if view.player.take().is_some() && let Some(screen) = &mut view.screen { screen.clear(frame) }
            if view.all.is_some() { view.all = None; view.picked.clear(); view.playing.clear(); view.over = None; view.loud = false; self.pics.retain(|url, _| !url.starts_with("clip:")) }
            return
        }
        if let Some(player) = &view.player {
            player.take(&mut view.screen, frame);
            player.shown(view.high, motion::asleep());
        }
        if self.window.cinema.is_some() { self.window.tend_cinema() }
    }
    /// A window nobody can see plays nothing. A clip that only played under the mouse is let go.
    pub fn rest_clips(&mut self) {
        let view = &mut self.clips;
        let Some(player) = &mut view.player else { return };
        if !view.open.is_empty() { if player.plays() { player.play(false) } } else if !view.playing.is_empty() { player.close(); view.playing.clear(); view.over = None }
    }

    /// The clip before or after the large one, in the order of the gallery.
    fn beside(&self, step: i32) -> Option<String> { self.around()[(step > 0) as usize].take() }
    fn around(&self) -> [Option<String>; 2] {
        let Some(all) = self.clips.all.clone() else { return [None, None] };
        let found = self.found_clips();
        let Some(now) = found.iter().position(|i| all[*i].file == self.clips.open) else { return [None, None] };
        [now.checked_sub(1), now.checked_add(1)].map(|near| near.and_then(|near| found.get(near)).map(|i| all[*i].file.clone()))
    }
    fn turn_clip(&mut self, step: i32) { if let Some(file) = self.beside(step) { sound::play("slide", if step > 0 { 1.1 } else { 0.9 }); self.open_clip(&file) } }
    fn toggle_play(&mut self) {
        let Some(player) = &self.clips.player else { return };
        player.play(!player.plays());
        motion::start(Id::new("player pop"));
    }
    fn skip(&mut self, seconds: f64) { if let Some(player) = &self.clips.player { let now = player.now(); player.seek((now.time + seconds).clamp(0.0, now.long.max(0.0))); self.clips.moved.0 = motion::now() } }
    fn set_volume(&mut self, volume: f32, muted: bool) {
        let view = &mut self.clips;
        (view.volume, view.muted) = (volume.clamp(0.0, 1.0), muted);
        if let Some(player) = &view.player { player.sound(view.volume, muted) }
        self.remember()
    }
    fn toggle_cinema(&mut self) {
        if self.window.cinema.is_some() { return self.leave_cinema() }
        self.window.enter_cinema();
        motion::start(Id::new("cinema"));
        self.clips.moved.0 = motion::now()
    }
    pub fn leave_cinema(&mut self) { if self.window.cinema.is_some() { let top = self.on("Interface", "AlwaysOnTop"); self.window.leave_cinema(top); motion::start(Id::new("cinema")) } }

    /// The keys while a clip is shown large. Returns whether one of them was pressed.
    pub fn player_keys(&mut self) -> bool {
        let ctx = self.ctx.clone();
        let hit = |key: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        if hit(Key::Escape) { if self.window.cinema.is_some() { self.leave_cinema() } else { self.close_player() } return true }
        if hit(Key::Space) || hit(Key::K) { self.toggle_play(); return true }
        if hit(Key::ArrowRight) { self.skip(5.0); return true }
        if hit(Key::ArrowLeft) { self.skip(-5.0); return true }
        if hit(Key::ArrowUp) { self.set_volume(self.clips.volume + 0.05, false); self.clips.moved.0 = motion::now(); return true }
        if hit(Key::ArrowDown) { self.set_volume(self.clips.volume - 0.05, false); self.clips.moved.0 = motion::now(); return true }
        if hit(Key::M) { self.set_volume(self.clips.volume, !self.clips.muted); self.clips.moved.0 = motion::now(); return true }
        if hit(Key::F) { self.toggle_cinema(); return true }
        if hit(Key::Delete) { let file = self.clips.open.clone(); self.delete_clips(vec![file]); return true }
        if hit(Key::E) { self.open_editor(); return true }
        if hit(Key::F2) { let file = self.clips.open.clone(); self.type_name(&file, false, true, None); return true }
        false
    }
    pub fn gallery_keys(&mut self) -> bool {
        let ctx = self.ctx.clone();
        let typing = typing().is_some();
        if !typing && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::A)) { self.pick_all_clips(); return true }
        if !typing && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Delete)) { self.ask_delete_clips(); return true }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F2)) {
            let one = if self.clips.picked.len() == 1 { self.clips.picked.iter().next().cloned() } else { self.clips.over.as_ref().map(|over| over.0.clone()) };
            if let Some(file) = one { if self.clips.over.as_ref().is_some_and(|over| over.0 == file) { self.type_name(&file, false, false, None) } else { self.rename_clip(&file) } }
            return true
        }
        if !self.clips.picked.is_empty() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) { self.clips.picked.clear(); return true }
        false
    }

    pub fn player_rect(&self) -> Rect {
        if self.window.cinema.is_some() { return self.shell }
        let most = self.shell.size() * 0.95;
        let wide = most.x.min((most.y - HEAD - FOOT) * 16.0 / 9.0);
        Rect::from_center_size(self.shell.center(), vec2(wide, wide * 9.0 / 16.0 + HEAD + FOOT))
    }
    pub fn draw_player(&mut self, ui: &mut Ui, r: Rect) {
        let c = pal();
        let full = self.window.cinema.is_some();
        let file = self.clips.open.clone();
        let all = self.clips.all.clone();
        let known = all.as_ref().and_then(|all| all.iter().find(|clip| clip.file == file));
        let now = self.clips.player.as_ref().map_or(Now { failed: true, ..Default::default() }, Player::now);
        let plays = self.clips.player.as_ref().is_some_and(Player::plays);
        let p = ui.painter().clone();

        // In full screen everything but the video leaves when the mouse rests.
        let mouse = self.ctx.input(|i| i.pointer.latest_pos()).unwrap_or_default();
        if mouse.distance(self.clips.moved.1) > 1.5 { self.clips.moved = (motion::now(), mouse) }
        let (head, foot) = (Rect::from_min_size(r.min, vec2(r.width(), HEAD)), Rect::from_min_max(pos2(r.left(), r.bottom() - FOOT), r.max));
        let rested = motion::now() - self.clips.moved.0;
        let busy = !full || !plays || now.failed || rested < 2.2 || self.menu_open() || self.clips.held.is_some() || self.types_name() || self.top() != Some(Layer::Player);
        if full && busy && plays { self.ctx.request_repaint_after_secs((2.25 - rested).max(0.05) as f32) }
        let around = if full { motion::glide(Id::new("player around"), busy as u8 as f32, 0.25) } else { 1.0 };
        if full && around <= 0.0 { self.ctx.set_cursor_icon(CursorIcon::None) }

        let light = if full { r } else { Rect::from_min_max(pos2(r.left(), head.bottom()), pos2(r.right(), foot.top())) };
        if full { p.rect_filled(r, 0.0, Color32::BLACK); } else { p.rect_filled(r, 16.0, rgb(0x19101c)); p.rect_filled(light, 0.0, Color32::BLACK); }
        self.clips.high = (light.height() * self.ctx.pixels_per_point()).round() as u32;

        // The video. Until its first picture is there, the one from the gallery is shown.
        let resp = ui.interact(light, Id::new("video"), Sense::click());
        let moving = self.clips.player.as_ref().filter(|_| self.clips.playing == file).and_then(|player| player.picture(&self.clips.screen));
        let shown = moving.or_else(|| self.pic(&cover_of(&file)));
        let e = motion::settle(motion::part(Id::new("next clip"), 0.34)).min(motion::settle(motion::part(Id::new("cinema"), 0.3)));
        if let Some((texture, size)) = shown {
            let s = (light.width() / size.x).min(light.height() / size.y) * (0.95 + 0.05 * e);
            picture(&p.with_clip_rect(light.intersect(p.clip_rect())), Rect::from_center_size(light.center(), size * s), 0.0, texture, Color32::WHITE)
        }
        if now.failed {
            p.rect_filled(light, 0.0, rawa(0x000000a6));
            text_center(&p, Rect::from_center_size(light.center() - vec2(0.0, 24.0), vec2(light.width() - 40.0, 26.0)), "This clip can't be played here", outfit(17.0, 640), Color32::WHITE);
            let button = Btn::new("Open with Windows", "out").pink();
            let w = button.width(ui);
            if button.show(ui, Rect::from_center_size(light.center() + vec2(0.0, 22.0), vec2(w, 38.0)), Id::new("other player")) { self.tell("clips.open", json!({"file": file})) }
        } else {
            if moving.is_none() && motion::over(Id::new(("layer in", Layer::Player)), 0.5) { super::kit::busy(&p, light.center(), 34.0, c.pink) }
            if self.clips.spent { } else if resp.double_clicked() { self.toggle_play(); self.toggle_cinema() } else if resp.clicked() { sound::play("press", if plays { 0.9 } else { 1.1 }); self.toggle_play() }
            // A sign that swells and goes away after each click
            let t = motion::part(Id::new("player pop"), 0.5);
            if t < 1.0 {
                let grown = 0.7 + 0.45 * motion::out(t);
                let part = ((1.0 - t) / 0.55).min(1.0);
                p.circle_filled(light.center(), 36.0 * grown, fade(rawa(0x12091499), part));
                Mark::new(if plays { "play" } else { "pause" }, 30.0 * grown, fade(Color32::WHITE, part)).fill(true).draw(&p, light.center() + vec2(if plays { 2.0 } else { 0.0 }, 0.0))
            }
        }

        if around > 0.0 {
            faded(ui, around, |ui| {
                let p = ui.painter().clone();
                if full {
                    // Behind the texts and buttons, which are dark in a light theme
                    let shade = |alpha: u32| rawa(if is_day() { 0xf6f6f700 } else { 0 } | alpha);
                    gradient(&p, Rect::from_min_size(head.min, vec2(head.width(), HEAD * 1.7)), 0.0, 180.0, &[(0.0, shade(0xd0)), (0.45, shade(0xa0)), (1.0, NONE)]);
                    gradient(&p, Rect::from_min_max(pos2(foot.left(), foot.top() - FOOT * 0.8), foot.max), 0.0, 180.0, &[(0.0, NONE), (0.5, shade(0xa8)), (1.0, shade(0xe0))]);
                    // Clicks on these parts are not for the video.
                    ui.interact(head, Id::new("player head"), Sense::click());
                    ui.interact(foot, Id::new("player foot"), Sense::click());
                }
                let mut right = r.right() - 14.0;
                for (i, (icon, tip)) in [("x", "Close"), ("trash", "Delete"), ("folder", "Show in folder")].into_iter().enumerate() {
                    if Ic::new(icon, tip).color(rgb(0xd9c4d2)).show(ui, at(right - 32.0, head.center().y - 16.0, 32.0, 32.0), Id::new(("player", icon))) { match i { 0 => self.close_player(), 1 => self.delete_clips(vec![file.clone()]), _ => self.tell("clips.show", json!({"file": file.clone()})) } }
                    right -= 37.0;
                }
                if self.addons.clipping {
                    let button = Btn::new("Edit", "cut").small();
                    let w = button.width(ui);
                    right -= w + 6.0;
                    if button.show(ui, at(right, head.center().y - 16.0, w, 32.0), Id::new("edit clip")) { self.open_editor() }
                }
                let line = Rect::from_min_max(pos2(r.left() + 18.0, head.top()), pos2(right - 8.0, head.bottom()));
                let title = Rect::from_min_max(pos2(line.left(), line.center().y - 14.0), pos2(line.right() - 260.0, line.center().y + 14.0));
                if let Some(clip) = known {
                    let end = self.clip_title(ui, title, clip, true, outfit(16.0, 680), 1.0);
                    let end = self.clip_about(&p, Rect::from_min_max(pos2(end + 12.0, line.top() + 1.0), line.max), clip, 12.5, rgb(0xbfa9b9));
                    self.clip_tag(ui, end + 10.0, line, clip, head.contains(mouse))
                } else { text_in(&p, title, &own(&name_of(&file)), outfit(16.0, 680), c.text); }

                for ((icon, tip, step), near) in [("left", "Previous clip", -1), ("right", "Next clip", 1)].into_iter().zip(self.around()) {
                    if near.is_none() { continue }
                    let q = at(if step < 0 { light.left() + 12.0 } else { light.right() - 54.0 }, light.center().y - 21.0, 42.0, 42.0);
                    if Ic::new(icon, tip).dark().size(18.0).mute().show(ui, q, Id::new(("turn clip", step))) { self.turn_clip(step) }
                }
                self.player_bar(ui, foot, now, plays, full)
            })
        }
        if !full { border(&p, r, 16.0, 1.0, c.edge) }
    }

    /// The line to skip through the clip, with the buttons below it.
    fn player_bar(&mut self, ui: &mut Ui, r: Rect, now: Now, plays: bool, full: bool) {
        let line = Rect::from_min_max(pos2(r.left() + 16.0, r.top() + 4.0), pos2(r.right() - 16.0, r.top() + 22.0));
        self.seek_line(ui, line, now);
        let p = ui.painter().clone();
        let y = r.top() + 42.0;
        let mut x = r.left() + 12.0;
        let mut next = |wide: f32| { let q = at(x, y - 17.0, wide, 34.0); x += wide + 4.0; q };
        let color = rgb(0xf3e3ec);
        if Ic::new(if plays { "pause" } else { "play" }, if plays { "Pause" } else { "Play" }).fill(true).size(19.0).color(color).show(ui, next(36.0), Id::new("play clip")) { self.toggle_play() }
        for (icon, tip, step) in [("back", "Back 5 seconds", -5.0), ("ahead", "Forward 5 seconds", 5.0)] { if Ic::new(icon, tip).size(17.0).color(color).show(ui, next(32.0), Id::new(("skip", icon))) { self.skip(step) } }
        let (volume, muted) = (self.clips.volume, self.clips.muted);
        let silent = muted || volume <= 0.0;
        if Ic::new(if silent { "mute" } else { "sound" }, if silent { "Unmute" } else { "Mute" }).size(18.0).color(color).show(ui, next(34.0), Id::new("mute clip")) { self.set_volume(if volume <= 0.0 { 0.5 } else { volume }, !silent) }
        let mut level = if muted { 0.0 } else { volume };
        if slider(ui, next(96.0), Id::new("clip volume"), &mut level, 0.0, 1.0, 0.05).0 { self.set_volume(level, false) }
        let text = format!("{} / {}", clock(now.time), clock(now.long.round()));
        let q = next(140.0);
        text_in(&p, Rect::from_min_max(pos2(q.left() + 8.0, q.top()), q.max), &own(&text), outfit(13.5, 560), color);

        if Ic::new(if full { "unfull" } else { "full" }, if full { "Exit full screen" } else { "Full screen" }).size(18.0).color(color).show(ui, at(r.right() - 48.0, y - 17.0, 34.0, 34.0), Id::new("full clip")) { self.toggle_cinema() }
        let box_ = at(r.right() - 166.0, y - 16.0, 110.0, 32.0);
        tooltip(ui, box_, "Speed");
        self.dd(ui, box_, Id::new("clip speed"), "gauge", &own(SPEEDS[self.clips.speed].1), ROW, |app| Menu { search: Some(false), ..Menu::new(SPEEDS.iter().map(|speed| Opt::new(own(speed.1), "").value(speed.1)).collect(), SPEEDS[app.clips.speed].1, |app, o| {
            app.clips.speed = SPEEDS.iter().position(|speed| speed.1 == o.value).unwrap_or(USUAL);
            if let Some(player) = &app.clips.player { player.rate(SPEEDS[app.clips.speed].0) }
        }) });
    }
    fn seek_line(&mut self, ui: &mut Ui, r: Rect, now: Now) {
        let c = pal();
        let id = Id::new("clip line");
        let resp = ui.interact(r, id, Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
        let share = |x: f32| ((x - r.left()) / r.width()).clamp(0.0, 1.0);
        if now.long > 0.0 && let Some(player) = &self.clips.player {
            if resp.is_pointer_button_down_on() || resp.clicked() {
                // It waits while somebody looks for a place, and goes on from there.
                if self.clips.held.is_none() { self.clips.held = Some(player.plays() && !now.ended); player.play(false) }
                if let Some(q) = resp.interact_pointer_pos() { let time = share(q.x) as f64 * now.long; if (time - now.time).abs() > 0.004 { player.seek(time) } }
            }
            if !resp.is_pointer_button_down_on() && let Some(held) = self.clips.held.take() { player.play(held) }
        }
        let part = if now.long > 0.0 { (now.time / now.long).clamp(0.0, 1.0) as f32 } else { 0.0 };
        let wide = motion::spring(id.with("wide"), if resp.is_pointer_button_down_on() { 9.0 } else if resp.hovered() { 7.0 } else { 4.5 });
        let p = ui.painter();
        let line = Rect::from_center_size(r.center(), vec2(r.width(), wide.max(2.0)));
        let x = line.left() + line.width() * part;
        p.rect_filled(line, wide / 2.0, rgba(0xffffff3d));
        let over = ui.input(|i| i.pointer.latest_pos()).filter(|_| resp.hovered() && now.long > 0.0);
        if let Some(q) = over { p.rect_filled(Rect::from_min_max(line.min, pos2(line.left() + line.width() * share(q.x), line.bottom())), wide / 2.0, rgba(0xffffff3d)); }
        if part > 0.0 { gradient(p, Rect::from_min_max(line.min, pos2(x.max(line.left() + wide), line.bottom())), wide / 2.0, 90.0, &[(0.0, rgb(0xec4e8d)), (1.0, rgb(0xffb0cb))]) }
        let knob = motion::spring(id.with("knob"), if resp.is_pointer_button_down_on() { 8.5 } else if resp.hovered() { 7.5 } else { 5.0 }).max(0.0);
        p.circle_filled(pos2(x, r.center().y), knob, c.pink);
        p.circle_filled(pos2(x, r.center().y), (knob - 3.0).max(0.0), rgb(0xfff7fb));
        // Where the mouse would jump to
        if let Some(q) = over {
            let text = clock(share(q.x) as f64 * now.long);
            let w = width(p, &text, outfit(12.0, 670)) + 14.0;
            let tag = at((q.x - w / 2.0).clamp(r.left(), r.right() - w), r.top() - 24.0, w, 21.0);
            p.rect_filled(tag, 6.0, rgba(0x0b060ee6));
            text_center(p, tag, &own(&text), outfit(12.0, 670), Color32::WHITE)
        }
    }
}
const HEAD: f32 = 50.0;
const FOOT: f32 = 66.0;

#[cfg(test)]
mod tests {
    use super::*;
    /// The search, the filter and the tags work together, and nothing out of sight stays selected.
    #[test]
    fn finds_clips() {
        let all = json!([{"file": "a", "name": "Best win", "game": "Roblox", "program": "roblox", "tag": "Blox Fruits"}, {"file": "b", "name": "Blox Fruits 2027", "game": "Roblox", "program": "roblox", "tag": "Blox Fruits"},
            {"file": "c", "name": "Boss", "game": "Hollow Knight", "program": "x.exe", "tag": ""}, {"file": "d", "name": "Race", "game": "Roblox", "program": "roblox", "tag": "Jailbreak"}]);
        let (mut app, _) = crate::ui::app::check::app(move |_, op, _| Ok(if op == "clips.list" { all.clone() } else { Value::Null }));
        app.layers.push(Layer::Clips);
        app.load_clips();
        crate::ui::app::check::settle(&mut app);
        let found = |app: &App| { let all = app.clips.all.clone().unwrap(); app.found_clips().into_iter().map(|i| all[i].file.clone()).collect::<String>() };
        assert_eq!(found(&app), "abcd");
        for (find, only, files) in [("fruits", "", "ab"), ("knight", "", "c"), ("JAIL", "", "d"), ("nothing", "", ""), ("", "game:Roblox", "abd"), ("", "tag:Blox Fruits", "ab"), ("best", "tag:Blox Fruits", "a"), ("boss", "game:Roblox", ""), ("", "game:Hollow Knight", "c")] {
            app.clips.find = find.into();
            app.only_clips(only);
            assert_eq!(found(&app), files, "{find} {only}")
        }
        app.clips.find.clear();
        app.only_clips("");
        app.pick_all_clips();
        assert_eq!(app.clips.picked.len(), 4);
        app.only_clips("tag:Jailbreak");
        assert!(app.clips.picked.is_empty(), "what is out of sight is not selected");
        app.pick_all_clips();
        assert_eq!(app.clips.picked.len(), 1);
        app.clips.only = "tag:Gone".into();
        app.load_clips();
        crate::ui::app::check::settle(&mut app);
        assert!(app.clips.only.is_empty(), "a tag that is gone shows all again");
        let clips = app.clips.all.clone().unwrap();
        assert_eq!(counted(clips.iter().map(|clip| clip.tag.as_str())), [("Blox Fruits", 2), ("Jailbreak", 1)]);
    }
    /// A page that is already open further down comes to the front, and what lies under a page counts as out of sight.
    #[test]
    fn pages_come_to_the_front() {
        let (mut app, _) = crate::ui::app::check::app(|_, op, _| Ok(if op == "clips.list" { json!([]) } else { Value::Null }));
        app.addons.clipping = true;
        app.open_settings(None);
        app.open_clips();
        assert!(app.top() == Some(Layer::Clips) && !app.covered(Layer::Clips));
        app.open_layer(Layer::Search);
        assert!(!app.covered(Layer::Clips), "the search only covers a part");
        app.close_layer(Layer::Search);
        app.open_settings(Some("Clipping"));
        assert!(matches!(app.top(), Some(Layer::Sheet(_))) && app.covered(Layer::Clips) && app.layers.len() == 3, "{:?}", app.layers);
        app.open_clip("C:\\a.mp4");
        assert!(app.top() == Some(Layer::Player));
        app.open_settings(None);
        assert!(app.covered(Layer::Player));
        app.watch_clip("C:\\b.mp4");
        app.open = true;
        app.watch_clip("C:\\b.mp4");
        assert!(app.top() == Some(Layer::Player) && !app.covered(Layer::Player) && app.clips.open == "C:\\b.mp4");
    }
    /// While a clip gets another name or is deleted, nothing opens it again.
    #[test]
    fn lets_go_of_clips() {
        let (mut app, _) = crate::ui::app::check::app(|_, _, _| Ok(Value::Null));
        motion::pass_time(50.0);
        app.hover_clip(Some("C:\\a.mp4".into()));
        assert!(app.clips.over.is_some());
        app.clips.deleting = true;
        app.hover_clip(Some("C:\\a.mp4".into()));
        motion::pass_time(60.0);
        app.hover_clip(Some("C:\\a.mp4".into()));
        assert!(app.clips.over.is_none() && app.clips.player.is_none() && app.clips.playing.is_empty());
        app.clips.deleting = false;
        app.clips.naming = Some(Naming { file: "C:\\a.mp4".into(), name: "a".into(), tag: String::new(), text: "b".into(), tags: false, large: false, start: None, seen: true, sent: true });
        app.hover_clip(Some("C:\\a.mp4".into()));
        assert!(app.clips.over.is_none());
        app.clips.naming = None;
        app.hover_clip(Some("C:\\a.mp4".into()));
        assert!(app.clips.over.is_some());
    }
    /// A click on a name makes it a text box: Enter and a click elsewhere keep what was typed, Escape does not, and no key does anything else meanwhile.
    #[test]
    fn names_are_typed_in_place() {
        use crate::ui::app::check;
        let files = std::sync::Arc::new(std::sync::Mutex::new(vec![("C:\\a.mp4".to_owned(), "Blox Fruits".to_owned()), ("C:\\b.mp4".to_owned(), String::new())]));
        let (mut app, asked) = check::app(move |_, op, a| {
            let mut files = files.lock().unwrap();
            Ok(match op {
                "clips.list" => files.iter().map(|(file, tag)| json!({"file": file, "name": name_of(file), "game": "Roblox", "program": "", "tag": tag})).collect(),
                "clips.rename" if text(a, "name") == "taken" => return Err("This clip could not be renamed".into()),
                "clips.rename" => { let file = files.iter_mut().find(|file| file.0 == text(a, "file")).unwrap(); *file = (format!("C:\\{}.mp4", text(a, "name")), text(a, "tag")); json!({"file": file.0}) }
                _ => Value::Null
            })
        });
        let ctx = app.ctx.clone();
        crate::ui::paint::install(&ctx);
        let time = std::cell::Cell::new(0.0);
        let pass = |app: &mut App, events: Vec<egui::Event>| {
            for events in [events, vec![], vec![]] {
                time.set(time.get() + 0.05);
                let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1144.0, 804.0))), time: Some(time.get()), events, ..Default::default() };
                let mut shown = ctx.run_ui(input, |_| {
                    motion::begin(&ctx, false, false, 0.0);
                    crate::ui::kit::begin(&ctx);
                    app.shell = ctx.content_rect();
                    app.tend_names();
                    app.keys();
                    app.draw_layers();
                    motion::end(&ctx)
                });
                shown.textures_delta.clear()
            }
        };
        let click = |app: &mut App, at: egui::Pos2| for (wait, pressed) in [(1.0, None), (0.0, Some(true)), (0.0, Some(false))] {
            time.set(time.get() + wait);
            pass(app, vec![pressed.map_or(egui::Event::PointerMoved(at), |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() })])
        };
        let key = |app: &mut App, key: Key| pass(app, vec![egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }]);
        let add = |app: &mut App, text: &str| pass(app, vec![egui::Event::Text(text.into())]);
        let write = |app: &mut App, text: &str| { pass(app, vec![egui::Event::Key { key: Key::A, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::COMMAND }]); add(app, text) };
        let place = |app: &App, what: Id| app.ctx.read_response(what).map(|resp| pos2(resp.rect.left() + 8.0, resp.rect.center().y)).expect("it is shown");
        let named = |app: &App| app.clips.all.as_ref().unwrap().iter().map(|clip| format!("{}/{}", clip.name, clip.tag)).collect::<Vec<_>>().join(", ");
        let title = |file: &str, large: bool| Id::new(("clip title", &file.to_owned(), large));
        let count = || asked.lock().unwrap().iter().filter(|x| x.0 == "clips.rename").count();

        app.open_clips();
        check::settle(&mut app);
        for _ in 0..30 { pass(&mut app, vec![]) }

        let at = place(&app, title("C:\\a.mp4", false));
        click(&mut app, at);
        assert!(app.types_name() && app.clips.open.is_empty(), "a click on the name does not open the clip");
        write(&mut app, "Best win");
        key(&mut app, Key::Enter);
        assert!(!app.types_name());
        check::settle(&mut app);
        assert_eq!(named(&app), "Best win/Blox Fruits, b/", "Enter keeps it, and the tag stays");

        pass(&mut app, vec![]);
        let at = place(&app, title("C:\\b.mp4", false));
        click(&mut app, at);
        write(&mut app, "no");
        key(&mut app, Key::Escape);
        assert!(!app.types_name() && app.top() == Some(Layer::Clips) && count() == 1, "Escape only ends the typing");
        let at = place(&app, title("C:\\b.mp4", false));
        click(&mut app, at);
        write(&mut app, " ");
        key(&mut app, Key::Enter);
        assert!(!app.types_name() && count() == 1, "an empty name leaves the old one");

        let at = place(&app, title("C:\\b.mp4", false));
        click(&mut app, at);
        write(&mut app, "Second");
        // On the picture of the same clip, where a click opens it otherwise
        click(&mut app, at - vec2(0.0, 80.0));
        assert!(!app.types_name() && app.clips.open.is_empty(), "the click that ends it does nothing else");
        check::settle(&mut app);
        assert_eq!(named(&app), "Best win/Blox Fruits, Second/");

        // In the player, without a real one
        app.clips.open = "C:\\Second.mp4".into();
        app.open_layer(Layer::Player);
        for _ in 0..30 { pass(&mut app, vec![]) }
        let at = place(&app, title("C:\\Second.mp4", true));
        click(&mut app, at);
        write(&mut app, "m f k");
        key(&mut app, Key::M);
        assert!(app.types_name() && !app.clips.muted, "the keys of the player rest");
        key(&mut app, Key::Enter);
        check::settle(&mut app);
        assert_eq!((named(&app).as_str(), app.clips.open.as_str()), ("Best win/Blox Fruits, m f k/", "C:\\m f k.mp4"));
        for _ in 0..10 { pass(&mut app, vec![]) }
        let at = place(&app, Id::new(("clip tag", &app.clips.open)));
        click(&mut app, at);
        write(&mut app, "Jailbreak");
        key(&mut app, Key::Enter);
        check::settle(&mut app);
        assert_eq!(named(&app), "Best win/Blox Fruits, m f k/Jailbreak", "the tag too");

        let at = place(&app, title("C:\\m f k.mp4", true));
        click(&mut app, at);
        write(&mut app, "taken");
        key(&mut app, Key::Enter);
        check::settle(&mut app);
        assert!(app.clips.naming.is_none() && named(&app).ends_with("m f k/Jailbreak"), "one that did not work shows the old name again");

        // The cursor goes where the click was: in front of the first letter, or behind the last one from the pencil on.
        for (right, name) in [(false, "-m f k"), (true, "-m f k!")] {
            let rect = app.ctx.read_response(title(&app.clips.open, true)).unwrap().rect;
            click(&mut app, if right { rect.right_center() - vec2(6.0, 0.0) } else { rect.left_center() + vec2(2.0, 0.0) });
            add(&mut app, if right { "!" } else { "-" });
            key(&mut app, Key::Enter);
            check::settle(&mut app);
            assert!(named(&app).contains(&format!("{name}/")), "{}", named(&app));
            for _ in 0..10 { pass(&mut app, vec![]) }
        }

        // Scrolled away, or the window closed: it counts.
        let file = app.clips.open.clone();
        app.type_name(&file, false, true, None);
        pass(&mut app, vec![]);
        app.clips.naming.as_mut().unwrap().text = "Last".into();
        app.layers.clear();
        pass(&mut app, vec![]);
        check::settle(&mut app);
        assert!(app.clips.naming.is_none() && asked.lock().unwrap().iter().any(|x| x.0 == "clips.rename" && text(&x.1, "name") == "Last"));
    }
    #[test]
    fn writes_times_and_sizes() {
        assert_eq!([0.0, 7.9, 65.0, 300.0, 3723.0, f64::NAN, -2.0].map(clock), ["0:00", "0:07", "1:05", "5:00", "1:02:03", "0:00", "0:00"]);
        assert_eq!([0, 13_002_342, 275_356_057, 1_503_238_553].map(weight), ["0.0 MB", "12.4 MB", "262.6 MB", "1.40 GB"]);
        assert_eq!(cover_of(r"C:\Clips\Blox Fruits 2027-01-01 14-32-05.mp4"), "clip:Blox Fruits 2027-01-01 14-32-05.mp4");
    }
}
