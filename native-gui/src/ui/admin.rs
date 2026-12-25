use chrono::Local;
use eframe::egui::{self, Align2, Color32, Context, Layout, Margin, Order, RichText, Stroke, Ui};
use untamo_core::models::{AdminUser, OwnerConfig, QuotaSettings, SessionStatus};

use crate::app::UntamoApp;
use crate::ui::icons::Icon;
use crate::ui::state::{AdminConfirm, OwnerTiming, Route};
use crate::ui::theme::{self, Palette};
use crate::ui::widgets::{self, ButtonSize, ButtonVariant};

impl UntamoApp {
    pub(crate) fn show_admin_pop(&mut self, ctx: &Context, p: &Palette) {
        if !self.admin.show_pop {
            return;
        }
        let now = Local::now().timestamp_millis();
        if self.session != SessionStatus::Valid || self.admin.time <= now {
            self.admin.show_pop = false;
            return;
        }
        let nav_height = self.state.height.max(32) as f32;
        let insets = crate::platform::system_insets();
        let (anchor, offset) = if self.state.nav_bar_top {
            (
                Align2::RIGHT_TOP,
                egui::vec2(
                    -70.0 - insets.right.max(0.0),
                    nav_height + insets.top.max(0.0) + 4.0,
                ),
            )
        } else {
            (
                Align2::RIGHT_BOTTOM,
                egui::vec2(
                    -70.0 - insets.right.max(0.0),
                    -(nav_height + insets.bottom.max(0.0) + 4.0),
                ),
            )
        };
        let mut end_session = false;
        egui::Area::new(egui::Id::unique("admin_pop"))
            .order(Order::Foreground)
            .anchor(anchor, offset)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(p.base_100)
                    .stroke(Stroke::new(1.0, p.border()))
                    .corner_radius(8)
                    .inner_margin(Margin::same(14))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 8],
                        blur: 22,
                        spread: 0,
                        color: Color32::from_black_alpha(80),
                    })
                    .show(ui, |ui| {
                        ui.set_width(170.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new("Admin Info")
                                    .font(theme::semibold_font(14.0))
                                    .color(p.base_content),
                            );
                            ui.add_space(8.0);
                            if widgets::button(
                                ui,
                                p,
                                "End Admin Session",
                                ButtonVariant::Default,
                                ButtonSize::Sm,
                            )
                            .clicked()
                            {
                                end_session = true;
                            }
                        });
                    });
            });
        if end_session {
            self.admin.token.clear();
            self.admin.time = 0;
            self.admin.users.clear();
            self.admin.quotas = None;
            self.admin.quotas_loaded = false;
            self.admin.max_alarms_text.clear();
            self.admin.max_devices_text.clear();
            self.admin.max_timers_text.clear();
            self.admin.show_pop = false;
            self.api.set_admin_token("");
            if self.route == Route::Admin || self.route == Route::Owner {
                self.redirect(Route::Alarms);
            }
        }
    }

    pub(crate) fn page_admin(&mut self, ui: &mut Ui, p: &Palette) {
        let now = Local::now().timestamp_millis();
        if self.session != SessionStatus::Valid || self.admin.time <= now {
            self.redirect(Route::Alarms);
            return;
        }
        if !self.admin.users_loaded {
            self.admin.users_loaded = true;
            self.spawn_admin_users();
        }
        if !self.admin.quotas_loaded {
            self.admin.quotas_loaded = true;
            self.spawn_admin_quotas();
        }
        let is_owner = self.state.user.owner;
        let current_email = self.state.user.email.clone();
        ui.vertical_centered(|ui| {
            ui.add_space(8.0);
            let width = ui.available_width().min(760.0);
            ui.allocate_ui_with_layout(
                egui::vec2(width, 0.0),
                Layout::top_down(egui::Align::Center),
                |ui| {
                    ui.set_width(width);
                    let narrow = width < 420.0;
                    if narrow {
                        if widgets::button_full(
                            ui,
                            p,
                            "Update User List",
                            ButtonVariant::Primary,
                            ButtonSize::Md,
                            width,
                        )
                        .clicked()
                        {
                            self.spawn_admin_users();
                        }
                        ui.add_space(8.0);
                        let server = ui.add_enabled_ui(is_owner, |ui| {
                            widgets::button_full(
                                ui,
                                p,
                                "Server Configuration (Owner Only)",
                                ButtonVariant::Default,
                                ButtonSize::Md,
                                width,
                            )
                        });
                        if server.inner.clicked() {
                            self.owner.error = None;
                            self.owner.config = None;
                            self.spawn_owner_config();
                            self.navigate(Route::Owner);
                        }
                    } else {
                        if widgets::button(
                            ui,
                            p,
                            "Update User List",
                            ButtonVariant::Primary,
                            ButtonSize::Md,
                        )
                        .clicked()
                        {
                            self.spawn_admin_users();
                        }
                        let server = ui.add_enabled_ui(is_owner, |ui| {
                            widgets::button(
                                ui,
                                p,
                                "Server Configuration (Owner Only)",
                                ButtonVariant::Default,
                                ButtonSize::Md,
                            )
                        });
                        if server.inner.clicked() {
                            self.owner.error = None;
                            self.owner.config = None;
                            self.spawn_owner_config();
                            self.navigate(Route::Owner);
                        }
                    }
                    ui.add_space(10.0);

                    let mut quota_save: Option<QuotaSettings> = None;
                    if self.admin.quotas.is_some() {
                        widgets::card(ui, p, width, |ui| {
                            widgets::label_bold(ui, p, "Per-User Quotas");
                            ui.add_space(6.0);
                            let row_width = ui.available_width();
                            let field_width = if row_width < 360.0 {
                                row_width
                            } else {
                                ((row_width - 16.0) / 3.0).max(90.0)
                            };
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                for (label, value) in [
                                    ("Max alarms", &mut self.admin.max_alarms_text),
                                    ("Max devices", &mut self.admin.max_devices_text),
                                    ("Max timers", &mut self.admin.max_timers_text),
                                ] {
                                    ui.vertical(|ui| {
                                        ui.set_width(field_width);
                                        widgets::field_label(ui, p, label);
                                        widgets::text_input(
                                            ui,
                                            p,
                                            value,
                                            "",
                                            false,
                                            field_width,
                                            label,
                                        );
                                    });
                                }
                            });
                            ui.add_space(6.0);
                            if widgets::button(
                                ui,
                                p,
                                "Save Quotas",
                                ButtonVariant::Primary,
                                ButtonSize::Sm,
                            )
                            .clicked()
                            {
                                let parse = |value: &str| value.trim().parse::<u32>().unwrap_or(0);
                                quota_save = Some(QuotaSettings {
                                    max_alarms_per_user: parse(&self.admin.max_alarms_text),
                                    max_devices_per_user: parse(&self.admin.max_devices_text),
                                    max_timers_per_user: parse(&self.admin.max_timers_text),
                                });
                            }
                        });
                        ui.add_space(8.0);
                    }
                    if let Some(quotas) = quota_save {
                        self.spawn_admin_quota_save(quotas);
                    }

                    let mut pending: Option<AdminConfirm> = None;
                    for user in self.admin.users.clone() {
                        let is_current = user.email == current_email;
                        let locked = user.owner || is_current;
                        widgets::card(ui, p, width, |ui| {
                            let card_inner = ui.available_width();
                            if card_inner < 520.0 {
                                ui.label(
                                    RichText::new(format!("ID: {}", user.user))
                                        .font(theme::regular_font(14.0))
                                        .color(p.base_content),
                                );
                                ui.add_space(2.0);
                                ui.label(
                                    RichText::new(format!("Email: {}", user.email))
                                        .font(theme::regular_font(14.0))
                                        .color(p.base_content),
                                );
                            } else {
                                ui.label(
                                    RichText::new(format!(
                                        "ID: {}    Email: {}",
                                        user.user, user.email
                                    ))
                                    .font(theme::regular_font(14.0))
                                    .color(p.base_content),
                                );
                            }
                            ui.add_space(6.0);
                            let row_width = ui.available_width();
                            if row_width < 320.0 {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    widgets::label_bold(ui, p, "Active:");
                                    let mut active = user.active;
                                    let resp = ui.add_enabled_ui(!locked, |ui| {
                                        widgets::toggle(
                                            ui,
                                            p,
                                            &mut active,
                                            !locked,
                                            &format!("Active for {}", user.email),
                                        )
                                    });
                                    if resp.inner.changed() {
                                        pending =
                                            Some(AdminConfirm::ToggleActive(user.user.clone()));
                                    }
                                });
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    widgets::label_bold(ui, p, "Admin:");
                                    let mut admin = user.admin;
                                    let resp = ui.add_enabled_ui(!locked, |ui| {
                                        widgets::toggle(
                                            ui,
                                            p,
                                            &mut admin,
                                            !locked,
                                            &format!("Admin for {}", user.email),
                                        )
                                    });
                                    if resp.inner.changed() {
                                        pending =
                                            Some(AdminConfirm::ToggleAdmin(user.user.clone()));
                                    }
                                });
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    widgets::label_bold(ui, p, "Delete:");
                                    let del = ui.add_enabled_ui(!locked, |ui| {
                                        widgets::icon_button(
                                            ui,
                                            p,
                                            Icon::Trash2,
                                            ButtonVariant::Error,
                                            ButtonSize::Xs,
                                        )
                                    });
                                    if del.inner.clicked() {
                                        pending = Some(AdminConfirm::Delete(user.user.clone()));
                                    }
                                });
                            } else {
                                let gap = 8.0;
                                let col_width = ((row_width - gap * 2.0) / 3.0).max(72.0);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = gap;
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(col_width, 28.0),
                                        Layout::left_to_right(egui::Align::Center),
                                        |ui| {
                                            ui.set_width(col_width);
                                            widgets::label_bold(ui, p, "Active:");
                                            let mut active = user.active;
                                            let resp = ui.add_enabled_ui(!locked, |ui| {
                                                widgets::toggle(
                                                    ui,
                                                    p,
                                                    &mut active,
                                                    !locked,
                                                    &format!("Active for {}", user.email),
                                                )
                                            });
                                            if resp.inner.changed() {
                                                pending = Some(AdminConfirm::ToggleActive(
                                                    user.user.clone(),
                                                ));
                                            }
                                        },
                                    );
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(col_width, 28.0),
                                        Layout::left_to_right(egui::Align::Center),
                                        |ui| {
                                            ui.set_width(col_width);
                                            widgets::label_bold(ui, p, "Admin:");
                                            let mut admin = user.admin;
                                            let resp = ui.add_enabled_ui(!locked, |ui| {
                                                widgets::toggle(
                                                    ui,
                                                    p,
                                                    &mut admin,
                                                    !locked,
                                                    &format!("Admin for {}", user.email),
                                                )
                                            });
                                            if resp.inner.changed() {
                                                pending = Some(AdminConfirm::ToggleAdmin(
                                                    user.user.clone(),
                                                ));
                                            }
                                        },
                                    );
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(col_width, 28.0),
                                        Layout::left_to_right(egui::Align::Center),
                                        |ui| {
                                            ui.set_width(col_width);
                                            widgets::label_bold(ui, p, "Delete:");
                                            let del = ui.add_enabled_ui(!locked, |ui| {
                                                widgets::icon_button(
                                                    ui,
                                                    p,
                                                    Icon::Trash2,
                                                    ButtonVariant::Error,
                                                    ButtonSize::Xs,
                                                )
                                            });
                                            if del.inner.clicked() {
                                                pending =
                                                    Some(AdminConfirm::Delete(user.user.clone()));
                                            }
                                        },
                                    );
                                });
                            }
                        });
                        ui.add_space(6.0);
                    }
                    if let Some(confirm) = pending {
                        self.admin.confirm = Some(confirm);
                    }
                },
            );
        });
        self.show_admin_confirm_modal(ui.ctx(), p);
    }

    fn show_admin_confirm_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(confirm) = self.admin.confirm.clone() else {
            return;
        };
        let (_title, message, button_label) = match &confirm {
            AdminConfirm::Delete(_) => (
                "Delete?",
                "Delete user? User information will be erased.",
                "Delete user",
            ),
            AdminConfirm::ToggleAdmin(_) => (
                "Admin Status",
                "Admin status of the user will be changed",
                "Change Admin Status",
            ),
            AdminConfirm::ToggleActive(_) => (
                "Activity Status",
                "Activity status of the user will be changed. Current sessions will be erased if accepted and activity is turned OFF",
                "Change Activity Status",
            ),
        };
        let title = match &confirm {
            AdminConfirm::Delete(_) => "Delete?",
            AdminConfirm::ToggleAdmin(_) => "Admin Status",
            AdminConfirm::ToggleActive(_) => "Activity Status",
        };
        let outcome = widgets::modal(ctx, p, "admin-confirm", title, 384.0, 240.0, |ui| {
            let mut close = false;
            ui.label(
                RichText::new(message)
                    .font(theme::regular_font(15.0))
                    .color(p.base_content),
            );
            ui.add_space(24.0);
            widgets::modal_actions(ui, |ui| {
                if widgets::button(ui, p, button_label, ButtonVariant::Error, ButtonSize::Md)
                    .clicked()
                {
                    let action = confirm.clone();
                    self.admin.confirm = None;
                    self.spawn_admin_action(action);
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
            self.admin.confirm = None;
        }
    }

    pub(crate) fn page_owner(&mut self, ui: &mut Ui, p: &Palette) {
        let now = Local::now().timestamp_millis();
        if self.session != SessionStatus::Valid || self.admin.time <= now || !self.state.user.owner
        {
            self.redirect(Route::Admin);
            return;
        }
        if self.owner.config.is_none() && self.owner.error.is_none() {
            self.spawn_owner_config();
        }
        ui.vertical_centered(|ui| {
            ui.add_space(8.0);
            let width = ui.available_width().min(760.0);
            let narrow = width < 420.0;
            ui.allocate_ui_with_layout(
                egui::vec2(width, 0.0),
                Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(width);
                    widgets::heading(ui, p, "Server Configuration", 20.0);
                    ui.add_space(8.0);
                    if let Some(error) = self.owner.error.clone() {
                        ui.label(
                            RichText::new(format!("Failed to load owner configuration: {error}"))
                                .font(theme::regular_font(14.0))
                                .color(p.error),
                        );
                        if widgets::button(ui, p, "Retry", ButtonVariant::Primary, ButtonSize::Sm)
                            .clicked()
                        {
                            self.owner.error = None;
                            self.spawn_owner_config();
                        }
                        return;
                    }
                    let Some(mut config) = self.owner.config.clone() else {
                        ui.add(egui::Spinner::new());
                        return;
                    };
                    if self.owner.port_text.is_empty() {
                        self.owner.port_text = config.email_port.to_string();
                    }

                    let db_is_remote = config.database_type == "turso-remote";
                    let db_type_label = if db_is_remote {
                        "Turso (networked)"
                    } else {
                        "Turso (local)"
                    };

                    // Owner identity
                    widgets::card_frame(p).show(ui, |ui| {
                        ui.set_width((width - 32.0).max(120.0));
                        widgets::field_label(ui, p, "Owner ID");
                        owner_secret_field(
                            ui,
                            p,
                            &mut config.owner_id,
                            &mut self.owner.show_owner_id,
                            "Owner ID",
                        );
                    });
                    ui.add_space(8.0);

                    // Database configuration
                    widgets::card_frame(p).show(ui, |ui| {
                        ui.set_width((width - 32.0).max(120.0));
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            widgets::label_bold(ui, p, "Turso Database");
                            ui.label(
                                RichText::new(db_type_label)
                                    .font(theme::regular_font(13.0))
                                    .color(p.primary),
                            );
                        });
                        ui.add_space(4.0);
                        widgets::field_label(
                            ui,
                            p,
                            if db_is_remote {
                                "Database URL"
                            } else {
                                "Database Path"
                            },
                        );
                        owner_read_only_value(ui, p, &config.database_path);
                        if db_is_remote {
                            widgets::field_label(ui, p, "Auth Token");
                            owner_read_only_value(
                                ui,
                                p,
                                if config.database_auth_configured {
                                    "Configured"
                                } else {
                                    "Not configured"
                                },
                            );
                        } else {
                            widgets::small(
                                ui,
                                p,
                                "Embedded Turso database stored locally. No auth token is required.",
                            );
                        }
                        widgets::small(
                            ui,
                            p,
                            "Configured by the server environment (TURSO_DATABASE_URL / TURSO_AUTH_TOKEN).",
                        );
                    });
                    ui.add_space(8.0);

                    // Email configuration
                    widgets::card_frame(p).show(ui, |ui| {
                        ui.set_width((width - 32.0).max(120.0));
                        widgets::field_label(ui, p, "Email Address");
                        owner_field(ui, p, &mut config.email, false, "Email Address");
                        widgets::field_label(ui, p, "Identity");
                        owner_field(ui, p, &mut config.email_identity, false, "Identity");
                        let field_total = ui.available_width();
                        if field_total < 420.0 {
                            widgets::field_label(ui, p, "Server");
                            owner_field(ui, p, &mut config.email_server, false, "Server");
                            widgets::field_label(ui, p, "Port");
                            owner_port_field(
                                ui,
                                p,
                                &mut config.email_port,
                                &mut self.owner.port_text,
                                "Port",
                            );
                        } else {
                            let gap = 12.0;
                            let port_width = 110.0;
                            let server_width = (field_total - port_width - gap).max(120.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = gap;
                                ui.allocate_ui_with_layout(
                                    egui::vec2(server_width, 0.0),
                                    Layout::top_down(egui::Align::Min),
                                    |ui| {
                                        ui.set_width(server_width);
                                        widgets::field_label(ui, p, "Server");
                                        owner_field(
                                            ui,
                                            p,
                                            &mut config.email_server,
                                            false,
                                            "Server",
                                        );
                                    },
                                );
                                ui.allocate_ui_with_layout(
                                    egui::vec2(port_width, 0.0),
                                    Layout::top_down(egui::Align::Min),
                                    |ui| {
                                        ui.set_width(port_width);
                                        widgets::field_label(ui, p, "Port");
                                        owner_port_field(
                                            ui,
                                            p,
                                            &mut config.email_port,
                                            &mut self.owner.port_text,
                                            "Port",
                                        );
                                    },
                                );
                            });
                        }
                        widgets::field_label(ui, p, "Email Password");
                        owner_secret_field(
                            ui,
                            p,
                            &mut config.password,
                            &mut self.owner.show_password_email,
                            "Email Password",
                        );
                        ui.add_space(4.0);
                        if narrow {
                            owner_toggle_line(
                                ui,
                                p,
                                "PlainAuth",
                                &mut config.email_plain_auth,
                                true,
                            );
                            owner_toggle_line(
                                ui,
                                p,
                                "Activate Automatically",
                                &mut config.activate_auto,
                                true,
                            );
                            let activate_auto = config.activate_auto;
                            owner_toggle_line(
                                ui,
                                p,
                                "Email Activation",
                                &mut config.activate_email,
                                !activate_auto,
                            );
                        } else {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 16.0;
                                ui.vertical(|ui| {
                                    widgets::toggle(
                                        ui,
                                        p,
                                        &mut config.email_plain_auth,
                                        true,
                                        "PlainAuth",
                                    )
                                    .changed();
                                    ui.label(
                                        RichText::new("PlainAuth")
                                            .font(theme::regular_font(13.0))
                                            .color(p.base_content),
                                    );
                                });
                                ui.vertical(|ui| {
                                    let _ = widgets::toggle(
                                        ui,
                                        p,
                                        &mut config.activate_auto,
                                        true,
                                        "Activate Automatically",
                                    );
                                    ui.label(
                                        RichText::new("Activate Automatically")
                                            .font(theme::regular_font(13.0))
                                            .color(p.base_content),
                                    );
                                });
                                ui.vertical(|ui| {
                                    let activate_auto = config.activate_auto;
                                    let resp = ui.add_enabled_ui(!activate_auto, |ui| {
                                        let mut v = config.activate_email;
                                        let r = widgets::toggle(
                                            ui,
                                            p,
                                            &mut v,
                                            !activate_auto,
                                            "Email Activation",
                                        );
                                        config.activate_email = v;
                                        r
                                    });
                                    let _ = resp;
                                    ui.label(
                                        RichText::new("Email Activation")
                                            .font(theme::regular_font(13.0))
                                            .color(p.base_content),
                                    );
                                });
                            });
                        }
                        widgets::small(ui, p, "SMTP configuration");
                    });
                    ui.add_space(8.0);

                    // Session length
                    widgets::card_frame(p).show(ui, |ui| {
                        ui.set_width((width - 32.0).max(120.0));
                        widgets::label_bold(ui, p, "Session Length");
                        owner_timing_grid(ui, p, &mut self.owner.timing);
                    });
                    ui.add_space(10.0);
                    if let Ok(port) = self.owner.port_text.trim().parse::<u16>()
                        && port <= 9000
                    {
                        config.email_port = port;
                    }
                    config.session_length = self.owner.timing.to_ms();
                    let mut apply = false;
                    let mut cancel = false;
                    if narrow {
                        apply = widgets::button_full(
                            ui,
                            p,
                            "Apply",
                            ButtonVariant::Primary,
                            ButtonSize::Md,
                            width,
                        )
                        .clicked();
                        ui.add_space(8.0);
                        cancel = widgets::button_full(
                            ui,
                            p,
                            "Cancel",
                            ButtonVariant::Outline,
                            ButtonSize::Md,
                            width,
                        )
                        .clicked();
                    } else {
                        ui.horizontal(|ui| {
                            if widgets::button(
                                ui,
                                p,
                                "Apply",
                                ButtonVariant::Primary,
                                ButtonSize::Md,
                            )
                            .clicked()
                            {
                                apply = true;
                            }
                            if widgets::button(
                                ui,
                                p,
                                "Cancel",
                                ButtonVariant::Outline,
                                ButtonSize::Md,
                            )
                            .clicked()
                            {
                                cancel = true;
                            }
                        });
                    }
                    if apply {
                        self.owner.config = Some(config.clone());
                        self.spawn_owner_save(config);
                    }
                    if cancel {
                        self.owner.config = None;
                        self.redirect(Route::Admin);
                    }
                },
            );
        });
    }
}

