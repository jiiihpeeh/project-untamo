use laravel::db;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::http::auth::{delete_session_by_token, delete_user_sessions_with_ws, find_session};
use crate::http::response::{data, message, ok_message, parse_body};
use crate::models::{QrToken, QueuedEmail, Session, User};
use crate::services::captcha_store::CaptchaStore;
use crate::services::emailer;
use crate::services::settings::Settings;
use crate::services::ws_hub::WsHub;
use crate::support::network::pairing_server_from_request;
use crate::support::password::{hash_password, verify_password};
use crate::support::strength::{check_edit_password, check_password_strength, check_registration_password};
use crate::support::token::{
    TOKEN_STRING_LENGTH, WS_PAIR_LENGTH, WS_TOKEN_STRING_LENGTH, generate_qr_token, generate_token, new_ulid,
};
use crate::support::{constant_time_eq, is_valid_email, now_ms};

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct LogInRequest {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogInResponse {
    pub token: String,
    pub ws_token: String,
    pub email: String,
    pub screen_name: String,
    pub first_name: String,
    pub last_name: String,
    pub admin: bool,
    pub owner: bool,
    pub active: bool,
    pub time: i64,
    pub ws_pair: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RefreshTokenResponse {
    pub token: String,
    pub time: i64,
    pub ws_token: String,
    pub ws_pair: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct RegisterRequest {
    pub email: String,
    pub password: String,
    #[serde(rename = "firstName")]
    pub first_name: String,
    #[serde(rename = "lastName")]
    pub last_name: String,
    pub question: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ActivationRequest {
    pub verification: String,
    pub accepted: bool,
    pub captcha: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct QrIn {
    #[serde(rename = "qrToken")]
    pub qr_token: String,
}

#[derive(Debug, Deserialize)]
pub struct EmailParam {
    pub email: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ResetPasswordRequest {
    #[serde(rename = "passwordResetToken")]
    pub password_reset_token: String,
    pub email: String,
    pub password: String,
    #[serde(rename = "confirmPassword")]
    pub confirm_password: String,
}

struct NewSession {
    expiring: i64,
}

fn session_expiry(session_length: i64) -> NewSession {
    let length = if session_length == 0 { 600_000 } else { session_length };
    NewSession {
        expiring: now_ms() + length,
    }
}

async fn create_session(
    user_id: &str,
    session_length: i64,
    ws_token_uses_full_length: bool,
) -> laravel::Result<Session> {
    let expiry = session_expiry(session_length).expiring;
    let ws_bytes = if ws_token_uses_full_length {
        WS_TOKEN_STRING_LENGTH
    } else {
        TOKEN_STRING_LENGTH
    };
    let id = new_ulid();
    let token = format!("{user_id}{}", generate_token(TOKEN_STRING_LENGTH));
    let ws_token = format!("{user_id}{}", generate_token(ws_bytes));
    let ws_pair = format!("{user_id}{}", generate_token(WS_PAIR_LENGTH));

    Session::create()
        .id(id)
        .user_id(user_id)
        .token(token)
        .ws_token(ws_token)
        .time(expiry)
        .ws_pair(ws_pair)
        .await
}

pub async fn login(settings: Inject<Settings>, request: Request) -> Response {
    let Ok(login) = parse_body::<LogInRequest>(&request) else {
        return message(400, "Bad request");
    };
    let email = login.email.trim();
    if email.is_empty() || login.password.is_empty() {
        return message(400, "Bad request");
    }

    let user = match User::query().filter(User::email.eq(email)).first().await {
        Ok(Some(user)) => user,
        Ok(None) => {
            // Match the cost of a real password verification for unknown
            // accounts so response timing does not disclose account existence.
            let _ = hash_password(&login.password).await;
            return message(401, "Wrong password or failed to hash password");
        }
        Err(error) => {
            tracing::error!(%error, "failed to look up user");
            let _ = hash_password(&login.password).await;
            return message(401, "Wrong password or failed to hash password");
        }
    };

    let password_hash = user.password.clone();
    if !verify_password(&login.password, password_hash.as_str()).await {
        return message(401, "Wrong password or failed to hash password");
    }

    let session_length = settings.snapshot().session_length;
    let session = match create_session(&user.id, session_length, true).await {
        Ok(session) => session,
        Err(error) => {
            tracing::error!(%error, "failed to add session");
            return message(500, "Failed to add session to db");
        }
    };

    // A password reset/change can race with an already-verified login. Re-check
    // the stored hash after creating the session and discard the session if it
    // changed underneath us.
    match User::query().filter(User::id.eq(&user.id)).first().await {
        Ok(Some(current)) if current.password == password_hash => {}
        Ok(_) => {
            let _ = Session::query().filter(Session::id.eq(&session.id)).delete().await;
            return message(401, "Wrong password or failed to hash password");
        }
        Err(error) => {
            tracing::error!(%error, "failed to re-check user after login");
            let _ = Session::query().filter(Session::id.eq(&session.id)).delete().await;
            return message(500, "Failed to validate session");
        }
    }

    data(LogInResponse {
        token: session.token,
        ws_token: session.ws_token,
        email: user.email,
        screen_name: user.screen_name,
        first_name: user.first_name,
        last_name: user.last_name,
        admin: user.admin,
        owner: user.owner,
        active: user.active,
        time: session.time,
        ws_pair: session.ws_pair,
    })
}

pub async fn logout(ws_hub: Inject<WsHub>, request: Request) -> Response {
    let Some(token) = request.header("token") else {
        return message(401, "Unauthorized");
    };
    if token.is_empty() {
        return message(401, "Unauthorized");
    }

    let found = match find_session(token, false, false).await {
        Ok(found) => found,
        Err(error) => {
            tracing::error!(%error, "failed to look up session");
            return message(401, "Unauthorized");
        }
    };
    let Some((session, _user)) = found else {
        return message(401, "Unauthorized");
    };

    if let Err(error) = delete_session_by_token(token).await {
        tracing::error!(%error, "failed to delete session");
        return message(500, "Failed to delete session from db");
    }

    ws_hub.disconnect(token);
    ws_hub.disconnect(&session.ws_token);

    ok_message("Logged out")
}

pub async fn register(settings: Inject<Settings>, request: Request) -> Response {
    let Ok(mut form) = parse_body::<RegisterRequest>(&request) else {
        return message(400, "Bad request");
    };
    form.email = form.email.trim().to_owned();
    form.first_name = form.first_name.trim().to_owned();
    form.last_name = form.last_name.trim().to_owned();
    if !form.question.is_empty() || form.email.is_empty() || form.password.is_empty() {
        return message(400, "Bad request");
    }
    if !is_valid_email(&form.email) {
        return message(400, "Bad email");
    }

    match User::query().filter(User::email.eq(&form.email)).first().await {
        Ok(Some(_)) => return message(400, "Email already in use"),
        Ok(None) => {}
        Err(error) => {
            tracing::error!(%error, "failed to check email");
            return message(400, "Email already in use");
        }
    }

    if !check_registration_password(&form.password, &form.email, &form.first_name, &form.last_name) {
        return message(400, "Redundant password");
    }
    if let Err(error_message) = check_password_strength(&form.password) {
        return message(400, error_message);
    }

    let password_hash = match hash_password(&form.password).await {
        Ok(hash) => hash,
        Err(error) => {
            tracing::error!(%error, "failed to hash password");
            return message(500, "Failed to hash password");
        }
    };

    enum RegistrationResult {
        Created { active: bool, activate: String },
        EmailInUse,
    }

    let settings_snapshot = settings.snapshot();
    let email = form.email.clone();
    let first_name = form.first_name.clone();
    let last_name = form.last_name.clone();
    let screen_name = User::screen_name_for(&email, &first_name, &last_name);
    let outcome = db::transaction(async |_| {
        if User::query()
            .filter(User::email.eq(&form.email))
            .first()
            .await?
            .is_some()
        {
            return Ok(RegistrationResult::EmailInUse);
        }
        let count = User::query().count().await?;
        let owner_admin = count == 0;
        let mut active = owner_admin;
        let mut activate = if owner_admin {
            String::new()
        } else {
            generate_token(16).chars().take(16).collect::<String>()
        };
        if settings_snapshot.activate_auto {
            active = true;
            activate.clear();
        }
        let created = create!(User {
            id: new_ulid(),
            email: form.email.clone(),
            first_name: form.first_name.clone(),
            last_name: form.last_name.clone(),
            screen_name: screen_name.clone(),
            admin: owner_admin,
            owner: owner_admin,
            active,
            password: password_hash.clone(),
            activate: activate.clone(),
            registered: now_ms(),
            password_reset_request_time: 0,
            password_reset_token: String::new(),
        })
        .await;
        if let Err(error) = created {
            if db::is_unique_violation(&error) {
                return Ok(RegistrationResult::EmailInUse);
            }
            return Err(error);
        }
        Ok(RegistrationResult::Created { active, activate })
    })
    .await;

    let result = match outcome {
        Ok(result) => result,
        Err(error) => {
            tracing::error!(%error, "failed to add user");
            return message(500, "Failed to add user to db");
        }
    };
    let RegistrationResult::Created { active, activate } = result else {
        return message(400, "Email already in use");
    };

    if !active && settings_snapshot.activate_email {
        let recipient = email;
        let activation_code = activate;
        let config = settings_snapshot;
        laravel::task::background(async move {
            let body = format!("Your activation code for Untamo is: {activation_code}");
            let sent = emailer::send_with_config(config, "Activate your account", &body, &recipient).await;
            if !sent {
                let _ = create!(QueuedEmail {
                    user: recipient,
                    success: false,
                    subject: "Activate your account".to_owned(),
                    body,
                    time: now_ms(),
                })
                .await;
            }
            Ok(())
        })
        .ok();
    }

    ok_message("User registered")
}

fn qr_token_preview(token: &str) -> String {
    let trimmed = token.trim();
    let prefix: String = trimmed.chars().take(8).collect();
    if trimmed.chars().count() > 8 {
        format!("{prefix}…")
    } else {
        prefix
    }
}

pub async fn qr_login(settings: Inject<Settings>, request: Request) -> Response {
    let Ok(qr_in) = parse_body::<QrIn>(&request) else {
        if cfg!(debug_assertions) {
            tracing::info!(target: "untamo_qr", "qr login rejected: bad request ip={}", request.ip());
        }
        return message(400, "Bad request");
    };
    let qr_token = qr_in.qr_token.trim();
    if qr_token.is_empty() {
        if cfg!(debug_assertions) {
            tracing::info!(target: "untamo_qr", "qr login rejected: empty token ip={}", request.ip());
        }
        return message(404, "QR not found");
    }
    if cfg!(debug_assertions) {
        tracing::info!(
            target: "untamo_qr",
            "qr login attempt ip={} token_len={} token={}",
            request.ip(),
            qr_token.chars().count(),
            qr_token_preview(qr_token),
        );
    }

    // Atomically consume the token so concurrent requests cannot both log in.
    let consumed = db::query!("DELETE FROM qr WHERE Token = {qr_token} RETURNING User, Time")
        .delete_returning()
        .await;
    let user_id = match consumed {
        Ok(Some(row)) => {
            let expires_at: i64 = match row.try_get("Time") {
                Ok(value) => value,
                Err(error) => {
                    tracing::error!(%error, "failed to read qr token expiry");
                    return message(500, "Failed to consume QR token");
                }
            };
            if expires_at < now_ms() {
                if cfg!(debug_assertions) {
                    tracing::info!(
                        target: "untamo_qr",
                        "qr login rejected: expired token token={}",
                        qr_token_preview(qr_token),
                    );
                }
                return message(404, "QR not found");
            }
            match row.try_get::<String>("User") {
                Ok(user_id) => user_id,
                Err(error) => {
                    tracing::error!(%error, "failed to read qr token user");
                    return message(500, "Failed to consume QR token");
                }
            }
        }
        Ok(None) => {
            if cfg!(debug_assertions) {
                tracing::info!(
                    target: "untamo_qr",
                    "qr login rejected: unknown or already-used token token={}",
                    qr_token_preview(qr_token),
                );
            }
            return message(404, "QR not found");
        }
        Err(error) => {
            tracing::error!(%error, "failed to consume qr token");
            return message(500, "Failed to consume QR token");
        }
    };
    if cfg!(debug_assertions) {
        tracing::info!(
            target: "untamo_qr",
            "qr token consumed user_id={} token={}",
            user_id.as_str(),
            qr_token_preview(qr_token),
        );
    }

    let user = match User::query().filter(User::id.eq(&user_id)).first().await {
        Ok(Some(user)) => user,
        Ok(None) => {
            if cfg!(debug_assertions) {
                tracing::info!(target: "untamo_qr", "qr login rejected: user not found user_id={user_id}");
            }
            return message(404, "User not found");
        }
        Err(error) => {
            tracing::error!(%error, "failed to look up user");
            return message(404, "User not found");
        }
    };

    let session = match create_session(&user.id, settings.snapshot().session_length, false).await {
        Ok(session) => session,
        Err(error) => {
            tracing::error!(%error, "failed to add session");
            return message(500, "Failed to add session to db");
        }
    };
    if cfg!(debug_assertions) {
        tracing::info!(
            target: "untamo_qr",
            "qr login success email={} active={}",
            user.email.as_str(),
            user.active,
        );
    }

    data(LogInResponse {
        token: session.token,
        ws_token: session.ws_token,
        email: user.email,
        screen_name: user.screen_name,
        first_name: user.first_name,
        last_name: user.last_name,
        admin: user.admin,
        owner: user.owner,
        active: user.active,
        time: session.time,
        ws_pair: session.ws_pair,
    })
}

pub async fn get_qr_token(request: Request) -> Response {
    let Some(context) = crate::http::middleware::session_context(&request) else {
        return message(401, "Unauthorized");
    };

    let user_id = context.session.user_id.clone();
    let qr_token = generate_qr_token();
    let token_for_cleanup = qr_token.clone();

    let inserted = create!(QrToken {
        token: qr_token.clone(),
        user: user_id,
        time: now_ms() + 25_000,
    })
    .await;

    if let Err(error) = inserted {
        tracing::error!(%error, "failed to add qr token");
        return message(500, "Failed to add qr to db");
    }

    drop(laravel::task::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(26)).await;
        let _ = QrToken::query()
            .filter(QrToken::token.eq(&token_for_cleanup))
            .delete()
            .await;
    }));

    let pairing_server = pairing_server_from_request(&request);
    if cfg!(debug_assertions) {
        tracing::info!(
            target: "untamo_qr",
            "qr token issued user_id={} token_len={} token={} pairing_server={}",
            context.session.user_id.as_str(),
            qr_token.chars().count(),
            qr_token_preview(&qr_token),
            pairing_server,
        );
    }
    data(json!({ "qrToken": qr_token, "server": pairing_server }))
}

pub async fn activation_captcha(store: Inject<CaptchaStore>, request: Request) -> Response {
    let Some(token) = request.header("token") else {
        return message(401, "Unauthorized");
    };
    let token = token.to_owned();

    match find_session(&token, false, false).await {
        Ok(Some(_)) => {}
        Ok(None) => return message(401, "Unauthorized"),
        Err(error) => {
            tracing::error!(%error, "failed to look up session");
            return message(401, "Unauthorized");
        }
    }

    let (answer, png_bytes) = crate::support::captcha::generate_captcha();
    // Replace any previous unanswered challenge for this session (for example
    // after a failed activation submission) so the client can request a fresh one.
    store.insert(token, answer);

    crate::http::wire::negotiated_bytes_response(&request, png_bytes, "image/png")
}

pub async fn activate_account(store: Inject<CaptchaStore>, request: Request) -> Response {
    let Ok(activation) = parse_body::<ActivationRequest>(&request) else {
        return message(400, "Bad request");
    };
    if !activation.accepted {
        return message(400, "Bad captcha");
    }

    let token = request.header("token").unwrap_or_default().to_owned();
    let Some(expected) = store.take(&token) else {
        return message(400, "Bad captcha");
    };
    if expected.is_empty() || !constant_time_eq(activation.captcha.trim(), &expected) {
        return message(400, "Bad captcha");
    }

    let found = match find_session(&token, false, false).await {
        Ok(found) => found,
        Err(error) => {
            tracing::error!(%error, "failed to look up session");
            return message(401, "Unauthorized");
        }
    };
    let Some((_session, user)) = found else {
        return message(401, "Unauthorized");
    };

    let verification = activation.verification.trim();
    if user.active {
        return message(400, "User is already active");
    }
    if user.activate.is_empty() || !constant_time_eq(&user.activate, verification) {
        return message(400, "Wrong verification");
    }

    let user_id = user.id.clone();
    let updated = db::query!(
        "UPDATE users SET Active = 1, Activate = '' WHERE ID = {user_id} AND Active = 0 AND Activate = {verification}"
    )
    .update()
    .await;
    match updated {
        Ok(0) => return message(400, "Wrong verification"),
        Ok(_) => {}
        Err(error) => {
            tracing::error!(%error, "failed to activate user");
            return message(500, "Failed to update user");
        }
    }

    ok_message("User activated")
}

pub async fn forgot_password(settings: Inject<Settings>, Params(param): Params<EmailParam>) -> Response {
    let email = param.email.trim();
    let user = match User::query().filter(User::email.eq(email)).first().await {
        Ok(Some(user)) => user,
        Ok(None) => return ok_message("Reset token sent"),
        Err(error) => {
            tracing::error!(%error, "failed to look up user");
            return ok_message("Reset token sent");
        }
    };

    let reset_token = generate_token(18).chars().take(18).collect::<String>();
    let mut user = user;
    if let Err(error) = update!(user {
        password_reset_token: reset_token.clone(),
        password_reset_request_time: now_ms()
    })
    .await
    {
        tracing::error!(%error, "failed to update user");
        return message(500, "Failed to update user");
    }

    let config = settings.snapshot();
    let recipient = user.email.clone();
    let token_for_mail = reset_token.clone();
    drop(laravel::task::spawn(async move {
        let body = format!(
            "You have 10 minutes left to change your password. Your password reset code for Untamo is: {token_for_mail}"
        );
        emailer::send_with_config(config, "Reset your password", &body, &recipient).await;
    }));

    ok_message("Reset token sent")
}

pub async fn reset_password(ws_hub: Inject<WsHub>, request: Request) -> Response {
    let Ok(mut reset) = parse_body::<ResetPasswordRequest>(&request) else {
        return message(400, "Bad request");
    };
    reset.email = reset.email.trim().to_owned();
    reset.password_reset_token = reset.password_reset_token.trim().to_owned();

    let user = match User::query().filter(User::email.eq(&reset.email)).first().await {
        Ok(Some(user)) => user,
        Ok(None) => return message(400, "Wrong reset token"),
        Err(error) => {
            tracing::error!(%error, "failed to look up user");
            return message(400, "Wrong reset token");
        }
    };

    if user.password_reset_token.is_empty()
        || reset.password_reset_token.is_empty()
        || !constant_time_eq(&user.password_reset_token, &reset.password_reset_token)
    {
        return message(400, "Wrong reset token");
    }
    if reset.password != reset.confirm_password {
        return message(400, "Passwords don't match");
    }
    if user.password_reset_request_time + 605_000 < now_ms() {
        return message(400, "Reset token expired");
    }
    if !check_edit_password(
        &reset.confirm_password,
        &user.email,
        &user.first_name,
        &user.last_name,
        &user.screen_name,
    ) {
        return message(400, "Redundant password");
    }
    if let Err(error_message) = check_password_strength(&reset.password) {
        return message(400, error_message);
    }

    let password_hash = match hash_password(&reset.password).await {
        Ok(hash) => hash,
        Err(error) => {
            tracing::error!(%error, "failed to hash password");
            return message(500, "Failed to hash password");
        }
    };

    let user_id = user.id.clone();
    let reset_token = reset.password_reset_token.clone();
    let cutoff = now_ms().saturating_sub(605_000);
    let updated = db::query!(
        "UPDATE users SET Password = {password_hash}, PasswordResetToken = '', PasswordResetRequestTime = 0 WHERE ID = {user_id} AND PasswordResetToken = {reset_token} AND PasswordResetRequestTime >= {cutoff}"
    )
    .update()
    .await;
    match updated {
        Ok(0) => return message(400, "Wrong reset token"),
        Ok(_) => {}
        Err(error) => {
            tracing::error!(%error, "failed to update user");
            return message(500, "Failed to update user");
        }
    }

    if let Err(error) = delete_user_sessions_with_ws(&ws_hub, &user.id).await {
        tracing::error!(%error, "failed to revoke sessions after password reset");
        return message(500, "Failed to revoke sessions");
    }

    ok_message("Password reset, Log in with your new password")
}

pub async fn resend_activation(settings: Inject<Settings>, Params(param): Params<EmailParam>) -> Response {
    let email = param.email.trim();
    let user = match User::query().filter(User::email.eq(email)).first().await {
        Ok(Some(user)) => user,
        Ok(None) => return ok_message("Activation code sent"),
        Err(error) => {
            tracing::error!(%error, "failed to look up user");
            return ok_message("Activation code sent");
        }
    };

    if user.active || user.activate.is_empty() {
        return ok_message("Activation code sent");
    }

    let config = settings.snapshot();
    let recipient = user.email.clone();
    let activation_code = user.activate.clone();
    drop(laravel::task::spawn(async move {
        let body = format!("Your activation code for Untamo is: {activation_code}");
        let sent = emailer::send_with_config(config, "Activate your account", &body, &recipient).await;
        if !sent {
            let _ = create!(QueuedEmail {
                user: recipient,
                success: false,
                subject: "Activate your account".to_owned(),
                body,
                time: now_ms(),
            })
            .await;
        }
    }));

    ok_message("Activation code sent")
}
