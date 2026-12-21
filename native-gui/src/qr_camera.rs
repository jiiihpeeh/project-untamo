use std::sync::Arc;
use std::time::Duration;

use camera::{
    CameraError, CameraErrorKind, CameraFacing, CameraSystem, CapabilityKnowledge, CaptureFormat,
    CaptureRequest, ColorRange, ControlId, ControlUnit, ControlValue, DeviceSelector, Frame,
    FrameRate, NegotiationPriority, Orientation, PixelFormat, SessionEvent, SessionState,
    SubscriptionOptions,
};
use tokio::sync::watch;

use crate::app::{AppEvent, EventSender};

const PREVIEW_MAX_WIDTH: usize = 480;
const SCAN_FPS: u32 = 15;
/// `rqrr` grid detection is sensitive to module pixel size, so try a few
/// resolutions around 720p. 1440p frames are still captured, and the preview
/// zoom uses hardware zoom to make the QR larger in the captured frame.
const QR_DECODE_DIMENSIONS: [usize; 4] = [1280, 1024, 896, 1600];
pub(crate) const MIN_CAMERA_ZOOM: f32 = 1.0;
pub(crate) const MAX_CAMERA_ZOOM: f32 = 4.0;
/// Prefer the highest supported resolution up to a sensible 1440p cap so QR
/// modules stay sharp without decoding 12 MP frames every tick.
const MAX_SCAN_PIXELS: u64 = 2560 * 1440;
const FALLBACK_SCAN_RESOLUTION: (u32, u32) = (2560, 1440);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RgbaFrame {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

impl RgbaFrame {
    #[cfg(test)]
    pub(crate) fn downscaled(&self, max_width: usize) -> Self {
        if self.width <= max_width || self.width == 0 || self.height == 0 {
            return self.clone();
        }
        let width = max_width.max(1);
        let height = ((self.height * width) / self.width).max(1);
        let mut rgba = Vec::with_capacity(width * height * 4);
        for y in 0..height {
            let src_y = ((y * self.height) / height).min(self.height - 1);
            for x in 0..width {
                let src_x = ((x * self.width) / width).min(self.width - 1);
                let index = (src_y * self.width + src_x) * 4;
                rgba.extend_from_slice(&self.rgba[index..index + 4]);
            }
        }
        Self {
            width,
            height,
            rgba,
        }
    }
}

/// Platform-independent QR scan worker.
///
/// `camera-rs` provides the native capture backend on each platform (V4L2 on
/// Linux, AVFoundation on macOS/iOS, Media Foundation on Windows, Camera2 on
/// Android) while frame conversion, QR detection (`rqrr`) and preview delivery
/// are shared Rust code.
pub(crate) async fn run_qr_camera(
    generation: u64,
    mut stop: watch::Receiver<bool>,
    zoom: watch::Receiver<f32>,
    events: EventSender,
) {
    let result = scan_camera(generation, &mut stop, zoom, &events).await;
    let stopped = *stop.borrow();
    let error = match result {
        Ok(()) => None,
        Err(_) if stopped => None,
        Err(err) => Some(err),
    };
    events.send(AppEvent::CameraStopped { generation, error });
}

async fn open_camera(
    system: &CameraSystem,
    stop: &mut watch::Receiver<bool>,
) -> Result<Option<camera::Device>, String> {
    let timeout = Duration::from_secs(6);
    let back = tokio::select! {
        _ = wait_stop(stop) => return Ok(None),
        result = system.open_timeout(DeviceSelector::Facing(CameraFacing::Back), timeout) => result,
    };
    match back {
        Ok(device) => Ok(Some(device)),
        Err(error)
            if matches!(
                error.kind(),
                CameraErrorKind::DeviceNotFound
                    | CameraErrorKind::AmbiguousDevice
                    | CameraErrorKind::UnsupportedTarget
                    | CameraErrorKind::Timeout
            ) =>
        {
            tracing::info!(
                "qr camera: back-facing open failed ({error}); falling back to default selector"
            );
            let default = tokio::select! {
                _ = wait_stop(stop) => return Ok(None),
                result = system.open_timeout(DeviceSelector::Default, timeout) => result,
            };
            default.map(Some).map_err(|err| camera_error_message(&err))
        }
        Err(error) => Err(camera_error_message(&error)),
    }
}

fn is_supported_scan_format(format: CaptureFormat) -> bool {
    matches!(
        format,
        CaptureFormat::Yuyv
            | CaptureFormat::Rgb8
            | CaptureFormat::Nv12
            | CaptureFormat::Uyvy
            | CaptureFormat::Gray8
            | CaptureFormat::Mjpeg
    )
}

async fn preferred_scan_resolution(
    system: &CameraSystem,
    device: &camera::Device,
) -> Option<(u32, u32)> {
    let capabilities = system.capabilities(&device.device().id).await.ok()?;
    let modes = match &capabilities.capture_modes {
        CapabilityKnowledge::Known(modes) => modes,
        CapabilityKnowledge::Representative { values, .. } => values,
        CapabilityKnowledge::Unknown { .. } => return None,
    };
    let mut best_under: Option<(u64, u32, u32)> = None;
    let mut smallest_over: Option<(u64, u32, u32)> = None;
    for mode in modes
        .iter()
        .filter(|mode| is_supported_scan_format(mode.format) && mode.width > 0 && mode.height > 0)
    {
        let area = u64::from(mode.width) * u64::from(mode.height);
        if area <= MAX_SCAN_PIXELS {
            let better = best_under.is_none_or(|(best_area, best_w, best_h)| {
                area > best_area
                    || (area == best_area && (mode.width, mode.height) > (best_w, best_h))
            });
            if better {
                best_under = Some((area, mode.width, mode.height));
            }
        } else {
            let better = smallest_over.is_none_or(|(best_area, best_w, best_h)| {
                area < best_area
                    || (area == best_area && (mode.width, mode.height) < (best_w, best_h))
            });
            if better {
                smallest_over = Some((area, mode.width, mode.height));
            }
        }
    }
    best_under
        .or(smallest_over)
        .map(|(_, width, height)| (width, height))
}

async fn scan_camera(
    generation: u64,
    stop: &mut watch::Receiver<bool>,
    zoom: watch::Receiver<f32>,
    events: &EventSender,
) -> Result<(), String> {
    let system = CameraSystem::new();
    tracing::info!("qr camera: opening");
    let Some(mut device) = open_camera(&system, stop).await? else {
        return Ok(());
    };
    tracing::info!("qr camera: opened {:?}", device.device().id);
    let preferred = preferred_scan_resolution(&system, &device).await;
    let (scan_width, scan_height) = preferred.unwrap_or(FALLBACK_SCAN_RESOLUTION);
    tracing::info!("qr camera: requesting {scan_width}x{scan_height}");
    let mut builder = CaptureRequest::builder()
        .preferred_resolution(scan_width, scan_height)
        .preferred_formats([
            CaptureFormat::Yuyv,
            CaptureFormat::Rgb8,
            CaptureFormat::Nv12,
            CaptureFormat::Uyvy,
            CaptureFormat::Gray8,
            CaptureFormat::Mjpeg,
        ])
        .priority(NegotiationPriority::LowCpu)
        .startup_timeout(Duration::from_secs(5));
    if preferred.is_some() {
        builder = builder.exact_resolution(scan_width, scan_height);
    }
    let request = builder.build().map_err(|err| camera_error_message(&err))?;
    tracing::info!("qr camera: starting session");
    let session = tokio::select! {
        _ = wait_stop(stop) => return Ok(()),
        result = device.start(request) => result.map_err(|err| camera_error_message(&err))?,
    };
    tracing::info!("qr camera: session started");
    let result = scan_session(&session, generation, stop, zoom, events).await;
    let _ = session.close().await;
    result
}

async fn scan_session(
    session: &camera::Session,
    generation: u64,
    stop: &mut watch::Receiver<bool>,
    zoom: watch::Receiver<f32>,
    events: &EventSender,
) -> Result<(), String> {
    let hardware_zoom = session
        .controls()
        .await
        .ok()
        .and_then(|controls| {
            controls.into_iter().find(|control| {
                control.id == ControlId::Zoom
                    && control.unit == ControlUnit::Percent
                    && control.writable != Some(false)
                    && control
                        .range
                        .as_ref()
                        .is_some_and(|range| range.max > range.min)
            })
        })
        .and_then(|control| control.range.map(|range| (range.min, range.max)));
    if let Some((_, max)) = hardware_zoom {
        events.send(AppEvent::CameraZoomRange {
            generation,
            max_zoom: (max / 100.0) as f32,
        });
    }
    crate::platform::android_qr_scan_start();
    let (luma_tx, luma_rx) = watch::channel::<Option<Arc<LumaFrame>>>(None);
    let decode_events = events.clone();
    let decode_task = tokio::spawn(async move {
        let mut luma_rx = luma_rx;
        #[cfg(target_os = "android")]
        let mut mlkit_available = true;
        loop {
            if luma_rx.changed().await.is_err() {
                break;
            }
            let frame = luma_rx.borrow_and_update().clone();
            let Some(frame) = frame else {
                continue;
            };
            #[cfg(target_os = "android")]
            if mlkit_available {
                if crate::platform::android_qr_scan_luma(&frame.data, frame.width, frame.height) {
                    continue;
                }
                mlkit_available = false;
            }
            let decoded = tokio::task::spawn_blocking(move || decode_qr_luma_multiscale(&frame))
                .await
                .ok()
                .flatten();
            if let Some(code) = decoded {
                decode_events.send(AppEvent::CameraCode { generation, code });
                break;
            }
        }
    });
    let result = scan_frames(
        session,
        generation,
        stop,
        zoom,
        hardware_zoom,
        events,
        &luma_tx,
    )
    .await;
    crate::platform::android_qr_scan_stop();
    decode_task.abort();
    let _ = decode_task.await;
    result
}

async fn scan_frames(
    session: &camera::Session,
    generation: u64,
    stop: &mut watch::Receiver<bool>,
    zoom: watch::Receiver<f32>,
    mut hardware_zoom: Option<(f64, f64)>,
    events: &EventSender,
    luma_tx: &watch::Sender<Option<Arc<LumaFrame>>>,
) -> Result<(), String> {
    let max_rate = FrameRate::new(SCAN_FPS, 1).map_err(|err| camera_error_message(&err))?;
    let mut frames = session
        .subscribe(SubscriptionOptions::latest().max_rate(max_rate))
        .map_err(|err| camera_error_message(&err))?;
    let mut session_events = session.events();
    let first_frame_deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    let mut received_frame = false;
    let mut conversion_errors = 0usize;
    let mut applied_zoom = f32::NAN;
    loop {
        tokio::select! {
            _ = wait_stop(stop) => return Ok(()),
            _ = tokio::time::sleep_until(first_frame_deadline), if !received_frame => {
                return Err("Timed out waiting for the camera to deliver frames.".to_owned());
            }
            frame = frames.next() => {
                let frame = frame.map_err(|err| camera_error_message(&err))?;
                let requested_zoom = (*zoom.borrow()).clamp(MIN_CAMERA_ZOOM, MAX_CAMERA_ZOOM);
                let mut software_zoom = requested_zoom;
                if let Some((min, max)) = hardware_zoom {
                    software_zoom = 1.0;
                    if (requested_zoom - applied_zoom).abs() > 0.01 {
                        let value = (f64::from(requested_zoom) * 100.0).clamp(min, max);
                        match session
                            .set_control(ControlId::Zoom, ControlValue::Number(value))
                            .await
                        {
                            Ok(()) => applied_zoom = requested_zoom,
                            Err(error) => {
                                tracing::warn!("qr camera: hardware zoom failed: {error}");
                                hardware_zoom = None;
                                applied_zoom = f32::NAN;
                                software_zoom = requested_zoom;
                            }
                        }
                    }
                }
                let preview =
                    match preview_rgba_from_frame(&frame, PREVIEW_MAX_WIDTH, software_zoom) {
                    Ok(preview) => preview,
                    Err(error) => {
                        conversion_errors += 1;
                        if conversion_errors == 1 {
                            tracing::warn!("qr camera: frame conversion failed: {error}");
                        }
                        if conversion_errors >= 4 {
                            return Err(format!("Could not read camera frames: {error}"));
                        }
                        continue;
                    }
                };
                if !received_frame {
                    received_frame = true;
                    let layout = frame.layout();
                    tracing::info!(
                        "qr camera: first frame {}x{}",
                        layout.width,
                        layout.height
                    );
                }
                events.send(AppEvent::CameraPreview {
                    generation,
                    width: preview.width,
                    height: preview.height,
                    rgba: preview.rgba,
                });
                let luma = match luma_from_frame(&frame) {
                    Ok(luma) => luma,
                    Err(error) => {
                        conversion_errors += 1;
                        if conversion_errors == 1 {
                            tracing::warn!("qr camera: frame conversion failed: {error}");
                        }
                        if conversion_errors >= 4 {
                            return Err(format!("Could not read camera frames: {error}"));
                        }
                        continue;
                    }
                };
                let _ = luma_tx.send(Some(Arc::new(luma)));
            }
            event = session_events.next() => {
                match event {
                    Ok(SessionEvent::Lifecycle(SessionState::Failed(error))) => {
                        return Err(camera_error_message(error.as_ref()));
                    }
                    Ok(_) => {}
                    Err(error) => return Err(camera_error_message(&error)),
                }
            }
        }
    }
}

async fn wait_stop(stop: &mut watch::Receiver<bool>) {
    loop {
        if *stop.borrow() {
            return;
        }
        if stop.changed().await.is_err() {
            return;
        }
    }
}

#[cfg(test)]
pub(crate) fn rgba_from_frame(frame: &Frame) -> Result<RgbaFrame, String> {
    let layout = frame.layout();
    let width = layout.width as usize;
    let height = layout.height as usize;
    if width == 0 || height == 0 {
        return Err("Camera returned an empty frame".to_owned());
    }
    let full_range = layout.color.range == ColorRange::Full;
    let rgba = match layout.format {
        PixelFormat::Rgb8
        | PixelFormat::Bgr8
        | PixelFormat::Rgba8
        | PixelFormat::Bgra8
        | PixelFormat::Argb8 => {
            let plane = frame
                .plane(0)
                .ok_or_else(|| "Camera frame is missing pixel data".to_owned())?;
            let plane_layout = layout
                .planes
                .first()
                .ok_or_else(|| "Camera frame is missing plane metadata".to_owned())?;
            let channels = match layout.format {
                PixelFormat::Rgb8 | PixelFormat::Bgr8 => 3,
                _ => 4,
            };
            let step = plane_layout.pixel_stride.max(channels);
            let row_bytes = (width.saturating_sub(1)) * step + channels;
            let stride = plane_layout.row_stride.max(row_bytes);
            validate_plane(plane, stride, row_bytes, height)?;
            let mut out = vec![0u8; width * height * 4];
            for y in 0..height {
                let source_y = source_row(y, height, layout.bottom_up);
                let row = &plane[source_y * stride..];
                for x in 0..width {
                    let start = x * step;
                    let (r, g, b) = match layout.format {
                        PixelFormat::Rgb8 => (row[start], row[start + 1], row[start + 2]),
                        PixelFormat::Bgr8 => (row[start + 2], row[start + 1], row[start]),
                        PixelFormat::Rgba8 => (row[start], row[start + 1], row[start + 2]),
                        PixelFormat::Bgra8 => (row[start + 2], row[start + 1], row[start]),
                        PixelFormat::Argb8 => (row[start + 1], row[start + 2], row[start + 3]),
                        _ => unreachable!(),
                    };
                    let out_start = (y * width + x) * 4;
                    out[out_start] = r;
                    out[out_start + 1] = g;
                    out[out_start + 2] = b;
                    out[out_start + 3] = 255;
                }
            }
            out
        }
        PixelFormat::Gray8 => {
            let plane = frame
                .plane(0)
                .ok_or_else(|| "Camera frame is missing grayscale data".to_owned())?;
            let plane_layout = layout
                .planes
                .first()
                .ok_or_else(|| "Camera frame is missing plane metadata".to_owned())?;
            let step = plane_layout.pixel_stride.max(1);
            let row_bytes = (width.saturating_sub(1)) * step + 1;
            let stride = plane_layout.row_stride.max(row_bytes);
            validate_plane(plane, stride, row_bytes, height)?;
            let mut out = vec![0u8; width * height * 4];
            for y in 0..height {
                let source_y = source_row(y, height, layout.bottom_up);
                let row = &plane[source_y * stride..];
                for x in 0..width {
                    let value = row[x * step];
                    let out_start = (y * width + x) * 4;
                    out[out_start] = value;
                    out[out_start + 1] = value;
                    out[out_start + 2] = value;
                    out[out_start + 3] = 255;
                }
            }
            out
        }
        PixelFormat::Yuyv | PixelFormat::Uyvy => {
            let plane = frame
                .plane(0)
                .ok_or_else(|| "Camera frame is missing YUV data".to_owned())?;
            let plane_layout = layout
                .planes
                .first()
                .ok_or_else(|| "Camera frame is missing plane metadata".to_owned())?;
            let row_bytes = width.div_ceil(2) * 4;
            let stride = plane_layout.row_stride.max(row_bytes);
            validate_plane(plane, stride, row_bytes, height)?;
            let yuyv = layout.format == PixelFormat::Yuyv;
            let mut out = vec![0u8; width * height * 4];
            for y in 0..height {
                let source_y = source_row(y, height, layout.bottom_up);
                let row = &plane[source_y * stride..];
                for pair in 0..width.div_ceil(2) {
                    let base = pair * 4;
                    let (y0, u, y1, v) = if yuyv {
                        (row[base], row[base + 1], row[base + 2], row[base + 3])
                    } else {
                        (row[base + 1], row[base], row[base + 3], row[base + 2])
                    };
                    let x0 = pair * 2;
                    write_rgb(&mut out, width, x0, y, yuv_to_rgb(y0, u, v, full_range));
                    if x0 + 1 < width {
                        write_rgb(&mut out, width, x0 + 1, y, yuv_to_rgb(y1, u, v, full_range));
                    }
                }
            }
            out
        }
        PixelFormat::Nv12 | PixelFormat::Nv21 => {
            if layout.planes.len() < 2 {
                return Err("Camera returned an unsupported NV12/NV21 layout".to_owned());
            }
            let y_plane = frame
                .plane(0)
                .ok_or_else(|| "Camera frame is missing luma data".to_owned())?;
            let uv_plane = frame
                .plane(1)
                .ok_or_else(|| "Camera frame is missing chroma data".to_owned())?;
            let y_layout = &layout.planes[0];
            let uv_layout = &layout.planes[1];
            let y_stride = y_layout.row_stride.max(width);
            validate_plane(y_plane, y_stride, width, height)?;
            let uv_width = width.div_ceil(2) * 2;
            let uv_height = height.div_ceil(2);
            let uv_stride = uv_layout.row_stride.max(uv_width);
            validate_plane(uv_plane, uv_stride, uv_width, uv_height)?;
            let nv12 = layout.format == PixelFormat::Nv12;
            let mut out = vec![0u8; width * height * 4];
            for y in 0..height {
                let source_y = source_row(y, height, layout.bottom_up);
                let y_row = &y_plane[source_y * y_stride..];
                let chroma_y = if layout.bottom_up {
                    uv_height - 1 - (y / 2)
                } else {
                    y / 2
                };
                let uv_row = &uv_plane[chroma_y * uv_stride..];
                for (x, &luma) in y_row.iter().take(width).enumerate() {
                    let uv_x = (x / 2) * 2;
                    let first = uv_row[uv_x];
                    let second = uv_row[uv_x + 1];
                    let (u, v) = if nv12 {
                        (first, second)
                    } else {
                        (second, first)
                    };
                    write_rgb(&mut out, width, x, y, yuv_to_rgb(luma, u, v, full_range));
                }
            }
            out
        }
        PixelFormat::Yuv420p => {
            if layout.planes.len() < 3 {
                return Err("Camera returned an unsupported YUV420p layout".to_owned());
            }
            let y_plane = frame
                .plane(0)
                .ok_or_else(|| "Camera frame is missing luma data".to_owned())?;
            let u_plane = frame
                .plane(1)
                .ok_or_else(|| "Camera frame is missing U data".to_owned())?;
            let v_plane = frame
                .plane(2)
                .ok_or_else(|| "Camera frame is missing V data".to_owned())?;
            let y_layout = &layout.planes[0];
            let u_layout = &layout.planes[1];
            let v_layout = &layout.planes[2];
            let y_stride = y_layout.row_stride.max(width);
            validate_plane(y_plane, y_stride, width, height)?;
            let chroma_width = width.div_ceil(2);
            let chroma_height = height.div_ceil(2);
            let u_step = u_layout.pixel_stride.max(1);
            let v_step = v_layout.pixel_stride.max(1);
            // AImage_getPlaneData lengths end at the last sample byte, which
            // for interleaved pixel_stride=2 U/V planes is one byte shorter
            // than row_stride * height.
            let u_row_bytes = (chroma_width.saturating_sub(1)) * u_step + 1;
            let v_row_bytes = (chroma_width.saturating_sub(1)) * v_step + 1;
            let u_stride = u_layout.row_stride.max(u_row_bytes);
            let v_stride = v_layout.row_stride.max(v_row_bytes);
            validate_plane(u_plane, u_stride, u_row_bytes, chroma_height)?;
            validate_plane(v_plane, v_stride, v_row_bytes, chroma_height)?;
            let mut out = vec![0u8; width * height * 4];
            for y in 0..height {
                let source_y = source_row(y, height, layout.bottom_up);
                let y_row = &y_plane[source_y * y_stride..];
                let chroma_y = if layout.bottom_up {
                    chroma_height - 1 - (y / 2)
                } else {
                    y / 2
                };
                let u_row = &u_plane[chroma_y * u_stride..];
                let v_row = &v_plane[chroma_y * v_stride..];
                for (x, &luma) in y_row.iter().take(width).enumerate() {
                    let chroma_x = x / 2;
                    let u = u_row[chroma_x * u_step];
                    let v = v_row[chroma_x * v_step];
                    write_rgb(&mut out, width, x, y, yuv_to_rgb(luma, u, v, full_range));
                }
            }
            out
        }
        PixelFormat::Mjpeg => {
            let decoded =
                image::load_from_memory_with_format(frame.bytes(), image::ImageFormat::Jpeg)
                    .map_err(|err| format!("Could not decode camera JPEG frame: {err}"))?
                    .to_rgb8();
            let decoded_width = decoded.width() as usize;
            let decoded_height = decoded.height() as usize;
            if decoded_width == 0 || decoded_height == 0 {
                return Err("Camera returned an empty JPEG frame".to_owned());
            }
            let source = decoded.as_raw();
            let mut out = vec![0u8; decoded_width * decoded_height * 4];
            for y in 0..decoded_height {
                let source_y = source_row(y, decoded_height, layout.bottom_up);
                let row = &source[source_y * decoded_width * 3..];
                for x in 0..decoded_width {
                    let start = x * 3;
                    let out_start = (y * decoded_width + x) * 4;
                    out[out_start] = row[start];
                    out[out_start + 1] = row[start + 1];
                    out[out_start + 2] = row[start + 2];
                    out[out_start + 3] = 255;
                }
            }
            let result = RgbaFrame {
                width: decoded_width,
                height: decoded_height,
                rgba: out,
            };
            return Ok(apply_frame_orientation(result, layout.orientation));
        }
        // H264 is a compressed video stream and cannot be used as a still QR frame.
        _ => {
            return Err(format!(
                "Camera format {:?} is not supported for QR scanning",
                layout.format
            ));
        }
    };

    let result = RgbaFrame {
        width,
        height,
        rgba,
    };
    Ok(apply_frame_orientation(result, layout.orientation))
}

fn apply_frame_orientation(frame: RgbaFrame, orientation: Orientation) -> RgbaFrame {
    let explicit = !orientation.rotation_degrees.is_multiple_of(360) || orientation.mirrored;
    let result = if explicit {
        apply_orientation(frame, orientation)
    } else {
        frame
    };
    // camera-rs currently reports rotation 0 for Camera2 frames; Android's
    // back-camera sensor is mounted rotated 90 degrees, so rotate the raw
    // frame clockwise to make the preview upright.
    #[cfg(target_os = "android")]
    let result = if explicit {
        result
    } else {
        apply_orientation(
            result,
            Orientation {
                rotation_degrees: 90,
                mirrored: false,
            },
        )
    };
    result
}

fn validate_plane(
    plane: &[u8],
    stride: usize,
    row_bytes: usize,
    height: usize,
) -> Result<(), String> {
    if height == 0 || stride < row_bytes {
        return Err("Camera frame has an invalid stride".to_owned());
    }
    let needed = stride
        .checked_mul(height - 1)
        .and_then(|prefix| prefix.checked_add(row_bytes))
        .ok_or_else(|| "Camera frame dimensions overflowed".to_owned())?;
    if plane.len() < needed {
        return Err("Camera frame plane is truncated".to_owned());
    }
    Ok(())
}

fn source_row(row: usize, height: usize, bottom_up: bool) -> usize {
    if bottom_up { height - 1 - row } else { row }
}

fn write_rgb(out: &mut [u8], width: usize, x: usize, y: usize, rgb: [u8; 3]) {
    let start = (y * width + x) * 4;
    out[start] = rgb[0];
    out[start + 1] = rgb[1];
    out[start + 2] = rgb[2];
    out[start + 3] = 255;
}

fn yuv_to_rgb(y: u8, u: u8, v: u8, full_range: bool) -> [u8; 3] {
    let luma = if full_range {
        y as i32
    } else {
        ((y as i32 - 16) * 255 / 219).clamp(0, 255)
    };
    let d = u as i32 - 128;
    let e = v as i32 - 128;
    let r = (luma + (359 * e) / 256).clamp(0, 255) as u8;
    let g = (luma - (88 * d + 183 * e) / 256).clamp(0, 255) as u8;
    let b = (luma + (454 * d) / 256).clamp(0, 255) as u8;
    [r, g, b]
}

fn apply_orientation(frame: RgbaFrame, orientation: Orientation) -> RgbaFrame {
    let rotation = orientation.rotation_degrees % 360;
    let (mut width, mut height, mut rgba) = (frame.width, frame.height, frame.rgba);
    if rotation != 0 {
        let (out_width, out_height) = if rotation == 180 {
            (width, height)
        } else {
            (height, width)
        };
        let mut out = vec![0u8; width * height * 4];
        for y in 0..height {
            for x in 0..width {
                let (dest_x, dest_y) = match rotation {
                    90 => (height - 1 - y, x),
                    180 => (width - 1 - x, height - 1 - y),
                    270 => (y, width - 1 - x),
                    _ => (x, y),
                };
                let src = (y * width + x) * 4;
                let dst = (dest_y * out_width + dest_x) * 4;
                out[dst..dst + 4].copy_from_slice(&rgba[src..src + 4]);
            }
        }
        width = out_width;
        height = out_height;
        rgba = out;
    }
    if orientation.mirrored {
        let stride = width * 4;
        for y in 0..height {
            for x in 0..width / 2 {
                let left = y * stride + x * 4;
                let right = y * stride + (width - 1 - x) * 4;
                let mut temp = [0u8; 4];
                temp.copy_from_slice(&rgba[left..left + 4]);
                rgba.copy_within(right..right + 4, left);
                rgba[right..right + 4].copy_from_slice(&temp);
            }
        }
    }
    RgbaFrame {
        width,
        height,
        rgba,
    }
}

#[derive(Clone, Debug)]
pub(crate) struct LumaFrame {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

/// Extract grayscale pixels directly from the camera frame planes. This avoids
/// converting a high-resolution frame to RGBA just to run QR detection.
pub(crate) fn luma_from_frame(frame: &Frame) -> Result<LumaFrame, String> {
    let layout = frame.layout();
    let width = layout.width as usize;
    let height = layout.height as usize;
    if width == 0 || height == 0 {
        return Err("Camera returned an empty frame".to_owned());
    }
    let data = match layout.format {
        PixelFormat::Gray8 | PixelFormat::Nv12 | PixelFormat::Nv21 | PixelFormat::Yuv420p => {
            let plane = frame
                .plane(0)
                .ok_or_else(|| "Camera frame is missing luma data".to_owned())?;
            let plane_layout = layout
                .planes
                .first()
                .ok_or_else(|| "Camera frame is missing plane metadata".to_owned())?;
            let step = plane_layout.pixel_stride.max(1);
            let row_bytes = (width.saturating_sub(1)) * step + 1;
            let stride = plane_layout.row_stride.max(row_bytes);
            validate_plane(plane, stride, row_bytes, height)?;
            let mut out = Vec::with_capacity(width * height);
            for y in 0..height {
                let source_y = source_row(y, height, layout.bottom_up);
                let row = &plane[source_y * stride..];
                for x in 0..width {
                    out.push(row[x * step]);
                }
            }
            out
        }
        PixelFormat::Yuyv | PixelFormat::Uyvy => {
            let plane = frame
                .plane(0)
                .ok_or_else(|| "Camera frame is missing YUV data".to_owned())?;
            let plane_layout = layout
                .planes
                .first()
                .ok_or_else(|| "Camera frame is missing plane metadata".to_owned())?;
            let row_bytes = width.div_ceil(2) * 4;
            let stride = plane_layout.row_stride.max(row_bytes);
            validate_plane(plane, stride, row_bytes, height)?;
            let yuyv = layout.format == PixelFormat::Yuyv;
            let mut out = Vec::with_capacity(width * height);
            for y in 0..height {
                let source_y = source_row(y, height, layout.bottom_up);
                let row = &plane[source_y * stride..];
                for pair in 0..width.div_ceil(2) {
                    let base = pair * 4;
                    let (y0, y1) = if yuyv {
                        (row[base], row[base + 2])
                    } else {
                        (row[base + 1], row[base + 3])
                    };
                    let x0 = pair * 2;
                    out.push(y0);
                    if x0 + 1 < width {
                        out.push(y1);
                    }
                }
            }
            out
        }
        PixelFormat::Rgb8
        | PixelFormat::Bgr8
        | PixelFormat::Rgba8
        | PixelFormat::Bgra8
        | PixelFormat::Argb8 => {
            let plane = frame
                .plane(0)
                .ok_or_else(|| "Camera frame is missing pixel data".to_owned())?;
            let plane_layout = layout
                .planes
                .first()
                .ok_or_else(|| "Camera frame is missing plane metadata".to_owned())?;
            let channels = match layout.format {
                PixelFormat::Rgb8 | PixelFormat::Bgr8 => 3,
                _ => 4,
            };
            let step = plane_layout.pixel_stride.max(channels);
            let row_bytes = (width.saturating_sub(1)) * step + channels;
            let stride = plane_layout.row_stride.max(row_bytes);
            validate_plane(plane, stride, row_bytes, height)?;
            let mut out = Vec::with_capacity(width * height);
            for y in 0..height {
                let source_y = source_row(y, height, layout.bottom_up);
                let row = &plane[source_y * stride..];
                for x in 0..width {
                    let start = x * step;
                    let (r, g, b) = match layout.format {
                        PixelFormat::Rgb8 => (row[start], row[start + 1], row[start + 2]),
                        PixelFormat::Bgr8 => (row[start + 2], row[start + 1], row[start]),
                        PixelFormat::Rgba8 => (row[start], row[start + 1], row[start + 2]),
                        PixelFormat::Bgra8 => (row[start + 2], row[start + 1], row[start]),
                        PixelFormat::Argb8 => (row[start + 1], row[start + 2], row[start + 3]),
                        _ => unreachable!(),
                    };
                    out.push(
                        ((77 * u32::from(r) + 150 * u32::from(g) + 29 * u32::from(b)) >> 8) as u8,
                    );
                }
            }
            out
        }
        PixelFormat::Mjpeg => {
            let decoded =
                image::load_from_memory_with_format(frame.bytes(), image::ImageFormat::Jpeg)
                    .map_err(|err| format!("Could not decode camera JPEG frame: {err}"))?
                    .to_rgb8();
            let decoded_width = decoded.width() as usize;
            let decoded_height = decoded.height() as usize;
            if decoded_width == 0 || decoded_height == 0 {
                return Err("Camera returned an empty JPEG frame".to_owned());
            }
            let mut out = Vec::with_capacity(decoded_width * decoded_height);
            for y in 0..decoded_height {
                let source_y = source_row(y, decoded_height, layout.bottom_up);
                for x in 0..decoded_width {
                    let pixel = decoded.get_pixel(x as u32, source_y as u32);
                    out.push(
                        ((77 * u32::from(pixel[0])
                            + 150 * u32::from(pixel[1])
                            + 29 * u32::from(pixel[2]))
                            >> 8) as u8,
                    );
                }
            }
            return Ok(LumaFrame {
                width: decoded_width,
                height: decoded_height,
                data: out,
            });
        }
        _ => {
            return Err(format!(
                "Camera format {:?} is not supported for QR scanning",
                layout.format
            ));
        }
    };
    Ok(LumaFrame {
        width,
        height,
        data,
    })
}

struct PlaneSlice<'a> {
    data: &'a [u8],
    row_stride: usize,
    pixel_stride: usize,
}

enum PreviewSource<'a> {
    Rgb {
        plane: PlaneSlice<'a>,
        height: usize,
        format: PixelFormat,
        bottom_up: bool,
    },
    Gray {
        plane: PlaneSlice<'a>,
        height: usize,
        bottom_up: bool,
    },
    Yuyv {
        plane: PlaneSlice<'a>,
        height: usize,
        yuyv: bool,
        bottom_up: bool,
    },
    Nv12 {
        y: PlaneSlice<'a>,
        uv: PlaneSlice<'a>,
        height: usize,
        nv12: bool,
        bottom_up: bool,
    },
    Yuv420p {
        y: PlaneSlice<'a>,
        u: PlaneSlice<'a>,
        v: PlaneSlice<'a>,
        height: usize,
        bottom_up: bool,
    },
    Mjpeg {
        image: image::RgbImage,
        bottom_up: bool,
    },
}

