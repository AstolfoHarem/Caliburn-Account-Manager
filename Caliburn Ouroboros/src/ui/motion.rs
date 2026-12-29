//! Movement: springs, short animations and the slow ones that never stop.
use egui::{Context, Id};
use std::{cell::RefCell, collections::HashMap, time::Duration};

#[derive(Default)]
struct Motion { now: f64, step: f64, still: bool, busy: bool, turning: bool, asleep: bool, values: HashMap<Id, Value>, starts: HashMap<Id, f64> }
struct Value { x: f32, v: f32, seen: f64 }
thread_local!(static MOTION: RefCell<Motion> = RefCell::default());
fn motion<R>(f: impl FnOnce(&mut Motion) -> R) -> R { MOTION.with(|m| f(&mut m.borrow_mut())) }

/// At the start of every picture. `still` = animations are off, `waited` = how long this picture had to wait for the screen.
pub fn begin(ctx: &Context, still: bool, asleep: bool, waited: f64) {
    let now = ctx.input(|i| i.time) + waited;
    motion(|m| {
        // After a pause the first step is short, so nothing jumps.
        m.step = if m.busy { (now - m.now).clamp(0.0, 0.06) } else { (now - m.now).clamp(0.0, 0.012) };
        m.now = now;
        m.still = still;
        m.asleep = asleep;
        (m.busy, m.turning) = (false, false);
        if m.values.len() > 1500 { m.values.retain(|_, v| now - v.seen < 3.0) }
        m.starts.retain(|_, t| now - *t < 20.0);
    })
}
pub fn end(ctx: &Context) { if motion(|m| (m.busy || m.turning) && !m.asleep) { ctx.request_repaint() } }
/// Whether nothing but small things that turn moved in the last picture.
pub fn calm() -> bool { motion(|m| m.turning && !m.busy) }
/// Something that draws its own movement.
pub fn keep() { motion(|m| m.busy = true) }
pub fn now() -> f64 { motion(|m| m.now) }
/// The time goes on while the window is minimized and nothing is drawn.
pub fn pass_time(now: f64) { motion(|m| m.now = m.now.max(now)) }
pub fn still() -> bool { motion(|m| m.still) }
/// Whether nobody can see the window.
pub fn asleep() -> bool { motion(|m| m.asleep) }

fn spring_with(id: Id, start: Option<f32>, target: f32, speed: f32, damping: f32) -> f32 {
    motion(|m| {
        let (now, step, still) = (m.now, m.step, m.still);
        let value = m.values.entry(id).or_insert(Value { x: start.unwrap_or(target), v: 0.0, seen: now });
        if still || now - value.seen > 0.5 && start.is_none() { value.x = target; value.v = 0.0 }
        value.seen = now;
        let n = (step / 0.004).ceil().max(1.0);
        let dt = (step / n) as f32;
        for _ in 0..n as usize { value.v += (speed * speed * (target - value.x) - 2.0 * damping * speed * value.v) * dt; value.x += value.v * dt }
        let size = target.abs().max(1.0);
        if (value.x - target).abs() < 0.0008 * size && value.v.abs() < 0.02 * size { value.x = target; value.v = 0.0 } else { m.busy = true }
        value.x
    })
}
/// Bouncy, for presses and hovers.
pub fn spring(id: Id, target: f32) -> f32 { spring_with(id, None, target, 24.0, 0.5) }
/// Bouncy, starting somewhere else the first time.
pub fn spring_from(id: Id, start: f32, target: f32) -> f32 { spring_with(id, Some(start), target, 24.0, 0.5) }
/// Almost no bounce, for things that move a long way.
pub fn soft(id: Id, target: f32) -> f32 { spring_with(id, None, target, 19.0, 0.8) }
pub fn soft_from(id: Id, start: f32, target: f32) -> f32 { spring_with(id, Some(start), target, 19.0, 0.8) }
/// Puts a value somewhere without an animation.
pub fn put(id: Id, x: f32) { motion(|m| { let now = m.now; m.values.insert(id, Value { x, v: 0.0, seen: now }); }) }
/// Even steps, for colours.
pub fn glide(id: Id, target: f32, seconds: f32) -> f32 {
    motion(|m| {
        let (now, step, still) = (m.now, m.step as f32, m.still);
        let value = m.values.entry(id).or_insert(Value { x: target, v: 0.0, seen: now });
        if still || now - value.seen > 0.5 { value.x = target }
        value.seen = now;
        let reach = step / seconds;
        if (target - value.x).abs() <= reach { value.x = target } else { value.x += reach.copysign(target - value.x); m.busy = true }
        value.x
    })
}
pub fn on(id: Id, yes: bool) -> f32 { glide(id, yes as u8 as f32, 0.16) }

