//! Transform-only cartoon animation rig for the detailed alarm clock SVG.
//!
//! The SVG's top-level parts are rasterized once into tightly cropped,
//! per-part textures and cached by display scale. Every frame only computes a
//! handful of affine transforms from an analytic pose function and draws a
//! quad per part; the SVG is never parsed or rasterized in the draw path.

use std::collections::HashMap;

use chrono::{Local, Timelike};

use eframe::egui::epaint::{Mesh, Vertex};
use eframe::egui::{
    self, Color32, Context, Id, Painter, Pos2, Rect, TextureHandle, TextureOptions,
};
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg;
#[cfg(test)]
use untamo_core::domain::HAND_SEEK_SECS;
use untamo_core::domain::{hand_angles_at, ring_hand_angles};

pub(crate) const CLOCK_SVG: &str = include_str!("../../assets/icons/alarm-clock.svg");

const SVG_W: f32 = 222.62;
const SVG_H: f32 = 303.61;

pub(crate) const RING_PERIOD: f32 = 0.9;
pub(crate) const HELLO_PERIOD: f32 = 2.0;

/// Ring clang waveform asymmetry: adds a small even harmonic so the forward
/// strike is punchier than the return stroke.
const RING_CLANG_ASYMMETRY: f32 = 0.18;
/// Phase lag (radians on the two-beat wave) for the grounded legs and the
/// recoiling bell-holder arc, giving the body a spring-mounted feel.
const RING_LEG_PHASE_LAG: f32 = 0.18;
const RING_HOLDER_PHASE_LAG: f32 = 0.12;

/// Pivot points in SVG user units (see `docs/ALARM_CLOCK_ANIMATION_TODO.md`).
const ROOT_PIVOT: (f32, f32) = (111.31, 294.0);
const HAND_PIVOT: (f32, f32) = (111.31, 187.67);
const CLANG_PIVOT: (f32, f32) = (111.31, 84.1);
const BELL_HOLDER_PIVOT: (f32, f32) = (112.77, 5.0);
const BELL_LEFT_PIVOT: (f32, f32) = (39.09, 56.6);
const BELL_RIGHT_PIVOT: (f32, f32) = (182.78, 55.84);
// Mounting-stub anchors: fixed base on the body rim and the top point that
// follows the bell rim (derived from the rect3855/rect11611 artwork).
const BELL_LEFT_MOUNT_BASE: (f32, f32) = (60.82, 98.019);
const BELL_LEFT_MOUNT_ATTACH: (f32, f32) = (55.38, 88.506);
const BELL_RIGHT_MOUNT_BASE: (f32, f32) = (161.755, 98.023);
const BELL_RIGHT_MOUNT_ATTACH: (f32, f32) = (167.195, 88.509);
/// Fraction of the bell's attachment displacement the mounting stub follows:
/// keeps the base rigid but softens the twist/bend at the bell end.
const MOUNT_FLEX: f32 = 0.5;
const LEG_LEFT_PIVOT: (f32, f32) = (63.5, 279.0);
const LEG_RIGHT_PIVOT: (f32, f32) = (159.1, 279.0);

/// Rasterized parts in SVG document order (bottom to top).
const LAYERS: &[LayerDef] = &[
    LayerDef {
        name: "clang",
        ids: &["clang"],
        pivot: CLANG_PIVOT,
        part: Part::Clang,
    },
    LayerDef {
        name: "bell_right_mount",
        ids: &["bell_right_mount"],
        pivot: BELL_RIGHT_MOUNT_BASE,
        part: Part::BellMount,
    },
    LayerDef {
        name: "bell_right",
        ids: &["bell_right"],
        pivot: BELL_RIGHT_PIVOT,
        part: Part::BellRight,
    },
    LayerDef {
        name: "bell_left",
        ids: &["bell_left"],
        pivot: BELL_LEFT_PIVOT,
        part: Part::BellLeft,
    },
    LayerDef {
        name: "bell_left_mount",
        ids: &["bell_left_mount"],
        pivot: BELL_LEFT_MOUNT_BASE,
        part: Part::BellMount,
    },
    LayerDef {
        name: "leg_right",
        ids: &["leg_right"],
        pivot: LEG_RIGHT_PIVOT,
        part: Part::LegRight,
    },
    LayerDef {
        name: "leg_left",
        ids: &["leg_left"],
        pivot: LEG_LEFT_PIVOT,
        part: Part::LegLeft,
    },
    LayerDef {
        name: "bell_holder",
        ids: &["bell_holder"],
        pivot: BELL_HOLDER_PIVOT,
        part: Part::BellHolder,
    },
    LayerDef {
        name: "body",
        ids: &["face_background", "numbers", "minute_grid", "frame"],
        pivot: (0.0, 0.0),
        part: Part::Static,
    },
    LayerDef {
        name: "hour_hand",
        ids: &["hourHand"],
        pivot: HAND_PIVOT,
        part: Part::HourHand,
    },
    LayerDef {
        name: "minute_hand",
        ids: &["minuteHand"],
        pivot: HAND_PIVOT,
        part: Part::MinuteHand,
    },
    LayerDef {
        name: "nub",
        ids: &["nub"],
        pivot: HAND_PIVOT,
        part: Part::Nub,
    },
];

const LAYER_CLANG: usize = 0;
const LAYER_BELL_RIGHT_MOUNT: usize = 1;
const LAYER_BELL_RIGHT: usize = 2;
const LAYER_BELL_LEFT: usize = 3;
const LAYER_BELL_LEFT_MOUNT: usize = 4;
const LAYER_LEG_RIGHT: usize = 5;
const LAYER_LEG_LEFT: usize = 6;
const LAYER_BELL_HOLDER: usize = 7;
const LAYER_HOUR_HAND: usize = 9;
const LAYER_MINUTE_HAND: usize = 10;

