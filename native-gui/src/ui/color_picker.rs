//! `HexColorPicker` clone matching the `react-colorful` picker used by the
//! reference "Set Alarm Colors" modal (200×200 saturation/value square plus a
//! 24px hue strip with circular colour-filled pointers).

use eframe::egui::{
    self, Color32, ColorImage, Pos2, Rect, Sense, TextureHandle, TextureOptions, Ui, pos2, vec2,
};

use super::theme;

const PICKER_WIDTH: f32 = 200.0;
const PICKER_HEIGHT: f32 = 200.0;
const SATURATION_HEIGHT: f32 = 164.0;
const SATURATION_BORDER: f32 = 12.0;
const HUE_HEIGHT: f32 = 24.0;
const PICKER_RADIUS: f32 = 8.0;
const POINTER_RADIUS: f32 = 14.0;

/// Persistent HSV state for the picker. `synced_hex` lets us detect external
/// colour changes (target button, Default, Load Theme) without losing hue when
/// the user drags through greys/whites.
#[derive(Clone)]
pub struct PickerState {
    pub h: f32,
    pub s: f32,
    pub v: f32,
    pub synced_hex: String,
    sat_hue: Option<f32>,
    sat_texture: Option<TextureHandle>,
    hue_texture: Option<TextureHandle>,
}

impl Default for PickerState {
    fn default() -> Self {
        Self {
            h: 0.0,
            s: 1.0,
            v: 1.0,
            synced_hex: String::new(),
            sat_hue: None,
            sat_texture: None,
            hue_texture: None,
        }
    }
}

impl PickerState {
    pub fn sync_from_hex(&mut self, hex: &str) {
        let normalized = normalize_hex(hex);
        if normalized == self.synced_hex {
            return;
        }
        if let Some((r, g, b)) = parse_hex_rgb(hex) {
            let (h, s, v) = rgb_to_hsv(r, g, b);
            self.h = h;
            self.s = s;
            self.v = v;
        }
        self.synced_hex = normalized;
    }

    pub fn current_hex(&self) -> String {
        let (r, g, b) = hsv_to_rgb(self.h, self.s, self.v);
        rgb_to_hex(r, g, b)
    }

    /// Drop GPU texture handles bound to an egui context before that context
    /// (and its window) is destroyed.
    pub fn clear_textures(&mut self) {
        self.sat_texture = None;
        self.hue_texture = None;
        self.sat_hue = None;
    }
}

fn normalize_hex(hex: &str) -> String {
    match theme::hex_color(hex) {
        Some(color) => format!("#{:02x}{:02x}{:02x}", color.r(), color.g(), color.b()),
        None => hex.trim().to_ascii_lowercase(),
    }
}

fn parse_hex_rgb(hex: &str) -> Option<(u8, u8, u8)> {
    let color = theme::hex_color(hex)?;
    Some((color.r(), color.g(), color.b()))
}

pub fn rgb_to_hex(r: u8, g: u8, b: u8) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

pub fn rgb_to_hsv(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let r = r as f32 / 255.0;
    let g = g as f32 / 255.0;
    let b = b as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let h = if delta <= f32::EPSILON {
        0.0
    } else if (max - r).abs() <= f32::EPSILON {
        60.0 * ((g - b) / delta).rem_euclid(6.0)
    } else if (max - g).abs() <= f32::EPSILON {
        60.0 * ((b - r) / delta + 2.0)
    } else {
        60.0 * ((r - g) / delta + 4.0)
    };
    let s = if max <= f32::EPSILON {
        0.0
    } else {
        delta / max
    };
    (h.rem_euclid(360.0), s, max)
}

pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> (u8, u8, u8) {
    let h = h.rem_euclid(360.0) / 60.0;
    let s = s.clamp(0.0, 1.0);
    let v = v.clamp(0.0, 1.0);
    let c = v * s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match h.floor() as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    (
        ((r + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    )
}

/// Draws the picker, syncing with `current_hex`. Returns the new colour while
/// the user interacts with the saturation square or hue strip.
pub fn hex_color_picker(
    ui: &mut Ui,
    state: &mut PickerState,
    current_hex: &str,
) -> Option<Color32> {
    state.sync_from_hex(current_hex);
    let (rect, _) = ui.allocate_exact_size(vec2(PICKER_WIDTH, PICKER_HEIGHT), Sense::hover());
    let sat_rect = Rect::from_min_size(rect.min, vec2(PICKER_WIDTH, SATURATION_HEIGHT));
    let hue_rect = Rect::from_min_size(
        rect.min + vec2(0.0, SATURATION_HEIGHT + SATURATION_BORDER),
        vec2(PICKER_WIDTH, HUE_HEIGHT),
    );

    let mut changed = false;
    let sat_response = ui.interact(
        sat_rect,
        ui.scope_id().with("hex_picker_saturation"),
        Sense::click_and_drag(),
    );
    sat_response.widget_info(|| egui::WidgetInfo::slider(true, f64::from(state.s), "Saturation"));
    if (sat_response.is_pointer_button_down_on()
        || sat_response.clicked()
        || sat_response.dragged())
        && let Some(pos) = sat_response.interact_pointer_pos()
    {
        let s = ((pos.x - sat_rect.left()) / sat_rect.width()).clamp(0.0, 1.0);
        let v = (1.0 - (pos.y - sat_rect.top()) / sat_rect.height()).clamp(0.0, 1.0);
        if (state.s - s).abs() > 1e-4 || (state.v - v).abs() > 1e-4 {
            state.s = s;
            state.v = v;
            changed = true;
        }
    }

    let hue_response = ui.interact(
        hue_rect,
        ui.scope_id().with("hex_picker_hue"),
        Sense::click_and_drag(),
    );
    hue_response.widget_info(|| egui::WidgetInfo::slider(true, f64::from(state.h), "Hue"));
    if (hue_response.is_pointer_button_down_on()
        || hue_response.clicked()
        || hue_response.dragged())
        && let Some(pos) = hue_response.interact_pointer_pos()
    {
        let h = ((pos.x - hue_rect.left()) / hue_rect.width()).clamp(0.0, 1.0) * 360.0;
        if (state.h - h).abs() > 1e-3 {
            state.h = h;
            changed = true;
        }
    }

    if changed {
        let (r, g, b) = hsv_to_rgb(state.h, state.s, state.v);
        state.synced_hex = rgb_to_hex(r, g, b);
    }

    if state.hue_texture.is_none() {
        state.hue_texture = Some(ui.ctx().load_texture(
            "hex-picker-hue",
            make_hue_image(),
            TextureOptions::LINEAR,
        ));
    }
    if state.sat_texture.is_none() || state.sat_hue.is_none_or(|h| (h - state.h).abs() > 0.01) {
        state.sat_texture = Some(ui.ctx().load_texture(
            "hex-picker-saturation",
            make_saturation_image(state.h),
            TextureOptions::LINEAR,
        ));
        state.sat_hue = Some(state.h);
    }

    if ui.is_rect_visible(rect) {
        let ctx = ui.ctx().clone();
        let painter = ui.painter();
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));

        if let Some(texture) = &state.sat_texture {
            painter.image(texture.id(), sat_rect, uv, Color32::WHITE);
        }
        painter.rect_filled(
            Rect::from_min_size(
                rect.min + vec2(0.0, SATURATION_HEIGHT),
                vec2(PICKER_WIDTH, SATURATION_BORDER),
            ),
            0.0,
            Color32::BLACK,
        );
        let saturation_outer = Rect::from_min_size(
            rect.min,
            vec2(PICKER_WIDTH, SATURATION_HEIGHT + SATURATION_BORDER),
        );
        painter.rect_stroke(
            saturation_outer,
            egui::CornerRadius {
                nw: PICKER_RADIUS as u8,
                ne: PICKER_RADIUS as u8,
                sw: 0,
                se: 0,
            },
            egui::Stroke::new(1.0, Color32::from_black_alpha(13)),
            egui::StrokeKind::Inside,
        );

        if let Some(texture) = &state.hue_texture {
            painter.image(texture.id(), hue_rect, uv, Color32::WHITE);
        }

        let (r, g, b) = hsv_to_rgb(state.h, state.s, state.v);
        let sat_pointer = pos2(
            sat_rect.left() + state.s * sat_rect.width(),
            sat_rect.top() + (1.0 - state.v) * sat_rect.height(),
        );
        draw_pointer(painter, sat_pointer, Color32::from_rgb(r, g, b));

        let (hr, hg, hb) = hsv_to_rgb(state.h, 1.0, 1.0);
        let hue_pointer = pos2(
            hue_rect.left() + (state.h / 360.0) * hue_rect.width(),
            hue_rect.center().y,
        );
        draw_pointer(painter, hue_pointer, Color32::from_rgb(hr, hg, hb));
        let _ = &ctx;
    }

    if changed {
        let (r, g, b) = hsv_to_rgb(state.h, state.s, state.v);
        Some(Color32::from_rgb(r, g, b))
    } else {
        None
    }
}

