use std::sync::Mutex;

use jni::JNIEnv;
use jni::objects::{JObject, JString, JValue};
use jni::sys::jfloat;

use super::activity::call_activity_no_args;
use super::request_repaint;

#[derive(Default)]
struct QrScanState {
    code: Option<String>,
    error: Option<String>,
    started: Option<f32>,
    zoom: Option<(f32, f32)>,
}

static QR_SCAN_STATE: Mutex<QrScanState> = Mutex::new(QrScanState {
    code: None,
    error: None,
    started: None,
    zoom: None,
});
static QR_PREVIEW_RECT: Mutex<Option<(f32, f32, f32, f32)>> = Mutex::new(None);

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_untamo_app_MainActivity_nativeOnQrScanned(
    mut env: JNIEnv,
    _this: JObject,
    code: JString,
) {
    if let Ok(value) = env.get_string(&code)
        && let Ok(mut state) = QR_SCAN_STATE.lock()
    {
        state.code = Some(value.into());
    }
    request_repaint();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_untamo_app_MainActivity_nativeOnQrScanStarted(
    _env: JNIEnv,
    _this: JObject,
    max_zoom: jfloat,
) {
    if let Ok(mut state) = QR_SCAN_STATE.lock() {
        state.started = Some(max_zoom);
    }
    request_repaint();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_untamo_app_MainActivity_nativeOnQrZoomChanged(
    _env: JNIEnv,
    _this: JObject,
    zoom: jfloat,
    max_zoom: jfloat,
) {
    if let Ok(mut state) = QR_SCAN_STATE.lock() {
        state.zoom = Some((zoom, max_zoom));
    }
    request_repaint();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_untamo_app_MainActivity_nativeOnQrScanFailed(
    mut env: JNIEnv,
    _this: JObject,
    message: JString,
) {
    let message: String = env
        .get_string(&message)
        .map(|value| value.into())
        .unwrap_or_default();
    tracing::warn!("Android QR scanner failed: {message}");
    if let Ok(mut state) = QR_SCAN_STATE.lock() {
        state.error = Some(if message.is_empty() {
            "Could not start the camera.".to_owned()
        } else {
            message
        });
    }
    request_repaint();
}

pub(crate) fn start_qr_scan() {
    reset_qr_scan_state();
    call_activity_no_args("startQrScan");
}

pub(crate) fn stop_qr_scan() {
    call_activity_no_args("stopQrScan");
}

pub(crate) fn reset_qr_scan_state() {
    if let Ok(mut state) = QR_SCAN_STATE.lock() {
        *state = QrScanState::default();
    }
}

pub(crate) fn set_qr_scan_zoom(zoom: f32) {
    on_android_activity!(|env, activity| {
        let result = (|| -> jni::errors::Result<()> {
            env.call_method(&activity, "setQrZoom", "(F)V", &[JValue::Float(zoom)])?;
            Ok(())
        })();
        if let Err(err) = result {
            tracing::warn!("setQrZoom failed: {err:?}");
        }
    });
}

pub(crate) fn set_qr_preview_rect(x: f32, y: f32, width: f32, height: f32) {
    let changed = match QR_PREVIEW_RECT.lock() {
        Ok(mut last) => {
            let changed = match *last {
                Some((lx, ly, lw, lh)) => {
                    (lx - x).abs() > 0.5
                        || (ly - y).abs() > 0.5
                        || (lw - width).abs() > 0.5
                        || (lh - height).abs() > 0.5
                }
                None => true,
            };
            if changed {
                *last = Some((x, y, width, height));
            }
            changed
        }
        Err(_) => false,
    };
    if !changed {
        return;
    }
    on_android_activity!(|env, activity| {
        let result = (|| -> jni::errors::Result<()> {
            env.call_method(
                &activity,
                "setQrPreviewRect",
                "(FFFF)V",
                &[
                    JValue::Float(x),
                    JValue::Float(y),
                    JValue::Float(width),
                    JValue::Float(height),
                ],
            )?;
            Ok(())
        })();
        if let Err(err) = result {
            tracing::warn!("setQrPreviewRect failed: {err:?}");
        }
    });
}

pub(crate) fn take_qr_code() -> Option<String> {
    QR_SCAN_STATE
        .lock()
        .ok()
        .and_then(|mut state| state.code.take())
}

pub(crate) fn take_qr_started() -> Option<f32> {
    QR_SCAN_STATE
        .lock()
        .ok()
        .and_then(|mut state| state.started.take())
}

pub(crate) fn take_qr_error() -> Option<String> {
    QR_SCAN_STATE
        .lock()
        .ok()
        .and_then(|mut state| state.error.take())
}

pub(crate) fn take_qr_zoom() -> Option<(f32, f32)> {
    QR_SCAN_STATE
        .lock()
        .ok()
        .and_then(|mut state| state.zoom.take())
}