impl<'a> PreviewSource<'a> {
    fn new(frame: &'a Frame) -> Result<Self, String> {
        let layout = frame.layout();
        let width = layout.width as usize;
        let height = layout.height as usize;
        let plane = |index: usize, name: &str| {
            frame
                .plane(index)
                .ok_or_else(|| format!("Camera frame is missing {name}"))
        };
        let plane_layout = |index: usize| {
            layout
                .planes
                .get(index)
                .ok_or_else(|| "Camera frame is missing plane metadata".to_owned())
        };
        match layout.format {
            PixelFormat::Rgb8
            | PixelFormat::Bgr8
            | PixelFormat::Rgba8
            | PixelFormat::Bgra8
            | PixelFormat::Argb8 => {
                let data = plane(0, "pixel data")?;
                let meta = plane_layout(0)?;
                let channels = match layout.format {
                    PixelFormat::Rgb8 | PixelFormat::Bgr8 => 3,
                    _ => 4,
                };
                let step = meta.pixel_stride.max(channels);
                let row_bytes = (width.saturating_sub(1)) * step + channels;
                let stride = meta.row_stride.max(row_bytes);
                validate_plane(data, stride, row_bytes, height)?;
                Ok(Self::Rgb {
                    plane: PlaneSlice {
                        data,
                        row_stride: stride,
                        pixel_stride: step,
                    },
                    height,
                    format: layout.format,
                    bottom_up: layout.bottom_up,
                })
            }
            PixelFormat::Gray8 => {
                let data = plane(0, "grayscale data")?;
                let meta = plane_layout(0)?;
                let step = meta.pixel_stride.max(1);
                let row_bytes = (width.saturating_sub(1)) * step + 1;
                let stride = meta.row_stride.max(row_bytes);
                validate_plane(data, stride, row_bytes, height)?;
                Ok(Self::Gray {
                    plane: PlaneSlice {
                        data,
                        row_stride: stride,
                        pixel_stride: step,
                    },
                    height,
                    bottom_up: layout.bottom_up,
                })
            }
            PixelFormat::Yuyv | PixelFormat::Uyvy => {
                let data = plane(0, "YUV data")?;
                let meta = plane_layout(0)?;
                let row_bytes = width.div_ceil(2) * 4;
                let stride = meta.row_stride.max(row_bytes);
                validate_plane(data, stride, row_bytes, height)?;
                Ok(Self::Yuyv {
                    plane: PlaneSlice {
                        data,
                        row_stride: stride,
                        pixel_stride: 1,
                    },
                    height,
                    yuyv: layout.format == PixelFormat::Yuyv,
                    bottom_up: layout.bottom_up,
                })
            }
            PixelFormat::Nv12 | PixelFormat::Nv21 => {
                let y_data = plane(0, "luma data")?;
                let y_meta = plane_layout(0)?;
                let y_stride = y_meta.row_stride.max(width);
                validate_plane(y_data, y_stride, width, height)?;
                let uv_data = plane(1, "chroma data")?;
                let uv_meta = plane_layout(1)?;
                let uv_width = width.div_ceil(2) * 2;
                let uv_height = height.div_ceil(2);
                let uv_stride = uv_meta.row_stride.max(uv_width);
                validate_plane(uv_data, uv_stride, uv_width, uv_height)?;
                Ok(Self::Nv12 {
                    y: PlaneSlice {
                        data: y_data,
                        row_stride: y_stride,
                        pixel_stride: y_meta.pixel_stride.max(1),
                    },
                    uv: PlaneSlice {
                        data: uv_data,
                        row_stride: uv_stride,
                        pixel_stride: 2,
                    },
                    height,
                    nv12: layout.format == PixelFormat::Nv12,
                    bottom_up: layout.bottom_up,
                })
            }
            PixelFormat::Yuv420p => {
                let y_data = plane(0, "luma data")?;
                let y_meta = plane_layout(0)?;
                let y_stride = y_meta.row_stride.max(width);
                validate_plane(y_data, y_stride, width, height)?;
                let u_data = plane(1, "U data")?;
                let u_meta = plane_layout(1)?;
                let v_data = plane(2, "V data")?;
                let v_meta = plane_layout(2)?;
                let chroma_width = width.div_ceil(2);
                let chroma_height = height.div_ceil(2);
                let u_step = u_meta.pixel_stride.max(1);
                let v_step = v_meta.pixel_stride.max(1);
                let u_row_bytes = (chroma_width.saturating_sub(1)) * u_step + 1;
                let v_row_bytes = (chroma_width.saturating_sub(1)) * v_step + 1;
                let u_stride = u_meta.row_stride.max(u_row_bytes);
                let v_stride = v_meta.row_stride.max(v_row_bytes);
                validate_plane(u_data, u_stride, u_row_bytes, chroma_height)?;
                validate_plane(v_data, v_stride, v_row_bytes, chroma_height)?;
                Ok(Self::Yuv420p {
                    y: PlaneSlice {
                        data: y_data,
                        row_stride: y_stride,
                        pixel_stride: y_meta.pixel_stride.max(1),
                    },
                    u: PlaneSlice {
                        data: u_data,
                        row_stride: u_stride,
                        pixel_stride: u_step,
                    },
                    v: PlaneSlice {
                        data: v_data,
                        row_stride: v_stride,
                        pixel_stride: v_step,
                    },
                    height,
                    bottom_up: layout.bottom_up,
                })
            }
            PixelFormat::Mjpeg => {
                let decoded =
                    image::load_from_memory_with_format(frame.bytes(), image::ImageFormat::Jpeg)
                        .map_err(|err| format!("Could not decode camera JPEG frame: {err}"))?
                        .to_rgb8();
                if decoded.width() == 0 || decoded.height() == 0 {
                    return Err("Camera returned an empty JPEG frame".to_owned());
                }
                Ok(Self::Mjpeg {
                    image: decoded,
                    bottom_up: layout.bottom_up,
                })
            }
            _ => Err(format!(
                "Camera format {:?} is not supported for QR scanning",
                layout.format
            )),
        }
    }

