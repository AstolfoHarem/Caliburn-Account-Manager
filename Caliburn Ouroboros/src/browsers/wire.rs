//! A connection to a browser: numbered requests, their answers, and events, all as JSON. DevTools and WebDriver BiDi both work this way.
use crate::core::{Fail, Out};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tungstenite::{Message, WebSocket, protocol::{Role, WebSocketConfig}};

pub fn broken<T>(text: impl std::fmt::Display) -> Out<T> { Err(Fail::Error(text.to_string())) }
pub fn fail(error: impl std::fmt::Display) -> Fail { Fail::Error(error.to_string()) }
/// The text of a failure, for the log.
pub fn reason(fail: &Fail) -> String { match fail { Fail::Problem(text) | Fail::Error(text) => text.clone(), Fail::Cancelled => "stopped".into() } }
/// A lock that still works after another thread failed while holding it.
pub fn lock<T: ?Sized>(gate: &Mutex<T>) -> std::sync::MutexGuard<'_, T> { gate.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) }

type Send_ = Box<dyn Fn(&str) -> bool + Send + Sync>;
type Hear = Box<dyn Fn(&Wire, &Value) + Send + Sync>;

pub struct Wire { send: Send_, hear: Hear, waiting: Mutex<HashMap<u64, Sender<Value>>>, last: AtomicU64, ended: AtomicBool }

impl Wire {
    /// `send` returns false when the other side is gone. `hear` gets every event, on the thread that reads, so it must not wait for an answer.
    pub fn new(send: impl Fn(&str) -> bool + Send + Sync + 'static, hear: impl Fn(&Wire, &Value) + Send + Sync + 'static) -> Arc<Wire> {
        Arc::new(Wire { send: Box::new(send), hear: Box::new(hear), waiting: Mutex::default(), last: AtomicU64::new(0), ended: AtomicBool::new(false) })
    }

    pub fn ended(&self) -> bool { self.ended.load(Ordering::SeqCst) }

    /// Sends without waiting for the answer.
    pub fn tell(&self, session: Option<&str>, method: &str, params: Value) -> u64 {
        let id = self.last.fetch_add(1, Ordering::Relaxed) + 1;
        self.write(id, session, method, params);
        id
    }

    fn write(&self, id: u64, session: Option<&str>, method: &str, params: Value) -> bool {
        let mut message = json!({ "id": id, "method": method, "params": params });
        if let Some(session) = session { message["sessionId"] = session.into(); }
        !self.ended() && (self.send)(&message.to_string())
    }

    pub fn ask(&self, session: Option<&str>, method: &str, params: Value, seconds: u64) -> Out<Value> {
        let id = self.last.fetch_add(1, Ordering::Relaxed) + 1;
        let (sender, answer) = channel();
        lock(&self.waiting).insert(id, sender);

        let sent = self.write(id, session, method, params);
        let answer = if sent { answer.recv_timeout(Duration::from_secs(seconds)) } else { Err(RecvTimeoutError::Disconnected) };
        lock(&self.waiting).remove(&id);

        let mut answer = match answer {
            Ok(answer) => answer,
            Err(RecvTimeoutError::Timeout) => return broken(format!("no answer to {method}")),
            Err(RecvTimeoutError::Disconnected) => return broken("the browser is closed"),
        };

        match &answer["error"] {
            Value::Null => Ok(answer["result"].take()),
            Value::String(kind) => broken(format!("{method}: {kind} {}", answer["message"].as_str().unwrap_or_default())),
            error => broken(format!("{method}: {}", error["message"].as_str().unwrap_or("refused"))),
        }
    }

    /// Takes one message from the other side.
    pub fn receive(&self, text: &str) {
        let Ok(message) = serde_json::from_str::<Value>(text) else { return };
        match message["id"].as_u64() {
            Some(id) => { let waiting = lock(&self.waiting).remove(&id); if let Some(waiting) = waiting { let _ = waiting.send(message); } }
            None => (self.hear)(self, &message),
        }
    }

    /// The other side is gone: everyone who still waits stops waiting.
    pub fn end(&self) {
        self.ended.store(true, Ordering::SeqCst);
        lock(&self.waiting).clear();
    }
}

/// One TCP connection for two threads: one reads, all write. Whole messages are written at once, so they never mix.
struct Line { read: TcpStream, write: Arc<Mutex<TcpStream>> }
impl Read for Line { fn read(&mut self, part: &mut [u8]) -> std::io::Result<usize> { self.read.read(part) } }
impl Write for Line {
    fn write(&mut self, part: &[u8]) -> std::io::Result<usize> { lock(&self.write).write_all(part).map(|_| part.len()) }
    fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
}
impl Line { fn again(&self) -> std::io::Result<Line> { Ok(Line { read: self.read.try_clone()?, write: self.write.clone() }) } }

/// Connects to a browser on this PC. `gone` runs once the connection has ended.
pub fn connect(port: u16, path: &str, hear: impl Fn(&Wire, &Value) + Send + Sync + 'static, gone: impl FnOnce() + Send + 'static) -> Out<Arc<Wire>> {
    let stream = TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], port)), Duration::from_secs(5)).map_err(fail)?;
    stream.set_nodelay(true).map_err(fail)?;
    stream.set_read_timeout(Some(Duration::from_secs(20))).map_err(fail)?;

    let line = Line { write: Arc::new(Mutex::new(stream.try_clone().map_err(fail)?)), read: stream };
    let config = WebSocketConfig::default().max_message_size(Some(256 << 20)).max_frame_size(Some(256 << 20));
    let writer = line.again().map_err(fail)?;
    let (mut reader, _) = tungstenite::client::client_with_config(format!("ws://127.0.0.1:{port}{path}"), line, Some(config)).map_err(fail)?;
    reader.get_ref().read.set_read_timeout(None).map_err(fail)?;

    let writer = Mutex::new(WebSocket::from_raw_socket(writer, Role::Client, None));
    let wire = Wire::new(move |text| lock(&writer).send(Message::text(text)).is_ok(), hear);

    let listening = wire.clone();
    std::thread::spawn(move || {
        loop {
            match reader.read() {
                Ok(Message::Text(text)) => listening.receive(text.as_str()),
                Ok(Message::Close(_)) | Err(_) => break,
                Ok(_) => {}
            }
        }
        listening.end();
        gone();
    });

    Ok(wire)
}
