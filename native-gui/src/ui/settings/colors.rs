use eframe::egui::{self, Color32, Layout, RichText, Ui};
use untamo_core::domain::capitalize;
use untamo_core::models::{CardColors, UserColors, default_card_dark, default_card_light};

use crate::app::{AppEvent, UntamoApp};
use crate::ui::icons::Icon;
use crate::ui::theme::{self, Palette, hex_color};
use crate::ui::widgets::{self, ButtonSize, ButtonVariant};
use crate::ui::{color_picker, icons};

impl UntamoApp {
    pub(crate) fn show_color_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.colors.open {
            return;
        }
        const KEYS: [&str; 4] = ["odd", "even", "inactive", "background"];
        let mut load_rect: Option<egui::Rect> = None;
        let outcome = widgets::modal(
            ctx,
            p,
            "color-modal",
            "Set Alarm Colors",
            512.0,
            720.0,
            |ui| {
                let current_hex = self
                    .colors
                    .colors
                    .get(KEYS[self.colors.target.min(KEYS.len() - 1)])
                    .to_owned();
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(16.0, 16.0);
                    // Leave room for the selected target button's outer focus ring; without it the
                    // ring on the first row (Odd) is clipped by the scroll area's top edge.
                    ui.add_space(3.0);
                    let two_columns =
                        ctx.viewport_rect().width() >= 560.0 && ui.available_width() >= 440.0;
                    let mut render_columns = |ui: &mut Ui| {
                        let available = ui.available_width();
                        let narrow = !two_columns || available < 440.0;
                        let picker_width = if narrow { available } else { 200.0 };
                        let target_width = if narrow { available } else { 192.0 };
                        // Left column: react-colorful-style HexColorPicker plus
                        // Save Theme / Load Theme actions.
                        ui.allocate_ui_with_layout(
                            egui::vec2(picker_width, 0.0),
                            Layout::top_down(egui::Align::Center),
                            |ui| {
                                ui.set_width(picker_width);
                                ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
                                let picked = color_picker::hex_color_picker(
                                    ui,
                                    &mut self.colors.picker,
                                    &current_hex,
                                );
                                if let Some(color) = picked {
                                    set_card_color(
                                        &mut self.colors.colors,
                                        self.colors.target.min(KEYS.len() - 1),
                                        color,
                                    );
                                    self.state.card_colors = self.colors.colors.clone();
                                    self.save();
                                }
                                ui.add_space(16.0);
                                if modal_button(
                                    ui,
                                    p,
                                    "Save Theme",
                                    ModalButtonStyle {
                                        bg: p.base_200,
                                        fg: p.base_content,
                                        border: p.border(),
                                        width: None,
                                        height: 32.0,
                                        font_size: 12.0,
                                        icon: None,
                                        ring: false,
                                        hover_shade: true,
                                    },
                                )
                                .clicked()
                                {
                                    self.colors.show_save = !self.colors.show_save;
                                    self.colors.show_load = false;
                                }
                                ui.add_space(8.0);
                                let load_resp = modal_button(
                                    ui,
                                    p,
                                    "Load Theme",
                                    ModalButtonStyle {
                                        bg: p.primary,
                                        fg: p.primary_content,
                                        border: p.primary.gamma_multiply(0.85),
                                        width: None,
                                        height: 40.0,
                                        font_size: 14.0,
                                        icon: Some(Icon::ChevronDown),
                                        ring: false,
                                        hover_shade: true,
                                    },
                                );
                                load_rect = Some(load_resp.rect);
                                if load_resp.clicked() {
                                    self.colors.show_load = !self.colors.show_load;
                                    if self.colors.show_load {
                                        self.colors.show_save = false;
                                    }
                                }
                            },
                        );

                        // Right column: alarm colour target buttons + Default.
                        ui.allocate_ui_with_layout(
                            egui::vec2(target_width, 0.0),
                            Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.set_width(target_width);
                                ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
                                for (index, key) in KEYS.iter().enumerate() {
                                    let color = hex_color(self.colors.colors.get(key))
                                        .unwrap_or(Color32::WHITE);
                                    let selected = self.colors.target == index;
                                    let label = capitalize(key);
                                    let resp = modal_button(
                                        ui,
                                        p,
                                        &label,
                                        ModalButtonStyle {
                                            bg: color,
                                            fg: p.base_content,
                                            border: p.border(),
                                            width: Some(target_width),
                                            height: 40.0,
                                            font_size: 14.0,
                                            icon: None,
                                            ring: selected,
                                            hover_shade: false,
                                        },
                                    );
                                    if resp.clicked() {
                                        self.colors.target = index;
                                    }
                                    ui.add_space(8.0);
                                }
                                ui.add_space(2.0);
                                let (line_rect, _) = ui.allocate_exact_size(
                                    egui::vec2(target_width, 1.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().rect_filled(line_rect, 0.0, p.border());
                                ui.add_space(10.0);
                                if modal_button(
                                    ui,
                                    p,
                                    "Default",
                                    ModalButtonStyle {
                                        bg: p.base_200,
                                        fg: p.base_content,
                                        border: p.border(),
                                        width: Some(target_width),
                                        height: 40.0,
                                        font_size: 14.0,
                                        icon: None,
                                        ring: false,
                                        hover_shade: true,
                                    },
                                )
                                .clicked()
                                {
                                    self.colors.colors = if self.light(ctx) {
                                        default_card_light()
                                    } else {
                                        default_card_dark()
                                    };
                                    self.state.card_colors = self.colors.colors.clone();
                                    self.save();
                                }
                            },
                        );
                    };
                    if !two_columns || ui.available_width() < 440.0 {
                        ui.vertical(|ui| render_columns(ui));
                    } else {
                        ui.horizontal_top(|ui| render_columns(ui));
                    }
                });

                // Load Theme dropdown portal.
                if self.colors.show_load
                    && let Some(anchor) = load_rect
                {
                    let names = ordered_color_schemes(&self.state.web_colors);
                    let mut load_name: Option<String> = None;
                    let mut delete_name: Option<String> = None;
                    let row_height = 32.0_f32;
                    let menu_width = 208.0_f32;
                    let menu_height = names.len() as f32 * row_height + 8.0;
                    let screen = ctx.viewport_rect();
                    let pos = if screen.bottom() - anchor.bottom() < menu_height + 8.0 {
                        egui::pos2(
                            anchor.left(),
                            (anchor.top() - menu_height - 4.0).max(screen.top() + 4.0),
                        )
                    } else {
                        egui::pos2(anchor.left(), anchor.bottom() + 4.0)
                    };
                    let area_resp = egui::Area::new(egui::Id::unique("color_load_menu"))
                        .order(egui::Order::Foreground)
                        .fixed_pos(pos)
                        .show(ctx, |ui| {
                            egui::Frame::new()
                                .fill(p.base_100)
                                .stroke(egui::Stroke::new(1.0, p.border()))
                                .corner_radius(8)
                                .inner_margin(egui::Margin::same(4))
                                .shadow(egui::epaint::Shadow {
                                    offset: [0, 8],
                                    blur: 20,
                                    spread: 0,
                                    color: Color32::from_black_alpha(70),
                                })
                                .show(ui, |ui| {
                                    ui.set_width(menu_width - 8.0);
                                    ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
                                    for name in &names {
                                        let deletable = name != "Light" && name != "Dark";
                                        let row_w = menu_width - 8.0;
                                        let (row_rect, _) = ui.allocate_exact_size(
                                            egui::vec2(row_w, row_height),
                                            egui::Sense::hover(),
                                        );
                                        let name_rect = egui::Rect::from_min_max(
                                            egui::pos2(row_rect.left() + 8.0, row_rect.top()),
                                            egui::pos2(row_rect.right() - 36.0, row_rect.bottom()),
                                        );
                                        let name_resp = ui.interact(
                                            name_rect,
                                            ui.scope_id().with(("load_scheme", name.as_str())),
                                            egui::Sense::click(),
                                        );
                                        name_resp.widget_info(|| {
                                            egui::WidgetInfo::labeled(
                                                egui::Role::Button,
                                                ui.is_enabled(),
                                                format!("Load {name}"),
                                            )
                                        });
                                        if name_resp.hovered() {
                                            ui.painter().rect_filled(row_rect, 4.0, p.base_200);
                                            ui.ctx()
                                                .set_cursor_icon(egui::CursorIcon::PointingHand);
                                        }
                                        ui.painter().text(
                                            egui::pos2(name_rect.left(), row_rect.center().y),
                                            egui::Align2::LEFT_CENTER,
                                            name,
                                            theme::regular_font(14.0),
                                            p.base_content,
                                        );
                                        let delete_rect = egui::Rect::from_center_size(
                                            egui::pos2(
                                                row_rect.right() - 16.0,
                                                row_rect.center().y,
                                            ),
                                            egui::Vec2::splat(24.0),
                                        );
                                        let delete_resp = ui.interact(
                                            delete_rect,
                                            ui.scope_id().with(("delete_scheme", name.as_str())),
                                            if deletable {
                                                egui::Sense::click()
                                            } else {
                                                egui::Sense::hover()
                                            },
                                        );
                                        if deletable {
                                            delete_resp.widget_info(|| {
                                                egui::WidgetInfo::labeled(
                                                    egui::Role::Button,
                                                    ui.is_enabled(),
                                                    format!("Delete {name}"),
                                                )
                                            });
                                        }
                                        if deletable && delete_resp.hovered() {
                                            ui.ctx()
                                                .set_cursor_icon(egui::CursorIcon::PointingHand);
                                        }
                                        let delete_bg =
                                            if deletable { p.error } else { p.disabled_bg };
                                        let delete_fg = if deletable {
                                            p.error_content
                                        } else {
                                            p.disabled_fg
                                        };
                                        ui.painter().rect_filled(delete_rect, 4.0, delete_bg);
                                        if !deletable {
                                            ui.painter().rect_stroke(
                                                delete_rect,
                                                4.0,
                                                egui::Stroke::new(1.0, p.disabled_border),
                                                egui::StrokeKind::Inside,
                                            );
                                        }
                                        icons::paint(
                                            ui.painter(),
                                            ui.ctx(),
                                            egui::Rect::from_center_size(
                                                delete_rect.center(),
                                                egui::Vec2::splat(12.0),
                                            ),
                                            Icon::Trash2,
                                            delete_fg,
                                        );
                                        if name_resp.clicked() {
                                            load_name = Some(name.clone());
                                        }
                                        if deletable && delete_resp.clicked() {
                                            delete_name = Some(name.clone());
                                        }
                                    }
                                });
                        });
                    if ctx.input(|i| i.pointer.any_pressed())
                        && let Some(pos) = ctx.input(|i| i.pointer.interact_pos())
                        && !area_resp.response.rect.contains(pos)
                        && !anchor.contains(pos)
                    {
                        self.colors.show_load = false;
                    }
                    if let Some(name) = load_name
                        && let Some(colors) = self.state.web_colors.get(&name).cloned()
                    {
                        self.colors.colors = colors.clone();
                        self.state.card_colors = colors;
                        self.save();
                        self.colors.show_load = false;
                    }
                    if let Some(name) = delete_name {
                        self.state.web_colors.remove(&name);
                        self.save();
                        let api = self.api.clone();
                        let events = self.events.clone();
                        let generation = self.auth_generation;
                        let colors = self.state.web_colors.clone();
                        self.runtime.spawn(async move {
                            let result = api.set_web_colors(&colors).await;
                            events.send(AppEvent::WebColorsSaved { generation, result });
                        });
                    }
                }

                if self.colors.show_save {
                    ui.add_space(16.0);
                    ui.separator();
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("Save Color Scheme")
                            .font(theme::semibold_font(15.0))
                            .color(p.base_content),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let input_width = if ui.available_width() < 430.0 {
                            (ui.available_width() - 96.0).max(120.0)
                        } else {
                            300.0
                        };
                        widgets::text_input(
                            ui,
                            p,
                            &mut self.colors.scheme_name,
                            "Scheme name",
                            false,
                            input_width,
                            "Scheme name",
                        );
                        let name = self.colors.scheme_name.trim().to_owned();
                        let exists = self.state.web_colors.contains_key(&name);
                        let valid = !name.is_empty()
                            && name.chars().count() < 20
                            && name != "Light"
                            && name != "Dark";
                        let button_label = if exists { "Overwrite" } else { "Save" };
                        let resp = ui.add_enabled_ui(valid, |ui| {
                            widgets::button(
                                ui,
                                p,
                                button_label,
                                if exists {
                                    ButtonVariant::Error
                                } else {
                                    ButtonVariant::Success
                                },
                                ButtonSize::Sm,
                            )
                        });
                        if resp.inner.clicked() {
                            self.state
                                .web_colors
                                .insert(name.clone(), self.colors.colors.clone());
                            self.colors.scheme_name.clear();
                            self.colors.show_save = false;
                            self.save();
                            let api = self.api.clone();
                            let events = self.events.clone();
                            let generation = self.auth_generation;
                            let colors = self.state.web_colors.clone();
                            self.runtime.spawn(async move {
                                let result = api.set_web_colors(&colors).await;
                                events.send(AppEvent::WebColorsSaved { generation, result });
                            });
                        }
                    });
                    if self.colors.scheme_name.chars().count() >= 20 {
                        ui.label(
                            RichText::new("Name must be less than 20 characters")
                                .font(theme::regular_font(12.0))
                                .color(p.error),
                        );
                    }
                }
            },
        );
        if outcome.close {
            self.colors.open = false;
            self.colors.show_load = false;
            self.colors.picker.clear_textures();
        }
    }

    pub(crate) fn show_change_colors_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.user_menu.show_change_colors {
            return;
        }
        let screen = ctx.viewport_rect();
        let insets = crate::platform::system_insets();
        let safe = egui::Rect::from_min_max(
            egui::pos2(
                screen.left() + insets.left.max(0.0),
                screen.top() + insets.top.max(0.0),
            ),
            egui::pos2(
                screen.right() - insets.right.max(0.0),
                screen.bottom() - insets.bottom.max(insets.ime).max(0.0),
            ),
        );
        let narrow = safe.width() < 600.0 || crate::platform::push_supported();
        let outer_margin = if narrow { 16.0 } else { 24.0 };
        let padding: i8 = if narrow { 16 } else { 24 };
        let padding_f = padding as f32;
        let max_inner_width = (safe.width() - 2.0 * outer_margin - 2.0 * padding_f).max(180.0);
        let content_width = 384.0_f32.min(max_inner_width);
        let max_inner_height = (safe.height() - 2.0 * outer_margin - 2.0 * padding_f).max(160.0);
        let center_offset = safe.center() - screen.center();
        let id = egui::Id::unique("change-colors-modal");
        let area = egui::Modal::default_area(id)
            .anchor(egui::Align2::CENTER_CENTER, center_offset)
            .fade_in(false);
        let mut close_clicked = false;
        let mut close = false;
        let response = egui::Modal::new(id)
            .area(area)
            .backdrop_color(Color32::from_black_alpha(120))
            .frame(widgets::modal_card_padded(p, padding))
            .show(ctx, |ui| {
                ui.set_width(content_width);
                let content_origin = ui.cursor().min;
                // Match the web modal's absolute `right-2 top-2` close button.
                let close_rect = egui::Rect::from_min_size(
                    content_origin + egui::vec2(content_width - 16.0, -16.0),
                    egui::vec2(32.0, 32.0),
                );
                let close_resp = ui.interact(
                    close_rect,
                    ui.scope_id().with("change_colors_close"),
                    egui::Sense::click(),
                );
                close_resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), "close")
                });
                if ui.is_rect_visible(close_rect) {
                    if close_resp.is_pointer_button_down_on() {
                        ui.painter()
                            .circle_filled(close_rect.center(), 16.0, p.base_300);
                    } else if close_resp.hovered() {
                        ui.painter()
                            .circle_filled(close_rect.center(), 16.0, p.base_200);
                    }
                    let icon_rect =
                        egui::Rect::from_center_size(close_rect.center(), egui::Vec2::splat(14.0));
                    icons::paint(
                        ui.painter(),
                        ui.ctx(),
                        icon_rect,
                        Icon::Close,
                        p.base_content,
                    );
                }
                if close_resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                close_clicked = close_resp.clicked();

                egui::ScrollArea::vertical()
                    .id_salt(("change_colors_scroll", id))
                    .max_height(max_inner_height)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.set_width(content_width);
                        ui.spacing_mut().item_spacing = egui::vec2(8.0, 0.0);
                        // Web modal spacing: h3 top margin, 16px gaps, 40px select,
                        // 24px gap above the 40px action buttons.
                        ui.add_space(18.0);
                        centered_modal_text(
                            ui,
                            p,
                            "Color Mode Change",
                            theme::bold_font(18.0),
                            28.0,
                        );
                        ui.add_space(16.0);
                        centered_modal_text(
                            ui,
                            p,
                            "Do you want to change the alarm colors?",
                            theme::regular_font(16.0),
                            24.0,
                        );
                        ui.add_space(16.0);

                        let mut options = vec![String::new()];
                        options.extend(self.state.web_colors.keys().cloned());
                        let selected_label = if self.user_menu.change_colors_scheme.is_empty() {
                            "Load Theme".to_owned()
                        } else {
                            self.user_menu.change_colors_scheme.clone()
                        };
                        ui.scope(|ui| {
                            ui.spacing_mut().interact_size.y = 40.0;
                            ui.spacing_mut().button_padding = egui::vec2(12.0, 8.0);
                            let input_text = p.input_text();
                            let combo = egui::ComboBox::from_id_salt("change_colors_scheme")
                                .selected_text(
                                    RichText::new(selected_label)
                                        .font(theme::regular_font(16.0))
                                        .color(input_text),
                                )
                                .width(content_width)
                                .truncate()
                                .height(220.0)
                                .icon(move |ui, rect, _visuals, _is_open| {
                                    // Match the web select's chevron and right-edge placement.
                                    let icon_rect = egui::Rect::from_center_size(
                                        rect.center() + egui::vec2(9.0, 0.0),
                                        egui::Vec2::splat(16.0),
                                    );
                                    icons::paint(
                                        ui.painter(),
                                        ui.ctx(),
                                        icon_rect,
                                        Icon::ChevronDown,
                                        input_text,
                                    );
                                })
                                .show_ui(ui, |ui| {
                                    ui.spacing_mut().interact_size.y = 32.0;
                                    ui.spacing_mut().item_spacing.y = 4.0;
                                    for option in &options {
                                        let label = if option.is_empty() {
                                            "Load Theme".to_owned()
                                        } else {
                                            option.clone()
                                        };
                                        let text = RichText::new(label)
                                            .font(theme::regular_font(16.0))
                                            .color(p.input_text());
                                        ui.selectable_value(
                                            &mut self.user_menu.change_colors_scheme,
                                            option.clone(),
                                            text,
                                        );
                                    }
                                });
                            combo.response.accessible_name("Load Theme");
                        });
                        ui.add_space(24.0);
                        widgets::modal_actions(ui, |ui| {
                            if widgets::button(
                                ui,
                                p,
                                "Default",
                                ButtonVariant::Success,
                                ButtonSize::Md,
                            )
                            .clicked()
                            {
                                self.state.card_colors = if self.light(ctx) {
                                    default_card_light()
                                } else {
                                    default_card_dark()
                                };
                                self.colors.colors = self.state.card_colors.clone();
                                self.save();
                                close = true;
                            }
                            if widgets::button(
                                ui,
                                p,
                                "Load",
                                ButtonVariant::Primary,
                                ButtonSize::Md,
                            )
                            .clicked()
                            {
                                let name = self.user_menu.change_colors_scheme.clone();
                                if !name.is_empty()
                                    && let Some(colors) = self.state.web_colors.get(&name).cloned()
                                {
                                    self.state.card_colors = colors.clone();
                                    self.colors.colors = colors;
                                    self.save();
                                    close = true;
                                }
                            }
                            if widgets::button(
                                ui,
                                p,
                                "Cancel",
                                ButtonVariant::Error,
                                ButtonSize::Md,
                            )
                            .clicked()
                            {
                                close = true;
                            }
                        });
                    });
            });
        if close_clicked || response.should_close() || close {
            self.user_menu.show_change_colors = false;
            self.user_menu.change_colors_scheme.clear();
            // Web closes the prompt back into the Settings modal.
            self.settings.show = true;
        }
    }
}

