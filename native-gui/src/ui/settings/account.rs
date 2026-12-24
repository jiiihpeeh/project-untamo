use eframe::egui::{self, RichText, Ui};
use untamo_core::models::SessionStatus;

use crate::app::UntamoApp;
use crate::ui::icons::Icon;
use crate::ui::state::{AdminUi, OwnerUi, Route, ToastKind};
use crate::ui::theme::{self, Palette};
use crate::ui::widgets::{self, ButtonSize, ButtonVariant};

impl UntamoApp {
    pub(crate) fn show_user_menu_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.user_menu.show {
            return;
        }
        let guest = self.session == untamo_core::models::SessionStatus::Guest;
        let logged_in = self.session == untamo_core::models::SessionStatus::Valid;
        let is_admin = self.state.user.admin;
        let title = if guest { "Guest Menu" } else { "User Actions" };
        let height = if guest { 280.0 } else { 430.0 };
        let outcome = widgets::modal(ctx, p, "user-menu", title, 320.0, height, |ui| {
            let mut close = false;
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
                if guest {
                    ui.label(
                        RichText::new("Local only - not signed in")
                            .font(theme::semibold_font(14.0))
                            .color(p.base_content),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "Alarms, timers and stopwatch are stored on this device only.",
                        )
                        .font(theme::regular_font(12.0))
                        .color(p.muted_text()),
                    );
                    ui.add_space(12.0);
                    if btn(ui, p, "Log In", ButtonVariant::Primary, true).clicked() {
                        self.user_menu.show = false;
                        self.user_menu.show_guest_login_confirm = true;
                    }
                    if btn(ui, p, "About Untamo", ButtonVariant::Default, true).clicked() {
                        self.user_menu.show = false;
                        self.user_menu.show_about = true;
                    }
                } else {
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
                    if is_admin
                        && btn(ui, p, "Admin Log In", ButtonVariant::Error, logged_in).clicked()
                    {
                        self.user_menu.show = false;
                        self.reset_admin_login();
                        self.user_menu.show_admin_login = true;
                        self.user_menu.admin_focus = true;
                    }
                    if btn(ui, p, "Log Out", ButtonVariant::ErrorOutline, true).clicked() {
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
                }
            });
            close
        });
        if outcome.close || outcome.inner {
            self.user_menu.show = false;
        }
    }

    pub(crate) fn show_guest_login_confirm_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.user_menu.show_guest_login_confirm {
            return;
        }
        let outcome = widgets::modal(
            ctx,
            p,
            "guest-login-confirm",
            "Log In?",
            384.0,
            250.0,
            |ui| {
                let mut close = false;
                ui.label(
                    RichText::new("Logging in will erase all local guest data on this device.")
                        .font(theme::regular_font(15.0))
                        .color(p.base_content),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new(
                        "Your local alarms, timers and saved stopwatch sessions will not be imported into your account.",
                    )
                    .font(theme::regular_font(13.0))
                    .color(p.muted_text()),
                );
                ui.add_space(20.0);
                widgets::modal_actions(ui, |ui| {
                    if widgets::button(
                        ui,
                        p,
                        "Continue to Log In",
                        ButtonVariant::Error,
                        ButtonSize::Md,
                    )
                    .clicked()
                    {
                        self.user_menu.show_guest_login_confirm = false;
                        self.session = untamo_core::models::SessionStatus::NotValid;
                        self.redirect(crate::ui::state::Route::Login);
                        close = true;
                    }
                    if widgets::button(ui, p, "Cancel", ButtonVariant::Outline, ButtonSize::Md)
                        .clicked()
                    {
                        close = true;
                    }
                });
                close
            },
        );
        if outcome.close || outcome.inner {
            self.user_menu.show_guest_login_confirm = false;
        }
    }

    pub(crate) fn show_profile_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.profile.open {
            return;
        }
        let outcome = widgets::modal(
            ctx,
            p,
            "profile-modal",
            "Edit profile",
            512.0,
            600.0,
            |ui| {
                let mut close = false;
                widgets::field_label(ui, p, "Profile name");
                widgets::text_input(
                    ui,
                    p,
                    &mut self.profile.screen_name,
                    "",
                    false,
                    512.0,
                    "Profile name",
                );
                widgets::field_label(ui, p, "First Name");
                widgets::text_input(
                    ui,
                    p,
                    &mut self.profile.first_name,
                    "",
                    false,
                    512.0,
                    "First Name",
                );
                widgets::field_label(ui, p, "Last Name");
                widgets::text_input(
                    ui,
                    p,
                    &mut self.profile.last_name,
                    "",
                    false,
                    512.0,
                    "Last Name",
                );
                widgets::field_label(ui, p, "E-mail");
                widgets::text_input(ui, p, &mut self.profile.email, "", false, 512.0, "E-mail");
                widgets::field_label(ui, p, "Current Password");
                widgets::text_input(
                    ui,
                    p,
                    &mut self.profile.password,
                    "",
                    true,
                    512.0,
                    "Current Password",
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let mut enabled = self.profile.change_password_enabled;
                    if widgets::checkbox(ui, p, &mut enabled, true, "Change Password").changed() {
                        self.profile.change_password_enabled = enabled;
                    }
                    widgets::label(ui, p, "Change Password");
                });
                if self.profile.change_password_enabled {
                    widgets::field_label(ui, p, "New Password");
                    widgets::text_input(
                        ui,
                        p,
                        &mut self.profile.change_password,
                        "",
                        true,
                        512.0,
                        "New Password",
                    );
                    widgets::field_label(ui, p, "Confirm new Password");
                    widgets::text_input(
                        ui,
                        p,
                        &mut self.profile.confirm_password,
                        "",
                        true,
                        512.0,
                        "Confirm new Password",
                    );
                }
                let current_len_ok =
                    self.profile.password.is_empty() || self.profile.password.chars().count() >= 6;
                let needs_current_password = self.profile.email.trim() != self.state.user.email
                    || self.profile.change_password_enabled;
                let change_ok = !self.profile.change_password_enabled
                    || (self.profile.change_password.chars().count() > 5
                        && self.profile.change_password == self.profile.confirm_password
                        && self.profile.change_password != self.profile.password);
                let form_ok = current_len_ok
                    && (!needs_current_password || !self.profile.password.is_empty())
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
            },
        );
        if outcome.close || outcome.inner {
            self.profile.open = false;
        }
    }

    pub(crate) fn show_server_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.show_server {
            return;
        }
        let outcome = widgets::modal(
            ctx,
            p,
            "server-modal",
            "Set Server Address",
            512.0,
            260.0,
            |ui| {
                let mut close = false;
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
                        "Server Address",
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
                    if widgets::button(ui, p, "Apply", ButtonVariant::Error, ButtonSize::Sm)
                        .clicked()
                    {
                        let address = self.server.address.trim().trim_end_matches('/').to_owned();
                        if let Err(error) = self.set_server_address(address) {
                            self.notify(ToastKind::Error, "Server", error);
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
            },
        );
        if outcome.close || outcome.inner {
            self.show_server = false;
        }
    }

    pub(crate) fn show_about_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.user_menu.show_about {
            return;
        }
        let outcome = widgets::modal(ctx, p, "about-modal", "About Untamo", 512.0, 300.0, |ui| {
            let mut close = false;
            ui.label(
                RichText::new("This project aims to implement a cross device alarm clock with synchronization capabilities.")
                    .font(theme::regular_font(15.0))
                    .color(p.base_content),
            );
            ui.add_space(16.0);
            let width = ui.available_width();
            if widgets::button_with_icon(
                ui,
                p,
                Icon::Github,
                "GitHub Repository",
                ButtonVariant::Outline,
                ButtonSize::Sm,
                Some(width),
            )
            .clicked()
            {
                ui.ctx().open_url(egui::OpenUrl::new_tab(
                    "https://github.com/jiiihpeeh/project-untamo",
                ));
            }
            ui.add_space(20.0);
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
        let outcome = widgets::modal(ctx, p, "logout-modal", "Log Out?", 384.0, 200.0, |ui| {
            let mut close = false;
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
        let outcome = widgets::modal(
            ctx,
            p,
            "clear-settings-modal",
            "Clear settings and Log Out",
            384.0,
            220.0,
            |ui| {
                let mut close = false;
                ui.label(
                    RichText::new("Are you sure?")
                        .font(theme::regular_font(15.0))
                        .color(p.base_content),
                );
                ui.add_space(24.0);
                widgets::modal_actions(ui, |ui| {
                    if widgets::button(ui, p, "OK", ButtonVariant::Error, ButtonSize::Md).clicked()
                    {
                        self.user_menu.show_clear_settings = false;
                        if self.session != untamo_core::models::SessionStatus::Guest {
                            self.spawn_logout_ui();
                        }
                        self.stop_ws();
                        self.reset_push_on_session_end();
                        self.bump_auth_generation();
                        self.clear_client_auth();
                        self.state = untamo_core::PersistedState::default();
                        self.api = untamo_core::ApiClient::new(self.state.address.clone());
                        self.admin = AdminUi::default();
                        self.owner = OwnerUi::default();
                        self.session = SessionStatus::NotValid;
                        self.session_offline = false;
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
            },
        );
        if outcome.close || outcome.inner {
            self.user_menu.show_clear_settings = false;
        }
    }

    fn activated_reset(&mut self) {
        self.activate = Default::default();
    }
}
