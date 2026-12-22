use egui::{
    Align2, Color32, CornerRadius, CursorIcon, Frame, Id, Margin, Response, RichText, ScrollArea,
    Sense, Stroke, StrokeKind, TextEdit, Ui, Vec2, WidgetText, pos2, vec2,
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
    ErrorOutline,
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
        ButtonVariant::ErrorOutline => (Color32::TRANSPARENT, p.error, Some(p.error)),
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
    let compact = ui.ctx().content_rect().width() < 600.0;
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        bold_font(if compact { 10.5 } else { 12.0 }),
        color,
    );
    let text_size = galley.size();
    let icon_size = if compact { 11.0 } else { 13.0 };
    let trailing_width: f32 = trailing.iter().map(|(_, gap)| gap + icon_size).sum();
    let pad_x = if compact { 6.0 } else { 13.0 }; // 12px DaisyUI button padding + 1px transparent border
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

#[allow(clippy::too_many_arguments)]
pub fn button_with_icon(
    ui: &mut Ui,
    p: &Palette,
    icon: Icon,
    label: impl Into<WidgetText>,
    variant: ButtonVariant,
    size: ButtonSize,
    width: Option<f32>,
) -> Response {
    let enabled = ui.is_enabled();
    let label: WidgetText = label.into();
    let font = semibold_font(size.font_size());
    let galley = label.into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, font);
    let icon_size = (size.font_size() + 2.0).max(13.0);
    let gap = 6.0;
    let natural_width = icon_size + gap + galley.size().x + size.pad_x() * 2.0 + 2.0;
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
        if matches!(
            variant,
            ButtonVariant::Ghost | ButtonVariant::Outline | ButtonVariant::ErrorOutline
        ) {
            p.base_300
        } else {
            shade(base_bg, 0.84)
        }
    } else if hovered {
        match variant {
            ButtonVariant::Ghost | ButtonVariant::Outline | ButtonVariant::ErrorOutline => {
                p.base_200
            }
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
        let content_width = icon_size + gap + galley.size().x;
        let left = rect.center().x - content_width / 2.0;
        let icon_rect = egui::Rect::from_min_size(
            pos2(left, rect.center().y - icon_size / 2.0),
            vec2(icon_size, icon_size),
        );
        let ctx = ui.ctx().clone();
        icons::paint(ui.painter(), &ctx, icon_rect, icon, fg);
        ui.painter().galley(
            pos2(
                left + icon_size + gap,
                rect.center().y - galley.size().y / 2.0,
            ),
            galley,
            fg,
        );
    }
    if enabled && response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response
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
        if matches!(
            variant,
            ButtonVariant::Ghost | ButtonVariant::Outline | ButtonVariant::ErrorOutline
        ) {
            p.base_300
        } else {
            shade(base_bg, 0.84)
        }
    } else if hovered {
        match variant {
            ButtonVariant::Ghost | ButtonVariant::Outline | ButtonVariant::ErrorOutline => {
                p.base_200
            }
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
        if matches!(
            variant,
            ButtonVariant::Ghost | ButtonVariant::Outline | ButtonVariant::ErrorOutline
        ) {
            p.base_300
        } else {
            shade(base_bg, 0.84)
        }
    } else if hovered {
        match variant {
            ButtonVariant::Ghost | ButtonVariant::Outline | ButtonVariant::ErrorOutline => {
                p.base_200
            }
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
    icon_button_natural_impl(ui, p, icon, variant, size, icon_size, height, None)
}

/// Like [`icon_button_natural`], with an explicit foreground colour override
/// (e.g. ghost buttons with `text-error` icon colour in the reference).
pub fn icon_button_natural_with_color(
    ui: &mut Ui,
    p: &Palette,
    icon: Icon,
    variant: ButtonVariant,
    size: ButtonSize,
    icon_size: f32,
    fg_override: Color32,
) -> Response {
    icon_button_natural_impl(
        ui,
        p,
        icon,
        variant,
        size,
        icon_size,
        size.height(),
        Some(fg_override),
    )
}

#[allow(clippy::too_many_arguments)]
fn icon_button_natural_impl(
    ui: &mut Ui,
    p: &Palette,
    icon: Icon,
    variant: ButtonVariant,
    size: ButtonSize,
    icon_size: f32,
    height: f32,
    fg_override: Option<Color32>,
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
        if matches!(
            variant,
            ButtonVariant::Ghost | ButtonVariant::Outline | ButtonVariant::ErrorOutline
        ) {
            p.base_300
        } else {
            shade(base_bg, 0.84)
        }
    } else if hovered {
        match variant {
            ButtonVariant::Ghost | ButtonVariant::Outline | ButtonVariant::ErrorOutline => {
                p.base_200
            }
            _ => shade(base_bg, 0.93),
        }
    } else {
        base_bg
    };
    let fg = if enabled {
        fg_override.unwrap_or(base_fg)
    } else {
        p.disabled_fg
    };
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
        let fg = if enabled { base_fg } else { p.disabled_fg };
        if icon == Icon::Plus {
            // Reference Add Alarm FAB uses a bold white `+` glyph; draw it
            // with round caps and a small drop shadow so it reads clearly.
            let arm = (diameter * 0.163).max(4.0);
            let thickness = (diameter * 0.058).max(2.5);
            let center = rect.center()
                + if pressed {
                    Vec2::new(0.0, 0.75)
                } else {
                    Vec2::ZERO
                };
            let paint_plus = |painter: &egui::Painter, center: egui::Pos2, color: Color32| {
                let stroke = Stroke::new(thickness, color);
                let horizontal = [center - Vec2::new(arm, 0.0), center + Vec2::new(arm, 0.0)];
                let vertical = [center - Vec2::new(0.0, arm), center + Vec2::new(0.0, arm)];
                painter.line_segment(horizontal, stroke);
                painter.line_segment(vertical, stroke);
                for point in [horizontal[0], horizontal[1], vertical[0], vertical[1]] {
                    painter.circle_filled(point, thickness / 2.0, color);
                }
            };
            if enabled {
                paint_plus(
                    ui.painter(),
                    center + Vec2::new(0.0, 1.5),
                    Color32::from_black_alpha(if pressed { 32 } else { 58 }),
                );
            }
            paint_plus(
                ui.painter(),
                center,
                if enabled { Color32::WHITE } else { fg },
            );
        } else {
            let icon_size = (diameter * 0.46).round();
            let icon_rect = egui::Rect::from_center_size(rect.center(), Vec2::splat(icon_size));
            icons::paint(ui.painter(), ui.ctx(), icon_rect, icon, fg);
        }
    }
    if enabled && response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response
}

