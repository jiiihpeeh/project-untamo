use egui::{
    Color32, CornerRadius, CursorIcon, Frame, Id, Margin, Response, RichText, ScrollArea, Sense,
    Stroke, StrokeKind, TextEdit, Ui, Vec2, WidgetText, pos2, vec2,
};

use super::icons::{self, Icon};
use super::theme::{Palette, bold_font, regular_font, semibold_font};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonVariant {
    Default,
    Primary,
    Neutral,
    Ghost,
    Outline,
    Error,
    Success,
    Warning,
    Info,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonSize {
    Xs,
    Sm,
    Md,
    Lg,
}

impl ButtonSize {
    pub fn height(self) -> f32 {
        match self {
            ButtonSize::Xs => 24.0,
            ButtonSize::Sm => 32.0,
            ButtonSize::Md => 40.0,
            ButtonSize::Lg => 48.0,
        }
    }

    pub fn font_size(self) -> f32 {
        match self {
            ButtonSize::Xs => 11.0,
            ButtonSize::Sm => 12.0,
            ButtonSize::Md => 14.0,
            ButtonSize::Lg => 18.0,
        }
    }

    pub fn pad_x(self) -> f32 {
        match self {
            ButtonSize::Xs => 8.0,
            ButtonSize::Sm => 12.0,
            ButtonSize::Md => 16.0,
            ButtonSize::Lg => 20.0,
        }
    }
}

fn with_alpha(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

fn button_colors(p: &Palette, variant: ButtonVariant) -> (Color32, Color32, Option<Color32>) {
    match variant {
        ButtonVariant::Default => (p.base_200, p.base_content, None),
        ButtonVariant::Primary => (p.primary, p.primary_content, None),
        ButtonVariant::Neutral => (p.neutral, p.neutral_content, None),
        ButtonVariant::Ghost => (Color32::TRANSPARENT, p.base_content, None),
        ButtonVariant::Outline => (Color32::TRANSPARENT, p.base_content, Some(p.border())),
        ButtonVariant::Error => (p.error, p.error_content, None),
        ButtonVariant::Success => (p.success, p.success_content, None),
        ButtonVariant::Warning => (p.warning, p.warning_content, None),
        ButtonVariant::Info => (p.info, p.info_content, None),
    }
}

fn shade(color: Color32, factor: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        (color.r() as f32 * factor).clamp(0.0, 255.0) as u8,
        (color.g() as f32 * factor).clamp(0.0, 255.0) as u8,
        (color.b() as f32 * factor).clamp(0.0, 255.0) as u8,
        color.a(),
    )
}

pub fn button(
    ui: &mut Ui,
    p: &Palette,
    label: impl Into<WidgetText>,
    variant: ButtonVariant,
    size: ButtonSize,
) -> Response {
    button_sized(ui, p, label, variant, size, None)
}

/// Toolbar navigation link matching the frontend's DaisyUI button metrics:
/// 12px bold label, 34px tall, 4px radius, and optional trailing 13px icons.
pub fn nav_link(
    ui: &mut Ui,
    _p: &Palette,
    label: &str,
    color: Color32,
    trailing: &[(Icon, f32)],
) -> Response {
    let enabled = ui.is_enabled();
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), bold_font(12.0), color);
    let text_size = galley.size();
    let icon_size = 13.0;
    let trailing_width: f32 = trailing.iter().map(|(_, gap)| gap + icon_size).sum();
    let pad_x = 13.0; // 12px DaisyUI button padding + 1px transparent border
    let width = text_size.x + trailing_width + pad_x * 2.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, 34.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    if ui.is_rect_visible(rect) {
        let ctx = ui.ctx().clone();
        let painter = ui.painter();
        let text_left = rect.left() + pad_x;
        painter.galley(
            pos2(text_left, rect.center().y - text_size.y / 2.0),
            galley,
            color,
        );
        // Frontend nav links are anchors without preflight, so they render
        // with the browser's default underline.
        painter.rect_filled(
            egui::Rect::from_min_size(
                pos2(text_left, rect.center().y + 5.0),
                vec2(text_size.x, 1.0),
            ),
            0.0,
            color,
        );
        let mut x = text_left + text_size.x;
        for (icon, gap) in trailing {
            x += *gap;
            let icon_rect = egui::Rect::from_min_size(
                pos2(x, rect.center().y - icon_size / 2.0),
                Vec2::splat(icon_size),
            );
            icons::paint(painter, &ctx, icon_rect, *icon, color);
            x += icon_size;
        }
    }
    if enabled && response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response
}

