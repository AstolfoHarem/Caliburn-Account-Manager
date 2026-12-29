//! How the code below the window talks to it: events, notifications and questions.
use super::tools::{lock, new_id};
use super::{Fail, Out, log, settings};
use md5::{Digest, Md5};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, mpsc};

type Sink = Arc<dyn Fn(&str, Value) + Send + Sync>;

static SINK: Mutex<Option<Sink>> = Mutex::new(None);
static QUESTIONS: Mutex<Option<HashMap<String, mpsc::Sender<Option<String>>>>> = Mutex::new(None);

/// From now on every event goes there. It may come from any thread.
pub fn connect(sink: impl Fn(&str, Value) + Send + Sync + 'static) { *lock(&SINK) = Some(Arc::new(sink)) }

pub fn push(event: &str, data: Value) {
    let sink = lock(&SINK).clone();
    if let Some(sink) = sink { sink(event, data) }
}

pub fn toast(kind: &str, text: &str, title: Option<&str>) { push("toast", json!({ "kind": kind, "text": text, "title": title })) }
pub fn good(text: &str) { toast("ok", text, None) }
pub fn info(text: &str) { toast("info", text, None) }
pub fn warn(text: &str) { toast("warn", text, None) }
pub fn bad(text: &str) { toast("bad", text, None) }

/// A yes/no question.
pub struct Question<'a> {
    pub title: &'a str,
    pub text: &'a str,
    pub yes: &'a str,
    pub no: &'a str,
    /// Offers "Don't show again".
    pub remember: bool,
    /// Whether a remembered "no" counts too.
    pub remember_no: bool,
    pub danger: bool,
    pub icon: Option<&'a str>,
}

impl Default for Question<'_> {
    fn default() -> Self { Question { title: "", text: "", yes: "Yes", no: "No", remember: true, remember_no: true, danger: false, icon: None } }
}

pub fn ask(question: Question) -> bool {
    let Question { title, text, yes, no, remember, remember_no, danger, icon } = question;
    let key: String = Md5::digest(format!("{title}.{text}")).iter().map(|byte| format!("{byte:02X}")).collect(); // same names the original used

    if remember && settings::has("Prompts", &key) { return settings::on("Prompts", &key) }

    let answer = prompt(json!({ "title": title, "text": text, "yes": yes, "no": no, "remember": remember, "danger": danger, "icon": icon })).unwrap_or_default();
    let accepted = answer.trim_end_matches('!') == "yes";

    if remember && answer.ends_with('!') && (accepted || remember_no) { settings::set("Prompts", &key, if accepted { "true" } else { "false" }) }
    accepted
}

/// Shows a question and waits for its answer: yes, no, or one of them with ! behind it when it should be remembered.
pub fn prompt(data: Value) -> Option<String> {
    if lock(&SINK).is_none() { return None }

    let key = new_id();
    let (send, answer) = mpsc::channel();
    lock(&QUESTIONS).get_or_insert_default().insert(key.clone(), send);
    push("prompt", json!({ "key": key, "name": "ask", "data": data }));
    answer.recv().ok().flatten()
}

/// What the user answered to the question with this key.
pub fn answer(key: &str, value: Option<String>) {
    let question = lock(&QUESTIONS).as_mut().and_then(|open| open.remove(key));
    if let Some(question) = question { let _ = question.send(value); }
}

/// Runs something in the background and logs it if it fails.
pub fn background(name: &str, work: impl FnOnce() -> Out + Send + 'static) {
    let name = name.to_string();
    std::thread::spawn(move || match guarded(work) {
        Ok(()) | Err(Fail::Cancelled) => {}
        Err(Fail::Problem(text)) => bad(&text),
        Err(error) => log::error(&name, &error),
    });
}

/// Turns a crash inside the work into an error.
pub fn guarded<T>(work: impl FnOnce() -> Out<T>) -> Out<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or_else(|panic| {
        let text = panic.downcast_ref::<String>().cloned().or_else(|| panic.downcast_ref::<&str>().map(|text| text.to_string()));
        Err(Fail::Error(text.unwrap_or_else(|| "It stopped without a reason".into())))
    })
}

pub fn plural(count: usize, word: &str) -> String { format!("{count} {word}{}", if count == 1 { "" } else { "s" }) }
