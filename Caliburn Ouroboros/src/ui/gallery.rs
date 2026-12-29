//! Shows single parts for checking. Only used with --gallery <picture.png>.
use super::paint::*;
use egui::{Color32, Rect, pos2, vec2};

pub struct Gallery { pub out: String, pub frames: u32 }
impl eframe::App for Gallery {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] { [0.0; 4] }
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.frames += 1;
        let p = ui.painter().clone();
        let c = pal();
        blend(&p, Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 600.0)), 24.0, 140.0, c.work_a, c.shell);
        for (i, icon) in ICONS.iter().enumerate() {
            let at = pos2(30.0 + (i % 21) as f32 * 40.0, 30.0 + (i / 21) as f32 * 36.0);
            mark(&p, at, icon.0, 18.0, c.pink);
        }
        let r = Rect::from_min_size(pos2(30.0, 150.0), vec2(180.0, 40.0));
        gradient(&p, r, 11.0, 108.0, &[(0.0, c.pink_a), (0.56, c.pink_b), (1.0, c.pink_c)]);
        dots(&p, r, 11.0, 5.0, 90.0, &[(0.4, fade(Color32::WHITE, 0.0)), (1.0, fade(Color32::WHITE, 0.45))]);
        text_mid(&p, r, "Add account", outfit(14.0, 670), rgb(0x3a1526));
        let r = r.translate(vec2(200.0, 0.0));
        blend(&p, r, 11.0, 112.0, c.btn_a, c.btn_b); border(&p, r, 11.0, 1.0, c.edge);
        text_mid(&p, r, "Account control", outfit(14.0, 620), c.btn_text);
        let r = Rect::from_min_size(pos2(440.0, 140.0), vec2(430.0, 120.0));
        gradient(&p, r, 14.0, 90.0, &[(0.0, rgb(0xfff7fb)), (1.0, rgb(0xffd1e4))]);
        let g = title(&p, "CALIBURN", exo(50.0, 900), -1.0, 400.0, 1);
        Slant { pivot: pos2(470.0, 160.0) + g.size() / 2.0, skew: -11.0, turn: -3.0 }.text(&p, pos2(470.0, 160.0), &g, rgb(0xff98bc), &[(2.0, 2.0, Color32::WHITE), (4.0, 5.0, rgb(0x522039))]);
        for (i, w) in [430u16, 500, 540, 575, 620, 670, 735].into_iter().enumerate() { text_in(&p, Rect::from_min_size(pos2(30.0, 210.0 + i as f32 * 22.0), vec2(300.0, 22.0)), &format!("Outfit {w} Sakura Ωб日本"), outfit(15.0, w), c.text); }
        let r = Rect::from_min_size(pos2(30.0, 400.0), vec2(200.0, 90.0));
        shadow(&p, r, 16.0, 12.0, 30.0, fade(Color32::BLACK, 0.8));
        blend(&p, r, 16.0, 119.0, c.card_a, c.card_b); border(&p, r, 16.0, 1.0, c.edge);
        dot(&p, pos2(60.0, 445.0), c.good, true, 0.5);
        dashed(&p, Rect::from_min_size(pos2(250.0, 400.0), vec2(120.0, 90.0)), 12.0, c.pink);
        for (i, name) in ["Chibi-Clear", "Sakura-Banner", "Spark"].into_iter().enumerate() { if let Some((t, size)) = art(name) { let h = 200.0; picture(&p, Rect::from_min_size(pos2(400.0 + i as f32 * 170.0, 300.0), vec2(160.0, (160.0 * size.y / size.x).min(h))), 14.0, t, Color32::WHITE) } }
        Mark::new("gear", 26.0, c.pink).turn(20.0).draw(&p, pos2(330.0, 230.0));
        Mark::new("star", 26.0, c.pink).fill(true).draw(&p, pos2(370.0, 230.0));
        if self.frames == 4 { shoot(ui.ctx(), self.out.clone(), true) }
        ui.ctx().request_repaint();
    }
}

/// Saves a picture of the window.
pub fn shoot(ctx: &egui::Context, path: String, close: bool) {
    let again = ctx.clone();
    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |shot| {
        let bytes: Vec<u8> = shot.pixels().iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
        image::save_buffer(&path, &bytes, shot.width() as u32, shot.height() as u32, image::ColorType::Rgba8).ok();
        if close { again.send_viewport_cmd(egui::ViewportCommand::Close) }
        again.request_repaint();
    })));
}