pub fn button_full(
    ui: &mut Ui,
    p: &Palette,
    label: impl Into<WidgetText>,
    variant: ButtonVariant,
    size: ButtonSize,
    width: f32,
) -> Response {
    button_sized(ui, p, label, variant, size, Some(width))
}

pub fn button_sized(
    ui: &mut Ui,
    p: &Palette,
    label: impl Into<WidgetText>,
    variant: ButtonVariant,
    size: ButtonSize,
    width: Option<f32>,
) -> Response {
    let enabled = ui.is_enabled();
    let label: WidgetText = label.into();
    let font = semibold_font(size.font_size());
    let galley = label.into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, font);
    // DaisyUI buttons are border-box with a 1px transparent border, so the
    // outer width includes 2px on top of horizontal padding.
    let natural_width = galley.size().x + size.pad_x() * 2.0 + 2.0;
    let available = ui.available_width();
    let width = width
        .unwrap_or(natural_width)
        .max(size.height())
        .min(available.max(size.height()));
    let (rect, response) = ui.allocate_exact_size(vec2(width, size.height()), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, galley.text()));
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    let (base_bg, base_fg, border) = if enabled {
        button_colors(p, variant)
    } else {
        (p.disabled_bg, p.disabled_fg, Some(p.disabled_border))
    };
    let bg = if pressed {
        if matches!(variant, ButtonVariant::Ghost | ButtonVariant::Outline) {
            p.base_300
        } else {
            shade(base_bg, 0.84)
        }
    } else if hovered {
        match variant {
            ButtonVariant::Ghost | ButtonVariant::Outline => p.base_200,
            _ => shade(base_bg, 0.93),
        }
    } else {
        base_bg
    };
    let fg = if enabled { base_fg } else { p.disabled_fg };
    if ui.is_rect_visible(rect) {
        if bg.a() > 0 {
            ui.painter().rect_filled(rect, CornerRadius::same(4), bg);
        }
        if let Some(border) = border {
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(4),
                Stroke::new(1.0, border),
                StrokeKind::Inside,
            );
        }
        ui.painter().galley_with_override_text_color(
            rect.center() - galley.size() / 2.0,
            galley,
            fg,
        );
    }
    if enabled && response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response
}

pub fn icon_button(
    ui: &mut Ui,
    p: &Palette,
    icon: Icon,
    variant: ButtonVariant,
    size: ButtonSize,
) -> Response {
    let side = size.height();
    let enabled = ui.is_enabled();
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, icon.name()));
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    let (base_bg, base_fg, border) = if enabled {
        button_colors(p, variant)
    } else {
        (p.disabled_bg, p.disabled_fg, Some(p.disabled_border))
    };
    let bg = if pressed {
        if matches!(variant, ButtonVariant::Ghost | ButtonVariant::Outline) {
            p.base_300
        } else {
            shade(base_bg, 0.84)
        }
    } else if hovered {
        match variant {
            ButtonVariant::Ghost | ButtonVariant::Outline => p.base_200,
            _ => shade(base_bg, 0.93),
        }
    } else {
        base_bg
    };
    let fg = if enabled { base_fg } else { p.disabled_fg };
    if ui.is_rect_visible(rect) {
        if bg.a() > 0 {
            ui.painter().rect_filled(rect, CornerRadius::same(4), bg);
        }
        if let Some(border) = border {
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(4),
                Stroke::new(1.0, border),
                StrokeKind::Inside,
            );
        }
        let icon_size = (side * 0.56).round();
        let icon_rect = egui::Rect::from_center_size(rect.center(), Vec2::splat(icon_size));
        icons::paint(ui.painter(), ui.ctx(), icon_rect, icon, fg);
    }
    if enabled && response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response
}

