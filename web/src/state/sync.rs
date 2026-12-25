use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use untamo_core::domain::sync::{apply_alarm_response, apply_server_alarm, merge_server_alarms};
use untamo_core::models::*;

use crate::api::WebClient;

use super::runtime::{BACKGROUND_REFRESHING, LAST_BACKGROUND_REFRESH_MS, LAST_SESSION_RETRY_MS};
use super::storage::persist;
use super::types::{Route, Store, ToastKind};
use super::util::{merge_web_colors, now_ms};

impl Store {
    pub fn update_state(&self, update: UpdateResponse) {
        let previous_devices_empty = self
            .data
            .with_untracked(|data| data.state.devices.is_empty());
        let local_timers = self.data.with_untracked(|data| data.state.timers.clone());
        let mut retry_timers = Vec::new();
        self.data.update(|data| {
            data.state.user = update.user;
            let local_alarms = std::mem::take(&mut data.state.alarms);
            data.state.alarms = merge_server_alarms(local_alarms, update.alarms).alarms;
            data.state.devices = update.devices;
            data.state.timers = update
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
            if previous_devices_empty {
                data.state.viewable_devices =
                    data.state.devices.iter().map(|d| d.id.clone()).collect();
            }
            let ids: Vec<String> = data.state.devices.iter().map(|d| d.id.clone()).collect();
            data.state.viewable_devices.retain(|id| ids.contains(id));
            if let Some(current) = data.state.current_device.clone()
                && !ids.contains(&current)
            {
                data.state.current_device = None;
            }
            data.timer_editor
                .init_devices(data.state.current_device.as_deref());
        });
        persist(*self);
        self.prefetch_alarm_audio();
        for timer in retry_timers {
            self.update_timer(timer);
        }
    }

    pub async fn refresh_data(&self) {
        self.refresh_data_inner(true).await;
    }

    pub(super) async fn refresh_data_inner(&self, notify_errors: bool) {
        let client = self.client();
        self.flush_offline_alarms(&client).await;
        match client.update().await {
            Ok(update) => self.update_state(update),
            Err(error) => {
                if error.is_unauthorized() {
                    self.clear_session();
                    self.navigate(Route::Login);
                } else if notify_errors {
                    self.toast(ToastKind::Error, "Update", "Update failed");
                }
            }
        }
        if let Ok(colors) = client.get_web_colors().await {
            self.data.update(|data| {
                data.state.web_colors = merge_web_colors(colors);
            });
            persist(*self);
        }
        if let Ok(tracks) = client.audio_list().await {
            self.data.update(|data| data.audio_tracks = tracks);
        }
    }

    pub(super) fn background_refresh_now(&self) {
        let (token_empty, status) = self
            .data
            .with_untracked(|data| (data.state.token.is_empty(), data.session_status));
        if token_empty {
            return;
        }
        if BACKGROUND_REFRESHING.with(|flag| flag.get()) {
            return;
        }
        match status {
            SessionStatus::Valid => {
                let now = now_ms();
                if now - LAST_BACKGROUND_REFRESH_MS.with(|last| last.get()) < 30_000 {
                    return;
                }
                LAST_BACKGROUND_REFRESH_MS.with(|last| last.set(now));
                BACKGROUND_REFRESHING.with(|flag| flag.set(true));
                let store = *self;
                spawn_local(async move {
                    store.refresh_data_inner(false).await;
                    BACKGROUND_REFRESHING.with(|flag| flag.set(false));
                });
            }
            SessionStatus::NotValid | SessionStatus::Unknown => {
                let now = now_ms();
                if now - LAST_SESSION_RETRY_MS.with(|last| last.get()) < 10_000 {
                    return;
                }
                LAST_SESSION_RETRY_MS.with(|last| last.set(now));
                BACKGROUND_REFRESHING.with(|flag| flag.set(true));
                let store = *self;
                spawn_local(async move {
                    let result = store.client().is_session_valid().await;
                    match result {
                        Ok(_) => {
                            store
                                .data
                                .update(|data| data.session_status = SessionStatus::Valid);
                            store.refresh_data_inner(false).await;
                            if matches!(store.route.get_untracked(), Route::Login | Route::Register)
                            {
                                let has_device = store.data.with_untracked(|data| {
                                    !data.state.devices.is_empty()
                                        && data.state.current_device.is_some()
                                });
                                store.navigate(if has_device {
                                    Route::Alarms
                                } else {
                                    Route::Welcome
                                });
                            }
                            store.connect_action_socket();
                            store.update_web_push_auth();
                        }
                        Err(error) if error.is_unauthorized() => {
                            store.clear_session();
                            store.toast(ToastKind::Error, "Session", "Session invalid.");
                            store.navigate(Route::Login);
                        }
                        Err(_) => {}
                    }
                    BACKGROUND_REFRESHING.with(|flag| flag.set(false));
                });
            }
            SessionStatus::Validating | SessionStatus::Activate | SessionStatus::Guest => {}
        }
    }

    async fn flush_offline_alarms(&self, client: &WebClient) {
        let offline = self.data.with_untracked(|data| {
            data.state
                .alarms
                .iter()
                .filter(|alarm| alarm.offline)
                .cloned()
                .collect::<Vec<_>>()
        });
        if offline.is_empty() {
            return;
        }
        let mut changed = false;
        for alarm in offline {
            if alarm.id.ends_with("OFFLINE") {
                let mut payload = alarm.clone();
                payload.offline = false;
                if let Ok(saved) = client.create_alarm(&payload).await {
                    self.data.update(|data| {
                        data.state.alarms.retain(|item| item.id != alarm.id);
                        apply_server_alarm(&mut data.state.alarms, saved.clone());
                    });
                    changed = true;
                }
            } else if let Ok(saved) = client.update_alarm(&alarm).await {
                self.data.update(|data| {
                    apply_alarm_response(&mut data.state.alarms, saved, alarm.modified);
                });
                changed = true;
            }
        }
        if changed {
            persist(*self);
        }
    }

    pub(super) fn background_refresh_force(&self) {
        LAST_BACKGROUND_REFRESH_MS.with(|last| last.set(0));
        LAST_SESSION_RETRY_MS.with(|last| last.set(0));
        self.background_refresh_now();
    }
}
