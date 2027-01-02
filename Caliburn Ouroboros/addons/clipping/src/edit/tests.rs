use super::{make::make, movie::{Movie, look}, paper::Text, plan::{Plan, tests::cut, time}};
use crate::card::{Card, pick};
use crate::clip::{Job, save, tests::voice_of};
use crate::encoder::{Encoder, Scaler, rate};
use crate::sound::{Packet, RATE};
use crate::sounds;
use crate::tape::{SECOND, Tape};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use windows::Win32::{Foundation::RECT, Graphics::{Direct3D11::*, Dxgi::Common::*}, Media::MediaFoundation::*, System::Com::*};
use windows::core::*;

const WIDE: u32 = 1280;
const HIGH: u32 = 720;
/// The number of every picture stands in its middle, in black and white fields.
const FIELDS: u32 = 10;
const FIELD: u32 = 36;

/// A clip whose pictures are numbered. The game clicks every half second, and the microphone hums.
fn clip(card: &Card, folder: &Path, name: &str, seconds: i64, fps: i64) -> PathBuf {
    let (mut tape, mut picture) = (Tape::default(), None);
    unsafe { card.device.CreateTexture2D(&D3D11_TEXTURE2D_DESC { Width: WIDE, Height: HIGH, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32, ..Default::default() }, None, Some(&mut picture)) }.unwrap();
    let picture = picture.unwrap();
    let (mut encoder, mut scaler) = (Encoder::new(card, WIDE, HIGH, fps as u32, rate((WIDE, HIGH), fps as u32)).unwrap(), Scaler::new(card, (WIDE, HIGH), (WIDE, HIGH), fps as u32, true).unwrap());
    let mut dots = vec![0xFF60_6060u32; (WIDE * HIGH) as usize];
    for i in 0..seconds * fps {
        for y in 300..420 { for field in 0..FIELDS { let x = (WIDE - FIELDS * FIELD) / 2 + field * FIELD; let at = (y * WIDE + x) as usize; dots[at..at + FIELD as usize].fill(if i >> field & 1 == 1 { 0xFFFF_FFFF } else { 0xFF00_0000 }) } }
        unsafe { card.context.UpdateSubresource(&picture, 0, None, dots.as_ptr() as _, WIDE * 4, 0) }
        let target = encoder.wait(|format, piece| tape.add(format, piece)).unwrap();
        scaler.draw(&picture, 0, RECT { left: 0, top: 0, right: WIDE as i32, bottom: HIGH as i32 }, &target).unwrap();
        encoder.put(SECOND + i * SECOND / fps).unwrap();
    }
    encoder.finish(|format, piece| tape.add(format, piece)).unwrap();
    let packets = |sound: &dyn Fn(usize) -> f64| -> Vec<Packet> { (0..seconds as usize * 100).map(|i| (SECOND + i as i64 * SECOND / 100, (0..960).map(|at| sound(i * 480 + at / 2) as i16).collect(), 1.0)).collect() };
    let game = packets(&|at| if at % 24_000 < 96 && at >= 24_000 { (at as f64 * 0.9).sin() * 20_000.0 } else { 0.0 });
    let voice = packets(&|at| (at as f64 * std::f64::consts::TAU / 30.0).sin() * 3_000.0);
    save(Job { folder: folder.into(), game: name.into(), parts: tape.cut(SECOND, (seconds + 2) * SECOND, false), from: SECOND, until: SECOND + seconds * SECOND, sound: vec![("Game", game), ("Microphone", voice)], limit: None }, &mut None, card.luid).unwrap().file
}

