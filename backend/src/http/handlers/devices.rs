use laravel::db;
use laravel::model::create;
use laravel::prelude::*;
use serde::Deserialize;

use super::limits::valid_device_payload;
use super::macros::{parse_body_or_400, require_session};
use crate::http::response::{data, message, ok_message};
use crate::models::{Device, DevicePayload};
use crate::services::push::PushService;
use crate::services::reliability;
use crate::services::settings::Settings;
use crate::services::ws_hub::WsHub;
use crate::support::token::new_ulid;

#[derive(Debug, Deserialize)]
pub struct IdParam {
    pub id: String,
}

pub async fn index(request: Request) -> Response {
    let context = require_session!(&request);

    match Device::query()
        .filter(Device::user.eq(&context.session.user_id))
        .get()
        .await
    {
        Ok(devices) => data(devices.iter().map(Device::to_out).collect::<Vec<_>>()),
        Err(error) => {
            tracing::error!(%error, "failed to load devices");
            data(Vec::<crate::models::DeviceOut>::new())
        }
    }
}

pub async fn store(
    settings: Inject<Settings>,
    ws_hub: Inject<WsHub>,
    push: Inject<PushService>,
    request: Request,
) -> Response {
    let context = require_session!(&request);

    let payload = parse_body_or_400!(DevicePayload, &request);
    let device_name = payload.device_name.trim().to_owned();
    if device_name.is_empty() || !valid_device_payload(&payload) {
        return message(400, "Bad request");
    }
    let user_id = context.session.user_id.clone();
    let device_type = payload.device_type;
    let max_devices = u64::from(settings.snapshot().quotas.max_devices_per_user);

    enum StoreOutcome {
        Created(Device),
        Duplicate,
        Quota,
    }

    let outcome = db::transaction(async |_| {
        if Device::query()
            .filter(Device::user.eq(&user_id) & Device::device_name.eq(&device_name))
            .first()
            .await?
            .is_some()
        {
            return Ok(StoreOutcome::Duplicate);
        }
        let count = Device::query().filter(Device::user.eq(&user_id)).count().await?;
        if count >= max_devices {
            return Ok(StoreOutcome::Quota);
        }
        let device = create!(Device {
            id: new_ulid(),
            device_name: device_name.clone(),
            device_type,
            user: user_id.clone(),
        })
        .await?;
        Ok(StoreOutcome::Created(device))
    })
    .await;

    let device = match outcome {
        Ok(StoreOutcome::Created(device)) => device,
        Ok(StoreOutcome::Duplicate) => return message(400, "Name taken or too short"),
        Ok(StoreOutcome::Quota) => return message(400, "Too many devices"),
        Err(error) => {
            tracing::error!(%error, "failed to add device");
            return message(500, "Failed to add device to db");
        }
    };

    reliability::record_device_create();
    let out = device.to_out();
    ws_hub.broadcast(&context.session.user_id, &context.session.ws_token, "deviceAdd", &out);
    push.notify(&context.session.user_id, &context.session.id);
    data(out)
}

pub async fn update(
    ws_hub: Inject<WsHub>,
    push: Inject<PushService>,
    Params(param): Params<IdParam>,
    request: Request,
) -> Response {
    let context = require_session!(&request);

    let payload = parse_body_or_400!(DevicePayload, &request);
    if param.id != payload.id {
        return message(400, "Bad request");
    }
    if payload.id.is_empty() || !valid_device_payload(&payload) {
        return message(400, "Bad request");
    }

    let device_id = param.id;
    let device_name = payload.device_name.trim().to_owned();
    if device_name.is_empty() {
        return message(400, "Bad request");
    }
    let device_type = payload.device_type;
    let user_id = context.session.user_id.clone();

    enum UpdateOutcome {
        Updated,
        Duplicate,
        NotFound,
    }

    let outcome = db::transaction(async |_| {
        let duplicate = Device::query()
            .filter(Device::user.eq(&user_id) & Device::device_name.eq(&device_name))
            .first()
            .await?;
        if duplicate.is_some_and(|device| device.id != device_id) {
            return Ok(UpdateOutcome::Duplicate);
        }
        let result = db::query!(
            "UPDATE devices SET DeviceName = {device_name}, DeviceType = {device_type} WHERE ID = {device_id} AND User = {user_id}"
        )
        .update()
        .await?;
        Ok(if result == 0 {
            UpdateOutcome::NotFound
        } else {
            UpdateOutcome::Updated
        })
    })
    .await;

    match outcome {
        Ok(UpdateOutcome::Updated) => {}
        Ok(UpdateOutcome::Duplicate) => return message(400, "Name taken"),
        Ok(UpdateOutcome::NotFound) => return message(404, "Device not found"),
        Err(error) => {
            tracing::error!(%error, "failed to edit device");
            return message(500, "Failed to edit device in db");
        }
    }

    reliability::record_device_update();
    let out = crate::models::DeviceOut {
        id: device_id,
        device_name,
        device_type,
    };
    ws_hub.broadcast(&context.session.user_id, &context.session.ws_token, "deviceEdit", &out);
    push.notify(&context.session.user_id, &context.session.id);
    data(out)
}

pub async fn destroy(
    ws_hub: Inject<WsHub>,
    push: Inject<PushService>,
    Params(param): Params<IdParam>,
    request: Request,
) -> Response {
    let context = require_session!(&request);

    let device_id = param.id;
    let user_id = context.session.user_id.clone();
    let result = db::query!("DELETE FROM devices WHERE ID = {device_id} AND User = {user_id}")
        .delete()
        .await;

    match result {
        Ok(0) => return message(404, "Device not found"),
        Ok(_) => {}
        Err(error) => {
            tracing::error!(%error, "failed to delete device");
            return message(500, "Failed to delete device from db");
        }
    }

    reliability::record_device_delete();
    ws_hub.broadcast(
        &context.session.user_id,
        &context.session.ws_token,
        "deviceDelete",
        &device_id,
    );
    push.notify(&user_id, &context.session.id);
    ok_message("Device deleted")
}