pub fn toggle(ui: &mut Ui, p: &Palette, value: &mut bool, enabled: bool, label: &str) -> Response {
    toggle_sized(ui, p, value, enabled, label, vec2(42.0, 24.0), 9.0, 3.0)
}

/// DaisyUI `toggle toggle-sm`: 20px tall, 33px wide, 15px knob.
pub fn toggle_small(
    ui: &mut Ui,
    p: &Palette,
    value: &mut bool,
    enabled: bool,
    label: &str,
) -> Response {
    toggle_sized(ui, p, value, enabled, label, vec2(33.0, 20.0), 7.5, 2.5)
}

#[allow(clippy::too_many_arguments)]
fn toggle_sized(
    ui: &mut Ui,
    p: &Palette,
    value: &mut bool,
    enabled: bool,
    label: &str,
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
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, enabled, *value, label));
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

pub fn checkbox(
    ui: &mut Ui,
    p: &Palette,
    value: &mut bool,
    enabled: bool,
    label: &str,
) -> Response {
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
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, *value, label));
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

pub fn radio(ui: &mut Ui, p: &Palette, selected: bool, enabled: bool, label: &str) -> Response {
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
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::RadioButton, enabled, selected, label)
    });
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
        let radio_resp = radio(ui, p, selected, enabled, label);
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

/// Lay out radio options in equal-width columns across the available width,
/// centering each option within its column so rows stretch cleanly on both
/// desktop and narrow phone layouts.
pub fn radio_group<T: Copy + PartialEq>(
    ui: &mut Ui,
    p: &Palette,
    options: &[(T, &str)],
    selected: T,
    enabled: bool,
) -> Option<T> {
    if options.is_empty() {
        return None;
    }
    let width = ui.available_width();
    let height = 30.0;
    let column_width = width / options.len() as f32;
    let item_spacing = ui.spacing().item_spacing.x;
    let mut changed = None;
    ui.allocate_ui_with_layout(
        vec2(width, height),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.x = 0.0;
            for (value, label) in options {
                let text_width = ui
                    .painter()
                    .layout_no_wrap((*label).to_owned(), regular_font(15.0), p.base_content)
                    .size()
                    .x;
                let item_width = 20.0 + item_spacing + text_width;
                let offset = ((column_width - item_width) / 2.0).max(0.0);
                ui.allocate_ui_with_layout(
                    vec2(column_width, height),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_width(column_width);
                        ui.spacing_mut().item_spacing.x = item_spacing;
                        ui.add_space(offset);
                        if radio_option(ui, p, label, *value == selected, enabled) {
                            changed = Some(*value);
                        }
                    },
                );
            }
        },
    );
    changed
}