struct LayerDef {
    name: &'static str,
    ids: &'static [&'static str],
    pivot: (f32, f32),
    part: Part,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Clang,
    BellRight,
    BellLeft,
    BellMount,
    LegRight,
    LegLeft,
    HourHand,
    MinuteHand,
    BellHolder,
    Static,
    Nub,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum ClockSlot {
    Header,
    Ringing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ClockMode {
    Idle,
    Ring,
    Hello,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PartPose {
    pub rotate_deg: f32,
    pub translate: (f32, f32),
    pub scale: (f32, f32),
    /// Horizontal shear (degrees) around the part pivot, applied after scale
    /// and before rotation. Used by the bell mounts to bend from a fixed base.
    pub skew_x_deg: f32,
}

impl PartPose {
    const IDENTITY: Self = Self {
        rotate_deg: 0.0,
        translate: (0.0, 0.0),
        scale: (1.0, 1.0),
        skew_x_deg: 0.0,
    };
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ClockPose {
    pub root: PartPose,
    parts: [PartPose; LAYERS.len()],
}

impl ClockPose {
    fn rest(alarm_time: Option<(u8, u8)>) -> Self {
        let (hour_base, minute_base) = base_hand_angles(alarm_time);
        let mut parts = [PartPose::IDENTITY; LAYERS.len()];
        parts[LAYER_HOUR_HAND].rotate_deg = hour_base;
        parts[LAYER_MINUTE_HAND].rotate_deg = minute_base;
        Self {
            root: PartPose::IDENTITY,
            parts,
        }
    }

    pub(crate) fn part(&self, index: usize) -> PartPose {
        self.parts[index]
    }
}

fn base_hand_angles(alarm_time: Option<(u8, u8)>) -> (f32, f32) {
    match alarm_time {
        Some((hour, minute)) => hand_angles_at(hour, minute, 0.0),
        None => (0.0, 0.0),
    }
}

/// Current local wall-clock hand angles, including sub-minute motion.
pub(crate) fn local_hand_angles() -> (f32, f32) {
    let now = Local::now();
    let seconds = now.second() as f32 + now.nanosecond() as f32 / 1_000_000_000.0;
    hand_angles_at(now.hour() as u8, now.minute() as u8, seconds)
}

/// Computes the deformable mount pose so the base stays fixed while the top
/// follows the bell's attachment point: vertical scale + horizontal shear,
/// which fixes the base edge and bends/twists the bell end with the bell.
fn mount_pose(
    bell_rotate_deg: f32,
    bell_pivot: (f32, f32),
    attach: (f32, f32),
    base: (f32, f32),
) -> PartPose {
    if !bell_rotate_deg.is_finite() || bell_rotate_deg == 0.0 {
        return PartPose::IDENTITY;
    }
    let vy = attach.1 - base.1; // negative: top is above the base
    if vy.abs() < 1e-4 {
        return PartPose::IDENTITY;
    }
    let (sin, cos) = bell_rotate_deg.to_radians().sin_cos();
    let rx = attach.0 - bell_pivot.0;
    let ry = attach.1 - bell_pivot.1;
    let moved = (
        bell_pivot.0 + rx * cos - ry * sin,
        bell_pivot.1 + rx * sin + ry * cos,
    );
    let flex = MOUNT_FLEX.clamp(0.0, 1.0);
    let delta_x = (moved.0 - attach.0) * flex;
    let delta_y = (moved.1 - attach.1) * flex;
    let scale_y = ((vy + delta_y) / vy).clamp(0.25, 4.0);
    let scaled_dy = vy * scale_y;
    let skew_x_deg = if scaled_dy.abs() > 1e-4 {
        (delta_x / scaled_dy).atan().to_degrees()
    } else {
        0.0
    };
    if !scale_y.is_finite() || !skew_x_deg.is_finite() {
        return PartPose::IDENTITY;
    }
    PartPose {
        rotate_deg: 0.0,
        translate: (0.0, 0.0),
        scale: (1.0, scale_y),
        skew_x_deg,
    }
}

/// Test helper: analytic pose with no live wall-clock hand target.
#[cfg(test)]
pub(crate) fn pose(mode: ClockMode, elapsed: f32, alarm_time: Option<(u8, u8)>) -> ClockPose {
    pose_with_ring_start(mode, elapsed, alarm_time, None, None)
}

/// Test helper: analytic pose with a live wall target and no explicit ring
/// start angles (falls back to the alarm time).
#[cfg(test)]
pub(crate) fn pose_with_wall(
    mode: ClockMode,
    elapsed: f32,
    alarm_time: Option<(u8, u8)>,
    wall_angles: Option<(f32, f32)>,
) -> ClockPose {
    pose_with_ring_start(mode, elapsed, alarm_time, wall_angles, None)
}

/// Analytic clock pose. Pure arithmetic: no allocation, no state.
///
/// `wall_angles` optionally gives the live wall-clock hand angles used by
/// `Ring` to perform the hesitant seek to the current time over
/// [`untamo_core::domain::HAND_SEEK_SECS`] and then track it. `ring_start`
/// optionally overrides the hand angles used at `elapsed = 0` (the random
/// wrong-time start chosen when Ring begins); without it, `Ring` starts at
/// the alarm's set time.
pub(crate) fn pose_with_ring_start(
    mode: ClockMode,
    elapsed: f32,
    alarm_time: Option<(u8, u8)>,
    wall_angles: Option<(f32, f32)>,
    ring_start: Option<(f32, f32)>,
) -> ClockPose {
    let elapsed = if elapsed.is_finite() {
        elapsed.max(0.0)
    } else {
        0.0
    };
    let mut out = ClockPose::rest(alarm_time);
    if !crate::app::animations_enabled() {
        return out;
    }
    match mode {
        ClockMode::Idle => {}
        ClockMode::Ring => {
            let tau = elapsed / RING_PERIOD;
            let one = (tau * std::f32::consts::TAU).sin();
            let two_phase = tau * 2.0 * std::f32::consts::TAU;
            let two_sin = two_phase.sin();
            out.root = PartPose {
                rotate_deg: 1.5 * one,
                translate: (0.0, -2.5 * one.abs()),
                scale: (1.0 + 0.025 * two_sin, 1.0 - 0.025 * two_sin),
                skew_x_deg: 0.0,
            };
            // 18 deg stays well short of the bell collision boundary (~25.5 deg);
            // the holder arc only recoils upward so it stays above the bells.
            let clang_wave = two_sin + RING_CLANG_ASYMMETRY * (two_phase * 2.0).sin();
            out.parts[LAYER_CLANG].rotate_deg = -18.0 * clang_wave;
            // Both bells tilt with the striker direction: the struck bell
            // opens outward while the opposite one tilts inward, so the clang
            // never sweeps into the right bell.
            let bell_ring = 4.0 * two_sin;
            out.parts[LAYER_BELL_LEFT].rotate_deg = bell_ring;
            out.parts[LAYER_BELL_RIGHT].rotate_deg = bell_ring;
            out.parts[LAYER_BELL_LEFT_MOUNT] = mount_pose(
                bell_ring,
                BELL_LEFT_PIVOT,
                BELL_LEFT_MOUNT_ATTACH,
                BELL_LEFT_MOUNT_BASE,
            );
            out.parts[LAYER_BELL_RIGHT_MOUNT] = mount_pose(
                bell_ring,
                BELL_RIGHT_PIVOT,
                BELL_RIGHT_MOUNT_ATTACH,
                BELL_RIGHT_MOUNT_BASE,
            );
            let holder_wave = (two_phase - RING_HOLDER_PHASE_LAG).sin();
            out.parts[LAYER_BELL_HOLDER].translate = (0.0, -1.2 * holder_wave.abs());
            let leg_wave = (two_phase - RING_LEG_PHASE_LAG).sin();
            out.parts[LAYER_LEG_LEFT].rotate_deg = -5.0 * leg_wave;
            out.parts[LAYER_LEG_RIGHT].rotate_deg = 5.0 * leg_wave;
            // Hands start on a random wrong time (or the set alarm time when no
            // explicit start was supplied), perform the hesitant overshoot/settle
            // choreography to the current time over HAND_SEEK_SECS, then track it
            // continuously. Without live angles (tests/preview fallback) they
            // advance normally from the alarm time.
            let (hour_base, minute_base) = base_hand_angles(alarm_time);
            if let Some((wall_hour, wall_minute)) = wall_angles {
                let (start_hour, start_minute) = ring_start.unwrap_or((hour_base, minute_base));
                let (hour, minute) = ring_hand_angles(
                    elapsed,
                    (start_hour, start_minute),
                    (wall_hour, wall_minute),
                );
                out.parts[LAYER_HOUR_HAND].rotate_deg = hour.rem_euclid(360.0);
                out.parts[LAYER_MINUTE_HAND].rotate_deg = minute.rem_euclid(360.0);
            } else {
                let elapsed_minutes = elapsed / 60.0;
                out.parts[LAYER_HOUR_HAND].rotate_deg =
                    (hour_base + 0.5 * elapsed_minutes).rem_euclid(360.0);
                out.parts[LAYER_MINUTE_HAND].rotate_deg =
                    (minute_base + 6.0 * elapsed_minutes).rem_euclid(360.0);
            }
        }
        ClockMode::Hello => {
            let u = (elapsed / HELLO_PERIOD).clamp(0.0, 1.0);
            let env = (u * std::f32::consts::PI).sin();
            let four = u * 4.0 * std::f32::consts::PI;
            let six = u * 6.0 * std::f32::consts::PI;
            let w4 = four.sin();
            let w6 = six.sin();
            let wobble = env * w4;
            // One soft env-shaped bounce instead of a two-cycle root jitter.
            let hop = -4.0 * env;
            out.root = PartPose {
                rotate_deg: 2.0 * env,
                translate: (0.0, hop),
                scale: (1.0 + 0.02 * env, 1.0 - 0.02 * env),
                skew_x_deg: 0.0,
            };
            out.parts[LAYER_CLANG].rotate_deg = -14.0 * env * w6;
            let hello_bells = 3.0 * env * w6;
            out.parts[LAYER_BELL_LEFT].rotate_deg = hello_bells;
            out.parts[LAYER_BELL_RIGHT].rotate_deg = hello_bells;
            out.parts[LAYER_BELL_LEFT_MOUNT] = mount_pose(
                hello_bells,
                BELL_LEFT_PIVOT,
                BELL_LEFT_MOUNT_ATTACH,
                BELL_LEFT_MOUNT_BASE,
            );
            out.parts[LAYER_BELL_RIGHT_MOUNT] = mount_pose(
                hello_bells,
                BELL_RIGHT_PIVOT,
                BELL_RIGHT_MOUNT_ATTACH,
                BELL_RIGHT_MOUNT_BASE,
            );
            out.parts[LAYER_BELL_HOLDER].translate = (0.0, -(env * w6).abs());
            out.parts[LAYER_LEG_LEFT].rotate_deg = -5.5 * env * w4;
            out.parts[LAYER_LEG_RIGHT].rotate_deg = 5.5 * env * w4;
            let ease = 1.0 - (1.0 - u).powi(3);
            let (hour_base, minute_base) = base_hand_angles(alarm_time);
            out.parts[LAYER_HOUR_HAND].rotate_deg = hour_base + 9.0 * wobble;
            out.parts[LAYER_MINUTE_HAND].rotate_deg = minute_base + 360.0 * ease;
        }
    }
    out
}

#[derive(Clone)]
struct LayerTexture {
    texture: TextureHandle,
    /// Crop rectangle in SVG user units.
    crop: (f32, f32, f32, f32),
}

/// Worst-case budget for one cached rig at the 1024 px height clamp
/// (tight-cropped static body + animated parts).
const MAX_RIG_TEXTURE_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone)]
struct ClockRig {
    pixel_height: u32,
    layers: Vec<LayerTexture>,
    /// Used by the bounded-budget unit test; logged from `build_rig`.
    #[allow(dead_code)]
    pixel_bytes: usize,
}

fn cache_id(slot: ClockSlot) -> Id {
    Id::unique(("untamo-alarm-clock-rig", slot))
}

fn rig_for(ctx: &Context, slot: ClockSlot, pixel_height: u32) -> Option<ClockRig> {
    let id = cache_id(slot);
    if let Some(rig) = ctx.data(|data| {
        data.get_temp::<ClockRig>(id)
            .filter(|rig| rig.pixel_height == pixel_height)
    }) {
        return Some(rig);
    }
    let rig = build_rig(ctx, slot, pixel_height)?;
    ctx.data_mut(|data| data.insert_temp(id, rig.clone()));
    Some(rig)
}

fn build_rig(ctx: &Context, slot: ClockSlot, pixel_height: u32) -> Option<ClockRig> {
    let prepared = hoist_bell_mounts(CLOCK_SVG)?;
    let (defs, elements) = split_top_level(&prepared)?;
    let full_tree = usvg::Tree::from_str(&prepared, &usvg::Options::default()).ok()?;
    let scale = pixel_height as f32 / SVG_H;
    let options = usvg::Options::default();
    let mut layers = Vec::with_capacity(LAYERS.len());
    let mut pixel_bytes = 0usize;

    for def in LAYERS {
        let mut bounds: Option<(f32, f32, f32, f32)> = None;
        let mut markup = String::new();
        for id in def.ids {
            let node = full_tree.node_by_id(id)?;
            let rect = node.abs_layer_bounding_box()?;
            let (x0, y0, x1, y1) = (
                rect.x(),
                rect.y(),
                rect.x() + rect.width(),
                rect.y() + rect.height(),
            );
            bounds = Some(match bounds {
                Some((bx0, by0, bx1, by1)) => (bx0.min(x0), by0.min(y0), bx1.max(x1), by1.max(y1)),
                None => (x0, y0, x1, y1),
            });
            markup.push_str(elements.get(id)?);
        }
        let (min_x, min_y, max_x, max_y) = bounds?;
        // Snap the crop to whole pixels with 1px extra padding on each side
        // to keep filtering from bleeding transparent edges into the art.
        let px_x0 = ((min_x * scale).floor() as i32 - 1).max(0);
        let px_y0 = ((min_y * scale).floor() as i32 - 1).max(0);
        let canvas_w = (SVG_W * scale).ceil() as i32;
        let canvas_h = (SVG_H * scale).ceil() as i32;
        let px_x1 = ((max_x * scale).ceil() as i32 + 1).min(canvas_w);
        let px_y1 = ((max_y * scale).ceil() as i32 + 1).min(canvas_h);
        let pw = (px_x1 - px_x0).max(1) as u32;
        let ph = (px_y1 - px_y0).max(1) as u32;

        let doc = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" viewBox=\"0 0 {SVG_W} {SVG_H}\">{defs}{markup}</svg>"
        );
        let tree = usvg::Tree::from_str(&doc, &options).ok()?;
        let mut pixmap = Pixmap::new(pw, ph)?;
        let transform =
            Transform::from_row(scale, 0.0, 0.0, scale, -(px_x0 as f32), -(px_y0 as f32));
        resvg::render(&tree, transform, &mut pixmap.as_mut());
        let image =
            egui::ColorImage::from_rgba_premultiplied([pw as usize, ph as usize], pixmap.data());
        let texture = ctx.load_texture(
            format!("alarm-clock:{slot:?}:{}:{pixel_height}", def.name),
            image,
            TextureOptions::LINEAR,
        );
        pixel_bytes = pixel_bytes.saturating_add((pw as usize) * (ph as usize) * 4);
        layers.push(LayerTexture {
            texture,
            crop: (
                px_x0 as f32 / scale,
                px_y0 as f32 / scale,
                pw as f32 / scale,
                ph as f32 / scale,
            ),
        });
    }

    debug_assert!(
        pixel_bytes <= MAX_RIG_TEXTURE_BYTES,
        "alarm clock rig at {pixel_height}px used {pixel_bytes} texture bytes"
    );
    tracing::debug!(
        slot = ?slot,
        pixel_height,
        layers = layers.len(),
        pixel_bytes,
        "built alarm clock sprite rig"
    );

    Some(ClockRig {
        pixel_height,
        layers,
        pixel_bytes,
    })
}

