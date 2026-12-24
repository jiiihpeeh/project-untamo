use std::sync::Mutex;

use eframe::egui::Context;

static ANDROID_APP: Mutex<Option<winit::platform::android::activity::AndroidApp>> =
    Mutex::new(None);
static EGUI_CONTEXT: Mutex<Option<Context>> = Mutex::new(None);

macro_rules! on_android_activity {
    (|$env:ident, $activity:ident| $body:block) => {{
        let app = super::ANDROID_APP
            .lock()
            .ok()
            .and_then(|slot| slot.as_ref().cloned());
        let Some(app) = app else {
            return;
        };
        let callback_app = app.clone();
        app.run_on_java_main_thread(Box::new(move || {
            let Ok(vm) = (unsafe {
                jni::JavaVM::from_raw(callback_app.vm_as_ptr().cast::<jni::sys::JavaVM>())
            }) else {
                return;
            };
            let Ok(mut $env) = vm.attach_current_thread() else {
                return;
            };
            let activity_ptr = callback_app.activity_as_ptr() as jni::sys::jobject;
            let $activity = unsafe { jni::objects::JObject::from_raw(activity_ptr) };
            $body
        }));
    }};
}

mod activity;
mod alarm_bridge;
mod callbacks;
mod crypto;
mod export;
mod ime;
mod insets;
mod qr;

pub(super) use activity::{
    audio_play, audio_set_volume, audio_stop, cancel_baseline_sync, clear_alarm_notification,
    clipboard_get_text, clipboard_set_text, ensure_baseline_sync, haptic_feedback,
    move_task_to_back, open_alarm_channel_settings, open_battery_optimization_settings,
    open_exact_alarm_settings, open_full_screen_intent_settings, request_camera_permission,
    request_notification_permission, request_permission_status, request_push_disable,
    request_push_enable, request_push_status, reschedule_alarm, schedule_baseline_sync_now,
    show_alarm_over_lock_screen, show_notification,
};
pub(super) use callbacks::{
    clear_camera_permission_result, permission_status_json, take_alarm_action, take_back_request,
    take_camera_permission_result, take_launch_alarm, take_notification_route,
};
pub(super) use crypto::init_state_crypto;
pub(super) use export::{save_export_file, share_export_file, take_export_save_result};
pub(super) use ime::ime_widget;
pub(super) use insets::system_insets;
pub(super) use qr::{
    reset_qr_scan_state, set_qr_preview_rect, set_qr_scan_zoom, start_qr_scan, stop_qr_scan,
    take_qr_code, take_qr_error, take_qr_started, take_qr_zoom,
};

pub(super) fn init(app: winit::platform::android::activity::AndroidApp, ctx: Context) {
    if let Ok(mut slot) = ANDROID_APP.lock() {
        *slot = Some(app);
    }
    if let Ok(mut slot) = EGUI_CONTEXT.lock() {
        *slot = Some(ctx);
    }
}

pub(super) fn request_repaint() {
    if let Ok(ctx) = EGUI_CONTEXT.lock()
        && let Some(ctx) = ctx.as_ref()
    {
        ctx.request_repaint();
    }
}
