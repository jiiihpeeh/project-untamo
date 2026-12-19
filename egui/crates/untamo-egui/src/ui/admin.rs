use chrono::Local;
use eframe::egui::{self, Align2, Color32, Context, Layout, Margin, Order, RichText, Stroke, Ui};
use untamo_core::models::{AdminUser, OwnerConfig, SessionStatus};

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
                    ui.add_space(10.0);

                    let mut pending: Option<AdminConfirm> = None;
                    for user in self.admin.users.clone() {
                        let is_current = user.email == current_email;
                        let locked = user.owner || is_current;
                        widgets::card(ui, p, width, |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "ID: {}    Email: {}",
                                    user.user, user.email
                                ))
                                .font(theme::regular_font(14.0))
                                .color(p.base_content),
                            );
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                widgets::label_bold(ui, p, "Active:");
                                let mut active = user.active;
                                let resp = ui.add_enabled_ui(!locked, |ui| {
                                    widgets::toggle(ui, p, &mut active, !locked)
                                });
                                if resp.inner.changed() {
                                    pending = Some(AdminConfirm::ToggleActive(user.user.clone()));
                                }
                                ui.add_space(14.0);
                                widgets::label_bold(ui, p, "Admin:");
                                let mut admin = user.admin;
                                let resp = ui.add_enabled_ui(!locked, |ui| {
                                    widgets::toggle(ui, p, &mut admin, !locked)
                                });
                                if resp.inner.changed() {
                                    pending = Some(AdminConfirm::ToggleAdmin(user.user.clone()));
                                }
                                ui.add_space(14.0);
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
        let outcome = widgets::modal(ctx, p, "admin-confirm", 384.0, 240.0, |ui| {
            let mut close = false;
            widgets::heading(ui, p, title, 18.0);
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
            ui.allocate_ui_with_layout(
                egui::vec2(width, 0.0),
                Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(width);
                    widgets::heading(ui, p, "Database Type: SQLite", 20.0);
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

                    // DB configuration
                    widgets::card_frame(p).show(ui, |ui| {
                        ui.set_width(width - 32.0);
                        widgets::field_label(ui, p, "Owner ID");
                        ui.horizontal(|ui| {
                            widgets::text_input(
                                ui,
                                p,
                                &mut config.owner_id,
                                "",
                                !self.owner.show_owner_id,
                                520.0,
                            );
                            if widgets::button(
                                ui,
                                p,
                                if self.owner.show_owner_id {
                                    "Hide"
                                } else {
                                    "Show"
                                },
                                ButtonVariant::Default,
                                ButtonSize::Sm,
                            )
                            .clicked()
                            {
                                self.owner.show_owner_id = !self.owner.show_owner_id;
                            }
                        });
                        ui.horizontal(|ui| {
                            let _ = widgets::checkbox(ui, p, &mut config.use_custom_uri, true);
                            ui.label(
                                RichText::new("Use Custom URI")
                                    .font(theme::regular_font(14.0))
                                    .color(p.base_content),
                            );
                        });
                        if config.use_custom_uri {
                            widgets::field_label(ui, p, "Custom URI");
                            ui.horizontal(|ui| {
                                widgets::text_input(
                                    ui,
                                    p,
                                    &mut config.custom_uri,
                                    "",
                                    !self.owner.show_custom_uri,
                                    520.0,
                                );
                                if widgets::button(
                                    ui,
                                    p,
                                    if self.owner.show_custom_uri {
                                        "Hide"
                                    } else {
                                        "Show"
                                    },
                                    ButtonVariant::Default,
                                    ButtonSize::Sm,
                                )
                                .clicked()
                                {
                                    self.owner.show_custom_uri = !self.owner.show_custom_uri;
                                }
                            });
                        } else {
                            widgets::field_label(ui, p, "DB base URI");
                            widgets::text_input(ui, p, &mut config.url_db, "", false, 620.0);
                            widgets::field_label(ui, p, "User for DB");
                            widgets::text_input(ui, p, &mut config.user_db, "", false, 620.0);
                            widgets::field_label(ui, p, "Password");
                            ui.horizontal(|ui| {
                                widgets::text_input(
                                    ui,
                                    p,
                                    &mut config.password_db,
                                    "",
                                    !self.owner.show_password_db,
                                    520.0,
                                );
                                if widgets::button(
                                    ui,
                                    p,
                                    if self.owner.show_password_db {
                                        "Hide"
                                    } else {
                                        "Show"
                                    },
                                    ButtonVariant::Default,
                                    ButtonSize::Sm,
                                )
                                .clicked()
                                {
                                    self.owner.show_password_db = !self.owner.show_password_db;
                                }
                            });
                        }
                        widgets::small(ui, p, "DB configuration");
                    });
                    ui.add_space(8.0);

                    // Email configuration
                    widgets::card_frame(p).show(ui, |ui| {
                        ui.set_width(width - 32.0);
                        widgets::field_label(ui, p, "Email Address");
                        widgets::text_input(ui, p, &mut config.email, "", false, 620.0);
                        widgets::field_label(ui, p, "Identity");
                        widgets::text_input(ui, p, &mut config.email_identity, "", false, 620.0);
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                widgets::field_label(ui, p, "Server");
                                widgets::text_input(
                                    ui,
                                    p,
                                    &mut config.email_server,
                                    "",
                                    false,
                                    430.0,
                                );
                            });
                            ui.vertical(|ui| {
                                widgets::field_label(ui, p, "Port");
                                ui.add(
                                    egui::DragValue::new(&mut config.email_port).range(0..=9000),
                                );
                            });
                        });
                        widgets::field_label(ui, p, "Email Password");
                        ui.horizontal(|ui| {
                            widgets::text_input(
                                ui,
                                p,
                                &mut config.password,
                                "",
                                !self.owner.show_password_email,
                                520.0,
                            );
                            if widgets::button(
                                ui,
                                p,
                                if self.owner.show_password_email {
                                    "Hide"
                                } else {
                                    "Show"
                                },
                                ButtonVariant::Default,
                                ButtonSize::Sm,
                            )
                            .clicked()
                            {
                                self.owner.show_password_email = !self.owner.show_password_email;
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                widgets::toggle(ui, p, &mut config.email_plain_auth, true)
                                    .changed();
                                ui.label(
                                    RichText::new("PlainAuth")
                                        .font(theme::regular_font(13.0))
                                        .color(p.base_content),
                                );
                            });
                            ui.add_space(16.0);
                            ui.vertical(|ui| {
                                let _ = widgets::toggle(ui, p, &mut config.activate_auto, true);
                                ui.label(
                                    RichText::new("Activate Automatically")
                                        .font(theme::regular_font(13.0))
                                        .color(p.base_content),
                                );
                            });
                            ui.add_space(16.0);
                            ui.vertical(|ui| {
                                let resp = ui.add_enabled_ui(!config.activate_auto, |ui| {
                                    let mut v = config.activate_email;
                                    let r = widgets::toggle(ui, p, &mut v, !config.activate_auto);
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
                        widgets::small(ui, p, "SMTP configuration");
                    });
                    ui.add_space(8.0);

                    // Session length
                    widgets::card_frame(p).show(ui, |ui| {
                        ui.set_width(width - 32.0);
                        widgets::label_bold(ui, p, "Session Length");
                        ui.horizontal(|ui| {
                            owner_number(ui, p, "Years", &mut self.owner.timing.years, 0, 100);
                            owner_number(ui, p, "Months", &mut self.owner.timing.months, 0, 11);
                            owner_number(ui, p, "Days", &mut self.owner.timing.days, 0, 30);
                            owner_number(ui, p, "Hours", &mut self.owner.timing.hours, 0, 23);
                            owner_number(ui, p, "Minutes", &mut self.owner.timing.minutes, 0, 59);
                        });
                    });
                    ui.add_space(10.0);
                    config.session_length = self.owner.timing.to_ms();
                    ui.horizontal(|ui| {
                        if widgets::button(ui, p, "Apply", ButtonVariant::Primary, ButtonSize::Md)
                            .clicked()
                        {
                            self.owner.config = Some(config.clone());
                            self.spawn_owner_save(config);
                        }
                        if widgets::button(ui, p, "Cancel", ButtonVariant::Outline, ButtonSize::Md)
                            .clicked()
                        {
                            self.owner.config = None;
                            self.redirect(Route::Admin);
                        }
                    });
                },
            );
        });
    }
}

fn owner_number(ui: &mut Ui, p: &Palette, label: &str, value: &mut i64, min: i64, max: i64) {
    ui.vertical(|ui| {
        ui.label(
            RichText::new(label)
                .font(theme::regular_font(12.0))
                .color(p.muted_text()),
        );
        ui.horizontal(|ui| {
            if widgets::icon_button(ui, p, Icon::Minus, ButtonVariant::Default, ButtonSize::Xs)
                .clicked()
            {
                *value = (*value - 1).max(min);
            }
            ui.add(egui::DragValue::new(value).range(min..=max).speed(1.0));
            if widgets::icon_button(ui, p, Icon::Plus, ButtonVariant::Default, ButtonSize::Xs)
                .clicked()
            {
                *value = (*value + 1).min(max);
            }
        });
    });
}

#[allow(dead_code)]
fn _owner_timing_roundtrip(ms: i64) -> i64 {
    OwnerTiming::from_ms(ms).to_ms()
}

#[allow(dead_code)]
fn _admin_user(_: AdminUser, _: OwnerConfig) {}
