use untamo_core::PersistedState;
use untamo_core::api::ActionEvent;
use untamo_core::domain::sync::apply_server_alarm;
use untamo_core::models::*;

use crate::ui::state::*;

use super::UntamoApp;

impl UntamoApp {
    pub(super) fn handle_action(&mut self, event: ActionEvent) {
        match event {
            ActionEvent::Connected => {
                self.ws_connected = true;
                self.spawn_update();
            }
            ActionEvent::Disconnected => {
                self.ws_connected = false;
            }
            ActionEvent::Unauthorized => {
                self.invalidate_session();
            }
            ActionEvent::Envelope(envelope) => match envelope.kind.as_str() {
                "alarmAdd" | "alarmEdit" => {
                    if let Ok(alarm) = serde_json::from_value::<Alarm>(envelope.data) {
                        let applied = apply_server_alarm(&mut self.state.alarms, alarm.clone());
                        if applied {
                            if self.route == Route::PlayAlarm
                                && self.ringing_alarm.as_deref() == Some(alarm.id.as_str())
                            {
                                self.stop_audio();
                                self.ringing_alarm = None;
                                self.ring_started_at = None;
                                self.ring_start_angles = None;
                                self.task = TaskUi::default();
                                self.redirect(Route::Alarms);
                            }
                            self.save();
                        }
                    }
                }
                "alarmDelete" => {
                    if let Ok(id) = serde_json::from_value::<String>(envelope.data) {
                        self.state.alarms.retain(|alarm| alarm.id != id);
                        if self.ringing_alarm.as_deref() == Some(id.as_str()) {
                            self.stop_audio();
                            self.ringing_alarm = None;
                            self.ring_started_at = None;
                            self.ring_start_angles = None;
                            self.task = TaskUi::default();
                            if self.route == Route::PlayAlarm {
                                self.redirect(Route::Alarms);
                            }
                        }
                        self.save();
                    }
                }
                "deviceAdd" => {
                    if let Ok(device) = serde_json::from_value::<Device>(envelope.data) {
                        let id = device.id.clone();
                        self.state.devices = PersistedState::unique_devices(
                            self.state
                                .devices
                                .iter()
                                .cloned()
                                .chain(std::iter::once(device))
                                .collect(),
                        );
                        if !self.state.viewable_devices.contains(&id) {
                            self.state.viewable_devices.push(id);
                        }
                        self.save();
                    }
                }
                "deviceEdit" => {
                    if let Ok(device) = serde_json::from_value::<Device>(envelope.data) {
                        let id = device.id.clone();
                        self.state.devices = PersistedState::unique_devices(
                            self.state
                                .devices
                                .iter()
                                .cloned()
                                .chain(std::iter::once(device))
                                .collect(),
                        );
                        let _ = id;
                        self.save();
                    }
                }
                "deviceDelete" => {
                    if let Ok(id) = serde_json::from_value::<String>(envelope.data) {
                        self.state.devices.retain(|device| device.id != id);
                        self.state
                            .viewable_devices
                            .retain(|viewable| viewable != &id);
                        if self.state.current_device.as_deref() == Some(id.as_str()) {
                            self.state.current_device = None;
                            if self.route == Route::Alarms || self.route == Route::PlayAlarm {
                                self.stop_audio();
                                self.ringing_alarm = None;
                                self.ring_started_at = None;
                                self.ring_start_angles = None;
                                self.task = TaskUi::default();
                                self.redirect(Route::Welcome);
                            }
                        }
                        self.save();
                    }
                }
                "userEdit" => {
                    if let Ok(user) = serde_json::from_value::<UserInfo>(envelope.data) {
                        self.state.user = user;
                        self.save();
                    }
                }
                "webColors" => {
                    if let Ok(colors) = serde_json::from_value::<UserColors>(envelope.data) {
                        self.state.web_colors = untamo_core::merge_web_colors(colors);
                        self.save();
                    }
                }
                "timerAdd" | "timerUpdate" | "timerEdit" => {
                    if let Ok(timer) = serde_json::from_value::<Timer>(envelope.data) {
                        if let Some(existing) = self
                            .state
                            .timers
                            .iter_mut()
                            .find(|item| item.id == timer.id)
                        {
                            *existing = timer;
                        } else {
                            self.state.timers.push(timer);
                        }
                        self.save();
                    }
                }
                "timerDelete" => {
                    if let Ok(id) = serde_json::from_value::<String>(envelope.data) {
                        self.state.timers.retain(|timer| timer.id != id);
                        self.finished_timers.retain(|timer| timer.id != id);
                        self.save();
                    }
                }
                _ => {}
            },
        }
    }
}
