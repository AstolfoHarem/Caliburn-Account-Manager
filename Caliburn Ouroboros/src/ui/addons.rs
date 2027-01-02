//! Add-ons in the settings: the page to install them, and the page of Caliburn Clipping with its hotkey.
use super::{app::*, control::{self, head}, kit::*, lang, layers::{Col, Dialog, Field, Toast, warn_box}, menu::{Menu, Opt, ROW}, motion, paint::*, settings::{panel, row}, sound};
use egui::{Id, Rect, Vec2, pos2};
use serde_json::{Value, json};
use std::rc::Rc;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, MAPVK_VK_TO_CHAR, MapVirtualKeyW};

const NAME: &str = "Caliburn Clipping";

/// What is installed, and how far the download is.
#[derive(Default)]
pub struct AddonsView { pub clipping: bool, trouble: String, share: Option<f32>, removing: bool, hotkey: Option<Listening>, /// Open programs that could be added as a game, once somebody asked
    programs: Option<Vec<(String, String)>> }
/// Another game than Roblox that clips are made of
#[derive(Clone)]
struct Game { file: String, name: String, on: bool }

// The hotkey

const BACKSPACE: u16 = 8;
const ESCAPE: u16 = 27;
/// Waits for one or two keys.
#[derive(Default)]
struct Listening { held: Vec<u16>, ready: bool, /** When it was drawn last. Out of sight it must not swallow the keys. */ drawn: u64, /** It is over, and for so many frames nothing was held any more */ over: Option<u8> }
#[derive(Debug, PartialEq)]
enum Heard { Keys(Vec<u16>), Nothing, Stop }
impl Listening {
    /// `down` = every key that is held right now. What is still held from before does not count.
    fn hear(&mut self, down: &[u16]) -> Option<Heard> {
        if !self.ready { self.ready = down.is_empty(); return None }
        if down.contains(&BACKSPACE) { return Some(Heard::Nothing) }
        if down.contains(&ESCAPE) { return Some(Heard::Stop) }
        for key in down { if !self.held.contains(key) { self.held.push(*key) } }
        // Two at once, or one that was let go again
        if self.held.len() < 2 && (self.held.is_empty() || !down.is_empty()) { return None }
        let mut keys = std::mem::take(&mut self.held);
        keys.sort_by_key(|key| (match key { 17 => 0, 18 => 1, 16 => 2, _ => 3 }, *key));
        keys.truncate(2);
        Some(Heard::Keys(keys))
    }
}
/// How a key is called. Nothing for what can't be a hotkey: the left and right mouse button, the Windows keys, and what no keyboard has.
fn key_name(key: u16) -> Option<String> {
    Some(match key {
        4..=6 => format!("Mouse {}", key - 1),
        48..=57 | 65..=90 => char::from(key as u8).to_string(),
        96..=105 => format!("Num {}", key - 96),
        112..=135 => format!("F{}", key - 111),
        // These are different on every keyboard.
        186..=192 | 219..=223 | 226 => char::from_u32(unsafe { MapVirtualKeyW(key as u32, MAPVK_VK_TO_CHAR) } & 0xffff).filter(|sign| !sign.is_control() && !sign.is_whitespace())?.to_uppercase().to_string(),
        _ => match key {
            9 => "Tab", 13 => "Enter", 16 => "Shift", 17 => "Ctrl", 18 => "Alt", 19 => "Pause", 20 => "Caps Lock", 32 => "Space", 33 => "Page Up", 34 => "Page Down", 35 => "End", 36 => "Home", 37 => "Left", 38 => "Up", 39 => "Right", 40 => "Down",
            44 => "Print Screen", 45 => "Insert", 46 => "Delete", 106 => "Num *", 107 => "Num +", 109 => "Num -", 110 => "Num .", 111 => "Num /", 144 => "Num Lock", 145 => "Scroll Lock", _ => return None,
        }.into(),
    })
}
/// The name of a saved hotkey, like "Ctrl + F". Empty when there is none.
fn hotkey_name(saved: &str) -> String { saved.split_whitespace().filter_map(|key| key_name(key.parse().ok()?)).collect::<Vec<_>>().join(" + ") }

