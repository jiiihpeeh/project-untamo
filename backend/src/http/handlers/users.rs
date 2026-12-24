use std::collections::HashMap;

use laravel::db;
use laravel::model::update;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::http::auth::{delete_admin_for_user, delete_other_user_sessions_with_ws};
use crate::http::handlers::auth::{EmailParam, RefreshTokenResponse};
use crate::http::middleware::session_context;
use crate::http::response::{data, message, ok_message, parse_body};
use crate::models::{Alarm, Device, EditUser, Timer, TimerOut, User, UserOut, WebColor};
use crate::services::push::PushService;
use crate::services::reliability;
use crate::services::settings::Settings;
use crate::services::ws_hub::WsHub;
use crate::support::is_valid_email;
use crate::support::now_ms;
use crate::support::password::{hash_password, verify_password};
use crate::support::strength::{check_edit_password, check_password_strength};
use crate::support::token::{TOKEN_STRING_LENGTH, WS_PAIR_LENGTH, WS_TOKEN_STRING_LENGTH, generate_token};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CardColors {
    pub inactive: String,
    pub even: String,
    pub odd: String,
    pub background: String,
}

pub type WebColors = HashMap<String, CardColors>;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateResponse {
    pub user: UserOut,
    pub alarms: Vec<crate::models::AlarmOut>,
    pub devices: Vec<crate::models::DeviceOut>,
    pub timers: Vec<TimerOut>,
}

pub async fn get_user(request: Request) -> Response {
    let Some(context) = session_context(&request) else {
        return message(401, "Unauthorized");
    };

    match User::query().filter(User::id.eq(&context.user.id)).first().await {
        Ok(Some(user)) => data(user.to_out()),
        Ok(None) => message(404, "User not found"),
        Err(error) => {
            tracing::error!(%error, "failed to look up user");
            message(404, "User not found")
        }
    }
}

pub async fn get_update(request: Request) -> Response {
    reliability::record_sync_request();
    let Some(context) = session_context(&request) else {
        reliability::record_sync_failure();
        return message(401, "Unauthorized");
    };

    let user_id = context.session.user_id.clone();
    let user = context.user.to_out();
    let snapshot = db::transaction(async |_| {
        let alarms = Alarm::query().filter(Alarm::user.eq(&user_id)).get().await?;
        let devices = Device::query().filter(Device::user.eq(&user_id)).get().await?;
        let timers = Timer::query().filter(Timer::user.eq(&user_id)).get().await?;
        Ok(UpdateResponse {
            user: user.clone(),
            alarms: alarms.iter().map(Alarm::to_out).collect(),
            devices: devices.iter().map(Device::to_out).collect(),
            timers: timers.iter().map(Timer::to_out).collect(),
        })
    })
    .await;

    match snapshot {
        Ok(update) => data(update),
        Err(error) => {
            reliability::record_sync_failure();
            tracing::error!(%error, "failed to load update snapshot");
            message(500, "Failed to load update")
        }
    }
}

pub async fn is_session_valid() -> Response {
    ok_message("Session is valid")
}

pub async fn update_ws_token(ws_hub: Inject<WsHub>, request: Request) -> Response {
    let Some(context) = session_context(&request) else {
        return message(401, "Unauthorized");
    };

    let ws_token = generate_token(WS_TOKEN_STRING_LENGTH);
    let old_ws_token = context.session.ws_token.clone();
    let session_id = context.session.id.clone();
    let result =
        db::query!("UPDATE sessions SET WsToken = {ws_token} WHERE ID = {session_id} AND WsToken = {old_ws_token}")
            .update()
            .await;
    match result {
        Ok(0) => return message(409, "Session changed"),
        Ok(_) => {}
        Err(error) => {
            tracing::error!(%error, "failed to update session");
            return message(500, "Failed to update session");
        }
    }
    ws_hub.disconnect(&old_ws_token);

    data(json!({ "wsToken": ws_token }))
}

pub async fn refresh_token(ws_hub: Inject<WsHub>, settings: Inject<Settings>, request: Request) -> Response {
    let Some(context) = session_context(&request) else {
        return message(401, "Unauthorized");
    };

    let user_id = context.user.id.clone();
    let session_length = settings.snapshot().session_length;
    let length = if session_length == 0 { 600_000 } else { session_length };

    let token = format!("{user_id}{}", generate_token(TOKEN_STRING_LENGTH));
    let ws_token = format!("{user_id}{}", generate_token(WS_TOKEN_STRING_LENGTH));
    let ws_pair = format!("{user_id}{}", generate_token(WS_PAIR_LENGTH));
    let time = now_ms() + length;
    let session_id = context.session.id.clone();
    let old_token = context.session.token.clone();
    let old_ws_token = context.session.ws_token.clone();
    let result = db::query!(
        "UPDATE sessions SET Token = {token}, WsToken = {ws_token}, WsPair = {ws_pair}, Time = {time} WHERE ID = {session_id} AND Token = {old_token} AND WsToken = {old_ws_token}"
    )
    .update()
    .await;
    match result {
        Ok(0) => return message(409, "Session changed"),
        Ok(_) => {}
        Err(error) => {
            tracing::error!(%error, "failed to update session");
            return message(500, "Failed to update session");
        }
    }
    ws_hub.disconnect(&old_ws_token);

    data(RefreshTokenResponse {
        token,
        time,
        ws_token,
        ws_pair,
    })
}

