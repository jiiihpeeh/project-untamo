use laravel::http::{Next, Request, Response, middleware};

use crate::http::auth::{AdminContext, SessionContext, find_admin_for_user, find_session};
use crate::http::response::message;
use crate::services::reliability;
use crate::support::{constant_time_eq, now_ms};

pub fn session_context(request: &Request) -> Option<&SessionContext> {
    request.extension::<SessionContext>()
}

pub fn admin_context(request: &Request) -> Option<&AdminContext> {
    request.extension::<AdminContext>()
}

async fn authenticate_session(request: &Request) -> Option<(SessionContext, bool)> {
    let token = request.header("token")?;
    if token.is_empty() {
        reliability::record_auth_failure();
        return None;
    }

    match find_session(token, true, true).await {
        Ok(Some((session, user))) => {
            let is_owner = user.owner;
            Some((SessionContext { session, user }, is_owner))
        }
        Ok(None) => {
            reliability::record_auth_failure();
            None
        }
        Err(error) => {
            reliability::record_auth_failure();
            tracing::error!(%error, "failed to look up session");
            None
        }
    }
}

#[middleware]
pub async fn require_session(mut request: Request, next: Next) -> Response {
    let Some((context, _)) = authenticate_session(&request).await else {
        return message(401, "Unauthorized");
    };

    request.extensions_mut().insert(context);
    next.run(request).await
}

async fn authenticate_admin(request: &Request) -> Option<AdminContext> {
    let (session, _) = authenticate_session(request).await?;
    if !session.user.admin {
        return None;
    }

    let admin = match find_admin_for_user(&session.user).await {
        Ok(Some(admin)) => admin,
        Ok(None) => return None,
        Err(error) => {
            tracing::error!(%error, "failed to look up admin session");
            return None;
        }
    };

    if admin.time < now_ms() {
        let _ = crate::models::Admin::query()
            .filter(crate::models::Admin::user_id.eq(&session.user.id))
            .delete()
            .await;
        return None;
    }

    let admin_token = request.header("adminToken")?;
    if admin_token.is_empty() || !constant_time_eq(admin_token, &admin.token) {
        return None;
    }

    Some(AdminContext {
        admin,
        user: session.user,
    })
}

#[middleware]
pub async fn require_admin(mut request: Request, next: Next) -> Response {
    let Some(context) = authenticate_admin(&request).await else {
        return message(401, "Unauthorized");
    };

    request.extensions_mut().insert(context);
    next.run(request).await
}

#[middleware]
pub async fn require_owner(mut request: Request, next: Next) -> Response {
    let Some(context) = authenticate_admin(&request).await else {
        return message(401, "Unauthorized");
    };

    if !context.user.owner {
        return message(401, "Unauthorized");
    }

    request.extensions_mut().insert(context);
    next.run(request).await
}