/// Checks and demos press their own keys.
#[cfg(any(debug_assertions, feature = "checks"))]
pub static PRETEND: std::sync::Mutex<Option<Vec<u16>>> = std::sync::Mutex::new(None);
fn held() -> Vec<u16> {
    #[cfg(any(debug_assertions, feature = "checks"))]
    if let Some(keys) = crate::core::tools::lock(&PRETEND).clone() { return keys }
    (3..255).filter(|key| unsafe { GetAsyncKeyState(*key as i32) } < 0 && (*key == BACKSPACE || *key == ESCAPE || key_name(*key).is_some())).collect()
}

// The pages

/// Rows that can't be used while `on` is off.
fn quiet(app: &mut App, col: &mut Col, id: &str, on: bool, draw: impl FnOnce(&mut App, &mut Col)) {
    let t = motion::on(Id::new(("quiet", id)), on);
    let before = col.ui.opacity();
    let mut inner = col.ui.new_child(egui::UiBuilder::new().max_rect(col.ui.max_rect()).id_salt(("quiet", id)));
    if !on { inner.disable() }
    inner.set_opacity(before * (0.4 + 0.6 * t));
    let mut part = Col { ui: &mut inner, x: col.x, y: col.y, w: col.w, gap: col.gap, line: col.line };
    draw(app, &mut part);
    (col.y, col.line) = (part.y, part.line);
}

impl App {
    pub fn read_addons(&mut self, v: &Value) { (self.addons.clipping, self.addons.trouble) = (flag(v, "clipping"), text(v, "trouble")) }
    pub fn addon_share(&mut self, share: f32) { if self.addons.share.is_some() { self.addons.share = Some(share) } }

    pub fn addons_tab(&mut self, col: &mut Col) {
        panel(self, col, "ao", |app, col| {
            let c = pal();
            let r = col.next(66.0);
            let tile = Rect::from_center_size(pos2(r.left() + 24.0, r.center().y), Vec2::splat(46.0));
            let p = col.ui.painter().clone();
            gradient(&p, tile, 13.0, 118.0, &[(0.0, c.pink_a), (0.56, c.pink_b), (1.0, c.pink_c)]);
            dots(&p, tile, 13.0, 5.0, 115.0, &[(0.5, NONE), (1.0, rgba(0xffffff80))]);
            mark(&p, tile.center(), "video", 24.0, c.over);
            let there = app.addons.clipping;
            let busy = app.addons.share.is_some() || app.addons.removing;
            let button = if there { Btn::new("Uninstall", "trash") } else { Btn::new("Install", "drop").pink() }.size(13.5).busy(busy);
            let wide = button.width(col.ui);
            let room = Rect::from_min_max(pos2(tile.right() + 14.0, r.top()), pos2(r.right() - wide - 14.0, r.bottom()));
            text_in(&p, at(room.left(), r.center().y - 20.0, room.width(), 20.0), NAME, outfit(15.0, 670), c.text);
            let low = at(room.left(), r.center().y + 1.0, room.width(), 17.0);
            match app.addons.share {
                Some(share) => meter(&p, at(low.left(), low.center().y - 2.5, low.width().min(260.0), 5.0), motion::glide(Id::new("addon share"), share, 0.2)),
                None => { text_in(&p, low, "Game clips", outfit(12.5, 450), c.dim); }
            }
            if button.show(col.ui, at(r.right() - wide, r.center().y - 17.0, wide, 34.0), Id::new("clipping add-on")) { if there { app.remove_clipping() } else { app.add_clipping() } }
        })
    }
    fn add_clipping(&mut self) {
        motion::put(Id::new("addon share"), 0.0);
        self.addons.share = Some(0.0);
        self.ask("addons.install", json!({}), |app, v| { app.addons.share = None; match v { Ok(_) => app.ok("Caliburn Clipping is installed"), Err(e) => app.bad(&e) } })
    }
    /// Nobody chooses a hotkey in a window that is minimized.
    pub fn stop_picking(&mut self) { if self.addons.hotkey.take().is_some() { self.tell("clips.picking", json!({"on": false})) } }
    fn remove_clipping(&mut self) {
        if self.editor_busy() { return }
        self.confirm(Dialog::new("Uninstall Caliburn Clipping?", "Add Ons").text("Your clips stay."), "Uninstall", |app| {
            app.addons.removing = true;
            app.ask("addons.uninstall", json!({}), |app, v| { app.addons.removing = false; match v { Ok(_) => app.ok("Caliburn Clipping is uninstalled"), Err(e) => app.bad(&e) } })
        })
    }

