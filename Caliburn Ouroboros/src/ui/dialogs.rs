//! Forms for accounts: adding, editing, groups and the tools of one account.
use super::{accounts::group_label, app::*, kit::*, layers::{Dialog, Field, Form, Layer, Toast}, menu::Opt, motion, paint::*, servers::plain, sound};
use egui::{CursorIcon, Id, Rect, Sense, Ui, Vec2, pos2, vec2};
use serde_json::{Value, json};
use std::rc::Rc;

const SCRIPT: &str = "Only run scripts you trust. They can use the account.";

/// A big button with an icon, a title and a line of text.
pub fn choice_card(ui: &mut Ui, r: Rect, id: Id, icon: &'static str, title: &str, text: &str, on: bool) -> bool {
    let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    hot(&resp);
    if resp.clicked() { sound::play("press", 1.0) }
    let c = pal();
    let was = motion::on(id.with("was"), resp.hovered());
    let s = press_scale(&resp, 1.02, 0.95);
    let turn = motion::spring(id.with("turn"), if resp.hovered() { -12.0 } else { 0.0 });
    moved(ui, r.center(), s, Vec2::ZERO, |ui| {
        let p = ui.painter();
        if on { blend(p, r, 14.0, 105.0, rgb(0x512c3d), rgb(0x392333)) } else { blend(p, r, 14.0, 112.0, c.btn_a, c.btn_b) }
        border(p, r, 14.0, 1.0, if on { c.pink } else { mix(c.edge, rgba(0xff9dc290), was) });
        let b = at(r.left() + 12.0, r.center().y - 18.0, 36.0, 36.0);
        p.rect_filled(b, 11.0, c.wash);
        Mark::new(icon, 18.0, c.pink).turn(turn).draw(p, b.center());
        let x = b.right() + 11.0;
        text_in(p, Rect::from_min_max(pos2(x, r.center().y - 18.0), pos2(r.right() - 10.0, r.center().y + 1.0)), title, outfit(14.0, 670), c.btn_text);
        text_in(p, Rect::from_min_max(pos2(x, r.center().y + 1.0), pos2(r.right() - 10.0, r.center().y + 18.0)), text, outfit(12.0, 430), c.dim);
    });
    resp.clicked()
}
/// One line of a list in a form.
pub fn list_item(ui: &mut Ui, r: Rect, icon: &'static str, text: &str, value: &str) {
    let c = pal();
    let p = ui.painter();
    if !icon.is_empty() { mark(p, pos2(r.left() + 15.0, r.center().y), icon, 18.0, c.rose) }
    let x = r.left() + if icon.is_empty() { 6.0 } else { 33.0 };
    text_in(p, Rect::from_min_max(pos2(x, r.top()), r.max), text, outfit(14.0, 500), c.text);
    if !value.is_empty() { text_right(p, Rect::from_min_max(pos2(x + 90.0, r.top()), r.max - vec2(6.0, 0.0)), value, outfit(14.0, 670), c.text); }
}
/// How much of the whole PC a window may use.
/// Roblox only reads it when it starts.
pub const FPS_LATER: &str = "FPS limit counts from the next start";
pub fn limits(now: &str) -> Vec<Opt> {
    let mut all: Vec<String> = ["1", "2", "3", "5", "8", "10", "15", "25", "50"].map(str::to_owned).to_vec();
    if !matches!(now, "" | "0") && !all.iter().any(|x| x == now) { all.push(now.to_owned()); all.sort_by(|a, b| a.parse::<f64>().unwrap_or(0.0).total_cmp(&b.parse().unwrap_or(0.0))) }
    std::iter::once(Opt::new("Off", "gauge").value("0")).chain(all.into_iter().map(|x| Opt::new(format!("{x}%"), "gauge").value(x))).collect()
}
/// The most frames a second for one account. 0 is the one from the settings.
pub fn frames(now: &str) -> Vec<Opt> {
    let mut all = vec![10, 15, 20, 30, 60, 120, 144, 165, 240];
    if let Ok(now) = now.parse::<u32>() && now > 0 && !all.contains(&now) { all.push(now); all.sort() }
    std::iter::once(Opt::new("Default", "pulse").value("0")).chain(all.into_iter().map(|x| Opt::new(format!("{x} FPS"), "pulse").value(x.to_string()))).collect()
}
/// How often Auto Rejoin tries. 0 is without an end.
pub fn tries(now: &str) -> Vec<Opt> {
    let mut all = vec![1, 3, 5, 10, 25, 50, 100];
    if let Ok(now) = now.parse::<u32>() && now > 0 && !all.contains(&now) { all.push(now); all.sort() }
    all.into_iter().map(|n| Opt::new(n.to_string(), "refresh").value(n.to_string())).chain([Opt::new("Unlimited", "refresh").value("0")]).collect()
}
fn words(text: &str) -> String {
    let mut out = String::new();
    for (i, ch) in text.chars().enumerate() {
        if i == 0 { out.extend(ch.to_uppercase()) } else if ch.is_uppercase() && out.chars().last().is_some_and(|c| c.is_lowercase()) { out.push(' '); out.extend(ch.to_lowercase()) } else { out.push(ch) }
    }
    out
}

