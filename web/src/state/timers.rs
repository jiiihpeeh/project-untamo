use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use untamo_core::models::*;

use super::audio::stop_audio;
use super::export::{open_save_target, write_save_target};
use super::runtime::{session_generation, session_is_current};
use super::storage::persist;
use super::types::{Store, ToastKind};
use super::util::now_ms;

impl Store {
    pub fn stopwatch_start(&self) {
        let now = now_ms();
        self.data.update(|data| data.stopwatch.start(now));
    }

    pub fn stopwatch_stop(&self) {
        let now = now_ms();
        self.data.update(|data| data.stopwatch.stop(now));
    }

    pub fn stopwatch_lap(&self) {
        let now = now_ms();
        self.data.update(|data| data.stopwatch.lap(now));
    }

    pub fn stopwatch_reset(&self) {
        self.data.update(|data| data.stopwatch.reset());
    }

    pub fn stopwatch_load(&self, timer: &Timer) {
        self.data.update(|data| data.stopwatch.load(timer));
    }

    pub(super) fn upsert_timer(&self, timer: Timer) {
        self.data.update(|data| {
            if let Some(existing) = data
                .state
                .timers
                .iter_mut()
                .find(|item| item.id == timer.id)
            {
                *existing = timer.clone();
            } else {
                data.state.timers.push(timer.clone());
            }
        });
        persist(*self);
    }

    pub fn create_timer(&self, mut timer: Timer) {
        timer.title = timer.title.trim().to_owned();
        let store = *self;
        let generation = session_generation();
        spawn_local(async move {
            match store.client().create_timer(&timer).await {
                Ok(saved) => {
                    if !session_is_current(generation) {
                        return;
                    }
                    store.upsert_timer(saved);
                    store.toast(ToastKind::Success, "Timer", "Timer saved");
                }
                Err(error) => {
                    if session_is_current(generation) {
                        store.toast(
                            ToastKind::Error,
                            "Timer",
                            format!("Could not save timer: {}", error.message),
                        );
                    }
                }
            }
        });
    }

    pub fn update_timer(&self, timer: Timer) {
        self.upsert_timer(timer.clone());
        let store = *self;
        let generation = session_generation();
        spawn_local(async move {
            match store.client().update_timer(&timer).await {
                Ok(saved) => {
                    if session_is_current(generation) {
                        store.upsert_timer(saved);
                    }
                }
                Err(error) => {
                    if session_is_current(generation) {
                        store.toast(
                            ToastKind::Error,
                            "Timer",
                            format!("Could not update timer: {}", error.message),
                        );
                    }
                }
            }
        });
    }

    pub fn delete_timer(&self, id: String) {
        self.data.update(|data| {
            data.state.timers.retain(|timer| timer.id != id);
            data.finished_timers.retain(|timer| timer.id != id);
        });
        if self
            .data
            .with_untracked(|data| data.finished_timers.is_empty() && data.ringing_alarm.is_none())
        {
            stop_audio();
        }
        persist(*self);
        let store = *self;
        let generation = session_generation();
        spawn_local(async move {
            if let Err(error) = store.client().delete_timer(&id).await
                && session_is_current(generation)
            {
                store.toast(
                    ToastKind::Error,
                    "Timer",
                    format!("Could not delete timer: {}", error.message),
                );
            }
        });
    }

    pub fn export_stopwatch_csv(&self) {
        let store = *self;
        let timers = self.data.with_untracked(|data| data.state.timers.clone());
        let csv = untamo_core::domain::stopwatch_csv(&timers);
        let generation = session_generation();
        spawn_local(async move {
            let content_type = "text/csv";
            let target = match open_save_target("untamo-stopwatch.csv", content_type).await {
                Ok(Some(target)) => target,
                Ok(None) => return,
                Err(error) => {
                    if session_is_current(generation) {
                        store.toast(
                            ToastKind::Error,
                            "Stopwatch",
                            format!("CSV export failed: {error}"),
                        );
                    }
                    return;
                }
            };
            match write_save_target(target, "untamo-stopwatch.csv", content_type, csv.as_bytes())
                .await
            {
                Ok(()) if session_is_current(generation) => {
                    store.toast(ToastKind::Success, "Stopwatch", "CSV export saved")
                }
                Err(error) if session_is_current(generation) => store.toast(
                    ToastKind::Error,
                    "Stopwatch",
                    format!("CSV export failed: {error}"),
                ),
                _ => {}
            }
        });
    }