    pub fn clipping_tab(&mut self, col: &mut Col) {
        let on = self.on("Clipping", "Enabled");
        panel(self, col, "c1", |app, col| {
            app.toggle_row(col, "Clipping", "Enabled", "Clipping", "");
            let r = row(col, "Saved clips", "");
            match super::settings::row_buttons(col, r, "clip folder", vec![Btn::new("Gallery", "video").pink(), Btn::new("Open folder", "folder")]) { Some(0) => app.open_clips(), Some(_) => app.tell("clips.folder", json!({})), None => {} }
        });
        if on && !self.addons.trouble.is_empty() { let trouble = self.addons.trouble.clone(); warn_box(col, "alert", &trouble) }
        quiet(self, col, "all", on, |app, col| {
            const LONG: fn(f32) -> String = |v| format!("{}:{:02}", v as u32 / 60, v as u32 % 60);
            panel(app, col, "c2", |app, col| {
                head(col, "video", "Clips");
                app.hotkey_row(col);
                app.slider_row(col, "Clipping", "Seconds", "Clip length", 10.0, 300.0, 10.0, LONG, false);
                app.pick_row(col, "Clipping", "Quality", "Clip quality", &[("480", "480p", ""), ("720", "720p", ""), ("1080", "1080p", ""), ("1440", "1440p", "")]);
                app.pick_row(col, "Clipping", "Fps", "Clip FPS", &[("30", "30", ""), ("60", "60", "")]);
            });
            panel(app, col, "c3", |app, col| {
                head(col, "sound", "Audio");
                for (name, label) in [("Game", "Game audio"), ("System", "System audio"), ("Microphone", "Microphone")] { app.toggle_row(col, "Clipping", name, label, "") }
            });
            panel(app, col, "c6", |app, col| {
                app.toggle_row(col, "Clipping", "Others", "Other games", "Experimental");
                let others = app.on("Clipping", "Others");
                quiet(app, col, "others", others || !on, |app, col| app.games(col))
            });
            panel(app, col, "c4", |app, col| {
                app.toggle_row(col, "Clipping", "Auto", "Auto Clipping", "");
                let auto = app.on("Clipping", "Auto");
                quiet(app, col, "auto", auto || !on, |app, col| {
                    app.slider_row(col, "Clipping", "AutoSeconds", "Auto length", 5.0, 30.0, 5.0, LONG, false);
                    app.pick_row(col, "Clipping", "AutoQuality", "Auto quality", &[("480", "480p", ""), ("720", "720p", "")]);
                    app.toggle_row(col, "Clipping", "Send", "Send to webhook", "");
                    let send = app.on("Clipping", "Send");
                    quiet(app, col, "send", send || !auto || !on, |app, col| app.toggle_row(col, "Clipping", "Delete", "Auto Delete", "After sending"))
                })
            });
            let auto = app.on("Clipping", "Auto");
            quiet(app, col, "events", auto || !on, |app, col| panel(app, col, "c5", |app, col| {
                head(col, "bolt", "Auto clip events");
                for (name, label) in [("Kick", "Kicks"), ("Idle", "Idle kicks"), ("Disconnect", "Disconnects"), ("Shutdown", "Server shutdowns"), ("Crash", "Crashes"), ("Rejoin", "Rejoins")] { app.toggle_row(col, "Clipping", name, label, "") }
            }));
            app.target_list(col, "clips", control::Who::Clips)
        })
    }
    fn added_games(&self) -> Vec<Game> {
        let all: Value = serde_json::from_str(self.setting("Clipping", "Games")).unwrap_or_default();
        list(&all).iter().map(|v| Game { file: text(v, "file"), name: text(v, "name"), on: flag(v, "on") }).collect()
    }
    fn keep_games(&mut self, games: &[Game]) { self.put("Clipping", "Games", games.iter().map(|game| json!({"file": game.file, "name": game.name, "on": game.on})).collect::<Value>().to_string()) }
    fn add_game(&mut self, file: String, name: String) {
        let mut games = self.added_games();
        if games.iter().any(|game| game.file.to_lowercase() == file.to_lowercase()) { return }
        motion::start(Id::new(("game in", &file)));
        games.push(Game { file, name, on: true });
        self.keep_games(&games);
        sound::play("ok", 1.0)
    }
    fn look_for_programs(&mut self) { self.call("clips.programs", json!({}), |app, v| app.addons.programs = Some(list(&v).iter().map(|v| (text(v, "file"), text(v, "name"))).collect())) }

