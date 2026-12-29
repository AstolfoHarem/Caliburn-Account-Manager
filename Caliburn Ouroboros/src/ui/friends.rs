//! Friends of an account: who is in a game, joining them, and requests.
use super::{app::{Account, Act, App, ago, flag, int, list, text}, kit::*, layers::{Col, Dialog, Layer, Sheet, Toast}, menu::{BIG, Menu, Opt}, paint::*, servers::{Bar, table_back}};
use egui::{Color32, Id, Rect, Sense, Ui, Vec2, pos2, vec2};
use serde_json::{Value, json};
use std::{collections::HashSet, rc::Rc};

#[derive(Clone)]
pub struct Friend { id: String, name: String, display: String, kind: i64, text: String, join: bool, sent: f64 }
impl Friend {
    fn read(v: &Value) -> Friend { Friend { id: text(v, "id"), name: text(v, "name"), display: text(v, "display"), kind: int(v, "kind"), text: text(v, "text"), join: flag(v, "join"), sent: v["sent"].as_f64().unwrap_or(0.0) } }
    fn shown(&self) -> &str { if self.display.is_empty() { &self.name } else { &self.display } }
    fn has(&self, find: &str) -> bool { find.is_empty() || [&self.name, &self.display, &self.text].iter().any(|t| t.to_lowercase().contains(find)) }
}

/// What the page shows. `who` is the account whose friends they are.
#[derive(Default)]
pub struct FriendView { who: String, tab: usize, find: String, friends: Option<Vec<Friend>>, requests: Option<Vec<Friend>>, waiting: Option<usize>, wrong: String, loading: bool, busy: HashSet<String>, serial: u64 }

const FRIENDS: usize = 0;
const REQUESTS: usize = 1;

