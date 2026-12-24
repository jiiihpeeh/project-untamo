use laravel::db;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde::{Deserialize, Serialize};

use crate::http::auth::{delete_admin_for_user, delete_user_sessions_with_ws};
use crate::http::middleware::{admin_context, session_context};
use crate::http::response::{data, message, parse_body};
use crate::models::{Admin, Device, User};
use crate::services::push::PushService;
use crate::services::reliability;
use crate::services::settings::{OwnerSettings, Settings};
use crate::services::ws_hub::WsHub;
use crate::support::now_ms;
use crate::support::password::verify_password;
use crate::support::token::generate_token;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct AdminLogIn {
    pub password: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminData {
    pub admin_token: String,
    pub time: i64,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct AdminRequest {
    pub active: bool,
    pub admin: bool,
}

#[derive(Debug, Deserialize)]
pub struct IdParam {
    pub id: String,
}

pub async fn login(request: Request) -> Response {
    let Some(context) = session_context(&request) else {
        return message(401, "Unauthorized");
    };
    if !context.user.admin {
        return message(401, "Unauthorized");
    }

    let Ok(body) = parse_body::<AdminLogIn>(&request) else {
        return message(400, "Bad request");
    };
    if !verify_password(&body.password, context.user.password.as_str()).await {
        return message(401, "Wrong password or failed to hash password");
    }

    let admin_token = generate_token(128);
    let time = now_ms() + 600_000;
    let user_id = context.user.id.clone();

    let token_for_cleanup = admin_token.clone();
    let created = db::transaction(async |_| {
        Admin::query().filter(Admin::user_id.eq(&user_id)).delete().await?;
        create!(Admin {
            token: admin_token.clone(),
            user_id: user_id.clone(),
            time,
        })
        .await
    })
    .await;

    if let Err(error) = created {
        tracing::error!(%error, "failed to add admin session");
        return message(500, "Failed to add admin to db");
    }

    drop(laravel::task::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(601)).await;
        let _ = Admin::query()
            .filter(Admin::token.eq(&token_for_cleanup))
            .delete()
            .await;
    }));

    data(AdminData { admin_token, time })
}

pub async fn get_users(request: Request) -> Response {
    if admin_context(&request).is_none() {
        return message(401, "Unauthorized");
    }

    match User::query().get().await {
        Ok(users) => data(users.iter().map(User::to_out).collect::<Vec<_>>()),
        Err(error) => {
            tracing::error!(%error, "failed to load users");
            message(500, "Failed to get users")
        }
    }
}

pub async fn edit_user_state(
    ws_hub: Inject<WsHub>,
    push: Inject<PushService>,
    Params(param): Params<IdParam>,
    request: Request,
) -> Response {
    let Some(context) = admin_context(&request) else {
        return message(401, "Unauthorized");
    };
    if !context.user.owner {
        return message(401, "Unauthorized");
    }

    let Ok(body) = parse_body::<AdminRequest>(&request) else {
        return message(400, "Bad request");
    };

    let target = match User::query().filter(User::id.eq(&param.id)).first().await {
        Ok(Some(user)) => user,
        Ok(None) => return message(404, "User not found"),
        Err(error) => {
            tracing::error!(%error, "failed to look up user");
            return message(404, "User not found");
        }
    };
    if target.owner {
        return message(401, "Unauthorized");
    }

    let mut target = target;
    if let Err(error) = update!(target {
        admin: body.admin,
        active: body.active,
    })
    .await
    {
        tracing::error!(%error, "failed to update user");
        return message(500, "Failed to update user");
    }

    let out = target.to_out();
    ws_hub.broadcast_all(&target.id, "userEdit", &out);

    if (!body.admin || !body.active)
        && let Err(error) = delete_admin_for_user(&target.id).await
    {
        tracing::error!(%error, "failed to revoke admin session");
        return message(500, "Failed to revoke admin session");
    }

    if !body.active {
        if delete_user_sessions_with_ws(&ws_hub, &target.id).await.is_err() {
            return message(500, "Failed to delete user sessions");
        }
    } else {
        push.notify(&target.id, "");
    }

    match User::query().get().await {
        Ok(users) => data(users.iter().map(User::to_out).collect::<Vec<_>>()),
        Err(error) => {
            tracing::error!(%error, "failed to load users");
            message(500, "Failed to get users")
        }
    }
}

