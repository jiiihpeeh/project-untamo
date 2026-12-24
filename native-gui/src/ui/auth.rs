use eframe::egui::{self, Color32, Layout, Margin, RichText, Ui};
use untamo_core::domain::{can_login, can_reset_password, is_valid_email};
use untamo_core::models::SessionStatus;

use crate::app::UntamoApp;
use crate::ui::icons::{self, Icon};
use crate::ui::state::Route;
use crate::ui::theme::{self, Palette};
use crate::ui::widgets::{self, ButtonSize, ButtonVariant};

const LOGIN_STACK_HEIGHT: f32 = 364.0;
const REGISTER_FORM_HEIGHT: f32 = 492.0;
const REGISTER_FEEDBACK_LINE_HEIGHT: f32 = 18.0;

fn centered_top_gap(usable_height: f32, content_height: f32) -> f32 {
    ((usable_height - content_height) * 0.5).max(12.0)
}

fn auth_form<T>(ui: &mut Ui, p: &Palette, width: f32, add: impl FnOnce(&mut Ui) -> T) -> T {
    let frame = egui::Frame::new()
        .fill(p.form_bg())
        .corner_radius(18)
        .inner_margin(Margin::symmetric(20, 20));
    ui.allocate_ui_with_layout(
        egui::vec2(width, 0.0),
        Layout::top_down(egui::Align::Center),
        |ui| {
            ui.set_width(width);
            frame
                .show(ui, |ui| {
                    ui.set_width((width - 40.0).max(100.0));
                    ui.visuals_mut().override_text_color = Some(p.form_text());
                    add(ui)
                })
                .inner
        },
    )
    .inner
}

fn form_label(ui: &mut Ui, p: &Palette, text: &str) {
    ui.label(
        RichText::new(text)
            .font(theme::regular_font(15.0))
            .color(p.form_text().gamma_multiply(0.85)),
    );
}