fn owner_field(ui: &mut Ui, p: &Palette, value: &mut String, password: bool, label: &str) {
    let width = ui.available_width().max(80.0);
    widgets::text_input(ui, p, value, "", password, width, label);
}

fn owner_read_only_value(ui: &mut Ui, p: &Palette, value: &str) {
    let value = if value.trim().is_empty() {
        "—"
    } else {
        value
    };
    ui.label(
        RichText::new(value)
            .font(theme::regular_font(14.0))
            .color(p.muted_text()),
    );
}

fn owner_secret_field(ui: &mut Ui, p: &Palette, value: &mut String, show: &mut bool, label: &str) {
    let total = ui.available_width().max(140.0);
    let gap = 8.0;
    let button_width = 64.0;
    let input_width = (total - button_width - gap).max(80.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        widgets::text_input(ui, p, value, "", !*show, input_width, label);
        if widgets::button(
            ui,
            p,
            if *show { "Hide" } else { "Show" },
            ButtonVariant::Default,
            ButtonSize::Sm,
        )
        .clicked()
        {
            *show = !*show;
        }
    });
}

fn owner_toggle_line(ui: &mut Ui, p: &Palette, label: &str, value: &mut bool, enabled: bool) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.add_enabled_ui(enabled, |ui| {
            let _ = widgets::toggle(ui, p, value, enabled, label);
        });
        ui.label(
            RichText::new(label)
                .font(theme::regular_font(13.0))
                .color(p.base_content),
        );
    });
}

