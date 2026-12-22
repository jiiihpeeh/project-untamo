use chrono::{Datelike, Local};
use eframe::egui::{self, Align2, Color32, Context, Pos2, RichText, Sense, Shape, Stroke, Ui};

use crate::app::UntamoApp;
use crate::ui::icons::Icon;
use crate::ui::theme::{self, Palette};
use crate::ui::widgets::{self, ButtonSize, ButtonVariant};

pub(crate) fn parse_iso_date(value: &str) -> Option<[u16; 3]> {
    let value = value.trim();
    let mut parts = value.split('-');
    let year = parts.next()?;
    let month = parts.next()?;
    let day = parts.next()?;
    if parts.next().is_some()
        || year.len() != 4
        || month.len() != 2
        || day.len() != 2
        || !year.bytes().all(|b| b.is_ascii_digit())
        || !month.bytes().all(|b| b.is_ascii_digit())
        || !day.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let year: u16 = year.parse().ok()?;
    let month: u16 = month.parse().ok()?;
    let day: u16 = day.parse().ok()?;
    if year == 0 || !(1..=12).contains(&month) || day == 0 || day > days_in_month(year, month) {
        return None;
    }
    Some([year, month, day])
}

pub(crate) fn today_iso_date() -> [u16; 3] {
    let now = Local::now();
    [now.year() as u16, now.month() as u16, now.day() as u16]
}

fn days_in_month(year: u16, month: u16) -> u16 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

fn is_leap_year(year: u16) -> bool {
    (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400)
}

// Geometry and colours mirror `react-circular-slider-svg` as used by the
// reference `ClockWindow`: 125px SVG, 4px track, 20px reserved shadow band,
// 8px white handle, value 0 at the bottom increasing clockwise.
const SLIDER_SIZE: f32 = 125.0;
const SLIDER_TRACK_WIDTH: f32 = 4.0;
const SLIDER_SHADOW_WIDTH: f32 = 20.0;
const SLIDER_TRACK_INNER_RADIUS: f32 = SLIDER_SIZE / 2.0 - SLIDER_TRACK_WIDTH - SLIDER_SHADOW_WIDTH;
const SLIDER_TRACK_RADIUS: f32 = SLIDER_TRACK_INNER_RADIUS + SLIDER_TRACK_WIDTH / 2.0;
const SLIDER_HANDLE_RADIUS: f32 = 8.0;

const HOURS_ARC_COLOR: Color32 = Color32::from_rgb(0x66, 0x99, 0x00);
const HOURS_BG_COLOR: Color32 = Color32::from_rgb(0xaa, 0xaa, 0xaa);
const MINUTES_ARC_COLOR: Color32 = Color32::from_rgb(0x00, 0x00, 0xff);
const MINUTES_BG_COLOR: Color32 = Color32::from_rgb(0x80, 0x80, 0x80);

/// Clockwise angle from the bottom (6 o'clock) in `[0, TAU)`.
fn slider_angle_at(center: Pos2, pos: Pos2) -> f32 {
    let dx = pos.x - center.x;
    let dy = pos.y - center.y;
    let mut angle = (-dx).atan2(dy);
    if angle < 0.0 {
        angle += std::f32::consts::TAU;
    }
    angle
}

fn slider_point(center: Pos2, radius: f32, angle: f32) -> Pos2 {
    center + egui::vec2(-angle.sin() * radius, angle.cos() * radius)
}

fn paint_slider_arc(painter: &egui::Painter, center: Pos2, start: f32, end: f32, color: Color32) {
    if end <= start {
        return;
    }
    let span = end - start;
    let steps = (((span / std::f32::consts::TAU) * 128.0).ceil() as usize).max(2);
    let mut points = Vec::with_capacity(steps + 1);
    for index in 0..=steps {
        let angle = start + span * (index as f32 / steps as f32);
        points.push(slider_point(center, SLIDER_TRACK_RADIUS, angle));
    }
    painter.add(Shape::line(points, Stroke::new(SLIDER_TRACK_WIDTH, color)));
    let cap = SLIDER_TRACK_WIDTH / 2.0;
    painter.circle_filled(slider_point(center, SLIDER_TRACK_RADIUS, start), cap, color);
    painter.circle_filled(slider_point(center, SLIDER_TRACK_RADIUS, end), cap, color);
}

fn paint_slider_background(painter: &egui::Painter, center: Pos2, color: Color32) {
    let steps = 128;
    let points = (0..steps)
        .map(|index| {
            let angle = std::f32::consts::TAU * index as f32 / steps as f32;
            slider_point(center, SLIDER_TRACK_RADIUS, angle)
        })
        .collect();
    painter.add(Shape::closed_line(
        points,
        Stroke::new(SLIDER_TRACK_WIDTH, color),
    ));
}