/// Lay out a row of toggle buttons in equal-width columns across the
/// available width, centering each button like `radio_group`.
pub fn toggle_button_group(
    ui: &mut Ui,
    p: &Palette,
    labels: &[&str],
    active: &[bool],
) -> Option<usize> {
    if labels.is_empty() || labels.len() != active.len() {
        return None;
    }
    let width = ui.available_width();
    let size = ButtonSize::Xs;
    let height = size.height();
    let column_width = width / labels.len() as f32;
    let button_font = semibold_font(size.font_size());
    let mut clicked = None;
    ui.allocate_ui_with_layout(
        vec2(width, height),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.x = 0.0;
            for (index, label) in labels.iter().enumerate() {
                let text_width = ui
                    .painter()
                    .layout_no_wrap((*label).to_owned(), button_font.clone(), p.base_content)
                    .size()
                    .x;
                let button_width = text_width + size.pad_x() * 2.0 + 2.0;
                let offset = ((column_width - button_width) / 2.0).max(0.0);
                ui.allocate_ui_with_layout(
                    vec2(column_width, height),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_width(column_width);
                        ui.add_space(offset);
                        let variant = if active[index] {
                            ButtonVariant::Success
                        } else {
                            ButtonVariant::Default
                        };
                        if button(ui, p, *label, variant, size).clicked() {
                            clicked = Some(index);
                        }
                    },
                );
            }
        },
    );
    clicked
}

pub fn slider_f32(
    ui: &mut Ui,
    p: &Palette,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    step: Option<f32>,
    enabled: bool,
    label: &str,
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
    if enabled && response.has_focus() {
        let step_size = step.unwrap_or_else(|| ((max - min) / 100.0).max(f32::EPSILON));
        let mut next = *value;
        let mut changed = false;
        ui.input(|input| {
            if input.key_pressed(egui::Key::ArrowLeft) || input.key_pressed(egui::Key::ArrowDown) {
                next -= step_size;
                changed = true;
            } else if input.key_pressed(egui::Key::ArrowRight)
                || input.key_pressed(egui::Key::ArrowUp)
            {
                next += step_size;
                changed = true;
            } else if input.key_pressed(egui::Key::Home) {
                next = min;
                changed = true;
            } else if input.key_pressed(egui::Key::End) {
                next = max;
                changed = true;
            }
        });
        if changed {
            next = next.clamp(min, max);
            if step_size > 0.0 {
                next = ((next - min) / step_size).round() * step_size + min;
            }
            next = next.clamp(min, max);
            if (next - *value).abs() > f32::EPSILON {
                *value = next;
                response.mark_changed();
            }
        }
    }
    response.widget_info(|| egui::WidgetInfo::slider(enabled, f64::from(*value), label));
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
    label: &str,
) -> Response {
    text_input_with_rect(ui, p, value, hint, password, width, label).0
}

/// Like [`text_input`], also returning the outer styled field rectangle (useful
/// for anchoring popovers such as the emoji picker under the input box).
pub fn text_input_with_rect(
    ui: &mut Ui,
    p: &Palette,
    value: &mut String,
    hint: &str,
    password: bool,
    width: f32,
    label: &str,
) -> (Response, egui::Rect) {
    let enabled = ui.is_enabled();
    let width = width.min(ui.available_width()).max(60.0);
    let frame = Frame::new()
        .fill(p.input_bg())
        .stroke(Stroke::new(1.0, p.input_border()))
        .corner_radius(4)
        .inner_margin(Margin::symmetric(10, 8));

    let output = frame.show(ui, |ui| {
        ui.set_width((width - 20.0).max(20.0));
        let mut edit = TextEdit::singleline(value)
            .password(password)
            .hint_text(RichText::new(hint).color(p.input_placeholder()))
            .text_color(if enabled {
                p.input_text()
            } else {
                p.muted_text()
            })
            .desired_width(f32::INFINITY)
            .font(regular_font(16.0))
            .frame(egui::Frame::NONE)
            .interactive(enabled);
        if !enabled {
            edit = edit.text_color(p.muted_text());
        }
        ui.add(edit)
    });
    let field_rect = output.response.rect;
    let mut response = output.inner.accessible_name(label);
    super::text_edit_menu::attach_context_menu(ui, p, value, &mut response, password, false);
    crate::platform::ime_widget(ui.ctx(), response.id, &response, value, password);
    (response, field_rect)
}

