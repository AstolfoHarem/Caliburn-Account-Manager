//! Every sound is made here, so there are no sound files.
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::{cell::RefCell, collections::HashMap, sync::{Mutex, OnceLock, mpsc}, time::{Duration, Instant}};

#[derive(Clone, Copy, PartialEq)]
enum Kind { Sine, Triangle, Air(f32) }
#[derive(Clone, Copy)]
struct Tone { kind: Kind, from: f32, to: f32, time: f32, volume: f32, delay: f32 }
struct Voice { tone: Tone, at: f32, phase: f32, low: [f32; 4], seed: u32 }

const fn note(from: f32, to: f32, time: f32, volume: f32, delay: f32) -> Tone { Tone { kind: Kind::Sine, from, to, time, volume, delay } }
const fn soft(from: f32, to: f32, time: f32, volume: f32, delay: f32) -> Tone { Tone { kind: Kind::Triangle, from, to, time, volume, delay } }
const fn air(from: f32, to: f32, time: f32, volume: f32, width: f32) -> Tone { Tone { kind: Kind::Air(width), from, to, time, volume, delay: 0.0 } }

/// A note with a quiet higher one, like a small bell.
fn bell(out: &mut Vec<Tone>, from: f32, time: f32, volume: f32, delay: f32, share: f32) {
    out.push(note(from, from, time, volume, delay));
    out.push(note(from * 2.76, from * 2.76, time * 0.5, volume * share, delay));
}

fn recipe(name: &str) -> Vec<Tone> {
    let mut v = Vec::new();
    match name {
        "hover" => v.push(note(1650.0, 1900.0, 0.035, 0.045, 0.0)),
        "press" => v.extend([soft(620.0, 330.0, 0.085, 0.2, 0.0), air(3200.0, 1400.0, 0.03, 0.07, 1.4)]),
        "switch" => v.extend([soft(520.0, 760.0, 0.07, 0.16, 0.0), note(980.0, 980.0, 0.06, 0.07, 0.045)]),
        "tick" => v.push(soft(1250.0, 1050.0, 0.03, 0.09, 0.0)),
        "focus" => v.push(note(780.0, 1080.0, 0.08, 0.07, 0.0)),
        "fold" => v.extend([air(700.0, 1900.0, 0.13, 0.13, 1.4), note(420.0, 560.0, 0.08, 0.08, 0.0)]),
        "slide" => v.extend([air(650.0, 2300.0, 0.16, 0.2, 1.4), soft(500.0, 700.0, 0.1, 0.08, 0.0)]),
        "open" => v.push(air(320.0, 2600.0, 0.24, 0.21, 1.4)),
        "pop" => v.extend([note(340.0, 860.0, 0.11, 0.19, 0.0), note(1320.0, 1320.0, 0.09, 0.04, 0.05)]),
        "close" => v.extend([air(2200.0, 340.0, 0.19, 0.17, 1.4), note(520.0, 260.0, 0.1, 0.07, 0.0)]),
        "delete" => v.extend([soft(300.0, 85.0, 0.19, 0.26, 0.0), air(1500.0, 260.0, 0.17, 0.16, 0.8)]),
        "theme" => for (i, f) in [523.0, 659.0, 784.0, 1047.0].into_iter().enumerate() { bell(&mut v, f, 0.42, 0.085, i as f32 * 0.06, 0.25) },
        "sparkle" => for (i, f) in [1568.0, 2093.0, 2637.0].into_iter().enumerate() { bell(&mut v, f, 0.38, 0.06, i as f32 * 0.045, 0.3) },
        "ok" => { bell(&mut v, 659.0, 0.2, 0.12, 0.0, 0.2); bell(&mut v, 988.0, 0.34, 0.12, 0.085, 0.2) }
        "info" => bell(&mut v, 880.0, 0.32, 0.11, 0.0, 0.25),
        "warn" => v.extend([soft(740.0, 700.0, 0.13, 0.11, 0.0), soft(740.0, 700.0, 0.13, 0.11, 0.12)]),
        "bad" => v.extend([soft(440.0, 415.0, 0.16, 0.14, 0.0), soft(311.0, 277.0, 0.28, 0.14, 0.12)]),
        _ => {}
    }
    v
}