/// When every picture comes, and how bright a few places of it are
fn pictures(file: &Path, places: &[(u32, u32)]) -> (Vec<(i64, Vec<u8>)>, (u32, u32)) {
    unsafe {
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(file), None).unwrap();
        let video = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        let size = reader.GetNativeMediaType(video, 0).unwrap().GetUINT64(&MF_MT_FRAME_SIZE).unwrap();
        let kind = MFCreateMediaType().unwrap();
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).unwrap();
        kind.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12).unwrap();
        reader.SetCurrentMediaType(video, None, &kind).unwrap();
        let wide = (reader.GetCurrentMediaType(video).unwrap().GetUINT64(&MF_MT_FRAME_SIZE).unwrap() >> 32) as usize;
        let mut all = vec![];
        loop {
            let (mut flags, mut time, mut data) = (0, 0, None);
            reader.ReadSample(video, 0, None, Some(&mut flags), Some(&mut time), Some(&mut data)).unwrap();
            if let Some(data) = data {
                let (buffer, mut dots, mut length) = (data.ConvertToContiguousBuffer().unwrap(), std::ptr::null_mut(), 0);
                buffer.Lock(&mut dots, None, Some(&mut length)).unwrap();
                let dots = std::slice::from_raw_parts(dots, length as usize);
                all.push((time, places.iter().map(|(x, y)| dots[*y as usize * wide + *x as usize]).collect()));
                buffer.Unlock().unwrap()
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 { return (all, ((size >> 32) as u32, size as u32)) }
        }
    }
}
/// Where the fields are in a picture that was made `by` times as large, with its middle at `middle`
fn fields(middle: (f64, f64), by: f64) -> Vec<(u32, u32)> { (0..FIELDS).map(|i| ((middle.0 + (i as f64 - FIELDS as f64 / 2.0 + 0.5) * FIELD as f64 * by) as u32, middle.1 as u32)).collect() }
fn number(fields: &[u8]) -> i64 { fields.iter().enumerate().map(|(i, light)| ((*light > 120) as i64) << i).sum() }
/// When it clicks, in seconds
fn clicks(all: &[i16]) -> Vec<f64> {
    let (mut found, mut quiet) = (vec![], RATE);
    for (i, two) in all.chunks(2).enumerate() { if two[0].unsigned_abs() > 7_000 { if quiet > RATE / 50 { found.push(i as f64 / RATE as f64) } quiet = 0 } else { quiet += 1 } }
    found
}
/// How loud it hums around a moment
fn hum(all: &[i16], at: f64) -> f64 {
    let from = (at * RATE as f64) as usize;
    let (a, b) = all.chunks(2).skip(from).take(2400).enumerate().fold((0.0, 0.0), |(a, b), (i, two)| { let turn = i as f64 * std::f64::consts::TAU / 30.0; (a + two[0] as f64 * turn.sin() / 1200.0, b + two[0] as f64 * turn.cos() / 1200.0) });
    a.hypot(b)
}
fn voice(file: &Path, name: &str) -> Vec<i16> { let movie = look(file).unwrap(); let at = super::plan::VOICES.iter().position(|voice| *voice == name).unwrap(); crate::clip::tests::voice(file, movie.voices.iter().find(|voice| voice.0 == at).unwrap().1) }
fn all(files: &[&PathBuf]) -> HashMap<PathBuf, Movie> { files.iter().map(|file| ((*file).clone(), look(file).unwrap())).collect() }

/// A clip for trying the editor by hand
#[test]
#[ignore]
fn sample() {
    unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED); MFStartup(MF_VERSION, MFSTARTUP_FULL).unwrap() }
    let Ok(card) = pick() else { return println!("no encoder here") };
    println!("sample: {}", clip(&card, Path::new(&std::env::var("SAMPLE").unwrap()), "Sample", 10, 60).display())
}

