//! Turns what egui wants to show into a picture with transparency, without the graphics card.
//! Only for the small card on the screen: the card is up while a game loads, and one that small takes a few milliseconds this way.
use egui::{Color32, ImageData, Pos2, Rect, TextureId, TextureWrapMode, epaint::{ClippedPrimitive, Primitive, Vertex, textures::TexturesDelta}};
use std::{collections::HashMap, ops::Range};

struct Texture { size: [usize; 2], pixels: Vec<Color32>, repeats: bool }
impl Texture {
    /// The color at a place from 0 to 1, mixed from the four pixels around it.
    fn at(&self, u: f32, v: f32) -> [f32; 4] {
        let [w, h] = self.size;
        let (x, y) = (u * w as f32 - 0.5, v * h as f32 - 0.5);
        let (left, top) = (x.floor(), y.floor());
        let (right_part, low_part) = (x - left, y - top);
        let place = |x: f32, size: usize| if self.repeats { (x as i64).rem_euclid(size as i64) as usize } else { (x as i64).clamp(0, size as i64 - 1) as usize };
        let (columns, rows) = ([place(left, w), place(left + 1.0, w)], [place(top, h), place(top + 1.0, h)]);
        let mut sum = [0.0; 4];
        for (row, tall) in rows.into_iter().zip([1.0 - low_part, low_part]) {
            for (column, wide) in columns.into_iter().zip([1.0 - right_part, right_part]) {
                let share = tall * wide;
                if share == 0.0 { continue }
                for (all, part) in sum.iter_mut().zip(self.pixels[row * w + column].to_array()) { *all += part as f32 * share }
            }
        }
        sum
    }
}

/// The picture, as Windows wants it: blue, green, red, alpha, with the colors already multiplied by the last one.
#[derive(Default)]
pub struct Canvas { pub size: [usize; 2], pub pixels: Vec<[u8; 4]>, textures: HashMap<TextureId, Texture> }

impl Canvas {
    pub fn resize(&mut self, size: [usize; 2]) { if self.size != size { self.size = size; self.pixels = vec![[0; 4]; size[0] * size[1]] } }

    /// Takes over new letters and pictures.
    pub fn learn(&mut self, delta: &mut TexturesDelta) {
        for (id, parts) in delta.set.drain() {
            for part in parts {
                let ImageData::Color(image) = &part.image;
                let ([w, h], pixels) = (image.size(), image.pixels());
                match part.pos {
                    None => { self.textures.insert(id, Texture { size: [w, h], pixels: pixels.to_vec(), repeats: part.options.wrap_mode == TextureWrapMode::Repeat }); }
                    Some([x, y]) => if let Some(texture) = self.textures.get_mut(&id) {
                        let wide = texture.size[0];
                        for row in 0..h { texture.pixels[(y + row) * wide + x..][..w].copy_from_slice(&pixels[row * w..][..w]) }
                    },
                }
            }
        }
    }
    pub fn forget(&mut self, delta: &mut TexturesDelta) { for id in delta.free.drain() { self.textures.remove(&id); } }

    /// Draws these rows new. `scale` = pixels per point.
    pub fn draw(&mut self, shapes: &[ClippedPrimitive], scale: f32, rows: Range<usize>) {
        let [w, h] = self.size;
        let rows = rows.start.min(h)..rows.end.min(h);
        self.pixels[rows.start * w..rows.end * w].fill([0; 4]);
        let area = |r: Rect| [(r.left() * scale).round().max(0.0) as usize, ((r.top() * scale).round().max(0.0) as usize).max(rows.start), ((r.right() * scale).round().max(0.0) as usize).min(w), ((r.bottom() * scale).round().max(0.0) as usize).min(rows.end)];

        for shape in shapes {
            let [left, top, right, bottom] = area(shape.clip_rect);
            if left >= right || top >= bottom { continue }
            match &shape.primitive {
                Primitive::Mesh(mesh) => {
                    let Some(texture) = self.textures.get(&mesh.texture_id) else { continue };
                    for corners in mesh.indices.chunks_exact(3) {
                        let corners = [corners[0], corners[1], corners[2]].map(|i| &mesh.vertices[i as usize]);
                        triangle(&mut self.pixels, w, texture, corners, scale, [left, top, right, bottom]);
                    }
                }
                Primitive::Clear(r) => { let [l, t, r, b] = area(r.intersect(shape.clip_rect)); for row in t..b { if l < r { self.pixels[row * w + l..row * w + r].fill([0; 4]) } } }
                Primitive::Callback(_) => {}
            }
        }
    }
}

