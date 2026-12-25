use super::super::navigation::cached_session_route;
use super::UntamoApp;
use crate::app::AppEvent;
use crate::ui::state::*;
use chrono::Local;
use untamo_core::models::*;

impl UntamoApp {
    pub(super) fn handle_auth_event(&mut self, event: AppEvent) {
        match event {
            AppEvent::Login { generation, result } => {
                if generation != self.auth_generation {
                    return;
                }
                match result {
                    Ok(response) => self.apply_login_response(response),
                    Err(_) => {
                        self.session = SessionStatus::NotValid;
                        self.session_offline = false;
                        self.notify(ToastKind::Error, "Log In", "Log In Failed");
                    }
                }
            }
            AppEvent::SessionChecked { generation, result } => {
                if generation != self.auth_generation {
                    return;
                }
                match result {
                    Ok(()) => {
                        let was_offline = self.session_offline;
                        self.session = SessionStatus::Valid;
                        self.session_offline = false;
                        self.last_background_sync_ms = Local::now().timestamp_millis();
                        crate::platform::android_ensure_baseline_sync();
                        self.notify(
                            ToastKind::Info,
                            "Session",
                            if was_offline {
                                "Connection restored. Synced cached data."
                            } else {
                                "Continuing session."
                            },
                        );
                        if self.ringing_alarm.is_none() && self.route != Route::PlayAlarm {
                            self.redirect(if self.state.current_device.is_some() {
                                Route::Alarms
                            } else {
                                Route::Welcome
                            });
                        }
                        self.start_ws();
                        self.spawn_update();
                        self.spawn_web_colors();
                        self.spawn_audio_list();
                    }
                    Err(err) if err.is_unauthorized() => {
                        self.invalidate_session();
                    }
                    Err(_) => {
                        if !self.state.token.is_empty() {
                            // Keep the persisted session usable offline. Only an
                            // explicit 401 (above) may invalidate it.
                            self.session = SessionStatus::Valid;
                            self.mark_session_offline(true);
                            if matches!(self.route, Route::Login | Route::Register) {
                                self.redirect(cached_session_route(&self.state));
                            }
                        } else {
                            let already_unknown = self.session == SessionStatus::Unknown;
                            self.session = SessionStatus::Unknown;
                            self.session_offline = false;
                            if !already_unknown {
                                self.redirect(Route::Login);
                                self.notify(
                                    ToastKind::Warning,
                                    "Session",
                                    "Can not contact server.",
                                );
                            }
                        }
                    }
                }
            }
            AppEvent::RegisterCheck { seq, result } => {
                if seq == self.register.check_seq {
                    self.register.checking = false;
                    match result {
                        Ok(response) => {
                            self.register.form_pass = response.form_pass;
                            self.register.feedback = response.feed_back;
                        }
                        Err(_) => {
                            self.register.form_pass = false;
                            self.register.feedback = vec!["Password check unavailable".to_owned()];
                        }
                    }
                }
            }
            AppEvent::Registered(result) => match result {
                Ok(_) => {
                    self.register = RegisterUi::default();
                    self.notify(ToastKind::Success, "Registration", "User was registered");
                    self.redirect(Route::Login);
                }
                Err(err) => self.notify(
                    ToastKind::Error,
                    "Registration",
                    format!("Registration failed: {}", err.message),
                ),
            },
            AppEvent::Captcha(result) => {
                self.activate.fetching_captcha = false;
                match result {
                    Ok(bytes) => {
                        self.activate.captcha_image = bytes;
                        self.activate.captcha.clear();
                        self.activate.captcha_loaded = true;
                    }
                    Err(_) => {
                        self.activate.captcha_image.clear();
                        self.activate.captcha_loaded = false;
                    }
                }
            }
            AppEvent::Activated { result, .. } => match result {
                Ok(_) => {
                    self.state.user.active = true;
                    self.session = SessionStatus::Valid;
                    self.session_offline = false;
                    crate::platform::android_ensure_baseline_sync();
                    self.notify(ToastKind::Info, "Activate", "Account activated");
                    self.redirect(Route::Welcome);
                    self.start_ws();
                    self.spawn_update();
                    self.spawn_web_colors();
                    self.spawn_audio_list();
                    self.save();
                }
                Err(_) => {
                    self.notify(ToastKind::Error, "Activate", "Account activation failed");
                    self.activate.captcha_loaded = false;
                    self.activate.captcha.clear();
                    self.activate.captcha_image.clear();
                    self.spawn_captcha();
                }
            },
            AppEvent::LoggedOut { result, .. } => {
                if result.is_err() {
                    self.notify(ToastKind::Error, "Logged out", "Failed to clear user info");
                } else {
                    self.notify(ToastKind::Info, "Logged out", "Logged out");
                }
            }
            AppEvent::Refresh { generation, result } => {
                if generation != self.auth_generation {
                    return;
                }
                match result {
                    Ok(response) => {
                        self.state.token = response.token;
                        self.state.expire = response.time;
                        self.state.ws_token = response.ws_token;
                        self.state.ws_pair = response.ws_pair;
                        self.state.token_time = Local::now().timestamp_millis();
                        self.api.set_token(self.state.token.clone());
                        self.save();
                        self.start_ws();
                        self.spawn_update();
                    }
                    Err(err) if err.is_unauthorized() => {
                        self.invalidate_session();
                    }
                    Err(_) if self.session == SessionStatus::Valid => {
                        self.notify(ToastKind::Error, "Session", "Failed to update token.");
                    }
                    Err(_) => {}
                }
            }
            AppEvent::Forgot(result) => match result {
                Ok(_) => self.notify(
                    ToastKind::Success,
                    "Reset Password",
                    "Reset code for password was sent to email address",
                ),
                Err(_) => self.notify(ToastKind::Error, "Reset Password", "Password reset failed"),
            },
            AppEvent::ResetPassword(result) => match result {
                Ok(_) => {
                    self.notify(
                        ToastKind::Success,
                        "Reset Password",
                        "Password reset successful",
                    );
                    self.reset = ResetUi::default();
                    self.redirect(Route::Login);
                }
                Err(err) => self.notify(
                    ToastKind::Error,
                    "Reset Password",
                    format!("Password reset failed: {}", err.message),
                ),
            },
            AppEvent::Resend(result) => match result {
                Ok(_) => self.notify(
                    ToastKind::Success,
                    "Resend Activation",
                    "Activation code was sent to email address",
                ),
                Err(_) => self.notify(
                    ToastKind::Error,
                    "Resend Activation",
                    "Activation resend failed",
                ),
            },
            AppEvent::Ping { address, result } => {
                self.server.testing = false;
                match result {
                    Ok(()) => {
                        self.server.address = address;
                        self.notify(ToastKind::Success, "Server Ping", "Server is online");
                    }
                    Err(_) => {
                        self.notify(ToastKind::Error, "Server Ping", "Server is not responding")
                    }
                }
            }
            AppEvent::EditProfile {
                request, result, ..
            } => match result {
                Ok(_) => {
                    self.state.user.email = request.email;
                    self.state.user.first_name = request.first_name;
                    self.state.user.last_name = request.last_name;
                    self.state.user.screen_name = request.screen_name;
                    self.profile.open = false;
                    self.save();
                    self.notify(
                        ToastKind::Success,
                        "Edit Profile",
                        "User information modified",
                    );
                }
                Err(err) => self.notify(
                    ToastKind::Error,
                    "Edit Profile",
                    format!("Profile save failed: {}", err.message),
                ),
            },
            _ => {}
        }
    }
}
