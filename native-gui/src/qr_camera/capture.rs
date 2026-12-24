use std::sync::Arc;
use std::time::Duration;

use camera::{
    CameraError, CameraErrorKind, CameraFacing, CameraSystem, CapabilityKnowledge, CaptureFormat,
    CaptureRequest, ControlId, ControlUnit, ControlValue, DeviceSelector, FrameRate,
    NegotiationPriority, SessionEvent, SessionState, SubscriptionOptions,
};
use tokio::sync::watch;

use crate::app::{AppEvent, EventSender};

use super::luma::luma_from_frame;
use super::preview::preview_rgba_from_frame;
use super::{
    FALLBACK_SCAN_RESOLUTION, LumaFrame, MAX_CAMERA_ZOOM, MAX_SCAN_PIXELS, MIN_CAMERA_ZOOM,
    PREVIEW_MAX_WIDTH, SCAN_FPS, decode_qr_luma_multiscale,
};

/// Platform-independent QR scan worker.
///
/// `camera-rs` provides the native capture backend on each platform (V4L2 on
/// Linux, AVFoundation on macOS/iOS, Media Foundation on Windows, Camera2 on
/// Android) while frame conversion, QR detection (`rqrr`) and preview delivery
/// are shared Rust code.
pub(super) async fn run_qr_camera(
    generation: u64,
    stop: &mut watch::Receiver<bool>,
    zoom: watch::Receiver<f32>,
    events: EventSender,
) {
    let result = scan_camera(generation, stop, zoom, &events).await;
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
    let (luma_tx, luma_rx) = watch::channel::<Option<Arc<LumaFrame>>>(None);
    let decode_events = events.clone();
    let decode_task = tokio::spawn(async move {
        let mut luma_rx = luma_rx;
        loop {
            if luma_rx.changed().await.is_err() {
                break;
            }
            let frame = luma_rx.borrow_and_update().clone();
            let Some(frame) = frame else {
                continue;
            };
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