/// A pixel belongs to a triangle when its middle lies inside. On an edge that two of them share it belongs to exactly one, so nothing is drawn twice and no gap stays.
fn triangle(pixels: &mut [[u8; 4]], wide: usize, texture: &Texture, corners: [&Vertex; 3], scale: f32, clip: [usize; 4]) {
    /// Steps in a pixel
    const FINE: i64 = 256;
    let spot = |q: Pos2| [(q.x * scale * FINE as f32).round() as i64, (q.y * scale * FINE as f32).round() as i64];
    let turn = |a: [i64; 2], b: [i64; 2], q: [i64; 2]| (b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0]);
    let mut corners = corners;
    let mut at = corners.map(|corner| spot(corner.pos));
    let size = turn(at[0], at[1], at[2]);
    if size == 0 { return }
    if size < 0 { corners.swap(1, 2); at.swap(1, 2) }
    let size = size.unsigned_abs() as f32;

    let bounds = |axis: usize| { let all = at.map(|q| q[axis]); (all.into_iter().min().unwrap_or(0), all.into_iter().max().unwrap_or(0)) };
    let first = |low: i64| (low - FINE / 2 + FINE - 1).div_euclid(FINE);
    let last = |high: i64| (high - FINE / 2).div_euclid(FINE) + 1;
    let ((low_x, high_x), (low_y, high_y)) = (bounds(0), bounds(1));
    let (left, right) = (first(low_x).max(clip[0] as i64), last(high_x).min(clip[2] as i64));
    let (top, bottom) = (first(low_y).max(clip[1] as i64), last(high_y).min(clip[3] as i64));
    if left >= right || top >= bottom { return }

    // For every corner the edge on the other side: how far a pixel is from it, and how that changes to the right.
    let edges = [(1, 2), (2, 0), (0, 1)].map(|(a, b)| {
        let (a, b) = (at[a], at[b]);
        let ours = b[1] < a[1] || b[1] == a[1] && b[0] > a[0];
        (a, b, -(b[1] - a[1]) * FINE, if ours { 0 } else { 1 })
    });
    let colors = corners.map(|corner| corner.color.to_array().map(f32::from));
    let one_color = colors[0] == colors[1] && colors[1] == colors[2];
    let one_spot = corners[0].uv == corners[1].uv && corners[1].uv == corners[2].uv;
    let plain = one_spot.then(|| texture.at(corners[0].uv.x, corners[0].uv.y));
    let whole = if one_color { plain.map(|plain| tint(plain, colors[0])) } else { None };

    for y in top..bottom {
        let middle = y * FINE + FINE / 2;
        let (mut from, mut to) = (left, right);
        let mut far = [0i64; 3];
        for (far, (a, b, step, less)) in far.iter_mut().zip(edges) {
            *far = turn(a, b, [left * FINE + FINE / 2, middle]);
            let room = *far - less;
            match step {
                0 => if room < 0 { to = from },
                1.. => if room < 0 { from = from.max(left + (-room + step - 1) / step) },
                _ => to = if room < 0 { from } else { to.min(left + room / -step + 1) },
            }
        }
        if from >= to { continue }
        let row = &mut pixels[y as usize * wide..][from as usize..to as usize];
        if let Some(color) = whole { for pixel in row { put(pixel, color) } continue }

        // The share of every corner, for the first pixel of the row and for each step to the right
        let share = [0, 1, 2].map(|i| ((far[i] + edges[i].2 * (from - left)) as f32 / size, edges[i].2 as f32 / size));
        let mixed = |value: &dyn Fn(usize) -> f32| [0, 1, 2].iter().fold((0.0, 0.0), |sum, i| (sum.0 + share[*i].0 * value(*i), sum.1 + share[*i].1 * value(*i)));
        let color = [0, 1, 2, 3].map(|part| mixed(&|i| colors[i][part]));
        let (u, v) = (mixed(&|i| corners[i].uv.x), mixed(&|i| corners[i].uv.y));
        for (n, pixel) in row.iter_mut().enumerate() {
            let n = n as f32;
            let paint = plain.unwrap_or_else(|| texture.at(u.0 + u.1 * n, v.0 + v.1 * n));
            if paint[3] > 0.0 { put(pixel, tint(paint, color.map(|part| part.0 + part.1 * n))) }
        }
    }
}
fn tint(paint: [f32; 4], color: [f32; 4]) -> [f32; 4] { [0, 1, 2, 3].map(|i| paint[i] * color[i] / 255.0) }
/// Lays a color over a pixel. The picture has blue first, egui has red first.
fn put(pixel: &mut [u8; 4], color: [f32; 4]) {
    if color[3] <= 0.0 && color[0] <= 0.0 && color[1] <= 0.0 && color[2] <= 0.0 { return }
    let stays = 1.0 - color[3] / 255.0;
    for (i, part) in [color[2], color[1], color[0], color[3]].into_iter().enumerate() { pixel[i] = (part + pixel[i] as f32 * stays + 0.5).clamp(0.0, 255.0) as u8 }
}

/// Makes a picture half as large until it is less than twice this wide. Otherwise a small one of it looks rough.
pub fn smaller(mut picture: egui::ColorImage, wide: f32) -> egui::ColorImage {
    while picture.width() as f32 >= wide * 2.0 && picture.width() > 1 && picture.height() > 1 {
        let ([w, h], pixels) = (picture.size(), picture.pixels());
        let half = (0..h / 2 * (w / 2)).map(|i| {
            let (x, y) = (i % (w / 2) * 2, i / (w / 2) * 2);
            let four = [(x, y), (x + 1, y), (x, y + 1), (x + 1, y + 1)].map(|(x, y)| pixels[y * w + x].to_array());
            let part = |n: usize| ((four.iter().map(|pixel| pixel[n] as u32).sum::<u32>() + 2) / 4) as u8;
            Color32::from_rgba_premultiplied(part(0), part(1), part(2), part(3))
        }).collect();
        picture = egui::ColorImage::new([w / 2, h / 2], half);
    }
    picture
}