    pub fn export_stopwatch_xlsx(&self) {
        let store = *self;
        let generation = session_generation();
        spawn_local(async move {
            let content_type = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
            let target = match open_save_target("untamo-stopwatch.xlsx", content_type).await {
                Ok(Some(target)) => target,
                Ok(None) => return,
                Err(error) => {
                    if session_is_current(generation) {
                        store.toast(
                            ToastKind::Error,
                            "Stopwatch",
                            format!("XLSX export failed: {error}"),
                        );
                    }
                    return;
                }
            };
            match store.client().export_stopwatch_xlsx().await {
                Ok(bytes) => {
                    match write_save_target(target, "untamo-stopwatch.xlsx", content_type, &bytes)
                        .await
                    {
                        Ok(()) if session_is_current(generation) => {
                            store.toast(ToastKind::Success, "Stopwatch", "XLSX export saved")
                        }
                        Err(error) if session_is_current(generation) => store.toast(
                            ToastKind::Error,
                            "Stopwatch",
                            format!("XLSX export failed: {error}"),
                        ),
                        _ => {}
                    }
                }
                Err(error) if session_is_current(generation) => store.toast(
                    ToastKind::Error,
                    "Stopwatch",
                    format!("XLSX export failed: {}", error.message),
                ),
                Err(_) => {}
            }
        });
    }

    pub(super) fn tick_timers(&self) {
        let now = now_ms();
        let due: Vec<String> = self.data.with_untracked(|data| {
            data.state
                .timers
                .iter()
                .filter(|timer| {
                    timer.is_countdown()
                        && timer.running
                        && timer.ends_at > 0
                        && timer.ends_at <= now
                })
                .map(|timer| timer.id.clone())
                .collect()
        });
        if due.is_empty() {
            return;
        }
        let mut finished = Vec::new();
        self.data.update(|data| {
            for timer in &mut data.state.timers {
                if due.contains(&timer.id) && timer.running && timer.ends_at <= now {
                    timer.running = false;
                    timer.remaining_ms = 0;
                    timer.ends_at = 0;
                    timer.updated = now;
                    finished.push(timer.clone());
                }
            }
        });
        let current_device = self
            .data
            .with_untracked(|data| data.state.current_device.clone());
        let mut play_sound = false;
        for timer in finished {
            persist(*self);
            self.update_timer(timer.clone());
            if timer.applies_to(current_device.as_deref()) {
                let title = if timer.title.trim().is_empty() {
                    "Timer".to_owned()
                } else {
                    timer.title.clone()
                };
                self.toast(ToastKind::Info, "Timer", format!("{title} finished"));
                let already_queued = self.data.with_untracked(|data| {
                    data.finished_timers.iter().any(|item| item.id == timer.id)
                });
                if !already_queued {
                    let was_empty = self
                        .data
                        .with_untracked(|data| data.finished_timers.is_empty());
                    self.data
                        .update(|data| data.finished_timers.push(timer.clone()));
                    play_sound |= was_empty;
                }
            }
        }
        let alarm_ringing = self
            .data
            .with_untracked(|data| data.ringing_alarm.is_some());
        if play_sound && !alarm_ringing {
            self.preview_tune("rooster".to_owned());
        }
    }

    pub fn dismiss_finished_timer(&self) {
        self.data.update(|data| {
            if !data.finished_timers.is_empty() {
                data.finished_timers.remove(0);
            }
        });
        if self
            .data
            .with_untracked(|data| data.finished_timers.is_empty() && data.ringing_alarm.is_none())
        {
            stop_audio();
        }
    }

    pub fn restart_finished_timer(&self) {
        let Some(mut timer) = self
            .data
            .with_untracked(|data| data.finished_timers.first().cloned())
        else {
            return;
        };
        let now = now_ms();
        timer.reset_at(now);
        timer.resume_at(now);
        self.data.update(|data| {
            if !data.finished_timers.is_empty() {
                data.finished_timers.remove(0);
            }
        });
        if self
            .data
            .with_untracked(|data| data.finished_timers.is_empty() && data.ringing_alarm.is_none())
        {
            stop_audio();
        }
        self.update_timer(timer);
    }
}