/// From almost nothing to `b`, the way volumes and pitches change evenly for the ear.
fn ramp(a: f32, b: f32, t: f32) -> f32 { a * (b / a).powf(t.clamp(0.0, 1.0)) }

impl Voice {
    /// The next value, or nothing when the sound is over.
    fn next(&mut self, rate: f32) -> Option<f32> {
        let t = self.at - self.tone.delay;
        self.at += 1.0 / rate;
        if t < 0.0 { return Some(0.0) }
        let Tone { kind, from, to, time, volume, .. } = self.tone;
        if t >= time { return None }
        let rise = if let Kind::Air(_) = kind { time * 0.35 } else { 0.004 };
        let gain = if t < rise { ramp(0.0001, volume, t / rise) } else { ramp(volume, 0.0001, (t - rise) / (time - rise)) };
        let pitch = ramp(from, to, t / if let Kind::Air(_) = kind { time } else { time * 0.8 });
        Some(gain * match kind {
            Kind::Sine => { self.phase = (self.phase + pitch / rate).fract(); (self.phase * std::f32::consts::TAU).sin() }
            Kind::Triangle => { self.phase = (self.phase + pitch / rate).fract(); 1.0 - 4.0 * ((self.phase + 0.25).fract() - 0.5).abs() }
            Kind::Air(q) => {
                self.seed ^= self.seed << 13; self.seed ^= self.seed >> 17; self.seed ^= self.seed << 5;
                let x = self.seed as f32 / u32::MAX as f32 * 2.0 - 1.0;
                let w = std::f32::consts::TAU * (pitch / rate).min(0.45);
                let alpha = w.sin() / (2.0 * 10f32.powf(q / 20.0));
                let y = (alpha * x - alpha * self.low[1] + 2.0 * w.cos() * self.low[2] - (1.0 - alpha) * self.low[3]) / (1.0 + alpha);
                self.low = [x, self.low[0], y, self.low[2]];
                y
            }
        })
    }
}

