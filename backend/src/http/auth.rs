use crate::models::{AdminSession, Session, User};
use crate::services::ws_hub::WsHub;
use crate::support::now_ms;

#[derive(Debug, Clone)]
pub struct SessionContext {
    pub session: Session,
    pub user: User,
}

#[derive(Debug, Clone)]
pub struct AdminContext {
    pub admin: AdminSession,
    pub user: User,
}

pub async fn find_session(
    token: &str,
    check_expiry: bool,
    require_active: bool,
) -> laravel::Result<Option<(Session, User)>> {
    let session = Session::query().filter(Session::token.eq(token)).first().await?;

    let Some(session) = session else {
        return Ok(None);
    };

    if check_expiry && session.time < now_ms() {
        let _ = Session::query().filter(Session::id.eq(&session.id)).delete().await;
        return Ok(None);
    }

    let user = User::query().filter(User::id.eq(&session.user_id)).first().await?;

    let Some(user) = user else {
        let _ = Session::query().filter(Session::id.eq(&session.id)).delete().await;
        return Ok(None);
    };

    if require_active && !user.active {
        return Ok(None);
    }

    Ok(Some((session, user)))
}

pub async fn find_session_by_ws_token(ws_token: &str) -> laravel::Result<Option<(Session, User)>> {
    let Some(session) = Session::query().filter(Session::ws_token.eq(ws_token)).first().await? else {
        return Ok(None);
    };

    if session.time < now_ms() {
        let _ = Session::query().filter(Session::id.eq(&session.id)).delete().await;
        return Ok(None);
    }

    let Some(user) = User::query().filter(User::id.eq(&session.user_id)).first().await? else {
        let _ = Session::query().filter(Session::id.eq(&session.id)).delete().await;
        return Ok(None);
    };

    if !user.active {
        return Ok(None);
    }

    Ok(Some((session, user)))
}

pub async fn find_admin_for_user(user: &User) -> laravel::Result<Option<AdminSession>> {
    let admin = Admin::query().filter(Admin::user_id.eq(&user.id)).first().await?;

    Ok(admin.map(|admin| AdminSession {
        token: admin.token,
        user_id: admin.user_id,
        time: admin.time,
    }))
}

use crate::models::Admin;

pub async fn delete_admin_for_user(user_id: &str) -> laravel::Result<()> {
    Admin::query().filter(Admin::user_id.eq(user_id)).delete().await?;
    Ok(())
}

pub async fn delete_session_by_token(token: &str) -> laravel::Result<()> {
    if let Some(session) = Session::query().filter(Session::token.eq(token)).first().await? {
        crate::services::push::delete_session_subscriptions(&session.id).await?;
        delete_admin_for_user(&session.user_id).await?;
    }
    Session::query().filter(Session::token.eq(token)).delete().await?;
    Ok(())
}

pub async fn delete_user_sessions(user_id: &str) -> laravel::Result<()> {
    crate::services::push::delete_user_subscriptions(user_id).await?;
    delete_admin_for_user(user_id).await?;
    Session::query().filter(Session::user_id.eq(user_id)).delete().await?;
    Ok(())
}

pub async fn disconnect_user_sockets(ws_hub: &WsHub, user_id: &str) -> laravel::Result<()> {
    let sessions = Session::query().filter(Session::user_id.eq(user_id)).get().await?;
    for session in sessions {
        ws_hub.disconnect(&session.ws_token);
    }
    Ok(())
}

pub async fn delete_user_sessions_with_ws(ws_hub: &WsHub, user_id: &str) -> laravel::Result<()> {
    disconnect_user_sockets(ws_hub, user_id).await?;
    delete_user_sessions(user_id).await
}

pub async fn delete_other_user_sessions_with_ws(
    ws_hub: &WsHub,
    user_id: &str,
    keep_session_id: &str,
) -> laravel::Result<()> {
    let sessions = Session::query().filter(Session::user_id.eq(user_id)).get().await?;
    for session in sessions {
        if session.id == keep_session_id {
            continue;
        }
        ws_hub.disconnect(&session.ws_token);
        delete_session_by_token(&session.token).await?;
    }
    Ok(())
}
