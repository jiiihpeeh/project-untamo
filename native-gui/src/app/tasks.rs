use std::future::Future;
use std::time::Duration;

use untamo_core::api::ApiClient;
use untamo_core::models::*;

use crate::ui::state::{AdminConfirm, ToastKind};

use super::UntamoApp;
use super::events::AppEvent;
use super::persistence::fetch_audio_bytes;

impl UntamoApp {
    fn spawn_event<F>(&self, future: F)
    where
        F: Future<Output = AppEvent> + Send + 'static,
    {
        let events = self.events.clone();
        self.runtime.spawn(async move {
            events.send(future.await);
        });
    }

    pub(crate) fn spawn_validate_session(&mut self) {
        let api = self.api.clone();
        let generation = self.auth_generation;
        self.spawn_event(async move {
            let result = api.is_session_valid().await.map(|_| ());
            AppEvent::SessionChecked { generation, result }
        });
    }

    pub(crate) fn spawn_update(&mut self) {
        let api = self.api.clone();
        let generation = self.auth_generation;
        self.spawn_event(async move {
            let result = api.update().await;
            AppEvent::Updated { generation, result }
        });
    }

    pub(crate) fn spawn_web_colors(&mut self) {
        let api = self.api.clone();
        let generation = self.auth_generation;
        self.spawn_event(async move {
            AppEvent::WebColors {
                generation,
                result: api.get_web_colors().await,
            }
        });
    }

    pub(crate) fn spawn_push_config(&mut self) {
        let api = self.api.clone();
        let generation = self.auth_generation;
        self.spawn_event(async move {
            AppEvent::PushConfig {
                generation,
                result: api.push_config().await,
            }
        });
    }

    pub(crate) fn spawn_audio_list(&mut self) {
        let api = self.api.clone();
        let events = self.events.clone();
        let generation = self.auth_generation;
        self.runtime.spawn(async move {
            let result = api.audio_list().await;
            if let Ok(list) = &result {
                for name in list {
                    if name.trim().is_empty() {
                        continue;
                    }
                    match fetch_audio_bytes(&api, name).await {
                        Ok(bytes) => events.send(AppEvent::AudioLoaded {
                            generation,
                            name: name.clone(),
                            result: Ok(bytes),
                        }),
                        Err(err) => events.send(AppEvent::AudioLoaded {
                            generation,
                            name: name.clone(),
                            result: Err(err),
                        }),
                    }
                }
            }
            events.send(AppEvent::AudioList { generation, result });
        });
    }

    pub(crate) fn spawn_audio_fetch(&mut self, name: String) {
        let api = self.api.clone();
        let generation = self.auth_generation;
        self.spawn_event(async move {
            let result = fetch_audio_bytes(&api, &name).await;
            AppEvent::AudioLoaded {
                generation,
                name,
                result,
            }
        });
    }

    pub(crate) fn spawn_silent_alarm_update(&mut self, alarm: Alarm) {
        if self.session == SessionStatus::Guest {
            return;
        }
        let api = self.api.clone();
        let generation = self.auth_generation;
        let attempted = alarm.clone();
        self.spawn_event(async move {
            let result = api.update_alarm(&alarm).await;
            AppEvent::AlarmSynced {
                generation,
                alarm: attempted,
                result,
            }
        });
    }

    pub(super) fn spawn_offline_alarm_insert(&mut self, local_id: String, mut alarm: Alarm) {
        let api = self.api.clone();
        let generation = self.auth_generation;
        alarm.offline = false;
        self.spawn_event(async move {
            let result = api.create_alarm(&alarm).await;
            AppEvent::OfflineAlarmInserted {
                generation,
                local_id,
                result,
            }
        });
    }

    pub(super) fn spawn_offline_alarm_edit(&mut self, alarm: Alarm) {
        let api = self.api.clone();
        let generation = self.auth_generation;
        self.spawn_event(async move {
            let result = api.update_alarm(&alarm).await;
            AppEvent::OfflineAlarmEdited {
                generation,
                alarm,
                result,
            }
        });
    }

    pub(crate) fn spawn_captcha(&mut self) {
        if self.activate.fetching_captcha || self.activate.captcha_loaded {
            return;
        }
        self.activate.fetching_captcha = true;
        let api = self.api.clone();
        self.spawn_event(async move { AppEvent::Captcha(api.activation_captcha().await) });
    }