fn ordered_color_schemes(web_colors: &UserColors) -> Vec<String> {
    let mut names = Vec::new();
    for builtin in ["Light", "Dark"] {
        if web_colors.contains_key(builtin) {
            names.push(builtin.to_owned());
        }
    }
    for name in web_colors.keys() {
        if name != "Light" && name != "Dark" {
            names.push(name.clone());
        }
    }
    names
}

/// Draw a single centered modal text line with an explicit CSS-like line box.
fn centered_modal_text(ui: &mut Ui, p: &Palette, text: &str, font: egui::FontId, height: f32) {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, ui.is_enabled(), text));
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, p.base_content);
    let pos = egui::pos2(
        rect.center().x - galley.size().x / 2.0,
        rect.center().y - galley.size().y / 2.0,
    );
    ui.painter()
        .galley_with_override_text_color(pos, galley, p.base_content);
}

struct ModalButtonStyle {
    bg: Color32,
    fg: Color32,
    border: Color32,
    width: Option<f32>,
    height: f32,
    font_size: f32,
    icon: Option<Icon>,
    ring: bool,
    hover_shade: bool,
}

fn shade_color(color: Color32, factor: f32) -> Color32 {
    Color32::from_rgb(
        (color.r() as f32 * factor).clamp(0.0, 255.0) as u8,
        (color.g() as f32 * factor).clamp(0.0, 255.0) as u8,
        (color.b() as f32 * factor).clamp(0.0, 255.0) as u8,
    )
}