impl App {
    pub fn open_friends(&mut self, who: Option<Rc<Account>>) {
        let Some(a) = who.or_else(|| self.current()).or_else(|| self.accounts.first().cloned()) else { return self.bad("Add an account first") };
        self.open_layer(Layer::Sheet(Sheet::Friends));
        self.friends_of(&a.id)
    }
    fn friends_of(&mut self, id: &str) {
        let tab = if self.friends.who == id { self.friends.tab } else { FRIENDS };
        self.friends = FriendView { who: id.to_owned(), tab, find: if tab == self.friends.tab { std::mem::take(&mut self.friends.find) } else { String::new() }, serial: self.friends.serial + 1, ..Default::default() };
        self.load_friends()
    }
    /// Reads the open tab again. The old rows stay until the answer is there.
    fn load_friends(&mut self) {
        let v = &mut self.friends;
        (v.serial, v.loading) = (v.serial + 1, true);
        v.wrong.clear();
        let (serial, tab) = (v.serial, v.tab);
        let id = v.who.clone();
        self.ask(if tab == REQUESTS { "friends.requests" } else { "friends.list" }, json!({"id": id}), move |app, v| {
            if app.friends.serial != serial { return }
            app.friends.loading = false;
            match v {
                Ok(v) if tab == REQUESTS => { let rows: Vec<Friend> = list(&v).iter().map(Friend::read).collect(); app.friends.waiting = Some(rows.len()); app.friends.requests = Some(rows) }
                Ok(v) => { app.friends.friends = Some(list(&v["friends"]).iter().map(Friend::read).collect()); if let Some(n) = v["requests"].as_u64() { app.friends.waiting = Some(n as usize) } }
                Err(e) => { app.friends.wrong = e.clone(); app.bad(&e) }
            }
        })
    }
    fn join_friend(&mut self, f: &Friend, with: Vec<String>) {
        if self.queue.is_some() { return }
        let name = f.name.clone();
        self.call("launch", json!({"ids": with, "place": "", "job": "", "follow": name}), |app, v| app.report_launch(&v))
    }
    fn answer_requests(&mut self, users: Vec<String>, yes: bool) {
        if users.is_empty() { return }
        let all = !yes && self.friends.requests.as_ref().is_some_and(|r| r.len() == users.len());
        self.friends.busy.extend(users.iter().cloned());
        let (who, sent) = (self.friends.who.clone(), users.clone());
        self.ask(if yes { "friends.accept" } else { "friends.decline" }, json!({"id": who, "users": users, "all": all}), move |app, v| {
            for user in &sent { app.friends.busy.remove(user); }
            let done: Vec<String> = match &v { Ok(v) if yes => list(&v["done"]).iter().filter_map(Value::as_str).map(str::to_owned).collect(), Ok(_) => sent, Err(e) => { app.bad(e); vec![] } };
            if done.is_empty() { return }
            if let Ok(v) = &v && let problem = text(v, "problem") && !problem.is_empty() { app.toast(Toast::new("warn", problem)) }
            if app.friends.who != who { return }
            if let Some(rows) = &mut app.friends.requests { rows.retain(|f| !done.contains(&f.id)); app.friends.waiting = Some(rows.len()) }
            app.ok(match (yes, done.len()) { (true, 1) => "Friend added".into(), (true, n) => format!("{n} friends added"), (_, 1) => "Request declined".into(), (_, n) => format!("{n} requests declined") });
            // The new ones are read the next time the list is opened.
            if yes { app.friends.friends = None }
        })
    }
    fn unfriend(&mut self, f: Friend) {
        let (who, user) = (self.friends.who.clone(), f.id.clone());
        self.confirm(Dialog::new("Unfriend", f.shown().to_owned()).text(format!("Remove {} from the friends?", f.shown())).danger(), "Unfriend", move |app| {
            app.friends.busy.insert(user.clone());
            app.ask("friends.remove", json!({"id": who, "users": [user]}), move |app, v| {
                app.friends.busy.remove(&user);
                match v { Ok(_) => { if let Some(rows) = &mut app.friends.friends { rows.retain(|f| f.id != user) } app.ok("Friend removed") } Err(e) => app.bad(&e) }
            })
        })
    }
    fn friend_menu(&mut self, f: &Friend) {
        let who = self.friends.who.clone();
        let copy = |label: &'static str, icon: &'static str, value: String| Opt::new(label, icon).run(move |app| app.call_ok("copy", json!({"text": value}), "Copied"));
        let mut o = vec![Opt::title(own(f.shown()))];
        if f.kind == 2 {
            let join = |with: Vec<String>| { let f = f.clone(); move |app: &mut App| app.join_friend(&f, with.clone()) };
            o.push(Opt::new("Join", "play").fill().run(join(vec![who.clone()])));
            let checked: Vec<String> = self.accounts.iter().filter(|a| self.checked.contains(&a.id) && !a.expired).map(|a| a.id.clone()).collect();
            if checked.len() > 1 { o.push(Opt::new(format!("Join with {} accounts", checked.len()), "users").run(join(checked))) }
        }
        let (id, name, unfriend) = (f.id.clone(), f.name.clone(), f.clone());
        o.extend([Opt::new("Open profile", "link").run(move |app| app.tell("link.roblox", json!({"id": id, "kind": "user"}))), copy("Copy username", "user", f.name.clone()), copy("Copy user ID", "code", f.id.clone()), Opt::line()]);
        o.push(Opt::new("Unfriend", "x").danger().run(move |app| app.unfriend(unfriend.clone())));
        o.push(Opt::new("Block", "ban").danger().run(move |app| { let (who, name) = (who.clone(), name.clone()); app.confirm(Dialog::new("Block", name.clone()).text(format!("Block {name}?")).danger(), "Block", move |app| app.call("me.block", json!({"id": who, "user": name}), |app, v| { app.ok(if v.as_bool().unwrap_or(false) { "Blocked" } else { "No longer blocked" }); app.load_friends() })) }));
        self.point_menu(o)
    }

