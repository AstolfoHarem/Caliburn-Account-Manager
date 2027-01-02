//! Popups, small forms and notifications. Only the popup on top can be used; Escape closes it.
use super::{kit::layer as layer_, app::{Act, App, Rep, flag as is, text as get}, kit::*, menu::{BIG, Menu, Opt}, motion, paint::*, sound};
use egui::{Color32, Id, Order, Rect, Sense, Ui, Vec2, pos2, vec2};
use serde_json::{Value, json};
use std::{cell::RefCell, collections::{HashMap, HashSet}, rc::Rc};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Sheet { Settings, Servers, Control, Avatars, Friends, Items, Proxies }
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Layer { Library, Sheet(Sheet), Finder, Popup, Viewer, /// The gallery with the saved clips
    Clips, /// One clip, large
    Player, /// The same one while it is edited
    Editor, /// Ctrl K
    Search, /// The app closes as soon as its clips are saved
    Closing }

type LeavingKey = (&'static str, Layer);
fn out_id(layer: Layer) -> Id { let key: LeavingKey = ("layer out", layer); Id::new(key) }
fn in_id(layer: Layer) -> Id { Id::new(("layer in", layer)) }

thread_local! {
    /// The text boxes and scrolling places of the open form and of the finder, with the layer they are in.
    static ONCE: RefCell<HashSet<(Id, Id)>> = RefCell::default();
}
/// Every form has text boxes of its own, and the drawing library would keep what was typed into them forever, also a password.
/// What is noted here is forgotten together with its form.
pub fn once(ui: &Ui, id: Id) {
    let here = ui.layer_id().id;
    if [Layer::Popup, Layer::Finder, Layer::Editor].iter().any(|layer| here == Id::new(("layer", *layer))) { ONCE.with_borrow_mut(|all| { all.insert((here, id)); }) }
}
fn forget(ctx: &egui::Context, layer: Layer) {
    let here = Id::new(("layer", layer));
    ctx.data_mut(|data| ONCE.with_borrow_mut(|all| all.retain(|(layer, id)| {
        if *layer != here { return true }
        data.remove::<egui::text_edit::TextEditState>(*id);
        data.remove::<egui::scroll_area::State>(*id);
        false
    })))
}

impl App {
    pub fn open_layer(&mut self, layer: Layer) {
        self.close_menu(true);
        if self.set.leaving.remove(&layer) { self.layers.retain(|l| *l != layer) }
        if let Layer::Sheet(_) = layer { for old in self.layers.clone() { if matches!(old, Layer::Sheet(_)) && old != layer { self.layers.retain(|l| *l != old); self.set.leaving.remove(&old); match old { Layer::Sheet(Sheet::Proxies) => self.leave_proxies(), Layer::Sheet(Sheet::Servers) => self.leave_servers(), _ => {} } } } }
        // One that lies under another comes to the front.
        if self.layers.contains(&layer) { if !self.covered(layer) { return } self.layers.retain(|l| *l != layer) }
        self.layers.push(layer);
        motion::start(in_id(layer));
        self.ctx.memory_mut(|m| if let Some(id) = m.focused() { m.surrender_focus(id) });
        self.ctx.move_to_top(egui::LayerId::new(Order::Middle, Id::new(("layer", layer))));
        let pitch = if matches!(layer, Layer::Popup | Layer::Search | Layer::Closing) { 1.2 } else { 1.0 };
        sound::play("open", pitch);
        sound::play_in("pop", pitch, 0.15);
    }
    pub fn close_layer(&mut self, layer: Layer) {
        if !self.layers.contains(&layer) || !self.set.leaving.insert(layer) { return }
        if layer == Layer::Sheet(Sheet::Servers) { self.leave_servers() }
        self.close_menu(true);
        motion::start(out_id(layer));
        sound::play("close", if layer == Layer::Popup { 1.15 } else { 1.0 });
        self.ctx.memory_mut(|m| if let Some(id) = m.focused() { m.surrender_focus(id) });
    }
    /// Whether another page lies over this one. A question or the search only covers a part of it.
    pub fn covered(&self, layer: Layer) -> bool { self.layers.iter().skip_while(|l| **l != layer).skip(1).any(|l| !matches!(l, Layer::Popup | Layer::Search) && !self.set.leaving.contains(l)) }
    /// The popup on top that is not closing.
    pub fn top(&self) -> Option<Layer> { self.layers.iter().rev().find(|l| !self.set.leaving.contains(l)).copied() }
    pub fn close_sheet(&mut self) { if let Some(l) = self.layers.iter().find(|l| matches!(l, Layer::Sheet(_)) && !self.set.leaving.contains(l)).copied() { self.close_layer(l) } }
    /// What Escape or a click next to a popup does.
    pub fn close_top(&mut self) {
        match self.top() {
            Some(Layer::Popup) => if self.dialog.as_ref().is_none_or(|d| d.closable) { self.close_dialog() },
            Some(Layer::Finder) => self.close_finder(),
            Some(Layer::Sheet(Sheet::Servers)) => self.close_servers(),
            Some(Layer::Sheet(Sheet::Proxies)) => self.close_proxies(),
            Some(Layer::Closing) => {}
            Some(Layer::Player) => self.close_player(),
            Some(Layer::Editor) => self.close_editor(),
            Some(Layer::Clips) => self.close_clips(),
            Some(l) => self.close_layer(l),
            None => {}
        }
    }

    pub fn draw_layers(&mut self) {
        let ctx = self.ctx.clone();
        let shell = self.shell;
        for layer in self.layers.clone() {
            let leaving = self.set.leaving.contains(&layer);
            if leaving && !motion::running(out_id(layer), 0.17) {
                self.layers.retain(|l| *l != layer);
                self.set.leaving.remove(&layer);
                if layer == Layer::Popup { self.dialog = None }
                if layer == Layer::Sheet(Sheet::Proxies) { self.leave_proxies() }
                forget(&ctx, layer);
                continue
            }
            // Nothing can be seen through the player.
            if self.layers.iter().skip_while(|l| **l != layer).skip(1).any(|above| self.covers(*above)) { continue }
            let id = Id::new(("layer", layer));
            layer_(id, Order::Middle, shell).show(&ctx, |ui| {
                ui.set_clip_rect(shell);
                let back = ui.allocate_rect(shell, Sense::click());
                let (fade_, scale, down, alpha) = if leaving { let t = motion::part(out_id(layer), 0.17); let e = t * t; (1.0 - t, 1.0 - 0.08 * e, 10.0 * e, 1.0 - e) } else {
                    let t = motion::part(in_id(layer), 0.55); let s = motion::settle(t);
                    (motion::part(in_id(layer), 0.16), 0.86 + 0.14 * s, 14.0 * (1.0 - s), (t / 0.3).min(1.0))
                };
                ui.set_opacity(fade_);
                let radius = if self.window.before.is_some() { 0.0 } else { 24.0 };
                ui.painter().rect_filled(shell, radius, match layer { Layer::Player | Layer::Editor => rgb(0x0b070d), Layer::Viewer => rgba(0x09050be8), _ if is_day() => rawa(0x18181b73), Layer::Popup | Layer::Closing => rgba(0x0d0811b8), _ => rgba(0x0c0711ab) });
                ui.set_opacity(fade_ * alpha);
                let (w, h) = (shell.width(), shell.height());
                let section = match layer {
                    Layer::Popup => self.dialog_rect(),
                    Layer::Finder => Rect::from_center_size(shell.center(), vec2((w * 0.95).min(1120.0), (h * 0.95).min(900.0))),
                    Layer::Viewer => self.viewer_rect(ui),
                    Layer::Player => self.player_rect(),
                    Layer::Editor => self.editor_rect(),
                    Layer::Search => self.find_rect(),
                    Layer::Closing => Rect::from_center_size(shell.center(), vec2(self.closing_width(ui), 84.0)),
                    _ => Rect::from_center_size(shell.center(), vec2((w * 0.95).min(1230.0), (h * 0.95).min(950.0))),
                };
                moved(ui, section.center(), scale, vec2(0.0, down), |ui| {
                    ui.interact(section, id.with("section"), Sense::click());
                    match layer {
                        Layer::Popup => self.draw_dialog(ui, section),
                        Layer::Library => self.draw_library(ui, section),
                        Layer::Finder => self.draw_finder(ui, section),
                        Layer::Viewer => self.draw_viewer(ui, section),
                        Layer::Clips => self.draw_clips(ui, section),
                        Layer::Player => self.draw_player(ui, section),
                        Layer::Editor => self.draw_editor(ui, section),
                        Layer::Search => self.draw_find(ui, section),
                        Layer::Closing => self.draw_closing(ui, section),
                        Layer::Sheet(Sheet::Settings) => self.draw_settings(ui, section),
                        Layer::Sheet(Sheet::Servers) => self.draw_servers(ui, section),
                        Layer::Sheet(Sheet::Control) => self.draw_control(ui, section),
                        Layer::Sheet(Sheet::Avatars) => self.draw_avatars(ui, section),
                        Layer::Sheet(Sheet::Friends) => self.draw_friends(ui, section),
                        Layer::Sheet(Sheet::Items) => self.draw_items(ui, section),
                        Layer::Sheet(Sheet::Proxies) => self.draw_proxies(ui, section),
                    }
                });
                // The second click of a double click on the button that opened it is not meant for it.
                if back.clicked() && !back.double_clicked() && self.top() == Some(layer) { self.close_top() }
            });
        }
        if let Some(top) = self.top() { ctx.memory_mut(|m| m.set_modal_layer(egui::LayerId::new(Order::Middle, Id::new(("layer", top))))) }
    }

    /// Whether the player lies over everything else, without a part that still moves.
    pub fn player_covers(&self) -> bool { self.covers(Layer::Player) || self.covers(Layer::Editor) }
    fn covers(&self, layer: Layer) -> bool { matches!(layer, Layer::Player | Layer::Editor) && self.layers.contains(&layer) && !self.set.leaving.contains(&layer) && motion::over(in_id(layer), 0.17) }

    fn closing_width(&self, ui: &Ui) -> f32 { (width(ui.painter(), self.waits, outfit(18.0, 680)) + 156.0).clamp(276.0, self.shell.width() * 0.95) }
    /// A small card while the last clips are saved
    fn draw_closing(&mut self, ui: &mut Ui, r: Rect) {
        let c = pal();
        let p = ui.painter().clone();
        shadow(&p, r, 42.0, 14.0, 44.0, rgba(0x00000090));
        p.rect_filled(r, 42.0, c.light);
        dots(&p, r.shrink(2.0), 40.0, 6.0, 115.0, &[(0.62, NONE), (1.0, rgba(0xff75a57a))]);
        border(&p, r, 42.0, 2.0, c.pink);
        let face = at(r.left() + 11.0, r.center().y - 31.0, 62.0, 62.0);
        p.circle_filled(face.center(), 31.0, c.pink);
        if let Some((t, size)) = art("Face") { cover(&p, face, 31.0, t, size, Color32::WHITE) }
        let e = motion::out(motion::part(Id::new("closing text"), 0.3));
        text_in(&p, Rect::from_min_max(pos2(face.right() + 15.0 + 8.0 * (1.0 - e), r.top()), pos2(r.right() - 58.0, r.bottom())), self.waits, outfit(18.0, 680), fade(c.ink, e));
        let end = pos2(r.right() - 36.0, r.center().y);
        if self.waits == "The clip was not saved" { Mark::new("alert", 24.0, sign(0xff91ad)).draw(&p, end) } else { busy(&p, end, 24.0, c.pink) }
    }

    /// The frame of a big popup: its background, the header with the picture, and the title. Returns the room below.
    pub fn sheet_frame(&mut self, ui: &mut Ui, r: Rect, title_: &str, by: impl FnOnce(&mut App, &mut Ui, Rect) -> f32) -> Rect {
        let c = pal();
        let p = ui.painter().clone();
        shadow(&p, r, 23.0, 12.0, 60.0, rgba(0x08030bca));
        // The picture shows through at the bottom.
        p.rect_filled(r, 23.0, Color32::from_rgb(c.lib_a.r(), c.lib_a.g(), c.lib_a.b()));
        self.art_back(&p, r, 23.0, 1.0);
        gradient(&p, r, 23.0, 170.0, &[(0.0, c.lib_a), (0.2, c.lib_a), (1.0, c.lib_b)]);
        let band = Rect::from_min_size(r.min, vec2(r.width(), (self.ctx.content_rect().height() * 0.13).clamp(88.0, 116.0)));
        // Only the upper corners are round.
        let top = p.with_clip_rect(band.intersect(p.clip_rect()));
        let tall = Rect::from_min_size(band.min, vec2(band.width(), band.height() + 40.0));
        gradient(&top, tall, 23.0, 98.0, &[(0.0, c.light), (0.5, c.light), (1.0, c.lib_band_end)]);
        self.banner(&top, Rect::from_min_max(band.min - vec2(0.0, 4.0), band.max + vec2(4.0, 9.0)), tall, 1.06, 78.0, 0.5, [0.32, 0.58], [140.0, 75.0], 23.0);
        stripe(&top, band);
        let size = (self.ctx.content_rect().height() * 0.042).clamp(25.0, 36.0);
        let room = band.width() * 0.55;
        let size = size * (room / width(&p, title_, exo(size, 900)).max(1.0)).clamp(0.6, 1.0);
        let g = title(&p, title_, exo(size, 900), -1.4, room, 1);
        // Settings has no small text, so its title stands in the middle.
        let y = band.top() + (band.height() - 7.0 - size * 1.3 - if title_ == "Settings" { 0.0 } else { 36.0 }) / 2.0 + 1.0;
        let at_ = pos2(band.left() + 25.0, y);
        let slant = Slant { pivot: at_ + g.size() / 2.0, skew: -8.0, turn: 0.0 };
        slant.text(&top, at_, &g, c.ink, &[(1.0, 2.0, if c.plain { NONE } else { c.title_drop })]);
        if !c.plain { Mark::new("spark", 24.0, rgb(0xff5493)).fill(true).draw(&top, pos2(at_.x + g.size().x + 24.0, at_.y + g.size().y / 2.0)) }
        // The small text under the title
        let line_ = at(band.left() + 25.0, y + g.size().y + 5.0, band.width() * 0.48, 28.0);
        let back = p.add(egui::Shape::Noop);
        let w = by(self, ui, line_.shrink2(vec2(13.0, 0.0)));
        if w > 0.0 {
            let pill = Rect::from_min_size(line_.min, vec2(w + 26.0, 28.0));
            p.set(back, egui::epaint::RectShape::filled(pill, 14.0, if c.plain { c.btn_b } else { rgba(0x21111feb) }));
            if c.plain { border(&p, pill, 14.0, 1.0, c.edge) }
        }
        border(&p, r, 23.0, 1.0, rgba(0xffb8d476));
        if Ic::new("x", "Close").round().mute().show(ui, at(band.right() - 50.0, band.top() + 15.0, 34.0, 34.0), Id::new(("close", title_))) { self.close_top() }
        Rect::from_min_max(pos2(r.left(), band.bottom()), r.max)
    }

    /// The faint picture behind lists.
    pub fn art_back(&mut self, p: &egui::Painter, r: Rect, radius: f32, strength: f32) {
        let c = pal();
        for (t, size, part, _) in arts(if c.night > 0.5 { "Background-Dark" } else { "Background-Light" }) { cover(p, r, radius, t, size, Color32::from_white_alpha((strength * part * 255.0) as u8)) }
    }
    /// The picture in a header, faded at both sides. `right` = its distance from the right side, `y` = 0 top, 1 bottom.
    #[allow(clippy::too_many_arguments)]
    pub fn banner(&mut self, p: &egui::Painter, box_: Rect, fill: Rect, height: f32, right: f32, y: f32, left_fade: [f32; 2], right_fade: [f32; 2], radius: f32) { banner(p, box_, fill, height, right, y, left_fade, right_fade, radius) }
}
#[allow(clippy::too_many_arguments)]
pub fn banner(p: &egui::Painter, box_: Rect, fill: Rect, height: f32, right: f32, y: f32, left_fade: [f32; 2], right_fade: [f32; 2], radius: f32) {
    let c = pal();
    for (name, alpha) in [("Banner-Light", 1.0 - c.night), ("Banner-Dark", c.night)] {
        if alpha <= 0.0 { continue }
        for (t, size, part, _) in arts(name) {
            let h = box_.height() * height;
            let w = h * size.x / size.y;
            let place = at(box_.right() - right - w, box_.top() + (box_.height() - h) * y, w, h);
            let wide = box_.width();
            let white = Color32::from_white_alpha((alpha * part * 255.0) as u8);
            // In a wide window the picture begins further right. Its edge, which can have a frame, is not shown.
            let start = left_fade[0].max((place.left() + w * 0.01 - fill.left()) / fill.width());
            let full = left_fade[1].max(start + 0.12);
            picture_mask(p, fill, radius, t, place, 90.0, &[(start, NONE), (full, white), (1.0 - right_fade[0] / wide, white), (1.0 - right_fade[1] / wide, NONE)]);
        }
    }
}

/// The pink line at the bottom of a header.
pub fn stripe(p: &egui::Painter, band: Rect) {
    let c = pal();
    if c.plain { p.hline(band.x_range(), band.bottom() - 0.5, (1.0, c.edge)); return }
    let r = Rect::from_min_max(pos2(band.left(), band.bottom() - 7.0), band.max);
    p.hline(r.x_range(), r.top() - 0.5, (1.0, steady(0xffb9ce)));
    gradient(p, r, 0.0, 105.0, &[(0.0, steady(0xf55291)), (0.35, steady(0xffb7cf)), (0.555, Color32::WHITE), (0.76, steady(0xff8ab4)), (1.0, steady(0xe2427c))]);
    p.rect_filled(Rect::from_min_max(pos2(r.left(), r.bottom() - 2.0), r.max), 0.0, steady(0x522039));
}

// Forms

/// Places things below each other.
pub struct Col<'a> { pub ui: &'a mut Ui, pub x: f32, pub y: f32, pub w: f32, pub gap: f32, /// The next row of a panel gets a line above it.
    pub line: bool }