fn paint_slider_handle(painter: &egui::Painter, center: Pos2) {
    // Approximate the SVG handle's 25%-black Gaussian drop shadow
    // (`feGaussianBlur stdDeviation=5`) with stacked translucent discs.
    let mut previous_alpha = 0.0f32;
    for step in 0..=22 {
        let radius = 19.0 - step as f32 * 0.5;
        let distance = (radius - SLIDER_HANDLE_RADIUS).max(0.0);
        let target_alpha = 0.125 * (-(distance * (0.18 + 0.01 * distance))).exp();
        let alpha = ((target_alpha - previous_alpha) / (1.0 - previous_alpha)).max(0.0);
        if alpha > 0.001 {
            painter.circle_filled(
                center,
                radius,
                Color32::from_rgba_unmultiplied(0, 0, 0, (alpha * 255.0).round() as u8),
            );
        }
        previous_alpha = target_alpha;
    }
    painter.circle_filled(center, SLIDER_HANDLE_RADIUS, Color32::WHITE);
}

fn circular_slider(
    ui: &mut Ui,
    value: &mut f32,
    max: f32,
    arc_color: Color32,
    background_color: Color32,
    label: &str,
) {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(SLIDER_SIZE, SLIDER_SIZE),
        Sense::click_and_drag(),
    );
    response.widget_info(|| egui::WidgetInfo::slider(true, f64::from(*value), label));
    let center = rect.center();
    if let Some(pos) = response.interact_pointer_pos() {
        let t = slider_angle_at(center, pos) / std::f32::consts::TAU;
        *value = t * max;
    }
    if response.hovered() || response.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        paint_slider_background(painter, center, background_color);
        let t = (*value / max).clamp(0.0, 1.0);
        let angle = t * std::f32::consts::TAU;
        if angle > 0.0001 {
            paint_slider_arc(painter, center, 0.0, angle, arc_color);
        }
        let handle = slider_point(center, SLIDER_TRACK_RADIUS, angle);
        paint_slider_handle(painter, handle);
    }
}

fn spin_button_height(ui: &Ui, label: &str) -> f32 {
    let number_height = ui
        .painter()
        .layout_no_wrap(label.to_owned(), theme::bold_font(32.0), Color32::WHITE)
        .size()
        .y;
    // Two buttons plus the 4px gap should equal the big number's line height.
    ((number_height - 4.0) / 2.0).max(16.0)
}

fn hour_label_text(value: f32, clock24: bool) -> String {
    let display_hours = value.floor().clamp(0.0, 23.0) as i64;
    if clock24 {
        format!("{display_hours:02}")
    } else {
        format!("{:02}", untamo_core::domain::h24_to_h12(display_hours))
    }
}

fn minute_label_text(value: f32) -> String {
    format!("{:02}", value.floor().clamp(0.0, 59.0) as i64)
}

const SPIN_BUTTON_ICON_SIZE: f32 = 16.0;

fn spin_button_width() -> f32 {
    SPIN_BUTTON_ICON_SIZE + ButtonSize::Sm.pad_x() * 2.0 + 2.0
}

fn number_group_width(ui: &Ui, label: &str) -> f32 {
    let label_width = ui
        .painter()
        .layout_no_wrap(label.to_owned(), theme::bold_font(32.0), Color32::WHITE)
        .size()
        .x;
    label_width + 2.0 + spin_button_width()
}

fn number_control(ui: &mut Ui, p: &Palette, value: &mut f32, clock24: bool) {
    let display_hours = (*value).floor().clamp(0.0, 23.0) as i64;
    let label = hour_label_text(*value, clock24);
    let button_height = spin_button_height(ui, &label);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.label(
            RichText::new(label)
                .font(theme::bold_font(32.0))
                .color(p.base_content),
        );
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            if widgets::icon_button_natural_sized(
                ui,
                p,
                Icon::ChevronUp,
                ButtonVariant::Default,
                ButtonSize::Sm,
                SPIN_BUTTON_ICON_SIZE,
                button_height,
            )
            .clicked()
            {
                *value = ((display_hours + 1).rem_euclid(24)) as f32;
            }
            if widgets::icon_button_natural_sized(
                ui,
                p,
                Icon::ChevronDown,
                ButtonVariant::Default,
                ButtonSize::Sm,
                SPIN_BUTTON_ICON_SIZE,
                button_height,
            )
            .clicked()
            {
                *value = ((display_hours + 23).rem_euclid(24)) as f32;
            }
        });
    });
}