pub async fn remove_user(ws_hub: Inject<WsHub>, Params(param): Params<IdParam>, request: Request) -> Response {
    let Some(context) = admin_context(&request) else {
        return message(401, "Unauthorized");
    };
    if !context.user.owner {
        return message(401, "Unauthorized");
    }

    let target = match User::query().filter(User::id.eq(&param.id)).first().await {
        Ok(Some(user)) => user,
        Ok(None) => return message(404, "User not found"),
        Err(error) => {
            tracing::error!(%error, "failed to look up user");
            return message(404, "User not found");
        }
    };
    if target.owner {
        return message(401, "Unauthorized");
    }

    let user_id = target.id.clone();
    if let Err(error) = delete_admin_for_user(&user_id).await {
        tracing::error!(%error, "failed to revoke admin session");
        return message(500, "Failed to delete user");
    }
    if let Err(error) = User::query().filter(User::id.eq(&user_id)).delete().await {
        tracing::error!(%error, "failed to delete user");
        return message(500, "Failed to delete user");
    }
    if delete_user_sessions_with_ws(&ws_hub, &user_id).await.is_err() {
        return message(500, "Failed to delete user sessions");
    }

    let _ = crate::models::Alarm::query()
        .filter(crate::models::Alarm::user.eq(&user_id))
        .delete()
        .await;
    let _ = Device::query().filter(Device::user.eq(&user_id)).delete().await;
    let _ = crate::models::Timer::query()
        .filter(crate::models::Timer::user.eq(&user_id))
        .delete()
        .await;
    let _ = crate::models::WebColor::query()
        .filter(crate::models::WebColor::user.eq(&user_id))
        .delete()
        .await;

    match User::query().get().await {
        Ok(users) => data(users.iter().map(User::to_out).collect::<Vec<_>>()),
        Err(error) => {
            tracing::error!(%error, "failed to load users");
            message(500, "Failed to get users")
        }
    }
}

async fn current_owner_settings(settings: &Settings) -> OwnerSettings {
    let mut snapshot = settings.snapshot();
    if snapshot.owner_id.is_empty()
        && let Ok(Some(owner)) = User::query().filter(User::owner.eq(true)).first().await
    {
        settings.set_owner_id(&owner.id);
        snapshot.owner_id = owner.id;
    }
    snapshot
}

pub async fn get_owner_settings(settings: Inject<Settings>, request: Request) -> Response {
    let Some(context) = admin_context(&request) else {
        return message(401, "Unauthorized");
    };
    if !context.user.owner {
        return message(401, "Unauthorized");
    }

    let mut snapshot = current_owner_settings(&settings).await;
    snapshot.password.clear();
    data(snapshot)
}

pub async fn reliability_status(request: Request) -> Response {
    let Some(context) = admin_context(&request) else {
        return message(401, "Unauthorized");
    };
    if !context.user.owner {
        return message(401, "Unauthorized");
    }
    data(reliability::snapshot())
}

pub async fn push_status(push: Inject<PushService>, request: Request) -> Response {
    let Some(context) = admin_context(&request) else {
        return message(401, "Unauthorized");
    };
    if !context.user.owner {
        return message(401, "Unauthorized");
    }

    match push.status().await {
        Ok(status) => data(status),
        Err(error) => {
            tracing::error!(%error, "failed to load push status");
            message(500, "Failed to get push status")
        }
    }
}

pub async fn set_owner_settings(settings: Inject<Settings>, request: Request) -> Response {
    let Some(context) = admin_context(&request) else {
        return message(401, "Unauthorized");
    };
    if !context.user.owner {
        return message(401, "Unauthorized");
    }

    let Ok(mut next) = parse_body::<OwnerSettings>(&request) else {
        return message(400, "Bad request");
    };
    next.owner_id = next.owner_id.trim().to_owned();
    next.email = next.email.trim().to_owned();
    next.email_identity = next.email_identity.trim().to_owned();
    next.email_server = next.email_server.trim().to_owned();
    next.database_path = next.database_path.trim().to_owned();
    next.database_type = next.database_type.trim().to_owned();

    let current = current_owner_settings(&settings).await;
    if next.password.is_empty() {
        next.password = current.password;
    }
    let mut updated = match settings.update(next) {
        Ok(updated) => updated,
        Err(error) => {
            tracing::error!(%error, "failed to save owner settings");
            return message(500, "Failed to save owner settings");
        }
    };
    updated.password.clear();
    data(updated)
}