/// A DaisyUI `.btn` with only an icon: natural width from horizontal button
/// padding (`btn-pad` each side plus the 1px border-box border) and explicit
/// icon size, e.g. `btn-xs` (24px tall) with a 12px icon is 30px wide.
pub fn icon_button_natural(
    ui: &mut Ui,
    p: &Palette,
    icon: Icon,
    variant: ButtonVariant,
    size: ButtonSize,
    icon_size: f32,
) -> Response {
    icon_button_natural_sized(ui, p, icon, variant, size, icon_size, size.height())
}

/// Like [`icon_button_natural`], but with an explicit outer height so compact
/// spin-button stacks can match an adjacent text line while keeping the
/// reference horizontal padding/icon metrics.
pub fn icon_button_natural_sized(
    ui: &mut Ui,
    p: &Palette,
    icon: Icon,
    variant: ButtonVariant,
    size: ButtonSize,
    icon_size: f32,
    height: f32,
) -> Response {
    let enabled = ui.is_enabled();
    let width = icon_size + size.pad_x() * 2.0 + 2.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, icon.name()));
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    let (base_bg, base_fg, border) = if enabled {
        button_colors(p, variant)
    } else {
        (p.disabled_bg, p.disabled_fg, Some(p.disabled_border))
    };
    let bg = if pressed {
        if matches!(variant, ButtonVariant::Ghost | ButtonVariant::Outline) {
            p.base_300
        } else {
            shade(base_bg, 0.84)
        }
    } else if hovered {
        match variant {
            ButtonVariant::Ghost | ButtonVariant::Outline => p.base_200,
            _ => shade(base_bg, 0.93),
        }
    } else {
        base_bg
    };
    let fg = if enabled { base_fg } else { p.disabled_fg };
    if ui.is_rect_visible(rect) {
        if bg.a() > 0 {
            ui.painter().rect_filled(rect, CornerRadius::same(4), bg);
        }
        if let Some(border) = border {
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(4),
                Stroke::new(1.0, border),
                StrokeKind::Inside,
            );
        }
        let icon_rect = egui::Rect::from_center_size(rect.center(), Vec2::splat(icon_size));
        icons::paint(ui.painter(), ui.ctx(), icon_rect, icon, fg);
    }
    if enabled && response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response
}

pub fn circle_icon_button(
    ui: &mut Ui,
    p: &Palette,
    icon: Icon,
    variant: ButtonVariant,
    diameter: f32,
) -> Response {
    let enabled = ui.is_enabled();
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(diameter), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, icon.name()));
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    let (base_bg, base_fg, _) = if enabled {
        button_colors(p, variant)
    } else {
        (p.disabled_bg, p.disabled_fg, None)
    };
    let bg = if pressed {
        shade(base_bg, 0.84)
    } else if hovered {
        shade(base_bg, 0.93)
    } else {
        base_bg
    };
    if ui.is_rect_visible(rect) {
        if enabled {
            let hover_t = ui.ctx().animate_bool_responsive(response.id, hovered);
            let press = if pressed { 0.45 } else { 1.0 };
            let elevation = (0.85 + 0.15 * hover_t) * press;
            let radius = CornerRadius::same((diameter * 0.5).round() as u8);
            let glow_base = if p.light { 80.0 } else { 130.0 };
            let ambient_base = if p.light { 70.0 } else { 110.0 };
            let key_base = if p.light { 120.0 } else { 160.0 };

            // Colored halo makes the button lift from both light and dark
            // surfaces; the two black layers add soft ambient + key shadows.
            let glow = egui::epaint::Shadow {
                offset: [0, (3.0 * elevation).round() as i8],
                blur: (16.0 + 4.0 * hover_t).round() as u8,
                spread: 0,
                color: with_alpha(
                    base_bg,
                    (glow_base * (0.55 + 0.45 * hover_t) * (0.6 + 0.4 * press)).round() as u8,
                ),
            };
            ui.painter().add(glow.as_shape(rect, radius));

            let ambient = egui::epaint::Shadow {
                offset: [0, (3.0 * elevation).round() as i8],
                blur: (8.0 + 4.0 * hover_t).round() as u8,
                spread: 0,
                color: Color32::from_black_alpha(
                    (ambient_base * (0.55 + 0.45 * hover_t) * (0.55 + 0.45 * press)).round() as u8,
                ),
            };
            ui.painter().add(ambient.as_shape(rect, radius));

            let key = egui::epaint::Shadow {
                offset: [0, ((7.0 + 3.0 * hover_t) * elevation).round() as i8],
                blur: (16.0 + 6.0 * hover_t).round() as u8,
                spread: 0,
                color: Color32::from_black_alpha(
                    (key_base * (0.55 + 0.45 * hover_t) * (0.55 + 0.45 * press)).round() as u8,
                ),
            };
            ui.painter().add(key.as_shape(rect, radius));
        }
        ui.painter()
            .circle_filled(rect.center(), diameter / 2.0, bg);
        let icon_size = (diameter * 0.46).round();
        let icon_rect = egui::Rect::from_center_size(rect.center(), Vec2::splat(icon_size));
        icons::paint(
            ui.painter(),
            ui.ctx(),
            icon_rect,
            icon,
            if enabled { base_fg } else { p.disabled_fg },
        );
    }
    if enabled && response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response
}