    pub(crate) fn spawn_login(&mut self) {
        let api = self.api.clone();
        let email = self.login.email.trim().to_owned();
        let password = self.login.password.clone();
        let generation = self.bump_auth_generation();
        self.session = SessionStatus::Validating;
        self.session_offline = false;
        self.spawn_event(async move {
            let result = api.login(&email, &password).await;
            AppEvent::Login { generation, result }
        });
    }

    pub(crate) fn spawn_register_check(&mut self) {
        let password = self.register.password.clone();
        let email = self.register.email.clone();
        if password.chars().count() <= 4 || email.chars().count() <= 3 {
            self.register.checking = false;
            self.register.form_pass = false;
            return;
        }
        self.register.check_seq += 1;
        let seq = self.register.check_seq;
        let request = RegisterRequest {
            email,
            password,
            first_name: self.register.first_name.clone(),
            last_name: self.register.last_name.clone(),
            question: self.register.question.clone(),
        };
        let base = self.api.base().to_owned();
        self.register.checking = true;
        self.spawn_event(async move {
            tokio::time::sleep(Duration::from_millis(200)).await;
            let result = untamo_core::check_password_strength(&base, &request).await;
            AppEvent::RegisterCheck { seq, result }
        });
    }

    pub(crate) fn spawn_register_ui(&mut self) {
        self.spawn_register();
    }

    pub(crate) fn spawn_activate_ui(&mut self) {
        self.spawn_activate();
    }

    pub(crate) fn spawn_reset_password_ui(&mut self) {
        self.spawn_reset_password();
    }

    pub(crate) fn spawn_forgot_ui(&mut self, email: String) {
        self.spawn_forgot(email);
    }

    pub(crate) fn spawn_resend_ui(&mut self, email: String) {
        self.spawn_resend(email);
    }

    pub(crate) fn spawn_ping_ui(&mut self, address: String) {
        self.spawn_ping(address);
    }

    pub(crate) fn spawn_logout_ui(&mut self) {
        self.spawn_logout();
    }

    pub(crate) fn spawn_edit_profile_ui(&mut self) {
        self.spawn_edit_profile();
    }

    fn spawn_register(&mut self) {
        let api = self.api.clone();
        let request = RegisterRequest {
            email: self.register.email.trim().to_owned(),
            password: self.register.password.clone(),
            first_name: self.register.first_name.trim().to_owned(),
            last_name: self.register.last_name.trim().to_owned(),
            question: self.register.question.clone(),
        };
        self.spawn_event(async move { AppEvent::Registered(api.register(&request).await) });
    }

    fn spawn_activate(&mut self) {
        let api = self.api.clone();
        let verification = self.activate.verification.trim().to_owned();
        let captcha = self.activate.captcha.trim().to_owned();
        if verification.is_empty() {
            self.notify(ToastKind::Error, "Activate", "Enter the activation code");
            return;
        }
        if captcha.len() < 4 {
            self.notify(ToastKind::Error, "Activate", "Enter the captcha code");
            return;
        }
        let generation = self.auth_generation;
        self.spawn_event(async move {
            AppEvent::Activated {
                generation,
                result: api.activate_account(&verification, &captcha, true).await,
            }
        });
    }

    fn spawn_forgot(&mut self, email: String) {
        let email = email.trim().to_owned();
        let api = self.api.clone();
        self.spawn_event(async move { AppEvent::Forgot(api.forgot_password(&email).await) });
    }

    fn spawn_reset_password(&mut self) {
        let api = self.api.clone();
        let request = ResetPasswordRequest {
            email: self.reset.email.trim().to_owned(),
            password: self.reset.password.clone(),
            confirm_password: self.reset.confirm_password.clone(),
            password_reset_token: self.reset.token.trim().to_owned(),
        };
        self.spawn_event(
            async move { AppEvent::ResetPassword(api.reset_password(&request).await) },
        );
    }

    fn spawn_resend(&mut self, email: String) {
        let email = email.trim().to_owned();
        let api = self.api.clone();
        self.spawn_event(async move { AppEvent::Resend(api.resend_activation(&email).await) });
    }

    fn spawn_logout(&mut self) {
        let api = self.api.clone();
        let generation = self.auth_generation;
        self.spawn_event(async move {
            AppEvent::LoggedOut {
                generation,
                result: api.logout().await,
            }
        });
    }

    pub(crate) fn spawn_refresh(&mut self) {
        let api = self.api.clone();
        let generation = self.auth_generation;
        self.spawn_event(async move {
            let result = api.refresh_token().await;
            AppEvent::Refresh { generation, result }
        });
    }

