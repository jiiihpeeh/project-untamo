use chrono::{Local, TimeZone};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use untamo_core::domain::alarm_time::{ALARM_CATCH_UP_MS, next_alarm_due_ms};
use untamo_core::domain::sync::apply_alarm_response;
use untamo_core::models::*;

use super::audio::stop_audio;
use super::runtime::{LAST_RUNG_DUE, session_generation, session_is_current};
use super::storage::persist;
use super::types::{AlarmEditor, Modal, Route, Store, ToastKind};
use super::util::{default_editor, now_ms, random_alnum};

pub(super) fn was_rung(alarm_id: &str, due_ms: i64) -> bool {
    LAST_RUNG_DUE.with(|last| last.borrow().get(alarm_id) == Some(&due_ms))
}

pub(super) fn mark_rung(alarm_id: &str, due_ms: i64) {
    LAST_RUNG_DUE.with(|last| {
        last.borrow_mut().insert(alarm_id.to_owned(), due_ms);
    });
}

pub(super) fn clear_rung_history() {
    LAST_RUNG_DUE.with(|last| last.borrow_mut().clear());
}

pub(super) fn next_due_ms(alarm: &Alarm, now: i64) -> Option<i64> {
    let now = Local.timestamp_millis_opt(now).single()?;
    next_alarm_due_ms(alarm, now, ALARM_CATCH_UP_MS)
}

impl Store {
    pub fn open_add_alarm(&self) {
        let editor = default_editor(&self.data.with_untracked(|data| data.state.clone()));
        self.data.update(|data| data.editor = editor);
        self.modal.set(Some(Modal::AddAlarm));
    }

    pub fn open_edit_alarm(&self, id: String) {
        let alarm = self
            .data
            .with_untracked(|data| data.state.alarms.iter().find(|a| a.id == id).cloned());
        if let Some(alarm) = alarm {
            self.data
                .update(|data| data.editor = AlarmEditor::from_alarm(&alarm));
            self.modal.set(Some(Modal::EditAlarm));
        }
    }

    pub fn save_editor(&self) {
        let editing_id = self.data.with_untracked(|data| data.editor.id.clone());
        let state = self.data.with_untracked(|data| data.state.clone());
        let mut alarm = self.data.with_untracked(|data| data.editor.to_alarm());
        alarm.fingerprint = state.fingerprint.clone();
        alarm.modified = now_ms();
        if alarm.devices.is_empty() {
            self.toast(ToastKind::Error, "Add alarm", "No devices set");
            return;
        }
        if alarm.occurrence == AlarmCases::Weekly && alarm.weekdays == 0 {
            self.toast(ToastKind::Error, "Add alarm", "No weekdays set");
            return;
        }
        let store = *self;
        let generation = session_generation();
        spawn_local(async move {
            if !session_is_current(generation) {
                return;
            }
            if let Some(id) = editing_id {
                alarm.id = id;
                match store.client().update_alarm(&alarm).await {
                    Ok(saved) => {
                        if !session_is_current(generation) {
                            return;
                        }
                        let mut applied = false;
                        store.data.update(|data| {
                            applied = apply_alarm_response(
                                &mut data.state.alarms,
                                saved.clone(),
                                alarm.modified,
                            );
                        });
                        if applied {
                            store.toast(ToastKind::Success, "Edit Alarm", "Alarm modified");
                        } else {
                            store.toast(
                                ToastKind::Info,
                                "Edit Alarm",
                                "Alarm was modified on another device",
                            );
                        }
                    }
                    Err(_) => {
                        if !session_is_current(generation) {
                            return;
                        }
                        alarm.offline = true;
                        store.data.update(|data| {
                            data.state.alarms.retain(|item| item.id != alarm.id);
                            data.state.alarms.push(alarm.clone());
                        });
                        store.toast(
                            ToastKind::Error,
                            "Edit Alarm",
                            "Alarm edit save failed (offline mode)",
                        );
                    }
                }
            } else {
                match store.client().create_alarm(&alarm).await {
                    Ok(saved) => {
                        if !session_is_current(generation) {
                            return;
                        }
                        store.data.update(|data| data.state.alarms.push(saved));
                        store.toast(ToastKind::Success, "Alarm", "Alarm inserted");
                    }
                    Err(_) => {
                        if !session_is_current(generation) {
                            return;
                        }
                        let mut offline = alarm.clone();
                        offline.id = format!("{}{}OFFLINE", random_alnum(10), now_ms());
                        offline.offline = true;
                        store.data.update(|data| data.state.alarms.push(offline));
                        store.toast(
                            ToastKind::Error,
                            "Edit Alarm",
                            "Alarm edit save failed (offline mode)",
                        );
                    }
                }
            }
            if !session_is_current(generation) {
                return;
            }
            persist(store);
            store.prefetch_alarm_audio();
            store.close_modal();
        });
    }

