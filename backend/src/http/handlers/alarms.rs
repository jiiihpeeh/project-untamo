use laravel::db;
use laravel::prelude::*;
use serde::Deserialize;

use super::limits::valid_alarm_payload;
use super::macros::{parse_body_or_400, require_session};
use crate::http::response::{data, message, ok_message};
use crate::models::{Alarm, AlarmOut};
use crate::services::push::PushService;
use crate::services::reliability;
use crate::services::settings::Settings;
use crate::services::ws_hub::WsHub;
use crate::support::now_ms;
use crate::support::token::new_ulid;

#[derive(Debug, Deserialize)]
pub struct IdParam {
    pub id: String,
}

pub async fn index(request: Request) -> Response {
    let context = require_session!(&request);

    match Alarm::query()
        .filter(Alarm::user.eq(&context.session.user_id))
        .get()
        .await
    {
        Ok(alarms) => data(alarms.iter().map(Alarm::to_out).collect::<Vec<_>>()),
        Err(error) => {
            tracing::error!(%error, "failed to load alarms");
            data(Vec::<AlarmOut>::new())
        }
    }
}

pub async fn store(
    settings: Inject<Settings>,
    ws_hub: Inject<WsHub>,
    push: Inject<PushService>,
    request: Request,
) -> Response {
    let context = require_session!(&request, {
        reliability::record_alarm_create_failure();
    });

    let mut alarm_in = parse_body_or_400!(AlarmOut, &request, {
        reliability::record_alarm_create_failure();
    });
    alarm_in.label = alarm_in.label.trim().to_owned();
    if !valid_alarm_payload(&alarm_in) {
        reliability::record_alarm_create_failure();
        return message(400, "Bad request");
    }
    let requested_id = alarm_in.id.trim().to_owned();
    let client_id = if requested_id.is_empty() {
        None
    } else if requested_id.len() > 64 || !requested_id.chars().all(|ch| ch.is_ascii_alphanumeric()) {
        reliability::record_alarm_create_failure();
        return message(400, "Bad request");
    } else {
        Some(requested_id)
    };
    if let Some(key) = &client_id {
        match Alarm::query()
            .filter(Alarm::user.eq(&context.session.user_id))
            .filter(Alarm::client_key.eq(key))
            .first()
            .await
        {
            Ok(Some(existing)) => return data(existing.to_out()),
            Ok(None) => {}
            Err(error) => {
                reliability::record_alarm_create_failure();
                tracing::error!(%error, "failed to check idempotent alarm id");
                return message(500, "Failed to add alarm to db");
            }
        }
    }

    let count = match Alarm::query()
        .filter(Alarm::user.eq(&context.session.user_id))
        .count()
        .await
    {
        Ok(count) => count,
        Err(error) => {
            reliability::record_alarm_create_failure();
            tracing::error!(%error, "failed to count alarms");
            return message(500, "Failed to add alarm to db");
        }
    };
    let max_alarms = u64::from(settings.snapshot().quotas.max_alarms_per_user);
    if count >= max_alarms {
        reliability::record_alarm_create_failure();
        return message(400, "Too many alarms");
    }

    let modified = now_ms();
    let alarm = match Alarm::create()
        .id(new_ulid())
        .occurrence(alarm_in.occurrence.clone())
        .time(Alarm::pack_time(&alarm_in))
        .weekdays(Alarm::pack_weekdays(&alarm_in))
        .date(Alarm::pack_date(&alarm_in))
        .label(alarm_in.label.clone())
        .devices(Alarm::pack_devices(&alarm_in))
        .snooze(Alarm::pack_snooze(&alarm_in))
        .tune(alarm_in.tune.clone())
        .active(alarm_in.active)
        .user(context.session.user_id.clone())
        .modified(modified)
        .fingerprint(alarm_in.fingerprint.clone())
        .close_task(alarm_in.close_task)
        .offline(false)
        .client_key(client_id.clone())
        .await
    {
        Ok(alarm) => alarm,
        Err(error) => {
            if let Some(key) = &client_id
                && let Ok(Some(existing)) = Alarm::query()
                    .filter(Alarm::user.eq(&context.session.user_id))
                    .filter(Alarm::client_key.eq(key))
                    .first()
                    .await
            {
                return data(existing.to_out());
            }
            reliability::record_alarm_create_failure();
            tracing::error!(%error, "failed to add alarm");
            return message(500, "Failed to add alarm to db");
        }
    };

    reliability::record_alarm_create();
    let out = alarm.to_out();
    ws_hub.broadcast(&context.session.user_id, &context.session.ws_token, "alarmAdd", &out);
    push.notify(&context.session.user_id, &context.session.id);
    data(out)
}