/// Paints the animated alarm clock fitted inside `rect` (preserving aspect).
///
/// `elapsed` is seconds since the mode started. In `Idle` mode the clock is
/// drawn at rest with hands at `alarm_time` (or 12:00 when `None`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn paint(
    ctx: &Context,
    painter: &Painter,
    rect: Rect,
    slot: ClockSlot,
    mode: ClockMode,
    elapsed: f32,
    alarm_time: Option<(u8, u8)>,
    wall_angles: Option<(f32, f32)>,
    ring_start: Option<(f32, f32)>,
) {
    if !rect.is_positive() {
        return;
    }
    let fit_height_pts = rect.height().min(rect.width() * SVG_H / SVG_W).max(1.0);
    let ppp = ctx.pixels_per_point().max(1.0);
    let target_px = (fit_height_pts * ppp).round().clamp(16.0, 1024.0);
    let pixel_height = ((target_px / 4.0).round() * 4.0).max(8.0) as u32;
    let Some(rig) = rig_for(ctx, slot, pixel_height) else {
        return;
    };

    let effective_mode = if crate::app::animations_enabled() {
        mode
    } else {
        ClockMode::Idle
    };
    let pose = pose_with_ring_start(effective_mode, elapsed, alarm_time, wall_angles, ring_start);
    let svg_scale = fit_height_pts / SVG_H;
    let screen_center = rect.center();
    let svg_center = (SVG_W / 2.0, SVG_H / 2.0);

    for (index, layer) in rig.layers.iter().enumerate() {
        let def = &LAYERS[index];
        let part = pose.part(index);
        let (cx, cy, cw, ch) = layer.crop;
        let corners = [(cx, cy), (cx + cw, cy), (cx + cw, cy + ch), (cx, cy + ch)];
        let mut mesh = Mesh::with_texture(layer.texture.id());
        mesh.vertices.reserve(4);
        mesh.indices.reserve(6);
        for (corner_index, (x, y)) in corners.into_iter().enumerate() {
            let local = match def.part {
                Part::Static | Part::Nub => (x, y),
                _ => apply_part_transform((x, y), def.pivot, part),
            };
            let root = apply_part_transform(local, ROOT_PIVOT, pose.root);
            let pos = Pos2::new(
                screen_center.x + (root.0 - svg_center.0) * svg_scale,
                screen_center.y + (root.1 - svg_center.1) * svg_scale,
            );
            let uv = match corner_index {
                0 => Pos2::new(0.0, 0.0),
                1 => Pos2::new(1.0, 0.0),
                2 => Pos2::new(1.0, 1.0),
                _ => Pos2::new(0.0, 1.0),
            };
            mesh.vertices.push(Vertex {
                pos,
                uv,
                color: Color32::WHITE,
            });
        }
        mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
        painter.add(egui::Shape::mesh(mesh));
    }
}