    pub fn draw_friends(&mut self, ui: &mut Ui, r: Rect) {
        let playing = self.friends.friends.as_ref().map(|f| f.iter().filter(|f| f.kind == 2).count());
        let room = self.sheet_frame(ui, r, "Friends", |_, ui, line| {
            let Some(n) = playing else { return 0.0 };
            dot(ui.painter(), pos2(line.left() + 5.0, line.center().y), pal().good, n > 0, 0.0);
            text_in(ui.painter(), Rect::from_min_max(pos2(line.left() + 18.0, line.top()), line.max), &format!("{n} in a game"), outfit(13.0, 500), Color32::WHITE) - line.left()
        });
        let room = room.shrink2(vec2(22.0, 16.0));
        let mut col = Col { x: room.left(), y: room.top(), w: room.width(), gap: 12.0, line: false, ui };
        let col = &mut col;
        let mut bar = Bar::new(col.next(38.0));
        let r = bar.take_start(200.0);
        let who = self.account(&self.friends.who.clone());
        self.dd(col.ui, r, Id::new("friends of"), "user", &who.as_ref().map(|a| self.name(a)).unwrap_or_default(), BIG, |app| {
            let options = app.accounts.iter().filter(|a| !a.expired).map(|a| Opt::new(app.name(a), "user").image(app.faces.get(&a.id).cloned().unwrap_or_default()).value(a.id.clone())).collect();
            Menu::new(options, app.friends.who.clone(), |app, o| { let id = o.value.clone(); app.friends_of(&id) })
        });
        if bar.end(col.ui, "add friend", Btn::new("Add friend", "plus").pink()) && let Some(a) = who { self.friends_dialog(vec![a]) }
        if bar.end(col.ui, "refresh friends", Btn::new("Refresh", "refresh").busy(self.friends.loading)) { self.load_friends() }
        let mut find = std::mem::take(&mut self.friends.find);
        Text::new("Search").icon("search").radius(11.0).max(60).show(col.ui, bar.room(), Id::new("friend query"), &mut find);
        self.friends.find = find;

        let line = col.next(34.0);
        let count = |label: &str, n: Option<usize>| n.map_or(label.to_owned(), |n| format!("{label} · {n}"));
        let names = [count("Friends", self.friends.friends.as_ref().map(Vec::len)), count("Requests", self.friends.waiting)];
        let tabs = [(names[0].as_str(), "users"), (names[1].as_str(), "bell")];
        if let Some(i) = seg(col.ui, at(line.left(), line.top(), seg_width(col.ui, &tabs), 34.0), Id::new("friend tabs"), &tabs, self.friends.tab, Tabs::Small) {
            self.friends.tab = i;
            if if i == REQUESTS { self.friends.requests.is_none() } else { self.friends.friends.is_none() } { self.load_friends() }
        }

        let tab = self.friends.tab;
        let find = self.friends.find.trim().to_lowercase();
        let rows: Option<Vec<Friend>> = if tab == REQUESTS { &self.friends.requests } else { &self.friends.friends }.as_ref().map(|all| all.iter().filter(|f| f.has(&find)).cloned().collect());
        if tab == REQUESTS && let Some(rows) = rows.as_ref().filter(|r| r.len() > 1) {
            let mut bar = Bar::new(Rect::from_min_max(line.min, line.max));
            let ids: Vec<String> = rows.iter().map(|f| f.id.clone()).collect();
            let n = ids.len();
            let busy = !self.friends.busy.is_empty();
            if bar.end(col.ui, "accept all", Btn::new("Accept all", "check").pink().small().off(busy)) { let ids = ids.clone(); self.confirm(Dialog::new("Accept all", "Friends").text(format!("Accept {n} requests?")), "Accept", move |app| app.answer_requests(ids, true)) }
            if bar.end(col.ui, "decline all", Btn::new("Decline all", "x").small().off(busy)) { self.confirm(Dialog::new("Decline all", "Friends").text(format!("Decline {n} requests?")).danger(), "Decline", move |app| app.answer_requests(ids, false)) }
        }

        let r = Rect::from_min_max(pos2(room.left(), col.y), room.max);
        table_back(col.ui.painter(), r);
        let Some(rows) = rows else { return blank(col.ui, r, "users", if self.friends.wrong.is_empty() { "Loading" } else { &self.friends.wrong }) };
        if rows.is_empty() { return blank(col.ui, r, "users", if !find.is_empty() { "Nothing found" } else if tab == REQUESTS { "No requests" } else { "No friends yet" }) }

        let hide = self.on("General", "HideUsernames");
        Col::scroll(col.ui, r.shrink(1.0), Id::new(("friend rows", tab)), Vec2::ZERO, 0.0, |col| for (i, f) in rows.iter().enumerate() {
            let r = col.next(54.0);
            if !r.intersects(col.ui.clip_rect()) { continue }
            if let Some(act) = self.friend_row(col.ui, r, i, f, tab == REQUESTS, hide) { act(self) }
        });
    }
    fn friend_row(&mut self, ui: &mut Ui, r: Rect, i: usize, f: &Friend, request: bool, hide: bool) -> Option<Act> {
        let c = pal();
        let id = Id::new(("friend", &f.id));
        let resp = ui.interact(r, id, Sense::click());
        let p = ui.painter().clone();
        if ui.rect_contains_pointer(r) { p.rect_filled(r, 0.0, rgba(0xff95b914)); }
        if i > 0 { p.hline(r.x_range(), r.top(), (1.0, rgba(0xffb4d01c))); }
        let face = self.icon("friends.faces", &f.id).or_else(|| art("Chibi"));
        let round = at(r.left() + 14.0, r.center().y - 18.0, 36.0, 36.0);
        avatar(&p, round, face);
        if !request && f.kind > 0 {
            p.circle_filled(pos2(round.right() - 4.0, round.bottom() - 4.0), 5.5, rgb(0x1b1220));
            p.circle_filled(pos2(round.right() - 4.0, round.bottom() - 4.0), 3.8, match f.kind { 2 => rgb(0x02b757), 3 => rgb(0x7a4cf0), _ => rgb(0x00a2ff) });
        }

        let busy = self.friends.busy.contains(&f.id);
        let mut act: Option<Act> = None;
        let mut bar = Bar::new(Rect::from_min_max(pos2(r.left(), r.center().y - 16.0), pos2(r.right() - 14.0, r.center().y + 16.0)));
        if request {
            let user = f.id.clone();
            if bar.end(ui, ("accept", &f.id), Btn::new("Accept", "check").pink().small().busy(busy)) { let user = user.clone(); act = Some(Box::new(move |app| app.answer_requests(vec![user], true))) }
            if bar.end(ui, ("decline", &f.id), Btn::new("Decline", "x").small().off(busy)) { act = Some(Box::new(move |app| app.answer_requests(vec![user], false))) }
        } else {
            if Ic::new("dots", "More").show(ui, bar.take_end(32.0), id.with("more")) { let f = f.clone(); act = Some(Box::new(move |app| app.friend_menu(&f))) }
            if f.join && bar.end(ui, ("join", &f.id), Btn::new("Join", "play").pink().small().busy(busy).off(self.queue.is_some())) { let f = f.clone(); act = Some(Box::new(move |app| { let who = app.friends.who.clone(); app.join_friend(&f, vec![who]) })) }
        }
        if resp.secondary_clicked() && !request { let f = f.clone(); act = Some(Box::new(move |app| app.friend_menu(&f))) }

        let right = bar.room().right() - 10.0;
        let left = round.right() + 12.0;
        let half = if r.width() > 620.0 { r.left() + r.width() * 0.44 } else { right };
        let name = at(left, r.top() + 9.0, half - left - 10.0, 19.0);
        text_in(&p, name, &own(f.shown()), outfit(14.0, 660), c.text);
        let state = if request { ago(f.sent) } else { match f.kind { 0 => "Offline".into(), 1 => "Online".into(), 3 => "In Studio".into(), _ if f.text.is_empty() => "In a game".to_owned(), _ => f.text.clone() } };
        let user = if hide { String::new() } else { format!("@{}", f.name) };
        let color = if f.kind == 2 && !request { c.rose } else { c.dim };
        // A narrow window has no room for a second column, so the state replaces the username there.
        if half < right { text_in(&p, at(left, r.top() + 28.0, half - left - 10.0, 17.0), &user, outfit(12.5, 430), c.dim); text_in(&p, Rect::from_min_max(pos2(half, r.top()), pos2(right, r.bottom())), &state, outfit(13.0, 520), color); }
        else { text_in(&p, at(left, r.top() + 28.0, right - left, 17.0), if request || f.kind > 0 { &state } else { &user }, outfit(12.5, 430), color); }
        act
    }
}
