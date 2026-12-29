//! The NopeCHA helper of the original manager. It does nothing until the user enters their own key, and only marks the answer
//! unless "solve automatically" is on. The service receives the key and the picture of the task.
use super::devtools::{Page, evaluate};
use super::wire::{Wire, fail, lock, reason};
use super::address;
use crate::core::{Out, log, settings};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const SERVICE: &str = "https://api.nopecha.com/";
const NAMES: [&str; 3] = ["CaptchaFrame", "CaptchaFrame2", "game-core-frame"];

pub fn key() -> String { settings::get("General", "NopechaKey").trim().to_string() }

/// A frame of another site. The browser gives it a session of its own.
#[derive(Clone)]
struct Foreign { session: String, frame: String, parent: Option<String> }

#[derive(Default)]
pub struct Frames(Mutex<Vec<Foreign>>);

fn follow() -> Value { json!({ "autoAttach": true, "waitForDebuggerOnStart": false, "flatten": true, "filter": [{ "type": "iframe" }] }) }

impl Frames {
    pub fn start(&self, page: &Page) -> Out { page.ask("Target.setAutoAttach", follow(), 30).map(|_| ()) }

    /// Runs on the thread that reads, so nothing here waits.
    pub fn attached(&self, wire: &Wire, session: &str, target: &Value) {
        if target["type"] != "iframe" { return; }
        lock(&self.0).push(Foreign { session: session.into(), frame: target["targetId"].as_str().unwrap_or_default().into(), parent: target["parentFrameId"].as_str().map(str::to_string) });
        wire.tell(Some(session), "Target.setAutoAttach", follow());
    }

    pub fn hear(&self, event: &Value) {
        if event["method"] == "Target.detachedFromTarget" { lock(&self.0).retain(|frame| event["params"]["sessionId"] != frame.session.as_str()); }
    }
}

/// One frame of the page, wherever it lives.
struct Frame<'a> { page: &'a Page, foreign: &'a [Foreign], session: Option<String>, id: String }

/// All frames with their names, as (session, id, name).
fn frames(page: &Page, foreign: &[Foreign]) -> Vec<(Option<String>, String, String)> {
    fn walk(tree: &Value, session: &Option<String>, list: &mut Vec<(Option<String>, String, String)>) {
        let frame = &tree["frame"];
        list.push((session.clone(), frame["id"].as_str().unwrap_or_default().into(), frame["name"].as_str().unwrap_or_default().into()));
        for child in tree["childFrames"].as_array().into_iter().flatten() { walk(child, session, list); }
    }

    let mut list = vec![];
    for session in std::iter::once(page.session.clone()).chain(foreign.iter().map(|frame| Some(frame.session.clone()))) {
        if let Ok(answer) = page.wire.ask(session.as_deref(), "Page.getFrameTree", json!({}), 10) { walk(&answer["frameTree"], &session, &mut list); }
    }
    list
}

const FIND: &str = r#"const root='//*[@id="root"]/div/div[1]',css=s=>document.querySelector(s),path=p=>document.evaluate(p,document,null,9,null).singleNodeValue;"#;
const START: &str = "css('#home_children_button')||path(root+'/button')||css('#wrong_children_button')";
const TASK: &str = r#"const picture=css('#game_challengeItem_image')||path(root+'/div/div[3]/div/button[1]'),question=path('//*[@id="game_children_text"]/h2')||path(root+'/div/div[1]/h2');
if(!picture||!question)return null;
let source=picture.src||'';
if(!source){const m=(picture.style.backgroundImage||'').match(/"(.+?)"/);if(m)source=await fetch(m[1]).then(r=>r.blob()).then(b=>new Promise(done=>{const f=new FileReader;f.onload=()=>done(f.result);f.readAsDataURL(b)}))}
return {task:question.textContent,source}"#;

impl Frame<'_> {
    fn ask(&self, method: &str, params: Value) -> Out<Value> { self.page.wire.ask(self.session.as_deref(), method, params, 30) }

    /// Runs a function body in the frame, apart from the scripts of the page. Returns the whole answer.
    fn run(&self, body: &str, by_value: bool) -> Out<Value> {
        let world = self.ask("Page.createIsolatedWorld", json!({ "frameId": self.id, "worldName": "caliburn" }))?;
        let mut params = evaluate(&format!("(async()=>{{{FIND}{body}}})()"));
        params["contextId"] = world["executionContextId"].clone();
        params["returnByValue"] = by_value.into();
        Ok(self.ask("Runtime.evaluate", params)?["result"].take())
    }

    /// Clicks an element with the mouse. False when it is not there.
    fn click(&self, element: &str) -> Out<bool> {
        let found = self.run(&format!("return {element}"), false)?;
        let Some(object) = found["objectId"].as_str() else { return Ok(false) };

        self.ask("DOM.scrollIntoViewIfNeeded", json!({ "objectId": object }))?;
        let quads = self.ask("DOM.getContentQuads", json!({ "objectId": object }))?;
        let Some((mut x, mut y)) = middle(&quads["quads"][0]) else { return Ok(false) };

        // Positions count from the corner of the frame's own process, so the frames around it are added.
        let mut session = self.session.clone();
        while let Some(inside) = self.foreign.iter().find(|frame| Some(&frame.session) == session.as_ref()) {
            let all = frames(self.page, self.foreign);
            let parent = all.iter().find(|(owner, id, _)| Some(id) == inside.parent.as_ref() && *owner != session).map(|(owner, ..)| owner.clone());
            session = parent.unwrap_or_else(|| self.page.session.clone());

            let owner = self.page.wire.ask(session.as_deref(), "DOM.getFrameOwner", json!({ "frameId": inside.frame }), 30)?;
            let area = self.page.wire.ask(session.as_deref(), "DOM.getBoxModel", json!({ "backendNodeId": owner["backendNodeId"] }), 30)?;
            let corner = &area["model"]["content"];
            x += corner[0].as_f64().unwrap_or(0.0);
            y += corner[1].as_f64().unwrap_or(0.0);
        }

        for (kind, button, count) in [("mouseMoved", "none", 0), ("mousePressed", "left", 1), ("mouseReleased", "left", 1)] {
            self.page.ask("Input.dispatchMouseEvent", json!({ "type": kind, "x": x, "y": y, "button": button, "clickCount": count }), 30)?;
        }
        Ok(true)
    }
}

