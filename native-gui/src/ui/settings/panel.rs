use eframe::egui::{self, Layout, RichText, Ui};
use untamo_core::domain::capitalize;
use untamo_core::models::{CloseTask, ColorMode, NotificationType};

use crate::app::UntamoApp;
use crate::ui::icons::Icon;
use crate::ui::theme::{self, Palette};
use crate::ui::widgets::{self, ButtonSize, ButtonVariant};

/// Dropdown labels for the notification preference. Android uses the same
/// persisted `desktop` variant for its native system notification, so present
/// it as "System" there rather than the desktop-specific wording.
fn notification_option_label(kind: &NotificationType) -> String {
    let label = if cfg!(target_os = "android") {
        match kind {
            NotificationType::Desktop => "System",
            NotificationType::Toast => "Toast",
            NotificationType::Both => "Both",
            NotificationType::None => "None",
        }
    } else {
        match kind {
            NotificationType::Desktop => "Desktop",
            NotificationType::Toast => "Toast",
            NotificationType::Both => "Both",
            NotificationType::None => "None",
        }
    };
    label.to_owned()
}

fn slider_with_value(ui: &mut Ui, p: &Palette, value_text: &str, add_slider: impl FnOnce(&mut Ui)) {
    let total_width = ui.available_width();
    let value_width = 64.0_f32.min(total_width * 0.4);
    let gap = 12.0;
    let slider_width = (total_width - value_width - gap).max(80.0);
    ui.allocate_ui_with_layout(
        egui::vec2(total_width, 24.0),
        Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_width(total_width);
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.allocate_ui_with_layout(
                egui::vec2(slider_width, 24.0),
                Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_width(slider_width);
                    add_slider(ui);
                },
            );
            ui.allocate_ui_with_layout(
                egui::vec2(total_width - slider_width, 24.0),
                Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.set_width(total_width - slider_width);
                    ui.label(
                        RichText::new(value_text)
                            .font(theme::regular_font(13.0))
                            .color(p.muted_text()),
                    );
                },
            );
        },
    );
}