    pub fn toggle_alarm(&self, id: String) {
        let store = *self;
        let generation = session_generation();
        spawn_local(async move {
            if !session_is_current(generation) {
                return;
            }
            let alarm = store.data.with_untracked(|data| {
                data.state
                    .alarms
                    .iter()
                    .find(|alarm| alarm.id == id)
                    .cloned()
            });
            let Some(mut alarm) = alarm else {
                return;
            };
            alarm.active = !alarm.active;
            alarm.modified = now_ms();
            alarm.fingerprint = store
                .data
                .with_untracked(|data| data.state.fingerprint.clone());
            if id.ends_with("OFFLINE") {
                alarm.offline = true;
                store.data.update(|data| {
                    if let Some(existing) = data
                        .state
                        .alarms
                        .iter_mut()
                        .find(|item| item.id == alarm.id)
                    {
                        *existing = alarm.clone();
                    }
                });
                persist(store);
                return;
            }
            match store.client().update_alarm(&alarm).await {
                Ok(saved) => {
                    if !session_is_current(generation) {
                        return;
                    }
                    let mut applied = false;
                    store.data.update(|data| {
                        applied = apply_alarm_response(
                            &mut data.state.alarms,
                            saved.clone(),
                            alarm.modified,
                        );
                    });
                    if applied {
                        store.toast(ToastKind::Success, "Edit Alarm", "Alarm modified");
                    } else {
                        store.toast(
                            ToastKind::Info,
                            "Edit Alarm",
                            "Alarm was modified on another device",
                        );
                    }
                }
                Err(_) => {
                    if !session_is_current(generation) {
                        return;
                    }
                    alarm.offline = true;
                    store.data.update(|data| {
                        if let Some(existing) = data
                            .state
                            .alarms
                            .iter_mut()
                            .find(|item| item.id == alarm.id)
                        {
                            *existing = alarm.clone();
                        }
                    });
                    store.toast(
                        ToastKind::Error,
                        "Edit Alarm",
                        "Alarm edit save failed (using offline)",
                    );
                }
            }
            if session_is_current(generation) {
                persist(store);
            }
        });
    }

    pub fn delete_alarm(&self, id: String) {
        let store = *self;
        let generation = session_generation();
        spawn_local(async move {
            if !session_is_current(generation) {
                return;
            }
            if id.ends_with("OFFLINE") {
                store
                    .data
                    .update(|data| data.state.alarms.retain(|alarm| alarm.id != id));
                persist(store);
                store.close_modal();
                return;
            }
            match store.client().delete_alarm(&id).await {
                Ok(_) => {
                    if !session_is_current(generation) {
                        return;
                    }
                    store
                        .data
                        .update(|data| data.state.alarms.retain(|alarm| alarm.id != id));
                    persist(store);
                    store.toast(ToastKind::Success, "Delete Alarm", "Alarm removed");
                    store.close_modal();
                }
                Err(_) => {
                    if session_is_current(generation) {
                        store.toast(
                            ToastKind::Error,
                            "Delete alarm",
                            "Delete alarm failed not supported offline",
                        );
                    }
                }
            }
        });
    }

    pub fn snooze_alarm(&self) {
        self.modal.set(None);
        let store = *self;
        let generation = session_generation();
        spawn_local(async move {
            if !session_is_current(generation) {
                return;
            }
            let alarm = store.data.with_untracked(|data| data.ringing_alarm.clone());
            let Some(mut alarm) = alarm else {
                return;
            };
            let now = now_ms();
            alarm.snooze.retain(|stamp| *stamp > now - 3_600_000);
            alarm.snooze.push(now);
            alarm.modified = now;
            alarm.fingerprint = store
                .data
                .with_untracked(|data| data.state.fingerprint.clone());
            match store.client().update_alarm(&alarm).await {
                Ok(saved) => {
                    if !session_is_current(generation) {
                        return;
                    }
                    store.data.update(|data| {
                        apply_alarm_response(&mut data.state.alarms, saved, alarm.modified);
                        data.ringing_alarm = None;
                    });
                }
                Err(_) => {
                    if !session_is_current(generation) {
                        return;
                    }
                    alarm.offline = true;
                    store.data.update(|data| {
                        if let Some(existing) = data
                            .state
                            .alarms
                            .iter_mut()
                            .find(|item| item.id == alarm.id)
                        {
                            *existing = alarm.clone();
                        }
                        data.ringing_alarm = None;
                    });
                }
            }
            if !session_is_current(generation) {
                return;
            }
            stop_audio();
            persist(store);
            store.navigate(Route::Alarms);
        });
    }

