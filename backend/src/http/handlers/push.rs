use laravel::prelude::*;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::http::middleware::session_context;
use crate::http::response::{data, message, ok_message, parse_body};
use crate::services::push::{PushService, upsert_subscription, validate_web_push_endpoint};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PushConfigResponse {
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub endpoint_base: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vapid_public_key: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct PushSubscriptionRequest {
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub transport: String,
    #[serde(default)]
    pub endpoint: String,
    #[serde(default)]
    pub uaid: String,
    #[serde(default, rename = "channelID")]
    pub channel_id: String,
}

fn is_valid_uuid(value: &str) -> bool {
    Uuid::parse_str(value)
        .map(|uuid| uuid.hyphenated().to_string().eq_ignore_ascii_case(value))
        .unwrap_or(false)
}

pub async fn get_config(push: Inject<PushService>, request: Request) -> Response {
    if session_context(&request).is_none() {
        return message(401, "Unauthorized");
    }

    let Some(config) = push.config() else {
        return data(PushConfigResponse {
            enabled: false,
            provider: None,
            endpoint_base: None,
            app_id: None,
            vapid_public_key: None,
        });
    };

    data(PushConfigResponse {
        enabled: true,
        provider: Some("autopush"),
        endpoint_base: Some(config.endpoint_base().to_owned()),
        app_id: Some(config.app_id().to_owned()),
        vapid_public_key: Some(config.public_key().to_owned()),
    })
}

pub async fn subscribe(push: Inject<PushService>, request: Request) -> Response {
    let Some(context) = session_context(&request) else {
        return message(401, "Unauthorized");
    };
    let Some(config) = push.config() else {
        return message(503, "Push is not configured");
    };
    let Ok(body) = parse_body::<PushSubscriptionRequest>(&request) else {
        return message(400, "Bad request");
    };
    let valid = match (body.provider.as_str(), body.transport.as_str()) {
        ("autopush", "fcm") => {
            config.validate_subscription_endpoint(&body.endpoint)
                && is_valid_uuid(&body.uaid)
                && is_valid_uuid(&body.channel_id)
        }
        ("webpush", "webpush") => validate_web_push_endpoint(&body.endpoint),
        _ => false,
    };
    if !valid {
        return message(400, "Bad request");
    }

    let (uaid, channel_id) = if body.provider == "webpush" {
        ("", "")
    } else {
        (body.uaid.as_str(), body.channel_id.as_str())
    };
    match upsert_subscription(
        &context.session.user_id,
        &context.session.id,
        &body.provider,
        &body.transport,
        &body.endpoint,
        uaid,
        channel_id,
    )
    .await
    {
        Ok(()) => ok_message("Push subscription saved"),
        Err(error) => {
            tracing::error!(%error, "failed to save push subscription");
            message(500, "Failed to save push subscription")
        }
    }
}

pub async fn unsubscribe(request: Request) -> Response {
    let Some(context) = session_context(&request) else {
        return message(401, "Unauthorized");
    };
    match crate::services::push::delete_session_subscriptions(&context.session.id).await {
        Ok(()) => ok_message("Push subscription removed"),
        Err(error) => {
            tracing::error!(%error, "failed to remove push subscription");
            message(500, "Failed to remove push subscription")
        }
    }
}