pub fn toggle(ui: &mut Ui, p: &Palette, value: &mut bool, enabled: bool) -> Response {
    toggle_sized(ui, p, value, enabled, vec2(42.0, 24.0), 9.0, 3.0)
}

/// DaisyUI `toggle toggle-sm`: 20px tall, 33px wide, 15px knob.
pub fn toggle_small(ui: &mut Ui, p: &Palette, value: &mut bool, enabled: bool) -> Response {
    toggle_sized(ui, p, value, enabled, vec2(33.0, 20.0), 7.5, 2.5)
}

fn toggle_sized(
    ui: &mut Ui,
    p: &Palette,
    value: &mut bool,
    enabled: bool,
    size: Vec2,
    radius: f32,
    margin: f32,
) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(
        size,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if enabled && response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let t = ui.ctx().animate_bool_responsive(response.id, *value);
        let track = if !enabled {
            with_alpha(p.base_300, 120)
        } else if *value {
            p.primary
        } else {
            p.base_300
        };
        ui.painter()
            .rect_filled(rect, CornerRadius::same((size.y / 2.0) as u8), track);
        let x = egui::lerp(
            (rect.left() + radius + margin)..=(rect.right() - radius - margin),
            t,
        );
        ui.painter()
            .circle_filled(pos2(x, rect.center().y), radius, Color32::WHITE);
    }
    if enabled && response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response
}

pub fn checkbox(ui: &mut Ui, p: &Palette, value: &mut bool, enabled: bool) -> Response {
    let size = 20.0;
    let (rect, mut response) = ui.allocate_exact_size(
        Vec2::splat(size),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if enabled && response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let bg = if *value { p.primary } else { p.base_100 };
        let border = if *value {
            p.primary
        } else {
            p.base_content.gamma_multiply(0.35)
        };
        ui.painter().rect_filled(rect, CornerRadius::same(4), bg);
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(4),
            Stroke::new(
                1.5,
                if enabled {
                    border
                } else {
                    with_alpha(border, 100)
                },
            ),
            StrokeKind::Inside,
        );
        if *value {
            let points = vec![
                pos2(rect.left() + 4.5, rect.center().y + 0.5),
                pos2(rect.left() + 8.5, rect.center().y + 4.5),
                pos2(rect.right() - 4.0, rect.top() + 5.0),
            ];
            ui.painter().add(egui::Shape::line(
                points,
                Stroke::new(2.0, p.primary_content),
            ));
        }
    }
    if enabled && response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response
}