fn minute_control(ui: &mut Ui, p: &Palette, value: &mut f32, suffix: Option<&str>) {
    let display_minutes = (*value).floor().clamp(0.0, 59.0) as i64;
    let label = minute_label_text(*value);
    let button_height = spin_button_height(ui, &label);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.label(
            RichText::new(label)
                .font(theme::bold_font(32.0))
                .color(p.base_content),
        );
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            if widgets::icon_button_natural_sized(
                ui,
                p,
                Icon::ChevronUp,
                ButtonVariant::Default,
                ButtonSize::Sm,
                SPIN_BUTTON_ICON_SIZE,
                button_height,
            )
            .clicked()
            {
                *value = ((display_minutes + 1).rem_euclid(60)) as f32;
            }
            if widgets::icon_button_natural_sized(
                ui,
                p,
                Icon::ChevronDown,
                ButtonVariant::Default,
                ButtonSize::Sm,
                SPIN_BUTTON_ICON_SIZE,
                button_height,
            )
            .clicked()
            {
                *value = ((display_minutes + 59).rem_euclid(60)) as f32;
            }
        });
        if let Some(suffix) = suffix {
            ui.label(
                RichText::new(suffix)
                    .font(theme::bold_font(15.0))
                    .color(p.base_content),
            );
        }
    });
}

const HOUR_RULER_STEP: f32 = 26.0;
const HOUR_RULER_WIDTH: f32 = 236.0;
const HOUR_RULER_HEIGHT: f32 = 68.0;

fn apply_picker_digit(
    digits: &mut String,
    focus: u8,
    ch: char,
    hours: &mut f32,
    minutes: &mut f32,
    seconds: &mut f32,
) {
    if !ch.is_ascii_digit() {
        return;
    }
    let candidate = format!("{digits}{ch}");
    let limit = if focus == 0 { u64::MAX } else { 59 };
    let (next_digits, value) = match candidate.parse::<u64>() {
        Ok(value) if value <= limit && candidate.len() <= 6 => (candidate, value),
        _ => (ch.to_string(), ch.to_digit(10).unwrap_or(0) as u64),
    };
    *digits = next_digits;
    match focus {
        0 => *hours = value as f32,
        1 => *minutes = value as f32,
        2 => *seconds = value as f32,
        _ => {}
    }
}

fn apply_picker_backspace(
    digits: &mut String,
    focus: u8,
    hours: &mut f32,
    minutes: &mut f32,
    seconds: &mut f32,
) {
    digits.pop();
    let value = digits.parse::<u64>().unwrap_or(0);
    match focus {
        0 => *hours = value as f32,
        1 => *minutes = value as f32,
        2 => *seconds = value as f32,
        _ => {}
    }
}

fn timer_unit_control(
    ui: &mut Ui,
    p: &Palette,
    value: &mut f32,
    max: Option<u64>,
    focused: bool,
) -> (bool, f32) {
    let display = match max {
        Some(max) => (*value).floor().clamp(0.0, max as f32) as u64,
        None => (*value).round().max(0.0) as u64,
    };
    let label = format!("{display:02}");
    let button_height = spin_button_height(ui, &label);
    let mut clicked = false;
    let mut number_center_y = 0.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let number = ui.add(
            egui::Label::new(
                RichText::new(label)
                    .font(theme::bold_font(32.0))
                    .color(p.base_content),
            )
            .sense(Sense::click()),
        );
        number_center_y = number.rect.center().y;
        if focused && ui.is_rect_visible(number.rect) {
            ui.painter().rect_stroke(
                number.rect.expand(3.0),
                egui::CornerRadius::same(5),
                Stroke::new(1.5, p.primary),
                egui::StrokeKind::Inside,
            );
        }
        if number.on_hover_cursor(egui::CursorIcon::Text).clicked() {
            clicked = true;
        }
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            if widgets::icon_button_natural_sized(
                ui,
                p,
                Icon::ChevronUp,
                ButtonVariant::Default,
                ButtonSize::Sm,
                SPIN_BUTTON_ICON_SIZE,
                button_height,
            )
            .clicked()
            {
                clicked = true;
                *value = match max {
                    Some(max) => (display.saturating_add(1) % (max + 1)) as f32,
                    None => display.saturating_add(1) as f32,
                };
            }
            if widgets::icon_button_natural_sized(
                ui,
                p,
                Icon::ChevronDown,
                ButtonVariant::Default,
                ButtonSize::Sm,
                SPIN_BUTTON_ICON_SIZE,
                button_height,
            )
            .clicked()
            {
                clicked = true;
                *value = match max {
                    Some(max) => {
                        if display == 0 {
                            max as f32
                        } else {
                            (display - 1) as f32
                        }
                    }
                    None => display.saturating_sub(1) as f32,
                };
            }
        });
    });
    (clicked, number_center_y)
}