fn apply_part_transform(point: (f32, f32), pivot: (f32, f32), part: PartPose) -> (f32, f32) {
    let dx = (point.0 - pivot.0) * part.scale.0;
    let dy = (point.1 - pivot.1) * part.scale.1;
    let sheared_x = dx + dy * part.skew_x_deg.to_radians().tan();
    let (sin, cos) = part.rotate_deg.to_radians().sin_cos();
    let rx = sheared_x * cos - dy * sin;
    let ry = sheared_x * sin + dy * cos;
    (
        pivot.0 + rx + part.translate.0,
        pivot.1 + ry + part.translate.1,
    )
}

/// Returns the next tag range in `svg`, skipping comments.
fn next_tag(svg: &str, from: usize) -> Option<(usize, usize)> {
    let bytes = svg.as_bytes();
    let mut i = from;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if svg[i..].starts_with("<!--") {
            i += 4 + svg[i + 4..].find("-->")? + 3;
            continue;
        }
        let mut j = i;
        let mut quote = 0u8;
        while j < bytes.len() {
            let c = bytes[j];
            if quote != 0 {
                if c == quote {
                    quote = 0;
                }
            } else if c == b'"' || c == b'\'' {
                quote = c;
            } else if c == b'>' {
                break;
            }
            j += 1;
        }
        if j >= bytes.len() {
            return None;
        }
        return Some((i, j + 1));
    }
    None
}