    /// The games that were added, each with a switch, and the button for more.
    fn games(&mut self, col: &mut Col) {
        let games = self.added_games();
        for (i, game) in games.iter().enumerate() {
            let r = row(col, "", "");
            let id = Id::new(("game", &game.file));
            let come = motion::settle(motion::part(Id::new(("game in", &game.file)), 0.5));
            let icon = self.pic(&format!("program:{}", game.file));
            moved(col.ui, r.center(), 0.9 + 0.1 * come, Vec2::ZERO, |ui| {
                let p = ui.painter();
                let box_ = Rect::from_center_size(pos2(r.left() + 13.0, r.center().y), Vec2::splat(26.0));
                match icon { Some((texture, size)) => cover(p, box_, 5.0, texture, size, egui::Color32::WHITE), None => mark(p, box_.center(), "game", 19.0, pal().pink) }
                text_in(p, Rect::from_min_max(pos2(box_.right() + 11.0, r.top()), pos2(r.right() - 120.0, r.bottom())), &lang::own(&game.name), outfit(14.0, 560), pal().text);
            });
            if Ic::new("edit", "Rename").show(col.ui, at(r.right() - 110.0, r.center().y - 15.0, 30.0, 30.0), id.with("rename")) {
                let file = game.file.clone();
                self.modal(Dialog::new("Rename game", "Clipping").field(Field::new("Name", "name", game.name.clone()).max(60)).submit("Rename", move |app, form| {
                    let (mut all, name) = (app.added_games(), form.get("name").split_whitespace().collect::<Vec<_>>().join(" "));
                    if let Some(game) = all.iter_mut().find(|game| game.file == file) { game.name = name }
                    app.keep_games(&all);
                    app.ok("Renamed");
                    true
                }))
            }
            if Ic::new("trash", "Remove").show(col.ui, at(r.right() - 78.0, r.center().y - 15.0, 30.0, 30.0), id.with("remove")) {
                let mut left = games.clone();
                left.remove(i);
                sound::play("delete", 1.0);
                return self.keep_games(&left)
            }
            if toggle(col.ui, pos2(r.right() - 17.0, r.center().y), id.with("on"), game.on) {
                let mut all = games.clone();
                all[i].on = !game.on;
                sound::play("switch", if game.on { 0.88 } else { 1.12 });
                self.keep_games(&all)
            }
        }
        let r = row(col, "", "");
        self.dd(col.ui, at(r.left(), r.center().y - 17.0, r.width().min(230.0), 34.0), Id::new("add game"), "plus", "Add game", ROW, |app| {
            let open = app.addons.programs.iter().flatten().map(|(file, name)| Opt::new(lang::own(name), "game").image(format!("program:{file}")).value(file));
            let mut options: Vec<Opt> = open.collect();
            if !options.is_empty() { options.push(Opt::line()) }
            options.push(Opt::new("Browse", "folder").value(""));
            Menu { value: None, search: Some(false), width: 290.0, opened: Some(Rc::new(|app: &mut App| app.look_for_programs())), ..Menu::new(options, "", |app, o| {
                if o.value.is_empty() { return app.call("clips.browse", json!({}), |app, v| app.add_game(text(&v, "file"), text(&v, "name"))) }
                let name = app.addons.programs.iter().flatten().find(|program| program.0 == o.value).map(|program| program.1.clone());
                if let Some(name) = name { app.add_game(o.value.clone(), name) }
            }) }
        })
    }
    /// Sending needs a webhook.
    pub fn no_webhook(&mut self, section: &str, name: &str) -> bool {
        if (section, name) != ("Clipping", "Send") || self.on(section, name) || !self.setting("Discord", "Webhook").is_empty() { return false }
        self.toast(Toast::new("warn", "Add a webhook first").id("webhook").button("Open", "link", true, |app| app.open_control(Some(control::DISCORD))));
        true
    }