    fn sample(&self, sx: usize, sy: usize, full_range: bool) -> [u8; 3] {
        match self {
            Self::Rgb {
                plane,
                height,
                format,
                bottom_up,
                ..
            } => {
                let source_y = source_row(sy, *height, *bottom_up);
                let row = &plane.data[source_y * plane.row_stride..];
                let start = sx * plane.pixel_stride;
                match format {
                    PixelFormat::Rgb8 => [row[start], row[start + 1], row[start + 2]],
                    PixelFormat::Bgr8 => [row[start + 2], row[start + 1], row[start]],
                    PixelFormat::Rgba8 => [row[start], row[start + 1], row[start + 2]],
                    PixelFormat::Bgra8 => [row[start + 2], row[start + 1], row[start]],
                    PixelFormat::Argb8 => [row[start + 1], row[start + 2], row[start + 3]],
                    _ => unreachable!(),
                }
            }
            Self::Gray {
                plane,
                height,
                bottom_up,
                ..
            } => {
                let source_y = source_row(sy, *height, *bottom_up);
                let value = plane.data[source_y * plane.row_stride + sx * plane.pixel_stride];
                [value, value, value]
            }
            Self::Yuyv {
                plane,
                height,
                yuyv,
                bottom_up,
                ..
            } => {
                let source_y = source_row(sy, *height, *bottom_up);
                let row = &plane.data[source_y * plane.row_stride..];
                let pair = sx / 2;
                let base = pair * 4;
                let (y0, u, y1, v) = if *yuyv {
                    (row[base], row[base + 1], row[base + 2], row[base + 3])
                } else {
                    (row[base + 1], row[base], row[base + 3], row[base + 2])
                };
                let luma = if sx.is_multiple_of(2) { y0 } else { y1 };
                yuv_to_rgb(luma, u, v, full_range)
            }
            Self::Nv12 {
                y,
                uv,
                height,
                nv12,
                bottom_up,
            } => {
                let source_y = source_row(sy, *height, *bottom_up);
                let luma = y.data[source_y * y.row_stride + sx * y.pixel_stride];
                let uv_height = height.div_ceil(2);
                let chroma_y = if *bottom_up {
                    uv_height - 1 - (sy / 2)
                } else {
                    sy / 2
                };
                let uv_x = (sx / 2) * 2;
                let row = &uv.data[chroma_y * uv.row_stride..];
                let first = row[uv_x];
                let second = row[uv_x + 1];
                let (u, v) = if *nv12 {
                    (first, second)
                } else {
                    (second, first)
                };
                yuv_to_rgb(luma, u, v, full_range)
            }
            Self::Yuv420p {
                y,
                u,
                v,
                height,
                bottom_up,
                ..
            } => {
                let source_y = source_row(sy, *height, *bottom_up);
                let luma = y.data[source_y * y.row_stride + sx * y.pixel_stride];
                let chroma_height = height.div_ceil(2);
                let chroma_y = if *bottom_up {
                    chroma_height - 1 - (sy / 2)
                } else {
                    sy / 2
                };
                let chroma_x = sx / 2;
                let u_value = u.data[chroma_y * u.row_stride + chroma_x * u.pixel_stride];
                let v_value = v.data[chroma_y * v.row_stride + chroma_x * v.pixel_stride];
                yuv_to_rgb(luma, u_value, v_value, full_range)
            }
            Self::Mjpeg { image, bottom_up } => {
                let height = image.height() as usize;
                let source_y = source_row(sy, height, *bottom_up).min(height - 1);
                let source_x = sx.min(image.width() as usize - 1);
                let pixel = image.get_pixel(source_x as u32, source_y as u32);
                [pixel[0], pixel[1], pixel[2]]
            }
        }
    }
}

