use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use untamo_core::models::*;

use super::alarms::{mark_rung, next_due_ms, was_rung};
use super::audio::{load_audio_clip, play_audio};
use super::runtime::{
    BACKGROUND_REFRESHING, LAST_BACKGROUND_REFRESH_MS, LAST_REFRESH_ATTEMPT_MS,
    LAST_SESSION_RETRY_MS, session_generation, session_is_current,
};
use super::types::{Route, Store, ToastKind};
use super::util::now_ms;

impl Store {
    pub(super) fn fast_tick(&self) {
        let active = self.data.with_untracked(|data| {
            data.stopwatch.running
                || data
                    .state
                    .timers
                    .iter()
                    .any(|timer| timer.is_countdown() && timer.running)
                || data.ringing_alarm.is_some()
        });
        if !active {
            return;
        }
        self.fast_now.set(now_ms());
        self.tick_timers();
    }

    pub(super) fn tick(&self) {
        let now = now_ms();
        self.data.update(|data| data.now = now);
        let needs_refresh = self.data.with_untracked(|data| {
            data.session_status == SessionStatus::Valid
                && !data.state.token.is_empty()
                && data.state.token_time > 0
                && now - data.state.token_time >= 2 * 60 * 60 * 1000
        }) && now - LAST_REFRESH_ATTEMPT_MS.with(|last| last.get()) >= 60_000;
        if needs_refresh {
            self.refresh_session(false);
        }
        if self.data.with_untracked(|data| {
            data.session_status == SessionStatus::Valid && !data.state.token.is_empty()
        }) {
            let now = now_ms();
            if now - LAST_BACKGROUND_REFRESH_MS.with(|last| last.get()) >= 5 * 60 * 1000 {
                LAST_BACKGROUND_REFRESH_MS.with(|last| last.set(now));
                if !BACKGROUND_REFRESHING.with(|flag| flag.get()) {
                    BACKGROUND_REFRESHING.with(|flag| flag.set(true));
                    let store = *self;
                    let generation = session_generation();
                    spawn_local(async move {
                        store.refresh_data_inner(false, generation).await;
                        BACKGROUND_REFRESHING.with(|flag| flag.set(false));
                    });
                }
            }
        } else if self.data.with_untracked(|data| {
            data.session_status == SessionStatus::NotValid && !data.state.token.is_empty()
        }) {
            let now = now_ms();
            if now - LAST_SESSION_RETRY_MS.with(|last| last.get()) >= 30_000 {
                self.background_refresh_now();
            }
        }
        #[cfg(feature = "admin")]
        {
            let admin_expired = self.data.with_untracked(|data| {
                !data.admin_token.is_empty() && data.admin_expire > 0 && data.admin_expire <= now
            });
            if admin_expired {
                self.data.update(|data| {
                    data.admin_token.clear();
                    data.admin_expire = 0;
                    data.admin_users.clear();
                    data.admin_quotas = QuotaSettings::default();
                    data.owner_config = None;
                });
                self.close_modal();
                if matches!(self.route.get_untracked(), Route::Admin | Route::Owner) {
                    self.navigate(Route::Alarms);
                }
                self.toast(ToastKind::Info, "Admin", "Admin session expired");
            }
        }
        let ringing = self.data.with_untracked(|data| data.ringing_alarm.clone());
        if ringing.is_some() {
            return;
        }
        let candidate = self.data.with_untracked(|data| {
            let viewable = &data.state.viewable_devices;
            let current = data.state.current_device.as_deref();
            data.state
                .alarms
                .iter()
                .filter(|alarm| alarm.active)
                .filter(|alarm| {
                    if let Some(current) = current {
                        alarm.devices.contains(&current.to_owned())
                    } else {
                        alarm.devices.iter().any(|id| viewable.contains(id))
                    }
                })
                .filter_map(|alarm| next_due_ms(alarm, now).map(|time| (time, alarm.clone())))
                .filter(|(time, alarm)| !was_rung(&alarm.id, *time))
                .min_by_key(|(time, _)| *time)
        });
        if let Some((due_ms, alarm)) = candidate {
            mark_rung(&alarm.id, due_ms);
            let store = *self;
            let generation = session_generation();
            let tune = alarm.tune.clone();
            let label = alarm.label.clone();
            let volume = self.data.with_untracked(|data| data.state.volume);
            self.data.update(|data| data.ringing_alarm = Some(alarm));
            self.navigate(Route::PlayAlarm);
            self.toast(ToastKind::Info, label, "Alarm ringing");
            spawn_local(async move {
                let client = store.client();
                let clip = load_audio_clip(&client, &tune).await;
                if !session_is_current(generation) {
                    return;
                }
                if let Some(clip) = clip {
                    play_audio(&clip, volume);
                } else {
                    store.toast(
                        ToastKind::Error,
                        "Alarm audio",
                        "Alarm sound is not available offline",
                    );
                }
            });
        }
    }
}
