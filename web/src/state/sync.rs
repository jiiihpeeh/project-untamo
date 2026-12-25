use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use untamo_core::domain::sync::{
    AlarmMerge, apply_alarm_response, apply_server_alarm, merge_server_alarms,
};
use untamo_core::models::*;

use crate::api::WebClient;

use super::runtime::{
    BACKGROUND_REFRESHING, LAST_BACKGROUND_REFRESH_MS, LAST_SESSION_RETRY_MS, session_generation,
    session_is_current,
};
use super::storage::persist;
use super::types::{Route, Store, ToastKind};
use super::util::{merge_web_colors, now_ms};

impl Store {
    pub fn update_state(&self, update: UpdateResponse) {
        let _ = self.update_state_with_merge(update);
    }

    pub(super) fn update_state_with_merge(&self, update: UpdateResponse) -> AlarmMerge {
        let previous_devices_empty = self
            .data
            .with_untracked(|data| data.state.devices.is_empty());
        let local_timers = self.data.with_untracked(|data| data.state.timers.clone());
        let mut retry_timers = Vec::new();
        let mut merged = AlarmMerge {
            alarms: Vec::new(),
            offline_inserts: Vec::new(),
            offline_edits: Vec::new(),
        };
        self.data.update(|data| {
            data.state.user = update.user;
            let local_alarms = std::mem::take(&mut data.state.alarms);
            let merge = merge_server_alarms(local_alarms, update.alarms);
            data.state.alarms = merge.alarms.clone();
            merged = merge;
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
        merged
    }

    pub(super) async fn refresh_data_inner(&self, notify_errors: bool, generation: u64) -> bool {
        if !session_is_current(generation) {
            return false;
        }
        let client = self.client();
        let update = match client.update().await {
            Ok(update) => Some(update),
            Err(error) => {
                if !session_is_current(generation) {
                    return false;
                }
                if error.is_unauthorized() {
                    self.clear_session();
                    self.navigate(Route::Login);
                    return false;
                }
                if notify_errors {
                    self.toast(ToastKind::Error, "Update", "Update failed");
                }
                None
            }
        };
        if !session_is_current(generation) {
            return false;
        }
        if let Some(update) = update {
            // Merge server state before flushing pending offline changes so a
            // stale offline edit cannot overwrite a newer server edit.
            let merged = self.update_state_with_merge(update);
            if !session_is_current(generation) {
                return false;
            }
            self.flush_offline_alarms(&client, generation, &merged)
                .await;
            if !session_is_current(generation) {
                return false;
            }
        }
        if let Ok(colors) = client.get_web_colors().await {
            if !session_is_current(generation) {
                return false;
            }
            self.data.update(|data| {
                data.state.web_colors = merge_web_colors(colors);
            });
            persist(*self);
        }
        if let Ok(tracks) = client.audio_list().await {
            if !session_is_current(generation) {
                return false;
            }
            self.data.update(|data| data.audio_tracks = tracks);
        }
        session_is_current(generation)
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
                let generation = session_generation();
                spawn_local(async move {
                    store.refresh_data_inner(false, generation).await;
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
                let generation = session_generation();
                spawn_local(async move {
                    store.background_retry_session(generation).await;
                    BACKGROUND_REFRESHING.with(|flag| flag.set(false));
                });
            }
            SessionStatus::Validating | SessionStatus::Activate | SessionStatus::Guest => {}
        }
    }

    async fn background_retry_session(&self, generation: u64) {
        let result = self.client().is_session_valid().await;
        if !session_is_current(generation) {
            return;
        }
        match result {
            Ok(_) => {
                self.data
                    .update(|data| data.session_status = SessionStatus::Valid);
                if !self.refresh_data_inner(false, generation).await {
                    return;
                }
                if !session_is_current(generation) {
                    return;
                }
                if matches!(self.route.get_untracked(), Route::Login | Route::Register) {
                    let has_device = self.data.with_untracked(|data| {
                        !data.state.devices.is_empty() && data.state.current_device.is_some()
                    });
                    self.navigate(if has_device {
                        Route::Alarms
                    } else {
                        Route::Welcome
                    });
                }
                self.connect_action_socket();
                self.update_web_push_auth();
            }
            Err(error) if error.is_unauthorized() => {
                self.clear_session();
                self.toast(ToastKind::Error, "Session", "Session invalid.");
                self.navigate(Route::Login);
            }
            Err(_) => {}
        }
    }

    async fn flush_offline_alarms(&self, client: &WebClient, generation: u64, merged: &AlarmMerge) {
        let offline_edits = merged.offline_edits.clone();
        let offline_inserts = merged.offline_inserts.clone();
        let mut changed = false;
        for alarm in offline_edits {
            if !session_is_current(generation) {
                return;
            }
            match client.update_alarm(&alarm).await {
                Ok(saved) => {
                    if !session_is_current(generation) {
                        return;
                    }
                    self.data.update(|data| {
                        apply_alarm_response(&mut data.state.alarms, saved, alarm.modified);
                    });
                    changed = true;
                }
                Err(error) if error.is_unauthorized() => {
                    if session_is_current(generation) {
                        self.clear_session();
                        self.navigate(Route::Login);
                    }
                    return;
                }
                Err(_) => {}
            }
        }
        for alarm in offline_inserts {
            if !session_is_current(generation) {
                return;
            }
            if !alarm.id.ends_with("OFFLINE") {
                continue;
            }
            let mut payload = alarm.clone();
            payload.offline = false;
            match client.create_alarm(&payload).await {
                Ok(saved) => {
                    if !session_is_current(generation) {
                        return;
                    }
                    self.data.update(|data| {
                        data.state.alarms.retain(|item| item.id != alarm.id);
                        apply_server_alarm(&mut data.state.alarms, saved.clone());
                    });
                    changed = true;
                }
                Err(error) if error.is_unauthorized() => {
                    if session_is_current(generation) {
                        self.clear_session();
                        self.navigate(Route::Login);
                    }
                    return;
                }
                Err(_) => {}
            }
        }
        if changed && session_is_current(generation) {
            persist(*self);
        }
    }

    pub(super) fn background_refresh_force(&self) {
        LAST_BACKGROUND_REFRESH_MS.with(|last| last.set(0));
        LAST_SESSION_RETRY_MS.with(|last| last.set(0));
        self.background_refresh_now();
    }
}
