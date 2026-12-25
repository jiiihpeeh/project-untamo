use super::UntamoApp;
use crate::app::AppEvent;
use crate::ui::state::*;
use untamo_core::PersistedState;
use untamo_core::merge_server_alarms;
use untamo_core::models::*;

impl UntamoApp {
    pub(super) fn handle_sync_event(&mut self, event: AppEvent) {
        match event {
            AppEvent::Updated { generation, result } => {
                if generation != self.auth_generation {
                    return;
                }
                match result {
                    Ok(update) => {
                        self.session_offline = false;
                        let old_devices = self.state.devices.clone();
                        self.state.user = update.user;
                        let local_alarms = std::mem::take(&mut self.state.alarms);
                        let merged = merge_server_alarms(local_alarms, update.alarms);
                        let offline_inserts = merged.offline_inserts;
                        let offline_edits = merged.offline_edits;
                        self.state.alarms = merged.alarms;
                        self.state.devices = PersistedState::unique_devices(update.devices);
                        let local_timers = std::mem::take(&mut self.state.timers);
                        let mut retry_timers = Vec::new();
                        self.state.timers = update
                            .timers
                            .into_iter()
                            .map(|server_timer| {
                                if let Some(local) = local_timers
                                    .iter()
                                    .find(|timer| timer.id == server_timer.id)
                                    && local.is_countdown()
                                    && !local.running
                                    && local.ends_at == 0
                                    && local.remaining_ms == 0
                                    && server_timer.running
                                    && local.updated > server_timer.updated
                                {
                                    retry_timers.push(local.clone());
                                    local.clone()
                                } else {
                                    server_timer
                                }
                            })
                            .collect();
                        if old_devices.is_empty() {
                            self.state.viewable_devices = self
                                .state
                                .devices
                                .iter()
                                .map(|device| device.id.clone())
                                .collect();
                        }
                        if self.session == SessionStatus::Valid {
                            if self.route == Route::Welcome && self.state.current_device.is_some() {
                                self.redirect(Route::Alarms);
                            } else if self.route == Route::Alarms
                                && self.state.current_device.is_none()
                            {
                                self.redirect(Route::Welcome);
                            } else if self.route == Route::Login || self.route == Route::Register {
                                self.redirect(if self.state.current_device.is_some() {
                                    Route::Alarms
                                } else {
                                    Route::Welcome
                                });
                            }
                        }
                        self.save();
                        for timer in retry_timers {
                            self.spawn_update_timer(timer);
                        }
                        for offline in offline_inserts {
                            let local_id = offline.id.clone();
                            self.spawn_offline_alarm_insert(local_id, offline);
                        }
                        for offline in offline_edits {
                            self.spawn_offline_alarm_edit(offline);
                        }
                    }
                    Err(err) if err.is_unauthorized() => {
                        self.invalidate_session();
                    }
                    Err(err) if err.status.is_none() && !self.state.token.is_empty() => {
                        self.mark_session_offline(true);
                    }
                    Err(_) => {
                        self.notify(ToastKind::Error, "Update", "Update failed");
                    }
                }
            }
            AppEvent::WebColors { result, .. } => match result {
                Ok(colors) => {
                    self.state.web_colors = untamo_core::merge_web_colors(colors);
                    self.save();
                }
                Err(_) => self.notify(ToastKind::Error, "Web Colors", "Failed to get web colors"),
            },
            AppEvent::WebColorsSaved { result, .. } => {
                if result.is_err() {
                    self.notify(ToastKind::Error, "Web Colors", "Failed to save web colors");
                }
            }
            AppEvent::Action { action, .. } => self.handle_action(action),
            _ => {}
        }
    }
}
