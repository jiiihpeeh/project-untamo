use super::UntamoApp;
use crate::app::AppEvent;
use crate::ui::state::*;
use untamo_core::domain::sync::{apply_alarm_response, apply_server_alarm};

impl UntamoApp {
    pub(super) fn handle_alarms_event(&mut self, event: AppEvent) {
        match event {
            AppEvent::AlarmCreated { alarm, result, .. } => match result {
                Ok(alarm) => {
                    apply_server_alarm(&mut self.state.alarms, alarm);
                    self.alarm_editor = AlarmEditorUi::default();
                    self.save();
                    self.notify(ToastKind::Success, "Alarm", "Alarm inserted");
                }
                Err(_) => {
                    let mut offline = alarm;
                    offline.id = format!("{}OFFLINE", untamo_core::state::generate_fingerprint());
                    offline.offline = true;
                    self.state.alarms.push(offline);
                    self.alarm_editor = AlarmEditorUi::default();
                    self.save();
                    self.notify(
                        ToastKind::Error,
                        "Edit Alarm",
                        "Alarm edit save failed (offline mode)",
                    );
                }
            },
            AppEvent::AlarmUpdated {
                alarm,
                result,
                from_toggle,
                ..
            } => match result {
                Ok(saved) => {
                    let applied =
                        apply_alarm_response(&mut self.state.alarms, saved, alarm.modified);
                    if !from_toggle {
                        self.alarm_editor = AlarmEditorUi::default();
                    }
                    self.save();
                    if applied {
                        self.notify(ToastKind::Success, "Edit Alarm", "Alarm modified");
                    } else {
                        self.notify(
                            ToastKind::Info,
                            "Edit Alarm",
                            "Alarm was modified on another device",
                        );
                    }
                }
                Err(_) => {
                    let mut offline = alarm;
                    offline.offline = true;
                    if let Some(existing) =
                        self.state.alarms.iter_mut().find(|a| a.id == offline.id)
                    {
                        *existing = offline;
                    } else {
                        self.state.alarms.push(offline);
                    }
                    if !from_toggle {
                        self.alarm_editor = AlarmEditorUi::default();
                    }
                    self.save();
                    self.notify(
                        ToastKind::Error,
                        "Edit Alarm",
                        if from_toggle {
                            "Alarm edit save failed (using offline)"
                        } else {
                            "Alarm edit save failed (offline mode)"
                        },
                    );
                }
            },
            AppEvent::OfflineAlarmInserted {
                local_id, result, ..
            } => match result {
                Ok(alarm) => {
                    self.state.alarms.retain(|a| a.id != local_id);
                    apply_server_alarm(&mut self.state.alarms, alarm);
                    self.save();
                    self.notify(
                        ToastKind::Success,
                        "Alarm",
                        "Offline Alarm inserted to an online database",
                    );
                }
                Err(_) => self.notify(
                    ToastKind::Error,
                    "Edit Alarm",
                    " Offline Alarm save failed ",
                ),
            },
            AppEvent::OfflineAlarmEdited { alarm, result, .. } => match result {
                Ok(server_alarm) => {
                    apply_alarm_response(&mut self.state.alarms, server_alarm, alarm.modified);
                    self.save();
                    self.notify(
                        ToastKind::Success,
                        "Edit Alarm",
                        "Offline edited Alarm updated online",
                    );
                }
                Err(_) => self.notify(
                    ToastKind::Error,
                    "Edit Alarm",
                    "Offline alarm edit save failed",
                ),
            },
            AppEvent::AlarmDeleted { id, result, .. } => match result {
                Ok(_) => {
                    self.state.alarms.retain(|alarm| alarm.id != id);
                    self.delete_alarm = DeleteAlarmUi::default();
                    self.save();
                    self.notify(ToastKind::Success, "Delete Alarm", "Alarm removed");
                }
                Err(_) => self.notify(
                    ToastKind::Error,
                    "Delete alarm",
                    "Delete alarm failed not supported offline",
                ),
            },
            AppEvent::AlarmSynced { alarm, result, .. } => match result {
                Ok(saved) => {
                    if apply_alarm_response(&mut self.state.alarms, saved, alarm.modified) {
                        self.save();
                    }
                }
                Err(_) => {
                    let mut offline = alarm;
                    offline.offline = true;
                    if let Some(existing) =
                        self.state.alarms.iter_mut().find(|a| a.id == offline.id)
                    {
                        *existing = offline;
                    } else {
                        self.state.alarms.push(offline);
                    }
                    self.save();
                }
            },
            _ => {}
        }
    }
}
