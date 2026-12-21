use laravel::db;
use laravel::prelude::*;
use serde::Deserialize;

use crate::http::middleware::session_context;
use crate::http::response::{data, message, ok_message, parse_body};
use crate::models::{Timer, TimerOut};
use crate::services::push::PushService;
use crate::services::ws_hub::WsHub;
use crate::support::now_ms;
use crate::support::token::new_ulid;

#[derive(Debug, Deserialize)]
pub struct IdParam {
    pub id: String,
}

fn normalize_timer(mut timer: TimerOut, now: i64) -> TimerOut {
    if timer.kind == "countdown" {
        timer.kind = "countdown".to_owned();
        timer.laps.clear();
        if timer.duration_ms == 0 {
            timer.duration_ms = timer.remaining_ms;
        }
        timer.remaining_ms = timer.remaining_ms.min(timer.duration_ms);
        if timer.running {
            if timer.ends_at <= 0 {
                timer.ends_at = now.saturating_add(timer.remaining_ms as i64);
            }
            let remaining = (timer.ends_at - now).max(0) as u64;
            if remaining == 0 {
                timer.running = false;
                timer.ends_at = 0;
                timer.remaining_ms = 0;
            } else {
                timer.remaining_ms = remaining;
            }
        } else {
            timer.ends_at = 0;
        }
    } else {
        timer.kind = "stopwatch".to_owned();
        timer.duration_ms = 0;
        timer.remaining_ms = 0;
        timer.running = false;
        timer.ends_at = 0;
    }
    timer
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

    let Ok(timer_in) = parse_body::<TimerOut>(&request) else {
        return message(400, "Bad request");
    };

    let now = now_ms();
    let timer_in = normalize_timer(timer_in, now);
    let laps = serde_json::to_string(&timer_in.laps).unwrap_or_else(|_| "[]".to_owned());
    let timer = match Timer::create()
        .id(new_ulid())
        .title(timer_in.title.clone())
        .laps(laps)
        .user(context.session.user_id.clone())
        .created(now)
        .kind(timer_in.kind.clone())
        .duration_ms(timer_in.duration_ms.min(i64::MAX as u64) as i64)
        .remaining_ms(timer_in.remaining_ms.min(i64::MAX as u64) as i64)
        .running(timer_in.running)
        .ends_at(timer_in.ends_at)
        .updated(now)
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

pub async fn update(
    ws_hub: Inject<WsHub>,
    push: Inject<PushService>,
    Params(param): Params<IdParam>,
    request: Request,
) -> Response {
    let Some(context) = session_context(&request) else {
        return message(401, "Unauthorized");
    };

    let Ok(timer_in) = parse_body::<TimerOut>(&request) else {
        return message(400, "Bad request");
    };
    if param.id != timer_in.id || param.id.is_empty() {
        return message(400, "Bad request");
    }

    let existing = Timer::query().filter(Timer::id.eq(&param.id)).first().await;
    match existing {
        Ok(Some(existing)) if existing.user == context.session.user_id => {}
        Ok(_) => return message(500, "Failed to edit timer in db"),
        Err(error) => {
            tracing::error!(%error, "failed to look up timer");
            return message(500, "Failed to edit timer in db");
        }
    }

    let now = now_ms();
    let mut out = normalize_timer(timer_in, now);
    out.id = param.id.clone();
    out.updated = now;
    let timer_id = param.id.clone();
    let title = out.title.clone();
    let laps = serde_json::to_string(&out.laps).unwrap_or_else(|_| "[]".to_owned());
    let user_id = context.session.user_id.clone();
    let kind = out.kind.clone();
    let duration_ms = out.duration_ms.min(i64::MAX as u64) as i64;
    let remaining_ms = out.remaining_ms.min(i64::MAX as u64) as i64;
    let running = out.running;
    let ends_at = out.ends_at;

    let result = db::query!(
        "UPDATE timers SET Title = {title}, Laps = {laps}, Kind = {kind}, DurationMs = {duration_ms}, RemainingMs = {remaining_ms}, Running = {running}, EndsAt = {ends_at}, Updated = {now} WHERE ID = {timer_id} AND User = {user_id}"
    )
    .update()
    .await;

    if let Err(error) = result {
        tracing::error!(%error, "failed to edit timer");
        return message(500, "Failed to edit timer in db");
    }

    ws_hub.broadcast(&context.session.user_id, &context.session.ws_token, "timerUpdate", &out);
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
