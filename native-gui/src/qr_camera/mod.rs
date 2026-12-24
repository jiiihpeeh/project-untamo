#![cfg_attr(target_os = "android", allow(dead_code))]
// Android uses the native CameraX + Rust `qr_engine` scanner; the camera-rs
// pipeline in this module is only exercised on desktop and test targets.

use tokio::sync::watch;

use crate::app::EventSender;

mod capture;
mod convert;
mod luma;
mod preview;
#[cfg(test)]
mod tests;

pub(crate) const MIN_CAMERA_ZOOM: f32 = 1.0;
pub(crate) const MAX_CAMERA_ZOOM: f32 = 4.0;
const PREVIEW_MAX_WIDTH: usize = 480;
const SCAN_FPS: u32 = 15;
/// Prefer the highest supported resolution up to a sensible 1440p cap so QR
/// modules stay sharp without decoding 12 MP frames every tick.
const MAX_SCAN_PIXELS: u64 = 2560 * 1440;
const FALLBACK_SCAN_RESOLUTION: (u32, u32) = (2560, 1440);

pub(crate) use crate::qr_engine::{LumaFrame, decode_qr_luma_multiscale};
#[cfg(test)]
pub(crate) use crate::qr_engine::{decode_qr_luma, resized_luma};

pub(crate) async fn run_qr_camera(
    generation: u64,
    mut stop: watch::Receiver<bool>,
    zoom: watch::Receiver<f32>,
    events: EventSender,
) {
    capture::run_qr_camera(generation, &mut stop, zoom, events).await;
}