pub(crate) fn preview_rgba_from_frame(
    frame: &Frame,
    max_width: usize,
    zoom: f32,
) -> Result<RgbaFrame, String> {
    let layout = frame.layout();
    let source_width = layout.width as usize;
    let source_height = layout.height as usize;
    if source_width == 0 || source_height == 0 {
        return Err("Camera returned an empty frame".to_owned());
    }
    let source = PreviewSource::new(frame)?;
    let full_range = layout.color.range == ColorRange::Full;
    let (width, height) = if source_width <= max_width {
        (source_width, source_height)
    } else {
        let width = max_width.max(1);
        (width, ((source_height * width) / source_width).max(1))
    };
    let zoom = zoom.clamp(MIN_CAMERA_ZOOM, MAX_CAMERA_ZOOM);
    let crop_width = ((source_width as f32) / zoom).round().max(1.0) as usize;
    let crop_height = ((source_height as f32) / zoom).round().max(1.0) as usize;
    let crop_left = (source_width - crop_width) / 2;
    let crop_top = (source_height - crop_height) / 2;
    let mut rgba = vec![0u8; width * height * 4];
    for y in 0..height {
        let sy = crop_top + ((y * crop_height) / height).min(crop_height - 1);
        for x in 0..width {
            let sx = crop_left + ((x * crop_width) / width).min(crop_width - 1);
            write_rgb(&mut rgba, width, x, y, source.sample(sx, sy, full_range));
        }
    }
    let preview = RgbaFrame {
        width,
        height,
        rgba,
    };
    Ok(apply_frame_orientation(preview, layout.orientation))
}

