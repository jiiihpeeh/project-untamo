use axum::body::Body;
use axum::http::{StatusCode, header};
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

/// Upper bound for countdown durations accepted from clients (100 years).
const MAX_TIMER_DURATION_MS: u64 = 100 * 365 * 24 * 60 * 60 * 1000;

fn normalize_timer(mut timer: TimerOut, now: i64) -> TimerOut {
    timer.title = timer.title.trim().to_owned();
    if timer.kind == "countdown" {
        timer.kind = "countdown".to_owned();
        timer.laps.clear();
        timer.duration_ms = timer.duration_ms.min(MAX_TIMER_DURATION_MS);
        if timer.duration_ms == 0 {
            timer.duration_ms = timer.remaining_ms.min(MAX_TIMER_DURATION_MS);
        }
        timer.remaining_ms = timer.remaining_ms.min(timer.duration_ms);
        if timer.running {
            let max_duration = i64::try_from(timer.duration_ms).unwrap_or(i64::MAX);
            let max_ends_at = now.saturating_add(max_duration);
            if timer.ends_at <= 0 {
                let remaining = i64::try_from(timer.remaining_ms).unwrap_or(i64::MAX);
                timer.ends_at = now.saturating_add(remaining);
            }
            timer.ends_at = timer.ends_at.min(max_ends_at);
            let remaining = timer.ends_at.saturating_sub(now).max(0) as u64;
            if remaining == 0 {
                timer.running = false;
                timer.ends_at = 0;
                timer.remaining_ms = 0;
            } else {
                timer.remaining_ms = remaining.min(timer.duration_ms);
            }
        } else {
            timer.ends_at = 0;
        }
        let duration_ms = timer.duration_ms;
        timer.remaining_ms = timer.remaining_ms.min(duration_ms);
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
    let devices = serde_json::to_string(&timer_in.devices).unwrap_or_else(|_| "[]".to_owned());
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
        .devices(devices)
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
    let devices = serde_json::to_string(&out.devices).unwrap_or_else(|_| "[]".to_owned());
    let user_id = context.session.user_id.clone();
    let kind = out.kind.clone();
    let duration_ms = out.duration_ms.min(i64::MAX as u64) as i64;
    let remaining_ms = out.remaining_ms.min(i64::MAX as u64) as i64;
    let running = out.running;
    let ends_at = out.ends_at;

    let result = db::query!(
        "UPDATE timers SET Title = {title}, Laps = {laps}, Kind = {kind}, DurationMs = {duration_ms}, RemainingMs = {remaining_ms}, Running = {running}, EndsAt = {ends_at}, Updated = {now}, Devices = {devices} WHERE ID = {timer_id} AND User = {user_id}"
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

pub async fn export_stopwatch_xlsx(request: Request) -> Response {
    let Some(context) = session_context(&request) else {
        return message(401, "Unauthorized");
    };

    let timers = match Timer::query()
        .filter(Timer::user.eq(&context.session.user_id))
        .get()
        .await
    {
        Ok(timers) => timers,
        Err(error) => {
            tracing::error!(%error, "failed to load timers for export");
            return message(500, "Failed to load timers");
        }
    };

    let mut stopwatches: Vec<TimerOut> = timers
        .iter()
        .map(Timer::to_out)
        .filter(|timer| timer.kind == "stopwatch")
        .collect();
    stopwatches.sort_by(|left, right| left.created.cmp(&right.created).then_with(|| left.id.cmp(&right.id)));
    let rows = stopwatch_rows(&stopwatches);
    let bytes = crate::support::xlsx::stopwatch_xlsx(&rows);
    let response = axum::http::Response::builder()
        .status(StatusCode::OK)
        .header(
            header::CONTENT_TYPE,
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        )
        .header(
            header::CONTENT_DISPOSITION,
            "attachment; filename=\"untamo-stopwatch.xlsx\"",
        )
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from(bytes))
        .unwrap_or_else(|_| axum::http::Response::new(Body::empty()));
    Response::from_http(response)
}

fn stopwatch_rows(timers: &[TimerOut]) -> Vec<[String; 7]> {
    let mut rows = Vec::new();
    for session in timers {
        let title = if session.title.trim().is_empty() {
            "Timer".to_owned()
        } else {
            session.title.trim().to_owned()
        };
        let created = format_created_utc(session.created);
        if session.laps.is_empty() {
            rows.push([
                title,
                created,
                "0".to_owned(),
                format_stopwatch(0),
                format_stopwatch(0),
                "0".to_owned(),
                "0".to_owned(),
            ]);
            continue;
        }
        for (index, total) in session.laps.iter().copied().enumerate() {
            let previous = if index == 0 { 0 } else { session.laps[index - 1] };
            let split = total.saturating_sub(previous);
            rows.push([
                title.clone(),
                created.clone(),
                (index + 1).to_string(),
                format_stopwatch(split),
                format_stopwatch(total),
                split.to_string(),
                total.to_string(),
            ]);
        }
    }
    rows
}

fn format_stopwatch(ms: u64) -> String {
    let hours = ms / 3_600_000;
    let minutes = (ms / 60_000) % 60;
    let seconds = (ms / 1000) % 60;
    let centiseconds = (ms % 1000) / 10;
    if hours > 0 {
        format!("{hours:02}:{minutes:02}:{seconds:02}.{centiseconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}.{centiseconds:02}")
    }
}

fn format_created_utc(ms: i64) -> String {
    let ms = ms.max(0);
    let days = ms / 86_400_000;
    let rem = ms % 86_400_000;
    let hours = rem / 3_600_000;
    let minutes = (rem % 3_600_000) / 60_000;
    let seconds = (rem % 60_000) / 1000;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02} {hours:02}:{minutes:02}:{seconds:02} UTC")
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}