fn timer_unit_input(
    ui: &mut Ui,
    p: &Palette,
    value: &mut f32,
    max: Option<u64>,
    focused: bool,
    label: &str,
) -> bool {
    let display = match max {
        Some(max) => (*value).floor().clamp(0.0, max as f32) as u64,
        None => (*value).round().max(0.0) as u64,
    };
    let display_label = format!("{display:02}");
    let number = ui.add(
        egui::Label::new(
            RichText::new(display_label)
                .font(theme::bold_font(32.0))
                .color(p.base_content),
        )
        .sense(Sense::click()),
    );
    number.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), format!("Set {label}"))
    });
    if focused && ui.is_rect_visible(number.rect) {
        ui.painter().rect_stroke(
            number.rect.expand(3.0),
            egui::CornerRadius::same(5),
            Stroke::new(1.5, p.primary),
            egui::StrokeKind::Inside,
        );
    }
    number.on_hover_cursor(egui::CursorIcon::Text).clicked()
}

/// Infinite, non-circular horizontal hour ruler placed next to the hour input.
/// Dragging left or scrolling increases the value without wrapping or clamping.
fn hour_ruler(ui: &mut Ui, p: &Palette, value: &mut f32) {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(HOUR_RULER_WIDTH, HOUR_RULER_HEIGHT),
        Sense::click_and_drag(),
    );
    response.widget_info(|| egui::WidgetInfo::slider(true, f64::from(*value), "Hours"));
    let center_x = rect.center().x;
    if response.dragged() {
        let delta = response.drag_delta().x;
        if delta != 0.0 {
            *value = (*value - delta / HOUR_RULER_STEP).max(0.0);
        }
    }
    if response.drag_stopped() {
        *value = value.round().max(0.0);
    }
    if response.clicked()
        && let Some(pos) = response.interact_pointer_pos()
    {
        *value = (*value + (pos.x - center_x) / HOUR_RULER_STEP)
            .round()
            .max(0.0);
    }
    if response.hovered() {
        let wheel: f32 = ui.input(|input| {
            input
                .events
                .iter()
                .filter_map(|event| match event {
                    egui::Event::MouseWheel { delta, .. } => Some(delta.y + delta.x),
                    _ => None,
                })
                .sum()
        });
        if wheel != 0.0 {
            *value = (*value + wheel / HOUR_RULER_STEP).round().max(0.0);
        }
    }
    if response.hovered() || response.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        painter.rect_filled(rect, egui::CornerRadius::same(8), p.base_200);
        let band = egui::Rect::from_center_size(
            rect.center(),
            egui::vec2(34.0, (rect.height() - 20.0).max(0.0)),
        );
        painter.rect_filled(band, egui::CornerRadius::same(6), p.base_300);
        let clipped = painter.with_clip_rect(rect);
        let center_value = value.round().max(0.0) as i64;
        let base = value.floor() as i64;
        for tick in (base - 10).max(0)..=(base + 10) {
            let x = center_x + (tick as f32 - *value) * HOUR_RULER_STEP;
            if x < rect.left() - HOUR_RULER_STEP || x > rect.right() + HOUR_RULER_STEP {
                continue;
            }
            let selected = tick == center_value;
            let color = if selected { p.primary } else { p.muted_text() };
            clipped.line_segment(
                [
                    egui::pos2(x, rect.center().y + 2.0),
                    egui::pos2(x, rect.bottom() - 10.0),
                ],
                Stroke::new(if selected { 2.0 } else { 1.5 }, color),
            );
            clipped.text(
                egui::pos2(x, rect.top() + 20.0),
                Align2::CENTER_CENTER,
                format!("{tick:02}"),
                theme::semibold_font(if selected { 15.0 } else { 12.0 }),
                color,
            );
        }
        clipped.line_segment(
            [
                egui::pos2(center_x, rect.top() + 4.0),
                egui::pos2(center_x, rect.top() + 14.0),
            ],
            Stroke::new(2.0, p.primary),
        );
        clipped.line_segment(
            [
                egui::pos2(center_x, rect.bottom() - 14.0),
                egui::pos2(center_x, rect.bottom() - 4.0),
            ],
            Stroke::new(2.0, p.primary),
        );
    }
}

impl UntamoApp {
    pub(crate) fn open_timer_picker(&mut self, focus: u8) {
        self.timer_editor.picker_open = true;
        self.timer_editor.picker_hours = self.timer_editor.hours as f32;
        self.timer_editor.picker_minutes = self.timer_editor.minutes as f32;
        self.timer_editor.picker_seconds = self.timer_editor.seconds as f32;
        self.timer_editor.picker_focus = focus.min(2);
        self.timer_editor.picker_digits.clear();
        self.timer_editor.picker_digits_at = 0.0;
    }

