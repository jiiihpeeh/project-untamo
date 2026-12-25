use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use untamo_core::models::*;

use crate::api::{ApiError, WebClient, check_password_strength};

use super::audio::{audio_db_clear, stop_audio};
use super::runtime::{
    LAST_REFRESH_ATTEMPT_MS, REFRESHING, bump_session_generation, session_generation,
    session_is_current,
};
use super::storage::{persist, storage};
use super::types::{Route, Store, ToastKind, WebState};
use super::util::{
    clear_session_fields, generate_fingerprint, now_ms, validate_server_url, websocket_base,
};
use super::web_push::worker_message;

impl Store {
    pub fn clear_session(&self) {
        self.reset_account_state();
    }

    pub fn login(&self, email: String, password: String) {
        let email = email.trim().to_owned();
        let store = *self;
        let attempt_generation = bump_session_generation();
        spawn_local(async move {
            store
                .data
                .update(|data| data.session_status = SessionStatus::Validating);
            let client = store.client();
            match client.login(&email, &password).await {
                Ok(response) => {
                    if !session_is_current(attempt_generation) {
                        return;
                    }
                    store.reset_account_state();
                    let generation = session_generation();
                    let now = now_ms();
                    store.data.update(|data| {
                        data.state.user = UserInfo {
                            user: String::new(),
                            email: response.email.clone(),
                            screen_name: response.screen_name.clone(),
                            first_name: response.first_name.clone(),
                            last_name: response.last_name.clone(),
                            admin: response.admin,
                            owner: response.owner,
                            active: response.active,
                        };
                        data.state.token = response.token.clone();
                        data.state.ws_token = response.ws_token.clone();
                        data.state.ws_pair = response.ws_pair.clone();
                        data.state.expire = response.time;
                        data.state.signed_in = now;
                        data.state.token_time = now;
                        data.state.fingerprint = generate_fingerprint();
                        data.session_status = if response.active {
                            SessionStatus::Valid
                        } else {
                            SessionStatus::Activate
                        };
                    });
                    persist(store);
                    store.toast(ToastKind::Success, "Logged In", "Successfully logged in");
                    if !response.active {
                        store.navigate(Route::Activate);
                        return;
                    }
                    if !store.refresh_data_inner(true, generation).await
                        || !session_is_current(generation)
                    {
                        return;
                    }
                    let has_device = store.data.with_untracked(|data| {
                        !data.state.devices.is_empty() && data.state.current_device.is_some()
                    });
                    store.navigate(if has_device {
                        Route::Alarms
                    } else {
                        Route::Welcome
                    });
                    store.connect_action_socket();
                    store.update_web_push_auth();
                    store.check_web_push_status();
                }
                Err(_) => {
                    if !session_is_current(attempt_generation) {
                        return;
                    }
                    store
                        .data
                        .update(|data| data.session_status = SessionStatus::NotValid);
                    store.toast(ToastKind::Error, "Log In", "Log In Failed");
                }
            }
        });
    }

    pub fn login_with_qr(&self, server: String, token: String) {
        let token = token.trim().to_owned();
        let store = *self;
        let attempt_generation = bump_session_generation();
        spawn_local(async move {
            let requested_server = server.trim().trim_end_matches('/').to_owned();
            let base = if requested_server.is_empty() {
                store.data.with_untracked(|data| data.state.address.clone())
            } else {
                match validate_server_url(&requested_server) {
                    Ok(address) => address,
                    Err(error) => {
                        if session_is_current(attempt_generation) {
                            store.toast(ToastKind::Error, "QR Login", error);
                        }
                        return;
                    }
                }
            };
            match WebClient::new(&base).qr_login(&token).await {
                Ok(response) => {
                    if !session_is_current(attempt_generation) {
                        return;
                    }
                    if !requested_server.is_empty()
                        && let Err(error) = store.apply_server_address(base)
                    {
                        store.toast(ToastKind::Error, "QR Login", error);
                        return;
                    }
                    store.reset_account_state();
                    let generation = session_generation();
                    let now = now_ms();
                    store.data.update(|data| {
                        data.state.user = response.user_info();
                        data.state.token = response.token.clone();
                        data.state.ws_token = response.ws_token.clone();
                        data.state.ws_pair = response.ws_pair.clone();
                        data.state.expire = response.time;
                        data.state.signed_in = now;
                        data.state.token_time = now;
                        data.state.fingerprint = generate_fingerprint();
                        data.session_status = if response.active {
                            SessionStatus::Valid
                        } else {
                            SessionStatus::Activate
                        };
                    });
                    persist(store);
                    store.close_modal();
                    store.toast(ToastKind::Success, "Logged In", "Successfully logged in");
                    if !response.active {
                        store.navigate(Route::Activate);
                        return;
                    }
                    if !store.refresh_data_inner(true, generation).await
                        || !session_is_current(generation)
                    {
                        return;
                    }
                    let has_device = store.data.with_untracked(|data| {
                        !data.state.devices.is_empty() && data.state.current_device.is_some()
                    });
                    store.navigate(if has_device {
                        Route::Alarms
                    } else {
                        Route::Welcome
                    });
                    store.connect_action_socket();
                    store.update_web_push_auth();
                    store.check_web_push_status();
                }
                Err(error) => {
                    if !session_is_current(attempt_generation) {
                        return;
                    }
                    store.toast(ToastKind::Error, "QR Login", error.message);
                }
            }
        });
    }