impl App {
    pub fn ids(accounts: &[Rc<Account>]) -> Vec<String> { accounts.iter().map(|a| a.id.clone()).collect() }
    pub fn shown_names(&self, accounts: &[Rc<Account>]) -> Vec<String> { accounts.iter().map(|a| self.shown(a)).collect() }

    pub fn add_account(&mut self) {
        let browser = self.browser_name();
        let d = Dialog::new("Add account", "Accounts").wide().cancel("Close").part(move |app, col, _| {
            let cards: [(&str, &str, &'static str); 6] = [("Log in", "Opens a browser", "user"), ("Cookies", "One or many", "key"), ("User:Password list", "Logs in one by one", "list"), ("Link and script", "Your own page", "code"), ("Another manager", "Copies its accounts", "drop"), ("Browser", &browser, "globe")];
            for pair in cards.chunks(2) {
                let r = col.next(62.0);
                let w = (r.width() - 10.0) / 2.0;
                for (i, (title, text, icon)) in pair.iter().enumerate() {
                    if !choice_card(col.ui, at(r.left() + i as f32 * (w + 10.0), r.top(), w, 62.0), Id::new(("add", *title)), icon, title, text, false) { continue }
                    match *icon { "user" => app.later(0.0, |app| app.add_login()), "key" => app.later(0.0, |app| app.add_cookies("")), "list" => app.later(0.0, |app| app.add_bulk()), "code" => app.later(0.0, |app| app.add_custom()), "drop" => app.later(0.0, |app| app.import_accounts()), _ => app.later(0.0, |app| { app.close_dialog(); app.open_settings(Some("Browser")) }) }
                }
            }
            col.y += 3.0
        });
        self.modal(d)
    }
    fn add_login(&mut self) {
        self.close_dialog();
        self.toast(Toast::new("info", "Log in to Roblox in the window that opens").id("login"));
        self.call("login", json!({}), |app, name| if let Some(name) = name.as_str().filter(|n| !n.is_empty()) { app.ok(format!("{name} was added")) })
    }
    pub fn login_again(&mut self, a: Rc<Account>) {
        self.toast(Toast::new("info", format!("Log in as {}", self.shown(&a))).id("login"));
        self.call("login.again", json!({"id": a.id}), |app, name| if let Some(name) = name.as_str().filter(|n| !n.is_empty()) { app.ok(format!("{name} is signed in again")) })
    }
    pub fn add_cookies(&mut self, text_: &str) {
        self.modal(Dialog::new("Add cookies", "Accounts").wide().field(Field::new("Cookies, one per line", "text", text_).area().need().max(5_000_000).code().tall().hint("_|WARNING:-DO-NOT-SHARE-THIS…")).submit("Add", |app, form| {
            let serial = form.serial;
            app.dialog_busy(true);
            app.ask("accounts.addCookies", json!({"text": form.get("text")}), move |app, result| {
                let v = match result { Ok(v) => v, Err(e) => { app.form_error(e); return } };
                let (added, failed, problem) = (list(&v["added"]), int(&v, "failed") as usize, text(&v, "problem"));
                if added.is_empty() { app.form_error(if problem.is_empty() { "These cookies do not work".into() } else { problem }); return }
                app.finish_dialog(serial);
                let names: Vec<&str> = added.iter().filter_map(Value::as_str).collect();
                let line = if failed > 0 { format!("{} did not work", plural(failed, "cookie")) } else { names[..names.len().min(5)].join(", ") + if names.len() > 5 { "…" } else { "" } };
                app.toast(Toast::new(if failed > 0 { "warn" } else { "ok" }, line).title(format!("{} added", plural(names.len(), "account"))))
            });
            false
        }))
    }
    fn add_bulk(&mut self) {
        let d = Dialog::new("Log in a list", self.browser_name()).wide().field(Field::new("User:Password, one per line", "text", "").area().need().max(5_000_000).code().tall().hint("Username:Password")).submit("Start", |app, form| {
            app.call("login.bulk", json!({"text": form.get("text")}), |app, v| { let (added, total) = (int(&v, "added") as usize, int(&v, "total") as usize); app.toast(Toast::new(if added == total { "ok" } else { "warn" }, format!("{added} of {} added", plural(total, "account")))) });
            true
        });
        self.modal(d)
    }
    fn add_custom(&mut self) {
        let d = Dialog::new("Link and script", self.browser_name()).wide().field(Field::new("Link", "url", "https://www.roblox.com/login").max(2000)).field(Field::new("JavaScript", "script", "").area().code().max(100_000)).value("count", "1").part(|_, col, form| {
            let r = col.next(34.0);
            text_in(col.ui.painter(), r, "Windows", outfit(14.0, 575), pal().label);
            let mut text = form.get("count").to_owned();
            if let Some(n) = stepper(col.ui, at(r.right() - 118.0, r.top(), 118.0, 34.0), form.id("count"), &mut text, 1.0, 15.0, 1.0) && !n.is_finite() { text = "1".into() }
            form.values.insert("count".into(), text);
        }).warn(SCRIPT).submit("Open", |app, form| {
            app.call("login.custom", json!({"url": form.get("url"), "script": form.get("script"), "count": form.get("count").trim().parse::<i64>().unwrap_or(1)}), |app, n| { let n = n.as_u64().unwrap_or(0) as usize; if n > 0 { app.ok(format!("{} added", plural(n, "account"))) } });
            true
        });
        self.modal(d)
    }
    pub fn browse_dialog(&mut self, kind: &'static str) {
        let accounts = self.targets();
        let mut d = Dialog::new(match kind { "url" => "Open a link", "script" => "Link and script", _ => "Join a group" }, self.browser_name()).names(self.shown_names(&accounts));
        d = if kind == "group" { d.field(Field::new("Group link or ID", "group", "").max(500)) } else { d.field(Field::new("Link", "url", "https://www.roblox.com/").max(2000)) };
        if kind == "script" { d = d.wide().field(Field::new("JavaScript", "script", "").area().code().max(100_000)).warn(SCRIPT) }
        self.modal(d.submit("Open", move |app, form| { app.browse(json!(form.values), &accounts); true }))
    }

    // Import

    pub fn import_accounts(&mut self) { self.import_from("", "") }
    fn import_from(&mut self, folder: &str, password: &str) {
        self.call("accounts.import", json!({"folder": folder, "password": password}), |app, answer| {
            if !flag(&answer["result"], "locked") { return app.imported(&answer["result"]) }
            let folder = text(&answer, "folder");
            app.modal(Dialog::new("Password needed", "Import").text("These accounts are locked with a password.").field(Field::new("Password", "password", "").password()).submit("Import", move |app, form| app.form_call("accounts.import", json!({"folder": folder, "password": form.get("password")}), |app, answer| app.imported(&answer["result"]))))
        })
    }
    pub fn save_backup(&mut self) {
        let field = |label: &'static str, name: &'static str| Field::new(label, name, "").password();
        self.modal(Dialog::new("Save backup", "Security").warn("Anyone with this file and the password gets into the accounts.").field(field("Password", "password")).field(field("Password again", "again")).submit("Save", |app, form| {
            let password = form.get("password").to_owned();
            if password != form.get("again") { return app.form_error("The passwords are not the same") }
            app.form_call("backup.save", json!({"password": password}), |app, v| app.toast(Toast::new("ok", plain(&v)).title("Backup saved")))
        }))
    }
    pub fn restore_backup(&mut self) {
        self.call("backup.pick", json!({}), |app, file| {
            let file = plain(&file);
            let name = file.rsplit(['\\', '/']).next().unwrap_or("").to_owned();
            app.modal(Dialog::new("Restore backup", name).field(Field::new("Password", "password", "").password()).check("settings", "Settings too", true).submit("Restore", move |app, form| {
                app.form_call("backup.restore", json!({"file": file, "password": form.get("password"), "settings": form.yes("settings")}), |app, v| {
                    app.theme = v["theme"].clone();
                    app.games = read_games(&v["store"]);
                    app.use_settings(v["settings"].clone());
                    app.imported(&v)
                })
            }))
        })
    }
    fn imported(&mut self, v: &Value) {
        if self.top() == Some(Layer::Popup) { self.close_dialog() }
        let n = |key: &str| int(v, key) as usize;
        let parts: Vec<String> = [(n("added") > 0).then(|| plural(n("added"), "account") + " added"), (n("updated") > 0).then(|| plural(n("updated"), "login") + " updated"), (n("games") > 0).then(|| plural(n("games"), "favorite game"))].into_iter().flatten().collect();
        self.toast(Toast::new("ok", if parts.is_empty() { "Everything was already here".into() } else { parts.join(", ") }).title("Finished"))
    }

    // Editing

    fn group_options(&self) -> Vec<Opt> { self.group_names().into_iter().map(|g| Opt::new(group_label(&g), "folder").value(g)).collect() }
    pub fn edit_account(&mut self) {
        let mut all = self.targets();
        let one = if all.len() == 1 { all.pop() } else { self.current() };
        let Some(a) = one else { return };
        let id = a.id.clone();
        let remove = a.clone();
        let d = Dialog::new("Edit account", format!("@{}", self.shown(&a)))
            .field(Field::new("Alias", "alias", a.alias.clone()).free().max(50).hint(self.shown(&a)))
            .choice("Group", "group", self.group_options(), a.group.clone(), true, "Default")
            .field(Field::new("Description", "desc", a.desc.clone()).area())
            .field(Field::new("Saved password", "password", "").password().free().hint(if a.has_password { "Keep the saved one" } else { "None" }))
            .check("keepCookie", "Keep this login", a.keep_cookie)
            .extra_danger("Remove", "trash", move |app| app.remove_accounts(vec![remove.clone()]))
            .submit("Save", move |app, form| {
                let mut values = json!({"alias": form.get("alias").trim(), "group": form.get("group"), "desc": form.get("desc"), "keepCookie": form.yes("keepCookie")});
                if !form.get("password").is_empty() { values["password"] = json!(form.get("password")) }
                app.form_call("accounts.edit", json!({"ids": [id], "values": values}), |app, _| app.ok("Saved"))
            });
        self.modal(d)
    }
    pub fn describe_many(&mut self, accounts: Vec<Rc<Account>>) {
        let ids = App::ids(&accounts);
        let d = Dialog::new("Description", plural(accounts.len(), "account")).names(self.shown_names(&accounts)).field(Field::new("Description", "desc", "").area()).submit("Save", move |app, form| app.form_call("accounts.edit", json!({"ids": ids, "values": {"desc": form.get("desc")}}), |app, _| app.ok("Saved")));
        self.modal(d)
    }
    pub fn remove_accounts(&mut self, accounts: Vec<Rc<Account>>) {
        if accounts.is_empty() { return }
        let games: usize = accounts.iter().map(|a| self.games_of(&a.id).len()).sum();
        let n = accounts.len();
        let line = format!("{}{} will be removed from this app.", if n > 1 { "Their logins" } else { "The login" }, if games > 0 { format!(" and {}", plural(games, "stored game")) } else { String::new() });
        let d = Dialog::new(if n > 1 { format!("Remove {n} accounts") } else { "Remove account".into() }, "Remove").names(self.shown_names(&accounts)).text(line).danger();
        self.confirm(d, "Remove", move |app| app.call("accounts.remove", json!({"ids": App::ids(&accounts)}), move |app, _| {
            for a in &accounts { app.games.remove(&a.id); }
            app.undos += 1;
            app.toast(Toast::new("ok", format!("{} removed", plural(accounts.len(), "account"))).id("undo").time(12.0).button("Undo", "undo", true, |app| app.undo_remove()))
        }))
    }
    /// Brings back what was removed last.
    pub fn undo_remove(&mut self) {
        if self.undos == 0 { return }
        self.toast_leave("undo");
        self.call("accounts.undoRemove", json!({}), |app, v| {
            app.undos = int(&v, "left") as usize;
            app.games = super::app::read_games(&v["games"]);
            let back: Vec<String> = list(&v["ids"]).iter().filter_map(|x| x.as_str().map(str::to_owned)).collect();
            if let Some(first) = back.first() { app.open_account(first); app.show_row = first.clone() }
            app.toast(Toast::new("ok", if back.is_empty() { "Already in the list".into() } else { format!("{} back", plural(back.len(), "account")) }))
        })
    }

    /// Who may add an account to a private server. Links only work when that is allowed.
    pub fn private_servers(&mut self) {
        let accounts = self.targets();
        let Some(first) = accounts.first() else { return self.bad("Pick an account first") };
        let ids = App::ids(&accounts);
        let tag = if accounts.len() > 1 { plural(accounts.len(), "account") } else { self.tag(first) };
        let mut d = Dialog::new("Private servers", tag);
        if accounts.len() > 1 { d = d.names(self.shown_names(&accounts)) }
        let d = d.part(|app, col, form| {
            super::layers::label_text(col.ui.painter(), at(col.x, col.y, col.w, 18.0), "Who can add the account to private servers", 13.0);
            col.y += 24.0;
            let r = col.next(40.0);
            let options: Vec<Opt> = form.get("options").split(',').filter(|o| !o.is_empty()).map(|o| Opt::new(words(o), "users").value(o)).collect();
            if options.is_empty() { return blank(col.ui, r, "", "Loading") }
            app.form_menu(col.ui, r, form, "who", &options, false, "Pick one");
        }).submit("Save", {
            let ids = ids.clone();
            move |app, form| {
                if form.get("options").is_empty() { return false }
                let n = ids.len();
                app.form_call("me.setPrivate", json!({"ids": ids, "value": form.get("who")}), move |app, v| {
                    let failed = list(&v["failed"]);
                    let Some(one) = failed.first() else { return app.ok(if n > 1 { format!("Saved for {n} accounts") } else { "Saved".into() }) };
                    let name = app.account(&text(one, "id")).map(|a| app.name(&a)).unwrap_or_default();
                    app.toast(Toast::new("warn", format!("{name}: {}", text(one, "problem"))).title(format!("{} not changed", plural(failed.len(), "account"))))
                })
            }
        });
        self.modal(d);
        let serial = self.dialog.as_ref().map_or(0, |d| d.form.serial);
        self.ask("me.private", json!({"ids": ids}), move |app, v| {
            if app.dialog.as_ref().is_none_or(|d| d.form.serial != serial) { return }
            match v {
                Ok(v) => if let Some(d) = &mut app.dialog {
                    let options: Vec<&str> = list(&v["options"]).iter().filter_map(Value::as_str).collect();
                    for (key, value) in [("options", options.join(",")), ("who", text(&v, "value"))] { d.form.values.insert(key.into(), value); }
                },
                Err(e) => { app.form_error(e); }
            }
        })
    }

    /// What an account does with its Roblox window.
    pub fn window_settings(&mut self, accounts: Vec<Rc<Account>>) {
        let Some(first) = accounts.first().cloned() else { return self.bad("Pick an account first") };
        let ids = App::ids(&accounts);
        let mut d = Dialog::new("Window settings", if accounts.len() > 1 { plural(accounts.len(), "account") } else { self.tag(&first) });
        if accounts.len() > 1 { d = d.names(self.shown_names(&accounts)) }
        let all = |what: fn(&Account) -> bool| accounts.iter().all(|a| what(a));
        let same = accounts.iter().all(|a| a.limit == first.limit);
        let limit = if !same { String::new() } else if first.limit.is_empty() { "0".into() } else { first.limit.clone() };
        let fps = if !accounts.iter().all(|a| a.fps == first.fps) { String::new() } else if first.fps.is_empty() { "0".into() } else { first.fps.clone() };
        let mut before = vec![("limit", limit.clone()), ("startAway", all(|a| a.start_away).to_string()), ("noAfk", all(|a| a.no_afk).to_string()), ("rejoin", accounts.iter().all(|a| self.does(&REJOIN, a)).to_string()), ("minimize", accounts.iter().all(|a| self.does(&MINIMIZE, a)).to_string()), ("fps", fps.clone())];
        let (clips, no_clips) = (self.addons.clipping, all(|a| a.no_clips));
        if clips { before.push(("noClips", no_clips.to_string())) }
        let running = accounts.iter().any(|a| a.running());
        let d = d.choice("CPU limit, of the whole PC", "limit", limits(&limit), limit, true, "Different").choice("FPS limit", "fps", frames(&fps), fps, true, "Different")
            .check("minimize", "Auto Minimize", before[4].1 == "true").check("startAway", "Start in background", before[1].1 == "true").check("noAfk", "No Anti-AFK", before[2].1 == "true").check("rejoin", "Auto Rejoin", before[3].1 == "true");
        let d = if clips { d.check("noClips", "No Clipping", no_clips) } else { d };
        let d = d.submit("Save", move |app, form| {
                // Accounts keep what was not touched.
                let values: serde_json::Map<String, Value> = before.iter().filter(|(name, old)| form.get(name) != old).map(|(name, _)| (name.to_string(), json!(form.get(name)))).collect();
                if values.is_empty() { return true }
                let picked = ids.clone();
                let later = running && values.contains_key("fps");
                let turned_on: Vec<&'static Own> = OWN.into_iter().filter(|own| values.get(own.name).is_some_and(|on| on == "true")).collect();
                for own in OWN { if values.get(own.name).is_some_and(|on| on == "false") { app.not_everyone(own) } }
                app.form_call("accounts.window", json!({"ids": ids, "values": values}), move |app, _| { for own in turned_on { app.resume(own, &picked) } app.ok(if later { FPS_LATER } else { "Saved" }) })
            });
        self.modal(d)
    }

    // Groups

    pub fn move_accounts(&mut self) {
        let accounts = self.targets();
        let Some(first) = accounts.first() else { return self.bad("Pick an account first") };
        let ids = App::ids(&accounts);
        let d = Dialog::new("Move to group", plural(accounts.len(), "account")).names(self.shown_names(&accounts)).choice("Group", "group", self.group_options(), first.group.clone(), true, "Default").submit("Move", move |app, form| {
            let group = form.get("group").to_owned();
            app.form_call("accounts.edit", json!({"ids": ids, "values": {"group": group}}), move |app, _| { app.checked.clear(); app.ok(format!("Moved to {}", group_label(if group.is_empty() { "Default" } else { &group }))) })
        });
        self.modal(d)
    }
    pub fn manage_groups(&mut self) {
        self.modal(Dialog::new("Groups", "Accounts").part(|app, col, form| {
            let r = col.next(37.0);
            let id = form.id("new");
            let mut name = form.get("new").to_owned();
            let add = Btn::new("Add", "plus").pink();
            let w = add.width(col.ui);
            let typed = Text::new("New group").max(60).show(col.ui, Rect::from_min_max(r.min, pos2(r.right() - w - 9.0, r.bottom())), id, &mut name);
            if typed.changed { form.values.insert("new".into(), name.clone()); }
            if add.show(col.ui, at(r.right() - w, r.top(), w, 37.0), Id::new("add group")) || typed.enter {
                let serial = form.serial;
                app.later(0.0, move |app| app.ask("accounts.addGroup", json!({"name": name}), move |app, result| match result {
                    Ok(_) => { sound::play("sparkle", 1.0); if let Some(d) = app.dialog.as_mut().filter(|d| d.form.serial == serial) { d.clear_error(); d.form.values.remove("new"); } app.ctx.memory_mut(|m| m.request_focus(id)) }
                    Err(e) => { app.form_error(e); }
                }))
            }
            let c = pal();
            for g in app.group_names() {
                let r = col.next(30.0);
                col.y -= 7.0;
                let label = group_label(&g);
                let end = r.right() - 75.0;
                list_item(col.ui, Rect::from_min_max(r.min, pos2(end - 30.0, r.bottom())), "folder", &if label == g { label } else { format!("{label} ({g})") }, "");
                let n = app.accounts.iter().filter(|a| a.group == g).count();
                text_right(col.ui.painter(), Rect::from_min_max(r.min, pos2(end, r.bottom())), &n.to_string(), outfit(12.0, 430), c.dim);
                if Ic::new("edit", "Rename").show(col.ui, at(r.right() - 66.0, r.top(), 30.0, 30.0), Id::new(("rename", &g))) { let g = g.clone(); app.later(0.0, move |app| app.rename_group(g)) }
                if g != "Default" && Ic::new("trash", "Delete").show(col.ui, at(r.right() - 32.0, r.top(), 30.0, 30.0), Id::new(("remove", &g))) { let g = g.clone(); app.later(0.0, move |app| app.remove_group(g)) }
            }
            col.y += 7.0
        }).small("Groups are sorted by name. Start a name with a number to choose its place, like \"1 Main\". The number is hidden."))
    }
    fn rename_group(&mut self, name: String) {
        self.modal(Dialog::new("Rename group", "Groups").field(Field::new("Name", "to", name.clone()).max(60)).submit("Rename", move |app, form| {
            let to = form.get("to").to_owned();
            if app.group == name { app.group = to.trim().to_owned() }
            app.form_call("accounts.renameGroup", json!({"from": name, "to": to}), |app, _| app.later(0.2, |app| app.manage_groups()))
        }))
    }
    fn remove_group(&mut self, name: String) {
        let (n, label) = (self.accounts.iter().filter(|a| a.group == name).count(), group_label(&name));
        let remove = move |app: &mut App| { app.tell("accounts.renameGroup", json!({"from": name, "to": ""})); app.later(0.2, |app| app.manage_groups()) };
        // Nothing gets lost with an empty one.
        if n == 0 { sound::play("delete", 1.0); return remove(self) }
        self.confirm(Dialog::new("Delete group", label.clone()).text(format!("The accounts of {label} move to Default.")).danger(), "Delete", remove)
    }

    // Tools of one account

    pub fn one_account(&mut self) -> Option<Rc<Account>> {
        let mut accounts = self.targets();
        if accounts.len() != 1 { self.bad(if accounts.is_empty() { "Pick an account first" } else { "Pick a single account for this" }); return None }
        let a = accounts.pop()?;
        if a.expired { self.bad("Log in again first"); return None }
        Some(a)
    }
    /// A small form that changes one thing on Roblox.
    fn tool(&mut self, a: &Account, d: Dialog, submit: &str, op: &'static str, done: &'static str) {
        let id = a.id.clone();
        self.modal(d.submit(submit, move |app, form| {
            let mut args = json!(form.values);
            args["id"] = json!(id);
            let id = id.clone();
            app.form_call(op, args, move |app, _| { app.facts.remove(&id); app.ok(done) })
        }))
    }
    fn tag(&self, a: &Account) -> String { format!("@{}", self.shown(a)) }
    pub fn quick_login(&mut self, a: Rc<Account>) {
        self.ask("clipboard.code", json!({}), move |app, code| {
            let code = code.ok().and_then(|c| c.as_str().map(str::to_owned)).unwrap_or_default();
            let tag = app.tag(&a);
            app.modal(Dialog::new("Quick Log In", tag.clone()).warn("Only enter a code you asked for yourself. Anyone whose code you enter gets into this account.").field(Field::new("Code from the other device", "code", code).max(6).big()).submit("Next", move |app, form| {
                let (id, code, tag) = (a.id.clone(), form.get("code").to_owned(), tag.clone());
                app.form_call("me.enterCode", json!({"id": id, "code": code}), move |app, v| {
                    let (device, location) = (text(&v, "device"), text(&v, "location"));
                    app.later(0.2, move |app| app.modal(Dialog::new("Is this you?", tag).part(move |_, col, _| { let r = col.next(27.0); list_item(col.ui, r, "phone", "Device", &device); let r = col.next(27.0); list_item(col.ui, r, "pin", "Location", &location) }).submit("Yes, log in", move |app, _| app.form_call("me.confirmCode", json!({"id": id, "code": code}), |app, _| app.ok("The other device is signed in")))))
                })
            }))
        })
    }
    fn current_password(a: &Account, label: &'static str, name: &'static str) -> Field { let f = Field::new(label, name, "").password(); if a.has_password { f.free().hint("Use the saved one") } else { f } }
    pub fn change_password(&mut self, a: Rc<Account>) {
        let id = a.id.clone();
        let d = Dialog::new("Change password", self.tag(&a)).field(App::current_password(&a, "Current password", "current")).field(Field::new("New password", "next", "").password()).field(Field::new("New password again", "again", "").password()).submit("Change", move |app, form| {
            if form.get("next") != form.get("again") { return app.form_error("The new passwords are not the same") }
            app.form_call("me.password", json!({"id": id, "current": form.get("current"), "next": form.get("next")}), |app, _| app.ok("Password changed"))
        });
        self.modal(d)
    }
    pub fn change_email(&mut self, a: Rc<Account>) { let d = Dialog::new("Change email", self.tag(&a)).field(Field::new("New email", "email", "").max(200)).field(App::current_password(&a, "Password", "password")); self.tool(&a, d, "Change", "me.email", "Roblox sent an email to confirm it") }
    pub fn change_name(&mut self, a: Rc<Account>) { let d = Dialog::new("Display name", self.tag(&a)).field(Field::new("New display name", "name", "").max(20)); self.tool(&a, d, "Change", "me.displayName", "Display name changed") }
    pub fn unlock_pin(&mut self, a: Rc<Account>) { let d = Dialog::new("Unlock PIN", self.tag(&a)).field(Field::new("Account PIN", "pin", "").password().max(4).big()); self.tool(&a, d, "Unlock", "me.pin", "Unlocked for 5 minutes") }
    pub fn sign_out_others(&mut self, a: Rc<Account>) {
        let d = Dialog::new("Sign out others", "Caliburn").text(format!("Every other device and app that uses {} is signed out. This app stays signed in.", self.shown(&a))).danger();
        self.confirm(d, "Sign out", move |app| app.call_ok("me.signOutOthers", json!({"id": a.id}), "Other devices are signed out"))
    }
    fn typed_user(app: &mut App, form: &Form) -> Option<String> {
        let user = form.get("user").trim().to_owned();
        if user.is_empty() { let id = form.id("user"); app.ctx.memory_mut(|m| m.request_focus(id)); app.bad("Enter a username"); return None }
        Some(user)
    }
    /// Adding friends, blocking, and who can join. Works for several accounts at once.
    pub fn friends_dialog(&mut self, accounts: Vec<Rc<Account>>) {
        let one = if accounts.len() == 1 && !accounts[0].expired { Some(accounts[0].clone()) } else { None };
        let tag = one.as_ref().map(|a| self.tag(a)).unwrap_or_else(|| plural(accounts.len(), "account"));
        let ids = App::ids(&accounts);
        let who = one.clone();
        let mut d = Dialog::new("Add friend", tag).cancel("Close").field(Field::new("Username", "user", "").hint("Username or ID").max(40)).part(move |app, col, form| {
            let mut tiles = vec![("plus", "Add friend")];
            if who.is_some() { tiles.extend([("ban", "Block or unblock"), ("check", "Unblock everyone")]) }
            tiles.push(("link", "Open profile"));
            for pair in tiles.chunks(2) {
                let r = col.next(41.0);
                col.y -= 6.0;
                let w = (r.width() - 7.0) / 2.0;
                for (i, (icon, label)) in pair.iter().enumerate() {
                    if !tile(col.ui, at(r.left() + i as f32 * (w + 7.0), r.top(), w, 41.0), Id::new(("friends", *label)), icon, label) { continue }
                    let id = who.as_ref().map(|a| a.id.clone()).unwrap_or_default();
                    match *icon {
                        "plus" => if let Some(user) = App::typed_user(app, form) { app.call("me.friend", json!({"ids": ids, "user": user}), |app, v| { let (sent, problem) = (int(&v, "sent") as usize, text(&v, "problem")); app.toast(Toast::new(if problem.is_empty() { "ok" } else { "warn" }, if problem.is_empty() { plural(sent, "friend request") + " sent" } else { problem })) }) },
                        "ban" => if let Some(user) = App::typed_user(app, form) { app.call("me.block", json!({"id": id, "user": user}), move |app, v| app.ok(format!("{user} is {}", if v.as_bool().unwrap_or(false) { "blocked" } else { "no longer blocked" }))) },
                        "check" => { let name = who.as_ref().map(|a| app.shown(a)).unwrap_or_default(); app.later(0.0, move |app| app.confirm(Dialog::new("Unblock everyone", "Caliburn").text(format!("Everyone {name} has blocked is unblocked.")), "Unblock", move |app| app.call("me.unblockAll", json!({"id": id}), |app, n| app.ok(plural(n.as_u64().unwrap_or(0) as usize, "user") + " unblocked")))) }
                        _ => if let Some(user) = App::typed_user(app, form) { if user.chars().all(|c| c.is_ascii_digit()) { app.tell("link.roblox", json!({"id": user, "kind": "user"})) } else { app.bad("Enter the user ID to open a profile") } },
                    }
                }
            }
            col.y += 6.0;
            let options: Vec<Opt> = form.get("options").split(',').filter(|o| !o.is_empty()).map(|o| Opt::new(words(o), "users").value(o)).collect();
            if options.is_empty() { return }
            super::layers::label_text(col.ui.painter(), at(col.x, col.y, col.w, 18.0), "Who can join this account", 13.0);
            col.y += 24.0;
            let r = col.next(40.0);
            app.form_menu(col.ui, r, form, "privacy", &options, false, "");
        });
        if let Some(a) = one.clone() {
            // Picking another answer saves it at once.
            d = d.live(move |app, form| {
                let value = form.get("privacy").to_owned();
                if value.is_empty() || value == form.get("saved") { return }
                if let Some(d) = &mut app.dialog { d.form.values.insert("saved".into(), value.clone()); }
                app.call_ok("me.setPrivacy", json!({"id": a.id, "value": value}), "Saved")
            })
        }
        self.modal(d);
        let Some(a) = one else { return };
        let serial = self.dialog.as_ref().map_or(0, |d| d.form.serial);
        self.call("me.privacy", json!({"id": a.id}), move |app, v| if let Some(d) = app.dialog.as_mut().filter(|d| d.form.serial == serial) {
            let options: Vec<&str> = list(&v["options"]).iter().filter_map(Value::as_str).collect();
            for (key, value) in [("options", options.join(",")), ("privacy", text(&v, "value")), ("saved", text(&v, "value"))] { d.form.values.insert(key.into(), value); }
        })
    }
    pub fn show_fields(&mut self) {
        let Some(a) = self.current() else { return };
        self.call("accounts.fields", json!({"id": a.id}), move |app, v| {
            let fields: Vec<(String, String)> = list(&v).iter().map(|f| (text(f, "name"), text(f, "value"))).collect();
            let id = a.id.clone();
            let d = Dialog::new("Fields", app.tag(&a)).wide().part(move |_, col, _| {
                let c = pal();
                if fields.is_empty() { return col.text("No fields yet", 14.0, 430, c.dim) }
                for (name, value) in &fields {
                    let r = col.next(27.0);
                    col.y -= 10.0;
                    text_in(col.ui.painter(), at(r.left() + 6.0, r.top(), r.width() * 0.38, 27.0), name, outfit(14.0, 670), c.text);
                    text_in(col.ui.painter(), Rect::from_min_max(pos2(r.left() + 15.0 + r.width() * 0.38, r.top()), r.max), value, outfit(14.0, 500), c.text);
                }
                col.y += 10.0
            }).field(Field::new("Name", "name", "").max(100)).field(Field::new("Value", "value", "").free().max(5000).hint("Empty removes the field")).submit("Set", move |app, form| app.form_call("accounts.setField", json!({"id": id, "name": form.get("name"), "value": form.get("value")}), |app, _| app.later(0.2, |app| app.show_fields())));
            app.modal(d.cancel("Close"))
        })
    }

    // Accounts that are locked or damaged

    pub fn open_door(&mut self, door: Value) {
        let state = text(&door, "state");
        self.read_groups(&door["groups"]);
        self.read_tags(&door["tags"]);
        if door["accounts"].is_array() {
            self.read_accounts(&door["accounts"]);
            if self.current().is_none() { self.active = self.accounts.first().map(|a| a.id.clone()).unwrap_or_default() }
            self.fill_place()
        }
        if !self.open { return }
        match state.as_str() { "locked" => self.ask_password(door), "broken" => self.ask_backup(door), _ => {} }
    }
    pub fn ask_password(&mut self, door: Value) {
        let mut d = Dialog::new("Unlock accounts", "Password").fixed().field(Field::new("Password", "password", "").password());
        if flag(&door, "backup") { d = d.extra("Use backup", "refresh", |app| app.use_backup()) }
        self.modal(d.submit("Unlock", |app, form| app.form_call("accounts.unlock", json!({"password": form.get("password")}), |app, next| { sound::play("sparkle", 1.2); app.later(0.18, |app| app.open_door(next)) })))
    }
    fn use_backup(&mut self) { self.call("accounts.useBackup", json!({}), |app, door| { app.close_dialog(); app.later(0.2, |app| app.open_door(door)) }) }
    pub fn ask_backup(&mut self, door: Value) {
        let mut d = Dialog::new("Accounts not readable", "Problem").fixed().text(text(&door, "problem"));
        if flag(&door, "backup") { d = d.extra_pink("Use backup", "refresh", |app| app.use_backup()) }
        self.modal(d.extra("Start empty", "plus", |app| {
            let answered = Rc::new(std::cell::Cell::new(false));
            let yes = answered.clone();
            let ask = Dialog::new("Start empty", "Caliburn").text("The unreadable file is kept as AccountData.json.bak.").on_close(move |app| if !answered.get() { app.later(0.2, |app| app.ask_backup(json!({"problem": "The saved accounts could not be read.", "backup": false}))) });
            app.confirm(ask, "Start empty", move |app| { yes.set(true); app.call("accounts.startOver", json!({}), |app, door| app.open_door(door)) })
        }));
        sound::play_in("warn", 1.0, 0.2)
    }

    pub fn help(&mut self) {
        self.modal(Dialog::new("Shortcuts", "Help").part(|_, col, _| {
            let keys: [(&[&str], &str); 13] = [(&["Ctrl K"], "Search anything"), (&["Ctrl F"], "Search accounts, games and slots"), (&["↑", "↓"], "Move through the list"), (&["Enter"], "Join with the open account"), (&["Space"], "Select the open account"), (&["Ctrl A"], "Select every account"), (&["F2"], "Edit"), (&["Del"], "Remove"), (&["Ctrl Z"], "Undo remove"), (&["Esc"], "Close or clear"), (&["Right click"], "Open the account menu"), (&["Shift click"], "Select a range"), (&["Drag"], "Change the order or group")];
            for (names, text) in keys {
                let r = col.next(30.0);
                col.y -= 5.0;
                let mut x = r.left() + 6.0;
                for name in names { x += key_cap(col.ui.painter(), pos2(x, r.center().y - 11.0), name) + 4.0 }
                text_in(col.ui.painter(), Rect::from_min_max(pos2(r.left() + 127.0, r.top()), r.max), text, outfit(14.0, 500), pal().text);
            }
            col.y += 5.0
        }))
    }
}
