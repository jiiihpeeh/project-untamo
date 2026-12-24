use jni::objects::{JObject, JString, JValue};
use jni::sys::jobject;

use super::ANDROID_APP;

pub(super) fn call_activity_no_args(method: &'static str) {
    on_android_activity!(|env, activity| {
        if let Err(err) = env.call_method(&activity, method, "()V", &[]) {
            tracing::warn!("{method} failed: {err:?}");
        }
    });
}

pub(crate) fn haptic_feedback() {
    call_activity_no_args("hapticFeedback");
}

pub(crate) fn request_camera_permission() {
    call_activity_no_args("requestCameraPermission");
}

pub(crate) fn show_alarm_over_lock_screen() {
    call_activity_no_args("showAlarmOverLockScreen");
}

pub(crate) fn request_permission_status() {
    call_activity_no_args("requestPermissionStatus");
}

pub(crate) fn open_full_screen_intent_settings() {
    call_activity_no_args("openFullScreenIntentSettings");
}

pub(crate) fn open_exact_alarm_settings() {
    call_activity_no_args("openExactAlarmSettings");
}

pub(crate) fn open_battery_optimization_settings() {
    call_activity_no_args("openBatteryOptimizationSettings");
}

pub(crate) fn open_alarm_channel_settings() {
    call_activity_no_args("openAlarmChannelSettings");
}

pub(crate) fn ensure_baseline_sync() {
    call_activity_no_args("ensureBaselineSync");
}

pub(crate) fn cancel_baseline_sync() {
    call_activity_no_args("cancelBaselineSync");
}

pub(crate) fn schedule_baseline_sync_now() {
    call_activity_no_args("scheduleBaselineSyncNow");
}

pub(crate) fn reschedule_alarm() {
    call_activity_no_args("rescheduleAlarm");
}

pub(crate) fn clear_alarm_notification() {
    call_activity_no_args("clearAlarmNotification");
}

pub(crate) fn request_push_enable() {
    call_activity_no_args("requestPushEnable");
}

pub(crate) fn request_push_disable() {
    call_activity_no_args("requestPushDisable");
}

pub(crate) fn request_push_status() {
    call_activity_no_args("requestPushStatus");
}

pub(crate) fn show_notification(title: &str, body: &str) -> bool {
    let app = ANDROID_APP
        .lock()
        .ok()
        .and_then(|slot| slot.as_ref().cloned());
    let Some(app) = app else {
        return false;
    };
    let title = title.to_owned();
    let body = body.to_owned();
    let (tx, rx) = std::sync::mpsc::channel();
    let callback_app = app.clone();
    app.run_on_java_main_thread(Box::new(move || {
        let mut shown = false;
        let vm =
            unsafe { jni::JavaVM::from_raw(callback_app.vm_as_ptr().cast::<jni::sys::JavaVM>()) };
        if let Ok(vm) = vm
            && let Ok(mut env) = vm.attach_current_thread()
        {
            let result = env.with_local_frame(8, |env| -> jni::errors::Result<bool> {
                let activity_ptr = callback_app.activity_as_ptr() as jobject;
                let activity = unsafe { JObject::from_raw(activity_ptr) };
                let jtitle = env.new_string(&title)?;
                let jbody = env.new_string(&body)?;
                let value = env.call_method(
                    &activity,
                    "showAppNotification",
                    "(Ljava/lang/String;Ljava/lang/String;)Z",
                    &[JValue::Object(&jtitle), JValue::Object(&jbody)],
                )?;
                Ok(value.z().unwrap_or(false))
            });
            match result {
                Ok(value) => shown = value,
                Err(err) => tracing::warn!("showAppNotification failed: {err:?}"),
            }
        }
        let _ = tx.send(shown);
    }));
    rx.recv_timeout(std::time::Duration::from_millis(750))
        .unwrap_or(false)
}

pub(crate) fn request_notification_permission() {
    call_activity_no_args("requestNotificationPermission");
}