fn draw_pointer(painter: &egui::Painter, center: Pos2, fill: Color32) {
    let r = POINTER_RADIUS;
    // Soft 0 2px 4px rgba(0,0,0,.2) drop shadow.
    for (offset, radius, alpha) in [(2.4_f32, r + 0.1, 10_u8), (2.0, r, 16), (1.6, r - 0.5, 14)] {
        painter.circle_filled(
            center + vec2(0.0, offset),
            radius,
            Color32::from_black_alpha(alpha),
        );
    }
    painter.circle_filled(center, r, Color32::WHITE);
    painter.circle_filled(center, r - 2.0, fill);
}

fn make_hue_image() -> ColorImage {
    const W: usize = PICKER_WIDTH as usize;
    const H: usize = HUE_HEIGHT as usize;
    let mut pixels = Vec::with_capacity(W * H);
    for y in 0..H {
        for x in 0..W {
            let t = (x as f32 + 0.5) / W as f32;
            let (r, g, b) = hue_gradient(t);
            let alpha = corner_alpha(x, y, W, H, PICKER_RADIUS, false, true);
            pixels.push(Color32::from_rgba_unmultiplied(r, g, b, alpha));
        }
    }
    ColorImage::new([W, H], pixels)
}

fn hue_gradient(t: f32) -> (u8, u8, u8) {
    const STOPS: [(f32, u8, u8, u8); 7] = [
        (0.0, 255, 0, 0),
        (0.17, 255, 255, 0),
        (0.33, 0, 255, 0),
        (0.50, 0, 255, 255),
        (0.67, 0, 0, 255),
        (0.83, 255, 0, 255),
        (1.0, 255, 0, 0),
    ];
    let t = t.clamp(0.0, 1.0);
    for pair in STOPS.windows(2) {
        let (t0, r0, g0, b0) = pair[0];
        let (t1, r1, g1, b1) = pair[1];
        if t <= t1 {
            let u = if t1 > t0 { (t - t0) / (t1 - t0) } else { 0.0 };
            let lerp = |a: u8, b: u8| -> u8 {
                (a as f32 + (b as f32 - a as f32) * u)
                    .round()
                    .clamp(0.0, 255.0) as u8
            };
            return (lerp(r0, r1), lerp(g0, g1), lerp(b0, b1));
        }
    }
    (255, 0, 0)
}