fn setting_row(ui: &mut Ui, p: &Palette, size: u8, label: &str, add: impl FnOnce(&mut Ui)) {
    let (row_height, label_width, font_size, pad) = match size {
        0 => (22.0, 190.0, 13.0, 2.0),
        1 => (28.0, 210.0, 15.0, 4.0),
        _ => (36.0, 230.0, 16.0, 7.0),
    };
    let stacked = ui.available_width() < 420.0;
    ui.add_space(pad);
    if stacked {
        ui.label(
            RichText::new(label)
                .font(theme::regular_font(font_size))
                .color(p.base_content),
        );
        ui.add_space(3.0);
        add(ui);
    } else {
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
    }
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
        if !self.settings.show || self.user_menu.show_change_colors {
            return;
        }
        #[cfg(target_os = "android")]
        {
            let now = chrono::Local::now().timestamp_millis();
            if now - self.settings.last_permission_poll_ms >= 750 {
                self.settings.last_permission_poll_ms = now;
                crate::platform::android_request_permission_status();
            }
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
        let current_dialog_size = self.settings.dialog_size;
        let mut next_dialog_size = current_dialog_size;
        let outcome = widgets::modal_with_header_actions(
            ctx,
            p,
            "settings-modal",
            "Settings",
            512.0,
            620.0,
            |ui| {
                if ui
                    .add_enabled_ui(current_dialog_size < max_size, |ui| {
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
                    next_dialog_size = (current_dialog_size + 1).min(max_size);
                }
                if ui
                    .add_enabled_ui(current_dialog_size > 0, |ui| {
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
                    next_dialog_size = current_dialog_size.saturating_sub(1);
                }
            },
            |ui| {
                if self.session == untamo_core::models::SessionStatus::Guest {
                    setting_row(ui, p, dialog_size, "Account", |ui| {
                        ui.label(
                            RichText::new("Local only - sign in to sync")
                                .font(theme::regular_font(12.0))
                                .color(p.muted_text()),
                        );
                        if widgets::button(ui, p, "Sign in", ButtonVariant::Primary, ButtonSize::Sm)
                            .clicked()
                        {
                            self.settings.show = false;
                            self.user_menu.show_guest_login_confirm = true;
                        }
                    });
                }
                setting_row(ui, p, dialog_size, "Color Mode", |ui| {
                    let current = self.state.theme;
                    if let Some(mode) = widgets::radio_group(
                        ui,
                        p,
                        &[
                            (ColorMode::System, "System"),
                            (ColorMode::Light, "Light"),
                            (ColorMode::Dark, "Dark"),
                        ],
                        current,
                        true,
                    ) {
                        self.apply_theme_mode(ctx, mode);
                        self.user_menu.show_change_colors = true;
                        self.user_menu.change_colors_scheme.clear();
                    }
                });

                setting_row(ui, p, dialog_size, "Toolbar Position", |ui| {
                    let top = self.state.nav_bar_top;
                    if let Some(next) =
                        widgets::radio_group(ui, p, &[(true, "Top"), (false, "Bottom")], top, true)
                        && next != top
                    {
                        self.state.set_nav_bar_top(next);
                        self.save();
                    }
                });

                setting_row(ui, p, dialog_size, "Panel Size", |ui| {
                    let mut value = self.state.height as f32;
                    let value_text = format!("{} px", self.state.height);
                    slider_with_value(ui, p, &value_text, |ui| {
                        if widgets::slider_f32(
                            ui,
                            p,
                            &mut value,
                            25.0..=80.0,
                            Some(1.0),
                            true,
                            "Panel Size",
                        )
                        .changed()
                        {
                            self.state.set_panel_size(value.round() as i64);
                            self.save();
                        }
                    });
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
                    if let Some(next) = widgets::radio_group(
                        ui,
                        p,
                        &[(true, "24 h"), (false, "12 h")],
                        clock24,
                        true,
                    ) && next != clock24
                    {
                        self.state.clock24 = next;
                        self.save();
                    }
                });

                setting_row(ui, p, dialog_size, "Press time for snooze (ms)", |ui| {
                    let mut value = self.state.snooze_press as f32;
                    let value_text = format!("{} ms", self.state.snooze_press);
                    slider_with_value(ui, p, &value_text, |ui| {
                        if widgets::slider_f32(
                            ui,
                            p,
                            &mut value,
                            3.0..=800.0,
                            Some(1.0),
                            true,
                            "Press time for snooze (ms)",
                        )
                        .changed()
                        {
                            self.state.snooze_press = value.round() as i64;
                            self.save();
                        }
                    });
                });

                setting_row(ui, p, dialog_size, "Alarm volume", |ui| {
                    let mut value = self.state.volume.clamp(0.0, 1.0);
                    let value_text = format!("{:.0}%", self.state.volume * 100.0);
                    slider_with_value(ui, p, &value_text, |ui| {
                        if widgets::slider_f32(
                            ui,
                            p,
                            &mut value,
                            0.0..=1.0,
                            Some(0.01),
                            true,
                            "Alarm volume",
                        )
                        .changed()
                        {
                            self.state.volume = value;
                            self.save();
                        }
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
                        "Close Task",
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
                        notification_option_label,
                        180.0,
                        "Notification",
                    ) {
                        self.state.notification_type = value;
                        self.save();
                        if matches!(value, NotificationType::Desktop | NotificationType::Both) {
                            crate::platform::request_notification_permission();
                        }
                    }
                });

                #[cfg(target_os = "android")]
                {
                    self.show_android_permission_section(ui, p, dialog_size);
                }
                if crate::platform::push_supported()
                    && self.session == untamo_core::models::SessionStatus::Valid
                {
                    self.show_push_settings_section(ui, p);
                }

                ui.add_space(6.0);
                ui.label(
                RichText::new("Color Mode changes can be reverted by loading a saved theme or choosing Default.")
                    .font(theme::regular_font(12.0))
                    .color(p.muted_text()),
            );
            },
        );
        self.settings.dialog_size = next_dialog_size;
        if outcome.close {
            self.settings.show = false;
        }
    }

    #[cfg(target_os = "android")]
    fn show_android_permission_section(&mut self, ui: &mut Ui, p: &Palette, dialog_size: u8) {
        let status = crate::platform::android_permission_status();
        setting_row(
            ui,
            p,
            dialog_size,
            "Notification permission",
            |ui| match status.as_ref() {
                None => {
                    ui.label(
                        RichText::new("Checking…")
                            .font(theme::regular_font(14.0))
                            .color(p.muted_text()),
                    );
                }
                Some(status) if status.notifications_allowed => {
                    ui.label(
                        RichText::new("Allowed")
                            .font(theme::regular_font(14.0))
                            .color(p.success),
                    );
                }
                Some(_) => {
                    ui.label(
                        RichText::new("Blocked")
                            .font(theme::regular_font(14.0))
                            .color(p.error),
                    );
                    if widgets::button(ui, p, "Allow", ButtonVariant::Primary, ButtonSize::Xs)
                        .clicked()
                    {
                        crate::platform::request_notification_permission();
                    }
                }
            },
        );
        setting_row(
            ui,
            p,
            dialog_size,
            "Full-screen alarms",
            |ui| match status.as_ref() {
                None => {
                    ui.label(
                        RichText::new("Checking…")
                            .font(theme::regular_font(14.0))
                            .color(p.muted_text()),
                    );
                }
                Some(status) if status.full_screen_allowed => {
                    ui.label(
                        RichText::new("Allowed")
                            .font(theme::regular_font(14.0))
                            .color(p.success),
                    );
                }
                Some(_) => {
                    ui.label(
                        RichText::new("Not allowed")
                            .font(theme::regular_font(14.0))
                            .color(p.error),
                    );
                    if widgets::button(ui, p, "Allow", ButtonVariant::Primary, ButtonSize::Xs)
                        .clicked()
                    {
                        crate::platform::android_open_full_screen_intent_settings();
                    }
                }
            },
        );
        setting_row(ui, p, dialog_size, "Exact alarms", |ui| {
            match status.as_ref() {
                None => {
                    ui.label(
                        RichText::new("Checking…")
                            .font(theme::regular_font(14.0))
                            .color(p.muted_text()),
                    );
                }
                Some(status) if status.exact_alarm_allowed => {
                    ui.label(
                        RichText::new("Allowed")
                            .font(theme::regular_font(14.0))
                            .color(p.success),
                    );
                }
                Some(_) => {
                    ui.label(
                        RichText::new("Not allowed")
                            .font(theme::regular_font(14.0))
                            .color(p.error),
                    );
                    if widgets::button(ui, p, "Allow", ButtonVariant::Primary, ButtonSize::Xs)
                        .clicked()
                    {
                        crate::platform::android_open_exact_alarm_settings();
                    }
                }
            }
        });
        setting_row(ui, p, dialog_size, "Alarm channel", |ui| {
            match status.as_ref() {
                None => {
                    ui.label(
                        RichText::new("Checking…")
                            .font(theme::regular_font(14.0))
                            .color(p.muted_text()),
                    );
                }
                Some(status) if status.alarm_channel_allowed => {
                    ui.label(
                        RichText::new("High importance")
                            .font(theme::regular_font(14.0))
                            .color(p.success),
                    );
                }
                Some(_) => {
                    ui.label(
                        RichText::new("Limited")
                            .font(theme::regular_font(14.0))
                            .color(p.error),
                    );
                    if widgets::button(ui, p, "Open", ButtonVariant::Primary, ButtonSize::Xs)
                        .clicked()
                    {
                        crate::platform::android_open_alarm_channel_settings();
                    }
                }
            }
        });
        setting_row(
            ui,
            p,
            dialog_size,
            "Battery optimization",
            |ui| match status.as_ref() {
                None => {
                    ui.label(
                        RichText::new("Checking…")
                            .font(theme::regular_font(14.0))
                            .color(p.muted_text()),
                    );
                }
                Some(status) if status.battery_unrestricted => {
                    ui.label(
                        RichText::new("Unrestricted")
                            .font(theme::regular_font(14.0))
                            .color(p.success),
                    );
                }
                Some(_) => {
                    ui.label(
                        RichText::new("Optimized")
                            .font(theme::regular_font(14.0))
                            .color(p.warning),
                    );
                    if widgets::button(ui, p, "Allow", ButtonVariant::Primary, ButtonSize::Xs)
                        .clicked()
                    {
                        crate::platform::android_open_battery_optimization_settings();
                    }
                }
            },
        );
        let needs_attention = status.as_ref().is_some_and(|status| {
            !status.notifications_allowed
                || !status.full_screen_allowed
                || !status.exact_alarm_allowed
                || !status.alarm_channel_allowed
                || !status.battery_unrestricted
        });
        if needs_attention {
            ui.label(
                RichText::new(
                    "Allow these permissions, keep the alarm channel at high importance, and disable battery optimization so alarms can ring on time and show over the lock screen.",
                )
                .font(theme::regular_font(12.0))
                .color(p.muted_text()),
            );
            ui.add_space(4.0);
            ui.separator();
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
}