fn resized_luma(frame: &LumaFrame, max_dimension: usize) -> LumaFrame {
    let longest = frame.width.max(frame.height);
    if frame.width == 0 || frame.height == 0 || longest == max_dimension {
        return frame.clone();
    }
    let scale = max_dimension as f32 / longest as f32;
    let width = ((frame.width as f32 * scale).round() as usize).max(1);
    let height = ((frame.height as f32 * scale).round() as usize).max(1);
    let mut data = vec![0u8; width * height];
    if width <= frame.width && height <= frame.height {
        for y in 0..height {
            let y0 = y * frame.height / height;
            let y1 = (((y + 1) * frame.height) / height)
                .max(y0 + 1)
                .min(frame.height);
            for x in 0..width {
                let x0 = x * frame.width / width;
                let x1 = (((x + 1) * frame.width) / width)
                    .max(x0 + 1)
                    .min(frame.width);
                let mut sum = 0u32;
                let mut count = 0u32;
                for source_y in y0..y1 {
                    let row = &frame.data[source_y * frame.width..];
                    for &value in &row[x0..x1] {
                        sum += u32::from(value);
                        count += 1;
                    }
                }
                data[y * width + x] = (sum / count.max(1)) as u8;
            }
        }
    } else {
        for y in 0..height {
            let source_y = (y * frame.height / height).min(frame.height - 1);
            let row = &frame.data[source_y * frame.width..];
            for x in 0..width {
                let source_x = (x * frame.width / width).min(frame.width - 1);
                data[y * width + x] = row[source_x];
            }
        }
    }
    LumaFrame {
        width,
        height,
        data,
    }
}