/// Returns the byte range of the first element with `id`, including its
/// children for non-self-closing elements.
fn find_element_range(svg: &str, id: &str) -> Option<(usize, usize)> {
    let mut cursor = 0;
    while let Some((start, end)) = next_tag(svg, cursor) {
        let tag = &svg[start..end];
        let closing = tag.starts_with("</");
        let special = tag.starts_with("<?") || tag.starts_with("<!");
        if !closing && !special && tag_id(tag) == Some(id) {
            if tag.ends_with("/>") {
                return Some((start, end));
            }
            let mut depth = 1usize;
            let mut scan = end;
            while let Some((inner_start, inner_end)) = next_tag(svg, scan) {
                let inner = &svg[inner_start..inner_end];
                if inner.starts_with("</") {
                    depth -= 1;
                    if depth == 0 {
                        return Some((start, inner_end));
                    }
                } else if !inner.starts_with("<?")
                    && !inner.starts_with("<!")
                    && !inner.ends_with("/>")
                {
                    depth += 1;
                }
                scan = inner_end;
            }
            return None;
        }
        cursor = end;
    }
    None
}

/// The mounting stubs are rects inside the bell groups in the source SVG.
/// Hoist them to top-level synthetic groups so they can be transformed
/// independently while keeping their original base placement and z-order.
fn hoist_bell_mounts(svg: &str) -> Option<String> {
    let (right_start, right_end) = find_element_range(svg, "rect11611")?;
    let (left_start, left_end) = find_element_range(svg, "rect3855")?;
    let right_rect = &svg[right_start..right_end];
    let left_rect = &svg[left_start..left_end];

    let (first, second) = if right_start < left_start {
        ((right_start, right_end), (left_start, left_end))
    } else {
        ((left_start, left_end), (right_start, right_end))
    };
    let mut without = String::with_capacity(svg.len());
    without.push_str(&svg[..first.0]);
    without.push_str(&svg[first.1..second.0]);
    without.push_str(&svg[second.1..]);
    if find_element_range(&without, "rect11611").is_some()
        || find_element_range(&without, "rect3855").is_some()
    {
        return None;
    }

    let (right_insert, _) = find_element_range(&without, "bell_right")?;
    let (left_insert, _) = find_element_range(&without, "leg_right")?;
    let right_mount = format!(
        "<g id=\"bell_right_mount\"><g transform=\"translate(23.429 -147.99)\">{right_rect}</g></g>\n  "
    );
    let left_mount = format!("<g id=\"bell_left_mount\">{left_rect}</g>\n  ");
    let mut insertions = [
        (right_insert, right_mount.as_str()),
        (left_insert, left_mount.as_str()),
    ];
    insertions.sort_by_key(|(position, _)| *position);
    let mut out = String::with_capacity(without.len() + right_mount.len() + left_mount.len());
    let mut cursor = 0;
    for (position, markup) in insertions {
        out.push_str(&without[cursor..position]);
        out.push_str(markup);
        cursor = position;
    }
    out.push_str(&without[cursor..]);
    if find_element_range(&out, "bell_right_mount").is_none()
        || find_element_range(&out, "bell_left_mount").is_none()
    {
        return None;
    }
    Some(out)
}

/// Splits the clock SVG into its `<defs>` block and top-level element markup
/// keyed by their `id` attribute.
fn split_top_level(svg: &str) -> Option<(&str, HashMap<&str, &str>)> {
    let defs_start = svg.find("<defs")?;
    let defs_end_rel = svg[defs_start..].find("</defs>")?;
    let defs_end = defs_start + defs_end_rel + "</defs>".len();
    let defs = &svg[defs_start..defs_end];
    let body_end = svg.rfind("</svg>")?;
    if body_end < defs_end {
        return None;
    }
    let body = &svg[defs_end..body_end];
    let bytes = body.as_bytes();
    let mut elements = HashMap::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if body[i..].starts_with("<!--") {
            let end = body[i + 4..].find("-->").map(|pos| i + 4 + pos + 3)?;
            i = end;
            continue;
        }
        // Find the end of the tag, skipping quoted attribute values.
        let mut j = i;
        let mut quote = 0u8;
        while j < bytes.len() {
            let c = bytes[j];
            if quote != 0 {
                if c == quote {
                    quote = 0;
                }
            } else if c == b'"' || c == b'\'' {
                quote = c;
            } else if c == b'>' {
                break;
            }
            j += 1;
        }
        if j >= bytes.len() {
            return None;
        }
        let tag_end = j + 1;
        let tag = &body[i..tag_end];
        let closing = tag.starts_with("</");
        let special = tag.starts_with("<?") || tag.starts_with("<!");
        let self_closing = tag.ends_with("/>");

        if depth == 0 {
            if !closing && !special {
                start = i;
                if self_closing {
                    if let Some(id) = tag_id(tag) {
                        elements.insert(id, tag);
                    }
                } else {
                    depth = 1;
                }
            }
        } else if !special {
            if closing {
                depth -= 1;
                if depth == 0 {
                    let element = &body[start..tag_end];
                    if let Some(id) = tag_id(element) {
                        elements.insert(id, element);
                    }
                }
            } else if !self_closing {
                depth += 1;
            }
        }
        i = tag_end;
    }
    Some((defs, elements))
}