enum Order { Play(&'static str, f32, f32), Volume(f32) }
static ORDERS: OnceLock<Mutex<mpsc::Sender<Order>>> = OnceLock::new();
thread_local!(static LAST: RefCell<(f32, HashMap<&'static str, Instant>)> = RefCell::default());

fn send(order: Order) {
    let orders = ORDERS.get_or_init(|| { let (tx, rx) = mpsc::channel(); std::thread::Builder::new().name("sound".into()).spawn(move || run(rx)).ok(); Mutex::new(tx) });
    if let Ok(tx) = orders.lock() { tx.send(order).ok(); }
}

struct Mixer { voices: Vec<Voice>, volume: f32, level: f32 }
impl Mixer {
    fn next(&mut self, rate: f32) -> f32 {
        let mut sum = 0.0;
        self.voices.retain_mut(|v| match v.next(rate) { Some(x) => { sum += x; true } None => false });
        sum *= self.volume;
        // Keeps many sounds at once from getting too loud.
        let size = sum.abs();
        self.level += (size - self.level) * if size > self.level { 1.0 - (-1.0 / (0.003 * rate)).exp() } else { 1.0 - (-1.0 / (0.25 * rate)).exp() };
        let x = self.level.max(1e-6);
        let kept = if x <= 0.0631 { x } else { 0.0631 + (1.0 - (-1.93 * (x - 0.0631)).exp()) / 1.93 };
        (sum * kept / x * 1.523).clamp(-1.0, 1.0)
    }
}

/// Holds the sound device. It is only open while something plays, so silence costs nothing.
fn run(orders: mpsc::Receiver<Order>) {
    let mixer = std::sync::Arc::new(Mutex::new(Mixer { voices: vec![], volume: 0.55, level: 0.0 }));
    let mut stream: Option<(cpal::Stream, Instant)> = None;
    let mut seed = 0x9e3779b9u32;
    loop {
        let order = if stream.is_some() { orders.recv_timeout(Duration::from_millis(500)) } else { orders.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected) };
        match order {
            Ok(Order::Volume(v)) => { if let Ok(mut m) = mixer.lock() { m.volume = v } }
            Ok(Order::Play(name, pitch, delay)) => {
                if let Ok(mut m) = mixer.lock() {
                    for mut tone in recipe(name) {
                        tone.from *= pitch; tone.to *= pitch; tone.delay += delay;
                        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223) | 1;
                        if m.voices.len() < 48 { m.voices.push(Voice { tone, at: 0.0, phase: 0.0, low: [0.0; 4], seed }) }
                    }
                }
                match &mut stream { Some(s) => s.1 = Instant::now(), None => stream = open(&mixer).map(|s| (s, Instant::now())) }
                if stream.is_none() && let Ok(mut m) = mixer.lock() { m.voices.clear() }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => if stream.as_ref().is_some_and(|s| s.1.elapsed() > Duration::from_secs(4)) && mixer.lock().is_ok_and(|m| m.voices.is_empty()) { stream = None },
            Err(_) => return,
        }
    }
}
fn open(mixer: &std::sync::Arc<Mutex<Mixer>>) -> Option<cpal::Stream> {
    let device = cpal::default_host().default_output_device()?;
    let config = device.default_output_config().ok()?;
    let (rate, channels, mixer) = (config.sample_rate() as f32, config.channels() as usize, mixer.clone());
    if config.sample_format() != cpal::SampleFormat::F32 { return None }
    let stream = device.build_output_stream(config.config(), move |data: &mut [f32], _: &_| {
        let Ok(mut m) = mixer.lock() else { return };
        for frame in data.chunks_mut(channels) { let x = m.next(rate); frame.fill(x) }
    }, |_| {}, None).ok()?;
    stream.play().ok()?;
    Some(stream)
}

/// 0 to 100
pub fn volume(percent: f32) {
    LAST.with(|l| l.borrow_mut().0 = percent);
    if percent > 0.0 || ORDERS.get().is_some() { send(Order::Volume(percent.clamp(0.0, 100.0) / 100.0 * 1.1)) }
}
pub fn play(name: &'static str, pitch: f32) { play_in(name, pitch, 0.0) }
pub fn play_in(name: &'static str, pitch: f32, delay: f32) {
    let now = Instant::now() + Duration::from_secs_f32(delay);
    let early = LAST.with(|l| {
        let mut l = l.borrow_mut();
        if l.0 <= 0.0 { return true }
        let gap = Duration::from_millis(if name == "hover" { 70 } else { 40 });
        let early = l.1.get(name).is_some_and(|t| now.saturating_duration_since(*t) < gap);
        if !early { l.1.insert(name, now); }
        early
    });
    if !early { let x = now.elapsed().subsec_nanos() ^ std::process::id(); send(Order::Play(name, pitch * (0.98 + 0.04 * ((x.wrapping_mul(2654435761)) as f32 / u32::MAX as f32)), delay)) }
}

#[cfg(test)]
#[test]
fn every_sound_is_heard_and_ends() {
    for name in ["hover", "press", "switch", "tick", "focus", "fold", "slide", "open", "pop", "close", "delete", "theme", "sparkle", "ok", "info", "warn", "bad"] {
        let mut mixer = Mixer { voices: recipe(name).into_iter().map(|tone| Voice { tone, at: 0.0, phase: 0.0, low: [0.0; 4], seed: 77 }).collect(), volume: 0.55, level: 0.0 };
        let mut peak = 0f32;
        for _ in 0..48_000 { let x = mixer.next(48_000.0); assert!(x.is_finite()); peak = peak.max(x.abs()) }
        assert!(peak > 0.01 && peak < 0.9, "{name}: {peak}");
        assert!(mixer.voices.is_empty(), "{name} never ends");
    }
}