    pub(crate) fn show_timer_picker_modal(&mut self, ctx: &Context, p: &Palette) {
        if !self.timer_editor.picker_open {
            return;
        }
        if self.route != crate::ui::state::Route::Timers {
            self.timer_editor.picker_open = false;
            return;
        }
        let mut hours = self.timer_editor.picker_hours.max(0.0);
        let mut minutes = self.timer_editor.picker_minutes;
        let mut seconds = self.timer_editor.picker_seconds;
        let mut focus = self.timer_editor.picker_focus.min(2);
        let mut digits = self.timer_editor.picker_digits.clone();
        let mut digits_at = self.timer_editor.picker_digits_at;
        let mut accepted = false;
        let outcome = widgets::modal(ctx, p, "timer-picker", "Set Timer", 400.0, 560.0, |ui| {
            let mut close = false;
            let mut text_digits = Vec::new();
            let mut key_digits = Vec::new();
            let mut backspace = false;
            let mut confirm = false;
            let mut cycle_focus = false;
            let now = ui.input(|input| {
                if input.pointer.any_click() || input.pointer.any_down() {
                    digits.clear();
                }
                for event in &input.events {
                    match event {
                        egui::Event::Text(text) => {
                            for ch in text.chars() {
                                if ch.is_ascii_digit() {
                                    text_digits.push(ch);
                                }
                            }
                        }
                        egui::Event::Key {
                            key, pressed: true, ..
                        } => match key {
                            egui::Key::Num0 => key_digits.push('0'),
                            egui::Key::Num1 => key_digits.push('1'),
                            egui::Key::Num2 => key_digits.push('2'),
                            egui::Key::Num3 => key_digits.push('3'),
                            egui::Key::Num4 => key_digits.push('4'),
                            egui::Key::Num5 => key_digits.push('5'),
                            egui::Key::Num6 => key_digits.push('6'),
                            egui::Key::Num7 => key_digits.push('7'),
                            egui::Key::Num8 => key_digits.push('8'),
                            egui::Key::Num9 => key_digits.push('9'),
                            egui::Key::Backspace => backspace = true,
                            egui::Key::Enter => confirm = true,
                            egui::Key::Tab => cycle_focus = true,
                            _ => {}
                        },
                        egui::Event::MouseWheel { .. } => digits.clear(),
                        _ => {}
                    }
                }
                input.time
            });
            if now - digits_at > 1.2 {
                digits.clear();
            }
            let typed = if text_digits.is_empty() {
                key_digits
            } else {
                text_digits
            };
            for ch in typed {
                apply_picker_digit(
                    &mut digits,
                    focus,
                    ch,
                    &mut hours,
                    &mut minutes,
                    &mut seconds,
                );
                digits_at = now;
            }
            if backspace {
                apply_picker_backspace(&mut digits, focus, &mut hours, &mut minutes, &mut seconds);
                digits_at = now;
            }
            if cycle_focus {
                focus = (focus + 1) % 3;
                digits.clear();
            }
            if confirm {
                accepted = true;
                close = true;
            }

            let group_w = number_group_width(ui, "00");
            let col_w = SLIDER_SIZE.max(group_w);
            let colon_col_w = 32.0;
            let table_width = col_w * 2.0 + colon_col_w;

            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), 0.0),
                egui::Layout::top_down(egui::Align::Center).with_main_align(egui::Align::Min),
                |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);