fn tag_id(tag: &str) -> Option<&str> {
    let marker = "id=\"";
    let start = tag.find(marker)? + marker.len();
    let end = tag[start..].find('"')? + start;
    Some(&tag[start..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    fn close_angle(a: f32, b: f32) -> bool {
        ((a - b + 180.0).rem_euclid(360.0) - 180.0).abs() < 1e-2
    }

    #[test]
    fn rig_textures_are_tight_cropped_and_bounded() {
        let ctx = egui::Context::default();
        let large = build_rig(&ctx, ClockSlot::Ringing, 1024).expect("large rig");
        assert_eq!(large.layers.len(), LAYERS.len());
        assert!(large.pixel_bytes > 0);
        assert!(
            large.pixel_bytes <= MAX_RIG_TEXTURE_BYTES,
            "1024px rig used {} bytes (budget {MAX_RIG_TEXTURE_BYTES})",
            large.pixel_bytes
        );
        // Tight cropping keeps the rig close to one full-canvas raster instead
        // of one full canvas per part.
        let full_canvas_w = (SVG_W * (1024.0 / SVG_H)).ceil() as usize;
        let full_canvas_h = (SVG_H * (1024.0 / SVG_H)).ceil() as usize;
        let full_canvas_bytes = full_canvas_w * full_canvas_h * 4;
        assert!(
            large.pixel_bytes < full_canvas_bytes * 2,
            "rig textures are not tight-cropped: {} vs full canvas {}",
            large.pixel_bytes,
            full_canvas_bytes
        );
        let small = build_rig(&ctx, ClockSlot::Header, 128).expect("small rig");
        assert!(small.pixel_bytes < large.pixel_bytes / 16);
    }

    #[test]
    fn ring_strike_is_asymmetric_and_limbs_lag() {
        // At 1/16 and 3/16 of the loop the clang should have different
        // magnitudes because of the even-harmonic asymmetry.
        let early = pose(ClockMode::Ring, RING_PERIOD * 0.0625, None);
        let late = pose(ClockMode::Ring, RING_PERIOD * 0.1875, None);
        let early_clang = early.part(LAYER_CLANG).rotate_deg.abs();
        let late_clang = late.part(LAYER_CLANG).rotate_deg.abs();
        assert!(early_clang > late_clang + 4.0);
        // Leg/holder phase lag keeps them slightly off the bell peak while
        // remaining finite and periodic.
        let peak = pose(ClockMode::Ring, RING_PERIOD * 0.125, None);
        assert!(peak.part(LAYER_LEG_LEFT).rotate_deg.abs() > 4.0);
        assert!(peak.part(LAYER_LEG_LEFT).rotate_deg.abs() < 5.0);
        assert!(peak.part(LAYER_BELL_HOLDER).translate.1 < -1.0);
    }

    #[test]
    fn ring_clang_swings_more_than_bells() {
        // tau = 1/8 gives sin(4*pi*tau) = 1: peak stroke for both.
        let peak = pose(ClockMode::Ring, RING_PERIOD * 0.125, None);
        let clang = peak.part(LAYER_CLANG).rotate_deg.abs();
        let bell = peak.part(LAYER_BELL_LEFT).rotate_deg.abs();
        assert!(close(
            peak.part(LAYER_BELL_LEFT).rotate_deg,
            peak.part(LAYER_BELL_RIGHT).rotate_deg
        ));
        assert!(
            clang > bell * 2.0,
            "clang {clang} should swing more than bell {bell}"
        );
        assert!(bell <= 7.0, "bell amplitude {bell} should stay subtle");
        assert!(
            clang <= 24.0,
            "clang amplitude {clang} must clear the bells"
        );
        let holder = peak.part(LAYER_BELL_HOLDER);
        assert!(
            (holder.rotate_deg - 0.0).abs() < 1e-6,
            "holder arc must not tilt down into the bells"
        );
        assert!(
            holder.translate.1 <= -0.5,
            "arc should recoil upward on the beat"
        );
    }

    #[test]
    fn bell_mounts_are_fixed_at_base_and_follow_bell_at_top() {
        let peak = pose(ClockMode::Ring, RING_PERIOD * 0.125, None);
        for (mount_layer, bell_layer, bell_pivot, attach, base) in [
            (
                LAYER_BELL_LEFT_MOUNT,
                LAYER_BELL_LEFT,
                BELL_LEFT_PIVOT,
                BELL_LEFT_MOUNT_ATTACH,
                BELL_LEFT_MOUNT_BASE,
            ),
            (
                LAYER_BELL_RIGHT_MOUNT,
                LAYER_BELL_RIGHT,
                BELL_RIGHT_PIVOT,
                BELL_RIGHT_MOUNT_ATTACH,
                BELL_RIGHT_MOUNT_BASE,
            ),
        ] {
            let mount = peak.part(mount_layer);
            let base_after = apply_part_transform(base, base, mount);
            assert!(close(base_after.0, base.0) && close(base_after.1, base.1));
            let top_after = apply_part_transform(attach, base, mount);
            let (sin, cos) = peak.part(bell_layer).rotate_deg.to_radians().sin_cos();
            let dx = attach.0 - bell_pivot.0;
            let dy = attach.1 - bell_pivot.1;
            let bell_point = (
                bell_pivot.0 + dx * cos - dy * sin,
                bell_pivot.1 + dx * sin + dy * cos,
            );
            let expected = (
                attach.0 + (bell_point.0 - attach.0) * MOUNT_FLEX,
                attach.1 + (bell_point.1 - attach.1) * MOUNT_FLEX,
            );
            assert!(
                close(top_after.0, expected.0),
                "{top_after:?} vs {expected:?}"
            );
            assert!(
                close(top_after.1, expected.1),
                "{top_after:?} vs {expected:?}"
            );
            assert!(
                mount.skew_x_deg.abs() < 10.0,
                "mount twist should stay subtle: {:?}",
                mount.skew_x_deg
            );
        }
    }

    #[test]
    fn splits_all_parts() {
        let prepared = hoist_bell_mounts(CLOCK_SVG).expect("hoist mounts");
        let (_defs, elements) = split_top_level(&prepared).expect("split");
        for expected in [
            "clang",
            "bell_right",
            "bell_left",
            "bell_right_mount",
            "bell_left_mount",
            "leg_right",
            "leg_left",
            "face_background",
            "numbers",
            "minute_grid",
            "bell_holder",
            "frame",
            "hourHand",
            "minuteHand",
            "nub",
        ] {
            assert!(elements.contains_key(expected), "missing part {expected}");
        }
        for layer in LAYERS {
            for id in layer.ids {
                assert!(elements.contains_key(id), "missing layer part {id}");
            }
        }
        assert_eq!(prepared.matches("id=\"rect11611\"").count(), 1);
        assert_eq!(prepared.matches("id=\"rect3855\"").count(), 1);
        assert_eq!(prepared.matches("id=\"bell_right_mount\"").count(), 1);
        assert_eq!(prepared.matches("id=\"bell_left_mount\"").count(), 1);
    }

    #[test]
    fn cache_ids_are_stable_per_slot() {
        assert_eq!(cache_id(ClockSlot::Header), cache_id(ClockSlot::Header));
        assert_eq!(cache_id(ClockSlot::Ringing), cache_id(ClockSlot::Ringing));
        assert_ne!(cache_id(ClockSlot::Header), cache_id(ClockSlot::Ringing));
    }

    #[test]
    fn mount_pose_guards_degenerate_geometry() {
        let zero_height = mount_pose(30.0, (0.0, 0.0), (0.0, 0.0), (0.0, 0.0));
        assert_eq!(zero_height, PartPose::IDENTITY);
        let nan = mount_pose(
            f32::NAN,
            BELL_LEFT_PIVOT,
            BELL_LEFT_MOUNT_ATTACH,
            BELL_LEFT_MOUNT_BASE,
        );
        assert_eq!(nan, PartPose::IDENTITY);
        let extreme = mount_pose(
            170.0,
            BELL_LEFT_PIVOT,
            BELL_LEFT_MOUNT_ATTACH,
            BELL_LEFT_MOUNT_BASE,
        );
        assert!(extreme.scale.1.is_finite() && extreme.skew_x_deg.is_finite());
    }

    #[test]
    fn idle_pose_is_rest() {
        let p = pose(ClockMode::Idle, 1.7, Some((3, 30)));
        assert_eq!(p.root, PartPose::IDENTITY);
        assert!(close(p.part(LAYER_HOUR_HAND).rotate_deg, 105.0));
        assert!(close(p.part(LAYER_MINUTE_HAND).rotate_deg, 180.0));
        for i in [
            LAYER_CLANG,
            LAYER_BELL_LEFT,
            LAYER_BELL_RIGHT,
            LAYER_LEG_LEFT,
            LAYER_LEG_RIGHT,
        ] {
            assert_eq!(p.part(i), PartPose::IDENTITY);
        }
    }

    #[test]
    fn ring_pose_is_periodic_and_finite() {
        let start = pose(ClockMode::Ring, 0.0, Some((6, 15)));
        let period = pose(ClockMode::Ring, RING_PERIOD, Some((6, 15)));
        assert!(close(start.root.rotate_deg, period.root.rotate_deg));
        assert!(close(start.root.translate.1, period.root.translate.1));
        assert!(close(start.root.scale.0, period.root.scale.0));
        assert!(close(
            start.part(LAYER_BELL_LEFT).rotate_deg,
            period.part(LAYER_BELL_LEFT).rotate_deg
        ));
        // Hands advance at normal clock speed, not with the ring loop.
        assert!(close(
            period.part(LAYER_HOUR_HAND).rotate_deg - start.part(LAYER_HOUR_HAND).rotate_deg,
            0.5 * RING_PERIOD / 60.0
        ));
        assert!(close(
            period.part(LAYER_MINUTE_HAND).rotate_deg - start.part(LAYER_MINUTE_HAND).rotate_deg,
            6.0 * RING_PERIOD / 60.0
        ));
        // Boundary continuity.
        let eps = 1e-6;
        let before = pose(ClockMode::Ring, RING_PERIOD - eps, None);
        let after = pose(ClockMode::Ring, RING_PERIOD + eps, None);
        assert!(close(before.root.translate.1, after.root.translate.1));
        assert!(close(before.root.scale.1, after.root.scale.1));
        assert!(close(
            before.part(LAYER_CLANG).rotate_deg,
            after.part(LAYER_CLANG).rotate_deg
        ));
        assert!(close(
            before.part(LAYER_MINUTE_HAND).rotate_deg,
            after.part(LAYER_MINUTE_HAND).rotate_deg
        ));
    }

    #[test]
    fn ring_hands_seek_to_set_alarm_and_tick() {
        let start = pose(ClockMode::Ring, 0.0, Some((7, 30)));
        assert!(close(start.part(LAYER_HOUR_HAND).rotate_deg, 225.0));
        assert!(close(start.part(LAYER_MINUTE_HAND).rotate_deg, 180.0));
        let after_minute = pose(ClockMode::Ring, 60.0, Some((7, 30)));
        assert!(close(after_minute.part(LAYER_HOUR_HAND).rotate_deg, 225.5));
        assert!(close(
            after_minute.part(LAYER_MINUTE_HAND).rotate_deg,
            186.0
        ));
        let after_hour = pose(ClockMode::Ring, 3600.0, Some((7, 30)));
        assert!(close(after_hour.part(LAYER_HOUR_HAND).rotate_deg, 255.0));
        assert!(close_angle(
            after_hour.part(LAYER_MINUTE_HAND).rotate_deg,
            180.0
        ));
    }

    #[test]
    fn ring_hands_seek_from_alarm_to_current_time_in_15s() {
        let alarm = Some((7, 30));
        let wall = (231.0, 188.0);
        let start = pose_with_wall(ClockMode::Ring, 0.0, alarm, Some(wall));
        assert!(close(start.part(LAYER_HOUR_HAND).rotate_deg, 225.0));
        assert!(close(start.part(LAYER_MINUTE_HAND).rotate_deg, 180.0));
        let dash = pose_with_wall(ClockMode::Ring, 2.7, alarm, Some(wall));
        let hesitant = pose_with_wall(ClockMode::Ring, 3.9, alarm, Some(wall));
        assert!(
            hesitant.part(LAYER_MINUTE_HAND).rotate_deg < dash.part(LAYER_MINUTE_HAND).rotate_deg
        );
        let overshoot = pose_with_wall(ClockMode::Ring, 8.8, alarm, Some(wall));
        assert!(
            overshoot.part(LAYER_MINUTE_HAND).rotate_deg > wall.1 + 12.0,
            "minute hand should sweep past the target"
        );
        assert!(
            overshoot.part(LAYER_HOUR_HAND).rotate_deg > wall.0 + 4.0,
            "hour hand should overshoot too"
        );
        let settled = pose_with_wall(ClockMode::Ring, HAND_SEEK_SECS, alarm, Some(wall));
        assert!(close(settled.part(LAYER_HOUR_HAND).rotate_deg, wall.0));
        assert!(close(settled.part(LAYER_MINUTE_HAND).rotate_deg, wall.1));
        // After settling it tracks the live wall angles.
        let later_wall = (232.0, 189.0);
        let later = pose_with_wall(ClockMode::Ring, 42.0, alarm, Some(later_wall));
        assert!(close(later.part(LAYER_HOUR_HAND).rotate_deg, later_wall.0));
        assert!(close(
            later.part(LAYER_MINUTE_HAND).rotate_deg,
            later_wall.1
        ));
    }

    #[test]
    fn ring_hands_start_at_explicit_random_angles() {
        let alarm = Some((7, 30));
        let wall = (231.0, 188.0);
        let start = (40.0, 310.0);
        let pose = pose_with_ring_start(ClockMode::Ring, 0.0, alarm, Some(wall), Some(start));
        assert!(close(pose.part(LAYER_HOUR_HAND).rotate_deg, start.0));
        assert!(close(pose.part(LAYER_MINUTE_HAND).rotate_deg, start.1));
        let overshoot = pose_with_ring_start(ClockMode::Ring, 8.8, alarm, Some(wall), Some(start));
        assert!(
            overshoot.part(LAYER_MINUTE_HAND).rotate_deg > wall.1 + 12.0,
            "random start should still settle through the overshoot choreography"
        );
        let settled = pose_with_ring_start(
            ClockMode::Ring,
            HAND_SEEK_SECS,
            alarm,
            Some(wall),
            Some(start),
        );
        assert!(close(settled.part(LAYER_HOUR_HAND).rotate_deg, wall.0));
        assert!(close(settled.part(LAYER_MINUTE_HAND).rotate_deg, wall.1));
    }

    #[test]
    fn ring_hands_handoff_and_loop_boundaries_are_continuous() {
        let alarm = Some((7, 30));
        let wall = (231.0, 188.0);
        let start = (40.0, 310.0);
        let eps = 1e-3;
        let before = pose_with_ring_start(
            ClockMode::Ring,
            HAND_SEEK_SECS - eps,
            alarm,
            Some(wall),
            Some(start),
        );
        let at = pose_with_ring_start(
            ClockMode::Ring,
            HAND_SEEK_SECS,
            alarm,
            Some(wall),
            Some(start),
        );
        let after = pose_with_ring_start(
            ClockMode::Ring,
            HAND_SEEK_SECS + eps,
            alarm,
            Some(wall),
            Some(start),
        );
        for layer in [LAYER_HOUR_HAND, LAYER_MINUTE_HAND] {
            assert!(close_angle(
                before.part(layer).rotate_deg,
                at.part(layer).rotate_deg
            ));
            assert!(close_angle(
                at.part(layer).rotate_deg,
                after.part(layer).rotate_deg
            ));
        }

        let loop_eps = 1e-6;
        let loop_before = pose_with_ring_start(
            ClockMode::Ring,
            RING_PERIOD - loop_eps,
            alarm,
            Some(wall),
            Some(start),
        );
        let loop_after = pose_with_ring_start(
            ClockMode::Ring,
            RING_PERIOD + loop_eps,
            alarm,
            Some(wall),
            Some(start),
        );
        for layer in [
            LAYER_CLANG,
            LAYER_BELL_LEFT,
            LAYER_BELL_RIGHT,
            LAYER_BELL_HOLDER,
            LAYER_LEG_LEFT,
            LAYER_LEG_RIGHT,
            LAYER_HOUR_HAND,
            LAYER_MINUTE_HAND,
        ] {
            let a = loop_before.part(layer).rotate_deg;
            let b = loop_after.part(layer).rotate_deg;
            assert!(
                (a - b).abs() < 0.01,
                "loop discontinuity on layer {layer}: {a} -> {b}"
            );
        }
    }

    #[test]
    fn hello_starts_and_ends_at_rest() {
        let base = pose(ClockMode::Idle, 0.0, Some((9, 45)));
        let start = pose(ClockMode::Hello, 0.0, Some((9, 45)));
        let end = pose(ClockMode::Hello, HELLO_PERIOD, Some((9, 45)));
        for (a, b) in [(start.root, base.root), (end.root, base.root)] {
            assert!(close(a.rotate_deg, b.rotate_deg));
            assert!(close(a.translate.0, b.translate.0));
            assert!(close(a.translate.1, b.translate.1));
            assert!(close(a.scale.0, b.scale.0));
            assert!(close(a.scale.1, b.scale.1));
        }
        assert!(close_angle(
            start.part(LAYER_MINUTE_HAND).rotate_deg,
            base.part(LAYER_MINUTE_HAND).rotate_deg
        ));
        assert!(close_angle(
            end.part(LAYER_MINUTE_HAND).rotate_deg,
            base.part(LAYER_MINUTE_HAND).rotate_deg
        ));
        assert!(close(start.part(LAYER_BELL_LEFT).rotate_deg, 0.0));
        assert!(close(end.part(LAYER_BELL_LEFT).rotate_deg, 0.0));
        // Mid-animation actually moves.
        let mid = pose(ClockMode::Hello, HELLO_PERIOD * 0.25, Some((9, 45)));
        assert!(mid.root.translate.1 < -0.5);
        assert!(mid.part(LAYER_BELL_LEFT).rotate_deg.abs() > 0.5);
    }
}
