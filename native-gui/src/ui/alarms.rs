use chrono::Local;
use eframe::egui::{self, Align2, Color32, Id, Layout, Order, RichText, Ui};
use untamo_core::domain::{
    capitalize, format_remaining_clock, stringify_date_arr, stringify_time, time_for_next_alarm,
    time_to_next_alarm, weekday_display,
};
use untamo_core::models::{Alarm, AlarmCases, Device, SessionStatus};
use untamo_core::state::generate_fingerprint;

use crate::app::{AppEvent, UntamoApp};
use crate::ui::icons::Icon;
use crate::ui::state::{
    AlarmEditorUi, DeleteAlarmUi, EmojiTarget, Route, TaskUi, ToastKind, apply_time_wheel_step,
};
use crate::ui::theme::{self, Palette, hex_color};
use crate::ui::time_picker::{parse_iso_date, today_iso_date};
use crate::ui::widgets::{self, ButtonSize, ButtonVariant};

/// Hover action row expand/collapse duration in seconds (both directions).
const CARD_ACTIONS_ANIMATION_SECS: f32 = 0.30;

fn alarm_device_names(alarm: &Alarm, devices: &[Device]) -> String {
    devices
        .iter()
        .filter(|device| alarm.devices.contains(&device.id))
        .map(|device| device.device_name.clone())
        .collect::<Vec<_>>()
        .join(", ")
}

fn alarm_occurrence_info(alarm: &Alarm) -> (&'static str, String) {
    match alarm.occurrence {
        AlarmCases::Weekly => ("WEEKDAYS", weekday_display(alarm.weekdays, alarm.date)),
        AlarmCases::Once => (
            "DATE",
            format!(
                "{} {}",
                stringify_date_arr(alarm.date),
                weekday_display(alarm.weekdays, alarm.date)
            ),
        ),
        AlarmCases::Daily => ("WEEKDAYS", weekday_display(127, alarm.date)),
        AlarmCases::Yearly => (
            "DATE",
            format!(
                "{} {}",
                stringify_date_arr(alarm.date),
                weekday_display(alarm.weekdays, alarm.date)
            ),
        ),
    }
}

