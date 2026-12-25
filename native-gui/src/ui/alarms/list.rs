use chrono::Local;
use eframe::egui::{self, Align2, Color32, Id, Layout, Order, RichText, Ui};
use untamo_core::domain::{
    capitalize, format_remaining_clock, stringify_date_arr, stringify_time, time_for_next_alarm,
    time_to_next_alarm, weekday_display,
};
use untamo_core::models::{Alarm, AlarmCases, Device, SessionStatus};

use crate::app::{AppEvent, UntamoApp};
use crate::ui::icons::Icon;
use crate::ui::state::{AlarmEditorUi, DeleteAlarmUi, Route};
use crate::ui::theme::{self, Palette, hex_color};
use crate::ui::widgets::{self, ButtonSize, ButtonVariant};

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
                                let generation = self.auth_generation;
                                let attempted = alarm.clone();
                                self.runtime.spawn(async move {
                                    let result = api.update_alarm(&alarm).await;
                                    events.send(AppEvent::AlarmUpdated {
                                        generation,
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
}

enum AlarmAction {
    ToggleExpanded(String),
    Edit(Alarm),
    Delete(String),
    ToggleActive(Alarm, bool),
}