fn owner_port_field(ui: &mut Ui, p: &Palette, port: &mut u16, port_text: &mut String, label: &str) {
    if crate::platform::push_supported() {
        let resp = widgets::text_input(ui, p, port_text, "", false, 120.0, label);
        if resp.changed()
            && let Ok(parsed) = port_text.trim().parse::<u16>()
            && parsed <= 9000
        {
            *port = parsed;
        }
    } else {
        ui.add(egui::DragValue::new(port).range(0..=9000).speed(1.0))
            .accessible_name(label);
    }
}

fn owner_value_box(ui: &mut Ui, p: &Palette, width: f32, text: &str) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 24.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 4.0, p.base_100);
    ui.painter().rect_stroke(
        rect,
        4.0,
        egui::Stroke::new(1.0, p.border()),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        theme::regular_font(14.0),
        p.base_content,
    );
}

fn owner_timing_grid(ui: &mut Ui, p: &Palette, timing: &mut OwnerTiming) {
    let width = ui.available_width().max(120.0);
    let cols = if width < 340.0 {
        2
    } else if width < 520.0 {
        3
    } else {
        5
    };
    let gap = 8.0;
    let cell_width = ((width - gap * (cols as f32 - 1.0)) / cols as f32).max(70.0);
    let OwnerTiming {
        years,
        months,
        days,
        hours,
        minutes,
    } = timing;
    let mut cells: [(&str, &mut i64, i64, i64); 5] = [
        ("Years", years, 0, 100),
        ("Months", months, 0, 11),
        ("Days", days, 0, 30),
        ("Hours", hours, 0, 23),
        ("Minutes", minutes, 0, 59),
    ];
    for chunk in cells.chunks_mut(cols) {
        ui.allocate_ui_with_layout(
            egui::vec2(width, 0.0),
            Layout::left_to_right(egui::Align::Min),
            |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.x = gap;
                for (label, value, min, max) in chunk.iter_mut() {
                    owner_number_cell(ui, p, cell_width, label, value, *min, *max);
                }
            },
        );
    }
}

