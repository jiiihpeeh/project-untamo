use eframe::egui::{self, RichText};

use crate::app::{AppEvent, UntamoApp};
use crate::ui::theme::{self, Palette};
use crate::ui::widgets::{self, ButtonSize, ButtonVariant};

impl UntamoApp {
    pub(crate) fn reset_admin_login(&mut self) {
        self.user_menu.show_admin_login = false;
        self.user_menu.admin_password.clear();
        self.user_menu.admin_error = None;
        self.user_menu.admin_pending = false;
        self.user_menu.admin_focus = false;
        self.user_menu.admin_request_seq = self.user_menu.admin_request_seq.wrapping_add(1);
    }

    pub(crate) fn admin_request_succeeded(&mut self) {
        self.reset_admin_login();
    }

    pub(crate) fn show_admin_login_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.user_menu.show_admin_login {
            return;
        }
        let mut submitted = false;
        let outcome = widgets::modal(
            ctx,
            p,
            "admin-login-modal",
            "Request admin rights?",
            384.0,
            320.0,
            |ui| {
                let mut close = false;
                ui.label(
                    RichText::new(
                        "Enter your current account password to unlock the admin console.",
                    )
                    .font(theme::regular_font(13.0))
                    .color(p.muted_text()),
                );
                ui.add_space(10.0);
                widgets::field_label(ui, p, "Password");
                let field = widgets::text_input(
                    ui,
                    p,
                    &mut self.user_menu.admin_password,
                    "Account password",
                    true,
                    384.0,
                    "Password",
                );
                if self.user_menu.admin_focus {
                    field.request_focus();
                    self.user_menu.admin_focus = false;
                }
                if field.changed() {
                    self.user_menu.admin_error = None;
                }
                let can_apply = !self.user_menu.admin_password.trim().is_empty()
                    && !self.user_menu.admin_pending;
                let enter_pressed = ui.input(|input| input.key_pressed(egui::Key::Enter));
                let submit_by_enter =
                    can_apply && enter_pressed && (field.has_focus() || field.lost_focus());
                if let Some(error) = &self.user_menu.admin_error {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(error.as_str())
                            .font(theme::regular_font(12.0))
                            .color(p.error),
                    );
                }
                ui.add_space(20.0);
                widgets::modal_actions(ui, |ui| {
                    let apply_label = if self.user_menu.admin_pending {
                        "Checking..."
                    } else {
                        "Apply"
                    };
                    let apply = ui
                        .add_enabled_ui(can_apply, |ui| {
                            widgets::button(
                                ui,
                                p,
                                apply_label,
                                ButtonVariant::Error,
                                ButtonSize::Sm,
                            )
                        })
                        .inner
                        .clicked()
                        || submit_by_enter;
                    if apply {
                        submitted = true;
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
            self.reset_admin_login();
            return;
        }
        if submitted {
            self.user_menu.admin_request_seq = self.user_menu.admin_request_seq.wrapping_add(1);
            let request_id = self.user_menu.admin_request_seq;
            let password = self.user_menu.admin_password.clone();
            let api = self.api.clone();
            let events = self.events.clone();
            let generation = self.auth_generation;
            self.user_menu.admin_pending = true;
            self.user_menu.admin_error = None;
            self.runtime.spawn(async move {
                let result = api.admin_login(&password).await;
                events.send(AppEvent::AdminLogin {
                    generation,
                    request_id,
                    result,
                });
            });
        }
    }
}
