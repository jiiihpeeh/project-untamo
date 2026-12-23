use chrono::Local;
use eframe::egui::{self, Align2, Color32, Context, Margin, Order, RichText, Stroke};

use untamo_core::domain::{
    stringify_time, time_padding, time_to_next_alarm_at, time_to_units, time24h_to_time12h,
};
use untamo_core::models::{Alarm, SessionStatus};

use crate::app::UntamoApp;
use crate::ui::state::{AlarmEditorUi, Route};
use crate::ui::theme::{self, Palette};
use crate::ui::widgets::{self, ButtonSize, ButtonVariant};

fn display_time(time: [u8; 2], clock24: bool) -> String {
    if clock24 {
        stringify_time(time)
    } else {
        let (converted, suffix) = time24h_to_time12h(time);
        format!("{} {}", stringify_time(converted), suffix)
    }
}

impl UntamoApp {
    pub(crate) fn show_alarm_pop(&mut self, ctx: &Context, p: &Palette) {
        if !self.alarm_pop {
            return;
        }
        if self.route != Route::Alarms
            || !matches!(self.session, SessionStatus::Valid | SessionStatus::Guest)
            || self.state.current_device.is_none()
        {
            self.alarm_pop = false;
            return;
        }

        let now = Local::now();
        let now_ms = now.timestamp_millis();
        let current_device = self.state.current_device.clone().unwrap_or_default();
        let next_alarm = self
            .state
            .alarms
            .iter()
            .filter(|alarm| alarm.active && alarm.devices.contains(&current_device))
            .min_by_key(|alarm| time_to_next_alarm_at(alarm, now))
            .cloned();
        let screen_name = self.state.user.screen_name.clone();
        let device_name = self.state.current_device_name();
        let clock24 = self.state.clock24;
        let plays = self.audio_playing;

        let mut edit_alarm: Option<Alarm> = None;
        let mut reset_snooze_id: Option<String> = None;
        let mut add_alarm = false;
        let mut stop_sound = false;

        let nav_height = self.state.height.max(32) as f32;
        let insets = crate::platform::system_insets();
        let (anchor, offset) = if self.state.nav_bar_top {
            (
                Align2::RIGHT_TOP,
                egui::vec2(
                    -120.0 - insets.right.max(0.0),
                    nav_height + insets.top.max(0.0) + 4.0,
                ),
            )
        } else {
            (
                Align2::RIGHT_BOTTOM,
                egui::vec2(
                    -120.0 - insets.right.max(0.0),
                    -(nav_height + insets.bottom.max(0.0) + 4.0),
                ),
            )
        };

        let pop_area = egui::Area::new(egui::Id::unique("alarm_pop"))
            .order(Order::Foreground)
            .anchor(anchor, offset)
            .show(ctx, |ui| {
                let frame = egui::Frame::new()
                    .fill(p.base_100)
                    .stroke(Stroke::new(1.0, p.border()))
                    .corner_radius(8)
                    .inner_margin(Margin::same(12))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 8],
                        blur: 22,
                        spread: 0,
                        color: Color32::from_black_alpha(80),
                    });
                frame
                    .show(ui, |ui| {
                        ui.set_width(250.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new(format!("Alarms for {screen_name} on {device_name}"))
                                    .font(theme::semibold_font(13.0))
                                    .color(p.base_content),
                            );
                        });
                        ui.separator();

                        if let Some(alarm) = &next_alarm {
                            ui.add_space(4.0);
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "Coming Up: {}",
                                        display_time(alarm.time, clock24)
                                    ))
                                    .font(theme::semibold_font(13.0))
                                    .color(p.base_content),
                                );
                            });
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.with_layout(
                                    egui::Layout::centered_and_justified(
                                        egui::Direction::LeftToRight,
                                    ),
                                    |ui| {
                                        if widgets::button(
                                            ui,
                                            p,
                                            "Edit the Alarm",
                                            ButtonVariant::Primary,
                                            ButtonSize::Xs,
                                        )
                                        .clicked()
                                        {
                                            edit_alarm = Some(alarm.clone());
                                        }
                                    },
                                );
                            });
                            let base_ms = untamo_core::domain::time_for_next_alarm_at(alarm, now)
                                .map(|dt| dt.timestamp_millis() - now_ms)
                                .unwrap_or(0);
                            let current_ms = time_to_next_alarm_at(alarm, now);
                            if (current_ms - base_ms).abs() >= 20 {
                                ui.add_space(4.0);
                                ui.vertical_centered(|ui| {
                                    if widgets::button(
                                        ui,
                                        p,
                                        "Reset Snooze",
                                        ButtonVariant::Default,
                                        ButtonSize::Xs,
                                    )
                                    .clicked()
                                    {
                                        reset_snooze_id = Some(alarm.id.clone());
                                    }
                                });
                            }
                            if plays {
                                ui.add_space(4.0);
                                ui.vertical_centered(|ui| {
                                    if widgets::button(
                                        ui,
                                        p,
                                        "Turn off Sound",
                                        ButtonVariant::Default,
                                        ButtonSize::Sm,
                                    )
                                    .clicked()
                                    {
                                        stop_sound = true;
                                    }
                                });
                            }
                        }

                        ui.separator();
                        ui.vertical_centered(|ui| {
                            let text = match &next_alarm {
                                Some(alarm) => {
                                    let time_ms = time_to_next_alarm_at(alarm, now).max(0);
                                    let units = time_to_units(time_ms / 1000);
                                    let time_left = if units.days == 0 {
                                        if units.hours == 0 {
                                            format!(
                                                "{}:{}",
                                                time_padding(units.minutes, 2),
                                                time_padding(units.seconds, 2)
                                            )
                                        } else {
                                            format!(
                                                "{}:{}",
                                                time_padding(units.hours, 2),
                                                time_padding(units.minutes, 2)
                                            )
                                        }
                                    } else {
                                        format!(
                                            "{} days {}:{}",
                                            units.days,
                                            time_padding(units.hours, 2),
                                            time_padding(units.minutes, 2)
                                        )
                                    };
                                    format!("Time left to next alarm: {time_left}")
                                }
                                None => "No alarms for this device".to_owned(),
                            };
                            ui.label(
                                RichText::new(text)
                                    .font(theme::regular_font(12.0))
                                    .color(p.muted_text()),
                            );
                        });
                        ui.add_space(6.0);
                        if widgets::button_full(
                            ui,
                            p,
                            "Add an Alarm",
                            ButtonVariant::Default,
                            ButtonSize::Sm,
                            250.0,
                        )
                        .clicked()
                        {
                            add_alarm = true;
                        }
                    })
                    .response
                    .rect
            });
        let pop_rect = pop_area.response.rect.union(pop_area.inner);
        let outside_press = ctx.input(|input| {
            input.pointer.any_pressed()
                && input.pointer.interact_pos().is_some_and(|pos| {
                    !pop_rect.contains(pos)
                        && !self.alarm_link_rect.is_some_and(|rect| rect.contains(pos))
                })
        });
        if outside_press {
            self.alarm_pop = false;
            return;
        }

        if let Some(alarm) = edit_alarm {
            self.alarm_editor = AlarmEditorUi::for_alarm(Some(alarm.id.clone()), alarm);
            self.alarm_pop = false;
        } else if let Some(id) = reset_snooze_id {
            self.reset_snooze_for_alarm(&id);
        } else if add_alarm {
            let draft = Alarm::new_draft(self.state.current_device.as_deref(), Local::now());
            self.alarm_editor = AlarmEditorUi::for_alarm(None, draft);
            self.alarm_pop = false;
        } else if stop_sound {
            self.stop_audio();
        }
    }
}
