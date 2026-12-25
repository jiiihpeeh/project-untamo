use std::fs;

use chrono::Local;
use eframe::egui::Context;
use tokio::sync::{mpsc, watch};

use untamo_core::api::ActionEvent;
use untamo_core::models::*;

use crate::ui::state::*;

use super::UntamoApp;
use super::events::AppEvent;
use super::navigation::cached_session_route;

impl UntamoApp {
    pub(crate) fn restore_initial_session(&mut self) {
        self.ensure_bundled_audio_cached();
        if !self.state.token.is_empty() {
            // A persisted session is usable immediately from the cached
            // snapshot. Validate in the background and only log out on an
            // explicit 401; an unreachable server must not block the app.
            self.session = SessionStatus::Valid;
            self.session_offline = false;
            self.route = cached_session_route(&self.state);
            self.last_session_retry_ms = Local::now().timestamp_millis();
            self.spawn_validate_session();
        } else if self.state.guest {
            self.ensure_guest_workspace();
            self.session = SessionStatus::Guest;
            self.route = Route::Alarms;
            self.save();
        }
    }

    pub(crate) fn logout_local(&mut self, ctx: &Context, notify_failure: bool) {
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
        if notify_failure {
            self.notify(ToastKind::Info, "Logged out", "Logged out");
        } else {
            let _ = ctx;
        }
    }

    pub(crate) fn stop_ws(&mut self) {
        if let Some(stop) = self.ws_stop.take() {
            let _ = stop.send(true);
        }
        self.ws_connected = false;
    }

    pub(crate) fn start_ws(&mut self) {
        self.stop_ws();
        if self.session != SessionStatus::Valid
            || self.state.ws_token.len() < 10
            || self.state.ws_pair.is_empty()
        {
            return;
        }
        let (ws_tx, mut ws_rx) = mpsc::unbounded_channel::<ActionEvent>();
        let (stop_tx, stop_rx) = watch::channel(false);
        let base = self.api.base().to_owned();
        let ws_token = self.state.ws_token.clone();
        let ws_pair = self.state.ws_pair.clone();
        self.runtime.spawn(untamo_core::action_socket_loop(
            base, ws_token, ws_pair, ws_tx, stop_rx,
        ));
        let events = self.events.clone();
        let generation = self.auth_generation;
        self.runtime.spawn(async move {
            while let Some(event) = ws_rx.recv().await {
                events.send(AppEvent::Action {
                    generation,
                    action: event,
                });
            }
        });
        self.ws_stop = Some(stop_tx);
    }

    pub(crate) fn bump_auth_generation(&mut self) -> u64 {
        self.auth_generation = self.auth_generation.wrapping_add(1);
        self.auth_generation
    }

    pub(crate) fn clear_client_auth(&mut self) {
        self.api.set_token("");
        self.api.set_admin_token("");
        self.admin = AdminUi::default();
        self.owner = OwnerUi::default();
    }

    pub(crate) fn set_server_address(&mut self, address: String) -> Result<(), String> {
        let address = crate::ui::qr::validate_server_address(&address)?;
        let current = self.state.address.trim().trim_end_matches('/').to_owned();
        if current == address {
            return Ok(());
        }
        self.bump_auth_generation();
        self.clear_client_auth();
        self.stop_ws();
        self.stop_audio();
        self.state.clear_session();
        self.state.set_address(address.clone());
        self.api.set_base(address);
        self.api.set_token("");
        self.session = SessionStatus::NotValid;
        self.session_offline = false;
        self.last_rung_alarms.clear();
        self.finished_timers.clear();
        self.ringing_alarm = None;
        self.reset_push_on_session_end();
        self.save();
        Ok(())
    }

    pub(crate) fn mark_session_offline(&mut self, notify: bool) {
        let already_offline = self.session_offline;
        self.session_offline = true;
        self.last_session_retry_ms = Local::now().timestamp_millis();
        if notify && !already_offline {
            self.notify(
                ToastKind::Warning,
                "Offline",
                "Can not contact server. Using cached data.",
            );
        }
    }

