use laravel::prelude::*;
use serde::Deserialize;

use crate::http::middleware::session_context;
use crate::http::response::{data, message, ok_message, parse_json};
use crate::models::{Timer, TimerOut};
use crate::services::push::PushService;
use crate::services::ws_hub::WsHub;
use crate::support::now_ms;
use crate::support::token::new_ulid;

#[derive(Debug, Deserialize)]
pub struct IdParam {
    pub id: String,
}

pub async fn index(request: Request) -> Response {
    let Some(context) = session_context(&request) else {
        return message(401, "Unauthorized");
    };

    match Timer::query()
        .filter(Timer::user.eq(&context.session.user_id))
        .get()
        .await
    {
        Ok(timers) => data(timers.iter().map(Timer::to_out).collect::<Vec<_>>()),
        Err(error) => {
            tracing::error!(%error, "failed to load timers");
            data(Vec::<TimerOut>::new())
        }
    }
}

pub async fn store(ws_hub: Inject<WsHub>, push: Inject<PushService>, request: Request) -> Response {
    let Some(context) = session_context(&request) else {
        return message(401, "Unauthorized");
    };

    let Ok(timer_in) = parse_json::<TimerOut>(&request) else {
        return message(400, "Bad request");
    };

    let laps = serde_json::to_string(&timer_in.laps).unwrap_or_else(|_| "[]".to_owned());
    let timer = match Timer::create()
        .id(new_ulid())
        .title(timer_in.title.clone())
        .laps(laps)
        .user(context.session.user_id.clone())
        .created(now_ms())
        .await
    {
        Ok(timer) => timer,
        Err(error) => {
            tracing::error!(%error, "failed to add timer");
            return message(500, format!("Failed to add timer to db: {error}"));
        }
    };

    let out = timer.to_out();
    ws_hub.broadcast(&context.session.user_id, &context.session.ws_token, "timerAdd", &out);
    push.notify(&context.session.user_id, &context.session.id);
    data(out)
}

pub async fn destroy(
    ws_hub: Inject<WsHub>,
    push: Inject<PushService>,
    Params(param): Params<IdParam>,
    request: Request,
) -> Response {
    let Some(context) = session_context(&request) else {
        return message(401, "Unauthorized");
    };

    let existing = Timer::query().filter(Timer::id.eq(&param.id)).first().await;
    match existing {
        Ok(Some(existing)) if existing.user == context.session.user_id => {}
        Ok(_) => return message(500, "Failed to delete timer from db"),
        Err(error) => {
            tracing::error!(%error, "failed to look up timer");
            return message(500, "Failed to delete timer from db");
        }
    }

    let timer_id = param.id;
    let result = Timer::query().filter(Timer::id.eq(&timer_id)).delete().await;
    if let Err(error) = result {
        tracing::error!(%error, "failed to delete timer");
        return message(500, "Failed to delete timer from db");
    }

    ws_hub.broadcast(
        &context.session.user_id,
        &context.session.ws_token,
        "timerDelete",
        &timer_id,
    );
    push.notify(&context.session.user_id, &context.session.id);
    ok_message("Timer deleted")
}