/// Cuts, speeds, a crop, a text and volumes at once, and then the finished video is looked at picture by picture.
#[test]
fn makes_what_was_planned() {
    let _alone = crate::sound::tests::alone();
    unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED); MFStartup(MF_VERSION, MFSTARTUP_FULL).unwrap() }
    let Ok(card) = pick() else { return println!("no encoder here") };
    let folder = std::env::temp_dir().join(format!("clip-edit-{}", std::process::id()));
    let source = clip(&card, &folder, "Source", 6, 60);
    let movie = look(&source).unwrap();
    println!("{movie:?}");
    assert_eq!((movie.size, movie.fps, movie.voices.iter().map(|voice| voice.0).collect::<Vec<_>>()), ((WIDE, HIGH), 60, vec![0, 2]));
    assert!((movie.long - 6 * SECOND).abs() < SECOND / 20, "{}", movie.long);
    let heard = clicks(&voice_of(&source));
    println!("clicks in the clip: {heard:.4?}");
    let late = heard[0] - 0.5;

    let (stop, out) = (AtomicBool::new(false), folder.join("Edited.mp4"));
    let file = source.to_str().unwrap();
    let mut plan = Plan { cuts: vec![cut(file, 1.0, 2.5, 1.0), cut(file, 4.0, 6.0, 2.0), cut(file, 0.25, 0.75, 0.5)], size: (720, 1280), fps: 60 };
    plan.cuts[1].loud[2] = 0.0;
    plan.cuts[2].loud[2] = 2.0;
    // A white text with a black edge
    let white: Vec<u8> = (0..60 * 200).flat_map(|i| { let (x, y) = (i % 200, i / 200); if (10..190).contains(&x) && (10..50).contains(&y) { [255, 255, 255, 255] } else { [0, 0, 0, 255] } }).collect();
    let text = Text { at: (100, 200), size: (200, 60), from: time(0.5), until: time(2.25), dots: white };
    let (mut told, started) = (vec![], std::time::Instant::now());
    let made = make(&card, &plan, &all(&[&source]), &[text], &out, &stop, &mut |share| told.push(share)).unwrap();
    println!("made {} s in {} ms", made.seconds, started.elapsed().as_millis());
    assert!(!made.copied && (made.seconds - 3.5).abs() < 0.001 && told.windows(2).all(|two| two[0] <= two[1]) && *told.last().unwrap() > 0.95);

    let by = 1280.0 / 720.0;
    let places = [fields((360.0, 640.0), by), vec![(200, 230), (104, 204), (50, 230)]].concat();
    let (shown, size) = pictures(&out, &places);
    assert_eq!(size, (720, 1280));
    let wrong: Vec<(f64, i64, i64)> = shown.iter().filter_map(|(at, light)| { let (_, inside) = plan.find(*at + 1000).unwrap(); let wanted = (inside as f64 / SECOND as f64 * 60.0 + 0.01) as i64; let got = number(&light[..10]); ((got - wanted).abs() > 1).then_some((*at as f64 / SECOND as f64, got, wanted)) }).collect();
    println!("{} pictures, wrong ones (at, got, wanted): {wrong:?}", shown.len());
    assert!(wrong.is_empty() && (90 + 58 + 28..=90 + 61 + 32).contains(&shown.len()));
    for (at, light) in &shown { let on = (time(0.5) - 1000..time(2.25) - 1000).contains(at); assert!((light[10] > 225) == on && (light[11] < 30) == on && (light[12] as i32 - 98).abs() < 12, "{at}: {:?}", &light[10..]) }

    let sound = voice_of(&out);
    let heard: Vec<f64> = clicks(&sound).iter().map(|at| at - late).collect();
    println!("clicks in the new one: {heard:.4?}, {:.3} s long", sound.len() as f64 / 96_000.0);
    // The ones from 1.5 and 2.0 at their exact places, and the one from 0.5 at half the speed. Twice as fast, something as short as a click can fall out. Where a piece begins or ends it can click too.
    let near = |wanted: f64, by: f64| heard.iter().any(|at| (at - wanted).abs() < by);
    assert!(near(0.5, 0.001) && near(1.0, 0.001) && near(3.0, 0.025), "{heard:?}");
    assert!(heard.iter().all(|at| [0.5, 1.0, 1.5, 1.75, 2.0, 2.25, 2.5, 3.0].iter().any(|wanted| (at - wanted).abs() < 0.025)), "{heard:?}");
    assert!((sound.len() as f64 / 96_000.0 - 3.5).abs() < 0.03);
    let hums = [0.25, 1.2, 2.1, 2.7, 3.3].map(|at| hum(&sound, at));
    println!("humming: {hums:.0?}, in the clip {:.0}, in its microphone {:.0}, in the new one's {:.0}", hum(&voice_of(&source), 0.25), hum(&voice(&source, "Microphone"), 0.25), hum(&voice(&out, "Microphone"), 0.25));
    assert!(hum(&voice(&source, "Game"), 0.25) < 20.0 && clicks(&voice(&source, "Game")).len() == 11 && clicks(&voice(&source, "Microphone")).is_empty(), "each one is really that one");
    assert!((hums[0] - 3_000.0).abs() < 150.0 && (hums[1] - 3_000.0).abs() < 150.0 && hums[2] < 40.0 && (hums[3] - 6_000.0).abs() < 500.0 && (hums[4] - 6_000.0).abs() < 500.0, "the same height at every speed");
    assert_eq!(sounds::list(&out).iter().map(|sound| sound.name.as_str()).collect::<Vec<_>>(), ["", "Game", "Microphone", ""], "they can be changed once more");
    assert!(hum(&voice(&out, "Game"), 0.25) < 20.0 && hum(&voice(&out, "Microphone"), 0.25) > 2_900.0);

    // The preview sounds the same. It gets its sound in small steps.
    let (movies, mut heard) = (all(&[&source]), vec![]);
    let mut line = super::stage::Line::new(&plan, &movies, 0);
    while heard.len() < (RATE * 7 / 2) * 2 { let mut out = vec![0.0; 1060]; line.take(&plan, &mut out, 1.0).unwrap(); heard.extend(out.iter().map(|sample| (sample * 32_768.0) as i16)) }
    let (clicked, hummed) = (clicks(&heard), [0.25, 1.2, 2.1, 2.7, 3.3].map(|at| hum(&heard, at)));
    println!("the preview: clicks {clicked:.4?}, humming {hummed:.0?}");
    assert!(clicked.iter().filter(|at| **at > 0.01).zip(clicks(&sound)).all(|(a, b)| (a + late - b).abs() < 0.001) && hummed.iter().zip(hums).all(|(a, b)| (a - b).abs() < 30.0));

    // Only quieter and shorter: the pictures stay as they are. A sound that is off is not in the file anymore.
    let (short, again) = (folder.join("Short.mp4"), folder.join("Again.mp4"));
    let mut plan = Plan { cuts: vec![cut(file, 0.0, 4.25, 1.0)], size: (WIDE, HIGH), fps: 60 };
    plan.cuts[0].loud[2] = 0.0;
    let made = make(&card, &plan, &all(&[&source]), &[], &short, &stop, &mut |_| {}).unwrap();
    let (shown, _) = pictures(&short, &fields((640.0, 360.0), 1.0));
    assert!(made.copied && shown.len() == 255 && shown.iter().enumerate().all(|(i, (_, light))| number(light) == i as i64), "{}", shown.len());
    let list = sounds::list(&short);
    assert!(list.len() == 1 && list[0].name == "Game" && hum(&voice_of(&short), 1.1) < 20.0, "{list:?}");
    // Saving it again and again must not move the sound away from the picture.
    let plan = Plan { cuts: vec![cut(short.to_str().unwrap(), 0.0, 4.25, 1.0)], ..plan };
    make(&card, &plan, &all(&[&short]), &[], &again, &stop, &mut |_| {}).unwrap();
    println!("clicks after one, two and three times: {:.4?} {:.4?} {:.4?}", &clicks(&voice_of(&source))[..3], &clicks(&voice_of(&short))[..3], &clicks(&voice_of(&again))[..3]);
    assert!(clicks(&voice_of(&again)).iter().zip(clicks(&voice_of(&source))).all(|(a, b)| (a - b).abs() < 0.001));

    // Stopped in the middle
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(make(&card, &plan, &all(&[&short]), &[], &folder.join("No.mp4"), &stop, &mut |_| {}).is_err_and(|error| error.code() == windows::Win32::Foundation::E_ABORT));
    std::fs::remove_dir_all(folder).unwrap();
}
