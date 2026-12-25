use super::UntamoApp;
use crate::app::AppEvent;
use crate::ui::state::*;

impl UntamoApp {
    pub(super) fn handle_admin_event(&mut self, event: AppEvent) {
        match event {
            AppEvent::AdminLogin {
                request_id, result, ..
            } => {
                if request_id == self.user_menu.admin_request_seq {
                    self.user_menu.admin_pending = false;
                    match result {
                        Ok(response) => {
                            self.admin.token = response.admin_token;
                            self.admin.time = response.time;
                            self.admin.show_pop = false;
                            self.admin.users_loaded = false;
                            self.admin_request_succeeded();
                            self.api.set_admin_token(self.admin.token.clone());
                            self.notify(ToastKind::Success, "Admin", "Admin rights granted");
                            self.navigate(Route::Admin);
                            self.spawn_admin_users();
                            self.admin.users_loaded = true;
                        }
                        Err(err) => {
                            let message = if err.is_unauthorized() {
                                "Incorrect password. Enter your current account password to get admin rights."
                                    .to_owned()
                            } else {
                                err.message
                            };
                            self.user_menu.admin_error = Some(message.clone());
                            self.notify(ToastKind::Error, "Admin", message);
                        }
                    }
                }
            }
            AppEvent::AdminUsers { result, .. } => match result {
                Ok(users) => {
                    self.admin.users = users;
                    self.admin.users_loaded = true;
                }
                Err(err) => {
                    self.admin.users_loaded = true;
                    if err.is_unauthorized() {
                        self.admin.token.clear();
                        self.admin.time = 0;
                        self.notify(ToastKind::Error, "Admin", "Admin session expired");
                        self.redirect(Route::Alarms);
                    }
                }
            },
            AppEvent::AdminAction { result, .. } => match result {
                Ok(users) => {
                    self.admin.users = users;
                    self.admin.confirm = None;
                    self.notify(ToastKind::Success, "Change", "Changed user");
                }
                Err(err) => {
                    self.notify(
                        ToastKind::Error,
                        "Change",
                        format!("Change failed: {}", err.message),
                    );
                    self.admin.confirm = None;
                    self.spawn_admin_users();
                }
            },
            AppEvent::OwnerLoaded { result, .. } => match result {
                Ok(config) => {
                    self.owner.timing =
                        crate::ui::state::OwnerTiming::from_ms(config.session_length);
                    self.owner.port_text = config.email_port.to_string();
                    self.owner.config = Some(config);
                    self.owner.error = None;
                }
                Err(err) => {
                    self.owner.error = Some(err.message);
                    self.notify(
                        ToastKind::Error,
                        "Owner Config",
                        "Failed to load owner config",
                    );
                }
            },
            AppEvent::OwnerSaved { result, .. } => match result {
                Ok(config) => {
                    self.owner.timing =
                        crate::ui::state::OwnerTiming::from_ms(config.session_length);
                    self.owner.port_text = config.email_port.to_string();
                    self.owner.config = Some(config);
                    self.notify(
                        ToastKind::Success,
                        "Owner Config",
                        "Owner config was changed",
                    );
                    self.redirect(Route::Admin);
                }
                Err(_) => {
                    self.notify(
                        ToastKind::Error,
                        "Owner Config",
                        "Owner config change failed",
                    );
                    self.spawn_owner_config();
                }
            },
            _ => {}
        }
    }
}