fn make_saturation_image(hue: f32) -> ColorImage {
    const W: usize = PICKER_WIDTH as usize;
    const H: usize = SATURATION_HEIGHT as usize;
    let (base_r, base_g, base_b) = hsv_to_rgb(hue, 1.0, 1.0);
    let mut pixels = Vec::with_capacity(W * H);
    for y in 0..H {
        let value = 1.0 - y as f32 / (H as f32 - 1.0);
        for x in 0..W {
            let sat = x as f32 / (W as f32 - 1.0);
            let r = ((base_r as f32 * sat + 255.0 * (1.0 - sat)) * value)
                .round()
                .clamp(0.0, 255.0) as u8;
            let g = ((base_g as f32 * sat + 255.0 * (1.0 - sat)) * value)
                .round()
                .clamp(0.0, 255.0) as u8;
            let b = ((base_b as f32 * sat + 255.0 * (1.0 - sat)) * value)
                .round()
                .clamp(0.0, 255.0) as u8;
            let alpha = corner_alpha(x, y, W, H, PICKER_RADIUS, true, false);
            pixels.push(Color32::from_rgba_unmultiplied(r, g, b, alpha));
        }
    }
    ColorImage::new([W, H], pixels)
}

/// Alpha mask for the rounded corners of the picker textures.
fn corner_alpha(
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    radius: f32,
    round_top: bool,
    round_bottom: bool,
) -> u8 {
    let fx = x as f32 + 0.5;
    let fy = y as f32 + 0.5;
    let near_corner = (round_top && fy < radius && (fx < radius || fx > w as f32 - radius))
        || (round_bottom && fy > h as f32 - radius && (fx < radius || fx > w as f32 - radius));
    if !near_corner {
        return 255;
    }
    let inside = |px: f32, py: f32| -> bool {
        if round_top && px < radius && py < radius {
            return (px - radius).powi(2) + (py - radius).powi(2) <= radius * radius;
        }
        if round_top && px > w as f32 - radius && py < radius {
            let cx = w as f32 - radius;
            return (px - cx).powi(2) + (py - radius).powi(2) <= radius * radius;
        }
        if round_bottom && px < radius && py > h as f32 - radius {
            let cy = h as f32 - radius;
            return (px - radius).powi(2) + (py - cy).powi(2) <= radius * radius;
        }
        if round_bottom && px > w as f32 - radius && py > h as f32 - radius {
            let cx = w as f32 - radius;
            let cy = h as f32 - radius;
            return (px - cx).powi(2) + (py - cy).powi(2) <= radius * radius;
        }
        true
    };
    let samples = 4usize;
    let mut count = 0usize;
    for sy in 0..samples {
        for sx in 0..samples {
            let px = x as f32 + (sx as f32 + 0.5) / samples as f32;
            let py = y as f32 + (sy as f32 + 0.5) / samples as f32;
            if inside(px, py) {
                count += 1;
            }
        }
    }
    ((count * 255) / (samples * samples)) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsv_roundtrips_primary_and_pastel_colours() {
        for rgb in [
            (255, 0, 0),
            (0, 255, 0),
            (0, 0, 255),
            (255, 255, 0),
            (196, 255, 255),
            (255, 255, 157),
            (24, 24, 27),
        ] {
            let (h, s, v) = rgb_to_hsv(rgb.0, rgb.1, rgb.2);
            assert_eq!(hsv_to_rgb(h, s, v), rgb, "roundtrip failed for {rgb:?}");
        }
    }

    #[test]
    fn picker_state_syncs_hex_and_ignores_whitespace() {
        let mut state = PickerState::default();
        state.sync_from_hex("#c4ffff ");
        assert_eq!(state.synced_hex, "#c4ffff");
        assert_eq!(state.current_hex(), "#c4ffff");
        assert!(state.h > 179.0 && state.h < 181.0);
        assert!((state.s - 0.23).abs() < 0.01);
        assert!((state.v - 1.0).abs() < 0.01);
    }

    #[test]
    fn greys_keep_zero_saturation() {
        let (h, s, v) = rgb_to_hsv(128, 128, 128);
        assert_eq!(h, 0.0);
        assert_eq!(s, 0.0);
        assert!((v - 0.502).abs() < 0.01);
    }
}
