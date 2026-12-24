use std::fs;

use chrono::Local;
use eframe::egui::Context;

use untamo_core::models::SessionStatus;

use crate::ui::state::*;

use super::UntamoApp;

impl UntamoApp {
    pub(crate) fn reset_push_on_session_end(&mut self) {
        if crate::platform::push_supported() {
            crate::platform::android_request_push_disable();
        }
        crate::platform::android_cancel_baseline_sync();
        self.settings.push = PushUi::default();
    }

    pub(crate) fn apply_android_push_status(&mut self, status: AndroidPushStatus) {
        let previous = self
            .settings
            .push
            .android
            .as_ref()
            .map(|current| (current.state.clone(), current.enabled));
        let state = status.state.clone();
        let enabled = status.enabled;
        let message = status.message.clone();
        self.settings.push.android = Some(status);
        if let Some((previous_state, _)) = previous {
            if previous_state == "enabling" && state == "on" && enabled {
                self.notify(
                    ToastKind::Success,
                    "Background sync",
                    "Background sync enabled",
                );
            } else if previous_state == "enabling" && state == "error" {
                self.notify(
                    ToastKind::Error,
                    "Background sync",
                    if message.is_empty() {
                        "Could not enable background sync".to_owned()
                    } else {
                        message
                    },
                );
            }
        }
    }

    pub(crate) fn poll_android_push(&mut self) {
        if !crate::platform::push_supported() {
            return;
        }
        if let Some(json) = crate::push_bridge::latest_push_status()
            && let Ok(status) = serde_json::from_str::<AndroidPushStatus>(&json)
        {
            self.apply_android_push_status(status);
        }
        if self.settings.show {
            let now = Local::now().timestamp_millis();
            if now - self.settings.push.last_status_poll_ms >= 750 {
                self.settings.push.last_status_poll_ms = now;
                crate::platform::android_request_push_status();
            }
            if self.session == SessionStatus::Valid
                && !self.settings.push.config_loading
                && !self.settings.push.config_loaded
                && self.settings.push.config_error.is_none()
            {
                self.settings.push.config_loading = true;
                self.spawn_push_config();
            }
        }
    }

    pub(crate) fn handle_push_sync_event(&mut self, ctx: &Context) {
        let Some((event, token)) = crate::push_bridge::take_push_sync_event() else {
            return;
        };
        if token != self.state.token || token.is_empty() {
            return;
        }
        match event {
            crate::push_bridge::PushSyncEvent::Updated => {
                if self.session == SessionStatus::Valid && !self.state.token.is_empty() {
                    let persisted = untamo_core::load_state(&self.state_path);
                    if persisted.token == self.state.token {
                        self.state = persisted;
                        self.api.set_token(self.state.token.clone());
                        self.save();
                    } else {
                        self.spawn_update();
                        self.spawn_web_colors();
                    }
                }
            }
            crate::push_bridge::PushSyncEvent::Unauthorized
                if self.session == SessionStatus::Valid || !self.state.token.is_empty() =>
            {
                self.bump_auth_generation();
                self.clear_client_auth();
                self.stop_ws();
                self.stop_audio();
                let _ = fs::remove_dir_all(&self.audio_dir);
                self.scheduled_alarm = None;
                self.last_rung_alarms.clear();
                self.ringing_alarm = None;
                self.finished_timers.clear();
                self.task = TaskUi::default();
                self.stop_qr_camera();
                self.qr = QrUi::default();
                self.emoji.picker_open = false;
                self.emoji.target = None;
                self.emoji.anchor = None;
                self.state.clear_session();
                self.session = SessionStatus::NotValid;
                self.session_offline = false;
                self.reset_push_on_session_end();
                self.save();
                self.route = Route::Login;
                self.history.clear();
                self.settings.show = false;
                self.colors.open = false;
                self.user_menu.show = false;
                self.profile.open = false;
                self.expanded_alarm = None;
                self.notify(ToastKind::Error, "Session", "Session invalid.");
            }
            crate::push_bridge::PushSyncEvent::Unauthorized => {}
        }
        let _ = ctx;
    }
}