    pub fn reset_snooze(&self, id: String) {
        let store = *self;
        let generation = session_generation();
        spawn_local(async move {
            if !session_is_current(generation) {
                return;
            }
            let alarm = store.data.with_untracked(|data| {
                data.state
                    .alarms
                    .iter()
                    .find(|alarm| alarm.id == id)
                    .cloned()
            });
            let Some(mut alarm) = alarm else {
                return;
            };
            alarm.snooze = vec![0];
            alarm.modified = now_ms();
            alarm.fingerprint = store
                .data
                .with_untracked(|data| data.state.fingerprint.clone());
            if id.ends_with("OFFLINE") {
                alarm.offline = true;
                store.data.update(|data| {
                    if let Some(existing) = data
                        .state
                        .alarms
                        .iter_mut()
                        .find(|item| item.id == alarm.id)
                    {
                        *existing = alarm.clone();
                    }
                });
                persist(store);
                return;
            }
            match store.client().update_alarm(&alarm).await {
                Ok(saved) => {
                    if !session_is_current(generation) {
                        return;
                    }
                    store.data.update(|data| {
                        apply_alarm_response(&mut data.state.alarms, saved, alarm.modified);
                    });
                }
                Err(_) => {
                    if !session_is_current(generation) {
                        return;
                    }
                    alarm.offline = true;
                    store.data.update(|data| {
                        if let Some(existing) = data
                            .state
                            .alarms
                            .iter_mut()
                            .find(|item| item.id == alarm.id)
                        {
                            *existing = alarm.clone();
                        }
                    });
                }
            }
            if session_is_current(generation) {
                persist(store);
            }
        });
    }

    pub fn attempt_turn_off_alarm(&self) {
        let (setting, alarm) = self
            .data
            .with_untracked(|data| (data.state.close_task, data.ringing_alarm.clone()));
        let needs_task = match setting {
            CloseTask::Force => true,
            CloseTask::Ignore => false,
            CloseTask::Obey => alarm.is_some_and(|alarm| alarm.close_task),
        };
        if needs_task {
            self.open_modal(Modal::Task);
        } else {
            self.turn_off_alarm();
        }
    }

    pub fn turn_off_alarm(&self) {
        let store = *self;
        let generation = session_generation();
        spawn_local(async move {
            if !session_is_current(generation) {
                return;
            }
            let alarm = store.data.with_untracked(|data| data.ringing_alarm.clone());
            if let Some(mut alarm) = alarm {
                alarm.snooze = vec![0];
                if alarm.occurrence == AlarmCases::Once {
                    alarm.active = false;
                }
                alarm.modified = now_ms();
                alarm.fingerprint = store
                    .data
                    .with_untracked(|data| data.state.fingerprint.clone());
                if alarm.id.ends_with("OFFLINE") {
                    alarm.offline = true;
                    store.data.update(|data| {
                        if let Some(existing) = data
                            .state
                            .alarms
                            .iter_mut()
                            .find(|item| item.id == alarm.id)
                        {
                            *existing = alarm.clone();
                        }
                    });
                    persist(store);
                } else {
                    match store.client().update_alarm(&alarm).await {
                        Ok(saved) => {
                            if !session_is_current(generation) {
                                return;
                            }
                            store.data.update(|data| {
                                apply_alarm_response(&mut data.state.alarms, saved, alarm.modified);
                            });
                        }
                        Err(_) => {
                            if !session_is_current(generation) {
                                return;
                            }
                            alarm.offline = true;
                            store.data.update(|data| {
                                if let Some(existing) = data
                                    .state
                                    .alarms
                                    .iter_mut()
                                    .find(|item| item.id == alarm.id)
                                {
                                    *existing = alarm.clone();
                                }
                            });
                        }
                    }
                    if !session_is_current(generation) {
                        return;
                    }
                    persist(store);
                }
            }
            if !session_is_current(generation) {
                return;
            }
            stop_audio();
            store.modal.set(None);
            store.data.update(|data| data.ringing_alarm = None);
            store.navigate(Route::Alarms);
        });
    }
}
