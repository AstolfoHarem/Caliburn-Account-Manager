//! What an edited video is made of: pieces of clips one after the other, how each of them is shown, and how loud its sounds are.
use crate::sound::{NAMES, RATE};
use crate::sounds::REST;
use crate::tape::SECOND;
use serde_json::Value;
use std::path::PathBuf;
use windows::Win32::Foundation::RECT;

/// The sounds that can have a volume of their own.
pub const VOICES: [&str; 4] = [NAMES[0], NAMES[1], NAMES[2], REST];

/// A piece of a clip. `zoom` = 1 fills the picture, and `at` says which part of it is seen then, from 0 to 1.
#[derive(Clone, PartialEq, Debug)]
pub struct Cut { pub file: PathBuf, pub from: i64, pub until: i64, pub speed: f64, pub zoom: f64, pub at: (f64, f64), pub loud: [f32; 4] }
impl Cut {
    /// How long it takes in the finished video.
    pub fn long(&self) -> i64 { ((self.until - self.from).max(0) as f64 / self.speed).round() as i64 }
    /// Whether the next one just goes on, as if there was no cut.
    pub fn goes_on(&self, next: &Cut) -> bool { self.file == next.file && self.until == next.from && self.speed == next.speed }
    /// The same piece of the same clip, whatever it looks and sounds like.
    fn same(&self, other: &Cut) -> bool { self.file == other.file && (self.from, self.until, self.speed) == (other.from, other.until, other.speed) }
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Plan { pub cuts: Vec<Cut>, pub size: (u32, u32), pub fps: u32 }

pub fn time(seconds: f64) -> i64 { (seconds.clamp(0.0, 1e6) * SECOND as f64).round() as i64 }
pub fn place_of(time: i64) -> i64 { ((time as i128 * RATE as i128 + SECOND as i128 / 2) / SECOND as i128) as i64 }

impl Plan {
    pub fn read(v: &Value) -> Option<Plan> {
        let number = |v: &Value, usual: f64, least: f64, most: f64| v.as_f64().filter(|number| number.is_finite()).unwrap_or(usual).clamp(least, most);
        let even = |v: &Value| (number(v, 0.0, 128.0, 4096.0) as u32) & !1;
        let cuts = v["cuts"].as_array()?.iter().take(500).filter_map(|cut| {
            let cut = Cut {
                file: cut["file"].as_str()?.into(), from: time(cut["from"].as_f64()?), until: time(cut["until"].as_f64()?), speed: number(&cut["speed"], 1.0, 0.1, 8.0),
                zoom: number(&cut["zoom"], 1.0, 0.05, 10.0), at: (number(&cut["x"], 0.5, 0.0, 1.0), number(&cut["y"], 0.5, 0.0, 1.0)), loud: VOICES.map(|name| number(&cut["loud"][name], 1.0, 0.0, 4.0) as f32),
            };
            (cut.until > cut.from).then_some(cut)
        }).collect();
        Some(Plan { cuts, size: (even(&v["wide"]), even(&v["high"])), fps: number(&v["fps"], 30.0, 10.0, 60.0) as u32 })
    }
    pub fn long(&self) -> i64 { self.cuts.iter().map(Cut::long).sum() }
    /// When each piece begins, and at last the end.
    pub fn starts(&self) -> Vec<i64> { let mut at = 0; let mut all = vec![0]; for cut in &self.cuts { at += cut.long(); all.push(at) } all }
    /// Which piece is shown at this moment, and which moment of its clip that is. At the end it is the last one.
    pub fn find(&self, time: i64) -> Option<(usize, i64)> {
        let starts = self.starts();
        let i = starts[1..].iter().position(|end| time < *end).unwrap_or(self.cuts.len().checked_sub(1)?);
        let cut = &self.cuts[i];
        Some((i, (cut.from + ((time - starts[i]).max(0) as f64 * cut.speed) as i64).min(cut.until - 1)))
    }
    /// Whether the other one only looks different or has other volumes.
    pub fn same_cuts(&self, other: &Plan) -> bool { self.cuts.len() == other.cuts.len() && self.cuts.iter().zip(&other.cuts).all(|(a, b)| a.same(b)) }
}

/// Which part of a picture is seen, and where it is drawn.
pub fn placed(from: (u32, u32), to: (u32, u32), zoom: f64, at: (f64, f64)) -> (RECT, RECT) {
    let scale = (to.0 as f64 / from.0.max(1) as f64).max(to.1 as f64 / from.1.max(1) as f64) * zoom;
    let side = |from: u32, to: u32, at: f64| {
        let long = from as f64 * scale;
        // A pixel or two are rather stretched than left black.
        if (long - to as f64).abs() < 3.0 { return ((0, from as i32), (0, to as i32)) }
        let start = (to as f64 - long) * at;
        let (a, b) = (start.max(0.0), (start + long).min(to as f64));
        let seen = |x: f64| ((x - start) / scale).round().clamp(0.0, from as f64) as i32;
        let (first, last) = (seen(a), seen(b));
        ((first.min(last - 1).max(0), last.max(first + 1).min(from as i32)), (a.round() as i32, (b.round() as i32).max(a.round() as i32 + 1)))
    };
    let (across, down) = (side(from.0, to.0, at.0), side(from.1, to.1, at.1));
    (RECT { left: across.0.0, top: down.0.0, right: across.0.1, bottom: down.0.1 }, RECT { left: across.1.0, top: down.1.0, right: across.1.1, bottom: down.1.1 })
}

#[cfg(test)]
pub mod tests {
    use super::*;
    pub fn cut(file: &str, from: f64, until: f64, speed: f64) -> Cut { Cut { file: file.into(), from: time(from), until: time(until), speed, zoom: 1.0, at: (0.5, 0.5), loud: [1.0; 4] } }

