use chrono::Local;
use eframe::egui::{self, Color32, RichText};
use untamo_core::domain::{capitalize, stringify_date_arr, stringify_time};
use untamo_core::models::{AlarmCases, SessionStatus};
use untamo_core::state::generate_fingerprint;

use crate::app::{AppEvent, UntamoApp};
use crate::ui::icons::Icon;
use crate::ui::state::{AlarmEditorUi, EmojiTarget, ToastKind, apply_time_wheel_step};
use crate::ui::theme::{self, Palette};
use crate::ui::time_picker::{parse_iso_date, today_iso_date};
use crate::ui::widgets::{self, ButtonSize, ButtonVariant};

impl UntamoApp {
    pub(crate) fn show_alarm_editor_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.alarm_editor.open {
            return;
        }
        let editing = self.alarm_editor.editing_id.is_some();
        let title = if editing {
            "Edit Alarm"
        } else {
            "Add an alarm"
        };
        let outcome = widgets::modal(ctx, p, "alarm-editor", title, 512.0, 680.0, |ui| {
            let mut close = false;

            let narrow = ui.available_width() < 520.0;
            // Message + emoji
            if narrow {
                widgets::label_bold(ui, p, "Message");
                ui.horizontal(|ui| {
                    let input_width = (ui.available_width() - 40.0).clamp(100.0, 360.0);
                    let (_, input_rect) = widgets::text_input_with_rect(
                        ui,
                        p,
                        &mut self.alarm_editor.alarm.label,
                        "Alarm",
                        false,
                        input_width,
                        "Message",
                    );
                    if self.emoji.picker_open && self.emoji.target == Some(EmojiTarget::AlarmLabel)
                    {
                        self.emoji.anchor = Some(input_rect);
                    }
                    if widgets::icon_button(
                        ui,
                        p,
                        Icon::AlarmClock,
                        ButtonVariant::Default,
                        ButtonSize::Md,
                    )
                    .clicked()
                    {
                        self.toggle_emoji_picker(EmojiTarget::AlarmLabel, input_rect);
                    }
                });
            } else {
                ui.horizontal(|ui| {
                    widgets::label_bold(ui, p, "Message");
                    let input_width = (ui.available_width() - 120.0).clamp(100.0, 360.0);
                    let (_, input_rect) = widgets::text_input_with_rect(
                        ui,
                        p,
                        &mut self.alarm_editor.alarm.label,
                        "Alarm",
                        false,
                        input_width,
                        "Message",
                    );
                    if self.emoji.picker_open && self.emoji.target == Some(EmojiTarget::AlarmLabel)
                    {
                        self.emoji.anchor = Some(input_rect);
                    }
                    if widgets::icon_button(
                        ui,
                        p,
                        Icon::AlarmClock,
                        ButtonVariant::Default,
                        ButtonSize::Md,
                    )
                    .clicked()
                    {
                        self.toggle_emoji_picker(EmojiTarget::AlarmLabel, input_rect);
                    }
                });
            }
            ui.add_space(8.0);

            let mut show_time_and_type = |ui: &mut egui::Ui, time_col: bool, type_col: bool| {
                if time_col {
                    widgets::label_bold(ui, p, "Time");
                    let time = self.alarm_editor.alarm.time;
                    let (display_time, suffix) = if self.state.clock24 {
                        (time, None)
                    } else {
                        let (converted, suffix) = untamo_core::domain::time24h_to_time12h(time);
                        (converted, Some(suffix))
                    };
                    let display = stringify_time(display_time);
                    let column_width = ui.available_width();
                    let box_width = 170.0_f32.min(column_width);
                    let (outer_rect, _) = ui
                        .allocate_exact_size(egui::vec2(column_width, 70.0), egui::Sense::hover());
                    let rect = egui::Rect::from_center_size(
                        outer_rect.center(),
                        egui::vec2(box_width, 70.0),
                    );
                    let response = ui.interact(
                        rect,
                        ui.make_persistent_id("alarm_time_screen"),
                        egui::Sense::click(),
                    );
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), "Alarm time")
                    });
                    if response.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if response.clicked() {
                        self.open_time_picker();
                    }
                    if response.hovered() {
                        // Reference `TimeSelector` handles discrete DOM `wheel`
                        // events, not egui's exponentially smoothed scroll
                        // delta (which repeats one notch across frames). Use
                        // the raw wheel events for this pass instead.
                        let now = ui.input(|input| input.time);
                        let wheel_deltas: Vec<f32> = ui.input(|input| {
                            input
                                .events
                                .iter()
                                .filter_map(|event| match event {
                                    egui::Event::MouseWheel { delta, .. } if delta.y != 0.0 => {
                                        Some(delta.y)
                                    }
                                    _ => None,
                                })
                                .collect()
                        });
                        let pointer = ui.input(|input| input.pointer.hover_pos());
                        let on_hours = pointer.is_some_and(|pos| pos.x < rect.center().x);
                        for step in self.alarm_editor.time_wheel.on_wheels(now, &wheel_deltas) {
                            apply_time_wheel_step(
                                &mut self.alarm_editor.alarm.time,
                                on_hours,
                                step,
                            );
                        }
                    }
                    if ui.is_rect_visible(rect) {
                        let fill = p.form_bg();
                        let border = p.base_content.gamma_multiply(0.35);
                        ui.painter().rect_filled(rect, 6.0, fill);
                        ui.painter().rect_stroke(
                            rect,
                            6.0,
                            egui::Stroke::new(2.5, border),
                            egui::StrokeKind::Inside,
                        );
                        let text_color = p.form_text();
                        let text_pos = rect.center()
                            - egui::vec2(0.0, if suffix.is_some() { 2.0 } else { 0.0 });
                        ui.painter().text(
                            text_pos + egui::vec2(1.0, 2.0),
                            egui::Align2::CENTER_CENTER,
                            &display,
                            theme::bold_font(40.0),
                            Color32::from_black_alpha(60),
                        );
                        ui.painter().text(
                            text_pos,
                            egui::Align2::CENTER_CENTER,
                            &display,
                            theme::bold_font(40.0),
                            text_color,
                        );
                        if let Some(suffix) = suffix {
                            ui.painter().text(
                                egui::pos2(rect.right() - 10.0, rect.bottom() - 12.0),
                                egui::Align2::RIGHT_BOTTOM,
                                suffix,
                                theme::bold_font(15.0),
                                text_color,
                            );
                        }
                    }
                }

                if type_col {
                    widgets::label_bold(ui, p, "Alarm type");
                    let options = AlarmCases::ALL;
                    let drop_width = ui.available_width().min(240.0);
                    widgets::dropdown(
                        ui,
                        p,
                        "alarm_occurrence",
                        &mut self.alarm_editor.alarm.occurrence,
                        &options,
                        |case| capitalize(case.as_str()),
                        drop_width,
                        "Alarm type",
                    );
                    if matches!(
                        self.alarm_editor.alarm.occurrence,
                        AlarmCases::Once | AlarmCases::Yearly
                    ) && parse_iso_date(&self.alarm_editor.date_text).is_none()
                    {
                        let today = today_iso_date();
                        self.alarm_editor.alarm.date = today;
                        self.alarm_editor.date_text = stringify_date_arr(today);
                    }
                    if self.alarm_editor.alarm.occurrence == AlarmCases::Weekly {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Weekdays")
                                .font(theme::regular_font(13.0))
                                .color(p.muted_text()),
                        );
                        let labels = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
                        let active: Vec<bool> = labels
                            .iter()
                            .enumerate()
                            .map(|(index, _)| {
                                (self.alarm_editor.alarm.weekdays & (1 << index)) != 0
                            })
                            .collect();
                        if let Some(index) = widgets::toggle_button_group(ui, p, &labels, &active) {
                            self.alarm_editor.alarm.weekdays ^= 1 << index;
                        }
                    }
                }
            };

            if narrow {
                show_time_and_type(ui, true, false);
                ui.add_space(8.0);
                show_time_and_type(ui, false, true);
            } else {
                ui.columns(2, |columns| {
                    columns[0].vertical(|ui| show_time_and_type(ui, true, false));
                    columns[1].vertical(|ui| show_time_and_type(ui, false, true));
                });
            }

            if matches!(
                self.alarm_editor.alarm.occurrence,
                AlarmCases::Once | AlarmCases::Yearly
            ) {
                ui.add_space(6.0);
                widgets::label_bold(ui, p, "Date");
                let mut date_text = self.alarm_editor.date_text.clone();
                widgets::text_input(ui, p, &mut date_text, "YYYY-MM-DD", false, 190.0, "Date");
                self.alarm_editor.date_text = date_text;
                if let Some(date) = parse_iso_date(&self.alarm_editor.date_text) {
                    self.alarm_editor.alarm.date = date;
                } else if !self.alarm_editor.date_text.trim().is_empty() {
                    ui.label(
                        RichText::new("Use YYYY-MM-DD")
                            .font(theme::regular_font(12.0))
                            .color(p.error),
                    );
                }
            }

            ui.add_space(8.0);
            widgets::label_bold(ui, p, "Devices");
            let mut devices_to_toggle: Option<String> = None;
            for device in &self.state.devices {
                let mut checked = self.alarm_editor.alarm.devices.contains(&device.id);
                let device_label = format!("{} ({})", device.device_name, device.device_type);
                ui.horizontal(|ui| {
                    if widgets::checkbox(ui, p, &mut checked, true, &device_label).changed() {
                        devices_to_toggle = Some(device.id.clone());
                    }
                    ui.label(
                        RichText::new(&device_label)
                            .font(theme::regular_font(14.0))
                            .color(p.base_content),
                    );
                });
            }
            if let Some(id) = devices_to_toggle {
                if let Some(pos) = self
                    .alarm_editor
                    .alarm
                    .devices
                    .iter()
                    .position(|d| d == &id)
                {
                    self.alarm_editor.alarm.devices.remove(pos);
                } else {
                    self.alarm_editor.alarm.devices.push(id);
                }
            }

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let mut active = self.alarm_editor.alarm.active;
                if widgets::toggle(ui, p, &mut active, true, "Active").changed() {
                    self.alarm_editor.alarm.active = active;
                }
                widgets::label(ui, p, "Active");
                ui.add_space(18.0);
                let mut close_task = self.alarm_editor.alarm.close_task;
                if widgets::toggle(ui, p, &mut close_task, true, "Closing Task").changed() {
                    self.alarm_editor.alarm.close_task = close_task;
                }
                widgets::label(ui, p, "Closing Task");
            });

            ui.add_space(8.0);
            widgets::label_bold(ui, p, "Choose the alarm tune");
            let mut tunes = self.tracks.clone();
            if tunes.is_empty() {
                tunes.push("rooster".to_owned());
            }
            if !tunes.contains(&self.alarm_editor.alarm.tune) {
                tunes.push(self.alarm_editor.alarm.tune.clone());
            }
            ui.horizontal(|ui| {
                let tune_width = (ui.available_width() - 96.0).clamp(100.0, 420.0);
                widgets::dropdown(
                    ui,
                    p,
                    "alarm_tune",
                    &mut self.alarm_editor.alarm.tune,
                    &tunes,
                    |tune| tune.clone(),
                    tune_width,
                    "Alarm tune",
                );
                let tune = self.alarm_editor.alarm.tune.clone();
                let previewing =
                    self.audio_playing && self.audio_track == tune && !self.audio_repeat;
                if widgets::icon_button(
                    ui,
                    p,
                    if previewing { Icon::Square } else { Icon::Play },
                    ButtonVariant::Info,
                    ButtonSize::Sm,
                )
                .clicked()
                {
                    self.toggle_preview_tune(&tune);
                }
                if widgets::icon_button(
                    ui,
                    p,
                    Icon::RefreshCw,
                    ButtonVariant::Primary,
                    ButtonSize::Sm,
                )
                .clicked()
                {
                    self.spawn_audio_list();
                }
            });

            ui.add_space(24.0);
            widgets::modal_actions(ui, |ui| {
                if widgets::button(ui, p, "Save", ButtonVariant::Success, ButtonSize::Md).clicked()
                {
                    let parsed_date = if matches!(
                        self.alarm_editor.alarm.occurrence,
                        AlarmCases::Once | AlarmCases::Yearly
                    ) {
                        parse_iso_date(&self.alarm_editor.date_text)
                    } else {
                        Some(self.alarm_editor.alarm.date)
                    };
                    let alarm = &mut self.alarm_editor.alarm;
                    if alarm.devices.is_empty() {
                        self.notify(ToastKind::Error, "Add alarm", "No devices set");
                    } else if alarm.occurrence == AlarmCases::Weekly && alarm.weekdays == 0 {
                        self.notify(ToastKind::Error, "Add alarm", "No weekdays set");
                    } else if parsed_date.is_none() {
                        self.notify(ToastKind::Error, "Add alarm", "Invalid date");
                    } else {
                        if let Some(date) = parsed_date {
                            alarm.date = date;
                        }
                        alarm.label = alarm.label.trim().to_owned();
                        alarm.normalize_for_save();
                        alarm.fingerprint = if self.state.fingerprint.is_empty() {
                            self.state.fingerprint = generate_fingerprint();
                            self.state.fingerprint.clone()
                        } else {
                            self.state.fingerprint.clone()
                        };
                        alarm.modified = Local::now().timestamp_millis();
                        let mut alarm = alarm.clone();
                        let editing_id = self.alarm_editor.editing_id.clone();
                        if self.session_offline || self.session == SessionStatus::Guest {
                            self.save_alarm_offline(alarm, editing_id);
                            close = true;
                        } else {
                            let api = self.api.clone();
                            let events = self.events.clone();
                            let generation = self.auth_generation;
                            if let Some(id) = editing_id {
                                alarm.id = id;
                                let attempted = alarm.clone();
                                self.runtime.spawn(async move {
                                    let result = api.update_alarm(&alarm).await;
                                    events.send(AppEvent::AlarmUpdated {
                                        generation,
                                        alarm: attempted,
                                        result,
                                        from_toggle: false,
                                    });
                                });
                            } else {
                                alarm.id.clear();
                                let attempted = alarm.clone();
                                self.runtime.spawn(async move {
                                    let result = api.create_alarm(&alarm).await;
                                    events.send(AppEvent::AlarmCreated {
                                        generation,
                                        alarm: attempted,
                                        result,
                                    });
                                });
                            }
                        }
                    }
                }
                if widgets::button(ui, p, "Cancel", ButtonVariant::Outline, ButtonSize::Md)
                    .clicked()
                {
                    close = true;
                }
            });
            close
        });
        if outcome.close || outcome.inner {
            self.alarm_editor = AlarmEditorUi::default();
        }
    }
}
