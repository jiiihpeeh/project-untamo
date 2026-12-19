use eframe::egui::{self, Color32, Layout, RichText, Ui};
use untamo_core::domain::capitalize;
use untamo_core::models::{
    CardColors, CloseTask, ColorMode, NotificationType, SessionStatus, UserColors,
    default_card_dark, default_card_light,
};

use crate::app::{AppEvent, UntamoApp};
use crate::ui::icons::Icon;
use crate::ui::state::Route;
use crate::ui::theme::{self, Palette, hex_color};
use crate::ui::widgets::{self, ButtonSize, ButtonVariant};
use crate::ui::{color_picker, icons};

fn setting_row(ui: &mut Ui, p: &Palette, size: u8, label: &str, add: impl FnOnce(&mut Ui)) {
    let (row_height, label_width, font_size, pad) = match size {
        0 => (22.0, 190.0, 13.0, 2.0),
        1 => (28.0, 210.0, 15.0, 4.0),
        _ => (36.0, 230.0, 16.0, 7.0),
    };
    ui.add_space(pad);
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(label_width, row_height),
            Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.label(
                    RichText::new(label)
                        .font(theme::regular_font(font_size))
                        .color(p.base_content),
                );
            },
        );
        add(ui);
    });
    ui.add_space(pad);
    ui.separator();
}

impl UntamoApp {
    pub(crate) fn apply_theme_mode(&mut self, ctx: &egui::Context, mode: ColorMode) {
        self.state.theme = mode;
        let light = match mode {
            ColorMode::Light => true,
            ColorMode::Dark => false,
            ColorMode::System => !matches!(ctx.system_theme(), Some(egui::Theme::Dark)),
        };
        self.state.is_light = light;
        theme::apply_theme(ctx, light);
        self.applied_light = Some(light);
        self.save();
    }