fn call_activity_bytes_audio(
    method: &'static str,
    track: &str,
    bytes: &[u8],
    volume: f32,
    repeat: bool,
) {
    let track = track.to_owned();
    let bytes = bytes.to_vec();
    on_android_activity!(|env, activity| {
        let result = env.with_local_frame(16, |env| -> jni::errors::Result<()> {
            let jtrack = env.new_string(&track)?;
            let jbytes = env.byte_array_from_slice(&bytes)?;
            env.call_method(
                &activity,
                method,
                "(Ljava/lang/String;[BFZ)V",
                &[
                    JValue::Object(&jtrack),
                    JValue::Object(&jbytes),
                    JValue::Float(volume),
                    JValue::Bool(u8::from(repeat)),
                ],
            )?;
            Ok(())
        });
        if let Err(err) = result {
            tracing::warn!("{method} failed: {err:?}");
        }
    });
}

pub(crate) fn audio_play(track: &str, bytes: &[u8], volume: f32, repeat: bool) {
    call_activity_bytes_audio("playAudio", track, bytes, volume, repeat);
}

pub(crate) fn audio_stop() {
    call_activity_float_method("stopAudio", None);
}

pub(crate) fn audio_set_volume(volume: f32) {
    call_activity_float_method("setAudioVolume", Some(volume));
}

fn call_activity_float_method(method: &'static str, value: Option<f32>) {
    on_android_activity!(|env, activity| {
        let result = env.with_local_frame(8, |env| -> jni::errors::Result<()> {
            if let Some(value) = value {
                env.call_method(&activity, method, "(F)V", &[JValue::Float(value)])?;
            } else {
                env.call_method(&activity, method, "()V", &[])?;
            }
            Ok(())
        });
        if let Err(err) = result {
            tracing::warn!("{method} failed: {err:?}");
        }
    });
}

pub(crate) fn move_task_to_back() {
    on_android_activity!(|env, activity| {
        if let Err(err) = env.call_method(&activity, "moveTaskToBack", "(Z)Z", &[JValue::Bool(1)]) {
            tracing::warn!("moveTaskToBack failed: {err:?}");
        }
    });
}

pub(crate) fn clipboard_get_text() -> Option<String> {
    let app = ANDROID_APP
        .lock()
        .ok()
        .and_then(|slot| slot.as_ref().cloned())?;
    let (tx, rx) = std::sync::mpsc::channel();
    let callback_app = app.clone();
    app.run_on_java_main_thread(Box::new(move || {
        let result = (|| -> Option<String> {
            let vm = unsafe {
                jni::JavaVM::from_raw(callback_app.vm_as_ptr().cast::<jni::sys::JavaVM>())
            }
            .ok()?;
            let mut env = vm.attach_current_thread().ok()?;
            let activity_ptr = callback_app.activity_as_ptr() as jobject;
            let activity = unsafe { JObject::from_raw(activity_ptr) };
            let value = env
                .call_method(&activity, "getClipboardText", "()Ljava/lang/String;", &[])
                .ok()?;
            let obj = value.l().ok()?;
            let jstr = JString::from(obj);
            let text: String = env.get_string(&jstr).ok()?.into();
            if text.is_empty() { None } else { Some(text) }
        })();
        let _ = tx.send(result);
    }));
    rx.recv_timeout(std::time::Duration::from_millis(750))
        .ok()
        .flatten()
}

pub(crate) fn clipboard_set_text(text: &str) {
    let text = text.to_owned();
    on_android_activity!(|env, activity| {
        let result = (|| -> jni::errors::Result<()> {
            let jtext = env.new_string(&text)?;
            env.call_method(
                &activity,
                "setClipboardText",
                "(Ljava/lang/String;)V",
                &[JValue::Object(&jtext)],
            )?;
            Ok(())
        })();
        if let Err(err) = result {
            tracing::warn!("setClipboardText failed: {err:?}");
        }
    });
}
