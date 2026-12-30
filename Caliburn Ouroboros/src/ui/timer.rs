//! The close timer: closes Roblox at a set time.
use super::{app::*, kit::*, layers::{Dialog, Form, Toast, col_label, names_in}, menu::{BIG, Menu, Opt}, paint::*};
use crate::core::closing;
use serde_json::{Value, json};
use std::rc::Rc;

/// The one that is running. Without accounts it is about every Roblox.
#[derive(Clone, PartialEq, Debug)]
pub struct Timer { at: i64, ids: Vec<String>, off: bool }

const NOTICE: &str = "close timer";
fn span(minutes: i64) -> String { match (minutes / 60, minutes % 60) { (0, m) => format!("{m} min"), (h, 0) => format!("{h} h"), (h, m) => format!("{h} h {m} min") } }
fn now() -> i64 { crate::core::tools::now() }
fn left(at: i64) -> String { let seconds = ((at - now()).max(0) + 999) / 1000; if seconds < 60 { format!("{seconds} s") } else { span((seconds + 59) / 60) } }
fn closes(at: i64, off: bool) -> String { format!("Roblox closes at {}{}", closing::shown(at), if off { ", then the PC turns off" } else { "" }) }

/// When it is over with what is in the form.
fn goal(form: &Form) -> Option<i64> { if form.get("way") == "at" { closing::clock(form.get("clock")).map(|(hour, minute)| closing::next(hour, minute)) } else { closing::minutes(form.get("in")).map(|minutes| now() + minutes * 60_000) } }
fn time(hour: u32, minute: u32) -> String { format!("{hour:02}:{minute:02}") }

fn spans() -> Vec<Opt> { [30, 60, 120, 180, 240, 300, 360, 480, 600, 720].into_iter().map(|m| Opt::new(span(m), "clock").value(span(m))).collect() }
/// The full hours, the next one first.
fn clocks() -> Vec<Opt> {
    let first = closing::clock(&closing::shown(now())).map_or(0, |now| now.0 + 1);
    (first..first + 24).map(|hour| time(hour % 24, 0)).map(|text| Opt::new(text.clone(), "clock").value(text)).collect()
}
fn typed_span(text: &str) -> Option<Opt> { closing::minutes(text).map(|m| Opt::new(span(m), "clock").value(span(m))) }
fn typed_clock(text: &str) -> Option<Opt> { closing::clock(text).map(|(h, m)| Opt::new(time(h, m), "clock").value(time(h, m))) }

impl App {
    pub fn timer_news(&mut self, data: &Value) {
        self.timer = data["at"].as_i64().map(|at| Timer { at, ids: list(&data["ids"]).iter().filter_map(|id| id.as_str().map(str::to_owned)).collect(), off: flag(data, "off") });
        match &self.timer {
            Some(timer) if flag(data, "soon") => { let text = closes(timer.at, timer.off); self.toast(Toast::new("warn", text).title("Close timer").id(NOTICE).stay().button("Stop timer", "x", true, App::stop_timer)) }
            _ => self.toast_leave(NOTICE),
        }
    }
    fn stop_timer(&mut self) { self.toast_leave(NOTICE); self.call_ok("timer.stop", json!({}), "Close timer stopped") }

    /// The button above the open windows. It shows the time that is left.
    pub fn timer_button(&mut self) -> Btn {
        let Some(timer) = &self.timer else { return Btn::new("Timer", "clock").tip("Close Roblox later") };
        let ahead = (timer.at - now()).max(0);
        self.ctx.request_repaint_after_secs(if ahead > 60_000 { (ahead % 60_000) as f32 / 1000.0 + 0.05 } else { 1.0 });
        Btn::new(left(timer.at), "clock").pink().tip(closes(timer.at, timer.off))
    }