impl UntamoApp {
    pub(crate) fn page_alarms(&mut self, ui: &mut Ui, p: &Palette) {
        if !matches!(
            self.session,
            untamo_core::models::SessionStatus::Valid | untamo_core::models::SessionStatus::Guest
        ) {
            return;
        }
        if self.state.current_device.is_none() {
            self.redirect(Route::Welcome);
            return;
        }
        let ctx = ui.ctx().clone();
        let mut sorted: Vec<(usize, Alarm, i64)> = self
            .state
            .alarms
            .iter()
            .cloned()
            .enumerate()
            .filter(|(_, alarm)| {
                alarm
                    .devices
                    .iter()
                    .any(|id| self.state.viewable_devices.contains(id))
            })
            .map(|(original_index, alarm)| {
                let next = time_for_next_alarm(&alarm)
                    .map(|dt| dt.timestamp_millis())
                    .unwrap_or(i64::MAX);
                (original_index, alarm, next)
            })
            .collect();
        sorted.sort_by_key(|(index, _, next)| (*next, *index));

        // Tailwind `mx-auto w-full max-w-[80%] px-4`: the card container is
        // 80% of the viewport width (capped to available width) with 16px
        // horizontal padding, and cards fill the resulting content width.
        let viewport_width = ui.ctx().content_rect().width();
        let card_width = (viewport_width * 0.8).max(120.0).min(ui.available_width());
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), 0.0),
            Layout::top_down(egui::Align::Center),
            |ui| {
                ui.set_width(ui.available_width());
                // Cards use `mb-1` (4px) explicitly; avoid egui's default
                // item spacing adding to it between cards.
                ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
                let mut pending_action: Option<AlarmAction> = None;
                let measure = |ui: &Ui, text: &str, font: egui::FontId| -> egui::Vec2 {
                    ui.painter()
                        .layout_no_wrap(text.to_owned(), font, Color32::WHITE)
                        .size()
                };
                let max_token_width = |ui: &Ui, text: &str, font: egui::FontId| -> f32 {
                    text.split(|c: char| c.is_whitespace() || c == ',')
                        .filter(|token| !token.is_empty())
                        .map(|token| measure(ui, token, font.clone()).x)
                        .fold(0.0_f32, f32::max)
                };
                let action_label_font = theme::semibold_font(12.0);
                let action_label_height = ui
                    .painter()
                    .layout_no_wrap("EDIT".to_owned(), action_label_font.clone(), Color32::WHITE)
                    .size()
                    .y;
                // 8px card-body gap + 8px mt-2, 1px border, 8px pt-2, label
                // + 4px gap + the tallest 24px control (edit/delete btn-xs).
                let full_actions_height = 16.0 + 1.0 + 8.0 + action_label_height + 4.0 + 24.0;

                let time_font = theme::bold_font(24.0);
                let suffix_font = theme::bold_font(14.0);
                let heading_font = theme::semibold_font(12.0);
                let value_font = theme::regular_font(14.0);
                let card_inner_width = (card_width - 16.0).max(1.0);
                let mut max_time_w = 0.0_f32;
                let mut max_devices_w = 0.0_f32;
                let mut max_occurrence_w = 0.0_f32;
                let mut min_devices_w = 0.0_f32;
                let mut min_occurrence_w = 0.0_f32;
                let mut heading_h = 0.0_f32;
                for (_, alarm, _) in &sorted {
                    let (display_time, suffix) = if self.state.clock24 {
                        (stringify_time(alarm.time), None)
                    } else {
                        let (converted, suffix) =
                            untamo_core::domain::time24h_to_time12h(alarm.time);
                        (stringify_time(converted), Some(suffix.to_uppercase()))
                    };
                    let time_size = measure(ui, &display_time, time_font.clone());
                    let suffix_size = suffix
                        .as_deref()
                        .map(|value| measure(ui, value, suffix_font.clone()));
                    let time_w =
                        time_size.x + suffix_size.as_ref().map_or(0.0, |size| 4.0 + size.x);
                    let names = alarm_device_names(alarm, &self.state.devices);
                    let devices_heading_size = measure(ui, "DEVICES", heading_font.clone());
                    let devices_value_size = measure(ui, &names, value_font.clone());
                    let devices_w = devices_heading_size.x.max(devices_value_size.x).max(1.0);
                    let (occ_heading, occ_value) = alarm_occurrence_info(alarm);
                    let occ_heading_size = measure(ui, occ_heading, heading_font.clone());
                    let occ_value_size = measure(ui, &occ_value, value_font.clone());
                    let occ_w = occ_heading_size.x.max(occ_value_size.x).max(1.0);
                    let devices_token_w = max_token_width(ui, &names, value_font.clone()) + 2.0;
                    let occ_token_w = max_token_width(ui, &occ_value, value_font.clone()) + 2.0;
                    max_time_w = max_time_w.max(time_w);
                    max_devices_w = max_devices_w.max(devices_w);
                    max_occurrence_w = max_occurrence_w.max(occ_w);
                    min_devices_w = min_devices_w
                        .max(devices_heading_size.x)
                        .max(devices_token_w.min(card_inner_width));
                    min_occurrence_w = min_occurrence_w
                        .max(occ_heading_size.x)
                        .max(occ_token_w.min(card_inner_width));
                    heading_h = heading_h
                        .max(devices_heading_size.y)
                        .max(occ_heading_size.y);
                }
                if heading_h == 0.0 {
                    heading_h = measure(ui, "DEVICES", heading_font.clone()).y;
                }
                let time_col_w = max_time_w.min(card_inner_width);
                let devices_natural = max_devices_w.min(card_inner_width);
                let occurrence_natural = max_occurrence_w.min(card_inner_width);
                let grid_gap = 8.0;
                let available_for_text = (card_inner_width - time_col_w - grid_gap * 2.0).max(0.0);
                let (devices_col_w, occurrence_col_w, edge, between) =
                    if devices_natural + occurrence_natural <= available_for_text {
                        let natural_total = time_col_w + devices_natural + occurrence_natural;
                        let free = (card_inner_width - natural_total).max(0.0);
                        (devices_natural, occurrence_natural, free / 6.0, free / 3.0)
                    } else if available_for_text >= min_devices_w + min_occurrence_w {
                        let mut occurrence_col_w = occurrence_natural
                            .min((available_for_text - min_devices_w).max(min_occurrence_w))
                            .max(min_occurrence_w);
                        let mut devices_col_w =
                            (available_for_text - occurrence_col_w).max(min_devices_w);
                        let devices_floor = devices_natural.max(min_devices_w);
                        if devices_col_w > devices_floor {
                            let spare = devices_col_w - devices_floor;
                            let extra = spare.min((occurrence_natural - occurrence_col_w).max(0.0));
                            occurrence_col_w += extra;
                            devices_col_w -= extra;
                        }
                        (devices_col_w, occurrence_col_w, 0.0, grid_gap)
                    } else {
                        (devices_natural, occurrence_natural, 0.0, grid_gap)
                    };

                for (ordered_index, (_, alarm, _)) in sorted.iter().enumerate() {
                    let color = if !alarm.active {
                        hex_color(&self.state.card_colors.inactive).unwrap_or(Color32::GRAY)
                    } else if ordered_index % 2 == 0 {
                        hex_color(&self.state.card_colors.odd).unwrap_or(Color32::YELLOW)
                    } else {
                        hex_color(&self.state.card_colors.even).unwrap_or(Color32::LIGHT_BLUE)
                    };
                    let expanded = self.expanded_alarm.as_deref() == Some(alarm.id.as_str());
                    let rect_key = Id::unique(("alarm_card_rect", alarm.id.as_str()));
                    let previous_rect = ui.ctx().data(|data| data.get_temp::<egui::Rect>(rect_key));
                    let hovered = previous_rect.is_some_and(|rect| ui.rect_contains_pointer(rect));
                    let show_actions = expanded || hovered;
                    let action_open = ui.ctx().animate_bool_with_time_and_easing(
                        Id::unique(("alarm_card_actions_open", alarm.id.as_str())),
                        show_actions,
                        CARD_ACTIONS_ANIMATION_SECS,
                        egui::emath::easing::cubic_in_out,
                    );
                    if show_actions {
                        ui.ctx()
                            .request_repaint_after(std::time::Duration::from_millis(500));
                    }
                    // Touch screens have no hover: tapping the card toggles the
                    // same action row. Child buttons registered afterwards sit
                    // above this background hit area and keep receiving clicks.
                    if ui.input(|input| input.has_touch_screen())
                        && let Some(rect) = previous_rect
                    {
                        let tap = ui.interact(
                            rect,
                            ui.make_persistent_id(("alarm_card_tap", alarm.id.as_str())),
                            egui::Sense::click(),
                        );
                        tap.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::Role::Button,
                                ui.is_enabled(),
                                format!("Toggle actions for {}", alarm.label),
                            )
                        });
                        if tap.clicked() {
                            pending_action = Some(AlarmAction::ToggleExpanded(alarm.id.clone()));
                        }
                    }

                    let frame = egui::Frame::new()
                        .fill(color)
                        .corner_radius(8)
                        .inner_margin(egui::Margin::same(8))
                        .shadow(egui::epaint::Shadow {
                            offset: [0, 1],
                            blur: 3,
                            spread: 0,
                            color: Color32::from_black_alpha(26),
                        });
                    let card_response = ui
                        .allocate_ui_with_layout(
                            egui::vec2(card_width, 0.0),
                            Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.set_width(card_width);
                                frame
                                    .show(ui, |ui| {
                                        ui.set_width(card_width - 16.0);
                                        ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
                                        let text_color = p.base_content;

                                        // Message row: `Occurrence: <strong>Label</strong>`
                                        // with the countdown appended while hovered
                                        // (kept mounted while the action row animates).
                                        let timing = if show_actions || action_open > 0.001 {
                                            let ms = time_to_next_alarm(alarm).max(0);
                                            format!(
                                                " ({})",
                                                format_remaining_clock(
                                                    (ms as f64 / 1000.0).round() as i64
                                                )
                                            )
                                        } else {
                                            String::new()
                                        };
                                        let header_font = theme::regular_font(14.0);
                                        let strong_font = theme::bold_font(14.0);
                                        let timing_font = theme::regular_font(12.0);
                                        let header_width = ui.available_width();
                                        let timing_color = text_color
                                            .gamma_multiply(0.7 * action_open.clamp(0.0, 1.0));
                                        let mut header_job = egui::text::LayoutJob::default();
                                        header_job.wrap.max_width = header_width;
                                        header_job.halign = egui::Align::Center;
                                        header_job.append(
                                            &format!("{}: ", capitalize(alarm.occurrence.as_str())),
                                            0.0,
                                            egui::TextFormat {
                                                font_id: header_font.clone(),
                                                color: text_color,
                                                ..Default::default()
                                            },
                                        );
                                        header_job.append(
                                            &alarm.label,
                                            0.0,
                                            egui::TextFormat {
                                                font_id: strong_font,
                                                color: text_color,
                                                ..Default::default()
                                            },
                                        );
                                        if !timing.is_empty() {
                                            header_job.append(
                                                " ",
                                                0.0,
                                                egui::TextFormat {
                                                    font_id: timing_font.clone(),
                                                    color: timing_color,
                                                    ..Default::default()
                                                },
                                            );
                                            header_job.append(
                                                &timing,
                                                0.0,
                                                egui::TextFormat {
                                                    font_id: timing_font,
                                                    color: timing_color,
                                                    ..Default::default()
                                                },
                                            );
                                        }
                                        ui.allocate_ui_with_layout(
                                            egui::vec2(header_width, 0.0),
                                            Layout::top_down(egui::Align::Center),
                                            |ui| {
                                                ui.set_width(header_width);
                                                ui.add(egui::Label::new(header_job).wrap());
                                            },
                                        );
                                        ui.add_space(8.0);

                                        let (display_time, suffix) = if self.state.clock24 {
                                            (stringify_time(alarm.time), None)
                                        } else {
                                            let (converted, suffix) =
                                                untamo_core::domain::time24h_to_time12h(alarm.time);
                                            (stringify_time(converted), Some(suffix))
                                        };
                                        let suffix = suffix.map(|value| value.to_uppercase());
                                        let time_text_size =
                                            measure(ui, &display_time, time_font.clone());
                                        let suffix_size = suffix
                                            .as_deref()
                                            .map(|value| measure(ui, value, suffix_font.clone()));
                                        let time_w = time_text_size.x
                                            + suffix_size.as_ref().map_or(0.0, |size| 4.0 + size.x);
                                        let time_h = time_text_size
                                            .y
                                            .max(suffix_size.as_ref().map_or(0.0, |size| size.y));

                                        let names = alarm_device_names(alarm, &self.state.devices);
                                        let devices_heading = "DEVICES";
                                        let (occurrence_heading, occurrence_value) =
                                            alarm_occurrence_info(alarm);
                                        let devices_value_h = if names.is_empty() {
                                            0.0
                                        } else {
                                            ui.painter()
                                                .layout(
                                                    names.clone(),
                                                    value_font.clone(),
                                                    Color32::WHITE,
                                                    devices_col_w,
                                                )
                                                .size()
                                                .y
                                        };
                                        let occurrence_value_h = ui
                                            .painter()
                                            .layout(
                                                occurrence_value.clone(),
                                                value_font.clone(),
                                                Color32::WHITE,
                                                occurrence_col_w,
                                            )
                                            .size()
                                            .y;
                                        let devices_h = heading_h + 4.0 + devices_value_h;
                                        let occurrence_h = heading_h + 4.0 + occurrence_value_h;
                                        let text_h = devices_h.max(occurrence_h);
                                        let row_h = time_h.max(text_h);
                                        let text_offset = ((row_h - text_h) / 2.0).max(0.0);
                                        let render_columns = |ui: &mut Ui| {
                                            ui.allocate_ui_with_layout(
                                                egui::vec2(time_col_w, row_h),
                                                Layout::top_down(egui::Align::Min)
                                                    .with_main_align(egui::Align::Min),
                                                |ui| {
                                                    ui.set_width(time_col_w);
                                                    ui.add_space(((row_h - time_h) / 2.0).max(0.0));
                                                    ui.with_layout(
                                                        Layout::left_to_right(egui::Align::Max),
                                                        |ui| {
                                                            ui.spacing_mut().item_spacing.x = 4.0;
                                                            ui.add_space(
                                                                ((time_col_w - time_w) / 2.0)
                                                                    .max(0.0),
                                                            );
                                                            ui.label(
                                                                RichText::new(&display_time)
                                                                    .font(time_font.clone())
                                                                    .color(text_color),
                                                            );
                                                            if let Some(suffix) = suffix.as_deref()
                                                            {
                                                                ui.label(
                                                                    RichText::new(suffix)
                                                                        .font(suffix_font.clone())
                                                                        .color(text_color),
                                                                );
                                                            }
                                                        },
                                                    );
                                                },
                                            );
                                            ui.add_space(between);

                                            ui.allocate_ui_with_layout(
                                                egui::vec2(devices_col_w, row_h),
                                                Layout::top_down(egui::Align::Center)
                                                    .with_main_align(egui::Align::Min),
                                                |ui| {
                                                    ui.set_width(devices_col_w);
                                                    ui.add_space(text_offset);
                                                    ui.allocate_ui_with_layout(
                                                        egui::vec2(devices_col_w, heading_h),
                                                        Layout::top_down(egui::Align::Center),
                                                        |ui| {
                                                            ui.set_width(devices_col_w);
                                                            ui.set_height(heading_h);
                                                            ui.label(
                                                                RichText::new(devices_heading)
                                                                    .font(heading_font.clone())
                                                                    .color(text_color),
                                                            );
                                                        },
                                                    );
                                                    ui.add_space(4.0);
                                                    ui.add(
                                                        egui::Label::new(
                                                            RichText::new(&names)
                                                                .font(value_font.clone())
                                                                .color(text_color),
                                                        )
                                                        .wrap(),
                                                    );
                                                },
                                            );
                                            ui.add_space(between);

                                            ui.allocate_ui_with_layout(
                                                egui::vec2(occurrence_col_w, row_h),
                                                Layout::top_down(egui::Align::Center)
                                                    .with_main_align(egui::Align::Min),
                                                |ui| {
                                                    ui.set_width(occurrence_col_w);
                                                    ui.add_space(text_offset);
                                                    ui.allocate_ui_with_layout(
                                                        egui::vec2(occurrence_col_w, heading_h),
                                                        Layout::top_down(egui::Align::Center),
                                                        |ui| {
                                                            ui.set_width(occurrence_col_w);
                                                            ui.set_height(heading_h);
                                                            ui.label(
                                                                RichText::new(occurrence_heading)
                                                                    .font(heading_font.clone())
                                                                    .color(text_color),
                                                            );
                                                        },
                                                    );
                                                    ui.add_space(4.0);
                                                    ui.add(
                                                        egui::Label::new(
                                                            RichText::new(&occurrence_value)
                                                                .font(value_font.clone())
                                                                .color(text_color),
                                                        )
                                                        .wrap(),
                                                    );
                                                },
                                            );
                                        };
                                        let grid_row_width = edge * 2.0
                                            + time_col_w
                                            + between * 2.0
                                            + devices_col_w
                                            + occurrence_col_w;
                                        if grid_row_width <= card_inner_width + 0.5 {
                                            ui.allocate_ui_with_layout(
                                                egui::vec2(card_inner_width, row_h),
                                                Layout::left_to_right(egui::Align::Min),
                                                |ui| {
                                                    ui.set_width(card_inner_width);
                                                    ui.spacing_mut().item_spacing =
                                                        egui::vec2(0.0, 0.0);
                                                    ui.add_space(edge);
                                                    render_columns(ui);
                                                    ui.add_space(edge);
                                                },
                                            );
                                        } else {
                                            ui.horizontal_wrapped(|ui| {
                                                ui.set_max_width(card_inner_width);
                                                ui.spacing_mut().item_spacing =
                                                    egui::vec2(0.0, 8.0);
                                                ui.add_space(edge);
                                                render_columns(ui);
                                                ui.add_space(edge);
                                            });
                                        }

                                        if show_actions || action_open > 0.001 {
                                            let width = ui.available_width();
                                            let visible_height =
                                                full_actions_height * action_open.clamp(0.0, 1.0);
                                            let (clip_rect, _) = ui.allocate_exact_size(
                                                egui::vec2(width, visible_height),
                                                egui::Sense::hover(),
                                            );
                                            if action_open > 0.001 {
                                                let full_rect = egui::Rect::from_min_size(
                                                    clip_rect.min,
                                                    egui::vec2(width, full_actions_height),
                                                );
                                                let parent_clip = ui.clip_rect();
                                                let mut action_ui = ui.new_child(
                                                    egui::UiBuilder::new()
                                                        .id_salt((
                                                            "alarm_actions",
                                                            alarm.id.as_str(),
                                                        ))
                                                        .max_rect(full_rect)
                                                        .layout(
                                                            Layout::top_down(egui::Align::Min)
                                                                .with_main_align(egui::Align::Min),
                                                        ),
                                                );
                                                action_ui.set_clip_rect(
                                                    parent_clip.intersect(clip_rect),
                                                );
                                                action_ui.set_opacity(action_open.clamp(0.0, 1.0));
                                                action_ui.spacing_mut().item_spacing =
                                                    egui::vec2(0.0, 0.0);
                                                let ui = &mut action_ui;
                                                // `.card-body` flex gap (8px) + action row
                                                // `mt-2` (8px) before `border-t border-black/10`.
                                                ui.add_space(16.0);
                                                let (line_rect, _) = ui.allocate_exact_size(
                                                    egui::vec2(ui.available_width(), 1.0),
                                                    egui::Sense::hover(),
                                                );
                                                ui.painter().rect_filled(
                                                    line_rect,
                                                    0.0,
                                                    Color32::from_rgba_unmultiplied(0, 0, 0, 26),
                                                );
                                                ui.add_space(8.0);
                                                let gap = 4.0;
                                                let width = ui.available_width();
                                                let column_width = width / 3.0;
                                                ui.allocate_ui_with_layout(
                                                    egui::vec2(width, 0.0),
                                                    Layout::left_to_right(egui::Align::Min),
                                                    |ui| {
                                                        ui.spacing_mut().item_spacing.x = 0.0;
                                                        // Edit
                                                        ui.allocate_ui_with_layout(
                                                            egui::vec2(column_width, 0.0),
                                                            Layout::top_down(egui::Align::Center)
                                                                .with_main_align(egui::Align::Min),
                                                            |ui| {
                                                                ui.set_width(column_width);
                                                                ui.spacing_mut().item_spacing.y =
                                                                    gap;
                                                                ui.label(
                                                                    RichText::new("EDIT")
                                                                        .font(
                                                                            action_label_font
                                                                                .clone(),
                                                                        )
                                                                        .color(text_color),
                                                                );
                                                                if widgets::icon_button_natural(
                                                                    ui,
                                                                    p,
                                                                    Icon::Pencil,
                                                                    ButtonVariant::Warning,
                                                                    ButtonSize::Xs,
                                                                    12.0,
                                                                )
                                                                .clicked()
                                                                {
                                                                    pending_action =
                                                                        Some(AlarmAction::Edit(
                                                                            alarm.clone(),
                                                                        ));
                                                                }
                                                            },
                                                        );
                                                        // Active
                                                        ui.allocate_ui_with_layout(
                                                            egui::vec2(column_width, 0.0),
                                                            Layout::top_down(egui::Align::Center)
                                                                .with_main_align(egui::Align::Min),
                                                            |ui| {
                                                                ui.set_width(column_width);
                                                                ui.spacing_mut().item_spacing.y =
                                                                    gap;
                                                                ui.label(
                                                                    RichText::new("ACTIVE")
                                                                        .font(
                                                                            action_label_font
                                                                                .clone(),
                                                                        )
                                                                        .color(text_color),
                                                                );
                                                                let mut active = alarm.active;
                                                                if widgets::toggle_small(
                                                                    ui,
                                                                    p,
                                                                    &mut active,
                                                                    true,
                                                                    &format!(
                                                                        "Active for {}",
                                                                        alarm.label
                                                                    ),
                                                                )
                                                                .changed()
                                                                {
                                                                    pending_action = Some(
                                                                        AlarmAction::ToggleActive(
                                                                            alarm.clone(),
                                                                            active,
                                                                        ),
                                                                    );
                                                                }
                                                            },
                                                        );
                                                        // Delete
                                                        ui.allocate_ui_with_layout(
                                                            egui::vec2(column_width, 0.0),
                                                            Layout::top_down(egui::Align::Center)
                                                                .with_main_align(egui::Align::Min),
                                                            |ui| {
                                                                ui.set_width(column_width);
                                                                ui.spacing_mut().item_spacing.y =
                                                                    gap;
                                                                ui.label(
                                                                    RichText::new("DELETE")
                                                                        .font(
                                                                            action_label_font
                                                                                .clone(),
                                                                        )
                                                                        .color(text_color),
                                                                );
                                                                if widgets::icon_button_natural(
                                                                    ui,
                                                                    p,
                                                                    Icon::Trash2,
                                                                    ButtonVariant::Error,
                                                                    ButtonSize::Xs,
                                                                    12.0,
                                                                )
                                                                .clicked()
                                                                {
                                                                    pending_action =
                                                                        Some(AlarmAction::Delete(
                                                                            alarm.id.clone(),
                                                                        ));
                                                                }
                                                            },
                                                        );
                                                    },
                                                );
                                            }
                                        }
                                    })
                                    .response
                                    .rect
                            },
                        )
                        .inner;
                    let card_hover_rect = if show_actions || action_open > 0.001 {
                        let remaining = full_actions_height * (1.0 - action_open.clamp(0.0, 1.0));
                        egui::Rect::from_min_size(
                            card_response.min,
                            egui::vec2(card_response.width(), card_response.height() + remaining),
                        )
                    } else {
                        card_response
                    };
                    ui.ctx()
                        .data_mut(|data| data.insert_temp(rect_key, card_hover_rect));
                    ui.add_space(4.0);
                }
                if let Some(action) = pending_action {
                    match action {
                        AlarmAction::ToggleExpanded(id) => {
                            self.expanded_alarm =
                                if self.expanded_alarm.as_deref() == Some(id.as_str()) {
                                    None
                                } else {
                                    Some(id)
                                };
                        }
                        AlarmAction::Edit(alarm) => {
                            let id = alarm.id.clone();
                            self.alarm_editor = AlarmEditorUi::for_alarm(Some(id), alarm);
                        }
                        AlarmAction::Delete(id) => {
                            self.delete_alarm = DeleteAlarmUi {
                                open: true,
                                id: Some(id),
                            };
                        }
                        AlarmAction::ToggleActive(mut alarm, active) => {
                            alarm.active = active;
                            alarm.fingerprint = self.state.fingerprint.clone();
                            alarm.modified = Local::now().timestamp_millis();
                            if self.session_offline || self.session == SessionStatus::Guest {
                                let id = alarm.id.clone();
                                self.save_alarm_offline(alarm, Some(id));
                            } else {
                                let api = self.api.clone();
                                let events = self.events.clone();
                                let attempted = alarm.clone();
                                self.runtime.spawn(async move {
                                    let result = api.update_alarm(&alarm).await;
                                    events.send(AppEvent::AlarmUpdated {
                                        alarm: attempted,
                                        result,
                                        from_toggle: true,
                                    });
                                });
                            }
                        }
                    }
                }
            },
        );

        // Floating add button. Include Android system/navigation insets so the
        // FAB stays above the gesture bar (and the bottom navbar when present).
        let nav_height = self.state.height.max(32) as f32;
        let insets = crate::platform::system_insets();
        let safe_bottom = insets.bottom.max(insets.ime).max(0.0);
        let safe_right = insets.right.max(0.0);
        let offset_y = if self.state.nav_bar_top {
            -(24.0 + safe_bottom)
        } else {
            -(nav_height + safe_bottom + 24.0)
        };
        let variant = if p.light {
            ButtonVariant::Success
        } else {
            ButtonVariant::Primary
        };
        egui::Area::new(Id::unique("add_alarm_fab"))
            .anchor(Align2::RIGHT_BOTTOM, [-(24.0 + safe_right), offset_y])
            .order(Order::Foreground)
            .show(&ctx, |ui| {
                if widgets::circle_icon_button(ui, p, Icon::Plus, variant, 52.0).clicked() {
                    let draft =
                        Alarm::new_draft(self.state.current_device.as_deref(), Local::now());
                    self.alarm_editor = AlarmEditorUi::for_alarm(None, draft);
                    self.alarm_pop = false;
                }
            });

        self.show_alarm_editor_modal(&ctx, p);
        self.show_time_picker_modal(&ctx, p);
        self.show_delete_alarm_modal(&ctx, p);
    }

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
                            if let Some(id) = editing_id {
                                alarm.id = id;
                                let attempted = alarm.clone();
                                self.runtime.spawn(async move {
                                    let result = api.update_alarm(&alarm).await;
                                    events.send(AppEvent::AlarmUpdated {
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
                        self.runtime.spawn(async move {
                            let result = api.delete_alarm(&id).await;
                            events.send(AppEvent::AlarmDeleted { id, result });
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

enum AlarmAction {
    ToggleExpanded(String),
    Edit(Alarm),
    Delete(String),
    ToggleActive(Alarm, bool),
}