    fn hotkey_row(&mut self, col: &mut Col) {
        let r = row(col, "Hotkey", "");
        let name = hotkey_name(self.setting("Clipping", "Hotkey"));
        let waiting = self.addons.hotkey.as_ref().is_some_and(|listening| listening.over.is_none());
        let button = if waiting { Btn::new("Press 1 or 2 keys", "").pink() } else if name.is_empty() { Btn::new("Set", "plus") } else { Btn::new(lang::own(&name), "") }.size(13.5);
        let wide = button.width(col.ui).max(74.0);
        let box_ = at(r.right() - wide, r.center().y - 17.0, wide, 34.0);
        let clicked = button.show(col.ui, box_, Id::new("clip hotkey"));
        if let Some(listening) = &mut self.addons.hotkey { self.ctx.request_repaint(); listening.drawn = self.ctx.cumulative_frame_nr() }
        if waiting { self.listen(box_, clicked) } else if clicked { self.addons.hotkey = Some(Listening { drawn: self.ctx.cumulative_frame_nr(), ..Default::default() }); self.tell("clips.picking", json!({"on": true})); self.ctx.request_repaint() }
    }
    fn listen(&mut self, box_: Rect, clicked: bool) {
        let Some(listening) = &mut self.addons.hotkey else { return };
        let (focused, elsewhere) = self.ctx.input(|i| (i.focused, i.pointer.primary_pressed() && !i.pointer.interact_pos().is_some_and(|q| box_.contains(q))));
        let heard = if clicked || elsewhere || !focused { Some(Heard::Stop) } else { listening.hear(&held()) };
        let Some(heard) = heard else { return };
        // The window hears of these keys a little later, and Escape would close the settings.
        listening.over = Some(0);
        let keys = match heard { Heard::Stop => return, Heard::Nothing => vec![], Heard::Keys(keys) => keys };
        super::sound::play(if keys.is_empty() { "close" } else { "ok" }, 1.0);
        self.put("Clipping", "Hotkey", keys.iter().map(u16::to_string).collect::<Vec<_>>().join(" "))
    }
    /// While a hotkey is picked, the keys do nothing else in this window. Returns whether that is the case.
    pub fn picks_hotkey(&mut self) -> bool {
        let Some(listening) = &mut self.addons.hotkey else { return false };
        let done = match &mut listening.over {
            Some(calm) => { *calm = if held().is_empty() { *calm + 1 } else { 0 }; self.ctx.request_repaint(); *calm > 3 }
            None => self.ctx.cumulative_frame_nr() > listening.drawn + 2,
        };
        if done { self.addons.hotkey = None; self.tell("clips.picking", json!({"on": false})); return false }
        self.ctx.input_mut(|i| i.events.retain(|event| !matches!(event, egui::Event::Key { .. } | egui::Event::Text(_))));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn listens_to_keys() {
        let hear = |steps: &[&[u16]]| { let mut listening = Listening::default(); steps.iter().find_map(|down| listening.hear(down)) };
        assert_eq!(hear(&[&[], &[119], &[119], &[]]), Some(Heard::Keys(vec![119])), "one key counts when it is let go");
        assert_eq!(hear(&[&[], &[119], &[119]]), None, "until then another one can follow");
        assert_eq!(hear(&[&[], &[70], &[70, 17]]), Some(Heard::Keys(vec![17, 70])), "Ctrl stands first");
        assert_eq!(hear(&[&[13], &[13], &[], &[75], &[]]), Some(Heard::Keys(vec![75])), "the key that pressed the button does not count");
        assert_eq!(hear(&[&[], &[65, 66, 17]]), Some(Heard::Keys(vec![17, 65])), "never more than two");
        assert_eq!((hear(&[&[], &[8]]), hear(&[&[], &[27]])), (Some(Heard::Nothing), Some(Heard::Stop)));
    }
    #[test]
    fn names_keys() {
        assert_eq!((hotkey_name("119").as_str(), hotkey_name("17 70").as_str(), hotkey_name("5").as_str(), hotkey_name("")), ("F8", "Ctrl + F", "Mouse 4", String::new()));
        assert_eq!(hotkey_name("nonsense 91"), "", "the Windows keys belong to Windows");
        assert!([1, 2, 3, 91, 92, 160, 165, 255].iter().all(|key| key_name(*key).is_none()));
    }
}
