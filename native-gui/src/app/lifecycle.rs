use std::time::Duration;

use chrono::Local;
use eframe::egui::Context;

use untamo_core::models::SessionStatus;

use crate::ui::state::*;
use crate::ui::theme;

use super::UntamoApp;

impl UntamoApp {
    pub(crate) fn tick_background(&mut self, ctx: &Context) {
        self.poll_emoji_search();
        self.tick_emoji_prewarm(ctx);
        while let Ok(event) = self.rx.try_recv() {
            self.handle_event(ctx, event);
        }
        self.handle_push_sync_event(ctx);
        self.poll_android_push();
        if crate::platform::take_back_request() && !self.go_back() {
            crate::platform::move_task_to_back();
        }
        if self.qr.login_open
            && self.qr.camera_waiting_permission
            && let Some(granted) = crate::platform::take_camera_permission_result()
        {
            self.qr.camera_waiting_permission = false;
            self.qr.camera_starting = false;
            if granted {
                self.start_qr_camera();
            } else {
                let message = "Camera permission was denied. Allow camera access in system settings and try again.".to_owned();
                self.qr.camera_error = Some(message.clone());
                self.notify(ToastKind::Error, "QR Scanner", message);
            }
        }
        if let Some(action) = crate::platform::take_android_alarm_action() {
            self.handle_android_alarm_action(ctx, action);
        }
        if let Some(max_zoom) = crate::platform::take_android_qr_started()
            && self.qr.login_open
            && (self.qr.camera_starting || self.qr.camera_active)
        {
            self.qr.camera_starting = false;
            self.qr.camera_active = true;
            self.qr.camera_error = None;
            self.qr.camera_zoom_max = max_zoom.clamp(
                crate::qr_camera::MIN_CAMERA_ZOOM,
                crate::qr_camera::MAX_CAMERA_ZOOM,
            );
            self.qr.camera_zoom = self
                .qr
                .camera_zoom
                .clamp(crate::qr_camera::MIN_CAMERA_ZOOM, self.qr.camera_zoom_max);
        }
        if let Some(error) = crate::platform::take_android_qr_error()
            && self.qr.login_open
            && (self.qr.camera_starting || self.qr.camera_active)
        {
            self.stop_qr_camera();
            self.qr.camera_error = Some(error.clone());
            self.notify(ToastKind::Error, "QR Scanner", error);
        }
        if let Some((zoom, max_zoom)) = crate::platform::take_android_qr_zoom()
            && self.qr.login_open
            && (self.qr.camera_active || self.qr.camera_starting)
        {
            self.qr.camera_zoom_max = max_zoom.clamp(
                crate::qr_camera::MIN_CAMERA_ZOOM,
                crate::qr_camera::MAX_CAMERA_ZOOM,
            );
            self.qr.camera_zoom =
                zoom.clamp(crate::qr_camera::MIN_CAMERA_ZOOM, self.qr.camera_zoom_max);
        }
        if let Some(code) = crate::platform::take_android_qr_code()
            && self.qr.login_open
            && (self.qr.camera_active || self.qr.camera_starting)
        {
            self.stop_qr_camera();
            if let Err(error) = self.submit_qr_login(&code) {
                self.qr.login_error = Some(error);
            }
        }
        if let Some(outcome) = crate::platform::take_save_export_result() {
            self.handle_save_export_result(outcome);
        }
        if let Some(alarm_id) = crate::platform::take_launch_alarm()
            && (!self.state.token.is_empty() || self.state.guest)
            && self.session != SessionStatus::NotValid
            && self.ringing_alarm.as_deref() != Some(alarm_id.as_str())
            && let Some(alarm) = self
                .state
                .alarms
                .iter()
                .find(|alarm| alarm.id == alarm_id)
                .cloned()
        {
            self.start_ringing(ctx, alarm);
        }
        self.handle_launch_ring_alarm(ctx);
        self.handle_notification_route();

        self.tick_desktop_window(ctx);

        // Resolve system theme changes for System mode (only while a window
        // exists; reopening recomputes the current system theme).
        if !self.desktop_window_detached {
            let light = self.light(ctx);
            if self.applied_light != Some(light) {
                self.applied_light = Some(light);
                self.state.is_light = light;
                theme::apply_theme(ctx, light);
            } else if self.state.is_light != light {
                self.state.is_light = light;
            }
        }

        // Admin session expiry
        let now_ms = Local::now().timestamp_millis();
        if self.admin.time > 0 && self.admin.time <= now_ms {
            self.admin.time = 0;
            self.admin.token.clear();
            self.admin.users.clear();
            self.admin.quotas = None;
            self.admin.quotas_loaded = false;
            self.admin.max_alarms_text.clear();
            self.admin.max_devices_text.clear();
            self.admin.max_timers_text.clear();
            self.api.set_admin_token("");
            if self.route == Route::Admin || self.route == Route::Owner {
                self.redirect(Route::Alarms);
            }
        }

        // Retry an unreachable server while a persisted session is still
        // present, and periodically refresh a valid snapshot as a fallback for
        // missed WebSocket broadcasts (including while hidden in the tray).
        if !self.state.token.is_empty() {
            let now = Local::now().timestamp_millis();
            match self.session {
                SessionStatus::Unknown if now - self.last_session_retry_ms >= 30_000 => {
                    self.last_session_retry_ms = now;
                    self.spawn_validate_session();
                }
                SessionStatus::Valid if self.session_offline => {
                    if now - self.last_session_retry_ms >= 30_000 {
                        self.last_session_retry_ms = now;
                        self.spawn_validate_session();
                    }
                }
                SessionStatus::Valid if now - self.last_background_sync_ms >= 5 * 60 * 1000 => {
                    self.last_background_sync_ms = now;
                    self.spawn_update();
                    self.spawn_web_colors();
                }
                _ => {}
            }
        }

        self.tick_alarm_watcher(ctx);
        self.tick_timers();
        if !self.desktop_window_detached {
            self.schedule_background_repaint(ctx);
        }
    }

    fn schedule_background_repaint(&self, ctx: &Context) {
        if self.route == Route::PlayAlarm
            || self.task.show
            || self.any_modal_open()
            || self.timer_running()
        {
            ctx.request_repaint_after(Duration::from_millis(33));
        } else if !self.toasts.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(100));
        } else if matches!(
            self.session,
            SessionStatus::Valid | SessionStatus::Activate | SessionStatus::Guest
        ) {
            let mut repaint_ms = 1000;
            if let Some((_, due)) = self.scheduled_alarm {
                let remaining = (due - Local::now().timestamp_millis()).max(0) as u64;
                repaint_ms = repaint_ms.min(remaining.max(25));
            }
            ctx.request_repaint_after(Duration::from_millis(repaint_ms));
        } else if crate::platform::desktop_tray_available()
            && crate::platform::desktop_window_hide_supported()
        {
            // Poll the viewport minimized state even on screens without an
            // active alarm/session repaint loop, so minimize-to-tray reacts.
            ctx.request_repaint_after(Duration::from_millis(1000));
        }
    }
}