pub fn text_area(
    ui: &mut Ui,
    p: &Palette,
    value: &mut String,
    hint: &str,
    width: f32,
    rows: usize,
    label: &str,
) -> Response {
    let enabled = ui.is_enabled();
    let width = width.min(ui.available_width()).max(60.0);
    let frame = Frame::new()
        .fill(p.input_bg())
        .stroke(Stroke::new(1.0, p.input_border()))
        .corner_radius(4)
        .inner_margin(Margin::symmetric(10, 8));
    let mut response = frame
        .show(ui, |ui| {
            ui.set_width((width - 20.0).max(20.0));
            ui.add(
                TextEdit::multiline(value)
                    .hint_text(RichText::new(hint).color(p.input_placeholder()))
                    .text_color(if enabled {
                        p.input_text()
                    } else {
                        p.muted_text()
                    })
                    .desired_width(f32::INFINITY)
                    .desired_rows(rows)
                    .font(regular_font(15.0))
                    .frame(egui::Frame::NONE)
                    .interactive(enabled),
            )
        })
        .inner
        .accessible_name(label);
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

pub(crate) fn modal_card_padded(p: &Palette, padding: i8) -> Frame {
    Frame::new()
        .fill(p.base_100)
        .stroke(Stroke::new(1.0, p.border()))
        .corner_radius(8)
        .inner_margin(Margin::same(padding))
        .shadow(egui::epaint::Shadow {
            offset: [0, 10],
            blur: 28,
            spread: 0,
            color: Color32::from_black_alpha(100),
        })
}

pub fn modal_card(p: &Palette) -> Frame {
    modal_card_padded(p, 24)
}

pub struct ModalOutcome<T> {
    pub inner: T,
    pub close: bool,
}

const MODAL_HEADER_HEIGHT: f32 = 32.0;
const MODAL_HEADER_SPACING: f32 = 10.0;

pub fn modal<T>(
    ctx: &egui::Context,
    p: &Palette,
    id: &str,
    title: &str,
    width: f32,
    max_height: f32,
    add: impl FnOnce(&mut Ui) -> T,
) -> ModalOutcome<T> {
    modal_impl(ctx, p, id, title, true, width, max_height, |_| {}, add)
}

/// A modal with slimmer outer margin/padding on narrow screens, useful for
/// camera-heavy content such as the QR scanner.
pub fn modal_roomy<T>(
    ctx: &egui::Context,
    p: &Palette,
    id: &str,
    title: &str,
    width: f32,
    max_height: f32,
    add: impl FnOnce(&mut Ui) -> T,
) -> ModalOutcome<T> {
    modal_impl_with_chrome(
        ctx,
        p,
        id,
        title,
        true,
        width,
        max_height,
        |_| {},
        add,
        Some((8.0, 10)),
    )
}

/// Like [`modal`], with extra controls placed next to the title in the fixed
/// header row (e.g. the Settings density +/- buttons). The close button stays
/// anchored at the far right.
#[allow(clippy::too_many_arguments)]
pub fn modal_with_header_actions<T>(
    ctx: &egui::Context,
    p: &Palette,
    id: &str,
    title: &str,
    width: f32,
    max_height: f32,
    header_actions: impl FnOnce(&mut Ui),
    add: impl FnOnce(&mut Ui) -> T,
) -> ModalOutcome<T> {
    modal_impl(
        ctx,
        p,
        id,
        title,
        true,
        width,
        max_height,
        header_actions,
        add,
    )
}

/// A modal without a close button for forced interactions (e.g. the alarm
/// task dialog, which must be resolved by snoozing/turning the alarm off).
pub fn modal_forced<T>(
    ctx: &egui::Context,
    p: &Palette,
    id: &str,
    title: &str,
    width: f32,
    max_height: f32,
    add: impl FnOnce(&mut Ui) -> T,
) -> ModalOutcome<T> {
    modal_impl(ctx, p, id, title, false, width, max_height, |_| {}, add)
}

#[allow(clippy::too_many_arguments)]
fn modal_impl<T>(
    ctx: &egui::Context,
    p: &Palette,
    id: &str,
    title: &str,
    show_close: bool,
    width: f32,
    max_height: f32,
    header_actions: impl FnOnce(&mut Ui),
    add: impl FnOnce(&mut Ui) -> T,
) -> ModalOutcome<T> {
    modal_impl_with_chrome(
        ctx,
        p,
        id,
        title,
        show_close,
        width,
        max_height,
        header_actions,
        add,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
fn modal_impl_with_chrome<T>(
    ctx: &egui::Context,
    p: &Palette,
    id: &str,
    title: &str,
    show_close: bool,
    width: f32,
    max_height: f32,
    header_actions: impl FnOnce(&mut Ui),
    add: impl FnOnce(&mut Ui) -> T,
    narrow_chrome: Option<(f32, i8)>,
) -> ModalOutcome<T> {
    let screen = ctx.viewport_rect();
    let insets = crate::platform::system_insets();
    let safe = egui::Rect::from_min_max(
        pos2(
            screen.left() + insets.left.max(0.0),
            screen.top() + insets.top.max(0.0),
        ),
        pos2(
            screen.right() - insets.right.max(0.0),
            screen.bottom() - insets.bottom.max(insets.ime).max(0.0),
        ),
    );
    let narrow = safe.width() < 600.0 || crate::platform::push_supported();
    // Keep a consistent, safe margin between the card and the screen/system
    // bars on phones while retaining the roomier desktop modal proportions.
    let (narrow_margin, narrow_padding) = narrow_chrome.unwrap_or((16.0, 16));
    let outer_margin = if narrow { narrow_margin } else { 24.0 };
    let padding = if narrow { narrow_padding } else { 24 };
    let padding_f = padding as f32;
    let max_inner_width = (safe.width() - 2.0 * outer_margin - 2.0 * padding_f).max(180.0);
    let content_width = width.min(max_inner_width);
    let header_total = MODAL_HEADER_HEIGHT + MODAL_HEADER_SPACING;
    let max_card_inner_height = (safe.height() - 2.0 * outer_margin - 2.0 * padding_f).max(160.0);
    let scroll_max_height = (max_height - header_total)
        .max(120.0)
        .min((max_card_inner_height - header_total).max(120.0));
    let center_offset = safe.center() - screen.center();

    let id = Id::unique(id);
    let area = egui::Modal::default_area(id)
        .anchor(Align2::CENTER_CENTER, center_offset)
        .fade_in(false);
    let mut close_clicked = false;
    let response = egui::Modal::new(id)
        .area(area)
        .backdrop_color(Color32::from_black_alpha(120))
        .frame(modal_card_padded(p, padding))
        .show(ctx, |ui| {
            ui.set_width(content_width);
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.horizontal(|ui| {
                let close_space = if show_close { 40.0 } else { 0.0 };
                let left_width = (content_width - close_space).max(80.0);
                ui.allocate_ui_with_layout(
                    vec2(left_width, MODAL_HEADER_HEIGHT),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_width(left_width);
                        ui.set_height(MODAL_HEADER_HEIGHT);
                        ui.add(
                            egui::Label::new(
                                RichText::new(title)
                                    .font(bold_font(18.0))
                                    .color(p.base_content),
                            )
                            .truncate(),
                        );
                        header_actions(ui);
                    },
                );
                if show_close {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if modal_close_button(ui, p).clicked() {
                            close_clicked = true;
                        }
                    });
                }
            });
            ui.add_space(MODAL_HEADER_SPACING);
            ScrollArea::vertical()
                .id_salt(("modal_scroll", id))
                .max_height(scroll_max_height)
                .min_scrolled_height(scroll_max_height)
                .auto_shrink([false, true])
                .show(ui, add)
                .inner
        });
    let close = close_clicked || response.should_close();
    ModalOutcome {
        inner: response.inner,
        close,
    }
}

/// A header row for standalone floating panels (such as the emoji picker).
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
pub(crate) fn modal_close_button(ui: &mut Ui, p: &Palette) -> Response {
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

#[allow(clippy::too_many_arguments)]
pub fn dropdown<T: PartialEq + Clone>(
    ui: &mut Ui,
    p: &Palette,
    id: &str,
    selected: &mut T,
    options: &[T],
    label: impl Fn(&T) -> String,
    width: f32,
    accessible_label: &str,
) -> bool {
    let mut changed = false;
    let width = width.min(ui.available_width()).max(80.0);
    let outcome = egui::ComboBox::from_id_salt(id)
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
    outcome.response.accessible_name(accessible_label);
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