#[cfg(test)]
mod check {
    use super::*;
    use egui::{Mesh, epaint::{ImageDelta, WHITE_UV}, pos2};

    fn canvas(size: [usize; 2]) -> Canvas {
        let mut canvas = Canvas::default();
        canvas.resize(size);
        let mut delta = TexturesDelta::default();
        delta.set.entry(TextureId::default()).or_default().push(ImageDelta::full(egui::ColorImage::filled([4, 4], Color32::WHITE), Default::default()));
        canvas.learn(&mut delta);
        canvas
    }
    fn show(canvas: &mut Canvas, mesh: Mesh, clip: Rect, scale: f32) { let rows = 0..canvas.size[1]; canvas.draw(&[ClippedPrimitive { clip_rect: clip, primitive: Primitive::Mesh(mesh) }], scale, rows) }

    /// Half see-through triangles that touch show whether a pixel was drawn twice or not at all.
    #[test]
    fn triangles_that_touch_leave_no_gap() {
        let half = Color32::from_rgba_premultiplied(0, 0, 0, 128);
        for (n, scale) in [(3, 1.0), (7, 1.25), (24, 1.5), (61, 2.0), (200, 0.75)] {
            let mut canvas = canvas([120, 120]);
            let middle = pos2(29.3, 31.7);
            let mut mesh = Mesh::default();
            mesh.colored_vertex(middle, half);
            for i in 0..n { mesh.colored_vertex(middle + egui::Vec2::angled(i as f32 / n as f32 * std::f32::consts::TAU + 0.1) * 20.0, half) }
            for i in 0..n { let (a, b) = (1 + i, 1 + (i + 1) % n); if i % 2 == 0 { mesh.add_triangle(0, a, b) } else { mesh.add_triangle(b, a, 0) } }
            show(&mut canvas, mesh, Rect::EVERYTHING, scale);
            let drawn = canvas.pixels.iter().filter(|pixel| pixel[3] > 0).count() as f32;
            assert!(canvas.pixels.iter().all(|pixel| matches!(pixel[3], 0 | 128)), "{n} at {scale}: a pixel was drawn twice");
            let area = n as f32 / 2.0 * (std::f32::consts::TAU / n as f32).sin() * (20.0 * scale).powi(2);
            assert!((drawn - area).abs() < area * 0.04 + 12.0, "{n} at {scale}: {drawn} pixels instead of {area}");
        }
    }

    #[test]
    fn colors_places_and_edges() {
        let mut canvas = canvas([20, 10]);
        let mut mesh = Mesh::default();
        for (x, y, color) in [(0.0, 0.0, Color32::RED), (20.0, 0.0, Color32::BLUE), (20.0, 10.0, Color32::BLUE), (0.0, 10.0, Color32::RED)] { mesh.vertices.push(Vertex { pos: pos2(x, y), uv: WHITE_UV, color }) }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        show(&mut canvas, mesh.clone(), Rect::from_min_max(pos2(2.0, 1.0), pos2(18.0, 9.0)), 1.0);
        let at = |canvas: &Canvas, x: usize, y: usize| canvas.pixels[y * 20 + x];
        assert_eq!([at(&canvas, 1, 5), at(&canvas, 5, 0), at(&canvas, 18, 5), at(&canvas, 5, 9)], [[0; 4]; 4], "outside of the clip");
        let ([blue, _, red, all], [more, _, less, _]) = (at(&canvas, 2, 5), at(&canvas, 17, 5));
        assert!(red > 215 && blue < 40 && all == 255 && more > 215 && less < 40, "red to blue: {red} {blue}, {less} {more}");
        // Only some rows again, the others stay.
        canvas.pixels.fill([9; 4]);
        canvas.draw(&[ClippedPrimitive { clip_rect: Rect::EVERYTHING, primitive: Primitive::Mesh(mesh) }], 1.0, 4..6);
        assert!(at(&canvas, 3, 3) == [9; 4] && at(&canvas, 3, 4)[3] == 255 && at(&canvas, 3, 5)[3] == 255 && at(&canvas, 3, 6) == [9; 4]);
    }

    #[test]
    fn pictures_get_smaller() {
        let picture = egui::ColorImage::new([64, 32], (0..64 * 32).map(|i| if (i % 64 + i / 64) % 2 == 0 { Color32::WHITE } else { Color32::BLACK }).collect());
        let small = smaller(picture, 10.0);
        assert_eq!(small.size(), [16, 8]);
        assert!(small.pixels().iter().all(|pixel| (pixel.r() as i32 - 128).abs() < 3 && pixel.a() == 255));
    }
}
