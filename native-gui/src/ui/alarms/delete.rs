use eframe::egui::{self, RichText};
use untamo_core::domain::stringify_time;
use untamo_core::models::SessionStatus;

use crate::app::{AppEvent, UntamoApp};
use crate::ui::state::{DeleteAlarmUi, TaskUi, ToastKind};
use crate::ui::theme::{self, Palette};
use crate::ui::widgets::{self, ButtonSize, ButtonVariant};

impl UntamoApp {
    pub(crate) fn show_delete_alarm_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.delete_alarm.open {
            return;
        }
        let alarm = self
            .delete_alarm
            .id
            .as_ref()
            .and_then(|id| self.state.alarms.iter().find(|a| &a.id == id).cloned());
        let Some(alarm) = alarm else {
            self.delete_alarm = DeleteAlarmUi::default();
            return;
        };
        let outcome = widgets::modal(ctx, p, "delete-alarm", "Delete alarm", 384.0, 220.0, |ui| {
            let mut close = false;
            ui.label(
                RichText::new(format!(
                    "Delete alarm ({}, {} for {} devices)?",
                    alarm.occurrence,
                    stringify_time(alarm.time),
                    alarm.devices.len()
                ))
                .font(theme::regular_font(15.0))
                .color(p.base_content),
            );
            ui.label(
                RichText::new("Are you sure?")
                    .font(theme::regular_font(15.0))
                    .color(p.base_content),
            );
            ui.add_space(24.0);
            widgets::modal_actions(ui, |ui| {
                if widgets::button(ui, p, "OK", ButtonVariant::Error, ButtonSize::Md).clicked() {
                    let id = alarm.id.clone();
                    self.delete_alarm.open = false;
                    if self.session == SessionStatus::Guest {
                        self.state.alarms.retain(|item| item.id != id);
                        if self.ringing_alarm.as_deref() == Some(id.as_str()) {
                            self.stop_audio();
                            self.ringing_alarm = None;
                            self.ring_started_at = None;
                            self.ring_start_angles = None;
                            self.task = TaskUi::default();
                        }
                        self.save();
                        self.notify(ToastKind::Success, "Alarm", "Alarm removed");
                    } else if self.session_offline {
                        self.notify(
                            ToastKind::Warning,
                            "Offline",
                            "Delete alarm is not available offline.",
                        );
                    } else {
                        let api = self.api.clone();
                        let events = self.events.clone();
                        let generation = self.auth_generation;
                        self.runtime.spawn(async move {
                            let result = api.delete_alarm(&id).await;
                            events.send(AppEvent::AlarmDeleted {
                                generation,
                                id,
                                result,
                            });
                        });
                    }
                    close = true;
                }
                if widgets::button(ui, p, "Cancel", ButtonVariant::Default, ButtonSize::Md)
                    .clicked()
                {
                    close = true;
                }
            });
            close
        });
        if outcome.close || outcome.inner {
            self.delete_alarm.open = false;
        }
    }
}
