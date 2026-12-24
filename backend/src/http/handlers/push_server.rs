use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use laravel::db;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::http::response::{data, message, parse_body};
use crate::models::{PushBridgeChannel, PushBridgeUser};
use crate::services::push::{PushService, delete_bridge_user};
use crate::support::{constant_time_eq, now_ms};

#[derive(Debug, Deserialize)]
pub struct AppIdParam {
    pub app_id: String,
}

#[derive(Debug, Deserialize)]
pub struct UaidParam {
    pub app_id: String,
    pub uaid: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct BridgeRegistrationRequest {
    token: String,
    #[serde(rename = "channelID")]
    channel_id: Option<String>,
    key: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct BridgeTokenUpdateRequest {
    token: String,
}

fn random_token(bytes: usize) -> String {
    let mut buffer = vec![0u8; bytes];
    getrandom::fill(&mut buffer).expect("the operating system couldn't provide random bytes");
    URL_SAFE_NO_PAD.encode(buffer)
}

fn hash_secret(secret: &str) -> String {
    hex::encode(Sha256::digest(secret.as_bytes()))
}

fn bearer_secret(request: &Request) -> Option<String> {
    let value = request.header("authorization")?.trim();
    let (scheme, token) = value.split_once(' ')?;
    if scheme.eq_ignore_ascii_case("bearer") && !token.trim().is_empty() {
        Some(token.trim().to_owned())
    } else {
        None
    }
}

fn valid_fcm_token(token: &str) -> bool {
    let length = token.len();
    (8..=4096).contains(&length) && !token.chars().any(char::is_whitespace)
}

struct BridgeRuntime {
    app_id: String,
    origin: String,
    public_key: String,
    ttl_ms: i64,
}

fn bridge_runtime(push: &PushService) -> Result<BridgeRuntime, Response> {
    let Some(config) = push.config() else {
        return Err(message(503, "Push is not configured"));
    };
    let Some(fcm) = config.fcm() else {
        return Err(message(503, "Push bridge is not enabled"));
    };
    Ok(BridgeRuntime {
        app_id: config.app_id().to_owned(),
        origin: config.endpoint_base().to_owned(),
        public_key: config.public_key().to_owned(),
        ttl_ms: fcm.registration_ttl_ms(),
    })
}

async fn authenticate_bridge(
    app_id: &str,
    uaid: &str,
    request: &Request,
    ttl_ms: i64,
) -> Result<PushBridgeUser, Response> {
    let Some(secret) = bearer_secret(request) else {
        return Err(message(401, "Unauthorized"));
    };
    let user = match PushBridgeUser::query()
        .filter(PushBridgeUser::uaid.eq(uaid))
        .first()
        .await
    {
        Ok(Some(user)) => user,
        Ok(None) => return Err(message(404, "Not found")),
        Err(error) => {
            tracing::error!(%error, "failed to look up push bridge user");
            return Err(message(500, "Failed to look up push registration"));
        }
    };
    let expected_hash = hash_secret(&secret);
    if user.app_id != app_id || !constant_time_eq(&user.secret_hash, &expected_hash) {
        return Err(message(401, "Unauthorized"));
    }
    if now_ms().saturating_sub(user.last_seen) > ttl_ms {
        let _ = delete_bridge_user(&user.uaid).await;
        return Err(message(404, "Not found"));
    }
    Ok(user)
}

pub async fn register(push: Inject<PushService>, Params(param): Params<AppIdParam>, request: Request) -> Response {
    let runtime = match bridge_runtime(&push) {
        Ok(runtime) => runtime,
        Err(response) => return response,
    };
    if param.app_id != runtime.app_id {
        return message(404, "Not found");
    }
    let Ok(body) = parse_body::<BridgeRegistrationRequest>(&request) else {
        return message(400, "Bad request");
    };
    if !valid_fcm_token(body.token.trim()) {
        return message(400, "Invalid FCM token");
    }
    if let Some(key) = body.key.as_deref()
        && !key.trim().is_empty()
        && key.trim() != runtime.public_key
    {
        return message(400, "Invalid VAPID key");
    }
    let channel_id = match body.channel_id.as_deref() {
        Some(value) if !value.trim().is_empty() => match Uuid::parse_str(value.trim()) {
            Ok(value) => value.to_string(),
            Err(_) => return message(400, "Invalid channelID"),
        },
        _ => Uuid::new_v4().to_string(),
    };
    let uaid = Uuid::new_v4().to_string();
    let endpoint_token = random_token(32);
    let secret = random_token(32);
    let fcm_token = body.token.trim().to_owned();
    let secret_hash = hash_secret(&secret);
    let now = now_ms();

    const MAX_BRIDGE_REGISTRATIONS_PER_APP: u64 = 100_000;
    let result = db::transaction(async |_| {
        let count = PushBridgeUser::query()
            .filter(PushBridgeUser::app_id.eq(&runtime.app_id))
            .count()
            .await?;
        if count >= MAX_BRIDGE_REGISTRATIONS_PER_APP {
            return Ok(false);
        }
        create!(PushBridgeUser {
            uaid: uaid.clone(),
            app_id: runtime.app_id.clone(),
            fcm_token: fcm_token.clone(),
            secret_hash: secret_hash.clone(),
            created: now,
            last_seen: now,
        })
        .await?;
        create!(PushBridgeChannel {
            channel_id: channel_id.clone(),
            uaid: uaid.clone(),
            endpoint_token: endpoint_token.clone(),
            created: now,
        })
        .await?;
        Ok(true)
    })
    .await;

    match result {
        Ok(true) => {}
        Ok(false) => return message(429, "Too many push registrations"),
        Err(error) => {
            tracing::error!(%error, "failed to save push registration");
            return message(500, "Failed to save push registration");
        }
    }

    data(json!({
        "uaid": uaid,
        "channelID": channel_id,
        "endpoint": format!("{}/wpush/v2/{}", runtime.origin, endpoint_token),
        "secret": secret,
    }))
}

pub async fn update_token(push: Inject<PushService>, Params(param): Params<UaidParam>, request: Request) -> Response {
    let runtime = match bridge_runtime(&push) {
        Ok(runtime) => runtime,
        Err(response) => return response,
    };
    if param.app_id != runtime.app_id {
        return message(404, "Not found");
    }
    let user = match authenticate_bridge(&runtime.app_id, &param.uaid, &request, runtime.ttl_ms).await {
        Ok(user) => user,
        Err(response) => return response,
    };
    let Ok(body) = parse_body::<BridgeTokenUpdateRequest>(&request) else {
        return message(400, "Bad request");
    };
    if !valid_fcm_token(body.token.trim()) {
        return message(400, "Invalid FCM token");
    }
    if let Err(error) = update!(PushBridgeUser::query().filter(PushBridgeUser::uaid.eq(&user.uaid)) {
        fcm_token: body.token.trim(),
        last_seen: now_ms(),
    })
    .await
    {
        tracing::error!(%error, "failed to update push bridge token");
        return message(500, "Failed to update push registration");
    }
    data(json!({}))
}

pub async fn keepalive(push: Inject<PushService>, Params(param): Params<UaidParam>, request: Request) -> Response {
    let runtime = match bridge_runtime(&push) {
        Ok(runtime) => runtime,
        Err(response) => return response,
    };
    if param.app_id != runtime.app_id {
        return message(404, "Not found");
    }
    let user = match authenticate_bridge(&runtime.app_id, &param.uaid, &request, runtime.ttl_ms).await {
        Ok(user) => user,
        Err(response) => return response,
    };
    if let Err(error) = update!(PushBridgeUser::query().filter(PushBridgeUser::uaid.eq(&user.uaid)) {
        last_seen: now_ms(),
    })
    .await
    {
        tracing::error!(%error, "failed to update push bridge keepalive");
        return message(500, "Failed to update push registration");
    }
    let channels = match PushBridgeChannel::query()
        .filter(PushBridgeChannel::uaid.eq(&user.uaid))
        .get()
        .await
    {
        Ok(channels) => channels,
        Err(error) => {
            tracing::error!(%error, "failed to load push bridge channels");
            return message(500, "Failed to load push registration");
        }
    };
    let channel_ids: Vec<String> = channels.into_iter().map(|channel| channel.channel_id).collect();
    data(json!({
        "uaid": user.uaid,
        "channelIDs": channel_ids,
    }))
}

pub async fn unregister(push: Inject<PushService>, Params(param): Params<UaidParam>, request: Request) -> Response {
    let runtime = match bridge_runtime(&push) {
        Ok(runtime) => runtime,
        Err(response) => return response,
    };
    if param.app_id != runtime.app_id {
        return message(404, "Not found");
    }
    let user = match authenticate_bridge(&runtime.app_id, &param.uaid, &request, runtime.ttl_ms).await {
        Ok(user) => user,
        Err(response) => return response,
    };
    if let Err(error) = delete_bridge_user(&user.uaid).await {
        tracing::error!(%error, "failed to delete push bridge user");
        return message(500, "Failed to delete push registration");
    }
    data(json!({}))
}