                    ui.label(
                        RichText::new("Hours")
                            .font(theme::regular_font(12.0))
                            .color(p.muted_text()),
                    );
                    ui.add_space(4.0);
                    let hour_label = format!("{:02}", hours.round().max(0.0) as u64);
                    let hour_label_w = ui
                        .painter()
                        .layout_no_wrap(hour_label, theme::bold_font(32.0), Color32::WHITE)
                        .size()
                        .x;
                    let hour_row_w = hour_label_w + 12.0 + HOUR_RULER_WIDTH;
                    ui.allocate_ui_with_layout(
                        egui::vec2(hour_row_w, HOUR_RULER_HEIGHT),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.set_width(hour_row_w);
                            ui.spacing_mut().item_spacing.x = 12.0;
                            if timer_unit_input(ui, p, &mut hours, None, focus == 0, "Hours") {
                                focus = 0;
                                digits.clear();
                            }
                            hour_ruler(ui, p, &mut hours);
                        },
                    );
                    ui.add_space(14.0);

                    // Minutes / seconds keep the circular Set Time sliders.
                    ui.allocate_ui_with_layout(
                        egui::vec2(table_width, SLIDER_SIZE),
                        egui::Layout::left_to_right(egui::Align::Min),
                        |ui| {
                            ui.set_width(table_width);
                            ui.set_height(SLIDER_SIZE);
                            ui.spacing_mut().item_spacing.x = 0.0;
                            ui.allocate_ui_with_layout(
                                egui::vec2(col_w, SLIDER_SIZE),
                                egui::Layout::left_to_right(egui::Align::Min),
                                |ui| {
                                    ui.set_width(col_w);
                                    ui.set_height(SLIDER_SIZE);
                                    ui.add_space(((col_w - SLIDER_SIZE) / 2.0).max(0.0));
                                    circular_slider(
                                        ui,
                                        &mut minutes,
                                        60.0,
                                        MINUTES_ARC_COLOR,
                                        MINUTES_BG_COLOR,
                                        "Minutes",
                                    );
                                },
                            );
                            ui.add_space(colon_col_w);
                            ui.allocate_ui_with_layout(
                                egui::vec2(col_w, SLIDER_SIZE),
                                egui::Layout::left_to_right(egui::Align::Min),
                                |ui| {
                                    ui.set_width(col_w);
                                    ui.set_height(SLIDER_SIZE);
                                    ui.add_space(((col_w - SLIDER_SIZE) / 2.0).max(0.0));
                                    circular_slider(
                                        ui,
                                        &mut seconds,
                                        60.0,
                                        HOURS_ARC_COLOR,
                                        MINUTES_BG_COLOR,
                                        "Seconds",
                                    );
                                },
                            );
                        },
                    );
                    ui.add_space(6.0);
                    let number_line_height = ui
                        .painter()
                        .layout_no_wrap("00".to_owned(), theme::bold_font(32.0), Color32::WHITE)
                        .size()
                        .y;
                    let mut minutes_number_center_y = 0.0;
                    ui.allocate_ui_with_layout(
                        egui::vec2(table_width, 0.0),
                        egui::Layout::left_to_right(egui::Align::Min),
                        |ui| {
                            ui.set_width(table_width);
                            ui.spacing_mut().item_spacing.x = 0.0;
                            ui.allocate_ui_with_layout(
                                egui::vec2(col_w, 0.0),
                                egui::Layout::left_to_right(egui::Align::Min),
                                |ui| {
                                    ui.set_width(col_w);
                                    ui.add_space(((col_w - group_w) / 2.0).max(0.0));
                                    let (minutes_clicked, number_center_y) = timer_unit_control(
                                        ui,
                                        p,
                                        &mut minutes,
                                        Some(59),
                                        focus == 1,
                                    );
                                    minutes_number_center_y = number_center_y;
                                    if minutes_clicked {
                                        focus = 1;
                                        digits.clear();
                                    }
                                },
                            );
                            let (colon_rect, _) = ui.allocate_exact_size(
                                egui::vec2(colon_col_w, number_line_height),
                                Sense::hover(),
                            );
                            ui.painter().text(
                                egui::pos2(colon_rect.center().x, minutes_number_center_y),
                                Align2::CENTER_CENTER,
                                ":",
                                theme::bold_font(30.0),
                                p.base_content,
                            );
                            ui.allocate_ui_with_layout(
                                egui::vec2(col_w, 0.0),
                                egui::Layout::left_to_right(egui::Align::Min),
                                |ui| {
                                    ui.set_width(col_w);
                                    ui.add_space(((col_w - group_w) / 2.0).max(0.0));
                                    let (seconds_clicked, _) = timer_unit_control(
                                        ui,
                                        p,
                                        &mut seconds,
                                        Some(59),
                                        focus == 2,
                                    );
                                    if seconds_clicked {
                                        focus = 2;
                                        digits.clear();
                                    }
                                },
                            );
                        },
                    );
                },
            );
            ui.add_space(8.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new("Type digits or numpad · Tab switches field · Enter confirms")
                        .font(theme::regular_font(11.0))
                        .color(p.muted_text()),
                );
            });
            ui.add_space(6.0);
            widgets::modal_actions(ui, |ui| {
                if widgets::button(ui, p, "OK", ButtonVariant::Primary, ButtonSize::Md).clicked() {
                    accepted = true;
                    close = true;
                }
                if widgets::button(ui, p, "Cancel", ButtonVariant::Ghost, ButtonSize::Md).clicked()
                {
                    close = true;
                }
            });
            close
        });
        let closed = outcome.close || outcome.inner;
        if closed {
            if accepted {
                self.timer_editor.hours = hours.round().max(0.0) as u64;
                self.timer_editor.minutes = (minutes.floor() as i64).clamp(0, 59) as u64;
                self.timer_editor.seconds = (seconds.floor() as i64).clamp(0, 59) as u64;
            }
            self.timer_editor.picker_open = false;
            self.timer_editor.picker_digits.clear();
            self.timer_editor.picker_digits_at = 0.0;
        } else {
            self.timer_editor.picker_hours = hours;
            self.timer_editor.picker_minutes = minutes;
            self.timer_editor.picker_seconds = seconds;
            self.timer_editor.picker_focus = focus;
            self.timer_editor.picker_digits = digits;
            self.timer_editor.picker_digits_at = digits_at;
        }
    }

    pub(crate) fn open_time_picker(&mut self) {
        let time = self.alarm_editor.alarm.time;
        self.alarm_editor.picker_hours = time[0] as f32;
        self.alarm_editor.picker_minutes = time[1] as f32;
        self.alarm_editor.timepicker_open = true;
    }

    pub(crate) fn show_time_picker_modal(&mut self, ctx: &Context, p: &Palette) {
        if !self.alarm_editor.open || !self.alarm_editor.timepicker_open {
            return;
        }
        let clock24 = self.state.clock24;
        let mut hours = self.alarm_editor.picker_hours;
        let mut minutes = self.alarm_editor.picker_minutes;
        let mut accepted = false;
        let outcome = widgets::modal(ctx, p, "clock-window", "Set Time", 400.0, 380.0, |ui| {
            let mut close = false;
            // Two equal slider columns with a narrow colon column between;
            // each number/spinbox group is centered under its own circle.
            let hour_text = hour_label_text(hours, clock24);
            let minute_text = minute_label_text(minutes);
            let hour_group_w = number_group_width(ui, &hour_text);
            let minute_group_w = number_group_width(ui, &minute_text);
            let suffix_text = if clock24 {
                None
            } else if hours.floor() >= 12.0 {
                Some("  PM")
            } else {
                Some("  AM")
            };
            let suffix_width = suffix_text.map_or(0.0, |suffix| {
                2.0 + ui
                    .painter()
                    .layout_no_wrap(suffix.to_owned(), theme::bold_font(15.0), Color32::WHITE)
                    .size()
                    .x
            });
            let hour_col_w = SLIDER_SIZE.max(hour_group_w);
            let minute_total_w = minute_group_w + suffix_width;
            let minute_col_w = SLIDER_SIZE.max(minute_total_w);
            let colon_col_w = 32.0;
            let table_width = hour_col_w + colon_col_w + minute_col_w;

            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), 0.0),
                egui::Layout::top_down(egui::Align::Center).with_main_align(egui::Align::Min),
                |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);

                    // Row 1: hour / minute circular sliders.
                    ui.allocate_ui_with_layout(
                        egui::vec2(table_width, SLIDER_SIZE),
                        egui::Layout::left_to_right(egui::Align::Min),
                        |ui| {
                            ui.set_width(table_width);
                            ui.set_height(SLIDER_SIZE);
                            ui.spacing_mut().item_spacing.x = 0.0;
                            ui.allocate_ui_with_layout(
                                egui::vec2(hour_col_w, SLIDER_SIZE),
                                egui::Layout::left_to_right(egui::Align::Min),
                                |ui| {
                                    ui.set_width(hour_col_w);
                                    ui.set_height(SLIDER_SIZE);
                                    ui.add_space(((hour_col_w - SLIDER_SIZE) / 2.0).max(0.0));
                                    circular_slider(
                                        ui,
                                        &mut hours,
                                        24.0,
                                        HOURS_ARC_COLOR,
                                        HOURS_BG_COLOR,
                                        "Hours",
                                    );
                                },
                            );
                            ui.add_space(colon_col_w);
                            ui.allocate_ui_with_layout(
                                egui::vec2(minute_col_w, SLIDER_SIZE),
                                egui::Layout::left_to_right(egui::Align::Min),
                                |ui| {
                                    ui.set_width(minute_col_w);
                                    ui.set_height(SLIDER_SIZE);
                                    ui.add_space(((minute_col_w - SLIDER_SIZE) / 2.0).max(0.0));
                                    circular_slider(
                                        ui,
                                        &mut minutes,
                                        60.0,
                                        MINUTES_ARC_COLOR,
                                        MINUTES_BG_COLOR,
                                        "Minutes",
                                    );
                                },
                            );
                        },
                    );
                    ui.add_space(6.0);

                    // Row 2: number/spinbox groups centered under their circles.
                    ui.allocate_ui_with_layout(
                        egui::vec2(table_width, 0.0),
                        egui::Layout::left_to_right(egui::Align::Min),
                        |ui| {
                            ui.set_width(table_width);
                            ui.spacing_mut().item_spacing.x = 0.0;
                            ui.allocate_ui_with_layout(
                                egui::vec2(hour_col_w, 0.0),
                                egui::Layout::left_to_right(egui::Align::Min),
                                |ui| {
                                    ui.set_width(hour_col_w);
                                    ui.add_space(((hour_col_w - hour_group_w) / 2.0).max(0.0));
                                    number_control(ui, p, &mut hours, clock24);
                                },
                            );
                            ui.allocate_ui_with_layout(
                                egui::vec2(colon_col_w, 0.0),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.set_width(colon_col_w);
                                    let colon_w = ui
                                        .painter()
                                        .layout_no_wrap(
                                            ":".to_owned(),
                                            theme::bold_font(30.0),
                                            Color32::WHITE,
                                        )
                                        .size()
                                        .x;
                                    ui.add_space(((colon_col_w - colon_w) / 2.0).max(0.0));
                                    ui.label(
                                        RichText::new(":")
                                            .font(theme::bold_font(30.0))
                                            .color(p.base_content),
                                    );
                                },
                            );
                            ui.allocate_ui_with_layout(
                                egui::vec2(minute_col_w, 0.0),
                                egui::Layout::left_to_right(egui::Align::Min),
                                |ui| {
                                    ui.set_width(minute_col_w);
                                    ui.add_space(((minute_col_w - minute_total_w) / 2.0).max(0.0));
                                    minute_control(ui, p, &mut minutes, suffix_text);
                                },
                            );
                        },
                    );
                },
            );
            ui.add_space(14.0);
            widgets::modal_actions(ui, |ui| {
                if widgets::button(ui, p, "OK", ButtonVariant::Primary, ButtonSize::Md).clicked() {
                    accepted = true;
                    close = true;
                }
                if widgets::button(ui, p, "Cancel", ButtonVariant::Ghost, ButtonSize::Md).clicked()
                {
                    close = true;
                }
            });
            close
        });
        let closed = outcome.close || outcome.inner;
        if closed {
            if accepted {
                let hour = (hours.floor() as i64).clamp(0, 23) as u8;
                let minute = (minutes.floor() as i64).clamp(0, 59) as u8;
                self.alarm_editor.alarm.time = [hour, minute];
            }
            self.alarm_editor.timepicker_open = false;
        } else {
            // Keep slider/arrow changes between frames; `hours`/`minutes` are
            // only frame-local copies of the picker state.
            self.alarm_editor.picker_hours = hours;
            self.alarm_editor.picker_minutes = minutes;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timer_picker_digits_enter_and_clamp() {
        let mut digits = String::new();
        let (mut hours, mut minutes, mut seconds) = (0.0, 0.0, 0.0);
        for ch in "123".chars() {
            apply_picker_digit(&mut digits, 0, ch, &mut hours, &mut minutes, &mut seconds);
        }
        assert_eq!(hours, 123.0);
        assert_eq!(digits, "123");

        digits.clear();
        for ch in "45".chars() {
            apply_picker_digit(&mut digits, 1, ch, &mut hours, &mut minutes, &mut seconds);
        }
        assert_eq!(minutes, 45.0);
        apply_picker_digit(&mut digits, 1, '7', &mut hours, &mut minutes, &mut seconds);
        assert_eq!(minutes, 7.0);

        apply_picker_backspace(&mut digits, 1, &mut hours, &mut minutes, &mut seconds);
        assert_eq!(minutes, 0.0);
    }

    #[test]
    fn slider_angle_is_zero_at_bottom_and_increases_clockwise() {
        let center = Pos2::new(62.5, 62.5);
        let bottom = slider_point(center, 40.5, 0.0);
        let left = slider_point(center, 40.5, std::f32::consts::FRAC_PI_2);
        let top = slider_point(center, 40.5, std::f32::consts::PI);
        let right = slider_point(center, 40.5, std::f32::consts::TAU * 0.75);
        assert!((bottom.x - 62.5).abs() < 1e-4);
        assert!((bottom.y - 103.0).abs() < 1e-4);
        assert!((left.x - 22.0).abs() < 1e-4);
        assert!((left.y - 62.5).abs() < 1e-4);
        assert!((top.y - 22.0).abs() < 1e-4);
        assert!((right.x - 103.0).abs() < 1e-4);
        assert!(slider_angle_at(center, bottom) < 1e-5);
        assert!((slider_angle_at(center, left) - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
        assert!((slider_angle_at(center, top) - std::f32::consts::PI).abs() < 1e-5);
        assert!((slider_angle_at(center, right) - std::f32::consts::TAU * 0.75).abs() < 1e-5);
    }

    #[test]
    fn slider_track_geometry_matches_reference_125px_svg() {
        assert!((SLIDER_TRACK_INNER_RADIUS - 38.5).abs() < 1e-4);
        assert!((SLIDER_TRACK_RADIUS - 40.5).abs() < 1e-4);
        assert!((SLIDER_TRACK_RADIUS + SLIDER_TRACK_WIDTH / 2.0 - 42.5).abs() < 1e-4);
    }

    #[test]
    fn parses_strict_iso_dates_and_leap_years() {
        assert_eq!(parse_iso_date("2026-12-19"), Some([2026, 12, 19]));
        assert_eq!(parse_iso_date("2024-02-29"), Some([2024, 2, 29]));
        assert_eq!(parse_iso_date("2026-02-29"), None);
        assert_eq!(parse_iso_date("2026-13-01"), None);
        assert_eq!(parse_iso_date("2026-1-01"), None);
        assert_eq!(parse_iso_date("0000-01-01"), None);
        assert_eq!(parse_iso_date("not-a-date"), None);
    }
}