pub async fn edit_user(
    ws_hub: Inject<WsHub>,
    push: Inject<PushService>,
    Params(param): Params<EmailParam>,
    request: Request,
) -> Response {
    let Some(context) = session_context(&request) else {
        return message(401, "Unauthorized");
    };
    if param.email != context.user.email {
        return message(400, "Bad request");
    }

    let Ok(mut edit) = parse_body::<EditUser>(&request) else {
        return message(400, "Bad request");
    };
    edit.email = edit.email.trim().to_owned();
    edit.first_name = edit.first_name.trim().to_owned();
    edit.last_name = edit.last_name.trim().to_owned();
    edit.screen_name = edit.screen_name.trim().to_owned();
    if !is_valid_email(&edit.email) {
        return message(400, "Email is not valid");
    }

    let email_changed = edit.email != context.user.email;
    let changing_password = !edit.change_password.is_empty();
    if (email_changed || changing_password || !edit.password.is_empty())
        && !verify_password(&edit.password, context.user.password.as_str()).await
    {
        return message(400, "Wrong password or failed to hash password");
    }

    if email_changed {
        match User::query().filter(User::email.eq(&edit.email)).first().await {
            Ok(Some(existing)) if existing.id != context.user.id => {
                return message(400, "Email already in use");
            }
            Ok(_) => {}
            Err(error) => {
                tracing::error!(%error, "failed to check email");
                return message(500, "Failed to update user");
            }
        }
    }

    let password_hash = if changing_password {
        if !check_edit_password(
            &edit.change_password,
            &edit.email,
            &edit.first_name,
            &edit.last_name,
            &edit.screen_name,
        ) {
            return message(400, "Redundant password");
        }
        if let Err(error_message) = check_password_strength(&edit.change_password) {
            return message(400, error_message);
        }
        match hash_password(&edit.change_password).await {
            Ok(hash) => hash,
            Err(error) => {
                tracing::error!(%error, "failed to hash password");
                return message(500, "Failed to hash password");
            }
        }
    } else {
        context.user.password.clone()
    };

    let clear_password_reset = email_changed || changing_password;
    let password_reset_token = if clear_password_reset {
        String::new()
    } else {
        context.user.password_reset_token.clone()
    };
    let password_reset_request_time = if clear_password_reset {
        0
    } else {
        context.user.password_reset_request_time
    };
    let mut user = context.user.clone();
    if let Err(error) = update!(user {
        email: edit.email.clone(),
        first_name: edit.first_name.clone(),
        last_name: edit.last_name.clone(),
        screen_name: edit.screen_name.clone(),
        password: password_hash,
        password_reset_token,
        password_reset_request_time,
    })
    .await
    {
        if db::is_unique_violation(&error) {
            return message(400, "Email already in use");
        }
        tracing::error!(%error, "failed to update user");
        return message(500, "Failed to update user");
    }

    if changing_password {
        if let Err(error) = delete_other_user_sessions_with_ws(&ws_hub, &user.id, &context.session.id).await {
            tracing::error!(%error, "failed to revoke other sessions after password change");
            return message(500, "Failed to revoke other sessions");
        }
        if let Err(error) = delete_admin_for_user(&user.id).await {
            tracing::error!(%error, "failed to revoke admin session after password change");
            return message(500, "Failed to revoke admin session");
        }
    }

    let out = user.to_out();
    ws_hub.broadcast(&user.id, &context.session.ws_token, "userEdit", out);
    push.notify(&user.id, &context.session.id);

    ok_message("User updated")
}

pub async fn get_web_colors(request: Request) -> Response {
    let Some(context) = session_context(&request) else {
        return message(401, "Unauthorized");
    };

    let stored = match WebColor::query()
        .filter(WebColor::user.eq(&context.user.id))
        .first()
        .await
    {
        Ok(Some(row)) => row.web_colors,
        Ok(None) => String::new(),
        Err(error) => {
            tracing::error!(%error, "failed to load web colors");
            return message(404, "User not found");
        }
    };

    if stored.is_empty() {
        return data(WebColors::new());
    }

    match serde_json::from_str::<WebColors>(&stored) {
        Ok(colors) => data(colors),
        Err(error) => {
            tracing::error!(%error, "failed to parse web colors");
            message(500, "Failed to unmarshal colors")
        }
    }
}

pub async fn set_web_colors(ws_hub: Inject<WsHub>, push: Inject<PushService>, request: Request) -> Response {
    let Some(context) = session_context(&request) else {
        return message(401, "Unauthorized");
    };

    let Ok(mut colors) = parse_body::<WebColors>(&request) else {
        return message(400, "Bad request");
    };
    colors.remove("Light");
    colors.remove("Dark");
    if colors.len() > 20 {
        return message(400, "Too large map");
    }

    let colors_json = match serde_json::to_string(&colors) {
        Ok(json) => json,
        Err(_) => return message(500, "Failed to set web colors"),
    };
    let user_id = context.user.id.clone();

    let result = db::query!(
        "INSERT INTO webColors (USER, WebColors) VALUES ({user_id}, {colors_json}) ON CONFLICT(USER) DO UPDATE SET WebColors = excluded.WebColors"
    )
    .insert()
    .await;

    if let Err(error) = result {
        tracing::error!(%error, "failed to save web colors");
        return message(500, "Failed to set web colors");
    }
    ws_hub.broadcast(
        &context.session.user_id,
        &context.session.ws_token,
        "webColors",
        &colors,
    );
    push.notify(&context.session.user_id, &context.session.id);

    ok_message("Web colors saved")
}