impl Col<'_> {
    pub fn next(&mut self, height: f32) -> Rect { let r = at(self.x, self.y, self.w, height); self.y += height + self.gap; r }
    pub fn text(&mut self, text: &str, size: f32, weight: u16, color: Color32) { let h = text_block(self.ui.painter(), pos2(self.x, self.y), self.w, text, outfit(size, weight), color); self.y += h + self.gap }
    /// A scrolling place that is filled from top to bottom.
    pub fn scroll(ui: &mut Ui, r: Rect, id: Id, pad: Vec2, gap: f32, draw: impl FnOnce(&mut Col)) -> egui::scroll_area::State {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt(id));
        child.set_clip_rect(r.intersect(ui.clip_rect()));
        let shown = egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, false]).max_height(r.height()).show(&mut child, |ui| {
            let start = ui.next_widget_position();
            let mut col = Col { x: start.x + pad.x, y: start.y + pad.y, w: r.width() - pad.x * 2.0, gap, line: false, ui };
            draw(&mut col);
            let bottom = col.y - col.gap + pad.y;
            ui.allocate_rect(Rect::from_min_max(start, pos2(start.x + r.width(), bottom.max(start.y))), Sense::hover());
        });
        once(ui, shown.id);
        shown.state
    }
}

#[derive(Default)]
pub struct Form { pub values: HashMap<String, String>, pub serial: u64, pub changed: bool, pub enter: bool, pub typing: bool, pub height: f32 }
impl Form {
    pub fn get(&self, name: &str) -> &str { self.values.get(name).map_or("", |v| v) }
    pub fn yes(&self, name: &str) -> bool { self.get(name) == "true" }
    pub fn set(&mut self, name: &str, value: impl Into<String>) { self.values.insert(name.to_owned(), value.into()); self.changed = true }
    pub fn id(&self, name: &str) -> Id { Id::new(("form", self.serial, name)) }
}
type Part = Box<dyn FnMut(&mut App, &mut Col, &mut Form)>;
type Submit = Rc<dyn Fn(&mut App, &Form) -> bool>;
struct Extra { text: String, icon: &'static str, look: u8, run: Rep }

pub struct Dialog {
    title: String, tag: String, width: f32, parts: Vec<Part>, pub form: Form, required: Vec<(String, String)>, first: Option<String>, submit: Option<(String, Submit)>, danger: bool, extras: Vec<Extra>, cancel: String, pub closable: bool, on_close: Option<Act>,
    live: Option<Rc<dyn Fn(&mut App, &Form)>>, error: String, pub busy: bool, height: f32, fresh: bool,
}
impl Dialog {
    pub fn new(title: impl Into<String>, tag: impl Into<String>) -> Dialog {
        Dialog { title: title.into(), tag: tag.into(), width: 454.0, parts: vec![], form: Form::default(), required: vec![], first: None, submit: None, danger: false, extras: vec![], cancel: "Done".into(), closable: true, on_close: None, live: None, error: String::new(), busy: false, height: 0.0, fresh: true }
    }
    pub fn wide(self) -> Dialog { Dialog { width: 640.0, ..self } }
    pub fn cancel(self, text: &str) -> Dialog { Dialog { cancel: text.into(), ..self } }
    pub fn danger(self) -> Dialog { Dialog { danger: true, ..self } }
    pub fn fixed(self) -> Dialog { Dialog { closable: false, ..self } }
    /// `work` returns true to close the form right away.
    pub fn submit(mut self, text: impl Into<String>, work: impl Fn(&mut App, &Form) -> bool + 'static) -> Dialog { if self.cancel == "Done" { self.cancel = "Cancel".into() } self.submit = Some((text.into(), Rc::new(work))); self }
    /// Runs when it is closed without its main button.
    pub fn on_close(self, work: impl FnOnce(&mut App) + 'static) -> Dialog { Dialog { on_close: Some(Box::new(work)), ..self } }
    /// Runs after every change.
    pub fn live(self, work: impl Fn(&mut App, &Form) + 'static) -> Dialog { Dialog { live: Some(Rc::new(work)), ..self } }
    fn extra_(mut self, text: &str, icon: &'static str, look: u8, run: impl Fn(&mut App) + 'static) -> Dialog { self.extras.push(Extra { text: text.into(), icon, look, run: Rc::new(run) }); self }
    pub fn extra(self, text: &str, icon: &'static str, run: impl Fn(&mut App) + 'static) -> Dialog { self.extra_(text, icon, 0, run) }
    pub fn extra_pink(self, text: &str, icon: &'static str, run: impl Fn(&mut App) + 'static) -> Dialog { self.extra_(text, icon, 1, run) }
    pub fn extra_danger(self, text: &str, icon: &'static str, run: impl Fn(&mut App) + 'static) -> Dialog { self.extra_(text, icon, 2, run) }
    pub fn extra_icon(self, tip: &str, icon: &'static str, danger: bool, run: impl Fn(&mut App) + 'static) -> Dialog { self.extra_(tip, icon, if danger { 4 } else { 3 }, run) }

    pub fn clear_error(&mut self) { self.error.clear() }
    pub fn part(mut self, draw: impl FnMut(&mut App, &mut Col, &mut Form) + 'static) -> Dialog { self.parts.push(Box::new(draw)); self }
    pub fn value(mut self, name: &str, value: impl Into<String>) -> Dialog { self.form.values.insert(name.into(), value.into()); self }
    pub fn text(self, text: impl Into<String>) -> Dialog { let text = text.into(); self.part(move |_, col, _| { let c = pal(); col.text(&text, 14.0, 430, c.dim) }) }
    pub fn small(self, text: impl Into<String>) -> Dialog { let text = text.into(); self.part(move |_, col, _| { let c = pal(); col.text(&text, 12.0, 430, c.dim) }) }
    pub fn warn(self, text: impl Into<String>) -> Dialog { let text = text.into(); self.part(move |_, col, _| warn_box(col, "alert", &text)) }
    /// Names in small round boxes
    pub fn names(self, names: Vec<String>) -> Dialog {
        self.part(move |_, col, _| names_in(col, &names))
    }
    pub fn field(mut self, f: Field) -> Dialog {
        self.form.values.insert(f.name.into(), f.value.clone());
        if f.required { self.required.push((f.name.into(), f.label.to_lowercase())) }
        self.first.get_or_insert(f.name.into());
        self.part(move |_, col, form| f.draw(col, form))
    }
    pub fn check(mut self, name: &'static str, text: &'static str, on: bool) -> Dialog {
        self.form.values.insert(name.into(), on.to_string());
        self.part(move |_, col, form| { let r = col.next(26.0); let mut on = form.yes(name); if scope(col.ui, r.min, r.height(), form.id(name), &mut on, text, 13.5).0 { form.set(name, on.to_string()) } })
    }
    /// A dropdown. With `custom` own entries can be typed.
    pub fn choice(mut self, label: &'static str, name: &'static str, options: Vec<Opt>, value: impl Into<String>, custom: bool, hint: &'static str) -> Dialog {
        self.form.values.insert(name.into(), value.into());
        self.part(move |app, col, form| {
            col_label(col, label);
            let r = col.next(40.0);
            app.form_menu(col.ui, r, form, name, &options, custom, hint)
        })
    }
}
pub fn names_in(col: &mut Col, names: &[String]) {
    let (mut x, mut y) = (col.x, col.y);
    for name in names {
        let w = badge_width(col.ui.painter(), name).min(col.w);
        if x + w > col.x + col.w && x > col.x { x = col.x; y += 26.0 }
        badge(col.ui.painter(), pos2(x, y), name, "", col.w);
        x += w + 6.0;
    }
    col.y = y + 20.0 + col.gap
}
pub fn col_label(col: &mut Col, label: &str) { let c = pal(); let r = at(col.x, col.y, col.w, 18.0); label_text(col.ui.painter(), r, label, 13.0); col.y += 24.0; _ = c }
/// The text above or next to a control, with its own background when the theme has one.
pub fn label_text(p: &egui::Painter, r: Rect, text: &str, size: f32) {
    let c = pal();
    let font = outfit(size, 575);
    let shift = if c.label_box { let w = width(p, text, font.clone()).min(r.width()); p.rect_filled(Rect::from_min_size(r.min - vec2(0.0, 1.0), vec2(w + 14.0, r.height() + 2.0)), 7.0, c.label_back); 7.0 } else { 0.0 };
    text_in(p, Rect::from_min_max(r.min + vec2(shift, 0.0), r.max), text, font, c.label);
}
pub fn warn_box(col: &mut Col, icon: &'static str, text: &str) {
    let c = pal();
    let h = block_height(col.ui.painter(), col.w - 52.0, text, outfit(13.0, 500));
    let r = col.next(h + 20.0);
    let p = col.ui.painter();
    p.rect_filled(r, 11.0, signa(0xa7772e24));
    border(p, r, 11.0, 1.0, signa(0xffcf8759));
    mark(p, pos2(r.left() + 21.0, r.center().y), icon, 18.0, c.warn);
    text_block(p, pos2(r.left() + 40.0, r.top() + 10.0), r.width() - 52.0, text, outfit(13.0, 500), sign(0xffe2b4));
}

#[derive(Clone)]
pub struct Field { label: String, name: &'static str, value: String, hint: String, required: bool, password: bool, max: usize, big: bool, area: f32, code: bool }
impl Field {
    pub fn new(label: impl Into<String>, name: &'static str, value: impl Into<String>) -> Field { Field { label: label.into(), name, value: value.into(), hint: String::new(), required: true, password: false, max: 110, big: false, area: 0.0, code: false } }
    pub fn hint(self, hint: impl Into<String>) -> Field { Field { hint: hint.into(), ..self } }
    pub fn free(self) -> Field { Field { required: false, ..self } }
    pub fn need(self) -> Field { Field { required: true, ..self } }
    pub fn password(self) -> Field { Field { password: true, max: 200, ..self } }
    pub fn max(self, max: usize) -> Field { Field { max, ..self } }
    /// Big letters, for codes
    pub fn big(self) -> Field { Field { big: true, ..self } }
    /// Several lines
    pub fn area(self) -> Field { Field { area: 89.0, required: false, max: 5000, ..self } }
    pub fn tall(self) -> Field { Field { area: 180.0, ..self } }
    pub fn code(self) -> Field { Field { code: true, ..self } }
    fn draw(&self, col: &mut Col, form: &mut Form) {
        col_label(col, &self.label);
        let r = col.next(if self.area > 0.0 { self.area } else if self.big { 58.0 } else { 37.0 });
        let id = form.id(self.name);
        let mut value = form.get(self.name).to_owned();
        let mut t = Text::new(&self.hint).password(self.password).max(self.max);
        if self.big { t = t.center().font(exo(30.0, 800)) } else if self.code { t = t.font(code(12.5)) }
        if self.area > 0.0 { t = t.area() }
        let typed = t.show(col.ui, r, id, &mut value);
        if self.big && !self.password { value = value.to_uppercase() }
        if typed.resp.has_focus() && self.area > 0.0 { form.typing = true }
        if typed.enter { form.enter = true }
        if typed.changed { form.set(self.name, value) }
    }
}

impl App {
    /// Opens a small form.
    pub fn modal(&mut self, mut d: Dialog) {
        if let Some(mut old) = self.dialog.take() && let Some(done) = old.on_close.take() && self.top() == Some(Layer::Popup) { done(self) }
        self.toast_count += 1;
        d.form.serial = self.toast_count;
        let replaced = self.top() == Some(Layer::Popup);
        forget(&self.ctx, Layer::Popup);
        self.dialog = Some(d);
        self.open_layer(Layer::Popup);
        if replaced { motion::start(in_id(Layer::Popup)); sound::play("open", 1.2); sound::play_in("pop", 1.2, 0.15) }
    }
    pub fn close_dialog(&mut self) {
        let done = self.dialog.as_mut().and_then(|d| d.on_close.take());
        self.close_layer(Layer::Popup);
        if let Some(done) = done { done(self) }
    }
    /// Closes the form after its work is done.
    pub fn finish_dialog(&mut self, serial: u64) { if self.dialog.as_ref().is_some_and(|d| d.form.serial == serial) { if let Some(d) = &mut self.dialog { d.on_close = None; d.busy = false } self.close_layer(Layer::Popup) } }
    pub fn dialog_busy(&mut self, busy: bool) { if let Some(d) = &mut self.dialog { d.busy = busy; if busy { d.error.clear() } } }
    pub fn form_error(&mut self, text: impl Into<String>) -> bool {
        let text = text.into();
        match &mut self.dialog { Some(d) => { d.busy = false; d.error = text; if !d.error.is_empty() { motion::start(Id::new("shake")); sound::play("bad", 1.0) } } None => self.bad(&text) }
        false
    }
    /// The main work of a form: asks for something, shows a problem in the form, and closes it when all went well.
    pub fn form_call(&mut self, op: &str, args: Value, done: impl FnOnce(&mut App, Value) + 'static) -> bool { self.form_ask(op, args, |app, v| if let Some(v) = v { done(app, v) }) }
    /// The same, but it also hears when that did not work.
    pub fn form_ask(&mut self, op: &str, args: Value, done: impl FnOnce(&mut App, Option<Value>) + 'static) -> bool {
        let serial = self.dialog.as_mut().map_or(0, |d| { d.busy = true; d.error.clear(); d.form.serial });
        self.ask(op, args, move |app, result| {
            let open = app.dialog.as_ref().is_some_and(|d| d.form.serial == serial);
            match result { Ok(v) => { app.finish_dialog(serial); return done(app, Some(v)) } Err(e) if open => { app.form_error(e); } Err(e) => app.bad(&e) }
            done(app, None)
        });
        false
    }
    fn submit_dialog(&mut self) {
        let Some(d) = &self.dialog else { return };
        let Some((_, work)) = d.submit.clone() else { return };
        if d.busy || self.set.leaving.contains(&Layer::Popup) { return }
        if let Some((name, label)) = d.required.iter().find(|(name, _)| d.form.get(name).trim().is_empty()).cloned() {
            let id = d.form.id(&name);
            self.ctx.memory_mut(|m| m.request_focus(id));
            self.form_error(format!("Enter {label}"));
            return
        }
        let d = self.dialog.as_mut().expect("open");
        d.error.clear();
        let serial = d.form.serial;
        let form = std::mem::take(&mut d.form);
        let form = Rc::new(form);
        // The work may open the next form, so this one is only looked at.
        if let Some(d) = &mut self.dialog { d.form = Form { values: form.values.clone(), serial, height: form.height, ..Default::default() } }
        if work(self, &form) { self.finish_dialog(serial) }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn form_menu(&mut self, ui: &mut Ui, r: Rect, form: &Form, name: &'static str, options: &[Opt], custom: bool, hint: &str) {
        let value = form.get(name).to_owned();
        let label = options.iter().find(|o| o.value == value).map(|o| o.label.clone()).unwrap_or(value.clone());
        let icon = options.first().map_or("", |o| o.icon);
        let options = options.to_vec();
        self.dd(ui, r, form.id(name), icon, if label.is_empty() { hint } else { &label }, BIG, move |app| {
            let value = app.dialog.as_ref().map_or(value.clone(), |d| d.form.get(name).to_owned());
            let text = options.iter().find(|o| custom && o.value == value).map(|o| o.label.clone());
            Menu { custom, text, search: if custom { Some(true) } else { None }, ..Menu::new(options.clone(), value, move |app, o| if let Some(d) = &mut app.dialog { d.form.set(name, o.value.clone()) }) }
        });
    }

    fn band_height(&self) -> f32 { if self.shell.height() <= 696.0 { 78.0 } else { 96.0 } }
    fn dialog_rect(&self) -> Rect {
        let Some(d) = &self.dialog else { return Rect::from_center_size(self.shell.center(), vec2(454.0, 200.0)) };
        let h = (self.band_height() + d.height + 61.0).min(self.shell.height() - 24.0);
        Rect::from_center_size(self.shell.center(), vec2(d.width.min(self.shell.width() - 24.0), h))
    }
    fn draw_dialog(&mut self, ui: &mut Ui, r: Rect) {
        let Some(mut d) = self.dialog.take() else { return };
        let serial = d.form.serial;
        // The first time only finds out how tall it is.
        if d.fresh { ui.set_opacity(0.0); self.ctx.request_repaint() }
        let shake = motion::keys(&[(0.0, 0.0), (0.2, -9.0), (0.4, 7.0), (0.6, -5.0), (0.8, 3.0), (1.0, 0.0)], motion::part(Id::new("shake"), 0.42));
        let mut close = false;
        let mut submit = false;
        moved(ui, r.center(), 1.0, vec2(shake, 0.0), |ui| {
            let c = pal();
            let p = ui.painter().clone();
            shadow(&p, r, 20.0, 18.0, 60.0, rgba(0x00000090));
            gradient(&p, r, 20.0, 125.0, &[(0.0, c.pop_a), (0.7, c.pop_b), (1.0, c.pop_b)]);
            let band = Rect::from_min_size(r.min, vec2(r.width(), self.band_height()));
            let top = p.with_clip_rect(band.intersect(p.clip_rect()));
            let tall = Rect::from_min_size(band.min, vec2(band.width(), band.height() + 40.0));
            gradient(&top, tall, 20.0, 105.0, &[(0.0, c.light), (0.51, c.light), (1.0, c.band_end)]);
            for (name, alpha) in [("Banner-Light", 1.0 - c.night), ("Banner-Dark", c.night)] {
                for (t, size, part, _) in arts(name).into_iter().filter(|_| alpha > 0.0) {
                    let w = band.width().min(560.0) + 4.0;
                    let h = w * size.y / size.x;
                    let white = Color32::from_white_alpha((alpha * part * 255.0) as u8);
                    let left = 1.0 - w / band.width();
                    picture_mask(&top, tall, 20.0, t, at(band.right() - w + 4.0, band.center().y - h / 2.0 + 2.0, w, h), 90.0, &[(left, NONE), (left + 0.35, white), (1.0, white)]);
                }
            }
            stripe(&top, band);
            // A long title gets smaller before it takes a second line.
            let room = band.width() * 0.59;
            let size = 25.0 * (room / (width(&p, &d.title, exo(25.0, 900)) - 0.7 * d.title.chars().count() as f32).max(1.0)).clamp(0.72, 1.0);
            let g = title(&p, &d.title, exo(size, 900), -0.9, room, 2);
            let tag = if d.tag.is_empty() { 0.0 } else { 20.0 };
            let y = band.top() + (band.height() - 6.0 - g.size().y - tag) / 2.0;
            if tag > 0.0 {
                Mark::new("spark", 15.0, c.tag).draw(&top, pos2(band.left() + 23.5, y + 7.5));
                let g = title(&p, &tr(&d.tag).to_uppercase(), outfit(10.0, 735), 1.7, band.width() * 0.57 - 20.0, 1);
                Slant { pivot: band.min, skew: 0.0, turn: 0.0 }.text(&top, pos2(band.left() + 36.0, y + 1.0), &g, c.tag, &[]);
            }
            let q = pos2(band.left() + 18.0, y + tag);
            Slant { pivot: q + g.size() / 2.0, skew: -8.0, turn: 0.0 }.text(&top, q, &g, c.ink, &[]);
            if d.closable && Ic::new("x", "Close").dark().mute().show(ui, at(band.right() - 42.0, band.top() + 10.0, 32.0, 32.0), Id::new("dialog close")) { close = true }

            let tools = Rect::from_min_max(pos2(r.left(), r.bottom() - 60.0), r.max);
            let inner = Rect::from_min_max(pos2(r.left(), band.bottom()), pos2(r.right(), tools.top()));
            d.form.changed = false;
            d.form.enter = false;
            d.form.typing = false;
            let mut used = 0.0;
            Col::scroll(ui, inner, Id::new(("dialog", serial)), vec2(17.0, 17.0), 13.0, |col| {
                let from = col.y;
                let parts = std::mem::take(&mut d.parts);
                d.parts = parts.into_iter().map(|mut part| { part(self, col, &mut d.form); part }).collect();
                if !d.error.is_empty() { col.text(&d.error, 14.0, 500, sign(0xff91ad)) }
                used = col.y - col.gap - from + 34.0;
            });
            if (used - d.height).abs() > 0.5 { d.height = used; self.ctx.request_repaint() }

            let low = p.with_clip_rect(tools.intersect(p.clip_rect()));
            low.rect_filled(Rect::from_min_max(pos2(tools.left(), tools.top() - 30.0), tools.max), 20.0, if c.own > 0.5 { fade(Color32::BLACK, 0.2) } else { rgb(0x140c17) });
            p.hline(tools.x_range(), tools.top(), (1.0, c.edge));
            border(&p, r, 20.0, 1.0, rgba(0xffb7d25e));
            let mut x = tools.left() + 15.0;
            for (i, e) in d.extras.iter().enumerate() {
                let id = Id::new(("extra", serial, i));
                let clicked = if e.look >= 3 { let mut b = Ic::new(e.icon, e.text.as_str()); if e.look == 4 { b = b.color(sign(0xff91ad)) } let hit = b.show(ui, at(x, tools.top() + 15.0, 30.0, 30.0), id); x += 36.0; hit } else {
                    let b = Btn::new(e.text.as_str(), e.icon);
                    let b = match e.look { 1 => b.pink(), 2 => b.danger(), _ => b };
                    let w = b.width(ui);
                    let hit = b.show(ui, at(x, tools.top() + 12.0, w, 36.0), id);
                    x += w + 9.0;
                    hit
                };
                if clicked { let run = e.run.clone(); self.later(0.0, move |app| run(app)) }
            }
            let mut right = tools.right() - 15.0;
            if let Some((text, _)) = &d.submit {
                let b = Btn::new(text.as_str(), if d.danger { "trash" } else { "check" }).busy(d.busy);
                let b = if !d.danger { b.pink() } else if c.plain { b.danger() } else { b.white() };
                let w = b.width(ui);
                if b.show(ui, at(right - w, tools.top() + 12.0, w, 36.0), Id::new(("submit", serial))) { submit = true }
                right -= w + 9.0;
            }
            if d.closable && !d.cancel.is_empty() {
                let b = Btn::new(d.cancel.as_str(), "").mute();
                let w = b.width(ui);
                if b.show(ui, at(right - w, tools.top() + 12.0, w, 36.0), Id::new(("cancel", serial))) { close = true }
                right -= w + 9.0;
            }
            // In some languages the buttons need more room.
            if !d.extras.is_empty() && x > right + 0.5 && d.width < self.shell.width() - 24.0 { d.width += x - right; self.ctx.request_repaint() }
        });
        if d.fresh { d.fresh = false; motion::start(in_id(Layer::Popup)); if let Some(first) = &d.first { let id = d.form.id(first); self.ctx.memory_mut(|m| m.request_focus(id)) } }
        let nothing = self.ctx.memory(|m| m.focused().is_none());
        if d.form.enter || nothing && !d.form.typing && self.top() == Some(Layer::Popup) && !self.menu_open() && self.ctx.input(|i| i.key_pressed(egui::Key::Enter)) { submit = true }
        let live = if d.form.changed { d.live.clone() } else { None };
        self.dialog = Some(d);
        if let Some(live) = live && let Some(d) = &self.dialog { let form = Form { values: d.form.values.clone(), ..Default::default() }; live(self, &form) }
        if close { self.close_dialog() } else if submit { self.submit_dialog() }
    }

    /// Yes or no.
    pub fn confirm(&mut self, d: Dialog, yes: &str, work: impl FnOnce(&mut App) + 'static) {
        let danger = d.danger;
        let work = std::cell::RefCell::new(Some(work));
        self.modal(d.submit(yes, move |app, _| { if danger { sound::play("delete", 1.0) } if let Some(work) = work.borrow_mut().take() { app.later(0.0, work) } true }))
    }

    /// A question from the rest of the program. One at a time.
    pub fn question(&mut self, data: Value) {
        let key = data["key"].clone();
        if get(&data, "name") != "ask" { return self.tell("answer", json!({"key": key, "value": null})) }
        if self.layers.contains(&Layer::Popup) { return self.later(0.25, move |app| app.question(data)) }
        let q = &data["data"];
        let no = get(q, "no");
        let closed = if no.is_empty() { "yes" } else { "no" };
        let answer = |key: Value, value: &'static str| move |app: &mut App| app.tell("answer", json!({"key": key.clone(), "value": value}));
        let mut d = Dialog::new(get(q, "title"), "Caliburn").text(get(q, "text")).on_close(answer(key.clone(), closed));
        if is(q, "danger") { d = d.danger() }
        if is(q, "remember") { d = d.check("remember", "Don't ask again", false) }
        d = d.submit(get(q, "yes"), move |app, form| { answer(key.clone(), if form.yes("remember") { "yes!" } else { "yes" })(app); true });
        d.cancel = no;
        self.modal(d);
        sound::play_in("info", 1.0, 0.12)
    }
}

// Notifications

pub struct Toast { kind: &'static str, title: String, text: String, time: f32, left: f32, key: u64, pub id: &'static str, pub share: Option<f32>, button: Option<(String, &'static str, bool, Rep)>, pub leaving: bool }
impl Toast {
    pub fn new(kind: &'static str, text: impl Into<String>) -> Toast { let text = text.into(); let time = (3.0 + text.chars().count() as f32 * 0.035).min(9.0); Toast { kind, title: String::new(), text, time, left: time, key: 0, id: "", share: None, button: None, leaving: false } }
    pub fn title(self, title: impl Into<String>) -> Toast { Toast { title: title.into(), ..self } }
    /// Only one with this name is shown.
    pub fn id(self, id: &'static str) -> Toast { Toast { id, ..self } }
    /// Stays until it is closed.
    pub fn stay(self) -> Toast { Toast { time: 0.0, left: 0.0, ..self } }
    pub fn time(self, time: f32) -> Toast { Toast { time, left: time, ..self } }
    pub fn share(self, share: f32) -> Toast { Toast { share: Some(share), ..self } }
    pub fn button(self, text: &str, icon: &'static str, pink: bool, run: impl Fn(&mut App) + 'static) -> Toast { Toast { button: Some((text.into(), icon, pink, Rc::new(run))), ..self } }
}

/// What a notification is written on.
pub fn notice_back(p: &egui::Painter, r: Rect) {
    shadow(p, r, 17.0, 10.0, 26.0, rgba(0x00000088));
    gradient(p, r, 17.0, 108.0, &[(0.0, rgb(0x623048)), (0.3, rgb(0x251622)), (1.0, rgb(0x150c18))]);
}

impl App {
    pub fn ok(&mut self, text: impl Into<String>) { self.toast(Toast::new("ok", text)) }
    pub fn bad(&mut self, text: &str) { if !text.is_empty() { self.toast(Toast::new("bad", text)) } }
    pub fn toast(&mut self, mut t: Toast) {
        if !t.id.is_empty() { self.toasts.retain(|x| x.id != t.id) }
        self.toast_count += 1;
        t.key = self.toast_count;
        motion::start(Id::new(("toast", t.key)));
        sound::play_in(t.kind, 1.0, 0.12);
        self.toasts.push(t);
        while self.toasts.iter().filter(|t| !t.leaving).count() > 4 { self.toasts.remove(0); }
        self.ctx.request_repaint();
    }
    pub fn toast_leave(&mut self, id: &str) { if let Some(t) = self.toasts.iter_mut().find(|t| t.id == id && !t.leaving) { t.leaving = true; motion::start(Id::new(("toast out", t.key))) } }

    pub fn draw_toasts(&mut self, screen: Rect) {
        self.toasts.retain(|t| !t.leaving || motion::running(Id::new(("toast out", t.key)), 0.22));
        if self.toasts.is_empty() || !self.open { return }
        let ctx = self.ctx.clone();
        let step = ctx.input(|i| i.stable_dt.min(0.1));
        let mut bottom = self.shell.bottom() - 16.0;
        let mut toasts = std::mem::take(&mut self.toasts);
        let mut run = None;
        for t in toasts.iter_mut().rev() {
            let p = ctx.layer_painter(egui::LayerId::new(Order::Tooltip, Id::new("measure")));
            let room = 307.0;
            let (head, words) = (tr(&t.title), tr(&t.text));
            read_letters(&head);
            read_letters(&words);
            let title = (!t.title.is_empty()).then(|| p.layout(head.to_string(), outfit(14.0, 670), rgb(0xfff8fb), room));
            let body = (!t.text.is_empty()).then(|| p.layout(words.to_string(), outfit(13.5, 430), rgb(0xf1e2ec), room));
            let inner = title.as_ref().map_or(0.0, |g| g.size().y) + body.as_ref().map_or(0.0, |g| g.size().y) + if t.share.is_some() { 14.0 } else { 0.0 } + if t.button.is_some() { 38.0 } else { 0.0 };
            let wide = title.as_ref().map_or(0.0, |g| g.size().x).max(body.as_ref().map_or(0.0, |g| g.size().x)).max(if t.share.is_some() { 220.0 } else { 0.0 });
            let size = vec2(wide + 83.0, (inner + 18.0).max(62.0));
            let id = Id::new(("toast", t.key));
            let y = motion::soft(id.with("y"), bottom - size.y);
            bottom -= size.y + 9.0;
            let r = Rect::from_min_size(pos2(self.shell.right() - 16.0 - size.x, y), size);
            let (shift, scale, alpha) = if t.leaving { let q = motion::part(Id::new(("toast out", t.key)), 0.22); (1.15 * q * q, 1.0, 1.0 - q) } else { let b = motion::bounce(motion::part(id, 0.6)); (1.2 * (1.0 - b), 0.8 + 0.2 * b, 1.0) };
            layer_(id, Order::Tooltip, r).interactable(!t.leaving).show(&ctx, |ui| {
                ui.set_clip_rect(if self.window.before.is_some() { screen } else { self.shell.expand(4.0) });
                ui.set_opacity(alpha);
                let resp = ui.allocate_rect(r, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                moved(ui, r.center(), scale, vec2(shift * r.width(), 0.0), |ui| {
                    let c = pal();
                    let p = ui.painter().clone();
                    notice_back(&p, r);
                    let color = match t.kind { "ok" => c.good, "warn" => c.warn, "bad" => c.bad, _ => c.pink };
                    if t.time > 0.0 { let low = p.with_clip_rect(Rect::from_min_max(pos2(r.left(), r.bottom() - 3.0), pos2(r.left() + r.width() * t.left / t.time, r.bottom())).intersect(p.clip_rect())); low.rect_filled(r, 17.0, c.pink); }
                    border(&p, r, 17.0, 1.0, if t.kind == "bad" { signa(0xff958fa8) } else { rgba(0xff9bbc99) });
                    let bob = motion::drift(ui.ctx(), 1.8, 0.0, 0.04);
                    if let Some((tex, _)) = art("Chibi") { turned(&p, pos2(r.left() + 31.0, r.center().y - 5.0 * bob), Vec2::splat(44.0), tex, WHOLE, (3.0 * bob).to_radians(), Color32::WHITE) }
                    let mark_at = pos2(r.left() + 48.0, r.bottom() - 18.0);
                    p.circle_filled(mark_at, 10.0, color);
                    Mark::new(match t.kind { "ok" => "check", "warn" => "alert", "bad" => "x", _ => "spark" }, 12.0, rgb(0x201018)).thick(3.0).draw(&p, mark_at);
                    let (x, mut y) = (r.left() + 65.0, r.center().y - inner / 2.0);
                    for g in [title, body].into_iter().flatten() { let h = g.size().y; p.galley(pos2(x, y), g, Color32::WHITE); y += h }
                    if let Some(share) = t.share { meter(&p, at(x, y + 7.0, 220.0, 6.0), motion::soft(id.with("share"), share)); y += 14.0 }
                    if let Some((text, icon, pink, rep)) = &t.button {
                        let b = Btn::new(text.as_str(), icon).small();
                        let b = if *pink { b.pink() } else { b };
                        let w = b.width(ui);
                        if b.show(ui, at(x, y + 7.0, w, 30.0), id.with("button")) { run = Some(rep.clone()) }
                    }
                });
                if resp.clicked() && run.is_none() && t.button.is_none() | true && !t.leaving && resp.interact_pointer_pos().is_some() { t.leaving = true; motion::start(Id::new(("toast out", t.key))) }
                if t.time > 0.0 && !t.leaving && !resp.hovered() {
                    t.left -= step;
                    if t.left <= 0.0 { t.left = 0.0; t.leaving = true; motion::start(Id::new(("toast out", t.key))) }
                    // The line at the bottom gets shorter in small steps.
                    ctx.request_repaint_after_secs(0.05);
                }
            });
        }
        toasts.append(&mut self.toasts);
        self.toasts = toasts;
        if let Some(run) = run { run(self) }
    }
}