pub(crate) fn decode_qr_luma_multiscale(frame: &LumaFrame) -> Option<String> {
    let mut previous = (0usize, 0usize);
    for target in QR_DECODE_DIMENSIONS {
        let scaled = resized_luma(frame, target);
        let dimensions = (scaled.width, scaled.height);
        if dimensions == previous {
            continue;
        }
        previous = dimensions;
        if let Some(code) = decode_qr_luma(&scaled) {
            return Some(code);
        }
    }
    None
}

pub(crate) fn decode_qr_luma(frame: &LumaFrame) -> Option<String> {
    if frame.width == 0 || frame.height == 0 || frame.data.len() < frame.width * frame.height {
        return None;
    }
    let mut prepared =
        rqrr::PreparedImage::prepare_from_greyscale(frame.width, frame.height, |x, y| {
            frame.data[y * frame.width + x]
        });
    let grids = prepared.detect_grids();
    for grid in grids {
        if let Ok((_meta, content)) = grid.decode()
            && !content.is_empty()
        {
            return Some(content);
        }
    }
    None
}

#[cfg(test)]
pub(crate) fn decode_qr(frame: &RgbaFrame) -> Option<String> {
    if frame.width == 0 || frame.height == 0 || frame.rgba.len() < frame.width * frame.height * 4 {
        return None;
    }
    let mut prepared =
        rqrr::PreparedImage::prepare_from_greyscale(frame.width, frame.height, |x, y| {
            let index = (y * frame.width + x) * 4;
            let r = frame.rgba[index] as u32;
            let g = frame.rgba[index + 1] as u32;
            let b = frame.rgba[index + 2] as u32;
            ((77 * r + 150 * g + 29 * b) >> 8) as u8
        });
    let grids = prepared.detect_grids();
    for grid in grids {
        if let Ok((_meta, content)) = grid.decode()
            && !content.is_empty()
        {
            return Some(content);
        }
    }
    None
}