pub async fn update(
    ws_hub: Inject<WsHub>,
    push: Inject<PushService>,
    Params(param): Params<IdParam>,
    request: Request,
) -> Response {
    let context = require_session!(&request, {
        reliability::record_alarm_update_failure();
    });

    let mut alarm_in = parse_body_or_400!(AlarmOut, &request, {
        reliability::record_alarm_update_failure();
    });
    alarm_in.label = alarm_in.label.trim().to_owned();
    if !valid_alarm_payload(&alarm_in) {
        reliability::record_alarm_update_failure();
        return message(400, "Bad request");
    }
    if param.id != alarm_in.id {
        reliability::record_alarm_update_failure();
        return message(400, "Bad request");
    }

    let alarm_id = param.id.clone();
    let occurrence = alarm_in.occurrence.clone();
    let time = Alarm::pack_time(&alarm_in);
    let weekdays = Alarm::pack_weekdays(&alarm_in);
    let date = Alarm::pack_date(&alarm_in);
    let label = alarm_in.label.clone();
    let devices = Alarm::pack_devices(&alarm_in);
    let snooze = Alarm::pack_snooze(&alarm_in);
    let tune = alarm_in.tune.clone();
    let active = alarm_in.active;
    let user_id = context.session.user_id.clone();
    let received_at = now_ms();
    let fingerprint = alarm_in.fingerprint.clone();
    let close_task = alarm_in.close_task;
    let offline = false;

    let result = db::query!(
        "UPDATE alarms SET Occurrence = {occurrence}, Time = {time}, Weekdays = {weekdays}, Date = {date}, Label = {label}, Devices = {devices}, Snooze = {snooze}, Tune = {tune}, Active = {active}, User = {user_id}, Modified = CASE WHEN Modified >= {received_at} THEN Modified + 1 ELSE {received_at} END, Fingerprint = {fingerprint}, CloseTask = {close_task}, Offline = {offline} WHERE ID = {alarm_id} AND User = {user_id} RETURNING Modified"
    )
    .update_returning()
    .await;

    let modified = match result {
        Ok(Some(row)) => match row.try_get::<i64>("Modified") {
            Ok(value) => value,
            Err(error) => {
                reliability::record_alarm_update_failure();
                tracing::error!(%error, "failed to read updated alarm timestamp");
                return message(500, "Failed to edit alarm in db");
            }
        },
        Ok(None) => {
            reliability::record_alarm_update_failure();
            return message(404, "Alarm not found");
        }
        Err(error) => {
            reliability::record_alarm_update_failure();
            tracing::error!(%error, "failed to edit alarm");
            return message(500, "Failed to edit alarm in db");
        }
    };

    reliability::record_alarm_update();
    let out = AlarmOut { modified, ..alarm_in };
    ws_hub.broadcast(&context.session.user_id, &context.session.ws_token, "alarmEdit", &out);
    push.notify(&context.session.user_id, &context.session.id);
    data(out)
}

pub async fn destroy(
    ws_hub: Inject<WsHub>,
    push: Inject<PushService>,
    Params(param): Params<IdParam>,
    request: Request,
) -> Response {
    let context = require_session!(&request, {
        reliability::record_alarm_delete_failure();
    });

    let alarm_id = param.id;
    let user_id = context.session.user_id.clone();
    let result = db::query!("DELETE FROM alarms WHERE ID = {alarm_id} AND User = {user_id}")
        .delete()
        .await;
    match result {
        Ok(0) => {
            reliability::record_alarm_delete_failure();
            return message(404, "Alarm not found");
        }
        Ok(_) => {}
        Err(error) => {
            reliability::record_alarm_delete_failure();
            tracing::error!(%error, "failed to delete alarm");
            return message(500, "Failed to delete alarm from db");
        }
    }

    reliability::record_alarm_delete();
    ws_hub.broadcast(
        &context.session.user_id,
        &context.session.ws_token,
        "alarmDelete",
        &alarm_id,
    );
    push.notify(&user_id, &context.session.id);
    ok_message("Alarm deleted")
}