    /// For these accounts, or for the running one when there are none.
    pub fn close_timer(&mut self, accounts: Option<Vec<Rc<Account>>>) {
        let running = self.timer.clone();
        let own = accounts.is_some();
        let picked = accounts.unwrap_or_else(|| match &running { Some(timer) if !timer.ids.is_empty() => self.accounts.iter().filter(|a| timer.ids.contains(&a.id)).cloned().collect(), _ => self.targets() });
        let some = own || running.as_ref().is_some_and(|timer| !timer.ids.is_empty());
        let (ids, names) = (App::ids(&picked), self.shown_names(&picked));
        let replaces = running.as_ref().filter(|timer| own && timer.ids != ids).map(|timer| closing::shown(timer.at));

        let mut d = Dialog::new("Close timer", "Roblox").value("way", if running.is_some() { "at" } else { "in" }).value("in", span(60)).value("clock", running.as_ref().map_or_else(|| clocks()[0].value.clone(), |timer| closing::shown(timer.at))).value("who", if some { "some" } else { "all" });
        if let Some(at) = replaces { d = d.warn(format!("Replaces the timer at {at}")) }
        d = d.part(|app, col, form| {
            let r = col.next(40.0);
            let at = form.get("way") == "at";
            if let Some(i) = seg(col.ui, r, form.id("way"), &[("Close in", ""), ("Close at", "")], at as usize, Tabs::Wide) { form.set("way", ["in", "at"][i]) }
            let at = form.get("way") == "at";
            let name = if at { "clock" } else { "in" };
            let r = col.next(40.0);
            let value = form.get(name).to_owned();
            let known = value.clone();
            app.dd(col.ui, r, form.id(name), "clock", &value, BIG, move |app| {
                let value = app.dialog.as_ref().map_or(known.clone(), |d| d.form.get(name).to_owned());
                Menu { search: Some(true), text: Some(value.clone()), same: Some(if at { Rc::new(typed_clock) } else { Rc::new(typed_span) }), ..Menu::new(if at { clocks() } else { spans() }, value, move |app, o| if let Some(d) = &mut app.dialog { d.form.set(name, o.value.clone()) }) }
            });
            if let Some(goal) = goal(form) {
                let r = col.next(18.0);
                let text = if at { format!("Closes in {}", left(goal)) } else { format!("Closes at {}", closing::shown(goal)) };
                text_in(col.ui.painter(), r, &text, outfit(13.0, 500), pal().rose);
                col.ui.ctx().request_repaint_after_secs(5.0)
            }
        });
        let count = ids.len();
        d = d.part(move |_, col, form| {
            col_label(col, "Accounts");
            let r = col.next(40.0);
            let some = form.get("who") == "some";
            let options = [("All accounts", "users"), ("Selected", "check")];
            if let Some(i) = seg(col.ui, r, form.id("who"), &options[..if count > 0 { 2 } else { 1 }], some as usize, Tabs::Wide) { form.set("who", ["all", "some"][i]) }
            if form.get("who") == "some" { names_in(col, &names) }
        }).check("off", "Turn off PC", running.as_ref().is_some_and(|timer| timer.off));
        if running.is_some() { d = d.extra_danger("Stop timer", "x", |app| { app.close_dialog(); app.stop_timer() }) }
        let d = d.submit(if running.is_some() { "Save" } else { "Start" }, move |app, form| {
            let Some(at) = goal(form) else { return app.form_error("Pick a time") };
            let (ids, off) = (if form.get("who") == "some" { ids.clone() } else { vec![] }, form.yes("off"));
            app.form_call("timer.set", json!({"at": at, "ids": ids, "off": off}), move |app, _| {
                // A short one says it by itself.
                if at - now() > 60_000 { app.ok(closes(at, off)) }
            })
        });
        self.modal(d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times() {
        assert_eq!([1, 59, 60, 61, 150, 1440].map(span), ["1 min", "59 min", "1 h", "1 h 1 min", "2 h 30 min", "24 h"]);
        for option in spans() { assert_eq!(closing::minutes(&option.value).map(span), Some(option.value.clone()), "what is picked can be read again") }
        let all = clocks();
        assert_eq!(all.len(), 24);
        assert!(all.iter().all(|option| closing::clock(&option.value).is_some_and(|(_, minute)| minute == 0)));
        assert_eq!((typed_span("90").unwrap().value, typed_clock("6 pm").unwrap().value), ("1 h 30 min".to_owned(), "18:00".to_owned()));
        assert!(typed_span("soon").is_none() && typed_clock("25").is_none());

        let mut form = Form::default();
        for (name, value) in [("way", "in"), ("in", "2 h"), ("clock", "06:00")] { form.set(name, value) }
        let ahead = goal(&form).unwrap() - now();
        assert!((7_199_000..=7_200_000).contains(&ahead), "{ahead}");
        form.set("way", "at");
        assert_eq!(closing::shown(goal(&form).unwrap()), "06:00");
        assert_eq!(left(now() + 7_199_500), "2 h");
        assert!(["45 s", "44 s"].contains(&left(now() + 44_900).as_str()));
    }
}