    #[test]
    fn finds_moments() {
        let plan = Plan { cuts: vec![cut("a", 2.0, 4.0, 1.0), cut("b", 0.0, 3.0, 2.0), cut("a", 4.0, 5.0, 0.5)], size: (1280, 720), fps: 30 };
        assert_eq!(plan.long(), time(5.5));
        assert_eq!(plan.starts(), [0.0, 2.0, 3.5, 5.5].map(time));
        for (at, i, inside) in [(0.0, 0, 2.0), (1.5, 0, 3.5), (2.0, 1, 0.0), (3.0, 1, 2.0), (3.5, 2, 4.0), (4.5, 2, 4.5)] { assert_eq!(plan.find(time(at)), Some((i, time(inside))), "{at}") }
        assert_eq!(plan.find(time(99.0)), Some((2, time(5.0) - 1)), "the end shows the last picture");
        assert_eq!(Plan::default().find(0), None);
        assert!(!plan.cuts[0].goes_on(&plan.cuts[1]) && cut("a", 1.0, 2.0, 1.0).goes_on(&cut("a", 2.0, 3.0, 1.0)) && !cut("a", 1.0, 2.0, 1.0).goes_on(&cut("a", 2.0, 3.0, 2.0)));
    }

    #[test]
    fn places_pictures() {
        let rect = |r: RECT| [r.left, r.top, r.right, r.bottom];
        let show = |from, to, zoom, at| { let (a, b) = placed(from, to, zoom, at); (rect(a), rect(b)) };
        assert_eq!(show((1920, 1080), (1920, 1080), 1.0, (0.5, 0.5)), ([0, 0, 1920, 1080], [0, 0, 1920, 1080]));
        assert_eq!(show((1920, 1080), (720, 1280), 1.0, (0.5, 0.5)), ([656, 0, 1264, 1080], [0, 0, 720, 1280]), "the middle of it, upright");
        assert_eq!(show((1920, 1080), (720, 1280), 1.0, (0.0, 0.5)).0, [0, 0, 608, 1080]);
        assert_eq!(show((1920, 1080), (720, 1280), 1.0, (1.0, 0.5)).0, [1313, 0, 1920, 1080]);
        assert_eq!(show((1920, 1080), (1920, 1080), 2.0, (0.5, 0.5)).0, [480, 270, 1440, 810], "twice as large");
        let (all, small) = show((1920, 1080), (720, 1280), 0.3164, (0.5, 0.5));
        assert_eq!((all, small[0], small[2], (small[3] - small[1] - 405).abs() < 2), ([0, 0, 1920, 1080], 0, 720, true), "the whole picture, with black above and below");
        assert_eq!(show((1919, 1017), (1920, 1018), 1.0, (0.5, 0.5)).1, [0, 0, 1920, 1018]);
    }

    #[test]
    fn reads_a_plan() {
        let v: Value = serde_json::from_str(r#"{"wide":721,"high":1280,"fps":60,"cuts":[{"file":"C:\\a.mp4","from":1,"until":2.5,"speed":2,"loud":{"Microphone":0}},{"file":"b","from":3,"until":3},{"from":0,"until":1}]}"#).unwrap();
        let plan = Plan::read(&v).unwrap();
        assert_eq!((plan.size, plan.fps, plan.cuts.len()), ((720, 1280), 60, 1), "one that has no length or no file is left out");
        assert_eq!((plan.cuts[0].loud, plan.cuts[0].long(), plan.cuts[0].at), ([1.0, 1.0, 0.0, 1.0], time(0.75), (0.5, 0.5)));
        assert!(Plan::read(&Value::Null).is_none());
    }
}
