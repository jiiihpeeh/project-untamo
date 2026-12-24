#![cfg_attr(not(target_os = "android"), allow(dead_code))]
//! Shared pure-Rust QR scanning engine. Android forwards CameraX luminance
//! planes to this module over JNI; desktop uses the same decoder from
//! `qr_camera`/`qr_engine`. It owns session state, frame/crop extraction, zoom
//! clamping, payload validation and rqrr decoding.

use std::sync::{LazyLock, Mutex};

pub(crate) const MIN_CAMERA_ZOOM: f32 = 1.0;
pub(crate) const MAX_CAMERA_ZOOM: f32 = 4.0;
pub(crate) const MAX_QR_PAYLOAD_LENGTH: usize = 4096;

/// `rqrr` grid detection is sensitive to module pixel size, so try a few
/// resolutions around 720p.
const QR_DECODE_DIMENSIONS: [usize; 4] = [1280, 1024, 896, 1600];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CropRect {
    pub left: usize,
    pub top: usize,
    pub right: usize,
    pub bottom: usize,
}

impl CropRect {
    pub(crate) fn width(self) -> usize {
        self.right.saturating_sub(self.left)
    }

    pub(crate) fn height(self) -> usize {
        self.bottom.saturating_sub(self.top)
    }
}

/// Borrowed luminance plane from a camera frame. `row_stride` and
/// `pixel_stride` describe the Y-plane layout delivered by CameraX.
pub(crate) struct FrameView<'a> {
    pub data: &'a [u8],
    pub width: usize,
    pub height: usize,
    pub row_stride: usize,
    pub pixel_stride: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LumaFrame {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EngineError {
    InvalidFrame,
    InvalidCrop,
    InactiveSession,
    Disposed,
}

/// Session/ownership state for the Rust QR engine.
#[derive(Debug)]
pub(crate) struct EngineState {
    next_session: u64,
    active_session: u64,
    disposed: bool,
}

impl EngineState {
    pub(crate) const fn new() -> Self {
        Self {
            next_session: 0,
            active_session: 0,
            disposed: false,
        }
    }

    pub(crate) fn start(&mut self) -> u64 {
        self.disposed = false;
        self.next_session = self.next_session.wrapping_add(1).max(1);
        self.active_session = self.next_session;
        self.next_session
    }

    pub(crate) fn stop(&mut self, session: u64) {
        if self.active_session == session {
            self.active_session = 0;
        }
    }

    pub(crate) fn dispose(&mut self) {
        self.active_session = 0;
        self.disposed = true;
    }

    pub(crate) fn is_active(&self, session: u64) -> Result<(), EngineError> {
        if self.disposed {
            return Err(EngineError::Disposed);
        }
        if session == 0 || self.active_session != session {
            return Err(EngineError::InactiveSession);
        }
        Ok(())
    }
}

static ENGINE: LazyLock<Mutex<EngineState>> = LazyLock::new(|| Mutex::new(EngineState::new()));

fn engine_lock() -> std::sync::MutexGuard<'static, EngineState> {
    ENGINE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub(crate) fn start_session() -> u64 {
    engine_lock().start()
}

pub(crate) fn stop_session(session: u64) {
    engine_lock().stop(session);
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn dispose_engine() {
    engine_lock().dispose();
}

/// Clamp an optional caller-provided crop rectangle to the frame bounds and
/// apply a centered digital-zoom crop.
pub(crate) fn compute_crop(
    width: usize,
    height: usize,
    requested: Option<CropRect>,
    zoom: f32,
) -> Option<CropRect> {
    if width == 0 || height == 0 {
        return None;
    }
    let requested = requested.unwrap_or(CropRect {
        left: 0,
        top: 0,
        right: width,
        bottom: height,
    });
    let left = requested.left.min(width);
    let top = requested.top.min(height);
    let right = requested.right.min(width);
    let bottom = requested.bottom.min(height);
    if right <= left || bottom <= top {
        return None;
    }
    let base = CropRect {
        left,
        top,
        right,
        bottom,
    };
    let zoom = if zoom.is_finite() {
        zoom.clamp(MIN_CAMERA_ZOOM, MAX_CAMERA_ZOOM)
    } else {
        MIN_CAMERA_ZOOM
    };
    if zoom <= 1.001 {
        return Some(base);
    }
    let base_width = base.width();
    let base_height = base.height();
    let crop_width = ((base_width as f32 / zoom).round() as usize).clamp(1, base_width);
    let crop_height = ((base_height as f32 / zoom).round() as usize).clamp(1, base_height);
    let crop_left = base.left + (base_width - crop_width) / 2;
    let crop_top = base.top + (base_height - crop_height) / 2;
    Some(CropRect {
        left: crop_left,
        top: crop_top,
        right: crop_left + crop_width,
        bottom: crop_top + crop_height,
    })
}

fn required_frame_len(frame: &FrameView<'_>) -> Option<usize> {
    if frame.width == 0 || frame.height == 0 || frame.row_stride == 0 || frame.pixel_stride == 0 {
        return None;
    }
    let last_row = frame.row_stride.checked_mul(frame.height - 1)?;
    let last_pixel = frame.pixel_stride.checked_mul(frame.width - 1)?;
    last_row.checked_add(last_pixel)?.checked_add(1)
}

pub(crate) fn extract_luma(
    frame: &FrameView<'_>,
    crop: CropRect,
) -> Result<LumaFrame, EngineError> {
    let required = required_frame_len(frame).ok_or(EngineError::InvalidFrame)?;
    if frame.data.len() < required {
        return Err(EngineError::InvalidFrame);
    }
    if crop.left >= crop.right
        || crop.top >= crop.bottom
        || crop.right > frame.width
        || crop.bottom > frame.height
    {
        return Err(EngineError::InvalidCrop);
    }
    let width = crop.width();
    let height = crop.height();
    let mut data = Vec::with_capacity(width * height);
    for y in crop.top..crop.bottom {
        let row_start = y * frame.row_stride;
        for x in crop.left..crop.right {
            data.push(frame.data[row_start + x * frame.pixel_stride]);
        }
    }
    Ok(LumaFrame {
        width,
        height,
        data,
    })
}

pub(crate) fn validate_payload(payload: &str) -> Option<String> {
    if payload.is_empty() || payload.len() > MAX_QR_PAYLOAD_LENGTH {
        return None;
    }
    Some(payload.to_owned())
}

pub(crate) fn resized_luma(frame: &LumaFrame, max_dimension: usize) -> LumaFrame {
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
            && let Some(payload) = validate_payload(&content)
        {
            return Some(payload);
        }
    }
    None
}

pub(crate) fn decode_qr_luma_multiscale(frame: &LumaFrame) -> Option<String> {
    if frame.width == 0 || frame.height == 0 {
        return None;
    }
    let mut previous = (0usize, 0usize);
    for target in QR_DECODE_DIMENSIONS {
        if frame.width.max(frame.height) == target {
            if let Some(code) = decode_qr_luma(frame) {
                return Some(code);
            }
            continue;
        }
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

/// Decode one luminance frame under the currently active Rust engine session.
pub(crate) fn decode_luma_frame(
    session: u64,
    frame: &FrameView<'_>,
    crop: Option<CropRect>,
    zoom: f32,
) -> Result<Option<String>, EngineError> {
    engine_lock().is_active(session)?;
    let Some(crop) = compute_crop(frame.width, frame.height, crop, zoom) else {
        return Err(EngineError::InvalidFrame);
    };
    let luma = extract_luma(frame, crop)?;
    let payload = decode_qr_luma_multiscale(&luma);
    // Discard results if the session was stopped/disposed while decoding.
    engine_lock().is_active(session)?;
    Ok(payload)
}

#[allow(unsafe_code)]
#[cfg(target_os = "android")]
mod android {
    use std::ptr;

    use jni::JNIEnv;
    use jni::objects::{JByteArray, JByteBuffer, JClass};
    use jni::sys::{jfloat, jint, jlong, jstring};

    use super::{
        CropRect, FrameView, decode_luma_frame, dispose_engine, start_session, stop_session,
    };

    fn crop_from_java(left: jint, top: jint, right: jint, bottom: jint) -> Option<CropRect> {
        if left < 0 || top < 0 || right <= left || bottom <= top {
            return None;
        }
        Some(CropRect {
            left: left as usize,
            top: top as usize,
            right: right as usize,
            bottom: bottom as usize,
        })
    }

    fn decode_and_return<'local>(
        env: &mut JNIEnv<'local>,
        session: jlong,
        frame: FrameView<'_>,
        crop: Option<CropRect>,
        zoom: jfloat,
    ) -> jstring {
        if session <= 0 {
            return ptr::null_mut();
        }
        match decode_luma_frame(session as u64, &frame, crop, zoom) {
            Ok(Some(payload)) => env
                .new_string(payload)
                .map(|value| value.into_raw())
                .unwrap_or(ptr::null_mut()),
            _ => ptr::null_mut(),
        }
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_untamo_app_QrEngineNativeKt_nativeQrEngineStart(
        _env: JNIEnv,
        _class: JClass,
    ) -> jlong {
        start_session() as jlong
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_untamo_app_QrEngineNativeKt_nativeQrEngineStop(
        _env: JNIEnv,
        _class: JClass,
        session: jlong,
    ) {
        if session > 0 {
            stop_session(session as u64);
        }
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_untamo_app_QrEngineNativeKt_nativeQrEngineDispose(
        _env: JNIEnv,
        _class: JClass,
    ) {
        dispose_engine();
    }

    #[allow(clippy::too_many_arguments)]
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_untamo_app_QrEngineNativeKt_nativeQrEngineDecodeDirect(
        mut env: JNIEnv,
        _class: JClass,
        session: jlong,
        buffer: JByteBuffer,
        width: jint,
        height: jint,
        row_stride: jint,
        pixel_stride: jint,
        crop_left: jint,
        crop_top: jint,
        crop_right: jint,
        crop_bottom: jint,
        requested_zoom: jfloat,
    ) -> jstring {
        if width <= 0 || height <= 0 || row_stride <= 0 || pixel_stride <= 0 {
            return ptr::null_mut();
        }
        let capacity = match env.get_direct_buffer_capacity(&buffer) {
            Ok(capacity) => capacity,
            Err(_) => return ptr::null_mut(),
        };
        let address = match env.get_direct_buffer_address(&buffer) {
            Ok(address) => address,
            Err(_) => return ptr::null_mut(),
        };
        // SAFETY: the Java analyzer holds the ImageProxy open for the whole
        // synchronous JNI call and the direct buffer is not mutated here.
        let data = unsafe { std::slice::from_raw_parts(address, capacity) };
        let frame = FrameView {
            data,
            width: width as usize,
            height: height as usize,
            row_stride: row_stride as usize,
            pixel_stride: pixel_stride as usize,
        };
        decode_and_return(
            &mut env,
            session,
            frame,
            crop_from_java(crop_left, crop_top, crop_right, crop_bottom),
            requested_zoom,
        )
    }

    #[allow(clippy::too_many_arguments)]
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_untamo_app_QrEngineNativeKt_nativeQrEngineDecodeArray(
        mut env: JNIEnv,
        _class: JClass,
        session: jlong,
        data: JByteArray,
        width: jint,
        height: jint,
        row_stride: jint,
        pixel_stride: jint,
        crop_left: jint,
        crop_top: jint,
        crop_right: jint,
        crop_bottom: jint,
        requested_zoom: jfloat,
    ) -> jstring {
        if width <= 0 || height <= 0 || row_stride <= 0 || pixel_stride <= 0 {
            return ptr::null_mut();
        }
        let bytes = match env.convert_byte_array(&data) {
            Ok(bytes) => bytes,
            Err(_) => return ptr::null_mut(),
        };
        let frame = FrameView {
            data: &bytes,
            width: width as usize,
            height: height as usize,
            row_stride: row_stride as usize,
            pixel_stride: pixel_stride as usize,
        };
        decode_and_return(
            &mut env,
            session,
            frame,
            crop_from_java(crop_left, crop_top, crop_right, crop_bottom),
            requested_zoom,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn qr_luma(payload: &str, min_size: u32) -> LumaFrame {
        let code =
            qrcode::QrCode::with_error_correction_level(payload.as_bytes(), qrcode::EcLevel::M)
                .expect("QR encode");
        let rendered = code
            .render::<image::Luma<u8>>()
            .quiet_zone(true)
            .min_dimensions(min_size, min_size)
            .build();
        let width = rendered.width() as usize;
        let height = rendered.height() as usize;
        LumaFrame {
            width,
            height,
            data: rendered.into_raw(),
        }
    }

    #[test]
    fn session_lifecycle_rejects_stale_and_disposed_sessions() {
        let mut engine = EngineState::new();
        let first = engine.start();
        assert!(first > 0);
        assert!(engine.is_active(first).is_ok());

        engine.stop(first);
        assert_eq!(engine.is_active(first), Err(EngineError::InactiveSession));

        let second = engine.start();
        assert_ne!(first, second);
        assert!(engine.is_active(second).is_ok());
        engine.dispose();
        assert_eq!(engine.is_active(second), Err(EngineError::Disposed));

        let third = engine.start();
        assert_ne!(second, third);
        assert!(engine.is_active(third).is_ok());
    }

    #[test]
    fn crop_geometry_applies_zoom_and_clamps_bounds() {
        let full = compute_crop(1280, 720, None, 1.0).unwrap();
        assert_eq!(
            full,
            CropRect {
                left: 0,
                top: 0,
                right: 1280,
                bottom: 720
            }
        );

        let two_x = compute_crop(1280, 720, None, 2.0).unwrap();
        assert_eq!(two_x.width(), 640);
        assert_eq!(two_x.height(), 360);
        assert_eq!(two_x.left, 320);
        assert_eq!(two_x.top, 180);

        let zoomed = compute_crop(
            1280,
            720,
            Some(CropRect {
                left: 100,
                top: 50,
                right: 900,
                bottom: 650,
            }),
            2.0,
        )
        .unwrap();
        assert_eq!(
            zoomed,
            CropRect {
                left: 300,
                top: 200,
                right: 700,
                bottom: 500
            }
        );

        let clamped = compute_crop(
            100,
            100,
            Some(CropRect {
                left: 500,
                top: 500,
                right: 600,
                bottom: 600,
            }),
            4.0,
        );
        assert!(clamped.is_none());
    }

    #[test]
    fn decodes_qr_from_strided_luma_plane() {
        let payload = r#"{"token":"rust-engine-token","server":"https://example.test"}"#;
        let luma = qr_luma(payload, 360);
        let row_stride = luma.width * 2 + 48;
        let required = row_stride * (luma.height - 1) + (luma.width - 1) * 2 + 1;
        let mut plane = vec![0u8; required];
        for y in 0..luma.height {
            for x in 0..luma.width {
                plane[y * row_stride + x * 2] = luma.data[y * luma.width + x];
            }
        }
        // Use pixel_stride=2 with each row containing luma values every 2 bytes.
        let frame = FrameView {
            data: &plane,
            width: luma.width,
            height: luma.height,
            row_stride,
            pixel_stride: 2,
        };
        let image = extract_luma(
            &frame,
            compute_crop(luma.width, luma.height, None, 1.0).unwrap(),
        )
        .expect("extract luma");
        assert_eq!(decode_qr_luma_multiscale(&image).as_deref(), Some(payload));
    }

    #[test]
    fn digital_zoom_crop_still_decodes_centered_qr() {
        let payload = r#"{"token":"zoom-token","server":"https://example.test"}"#;
        let luma = qr_luma(payload, 360);
        let canvas_width = 720usize;
        let canvas_height = 720usize;
        let left = (canvas_width - luma.width) / 2;
        let top = (canvas_height - luma.height) / 2;
        let mut canvas = vec![255u8; canvas_width * canvas_height];
        for y in 0..luma.height {
            canvas[(top + y) * canvas_width + left..(top + y) * canvas_width + left + luma.width]
                .copy_from_slice(&luma.data[y * luma.width..(y + 1) * luma.width]);
        }
        let frame = FrameView {
            data: &canvas,
            width: canvas_width,
            height: canvas_height,
            row_stride: canvas_width,
            pixel_stride: 1,
        };
        let crop = compute_crop(canvas_width, canvas_height, None, 2.0).unwrap();
        let cropped = extract_luma(&frame, crop).expect("extract zoomed luma");
        assert_eq!(cropped.width, 360);
        assert_eq!(cropped.height, 360);
        assert_eq!(
            decode_qr_luma_multiscale(&cropped).as_deref(),
            Some(payload)
        );
    }

    #[test]
    fn rejects_invalid_frames_and_oversized_payloads() {
        let empty = FrameView {
            data: &[],
            width: 0,
            height: 0,
            row_stride: 0,
            pixel_stride: 0,
        };
        assert_eq!(
            extract_luma(
                &empty,
                CropRect {
                    left: 0,
                    top: 0,
                    right: 1,
                    bottom: 1
                },
            ),
            Err(EngineError::InvalidFrame)
        );
        let too_short = FrameView {
            data: &[0; 10],
            width: 10,
            height: 10,
            row_stride: 10,
            pixel_stride: 1,
        };
        assert_eq!(
            extract_luma(
                &too_short,
                CropRect {
                    left: 0,
                    top: 0,
                    right: 10,
                    bottom: 10
                },
            ),
            Err(EngineError::InvalidFrame)
        );
        assert!(validate_payload(&"x".repeat(MAX_QR_PAYLOAD_LENGTH + 1)).is_none());
        assert!(validate_payload("").is_none());
    }

    #[test]
    fn global_engine_decode_respects_stopped_session() {
        let payload = "engine-session-payload";
        let luma = qr_luma(payload, 300);
        let frame = FrameView {
            data: &luma.data,
            width: luma.width,
            height: luma.height,
            row_stride: luma.width,
            pixel_stride: 1,
        };
        let session = start_session();
        assert_eq!(
            decode_luma_frame(session, &frame, None, 1.0).expect("decode"),
            Some(payload.to_owned())
        );
        stop_session(session);
        assert_eq!(
            decode_luma_frame(session, &frame, None, 1.0),
            Err(EngineError::InactiveSession)
        );
    }
}