pub fn radio(ui: &mut Ui, p: &Palette, selected: bool, enabled: bool) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(
        Vec2::splat(20.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if enabled && response.clicked() {
        response.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let color = if selected {
            p.primary
        } else {
            p.base_content.gamma_multiply(0.4)
        };
        ui.painter().circle_stroke(
            rect.center(),
            9.0,
            Stroke::new(
                1.5,
                if enabled {
                    color
                } else {
                    with_alpha(color, 100)
                },
            ),
        );
        if selected {
            ui.painter().circle_filled(rect.center(), 4.5, p.primary);
        }
    }
    if enabled && response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response
}

pub fn radio_option(ui: &mut Ui, p: &Palette, label: &str, selected: bool, enabled: bool) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        let radio_resp = radio(ui, p, selected, enabled);
        let label_resp = ui.add(
            egui::Label::new(
                RichText::new(label)
                    .font(regular_font(15.0))
                    .color(if enabled {
                        p.base_content
                    } else {
                        p.muted_text()
                    }),
            )
            .sense(if enabled {
                Sense::click()
            } else {
                Sense::hover()
            }),
        );
        if enabled && !selected && (radio_resp.clicked() || label_resp.clicked()) {
            changed = true;
        }
        if enabled && (radio_resp.hovered() || label_resp.hovered()) {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
    });
    changed
}

