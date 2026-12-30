//! Themes in the window: the list, swapping, and making a new one.
use super::{app::{App, Msg, flag, list, text}, kit::*, layers::{Dialog, Field, Toast}, menu::{Menu, Opt, ROW}, motion, paint::{self, *}, settings::row, sound, tones};
use crate::core::packs;
use egui::{Id, Rect, pos2};
use serde_json::{Value, json};
use std::sync::Arc;

/// A picture of a theme in the right shape, whether it is the one from inside the program, and where it comes from.
pub type Loaded = Option<(egui::ColorImage, bool, String)>;
pub type Pictures = Vec<(&'static str, Loaded)>;
const ICON: &str = "Icon";

/// Loads one picture. The star of the app takes the color of the theme.
pub fn load(pack: &Value, art: &str) -> Loaded {
    let (mut picture, inside) = std::panic::catch_unwind(|| packs::picture(&text(pack, "name"), art)).ok()??;
    if art == "Spark" && inside {
        // At the start only its name is known.
        let pack = if pack["light"].is_null() { &packs::view(&text(pack, "name")) } else { pack };
        if pack["light"]["Plain"] == true || pack["dark"]["Plain"] == true { for pixel in picture.pixels_mut() { pixel.0 = [255, 255, 255, pixel.0[3]] } } else { tones::paint_over(&mut picture, Pal::theme(pack, false).1) }
    }
    Some((paint::pixels(&picture), inside, if inside { art.to_owned() } else { packs::source(&text(pack, "name"), art) }))
}
/// The picture in the taskbar.
pub fn icon(pack: &str) -> egui::IconData {
    let picture = packs::picture(pack, ICON).or_else(|| packs::picture(packs::FIRST, ICON)).map(|picture| picture.0).unwrap_or_default();
    egui::IconData { width: picture.width(), height: picture.height(), rgba: picture.into_raw() }
}

impl App {
    pub fn art_in(&mut self, name: &'static str, picture: Loaded) {
        let art = picture.map(|(picture, inside, source)| {
            let side = &self.pack[if name.ends_with("Dark") { "dark" } else { "light" }];
            // The picture of Astolfo was drawn for this place.
            let place = [("BackgroundZoom", 165.0), ("BackgroundX", 57.0), ("BackgroundY", 100.0)].map(|(key, own)| side[key].as_f64().map(|x| x as f32).or(inside.then_some(own)));
            let same = paint::look(|l| l.art.values().flatten().find(|art| art.source == source).map(|art| art.texture.clone()));
            Art { texture: same.unwrap_or_else(|| paint::upload(&self.ctx, name, picture)), place, inside, source }
        });
        paint::look(|l| l.art.insert(name, art));
    }
    /// Loads the pictures of a theme. It is shown when all of them are there.
    pub fn use_pack(&mut self, pack: Value) {
        let stamp = text(&pack, "stamp");
        if stamp == self.pack_stamp { return }
        self.pack_stamp = stamp;
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            packs::remember();
            // The loading screen is over.
            let pictures: Pictures = std::thread::scope(|all| {
                let work: Vec<_> = packs::ART.iter().map(|(art, _)| *art).filter(|art| *art != ICON && !art.starts_with("Loading")).chain(packs::DARK).map(|art| { let pack = &pack; (art, all.spawn(move || load(pack, art))) }).collect();
                work.into_iter().map(|(art, work)| (art, work.join().unwrap_or_default())).collect()
            });
            let icon = icon(&text(&pack, "name"));
            packs::forget();
            tx.send(Msg::Pack(pack, pictures, icon)).ok();
            ctx.request_repaint()
        });
    }
    pub fn pack_loaded(&mut self, pack: Value, pictures: Pictures, icon: egui::IconData) {
        // Another one was picked since.
        if text(&pack, "stamp") != self.pack_stamp { return }
        // The one before comes in all the way first, so nothing jumps.
        if motion::part(Id::new("art swap"), 0.45) < 1.0 { return self.later(0.03, move |app| app.pack_loaded(pack, pictures, icon)) }
        self.pack = pack;
        paint::look(|l| { l.old = std::mem::take(&mut l.art); l.swap = 0.0 });
        for (name, picture) in pictures { self.art_in(name, picture) }
        motion::start(Id::new("art swap"));
        self.ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(Arc::new(icon))));
        let odd: Vec<&str> = list(&self.pack["odd"]).iter().filter_map(Value::as_str).collect();
        if !odd.is_empty() { let files = odd.join(", "); self.toast(Toast::new("warn", files).title("Pictures not shown").id("odd pictures")) }
    }
    /// Every picture change fades. The old ones are let go afterwards.
    pub fn swap_art(&mut self) {
        let t = motion::part(Id::new("art swap"), 0.45);
        paint::look(|l| { l.swap = t * t * (3.0 - 2.0 * t); if t >= 1.0 && !l.old.is_empty() { l.old.clear() } })
    }
    /// Looks at the folder again: another theme may be there, or a file of this one changed.
    pub fn look_at_themes(&mut self) {
        self.ask("themes.list", json!({}), |app, v| if let Ok(v) = v { app.themes_news(v) })
    }
    fn themes_news(&mut self, v: Value) {
        self.packs = list(&v["themes"]).iter().map(|x| (text(x, "name"), text(x, "stamp"))).collect();
        let (name, wanted) = (text(&v["pack"], "name"), self.setting("Interface", "Pack"));
        // One that was picked this moment is not saved yet.
        if name == wanted || !self.packs.iter().any(|pack| pack.0 == wanted) { self.use_pack(v["pack"].clone()) }
    }
    pub fn choose_pack(&mut self, name: &str) {
        if self.setting("Interface", "Pack") == name && text(&self.pack, "name") == name { return }
        let name = name.to_owned();
        sound::play("theme", 1.0);
        self.call("themes.look", json!({"name": name}), move |app, pack| { app.put("Interface", "Pack", &name); app.use_pack(pack) })
    }
    pub fn new_theme(&mut self) {
        self.modal(Dialog::new("New theme", "Theme").field(Field::new("Name", "name", "").max(40)).submit("Create", move |app, form| {
            app.form_call("themes.create", json!({"name": form.get("name")}), |app, name| {
                sound::play("sparkle", 1.0);
                app.look_at_themes();
                app.choose_pack(name.as_str().unwrap_or(""))
            })
        }))
    }
    pub fn theme_rows(&mut self, col: &mut super::layers::Col) {
        let r = row(col, "Theme", "");
        let mut x = r.right() - 34.0;
        for (icon, tip) in [("folder", "Open folder"), ("plus", "New theme")] {
            if Ic::new(icon, tip).round().show(col.ui, at(x, r.center().y - 17.0, 34.0, 34.0), Id::new(("theme button", icon))) { if icon == "plus" { self.new_theme() } else { self.tell("themes.folder", json!({})) } }
            x -= 40.0
        }
        let box_ = Rect::from_min_max(pos2(x + 34.0 - 190.0, r.center().y - 17.0), pos2(x + 34.0, r.center().y + 17.0));
        let name = text(&self.pack, "name");
        self.dd(col.ui, box_, Id::new("theme list"), "", &own(&name), ROW, move |app| {
            let mut menu = Menu::new(app.packs.iter().map(|(name, stamp)| Opt::new(name.clone(), "palette").image(format!("theme:{stamp}")).mine().value(name.clone())).collect(), text(&app.pack, "name"), |app, o| app.choose_pack(&o.value));
            menu.width = 230.0;
            menu.opened = Some(std::rc::Rc::new(|app: &mut App| app.look_at_themes()));
            menu
        });

        let r = row(col, "Mode", "");
        let items = [("Light", "sun"), ("Dark", "moon"), ("Own colors", "palette")];
        const NAMES: [&str; 3] = ["sakura", "midnight", "custom"];
        let now = NAMES.iter().position(|n| *n == self.setting("Interface", "Theme")).unwrap_or(0);
        let w = seg_width(col.ui, &items);
        if let Some(i) = seg(col.ui, at(r.right() - w, r.center().y - 17.0, w, 34.0), Id::new("theme tabs"), &items, now, Tabs::Small) { self.set_theme(NAMES[i]) }
    }
    /// Whether the loading screen writes the name itself. Astolfo has it in the picture.
    pub fn writes_logo(&self, art: &str) -> bool {
        let inside = paint::look(|l| l.art.get(art).and_then(|a| a.as_ref()).is_some_and(|a| a.inside));
        let side = &self.pack[if art.ends_with("Dark") { "dark" } else { "light" }];
        !inside && (side["Logo"].is_null() || flag(side, "Logo"))
    }
}