    pub fn logout(&self) {
        let client = self.client();
        self.clear_session();
        self.toast(ToastKind::Info, "Logged out", "Logged out");
        self.navigate(Route::Login);
        spawn_local(async move {
            let _ = client.logout().await;
        });
    }

    pub fn clear_settings_logout(&self) {
        let client = self.client();
        bump_session_generation();
        if let Some(storage) = storage() {
            let _ = storage.remove_item("store");
            let _ = storage.remove_item("ui-theme");
        }
        self.data.update(|data| {
            let address = data.state.address.clone();
            clear_session_fields(data);
            let fingerprint = data.state.fingerprint.clone();
            data.state = WebState::default();
            data.state.fingerprint = fingerprint;
            data.state.address = address.clone();
            data.state.ws_address = websocket_base(&address);
            data.state.ws_action = format!("{}/action", data.state.ws_address);
            data.state.ws_register = format!("{}/register-check", data.state.ws_address);
        });
        self.modal.set(None);
        self.alarm_pop_open.set(false);
        self.disconnect_action_socket();
        worker_message("untamo-signout", None, None);
        stop_audio();
        persist(*self);
        self.navigate(Route::Login);
        spawn_local(async move {
            let _ = client.logout().await;
            let _ = audio_db_clear().await;
        });
    }

    pub fn register(&self, mut request: RegisterRequest) {
        request.email = request.email.trim().to_owned();
        let store = *self;
        spawn_local(async move {
            let client = store.client();
            match client.register(&request).await {
                Ok(_) => {
                    store.toast(ToastKind::Success, "Registration", "User was registered");
                    store.navigate(Route::Login);
                }
                Err(error) => {
                    store.toast(ToastKind::Error, "Registration", error.message);
                }
            }
        });
    }

    pub async fn check_password(&self, request: &RegisterRequest) -> Result<bool, ApiError> {
        let base = self.data.with_untracked(|data| data.state.address.clone());
        let mut request = request.clone();
        request.email = request.email.trim().to_owned();
        check_password_strength(&base, &request)
            .await
            .map(|response| response.form_pass)
    }

    pub fn activate(&self, verification: String, captcha: String, accepted: bool) {
        let verification = verification.trim().to_owned();
        let captcha = captcha.trim().to_owned();
        let store = *self;
        let generation = session_generation();
        spawn_local(async move {
            let client = store.client();
            match client
                .activate_account(&verification, &captcha, accepted)
                .await
            {
                Ok(_) => {
                    if !session_is_current(generation) {
                        return;
                    }
                    store.data.update(|data| {
                        data.state.user.active = true;
                        data.session_status = SessionStatus::Valid;
                    });
                    persist(store);
                    store.toast(ToastKind::Info, "Activate", "Account activated");
                    if !store.refresh_data_inner(true, generation).await
                        || !session_is_current(generation)
                    {
                        return;
                    }
                    store.navigate(Route::Welcome);
                    store.connect_action_socket();
                    store.update_web_push_auth();
                }
                Err(_) => {
                    if session_is_current(generation) {
                        store.toast(ToastKind::Error, "Activate", "Account activation failed");
                    }
                }
            }
        });
    }

    pub fn forgot_password(&self, email: String) {
        let email = email.trim().to_owned();
        let store = *self;
        let generation = session_generation();
        spawn_local(async move {
            match store.client().forgot_password(&email).await {
                Ok(_) if session_is_current(generation) => store.toast(
                    ToastKind::Success,
                    "Reset Password",
                    "Reset code for password was sent to email address",
                ),
                Err(_) if session_is_current(generation) => {
                    store.toast(ToastKind::Error, "Reset Password", "Password reset failed")
                }
                _ => {}
            }
        });
    }