pub fn slider_f32(
    ui: &mut Ui,
    p: &Palette,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    step: Option<f32>,
    enabled: bool,
) -> Response {
    let width = ui.available_width();
    let (rect, mut response) = ui.allocate_exact_size(
        vec2(width, 24.0),
        if enabled {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        },
    );
    let min = *range.start();
    let max = *range.end();
    if enabled
        && (response.dragged() || response.clicked())
        && let Some(pos) = response.interact_pointer_pos()
    {
        let track_left = rect.left() + 9.0;
        let track_right = rect.right() - 9.0;
        let t = ((pos.x - track_left) / (track_right - track_left)).clamp(0.0, 1.0);
        let mut next = min + (max - min) * t;
        if let Some(step) = step
            && step > 0.0
        {
            next = ((next - min) / step).round() * step + min;
        }
        next = next.clamp(min, max);
        if (next - *value).abs() > f32::EPSILON {
            *value = next;
            response.mark_changed();
        }
    }
    if ui.is_rect_visible(rect) {
        let track_rect = egui::Rect::from_min_max(
            pos2(rect.left() + 9.0, rect.center().y - 3.0),
            pos2(rect.right() - 9.0, rect.center().y + 3.0),
        );
        ui.painter()
            .rect_filled(track_rect, CornerRadius::same(3), p.base_300);
        let t = if max > min {
            ((*value - min) / (max - min)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let x = egui::lerp(track_rect.left()..=track_rect.right(), t);
        let filled = egui::Rect::from_min_max(track_rect.min, pos2(x, track_rect.bottom()));
        ui.painter()
            .rect_filled(filled, CornerRadius::same(3), p.primary);
        ui.painter()
            .circle_filled(pos2(x, rect.center().y), 8.0, p.base_100);
        ui.painter().circle_stroke(
            pos2(x, rect.center().y),
            8.0,
            Stroke::new(
                2.0,
                if enabled {
                    p.primary
                } else {
                    with_alpha(p.primary, 100)
                },
            ),
        );
    }
    if enabled && response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response
}

pub fn text_input(
    ui: &mut Ui,
    p: &Palette,
    value: &mut String,
    hint: &str,
    password: bool,
    width: f32,
) -> Response {
    let enabled = ui.is_enabled();
    let width = width.min(ui.available_width()).max(60.0);
    let frame = Frame::new()
        .fill(p.base_100)
        .stroke(Stroke::new(1.0, p.border()))
        .corner_radius(4)
        .inner_margin(Margin::symmetric(10, 8));

    let mut response = frame
        .show(ui, |ui| {
            ui.set_width((width - 20.0).max(20.0));
            let mut edit = TextEdit::singleline(value)
                .password(password)
                .hint_text(RichText::new(hint).color(p.muted_text()))
                .desired_width(f32::INFINITY)
                .font(regular_font(16.0))
                .frame(egui::Frame::NONE)
                .interactive(enabled);
            if !enabled {
                edit = edit.text_color(p.muted_text());
            }
            ui.add(edit)
        })
        .inner;
    super::text_edit_menu::attach_context_menu(ui, p, value, &mut response, password, false);
    crate::platform::ime_widget(ui.ctx(), response.id, &response, value, password);
    response
}

pub fn text_area(
    ui: &mut Ui,
    p: &Palette,
    value: &mut String,
    hint: &str,
    width: f32,
    rows: usize,
) -> Response {
    let enabled = ui.is_enabled();
    let width = width.min(ui.available_width()).max(60.0);
    let frame = Frame::new()
        .fill(p.base_100)
        .stroke(Stroke::new(1.0, p.border()))
        .corner_radius(4)
        .inner_margin(Margin::symmetric(10, 8));
    let mut response = frame
        .show(ui, |ui| {
            ui.set_width((width - 20.0).max(20.0));
            ui.add(
                TextEdit::multiline(value)
                    .hint_text(RichText::new(hint).color(p.muted_text()))
                    .desired_width(f32::INFINITY)
                    .desired_rows(rows)
                    .font(regular_font(15.0))
                    .frame(egui::Frame::NONE)
                    .interactive(enabled),
            )
        })
        .inner;
    super::text_edit_menu::attach_context_menu(ui, p, value, &mut response, false, true);
    crate::platform::ime_widget(ui.ctx(), response.id, &response, value, false);
    response
}

pub fn label(ui: &mut Ui, p: &Palette, text: impl Into<String>) -> Response {
    ui.label(
        RichText::new(text.into())
            .font(regular_font(16.0))
            .color(p.base_content),
    )
}

pub fn label_bold(ui: &mut Ui, p: &Palette, text: impl Into<String>) -> Response {
    ui.label(
        RichText::new(text.into())
            .font(semibold_font(16.0))
            .color(p.base_content),
    )
}

pub fn heading(ui: &mut Ui, p: &Palette, text: impl Into<String>, size: f32) -> Response {
    ui.label(
        RichText::new(text.into())
            .font(bold_font(size))
            .color(p.base_content),
    )
}

pub fn small(ui: &mut Ui, p: &Palette, text: impl Into<String>) -> Response {
    ui.label(
        RichText::new(text.into())
            .font(regular_font(12.0))
            .color(p.muted_text()),
    )
}

pub fn hint(ui: &mut Ui, p: &Palette, text: impl Into<String>) -> Response {
    ui.label(
        RichText::new(text.into())
            .font(regular_font(13.0))
            .color(p.muted_text()),
    )
}

pub fn field_label(ui: &mut Ui, p: &Palette, text: &str) {
    ui.label(
        RichText::new(text)
            .font(regular_font(14.0))
            .color(p.base_content.gamma_multiply(0.8)),
    );
}

pub fn divider(ui: &mut Ui, p: &Palette) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 9.0), Sense::hover());
    ui.painter().line_segment(
        [
            pos2(rect.left(), rect.center().y),
            pos2(rect.right(), rect.center().y),
        ],
        Stroke::new(1.0, p.border()),
    );
}

pub fn card_frame(p: &Palette) -> Frame {
    Frame::new()
        .fill(p.base_200)
        .stroke(Stroke::new(1.0, p.border()))
        .corner_radius(8)
        .inner_margin(16)
        .shadow(egui::epaint::Shadow {
            offset: [0, 2],
            blur: 6,
            spread: 0,
            color: Color32::from_black_alpha(20),
        })
}

pub fn modal_card(p: &Palette) -> Frame {
    Frame::new()
        .fill(p.base_100)
        .stroke(Stroke::new(1.0, p.border()))
        .corner_radius(8)
        .inner_margin(Margin::same(24))
        .shadow(egui::epaint::Shadow {
            offset: [0, 10],
            blur: 28,
            spread: 0,
            color: Color32::from_black_alpha(100),
        })
}