    pub(super) fn ensure_guest_workspace(&mut self) {
        if self.state.fingerprint.is_empty() {
            self.state.fingerprint = untamo_core::state::generate_fingerprint();
        }
        let device_id = if self.state.guest_device_id.is_empty() {
            format!("guest-device-{}", self.state.fingerprint)
        } else {
            self.state.guest_device_id.clone()
        };
        let device_type = if cfg!(target_os = "android") {
            DeviceType::Phone
        } else {
            DeviceType::Desktop
        };
        self.state.guest = true;
        self.state.guest_device_id = device_id.clone();
        if !self
            .state
            .devices
            .iter()
            .any(|device| device.id == device_id)
        {
            self.state.devices.insert(
                0,
                Device {
                    id: device_id.clone(),
                    device_name: "This device".to_owned(),
                    device_type,
                },
            );
        }
        if !self.state.viewable_devices.contains(&device_id) {
            self.state.viewable_devices.push(device_id.clone());
        }
        self.state.current_device = Some(device_id);
    }

    pub(crate) fn enter_guest_mode(&mut self) {
        self.stop_ws();
        self.ensure_bundled_audio_cached();
        self.session_offline = false;
        self.ensure_guest_workspace();
        self.session = SessionStatus::Guest;
        self.route = Route::Alarms;
        self.history.clear();
        self.save();
    }

    /// Erase the local guest workspace when a login succeeds. Guest alarms,
    /// timers and saved stopwatch sessions are intentionally not imported.
    pub(crate) fn discard_guest_workspace_for_login(&mut self) {
        if !self.state.guest {
            return;
        }
        self.state.guest = false;
        self.state.guest_device_id.clear();
        self.state.alarms.clear();
        self.last_rung_alarms.clear();
        self.state.timers.clear();
        self.state.devices.clear();
        self.state.viewable_devices.clear();
        self.state.current_device = None;
        self.stopwatch.reset();
        self.finished_timers.clear();
        self.stop_audio();
    }

    /// Saves an alarm to the local snapshot without network access. Logged-in
    /// offline edits remain queued for server sync; guest edits stay local
    /// until imported after login.
    pub(crate) fn save_alarm_offline(&mut self, mut alarm: Alarm, editing_id: Option<String>) {
        let offline = self.session != SessionStatus::Guest;
        alarm.offline = offline;
        if let Some(id) = editing_id {
            alarm.id = id;
            if let Some(existing) = self
                .state
                .alarms
                .iter_mut()
                .find(|item| item.id == alarm.id)
            {
                *existing = alarm;
            } else {
                self.state.alarms.push(alarm);
            }
        } else if offline {
            alarm.id = format!("{}OFFLINE", untamo_core::state::generate_fingerprint());
            self.state.alarms.push(alarm);
        } else {
            alarm.id = format!("{}GUEST", untamo_core::state::generate_fingerprint());
            self.state.alarms.push(alarm);
        }
        self.save();
        if offline {
            self.notify(
                ToastKind::Warning,
                "Offline",
                "Alarm saved offline. It will sync when the server is reachable.",
            );
        } else {
            self.notify(
                ToastKind::Success,
                "Alarm",
                "Alarm saved on this device. Sign in to sync it.",
            );
        }
    }

    pub(super) fn invalidate_session(&mut self) {
        self.bump_auth_generation();
        self.clear_client_auth();
        self.session = SessionStatus::NotValid;
        self.session_offline = false;
        self.state.clear_session();
        self.last_rung_alarms.clear();
        self.stop_ws();
        self.finished_timers.clear();
        self.reset_push_on_session_end();
        self.save();
        self.redirect(Route::Login);
        self.notify(ToastKind::Error, "Session", "Session invalid.");
    }
}