    pub fn resend_activation(&self, email: String) {
        let email = email.trim().to_owned();
        let store = *self;
        let generation = session_generation();
        spawn_local(async move {
            match store.client().resend_activation(&email).await {
                Ok(_) if session_is_current(generation) => store.toast(
                    ToastKind::Success,
                    "Resend Activation",
                    "Activation code was sent to email address",
                ),
                Err(_) if session_is_current(generation) => store.toast(
                    ToastKind::Error,
                    "Resend Activation",
                    "Activation resend failed",
                ),
                _ => {}
            }
        });
    }

    pub fn reset_password(&self, mut request: ResetPasswordRequest) {
        request.email = request.email.trim().to_owned();
        request.password_reset_token = request.password_reset_token.trim().to_owned();
        let store = *self;
        let generation = session_generation();
        spawn_local(async move {
            match store.client().reset_password(&request).await {
                Ok(_) if session_is_current(generation) => {
                    store.toast(
                        ToastKind::Success,
                        "Reset Password",
                        "Password reset successful",
                    );
                    store.navigate(Route::Login);
                }
                Err(error) if session_is_current(generation) => store.toast(
                    ToastKind::Error,
                    "Reset Password",
                    format!("Password reset failed: {}", error.message),
                ),
                _ => {}
            }
        });
    }

    pub fn edit_profile(&self, mut request: EditUserRequest, change_password: bool) {
        request.email = request.email.trim().to_owned();
        request.first_name = request.first_name.trim().to_owned();
        request.last_name = request.last_name.trim().to_owned();
        request.screen_name = request.screen_name.trim().to_owned();
        let store = *self;
        let generation = session_generation();
        spawn_local(async move {
            let current_email = store
                .data
                .with_untracked(|data| data.state.user.email.clone());
            let email = if current_email.is_empty() {
                request.email.clone()
            } else {
                current_email
            };
            let mut request = request;
            if !change_password {
                request.change_password = None;
            }
            match store.client().edit_user(&email, &request).await {
                Ok(_) => {
                    if !session_is_current(generation) {
                        return;
                    }
                    store.data.update(|data| {
                        data.state.user.email = request.email.clone();
                        data.state.user.screen_name = request.screen_name.clone();
                        data.state.user.first_name = request.first_name.clone();
                        data.state.user.last_name = request.last_name.clone();
                    });
                    persist(store);
                    store.toast(
                        ToastKind::Success,
                        "Edit Profile",
                        "User information modified",
                    );
                }
                Err(error) => {
                    if session_is_current(generation) {
                        store.toast(
                            ToastKind::Error,
                            "Edit Profile",
                            format!("Profile save failed: {}", error.message),
                        );
                    }
                }
            }
        });
    }

    pub fn refresh_session(&self, notify: bool) {
        if REFRESHING.with(|flag| *flag.borrow()) {
            return;
        }
        REFRESHING.with(|flag| *flag.borrow_mut() = true);
        LAST_REFRESH_ATTEMPT_MS.with(|last| last.set(now_ms()));
        let store = *self;
        let generation = session_generation();
        spawn_local(async move {
            let result = store.client().refresh_token().await;
            REFRESHING.with(|flag| *flag.borrow_mut() = false);
            if !session_is_current(generation) {
                return;
            }
            match result {
                Ok(response) => {
                    store.data.update(|data| {
                        data.state.token = response.token;
                        data.state.expire = response.time;
                        data.state.token_time = now_ms();
                        if !response.ws_token.is_empty() {
                            data.state.ws_token = response.ws_token;
                        }
                        if !response.ws_pair.is_empty() {
                            data.state.ws_pair = response.ws_pair;
                        }
                    });
                    persist(store);
                    if !store.refresh_data_inner(true, generation).await
                        || !session_is_current(generation)
                    {
                        return;
                    }
                    store.connect_action_socket();
                    store.update_web_push_auth();
                    if notify {
                        store.toast(ToastKind::Success, "Session", "Session refreshed");
                    }
                }
                Err(error) => {
                    if error.is_unauthorized() {
                        store.clear_session();
                        store.toast(ToastKind::Error, "Session", "Session invalid.");
                        store.navigate(Route::Login);
                    } else if notify {
                        store.toast(
                            ToastKind::Warning,
                            "Session",
                            format!("Failed to update token: {}", error.message),
                        );
                    }
                }
            }
        });
    }

    pub fn force_update(&self) {
        self.refresh_session(true);
    }
}