fn modal_button(ui: &mut Ui, p: &Palette, label: &str, style: ModalButtonStyle) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        theme::semibold_font(style.font_size),
        style.fg,
    );
    let text_size = galley.size();
    let icon_size = if style.font_size >= 14.0 { 14.0 } else { 12.0 };
    let icon_gap = 8.0;
    let icon_width = if style.icon.is_some() {
        icon_gap + icon_size
    } else {
        0.0
    };
    let content_width = text_size.x + icon_width;
    let pad_x = if style.height >= 40.0 { 16.0 } else { 12.0 };
    let width = style.width.unwrap_or(content_width + pad_x * 2.0 + 2.0);
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, style.height), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if style.ring {
            painter.rect_filled(rect.expand(2.0), egui::CornerRadius::same(6), p.primary);
        }
        let bg = if style.hover_shade && response.is_pointer_button_down_on() {
            shade_color(style.bg, 0.87)
        } else if style.hover_shade && response.hovered() {
            shade_color(style.bg, 0.94)
        } else {
            style.bg
        };
        painter.rect_filled(rect, egui::CornerRadius::same(4), bg);
        painter.rect_stroke(
            rect,
            egui::CornerRadius::same(4),
            egui::Stroke::new(1.0, style.border),
            egui::StrokeKind::Inside,
        );
        let content_left = rect.center().x - content_width / 2.0;
        painter.galley(
            egui::pos2(content_left, rect.center().y - text_size.y / 2.0),
            galley,
            style.fg,
        );
        if let Some(icon) = style.icon {
            let icon_rect = egui::Rect::from_min_size(
                egui::pos2(
                    content_left + text_size.x + icon_gap,
                    rect.center().y - icon_size / 2.0,
                ),
                egui::Vec2::splat(icon_size),
            );
            icons::paint(painter, ui.ctx(), icon_rect, icon, style.fg);
        }
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

fn set_card_color(colors: &mut CardColors, index: usize, color: Color32) {
    let hex = format!("#{:02x}{:02x}{:02x}", color.r(), color.g(), color.b());
    match index {
        0 => colors.odd = hex,
        1 => colors.even = hex,
        2 => colors.inactive = hex,
        _ => colors.background = hex,
    }
}