impl UntamoApp {
    pub(crate) fn page_login(&mut self, ui: &mut Ui, p: &Palette) {
        if self.session == SessionStatus::Validating {
            ui.vertical_centered(|ui| {
                ui.add_space(140.0);
                ui.add(egui::Spinner::new().size(56.0).color(p.primary));
            });
            return;
        }

        let ctx = ui.ctx().clone();
        let viewport = ctx.viewport_rect();
        let content_width = ui.available_width();
        ui.allocate_ui_with_layout(
            egui::vec2(content_width, 0.0),
            Layout::top_down(egui::Align::Center),
            |ui| {
                ui.set_width(content_width);
                ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
                // Center the login form + action group vertically inside the
                // area between the navbar and the bottom of the window. This
                // keeps the layout balanced on any window size while still
                // scrolling cleanly when the viewport is short.
                let nav_height = self.state.height.max(32) as f32;
                let usable_height = (viewport.height() - nav_height - 32.0).max(120.0);
                let top_gap = centered_top_gap(usable_height, LOGIN_STACK_HEIGHT);
                ui.add_space(top_gap);

                let form_width = (ui.available_width() * 0.9).min(500.0);
                let inner_width = (form_width - 24.0).max(100.0);
                let form_frame = egui::Frame::new()
                    .fill(p.form_bg())
                    .corner_radius(18)
                    .inner_margin(Margin {
                        left: 12,
                        right: 12,
                        top: 2,
                        bottom: 12,
                    });
                ui.allocate_ui_with_layout(
                    egui::vec2(form_width, 0.0),
                    Layout::top_down(egui::Align::Center),
                    |ui| {
                        ui.set_width(form_width);
                        form_frame
                            .show(ui, |ui| {
                                ui.set_width(inner_width);
                                ui.visuals_mut().override_text_color = Some(p.form_text());
                                ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
                                ui.with_layout(Layout::top_down(egui::Align::Center), |ui| {
                                    ui.add_space(2.0);
                                    form_label(ui, p, "Email");
                                    ui.add_space(2.0);
                                    widgets::text_input(
                                        ui,
                                        p,
                                        &mut self.login.email,
                                        "",
                                        false,
                                        inner_width,
                                        "Email",
                                    );
                                    ui.add_space(4.0);
                                    form_label(ui, p, "Password");
                                    ui.add_space(2.0);
                                    widgets::text_input(
                                        ui,
                                        p,
                                        &mut self.login.password,
                                        "",
                                        true,
                                        inner_width,
                                        "Password",
                                    );
                                    ui.add_space(4.0);
                                    widgets::divider(ui, p);
                                    ui.add_space(4.0);
                                    let enabled =
                                        can_login(&self.login.email, &self.login.password);
                                    let variant = if p.light {
                                        ButtonVariant::Neutral
                                    } else {
                                        ButtonVariant::Primary
                                    };
                                    let resp = ui.add_enabled_ui(enabled, |ui| {
                                        widgets::button(ui, p, "Log In", variant, ButtonSize::Md)
                                    });
                                    if resp.inner.clicked() {
                                        self.spawn_login();
                                    }
                                    ui.add_space(2.0);
                                });
                            })
                            .inner
                    },
                );

                ui.add_space(14.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(form_width, 0.0),
                    Layout::top_down(egui::Align::Center),
                    |ui| {
                        ui.set_width(form_width);
                        let (divider_rect, _) = ui.allocate_exact_size(
                            egui::vec2(form_width, 18.0),
                            egui::Sense::hover(),
                        );
                        let center = divider_rect.center();
                        let label_galley = ui.painter().layout_no_wrap(
                            "or".to_owned(),
                            theme::regular_font(11.0),
                            p.muted_text(),
                        );
                        let gap = 8.0;
                        let line_y = center.y;
                        let left_end = center.x - label_galley.size().x / 2.0 - gap;
                        let right_start = center.x + label_galley.size().x / 2.0 + gap;
                        let line_color = p.base_300;
                        ui.painter().line_segment(
                            [
                                egui::pos2(divider_rect.left(), line_y),
                                egui::pos2(left_end, line_y),
                            ],
                            egui::Stroke::new(1.0, line_color),
                        );
                        ui.painter().line_segment(
                            [
                                egui::pos2(right_start, line_y),
                                egui::pos2(divider_rect.right(), line_y),
                            ],
                            egui::Stroke::new(1.0, line_color),
                        );
                        ui.painter().galley(
                            egui::pos2(
                                center.x - label_galley.size().x / 2.0,
                                center.y - label_galley.size().y / 2.0,
                            ),
                            label_galley,
                            p.muted_text(),
                        );
                        ui.add_space(2.0);
                        let guest_label = if self.state.guest {
                            "Back to local guest mode"
                        } else {
                            "Continue without an account"
                        };
                        let guest_variant = if self.state.guest {
                            ButtonVariant::Outline
                        } else {
                            ButtonVariant::Default
                        };
                        if widgets::button_full(
                            ui,
                            p,
                            guest_label,
                            guest_variant,
                            ButtonSize::Md,
                            form_width,
                        )
                        .clicked()
                        {
                            self.enter_guest_mode();
                        }
                        ui.add_space(4.0);
                        let (guest_hint, hint_color) = if self.state.guest {
                            (
                                "Signing in erases local guest data and does not import it.",
                                p.warning,
                            )
                        } else {
                            (
                                "Optional local mode for alarms, timers and stopwatch.\nLogging in later erases local guest data; it is not imported.",
                                p.muted_text(),
                            )
                        };
                        ui.label(
                            RichText::new(guest_hint)
                                .font(theme::regular_font(12.0))
                                .color(hint_color),
                        );
                    },
                );

                // Centred action group below the form, mirroring the
                // reference flex column: Forgot/Reset on one spread row,
                // then the stretched resend-activation button.
                ui.add_space(24.0);
                let forgot_label = "Forgot Password?";
                let reset_label = "Reset Password";
                let resend_label = "Didn't receive an activation email?";
                let xs_button_width = |label: &str| -> f32 {
                    let galley = ui.painter().layout_no_wrap(
                        label.to_owned(),
                        theme::semibold_font(11.0),
                        p.base_content,
                    );
                    (galley.size().x + 18.0).max(24.0)
                };
                let forgot_w = xs_button_width(forgot_label);
                let reset_w = xs_button_width(reset_label);
                let resend_w = xs_button_width(resend_label);
                let column_width = (forgot_w + 26.0 + reset_w).max(resend_w);
                let variant = if p.light {
                    ButtonVariant::Neutral
                } else {
                    ButtonVariant::Primary
                };
                ui.allocate_ui_with_layout(
                    egui::vec2(column_width, 0.0),
                    Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(column_width);
                        ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
                        ui.allocate_ui_with_layout(
                            egui::vec2(column_width, 24.0),
                            Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.set_width(column_width);
                                ui.spacing_mut().item_spacing.x = 0.0;
                                if widgets::button(ui, p, forgot_label, variant, ButtonSize::Xs)
                                    .clicked()
                                {
                                    self.forgot.email = self.login.email.clone();
                                    self.show_forgot = true;
                                }
                                let gap = (column_width - forgot_w - reset_w).max(0.0);
                                ui.add_space(gap);
                                if widgets::button(
                                    ui,
                                    p,
                                    reset_label,
                                    ButtonVariant::Warning,
                                    ButtonSize::Xs,
                                )
                                .clicked()
                                {
                                    self.redirect(Route::ResetPassword);
                                }
                            },
                        );
                        ui.add_space(12.0);
                        if widgets::button_full(
                            ui,
                            p,
                            resend_label,
                            ButtonVariant::Success,
                            ButtonSize::Xs,
                            column_width,
                        )
                        .clicked()
                        {
                            self.resend.email = self.login.email.clone();
                            self.show_resend = true;
                        }
                    },
                );

                ui.add_space(10.0);
                let qr_variant = if p.light {
                    ButtonVariant::Neutral
                } else {
                    ButtonVariant::Primary
                };
                let qr_bg = match qr_variant {
                    ButtonVariant::Neutral => p.neutral,
                    _ => p.primary,
                };
                let qr_fg = match qr_variant {
                    ButtonVariant::Neutral => p.neutral_content,
                    _ => p.primary_content,
                };
                let (qr_rect, qr_resp) =
                    ui.allocate_exact_size(egui::vec2(48.0, 48.0), egui::Sense::click());
                qr_resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), "Scan QR code")
                });
                if qr_resp.is_pointer_button_down_on() || qr_resp.hovered() {
                    let factor = if qr_resp.is_pointer_button_down_on() {
                        0.86
                    } else {
                        0.94
                    };
                    ui.painter().rect_filled(
                        qr_rect,
                        egui::CornerRadius::same(4),
                        Color32::from_rgb(
                            (qr_bg.r() as f32 * factor) as u8,
                            (qr_bg.g() as f32 * factor) as u8,
                            (qr_bg.b() as f32 * factor) as u8,
                        ),
                    );
                } else {
                    ui.painter()
                        .rect_filled(qr_rect, egui::CornerRadius::same(4), qr_bg);
                }
                let icon_rect =
                    egui::Rect::from_center_size(qr_rect.center(), egui::Vec2::splat(32.0));
                icons::paint(ui.painter(), ui.ctx(), icon_rect, Icon::QrCode, qr_fg);
                if qr_resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if qr_resp.clicked() {
                    self.open_qr_login();
                }
                ui.add_space(16.0);
            },
        );

        self.show_forgot_modal(&ctx, p);
        self.show_resend_modal(&ctx, p);
    }

    pub(crate) fn page_register(&mut self, ui: &mut Ui, p: &Palette) {
        // Debounced-ish strength check request tracking: the background task
        // adds the 200ms delay and stale results are discarded by seq.
        let check_key = format!(
            "{}\u{1f}{}\u{1f}{}\u{1f}{}",
            self.register.password,
            self.register.email,
            self.register.first_name,
            self.register.last_name
        );
        if check_key != self.register.last_check_key {
            self.register.last_check_key = check_key;
            self.spawn_register_check();
        }

        let ctx = ui.ctx().clone();
        let viewport = ctx.viewport_rect();
        let nav_height = self.state.height.max(32) as f32;
        let usable_height = (viewport.height() - nav_height - 32.0).max(120.0);
        let form_height = REGISTER_FORM_HEIGHT
            + self.register.feedback.len() as f32 * REGISTER_FEEDBACK_LINE_HEIGHT;
        let content_width = ui.available_width();
        ui.allocate_ui_with_layout(
            egui::vec2(content_width, 0.0),
            Layout::top_down(egui::Align::Center),
            |ui| {
                ui.add_space(centered_top_gap(usable_height, form_height));
                let form_width = (ui.available_width() * 0.9).min(500.0);
                auth_form(ui, p, form_width, |ui| {
                    form_label(ui, p, "First name (Optional)");
                    widgets::text_input(
                        ui,
                        p,
                        &mut self.register.first_name,
                        "",
                        false,
                        form_width - 40.0,
                        "First name",
                    );
                    ui.add_space(6.0);
                    form_label(ui, p, "Last name (Optional)");
                    widgets::text_input(
                        ui,
                        p,
                        &mut self.register.last_name,
                        "",
                        false,
                        form_width - 40.0,
                        "Last name",
                    );
                    ui.add_space(6.0);
                    form_label(ui, p, "Email (Required)");
                    widgets::text_input(
                        ui,
                        p,
                        &mut self.register.email,
                        "",
                        false,
                        form_width - 40.0,
                        "Email",
                    );
                    ui.add_space(6.0);
                    form_label(ui, p, "Password");
                    let pass_ok =
                        self.register.password.chars().count() > 5 && self.register.form_pass;
                    ui.horizontal(|ui| {
                        widgets::text_input(
                            ui,
                            p,
                            &mut self.register.password,
                            "",
                            true,
                            form_width - 78.0,
                            "Password",
                        );
                        icons::icon(
                            ui,
                            if pass_ok {
                                Icon::CheckCircle
                            } else {
                                Icon::AlertTriangle
                            },
                            if pass_ok { p.success } else { p.warning },
                            18.0,
                        );
                    });
                    if !self.register.feedback.is_empty() {
                        for feedback in &self.register.feedback {
                            ui.label(
                                RichText::new(feedback)
                                    .font(theme::regular_font(12.0))
                                    .color(p.error),
                            );
                        }
                    }
                    ui.add_space(6.0);
                    form_label(ui, p, "Confirm Password");
                    let match_ok = self.register.password.chars().count() > 5
                        && self.register.password == self.register.confirm_password;
                    ui.horizontal(|ui| {
                        widgets::text_input(
                            ui,
                            p,
                            &mut self.register.confirm_password,
                            "",
                            true,
                            form_width - 78.0,
                            "Confirm Password",
                        );
                        icons::icon(
                            ui,
                            if match_ok {
                                Icon::CheckCircle
                            } else {
                                Icon::Ban
                            },
                            if match_ok { p.success } else { p.error },
                            18.0,
                        );
                    });
                    // Hidden honeypot intentionally not rendered.
                    ui.add_space(12.0);
                    let enabled = pass_ok
                        && match_ok
                        && is_valid_email(self.register.email.trim())
                        && !self.register.password.is_empty();
                    let resp = ui.add_enabled_ui(enabled, |ui| {
                        widgets::button(ui, p, "Register", ButtonVariant::Primary, ButtonSize::Md)
                    });
                    if resp.inner.clicked() {
                        self.spawn_register_ui();
                    }
                    ui.add_space(8.0);
                });
            },
        );
    }

    pub(crate) fn page_activate(&mut self, ui: &mut Ui, p: &Palette) {
        if self.session == SessionStatus::Activate
            && !self.activate.captcha_loaded
            && !self.activate.fetching_captcha
        {
            self.spawn_captcha();
        }
        ui.vertical_centered(|ui| {
            ui.add_space(24.0);
            widgets::heading(ui, p, "Activate", 24.0);
            ui.add_space(12.0);
            let width = ui.available_width().min(440.0);
            ui.allocate_ui_with_layout(
                egui::vec2(width, 0.0),
                Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(width);
                    widgets::field_label(ui, p, "Enter Activation Code");
                    widgets::text_input(
                        ui,
                        p,
                        &mut self.activate.verification,
                        "",
                        false,
                        width,
                        "Enter Activation Code",
                    );
                    if !self.activate.captcha_image.is_empty() {
                        ui.add_space(10.0);
                        widgets::field_label(ui, p, "Enter Captcha");
                        let uri = format!(
                            "bytes://activation-captcha-{}.png",
                            self.activate.captcha_image.len()
                        );
                        ui.add(
                            egui::Image::from_bytes(uri, self.activate.captcha_image.clone())
                                .fit_to_exact_size(egui::vec2(300.0, 100.0)),
                        );
                        ui.add_space(6.0);
                        widgets::text_input(
                            ui,
                            p,
                            &mut self.activate.captcha,
                            "",
                            false,
                            width,
                            "Enter Captcha",
                        );
                        if widgets::button(
                            ui,
                            p,
                            "New code",
                            ButtonVariant::Default,
                            ButtonSize::Sm,
                        )
                        .clicked()
                        {
                            self.activate.captcha_loaded = false;
                            self.activate.captcha.clear();
                            self.activate.captcha_image.clear();
                            self.spawn_captcha();
                        }
                    }
                    ui.add_space(10.0);
                    if widgets::button(ui, p, "Activate", ButtonVariant::Primary, ButtonSize::Md)
                        .clicked()
                    {
                        self.spawn_activate_ui();
                    }
                },
            );
        });
    }

    pub(crate) fn page_reset_password(&mut self, ui: &mut Ui, p: &Palette) {
        let content_width = ui.available_width();
        ui.allocate_ui_with_layout(
            egui::vec2(content_width, 0.0),
            Layout::top_down(egui::Align::Center),
            |ui| {
                ui.add_space((ui.available_height() * 0.12).clamp(30.0, 130.0));
                let form_width = (ui.available_width() * 0.9).min(500.0);
                auth_form(ui, p, form_width, |ui| {
                    form_label(ui, p, "Email");
                    widgets::text_input(
                        ui,
                        p,
                        &mut self.reset.email,
                        "",
                        false,
                        form_width - 40.0,
                        "Email",
                    );
                    ui.add_space(6.0);
                    form_label(ui, p, "Password");
                    widgets::text_input(
                        ui,
                        p,
                        &mut self.reset.password,
                        "",
                        true,
                        form_width - 40.0,
                        "Password",
                    );
                    ui.add_space(4.0);
                    widgets::divider(ui, p);
                    form_label(ui, p, "Confirm Password");
                    widgets::text_input(
                        ui,
                        p,
                        &mut self.reset.confirm_password,
                        "",
                        true,
                        form_width - 40.0,
                        "Confirm Password",
                    );
                    ui.add_space(4.0);
                    widgets::divider(ui, p);
                    form_label(ui, p, "Password Reset Token");
                    widgets::text_input(
                        ui,
                        p,
                        &mut self.reset.token,
                        "",
                        true,
                        form_width - 40.0,
                        "Password Reset Token",
                    );
                    ui.add_space(4.0);
                    widgets::divider(ui, p);
                    let enabled = can_reset_password(
                        self.reset.email.trim(),
                        &self.reset.password,
                        &self.reset.confirm_password,
                        &self.reset.token,
                    );
                    let variant = if p.light {
                        ButtonVariant::Neutral
                    } else {
                        ButtonVariant::Primary
                    };
                    let resp = ui.add_enabled_ui(enabled, |ui| {
                        widgets::button_full(
                            ui,
                            p,
                            "Reset Password",
                            variant,
                            ButtonSize::Md,
                            form_width - 40.0,
                        )
                    });
                    if resp.inner.clicked() {
                        self.spawn_reset_password_ui();
                    }
                    ui.add_space(6.0);
                    let resp = ui.add_enabled_ui(true, |ui| {
                        widgets::button_full(
                            ui,
                            p,
                            "Back to LogIn",
                            variant,
                            ButtonSize::Md,
                            form_width - 40.0,
                        )
                    });
                    if resp.inner.clicked() {
                        self.redirect(Route::Login);
                    }
                    ui.add_space(8.0);
                });
            },
        );
    }

    pub(crate) fn show_forgot_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.show_forgot {
            return;
        }
        let outcome = widgets::modal(
            ctx,
            p,
            "forgot-password",
            "Reset Password",
            512.0,
            400.0,
            |ui| {
                let mut close = false;
                ui.label(
                    RichText::new("Enter your email address to reset your password.")
                        .font(theme::regular_font(14.0))
                        .color(p.base_content),
                );
                ui.add_space(6.0);
                widgets::text_input(ui, p, &mut self.forgot.email, "", false, 512.0, "Email");
                ui.add_space(24.0);
                ui.horizontal(|ui| {
                    if widgets::button(ui, p, "Cancel", ButtonVariant::Primary, ButtonSize::Md)
                        .clicked()
                    {
                        close = true;
                    }
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if widgets::button(ui, p, "Reset", ButtonVariant::Success, ButtonSize::Md)
                            .clicked()
                        {
                            let email = self.forgot.email.trim().to_owned();
                            self.spawn_forgot_ui(email);
                            close = true;
                        }
                    });
                });
                close
            },
        );
        if outcome.close || outcome.inner {
            self.show_forgot = false;
        }
    }

    pub(crate) fn show_resend_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.show_resend {
            return;
        }
        let outcome = widgets::modal(
            ctx,
            p,
            "resend-activation",
            "Resend Activation",
            512.0,
            400.0,
            |ui| {
                let mut close = false;
                ui.label(
                    RichText::new("Enter your email address to send a new activation code.")
                        .font(theme::regular_font(14.0))
                        .color(p.base_content),
                );
                ui.add_space(6.0);
                widgets::text_input(ui, p, &mut self.resend.email, "", false, 512.0, "Email");
                ui.add_space(24.0);
                ui.horizontal(|ui| {
                    if widgets::button(ui, p, "Cancel", ButtonVariant::Primary, ButtonSize::Md)
                        .clicked()
                    {
                        close = true;
                    }
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if widgets::button(ui, p, "Send", ButtonVariant::Success, ButtonSize::Md)
                            .clicked()
                        {
                            let email = self.resend.email.trim().to_owned();
                            self.spawn_resend_ui(email);
                            close = true;
                        }
                    });
                });
                close
            },
        );
        if outcome.close || outcome.inner {
            self.show_resend = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centered_top_gap_centers_register_form_and_clamps_short_viewports() {
        assert_eq!(centered_top_gap(756.0, REGISTER_FORM_HEIGHT), 132.0);
        assert_eq!(centered_top_gap(400.0, REGISTER_FORM_HEIGHT), 12.0);
        assert_eq!(centered_top_gap(600.0, LOGIN_STACK_HEIGHT), 118.0);
    }
}