pub struct ModalOutcome<T> {
    pub inner: T,
    pub close: bool,
}

pub fn modal<T>(
    ctx: &egui::Context,
    p: &Palette,
    id: &str,
    width: f32,
    max_height: f32,
    add: impl FnOnce(&mut Ui) -> T,
) -> ModalOutcome<T> {
    let screen = ctx.viewport_rect();
    // `modal_card` adds 24pt padding on each side, and keep a 12pt outer
    // margin so modals stay usable on phone-width screens.
    let width = width.min((screen.width() - 24.0 - 48.0).max(180.0));
    let max_height = max_height.min((screen.height() - 24.0 - 48.0).max(180.0));
    let id = Id::unique(id);
    let area = egui::Modal::default_area(id).fade_in(false);
    let response = egui::Modal::new(id)
        .area(area)
        .backdrop_color(Color32::from_black_alpha(120))
        .frame(modal_card(p))
        .show(ctx, |ui| {
            ui.set_width(width);
            ScrollArea::vertical()
                .max_height(max_height)
                .min_scrolled_height(max_height)
                .auto_shrink([false, true])
                .show(ui, add)
                .inner
        });
    let close = response.should_close();
    ModalOutcome {
        inner: response.inner,
        close,
    }
}

pub fn modal_header(ui: &mut Ui, p: &Palette, title: &str, size: f32) -> bool {
    let mut close = false;
    ui.horizontal(|ui| {
        heading(ui, p, title, size);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if modal_close_button(ui, p).clicked() {
                close = true;
            }
        });
    });
    close
}

/// A DaisyUI `modal-action` row: `margin-top: 24px`, content right-aligned
/// in a single row. Uses `horizontal` so the child layout hugs its content
/// instead of stretching the modal to its maximum height.
pub fn modal_actions(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), add);
    });
}

/// DaisyUI `btn btn-sm btn-circle btn-ghost`: a transparent 32px circle with
/// a small ✕ glyph, matching the modal close buttons in the reference.
fn modal_close_button(ui: &mut Ui, p: &Palette) -> Response {
    let enabled = ui.is_enabled();
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, "close"));
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    if ui.is_rect_visible(rect) {
        if !enabled {
            ui.painter()
                .circle_filled(rect.center(), 16.0, p.disabled_bg);
        } else if pressed {
            ui.painter().circle_filled(rect.center(), 16.0, p.base_300);
        } else if hovered {
            ui.painter().circle_filled(rect.center(), 16.0, p.base_200);
        }
        let icon_rect = egui::Rect::from_center_size(rect.center(), Vec2::splat(14.0));
        icons::paint(
            ui.painter(),
            ui.ctx(),
            icon_rect,
            Icon::Close,
            if enabled {
                p.base_content
            } else {
                p.disabled_fg
            },
        );
    }
    if enabled && response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response
}

pub fn dropdown<T: PartialEq + Clone>(
    ui: &mut Ui,
    p: &Palette,
    id: &str,
    selected: &mut T,
    options: &[T],
    label: impl Fn(&T) -> String,
    width: f32,
) -> bool {
    let mut changed = false;
    let width = width.min(ui.available_width()).max(80.0);
    egui::ComboBox::from_id_salt(id)
        .selected_text(
            RichText::new(label(selected))
                .font(regular_font(15.0))
                .color(p.base_content),
        )
        .width(width)
        .show_ui(ui, |ui| {
            for option in options {
                let text = RichText::new(label(option))
                    .font(regular_font(15.0))
                    .color(p.base_content);
                if ui
                    .selectable_value(selected, option.clone(), text)
                    .changed()
                {
                    changed = true;
                }
            }
        });
    changed
}

pub fn card<T>(ui: &mut Ui, p: &Palette, width: f32, add: impl FnOnce(&mut Ui) -> T) -> T {
    ui.allocate_ui_with_layout(
        vec2(width, 0.0),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            ui.set_width(width);
            card_frame(p).show(ui, add).inner
        },
    )
    .inner
}
