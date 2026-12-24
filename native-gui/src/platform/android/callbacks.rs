use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use jni::JNIEnv;
use jni::objects::{JClass, JObject, JString};
use jni::sys::jboolean;

use super::super::{AndroidAlarmAction, AndroidAlarmActionKind};
use super::{EGUI_CONTEXT, request_repaint};

static BACK_REQUESTED: AtomicBool = AtomicBool::new(false);
static CAMERA_PERMISSION_RESULT: AtomicI32 = AtomicI32::new(0);
static LAUNCH_ALARM_ID: Mutex<Option<String>> = Mutex::new(None);
static ALARM_ACTION: Mutex<Option<AndroidAlarmAction>> = Mutex::new(None);
static NOTIFICATION_ROUTE: Mutex<Option<(String, String)>> = Mutex::new(None);
static PERMISSION_STATUS: Mutex<Option<String>> = Mutex::new(None);

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_untamo_app_MainActivity_nativeRequestBack(
    _env: JNIEnv,
    _this: JObject,
) {
    BACK_REQUESTED.store(true, Ordering::Relaxed);
    request_repaint();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_untamo_app_MainActivity_nativeOnCameraPermission(
    _env: JNIEnv,
    _this: JObject,
    granted: jboolean,
) {
    CAMERA_PERMISSION_RESULT.store(if granted != 0 { 1 } else { 2 }, Ordering::Relaxed);
    request_repaint();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_untamo_app_MainActivity_nativeOnAlarmLaunch(
    mut env: JNIEnv,
    _this: JObject,
    alarm_id: JString,
) {
    if let Ok(value) = env.get_string(&alarm_id)
        && let Ok(mut slot) = LAUNCH_ALARM_ID.lock()
    {
        *slot = Some(value.into());
    }
    request_repaint();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_untamo_app_AlarmNativeKt_nativeOnAlarmAction(
    mut env: JNIEnv,
    _class: JClass,
    action: JString,
    alarm_id: JString,
) -> jboolean {
    let Ok(action) = env.get_string(&action) else {
        return 0;
    };
    let Ok(alarm_id) = env.get_string(&alarm_id) else {
        return 0;
    };
    let action: String = action.into();
    let alarm_id: String = alarm_id.into();
    let kind = match action.as_str() {
        "snooze" => AndroidAlarmActionKind::Snooze,
        "stop" => AndroidAlarmActionKind::Stop,
        _ => return 0,
    };
    if let Ok(mut launch) = LAUNCH_ALARM_ID.lock()
        && launch.as_deref() == Some(alarm_id.as_str())
    {
        *launch = None;
    }
    let ui_alive = EGUI_CONTEXT.lock().ok().is_some_and(|slot| slot.is_some());
    if !ui_alive {
        return 0;
    }
    if let Ok(mut slot) = ALARM_ACTION.lock() {
        *slot = Some(AndroidAlarmAction {
            kind,
            alarm_id: alarm_id.clone(),
        });
    }
    request_repaint();
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_untamo_app_MainActivity_nativeOnPermissionStatus(
    mut env: JNIEnv,
    _this: JObject,
    status: JString,
) {
    if let Ok(value) = env.get_string(&status)
        && let Ok(mut slot) = PERMISSION_STATUS.lock()
    {
        *slot = Some(value.into());
    }
    request_repaint();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_untamo_app_MainActivity_nativeOnNotificationRoute(
    mut env: JNIEnv,
    _this: JObject,
    route: JString,
    reminder_id: JString,
) {
    let route: String = env
        .get_string(&route)
        .map(|value| value.into())
        .unwrap_or_default();
    if route.trim().is_empty() {
        return;
    }
    let reminder_id: String = env
        .get_string(&reminder_id)
        .map(|value| value.into())
        .unwrap_or_default();
    if let Ok(mut slot) = NOTIFICATION_ROUTE.lock() {
        *slot = Some((route, reminder_id));
    }
    request_repaint();
}

pub(crate) fn take_camera_permission_result() -> Option<bool> {
    let value = CAMERA_PERMISSION_RESULT.swap(0, Ordering::Relaxed);
    match value {
        1 => Some(true),
        2 => Some(false),
        _ => None,
    }
}

pub(crate) fn clear_camera_permission_result() {
    CAMERA_PERMISSION_RESULT.store(0, Ordering::Relaxed);
}

pub(crate) fn take_back_request() -> bool {
    BACK_REQUESTED.swap(false, Ordering::Relaxed)
}

pub(crate) fn take_launch_alarm() -> Option<String> {
    LAUNCH_ALARM_ID.lock().ok().and_then(|mut slot| slot.take())
}

pub(crate) fn take_notification_route() -> Option<(String, String)> {
    NOTIFICATION_ROUTE
        .lock()
        .ok()
        .and_then(|mut slot| slot.take())
}

pub(crate) fn take_alarm_action() -> Option<AndroidAlarmAction> {
    ALARM_ACTION.lock().ok().and_then(|mut slot| slot.take())
}

pub(crate) fn permission_status_json() -> Option<String> {
    PERMISSION_STATUS.lock().ok().and_then(|slot| slot.clone())
}