fn middle(quad: &Value) -> Option<(f64, f64)> {
    let points: Vec<f64> = quad.as_array()?.iter().filter_map(Value::as_f64).collect();
    (points.len() == 8).then(|| (points.iter().step_by(2).sum::<f64>() / 4.0, points.iter().skip(1).step_by(2).sum::<f64>() / 4.0))
}

/// What was already asked and marked in one frame.
#[derive(Default)]
struct Known { sent: HashMap<String, String>, solved: HashSet<String> }

/// Looks after the page until it closes.
pub fn watch(frames_of: Arc<Frames>, page: Arc<Page>) {
    std::thread::spawn(move || {
        let mut known: HashMap<String, Known> = HashMap::new();
        while !page.closed() {
            std::thread::sleep(Duration::from_millis(500));
            let foreign = lock(&frames_of.0).clone();
            for (session, id, name) in frames(&page, &foreign) {
                if !NAMES.contains(&name.as_str()) { continue; }
                let known = known.entry(id.clone()).or_default();
                let _ = step(&Frame { page: &page, foreign: &foreign, session, id }, known); // a failure only means that the frame was changing
            }
        }
    });
}

fn step(frame: &Frame, known: &mut Known) -> Out {
    frame.click(START)?;

    let data = &mut frame.run(TASK, true)?["value"];
    let (task, source) = (data["task"].as_str().unwrap_or_default(), data["source"].as_str().unwrap_or_default());
    let Some((_, picture)) = source.split_once(',') else { return Ok(()) };
    if task.is_empty() || known.solved.contains(source) { return Ok(()); }

    let Some(id) = known.sent.get(source) else {
        match send(task, picture) {
            Ok(reply) => match reply["data"].as_str().filter(|_| reply["error"].is_null()) {
                Some(id) => { known.sent.insert(source.into(), id.into()); }
                None => log::warn(&format!("NopeCHA answered: {}", reply["message"].as_str().map_or_else(|| reply["error"].to_string(), str::to_string))),
            },
            Err(error) => offline(&error),
        }
        std::thread::sleep(Duration::from_millis(500));
        return Ok(());
    };

    let answer = match fetch(id) { Ok(answer) => answer, Err(error) => { offline(&error); return Ok(()); } };
    let (Some(data), true) = (answer["data"].as_array(), answer["error"].is_null()) else { return Ok(()) };

    let index = data.iter().position(|value| value == true).map_or(0, |index| index + 1);
    let correct = format!(r#"path('//*[@id="image{index}"]/a')||path(root+'/div/div[3]/div/button[{index}]')"#);
    let marked = frame.run(&format!("const e={correct};if(!e)return'';e.style.backgroundColor='#00ff00';e.style.opacity='.6';return'1'"), true)?;
    if marked["value"] != "1" { return Ok(()); }
    if settings::on("General", "NopechaAutoSolve") { frame.click(&correct)?; }

    known.solved.insert(source.into());
    std::thread::sleep(Duration::from_millis(1800));
    Ok(())
}

fn offline(error: &crate::core::Fail) { log::warn(&format!("NopeCHA: {}", reason(error))); std::thread::sleep(Duration::from_secs(3)); }

fn client() -> ureq::Agent { ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(100))).http_status_as_error(false).build().new_agent() }

fn send(task: &str, picture: &str) -> Out<Value> {
    let body = json!({ "key": key(), "type": "funcaptcha", "task": task, "image_data": [picture] }).to_string();
    let text = client().post(address(SERVICE)).header("Content-Type", "application/json; charset=utf-8").send(body).map_err(fail)?.body_mut().read_to_string().map_err(fail)?;
    serde_json::from_str(&text).map_err(fail)
}

fn fetch(id: &str) -> Out<Value> {
    let text = client().get(address(SERVICE)).query("key", key()).query("id", id).call().map_err(fail)?.body_mut().read_to_string().map_err(fail)?;
    serde_json::from_str(&text).map_err(fail)
}