fn camera_error_message(error: &CameraError) -> String {
    match error.kind() {
        CameraErrorKind::PermissionRequired
        | CameraErrorKind::PermissionDenied
        | CameraErrorKind::PermissionManagedExternally => {
            "Camera permission is required to scan QR codes. Allow camera access and try again."
                .to_owned()
        }
        CameraErrorKind::DeviceNotFound => "No camera was found on this device.".to_owned(),
        CameraErrorKind::DeviceBusy => {
            "The camera is already in use by another application.".to_owned()
        }
        CameraErrorKind::Timeout => "Timed out while starting the camera.".to_owned(),
        CameraErrorKind::UnsupportedFormat => {
            format!("The camera does not support a format usable for QR scanning ({error}).")
        }
        CameraErrorKind::DeviceOpenFailed
        | CameraErrorKind::BackendFailure
        | CameraErrorKind::MultipleBackendsFailed
        | CameraErrorKind::StreamFailure => format!("Could not start the camera: {error}"),
        _ => format!("Camera error: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn qr_image(payload: &str) -> RgbaFrame {
        let code = qrcode::QrCode::new(payload.as_bytes()).unwrap();
        let image = code
            .render::<image::Luma<u8>>()
            .quiet_zone(true)
            .min_dimensions(240, 240)
            .build();
        let width = image.width() as usize;
        let height = image.height() as usize;
        let mut rgba = Vec::with_capacity(width * height * 4);
        for luma in image.into_raw() {
            rgba.extend_from_slice(&[luma, luma, luma, 255]);
        }
        RgbaFrame {
            width,
            height,
            rgba,
        }
    }

    #[test]
    fn yuv_chroma_plane_length_allows_last_sample_only() {
        // 640x480 YUV_420_888 interleaved U/V planes can report a length that
        // ends at the final sample byte rather than the full row stride.
        let plane = vec![128u8; 240 * 640 - 1];
        assert!(validate_plane(&plane, 640, 639, 240).is_ok());
        assert!(validate_plane(&plane[..plane.len() - 1], 640, 639, 240).is_err());
    }

    #[test]
    fn decodes_qr_payload_from_rgba_frame() {
        let payload = r#"{"token":"qr-token-123","server":"http://localhost:3001"}"#;
        let frame = qr_image(payload);
        assert_eq!(decode_qr(&frame).as_deref(), Some(payload));
    }

    fn luma_qr_image(payload: &str) -> LumaFrame {
        let frame = qr_image(payload);
        let data = frame
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|pixel| {
                ((77 * u32::from(pixel[0]) + 150 * u32::from(pixel[1]) + 29 * u32::from(pixel[2]))
                    >> 8) as u8
            })
            .collect();
        LumaFrame {
            width: frame.width,
            height: frame.height,
            data,
        }
    }

    #[test]
    fn decodes_qr_payload_from_luma_and_rotated_luma() {
        let payload = r#"{"token":"qr-token-123","server":"http://localhost:3001"}"#;
        let frame = luma_qr_image(payload);
        assert_eq!(decode_qr_luma(&frame).as_deref(), Some(payload));

        for rotation in [90, 180, 270] {
            let rotated = apply_orientation(
                qr_image(payload),
                Orientation {
                    rotation_degrees: rotation,
                    mirrored: false,
                },
            );
            let data = rotated
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .map(|pixel| pixel[0])
                .collect();
            let rotated = LumaFrame {
                width: rotated.width,
                height: rotated.height,
                data,
            };
            assert_eq!(
                decode_qr_luma(&rotated).as_deref(),
                Some(payload),
                "failed to decode QR rotated by {rotation} degrees"
            );
        }
    }

    #[test]
    fn downscaled_preview_preserves_aspect_and_alpha() {
        let frame = RgbaFrame {
            width: 4,
            height: 2,
            rgba: vec![
                10, 20, 30, 255, 11, 21, 31, 255, 12, 22, 32, 255, 13, 23, 33, 255, 40, 50, 60,
                255, 41, 51, 61, 255, 42, 52, 62, 255, 43, 53, 63, 255,
            ],
        };
        let preview = frame.downscaled(2);
        assert_eq!((preview.width, preview.height), (2, 1));
        assert_eq!(preview.rgba.len(), 8);
        assert_eq!(preview.rgba[3], 255);
    }

    #[test]
    fn yuv_conversion_handles_white_black_and_neutral_chroma() {
        assert_eq!(yuv_to_rgb(235, 128, 128, false), [255, 255, 255]);
        assert_eq!(yuv_to_rgb(16, 128, 128, false), [0, 0, 0]);
        assert_eq!(yuv_to_rgb(235, 128, 128, true), [235, 235, 235]);
        let red = yuv_to_rgb(81, 90, 240, false);
        assert!(red[0] > 200 && red[1] < 60 && red[2] < 60);
    }

    #[test]
    fn orientation_rotation_swaps_dimensions_and_moves_pixels() {
        let frame = RgbaFrame {
            width: 2,
            height: 1,
            rgba: vec![1, 0, 0, 255, 2, 0, 0, 255],
        };
        let rotated = apply_orientation(
            frame,
            Orientation {
                rotation_degrees: 90,
                mirrored: false,
            },
        );
        assert_eq!((rotated.width, rotated.height), (1, 2));
        assert_eq!(&rotated.rgba[0..4], &[1, 0, 0, 255]);
        assert_eq!(&rotated.rgba[4..8], &[2, 0, 0, 255]);
    }

    #[test]
    fn decodes_downscaled_luma_qr_payload() {
        let payload = r#"{"token":"qr-token-123","server":"http://localhost:3001"}"#;
        let frame = luma_qr_image(payload);
        let scaled = resized_luma(&frame, 160);
        assert!(scaled.width.max(scaled.height) <= 160);
        assert_eq!(decode_qr_luma(&scaled).as_deref(), Some(payload));
    }

    #[test]
    fn multiscale_decoder_finds_qr_at_scale_sensitive_size() {
        let payload = r#"{"token":"qr-token-123","server":"http://localhost:3001"}"#;
        let qr = qr_image(payload);
        let qr_gray = image::GrayImage::from_fn(qr.width as u32, qr.height as u32, |x, y| {
            let index = (y as usize * qr.width + x as usize) * 4;
            image::Luma([qr.rgba[index]])
        });
        let small =
            image::imageops::resize(&qr_gray, 150, 150, image::imageops::FilterType::Triangle);
        let (width, height) = (1280usize, 960usize);
        let mut data = vec![140u8; width * height];
        let left = (width - 150) / 2;
        let top = (height - 150) / 2;
        for y in 0..150 {
            for x in 0..150 {
                data[(top + y) * width + left + x] = small.get_pixel(x as u32, y as u32)[0];
            }
        }
        let frame = LumaFrame {
            width,
            height,
            data,
        };
        assert_eq!(decode_qr_luma_multiscale(&frame).as_deref(), Some(payload));
    }

    #[tokio::test]
    async fn synthetic_camera_frame_previews_and_luma_are_smaller() {
        let system = CameraSystem::synthetic();
        let request = CaptureRequest::builder()
            .preferred_resolution(32, 24)
            .build()
            .unwrap();
        let mut capture = system
            .capture(DeviceSelector::Default)
            .request(request)
            .start()
            .await
            .unwrap();
        let frame = capture.next_frame().await.unwrap();
        let luma = luma_from_frame(&frame).unwrap();
        assert_eq!((luma.width, luma.height), (32, 24));
        assert_eq!(luma.data.len(), 32 * 24);
        let preview = preview_rgba_from_frame(&frame, 16, 1.0).unwrap();
        assert_eq!((preview.width, preview.height), (16, 12));
        assert_eq!(preview.rgba.len(), 16 * 12 * 4);
        capture.close().await.unwrap();
    }

    #[tokio::test]
    async fn synthetic_camera_frame_converts_to_rgba() {
        let system = CameraSystem::synthetic();
        let request = CaptureRequest::builder()
            .preferred_resolution(32, 24)
            .build()
            .unwrap();
        let mut capture = system
            .capture(DeviceSelector::Default)
            .request(request)
            .start()
            .await
            .unwrap();
        let frame = capture.next_frame().await.unwrap();
        let rgba = rgba_from_frame(&frame).unwrap();
        assert_eq!((rgba.width, rgba.height), (32, 24));
        assert_eq!(rgba.rgba.len(), 32 * 24 * 4);
        capture.close().await.unwrap();
    }
}
