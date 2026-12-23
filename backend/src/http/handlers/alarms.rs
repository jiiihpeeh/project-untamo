use laravel::db;
use laravel::prelude::*;
use serde::Deserialize;

use crate::http::middleware::session_context;
use crate::http::response::{data, message, ok_message, parse_body};
use crate::models::{Alarm, AlarmOut};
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

pub async fn store(ws_hub: Inject<WsHub>, push: Inject<PushService>, request: Request) -> Response {
    let Some(context) = session_context(&request) else {
        return message(401, "Unauthorized");
    };

    let Ok(mut alarm_in) = parse_body::<AlarmOut>(&request) else {
        return message(400, "Bad request");
    };
    alarm_in.label = alarm_in.label.trim().to_owned();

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
        .modified(alarm_in.modified)
        .fingerprint(alarm_in.fingerprint.clone())
        .close_task(alarm_in.close_task)
        .offline(false)
        .await
    {
        Ok(alarm) => alarm,
        Err(error) => {
            tracing::error!(%error, "failed to add alarm");
            return message(500, "Failed to add alarm to db");
        }
    };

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
    let Some(context) = session_context(&request) else {
        return message(401, "Unauthorized");
    };

    let Ok(mut alarm_in) = parse_body::<AlarmOut>(&request) else {
        return message(400, "Bad request");
    };
    alarm_in.label = alarm_in.label.trim().to_owned();
    if param.id != alarm_in.id {
        return message(400, "Bad request");
    }

    let existing = Alarm::query().filter(Alarm::id.eq(&param.id)).first().await;
    match existing {
        Ok(Some(existing)) if existing.user == context.session.user_id => {}
        Ok(_) => return message(500, "Failed to edit alarm in db"),
        Err(error) => {
            tracing::error!(%error, "failed to look up alarm");
            return message(500, "Failed to edit alarm in db");
        }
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
    let modified = now_ms();
    let fingerprint = alarm_in.fingerprint.clone();
    let close_task = alarm_in.close_task;
    let offline = false;

    let result = db::query!(
        "UPDATE alarms SET Occurrence = {occurrence}, Time = {time}, Weekdays = {weekdays}, Date = {date}, Label = {label}, Devices = {devices}, Snooze = {snooze}, Tune = {tune}, Active = {active}, User = {user_id}, Modified = {modified}, Fingerprint = {fingerprint}, CloseTask = {close_task}, Offline = {offline} WHERE ID = {alarm_id} AND User = {user_id}"
    )
    .update()
    .await;

    if let Err(error) = result {
        tracing::error!(%error, "failed to edit alarm");
        return message(500, "Failed to edit alarm in db");
    }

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
    let Some(context) = session_context(&request) else {
        return message(401, "Unauthorized");
    };

    let existing = Alarm::query().filter(Alarm::id.eq(&param.id)).first().await;
    match existing {
        Ok(Some(existing)) if existing.user == context.session.user_id => {}
        Ok(_) => return message(500, "Failed to delete alarm from db"),
        Err(error) => {
            tracing::error!(%error, "failed to look up alarm");
            return message(500, "Failed to delete alarm from db");
        }
    }

    let alarm_id = param.id;
    let user_id = context.session.user_id.clone();
    let result = db::query!("DELETE FROM alarms WHERE ID = {alarm_id} AND User = {user_id}")
        .delete()
        .await;
    if let Err(error) = result {
        tracing::error!(%error, "failed to delete alarm");
        return message(500, "Failed to delete alarm from db");
    }

    ws_hub.broadcast(
        &context.session.user_id,
        &context.session.ws_token,
        "alarmDelete",
        &alarm_id,
    );
    push.notify(&user_id, &context.session.id);
    ok_message("Alarm deleted")
}