    pub(crate) fn show_settings_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.settings.show {
            return;
        }
        let screen = ctx.viewport_rect();
        let is_mobile = crate::platform::push_supported() || screen.width() < 600.0;
        let max_size = if screen.height() < 745.0 {
            0
        } else if screen.height() < 920.0 || is_mobile {
            1
        } else {
            2
        };
        self.settings.dialog_size = self.settings.dialog_size.min(max_size);
        let dialog_size = self.settings.dialog_size;
        let outcome = widgets::modal(ctx, p, "settings-modal", 512.0, 620.0, |ui| {
            ui.horizontal(|ui| {
                widgets::heading(ui, p, "Settings", 18.0);
                if ui
                    .add_enabled_ui(dialog_size < max_size, |ui| {
                        widgets::icon_button(
                            ui,
                            p,
                            Icon::Plus,
                            ButtonVariant::Primary,
                            ButtonSize::Xs,
                        )
                    })
                    .inner
                    .clicked()
                {
                    self.settings.dialog_size = (self.settings.dialog_size + 1).min(max_size);
                }
                if ui
                    .add_enabled_ui(dialog_size > 0, |ui| {
                        widgets::icon_button(
                            ui,
                            p,
                            Icon::Minus,
                            ButtonVariant::Primary,
                            ButtonSize::Xs,
                        )
                    })
                    .inner
                    .clicked()
                {
                    self.settings.dialog_size = self.settings.dialog_size.saturating_sub(1);
                }
                widgets::modal_actions(ui, |ui| {
                    if widgets::icon_button(
                        ui,
                        p,
                        Icon::Close,
                        ButtonVariant::Ghost,
                        ButtonSize::Sm,
                    )
                    .clicked()
                    {
                        self.settings.show = false;
                    }
                });
            });
            ui.add_space(6.0);

            setting_row(ui, p, dialog_size, "Color Mode", |ui| {
                let current = self.state.theme;
                ui.horizontal(|ui| {
                    for mode in ColorMode::ALL {
                        if widgets::radio_option(
                            ui,
                            p,
                            &capitalize(mode.as_str()),
                            current == mode,
                            true,
                        ) {
                            self.apply_theme_mode(ctx, mode);
                            self.user_menu.show_change_colors = true;
                        }
                    }
                });
            });

            setting_row(ui, p, dialog_size, "Toolbar Position", |ui| {
                let top = self.state.nav_bar_top;
                let mut next = top;
                ui.horizontal(|ui| {
                    if widgets::radio_option(ui, p, "Top", top, true) {
                        next = true;
                    }
                    if widgets::radio_option(ui, p, "Bottom", !top, true) {
                        next = false;
                    }
                });
                if next != top {
                    self.state.set_nav_bar_top(next);
                    self.save();
                }
            });

            setting_row(ui, p, dialog_size, "Panel Size", |ui| {
                let mut value = self.state.height as f32;
                let width = ui.available_width().clamp(120.0, 300.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(width, 24.0),
                    Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        if widgets::slider_f32(ui, p, &mut value, 25.0..=80.0, Some(1.0), true)
                            .changed()
                        {
                            self.state.set_panel_size(value.round() as i64);
                            self.save();
                        }
                    },
                );
            });

            setting_row(ui, p, dialog_size, "Alarm Colors", |ui| {
                let width = ui.available_width();
                if widgets::button_full(
                    ui,
                    p,
                    "Set Alarm Colors",
                    ButtonVariant::Default,
                    ButtonSize::Sm,
                    width,
                )
                .clicked()
                {
                    self.colors.open = true;
                    self.colors.colors = self.state.card_colors.clone();
                    self.colors.target = 0; // odd
                    self.colors.show_save = false;
                    self.colors.show_load = false;
                }
            });

            setting_row(ui, p, dialog_size, "Time Format", |ui| {
                let clock24 = self.state.clock24;
                let mut next = clock24;
                ui.horizontal(|ui| {
                    if widgets::radio_option(ui, p, "24 h", clock24, true) {
                        next = true;
                    }
                    if widgets::radio_option(ui, p, "12 h", !clock24, true) {
                        next = false;
                    }
                });
                if next != clock24 {
                    self.state.clock24 = next;
                    self.save();
                }
            });

            setting_row(ui, p, dialog_size, "Press time for snooze (ms)", |ui| {
                let mut value = self.state.snooze_press as f32;
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(150.0, 24.0),
                        Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            if widgets::slider_f32(ui, p, &mut value, 3.0..=800.0, Some(1.0), true)
                                .changed()
                            {
                                self.state.snooze_press = value.round() as i64;
                                self.save();
                            }
                        },
                    );
                    ui.label(
                        RichText::new(format!("{} ms", self.state.snooze_press))
                            .font(theme::regular_font(13.0))
                            .color(p.muted_text()),
                    );
                });
            });

            setting_row(ui, p, dialog_size, "Alarm volume", |ui| {
                let mut value = self.state.volume.clamp(0.0, 1.0);
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(150.0, 24.0),
                        Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            if widgets::slider_f32(ui, p, &mut value, 0.0..=1.0, Some(0.01), true)
                                .changed()
                            {
                                self.state.volume = value;
                                self.save();
                            }
                        },
                    );
                    ui.label(
                        RichText::new(format!("{:.0}%", self.state.volume * 100.0))
                            .font(theme::regular_font(13.0))
                            .color(p.muted_text()),
                    );
                });
            });

            setting_row(ui, p, dialog_size, "Close Task", |ui| {
                let mut value = self.state.close_task;
                let options = CloseTask::ALL.to_vec();
                if widgets::dropdown(
                    ui,
                    p,
                    "settings_close_task",
                    &mut value,
                    &options,
                    |v| capitalize(v.as_str()),
                    180.0,
                ) {
                    self.state.close_task = value;
                    self.save();
                }
            });

            setting_row(ui, p, dialog_size, "Clear Settings (Log Out)", |ui| {
                let width = ui.available_width();
                if widgets::button_full(
                    ui,
                    p,
                    "Clear Settings",
                    ButtonVariant::Default,
                    ButtonSize::Sm,
                    width,
                )
                .clicked()
                {
                    self.user_menu.show_clear_settings = true;
                }
            });

            setting_row(ui, p, dialog_size, "Notification", |ui| {
                let mut value = self.state.notification_type;
                let options = NotificationType::ALL.to_vec();
                if widgets::dropdown(
                    ui,
                    p,
                    "settings_notification",
                    &mut value,
                    &options,
                    |v| capitalize(v.as_str()),
                    180.0,
                ) {
                    self.state.notification_type = value;
                    self.save();
                }
            });

            if crate::platform::push_supported() {
                self.show_push_settings_section(ui, p);
            }

            ui.add_space(6.0);
            ui.label(
                RichText::new("Color Mode changes can be reverted by loading a saved theme or choosing Default.")
                    .font(theme::regular_font(12.0))
                    .color(p.muted_text()),
            );
            false
        });
        if outcome.close || outcome.inner {
            self.settings.show = false;
        }
    }

    #[allow(clippy::collapsible_match)]
    fn show_push_settings_section(&mut self, ui: &mut Ui, p: &Palette) {
        let dialog_size = self.settings.dialog_size;
        let push = &mut self.settings.push;
        let server_enabled = push.config.as_ref().is_some_and(|config| config.enabled);
        let server_known = push.config_loaded;
        let android = push.android.clone().unwrap_or_default();
        let has_android_status = push.android.is_some();
        let state = if !has_android_status || !android.available {
            "unavailable"
        } else if !server_known {
            if push.config_loading {
                "loading"
            } else {
                "unavailable"
            }
        } else if !server_enabled {
            "unavailable"
        } else {
            match android.state.as_str() {
                "on" => "on",
                "enabling" => "enabling",
                "error" => "error",
                other if !other.is_empty() => other,
                _ => "off",
            }
        };

        let (status_label, status_color) = match state {
            "on" => ("On", p.success),
            "enabling" | "loading" => ("Enabling…", p.info),
            "error" => ("Error", p.error),
            "off" => ("Off", p.muted_text()),
            _ => ("Unavailable", p.muted_text()),
        };

        setting_row(ui, p, dialog_size, "Background sync", |ui| {
            ui.label(
                RichText::new(status_label)
                    .font(theme::regular_font(14.0))
                    .color(status_color),
            );
            match state {
                "off" => {
                    if widgets::button(ui, p, "Turn On", ButtonVariant::Success, ButtonSize::Xs)
                        .clicked()
                    {
                        crate::platform::android_request_push_enable();
                    }
                }
                "on" => {
                    if widgets::button(ui, p, "Turn Off", ButtonVariant::Error, ButtonSize::Xs)
                        .clicked()
                    {
                        crate::platform::android_request_push_disable();
                    }
                }
                "error" => {
                    if widgets::button(ui, p, "Retry", ButtonVariant::Success, ButtonSize::Xs)
                        .clicked()
                    {
                        crate::platform::android_request_push_enable();
                    }
                    if android.enabled
                        && widgets::button(ui, p, "Turn Off", ButtonVariant::Error, ButtonSize::Xs)
                            .clicked()
                    {
                        crate::platform::android_request_push_disable();
                    }
                }
                "unavailable" => {
                    if push.config_error.is_some()
                        && widgets::button(ui, p, "Retry", ButtonVariant::Default, ButtonSize::Xs)
                            .clicked()
                    {
                        push.config_loaded = false;
                        push.config_error = None;
                        push.config_loading = true;
                        // Fetching starts on the next frame from `poll_android_push`.
                    }
                }
                _ => {}
            }
        });

        let description = if state == "unavailable" {
            if push.config_error.is_some() {
                "Could not check whether this server supports background sync.".to_owned()
            } else if push.config.as_ref().is_some_and(|config| !config.enabled) {
                "Background sync is disabled on this server.".to_owned()
            } else if has_android_status && !android.available {
                "Google Play services or Firebase is not configured for this build.".to_owned()
            } else {
                "Checking background sync availability…".to_owned()
            }
        } else if !android.message.is_empty() && state == "error" {
            android.message.clone()
        } else {
            "When enabled, wake-up hints refresh alarms and devices in the background. Local alarms still ring from the device snapshot if push is unavailable.".to_owned()
        };
        ui.label(
            RichText::new(description)
                .font(theme::regular_font(12.0))
                .color(if state == "error" {
                    p.error
                } else {
                    p.muted_text()
                }),
        );
        if state == "on" && android.last_synced_at > 0 {
            let synced = chrono::DateTime::from_timestamp_millis(android.last_synced_at)
                .map(|time| {
                    time.with_timezone(&chrono::Local)
                        .format("%Y-%m-%d %H:%M")
                        .to_string()
                })
                .unwrap_or_else(|| android.last_synced_at.to_string());
            ui.label(
                RichText::new(format!("Last synced: {synced}"))
                    .font(theme::regular_font(12.0))
                    .color(p.muted_text()),
            );
        }
        ui.separator();
    }

    pub(crate) fn show_color_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.colors.open {
            return;
        }
        const KEYS: [&str; 4] = ["odd", "even", "inactive", "background"];
        let mut load_rect: Option<egui::Rect> = None;
        let outcome = widgets::modal(ctx, p, "color-modal", 512.0, 720.0, |ui| {
            let close = widgets::modal_header(ui, p, "Set Alarm Colors", 18.0);
            ui.add_space(10.0);
            let current_hex = self
                .colors
                .colors
                .get(KEYS[self.colors.target.min(KEYS.len() - 1)])
                .to_owned();
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                ui.horizontal_top(|ui| {
                    // Left column: react-colorful-style HexColorPicker plus
                    // Save Theme / Load Theme actions.
                    ui.allocate_ui_with_layout(
                        egui::vec2(200.0, 0.0),
                        Layout::top_down(egui::Align::Center),
                        |ui| {
                            ui.set_width(200.0);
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
                        egui::vec2(192.0, 0.0),
                        Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(192.0);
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
                                        width: Some(192.0),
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
                            let (line_rect, _) = ui
                                .allocate_exact_size(egui::vec2(192.0, 1.0), egui::Sense::hover());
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
                                    width: Some(192.0),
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
                });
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
                                    if name_resp.hovered() {
                                        ui.painter().rect_filled(row_rect, 4.0, p.base_200);
                                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                    }
                                    ui.painter().text(
                                        egui::pos2(name_rect.left(), row_rect.center().y),
                                        egui::Align2::LEFT_CENTER,
                                        name,
                                        theme::regular_font(14.0),
                                        p.base_content,
                                    );
                                    let delete_rect = egui::Rect::from_center_size(
                                        egui::pos2(row_rect.right() - 16.0, row_rect.center().y),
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
                                    if deletable && delete_resp.hovered() {
                                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                    }
                                    let delete_bg = if deletable { p.error } else { p.disabled_bg };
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
                    let colors = self.state.web_colors.clone();
                    self.runtime.spawn(async move {
                        let result = api.set_web_colors(&colors).await;
                        events.send(AppEvent::WebColorsSaved(result));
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
                    widgets::text_input(
                        ui,
                        p,
                        &mut self.colors.scheme_name,
                        "Scheme name",
                        false,
                        300.0,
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
                        let colors = self.state.web_colors.clone();
                        self.runtime.spawn(async move {
                            let result = api.set_web_colors(&colors).await;
                            events.send(AppEvent::WebColorsSaved(result));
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
            close
        });
        if outcome.close || outcome.inner {
            self.colors.open = false;
            self.colors.show_load = false;
        }
    }

    pub(crate) fn show_user_menu_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.user_menu.show {
            return;
        }
        let logged_in = self.session == untamo_core::models::SessionStatus::Valid;
        let is_admin = self.state.user.admin;
        let outcome = widgets::modal(ctx, p, "user-menu", 320.0, 430.0, |ui| {
            let mut close = widgets::modal_header(ui, p, "User Actions", 18.0);
            ui.add_space(6.0);
            ui.vertical(|ui| {
                let width = ui.available_width();
                let btn = |ui: &mut Ui,
                           p: &Palette,
                           label: &str,
                           variant: ButtonVariant,
                           enabled: bool| {
                    ui.add_enabled_ui(enabled, |ui| {
                        widgets::button_full(ui, p, label, variant, ButtonSize::Md, width)
                    })
                    .inner
                };
                if btn(ui, p, "Edit Profile", ButtonVariant::Default, logged_in).clicked() {
                    self.profile.open = true;
                    self.profile.screen_name = self.state.user.screen_name.clone();
                    self.profile.first_name = self.state.user.first_name.clone();
                    self.profile.last_name = self.state.user.last_name.clone();
                    self.profile.email = self.state.user.email.clone();
                    self.profile.password.clear();
                    self.profile.change_password.clear();
                    self.profile.confirm_password.clear();
                    self.profile.change_password_enabled = false;
                    self.user_menu.show = false;
                }
                if is_admin && btn(ui, p, "Admin Log In", ButtonVariant::Error, logged_in).clicked()
                {
                    self.user_menu.show = false;
                    self.user_menu.show_admin_login = true;
                }
                if btn(ui, p, "Log Out", ButtonVariant::Error, true).clicked() {
                    self.user_menu.show = false;
                    self.user_menu.show_logout = true;
                }
                if btn(
                    ui,
                    p,
                    "Check & Refresh Session",
                    ButtonVariant::Default,
                    true,
                )
                .clicked()
                {
                    self.spawn_refresh();
                    close = true;
                }
                if btn(ui, p, "About Untamo", ButtonVariant::Default, true).clicked() {
                    self.user_menu.show = false;
                    self.user_menu.show_about = true;
                }
            });
            close
        });
        if outcome.close || outcome.inner {
            self.user_menu.show = false;
        }
    }

    pub(crate) fn show_profile_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.profile.open {
            return;
        }
        let outcome = widgets::modal(ctx, p, "profile-modal", 512.0, 600.0, |ui| {
            let mut close = widgets::modal_header(ui, p, "Edit profile", 18.0);
            widgets::field_label(ui, p, "Profile name");
            widgets::text_input(ui, p, &mut self.profile.screen_name, "", false, 512.0);
            widgets::field_label(ui, p, "First Name");
            widgets::text_input(ui, p, &mut self.profile.first_name, "", false, 512.0);
            widgets::field_label(ui, p, "Last Name");
            widgets::text_input(ui, p, &mut self.profile.last_name, "", false, 512.0);
            widgets::field_label(ui, p, "E-mail");
            widgets::text_input(ui, p, &mut self.profile.email, "", false, 512.0);
            widgets::field_label(ui, p, "Current Password");
            widgets::text_input(ui, p, &mut self.profile.password, "", true, 512.0);
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let mut enabled = self.profile.change_password_enabled;
                if widgets::checkbox(ui, p, &mut enabled, true).changed() {
                    self.profile.change_password_enabled = enabled;
                }
                widgets::label(ui, p, "Change Password");
            });
            if self.profile.change_password_enabled {
                widgets::field_label(ui, p, "New Password");
                widgets::text_input(ui, p, &mut self.profile.change_password, "", true, 512.0);
                widgets::field_label(ui, p, "Confirm new Password");
                widgets::text_input(ui, p, &mut self.profile.confirm_password, "", true, 512.0);
            }
            let current_len_ok =
                self.profile.password.is_empty() || self.profile.password.chars().count() >= 6;
            let change_ok = !self.profile.change_password_enabled
                || (self.profile.change_password.chars().count() > 5
                    && self.profile.change_password == self.profile.confirm_password
                    && self.profile.change_password != self.profile.password);
            let form_ok = current_len_ok
                && change_ok
                && untamo_core::domain::is_valid_email(self.profile.email.trim());
            ui.add_space(24.0);
            widgets::modal_actions(ui, |ui| {
                let save = ui.add_enabled_ui(form_ok, |ui| {
                    widgets::button(ui, p, "Save", ButtonVariant::Success, ButtonSize::Md)
                });
                if save.inner.clicked() {
                    self.spawn_edit_profile_ui();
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
            self.profile.open = false;
        }
    }

    pub(crate) fn show_server_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.show_server {
            return;
        }
        let outcome = widgets::modal(ctx, p, "server-modal", 512.0, 260.0, |ui| {
            let mut close = widgets::modal_header(ui, p, "Set Server Address", 18.0);
            ui.add_space(8.0);
            ui.label(
                RichText::new("Address")
                    .font(theme::regular_font(16.0))
                    .color(p.muted_text()),
            );
            let mut test_clicked = false;
            ui.horizontal(|ui| {
                let test_text_w = ui
                    .painter()
                    .layout_no_wrap(
                        "Test".to_owned(),
                        theme::semibold_font(14.0),
                        p.base_content,
                    )
                    .size()
                    .x;
                let test_width = test_text_w + 34.0;
                let input_width = (ui.available_width() - test_width - 8.0).max(120.0);
                widgets::text_input(
                    ui,
                    p,
                    &mut self.server.address,
                    "http://localhost:3001",
                    false,
                    input_width,
                );
                let test = ui.add_enabled_ui(!self.server.testing, |ui| {
                    widgets::button(ui, p, "Test", ButtonVariant::Neutral, ButtonSize::Md)
                });
                if test.inner.clicked() {
                    test_clicked = true;
                }
            });
            if test_clicked {
                let address = self.server.address.trim().trim_end_matches('/').to_owned();
                self.spawn_ping_ui(address);
            }
            ui.add_space(24.0);
            widgets::modal_actions(ui, |ui| {
                if widgets::button(ui, p, "Apply", ButtonVariant::Error, ButtonSize::Sm).clicked() {
                    let address = self.server.address.trim().trim_end_matches('/').to_owned();
                    if !address.is_empty() {
                        self.state.set_address(address.clone());
                        self.api.set_base(address);
                        if self.state.token.is_empty() {
                            self.session = SessionStatus::NotValid;
                        }
                        self.save();
                    }
                    close = true;
                }
                if widgets::button(ui, p, "Cancel", ButtonVariant::Outline, ButtonSize::Sm)
                    .clicked()
                {
                    close = true;
                }
            });
            close
        });
        if outcome.close || outcome.inner {
            self.show_server = false;
        }
    }

    pub(crate) fn show_about_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.user_menu.show_about {
            return;
        }
        let outcome = widgets::modal(ctx, p, "about-modal", 512.0, 220.0, |ui| {
            let mut close = widgets::modal_header(ui, p, "About Untamo", 18.0);
            ui.label(
                RichText::new("This project aims to implement a cross device alarm clock with synchronization capabilities.")
                    .font(theme::regular_font(15.0))
                    .color(p.base_content),
            );
            ui.add_space(24.0);
            widgets::modal_actions(ui, |ui| {
                if widgets::button(ui, p, "OK", ButtonVariant::Primary, ButtonSize::Md).clicked() {
                    close = true;
                }
            });
            close
        });
        if outcome.close || outcome.inner {
            self.user_menu.show_about = false;
        }
    }

    pub(crate) fn show_logout_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.user_menu.show_logout {
            return;
        }
        let outcome = widgets::modal(ctx, p, "logout-modal", 384.0, 200.0, |ui| {
            let mut close = false;
            widgets::heading(ui, p, "Log Out?", 18.0);
            ui.label(
                RichText::new("Are you sure?")
                    .font(theme::regular_font(15.0))
                    .color(p.base_content),
            );
            ui.add_space(24.0);
            widgets::modal_actions(ui, |ui| {
                if widgets::button(ui, p, "OK", ButtonVariant::Error, ButtonSize::Md).clicked() {
                    self.user_menu.show_logout = false;
                    self.spawn_logout_ui();
                    self.logout_local(ctx, false);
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
            self.user_menu.show_logout = false;
        }
    }

    pub(crate) fn show_clear_settings_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.user_menu.show_clear_settings {
            return;
        }
        let outcome = widgets::modal(ctx, p, "clear-settings-modal", 384.0, 220.0, |ui| {
            let mut close = false;
            widgets::heading(ui, p, "Clear settings and Log Out", 18.0);
            ui.label(
                RichText::new("Are you sure?")
                    .font(theme::regular_font(15.0))
                    .color(p.base_content),
            );
            ui.add_space(24.0);
            widgets::modal_actions(ui, |ui| {
                if widgets::button(ui, p, "OK", ButtonVariant::Error, ButtonSize::Md).clicked() {
                    self.user_menu.show_clear_settings = false;
                    self.spawn_logout_ui();
                    self.stop_ws();
                    self.reset_push_on_session_end();
                    self.state = untamo_core::PersistedState::default();
                    self.api = untamo_core::ApiClient::new(self.state.address.clone());
                    self.session = SessionStatus::NotValid;
                    self.settings.show = false;
                    self.route = Route::Login;
                    self.history.clear();
                    self.login = Default::default();
                    self.register = Default::default();
                    self.activated_reset();
                    self.toasts.clear();
                    let new_light = self.light(ctx);
                    self.state.is_light = new_light;
                    theme::apply_theme(ctx, new_light);
                    self.applied_light = Some(new_light);
                    self.save();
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
            self.user_menu.show_clear_settings = false;
        }
    }

    fn activated_reset(&mut self) {
        self.activate = Default::default();
    }

    pub(crate) fn show_change_colors_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.user_menu.show_change_colors {
            return;
        }
        let outcome = widgets::modal(ctx, p, "change-colors-modal", 384.0, 220.0, |ui| {
            let mut close = widgets::modal_header(ui, p, "Color Mode Change", 18.0);
            ui.label(
                RichText::new("Do you want to change the alarm colors?")
                    .font(theme::regular_font(15.0))
                    .color(p.base_content),
            );
            ui.add_space(24.0);
            widgets::modal_actions(ui, |ui| {
                if widgets::button(ui, p, "Default", ButtonVariant::Success, ButtonSize::Md)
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
                if widgets::button(ui, p, "Load Theme", ButtonVariant::Primary, ButtonSize::Md)
                    .clicked()
                {
                    self.colors.open = true;
                    self.colors.colors = self.state.card_colors.clone();
                    self.colors.target = 0; // odd
                    self.colors.show_save = false;
                    self.colors.show_load = false;
                    close = true;
                }
                if widgets::button(ui, p, "Cancel", ButtonVariant::Error, ButtonSize::Md).clicked()
                {
                    close = true;
                }
            });
            close
        });
        if outcome.close || outcome.inner {
            self.user_menu.show_change_colors = false;
        }
    }

    pub(crate) fn show_admin_login_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.user_menu.show_admin_login {
            return;
        }
        let outcome = widgets::modal(ctx, p, "admin-login-modal", 384.0, 250.0, |ui| {
            let mut close = widgets::modal_header(ui, p, "Request admin rights?", 18.0);
            widgets::field_label(ui, p, "Password");
            widgets::text_input(ui, p, &mut self.user_menu.admin_password, "", true, 384.0);
            ui.add_space(24.0);
            widgets::modal_actions(ui, |ui| {
                if widgets::button(ui, p, "Apply", ButtonVariant::Error, ButtonSize::Sm).clicked() {
                    let password = self.user_menu.admin_password.clone();
                    let api = self.api.clone();
                    let events = self.events.clone();
                    self.runtime.spawn(async move {
                        let result = api.admin_login(&password).await;
                        events.send(AppEvent::AdminLogin(result));
                    });
                    self.user_menu.show_admin_login = false;
                    self.user_menu.admin_password.clear();
                    close = true;
                }
                if widgets::button(ui, p, "Cancel", ButtonVariant::Outline, ButtonSize::Sm)
                    .clicked()
                {
                    close = true;
                }
            });
            close
        });
        if outcome.close || outcome.inner {
            self.user_menu.show_admin_login = false;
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