    fn spawn_ping(&mut self, address: String) {
        self.server.testing = true;
        self.spawn_event(async move {
            let result = ApiClient::ping(&address).await;
            AppEvent::Ping { address, result }
        });
    }

    fn spawn_edit_profile(&mut self) {
        let api = self.api.clone();
        let request = EditUserRequest {
            email: self.profile.email.trim().to_owned(),
            first_name: self.profile.first_name.trim().to_owned(),
            last_name: self.profile.last_name.trim().to_owned(),
            screen_name: self.profile.screen_name.trim().to_owned(),
            password: self.profile.password.clone(),
            change_password: if self.profile.change_password_enabled {
                Some(self.profile.change_password.clone())
            } else {
                None
            },
        };
        let path_email = self.state.user.email.clone();
        let generation = self.auth_generation;
        self.spawn_event(async move {
            let result = api.edit_user(&path_email, &request).await;
            AppEvent::EditProfile {
                generation,
                request,
                result,
            }
        });
    }

    pub(crate) fn spawn_admin_users(&mut self) {
        let api = self.api.clone();
        let generation = self.auth_generation;
        self.spawn_event(async move {
            AppEvent::AdminUsers {
                generation,
                result: api.admin_users().await,
            }
        });
    }

    pub(crate) fn spawn_admin_quotas(&mut self) {
        let api = self.api.clone();
        let generation = self.auth_generation;
        self.spawn_event(async move {
            AppEvent::AdminQuotas {
                generation,
                result: api.admin_quotas().await,
            }
        });
    }

    pub(crate) fn spawn_admin_quota_save(&mut self, quotas: QuotaSettings) {
        let api = self.api.clone();
        let generation = self.auth_generation;
        self.spawn_event(async move {
            AppEvent::AdminQuotasSaved {
                generation,
                result: api.set_admin_quotas(&quotas).await,
            }
        });
    }

    pub(crate) fn spawn_admin_action(&mut self, confirm: AdminConfirm) {
        let api = self.api.clone();
        let action = match &confirm {
            AdminConfirm::Delete(id) => AdminRequest::Delete(id.clone()),
            AdminConfirm::ToggleActive(id) => {
                let active = self
                    .admin
                    .users
                    .iter()
                    .find(|u| u.user == *id)
                    .map(|u| !u.active)
                    .unwrap_or(false);
                let admin = self
                    .admin
                    .users
                    .iter()
                    .find(|u| u.user == *id)
                    .map(|u| u.admin)
                    .unwrap_or(false);
                AdminRequest::Update {
                    id: id.clone(),
                    active,
                    admin,
                }
            }
            AdminConfirm::ToggleAdmin(id) => {
                let active = self
                    .admin
                    .users
                    .iter()
                    .find(|u| u.user == *id)
                    .map(|u| u.active)
                    .unwrap_or(false);
                let admin = self
                    .admin
                    .users
                    .iter()
                    .find(|u| u.user == *id)
                    .map(|u| !u.admin)
                    .unwrap_or(false);
                AdminRequest::Update {
                    id: id.clone(),
                    active,
                    admin,
                }
            }
        };
        let generation = self.auth_generation;
        self.spawn_event(async move {
            let result = match action {
                AdminRequest::Delete(id) => api.admin_delete_user(&id).await,
                AdminRequest::Update { id, active, admin } => {
                    api.admin_update_user(&id, active, admin).await
                }
            };
            AppEvent::AdminAction { generation, result }
        });
    }

    pub(crate) fn spawn_owner_config(&mut self) {
        let api = self.api.clone();
        let generation = self.auth_generation;
        self.spawn_event(async move {
            AppEvent::OwnerLoaded {
                generation,
                result: api.owner_settings().await,
            }
        });
    }

    pub(crate) fn spawn_owner_save(&mut self, mut config: OwnerConfig) {
        let api = self.api.clone();
        config.owner_id = config.owner_id.trim().to_owned();
        config.email = config.email.trim().to_owned();
        config.email_identity = config.email_identity.trim().to_owned();
        config.email_server = config.email_server.trim().to_owned();
        config.database_path = config.database_path.trim().to_owned();
        config.database_type = config.database_type.trim().to_owned();
        let config_for_save = config.clone();
        let generation = self.auth_generation;
        self.spawn_event(async move {
            let result = api.set_owner_settings(&config_for_save).await;
            AppEvent::OwnerSaved { generation, result }
        });
    }
}

enum AdminRequest {
    Delete(String),
    Update {
        id: String,
        active: bool,
        admin: bool,
    },
}