fn owner_number_cell(
    ui: &mut Ui,
    p: &Palette,
    width: f32,
    label: &str,
    value: &mut i64,
    min: i64,
    max: i64,
) {
    ui.allocate_ui_with_layout(
        egui::vec2(width, 0.0),
        Layout::top_down(egui::Align::Min),
        |ui| {
            ui.set_width(width);
            ui.label(
                RichText::new(label)
                    .font(theme::regular_font(12.0))
                    .color(p.muted_text()),
            );
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if widgets::icon_button(ui, p, Icon::Minus, ButtonVariant::Default, ButtonSize::Xs)
                    .clicked()
                {
                    *value = (*value - 1).max(min);
                }
                let value_width = (width - 56.0).max(32.0);
                if crate::platform::push_supported() {
                    owner_value_box(ui, p, value_width, &value.to_string());
                } else {
                    ui.add_sized(
                        [value_width, 24.0],
                        egui::DragValue::new(value).range(min..=max).speed(1.0),
                    )
                    .accessible_name(label);
                }
                if widgets::icon_button(ui, p, Icon::Plus, ButtonVariant::Default, ButtonSize::Xs)
                    .clicked()
                {
                    *value = (*value + 1).min(max);
                }
            });
        },
    );
}

#[allow(dead_code)]
fn _owner_timing_roundtrip(ms: i64) -> i64 {
    OwnerTiming::from_ms(ms).to_ms()
}

#[allow(dead_code)]
fn _admin_user(_: AdminUser, _: OwnerConfig) {}