/// Starts a short animation, now or a moment later.
pub fn start(id: Id) { start_in(id, 0.0) }
pub fn start_in(id: Id, delay: f64) { motion(|m| { if !m.still { let t = m.now + delay; m.starts.insert(id, t); m.busy = true } }) }
/// How far a started animation is: 0 to 1, and 1 when it is over or never ran.
pub fn part(id: Id, seconds: f32) -> f32 {
    motion(|m| {
        let Some(t) = m.starts.get(&id) else { return 1.0 };
        let t = ((m.now - t) as f32 / seconds).clamp(0.0, 1.0);
        if m.still { return 1.0 }
        if t < 1.0 { m.busy = true }
        t
    })
}
/// Whether something was started that long ago, or never. Nothing moves meanwhile.
pub fn over(id: Id, seconds: f64) -> bool { motion(|m| m.still || m.starts.get(&id).is_none_or(|t| m.now - t >= seconds)) }
pub fn running(id: Id, seconds: f32) -> bool { part(id, seconds) < 1.0 }
pub fn stop(id: Id) { motion(|m| { m.starts.remove(&id); }) }

/// Asks for the next picture in so many seconds. egui comes one screen picture early on its own, which would double the work here.
pub fn wake(ctx: &Context, seconds: f64) { ctx.request_repaint_after(Duration::from_secs_f64(seconds.max(0.002) + ctx.input(|i| i.predicted_dt) as f64)) }

/// A movement that never stops, in a few steps a second. That looks the same and costs far less than running at the speed of the screen.
/// Returns 0 to 1 and back, soft at both ends.
pub fn drift(ctx: &Context, period: f64, delay: f64, step: f64) -> f32 {
    let (now, still, asleep) = motion(|m| (m.now, m.still, m.asleep));
    if still || asleep { return 0.0 }
    let count = (now / step).floor();
    wake(ctx, (count + 1.0) * step - now);
    let phase = ((count * step + delay) / period).rem_euclid(1.0) as f32;
    let x = 1.0 - (2.0 * phase - 1.0).abs();
    x * x * (3.0 - 2.0 * x)
}
/// Something small that turns or pulses while work is going on, which can take minutes. Returns 0 to 1.
pub fn cycle(period: f64) -> f32 { motion(|m| if m.still { 0.0 } else { m.turning = true; (m.now / period).rem_euclid(1.0) as f32 }) }

fn table(points: &[(f32, f32)], t: f32) -> f32 {
    let i = points.partition_point(|p| p.0 < t);
    if i == 0 { return points[0].1 }
    if i == points.len() { return points[i - 1].1 }
    let (a, b) = (points[i - 1], points[i]);
    a.1 + (b.1 - a.1) * (t - a.0) / (b.0 - a.0)
}
/// The curves of the first version, point by point.
pub fn bounce(t: f32) -> f32 {
    table(&[(0.0, 0.0), (0.0105, 0.009), (0.021, 0.035), (0.044, 0.141), (0.067, 0.281), (0.129, 0.723), (0.167, 0.938), (0.186, 1.017), (0.205, 1.077), (0.224, 1.121), (0.243, 1.149), (0.257, 1.159), (0.271, 1.163), (0.285, 1.161), (0.299, 1.154), (0.328, 1.129), (0.396, 1.051), (0.431, 1.017), (0.47, 0.991), (0.51, 0.977), (0.538, 0.974), (0.571, 0.975), (0.698, 0.997), (0.769, 1.003), (0.838, 1.004), (1.0, 1.0)], t)
}
pub fn settle(t: f32) -> f32 {
    table(&[(0.0, 0.0), (0.014, 0.006), (0.028, 0.025), (0.061, 0.101), (0.189, 0.539), (0.253, 0.721), (0.315, 0.849), (0.381, 0.937), (0.418, 0.968), (0.457, 0.991), (0.501, 1.006), (0.55, 1.015), (0.639, 1.017), (1.0, 1.0)], t)
}
/// Fast at first, slow at the end.
pub fn out(t: f32) -> f32 { 1.0 - (1.0 - t).powi(4) }
pub fn between(a: f32, b: f32, t: f32) -> f32 { a + (b - a) * t }
/// Goes through values that belong to given times.
pub fn keys(points: &[(f32, f32)], t: f32) -> f32 { table(points, t) }
