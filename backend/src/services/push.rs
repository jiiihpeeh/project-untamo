use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use laravel::db;
use laravel::http::client::Client;
use laravel::model::update;
use p256::ecdsa::{Signature, SigningKey, VerifyingKey, signature::Signer};
use serde::Serialize;
use serde_json::json;
use url::Url;

use crate::config::Autopush;
use crate::models::{PushBridgeChannel, PushBridgeUser, PushSubscription, Session, User};
use crate::services::fcm::{FcmClient, FcmError};
use crate::support::now_ms;

const VAPID_TOKEN_LIFETIME_SECONDS: u64 = 12 * 60 * 60;
const PUSH_TOPIC: &str = "untamo-sync";
const DEBOUNCE_MS: u64 = 250;
const RETRY_DELAYS_MS: [u64; 2] = [500, 1_500];
const MAX_DELIVERY_ATTEMPTS: usize = 3;

pub struct AutopushConfig {
    origin: String,
    app_id: String,
    public_key: String,
    subject: String,
    ttl_seconds: u64,
    signing_key: SigningKey,
    fcm: Option<FcmClient>,
}

impl AutopushConfig {
    fn from_settings(settings: &Autopush) -> Result<Self, String> {
        let origin = normalize_endpoint_url(&settings.endpoint_url)?;
        let app_id = validate_app_id(&settings.app_id)?;
        let subject = validate_subject(&settings.vapid_subject)?;
        if settings.push_ttl_seconds == 0 {
            return Err("AUTOPUSH_PUSH_TTL_SECONDS must be greater than zero".to_owned());
        }

        let public_key_bytes = decode_base64url(&settings.vapid_public_key)
            .map_err(|_| "AUTOPUSH_VAPID_PUBLIC_KEY is not valid base64url".to_owned())?;
        if public_key_bytes.len() != 65 || public_key_bytes[0] != 0x04 {
            return Err("AUTOPUSH_VAPID_PUBLIC_KEY must be an uncompressed P-256 point".to_owned());
        }
        let public_key = VerifyingKey::from_sec1_bytes(&public_key_bytes)
            .map_err(|error| format!("AUTOPUSH_VAPID_PUBLIC_KEY is not a valid P-256 key: {error}"))?;
        if public_key.to_encoded_point(false).as_bytes() != public_key_bytes.as_slice() {
            return Err("AUTOPUSH_VAPID_PUBLIC_KEY is not a valid uncompressed P-256 point".to_owned());
        }

        let private_key_bytes = decode_base64url(&settings.vapid_private_key)
            .map_err(|_| "AUTOPUSH_VAPID_PRIVATE_KEY is not valid base64url".to_owned())?;
        if private_key_bytes.len() != 32 {
            return Err("AUTOPUSH_VAPID_PRIVATE_KEY must be a 32-byte P-256 scalar".to_owned());
        }
        let signing_key = SigningKey::from_slice(&private_key_bytes)
            .map_err(|error| format!("AUTOPUSH_VAPID_PRIVATE_KEY is not a valid P-256 key: {error}"))?;
        let derived_public = signing_key.verifying_key().to_encoded_point(false);
        if derived_public.as_bytes() != public_key_bytes.as_slice() {
            return Err("AUTOPUSH_VAPID_PRIVATE_KEY does not match AUTOPUSH_VAPID_PUBLIC_KEY".to_owned());
        }

        let fcm = if settings.fcm_credentials.trim().is_empty() {
            None
        } else {
            Some(FcmClient::from_settings(settings, &app_id)?)
        };

        Ok(Self {
            origin,
            app_id,
            public_key: URL_SAFE_NO_PAD.encode(&public_key_bytes),
            subject,
            ttl_seconds: settings.push_ttl_seconds,
            signing_key,
            fcm,
        })
    }

    pub fn endpoint_base(&self) -> &str {
        &self.origin
    }

    pub fn app_id(&self) -> &str {
        &self.app_id
    }

    pub fn public_key(&self) -> &str {
        &self.public_key
    }

    pub fn ttl_seconds(&self) -> u64 {
        self.ttl_seconds
    }

    pub fn integrated(&self) -> bool {
        self.fcm.is_some()
    }

    pub fn fcm(&self) -> Option<&FcmClient> {
        self.fcm.as_ref()
    }

    fn local_endpoint_token(&self, endpoint: &str) -> Option<String> {
        if !self.integrated() || !self.validate_subscription_endpoint(endpoint) {
            return None;
        }
        let url = Url::parse(endpoint).ok()?;
        url.path()
            .strip_prefix("/wpush/v2/")
            .filter(|token| !token.is_empty())
            .map(str::to_owned)
    }

    pub fn validate_subscription_endpoint(&self, endpoint: &str) -> bool {
        if endpoint.len() > 4096 {
            return false;
        }
        let Ok(url) = Url::parse(endpoint) else {
            return false;
        };
        if url.scheme() != "https"
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return false;
        }
        if url.origin().ascii_serialization() != self.origin {
            return false;
        }
        let Some(token) = url.path().strip_prefix("/wpush/v2/") else {
            return false;
        };
        !token.is_empty()
            && token
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'='))
    }

    fn authorization(&self) -> Result<String, String> {
        self.authorization_for_audience(&self.origin)
    }

    fn authorization_for_audience(&self, audience: &str) -> Result<String, String> {
        let now_seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let header = URL_SAFE_NO_PAD
            .encode(serde_json::to_vec(&json!({ "typ": "JWT", "alg": "ES256" })).map_err(|error| error.to_string())?);
        let claims = URL_SAFE_NO_PAD.encode(
            serde_json::to_vec(&json!({
                "aud": audience,
                "exp": now_seconds.saturating_add(VAPID_TOKEN_LIFETIME_SECONDS),
                "sub": self.subject,
            }))
            .map_err(|error| error.to_string())?,
        );
        let signing_input = format!("{header}.{claims}");
        let signature: Signature = self.signing_key.sign(signing_input.as_bytes());
        let signature = URL_SAFE_NO_PAD.encode(signature.to_bytes());
        Ok(format!("vapid t={signing_input}.{signature},k={}", self.public_key))
    }
}

/// Validates standard browser Web Push endpoints against a small allowlist of
/// push-service origins so authenticated clients cannot turn the backend into
/// an arbitrary HTTPS requester.
pub fn validate_web_push_endpoint(endpoint: &str) -> bool {
    if endpoint.len() > 4096 {
        return false;
    }
    let Ok(url) = Url::parse(endpoint) else {
        return false;
    };
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || !matches!(url.port(), None | Some(443))
    {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    let path = url.path();
    match host {
        "fcm.googleapis.com" => path
            .strip_prefix("/fcm/send/")
            .is_some_and(|token| !token.is_empty() && !token.contains('/')),
        "updates.push.services.mozilla.com" => path.strip_prefix("/wpush/").is_some_and(|token| !token.is_empty()),
        "web.push.apple.com" => path.len() > 1,
        _ if host.ends_with(".notify.windows.com") => path.starts_with("/w/"),
        _ => false,
    }
}

fn decode_base64url(value: &str) -> Result<Vec<u8>, base64::DecodeError> {
    let trimmed = value.trim().trim_end_matches('=');
    if trimmed.is_empty() {
        return Err(base64::DecodeError::InvalidLength(0));
    }
    URL_SAFE_NO_PAD.decode(trimmed)
}

fn normalize_endpoint_url(value: &str) -> Result<String, String> {
    let value = value.trim();
    if value.is_empty() {
        return Err("AUTOPUSH_ENDPOINT_URL is required".to_owned());
    }
    let url = Url::parse(value).map_err(|error| format!("AUTOPUSH_ENDPOINT_URL is invalid: {error}"))?;
    if url.scheme() != "https" {
        return Err("AUTOPUSH_ENDPOINT_URL must use https".to_owned());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("AUTOPUSH_ENDPOINT_URL must not contain credentials".to_owned());
    }
    if url.path() != "/" || url.query().is_some() || url.fragment().is_some() {
        return Err("AUTOPUSH_ENDPOINT_URL must be an origin without a path, query, or fragment".to_owned());
    }
    Ok(url.origin().ascii_serialization())
}

fn validate_app_id(value: &str) -> Result<String, String> {
    let value = value.trim();
    if value.is_empty() {
        return Err("AUTOPUSH_APP_ID is required".to_owned());
    }
    if value.len() > 128
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
    {
        return Err("AUTOPUSH_APP_ID must be a single URL path segment".to_owned());
    }
    Ok(value.to_owned())
}

fn validate_subject(value: &str) -> Result<String, String> {
    let value = value.trim();
    if value.contains(char::is_whitespace) || value.chars().any(char::is_control) {
        return Err("AUTOPUSH_VAPID_SUBJECT must not contain whitespace or control characters".to_owned());
    }
    if let Some(address) = value.strip_prefix("mailto:")
        && address.contains('@')
    {
        return Ok(value.to_owned());
    }
    if let Ok(url) = Url::parse(value)
        && url.scheme() == "https"
        && url.host_str().is_some()
    {
        return Ok(value.to_owned());
    }
    Err("AUTOPUSH_VAPID_SUBJECT must be a mailto: or https:// URI".to_owned())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DeliveryAction {
    Success,
    Prune,
    ConfigError(u16),
    Retry,
}

fn classify_delivery_status(status: u16) -> DeliveryAction {
    match status {
        200..=299 => DeliveryAction::Success,
        404 | 410 => DeliveryAction::Prune,
        400 | 401 | 403 => DeliveryAction::ConfigError(status),
        429 | 500..=599 => DeliveryAction::Retry,
        _ => DeliveryAction::ConfigError(status),
    }
}

#[derive(Clone)]
pub struct PushService {
    inner: Arc<Inner>,
}

struct Inner {
    config: Option<AutopushConfig>,
    http: Client,
    pending: Mutex<HashMap<i64, u64>>,
    sequence: AtomicU64,
    config_error_logged: AtomicBool,
    delivery_attempts: AtomicU64,
    delivery_successes: AtomicU64,
    delivery_failures: AtomicU64,
    delivery_retries: AtomicU64,
    delivery_pruned: AtomicU64,
    config_errors: AtomicU64,
    delivery_latency_total_ms: AtomicU64,
    last_delivery_latency_ms: AtomicU64,
    max_delivery_latency_ms: AtomicU64,
    last_success_at: AtomicU64,
    last_failure_at: AtomicU64,
    last_error: Mutex<Option<String>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PushStatus {
    pub enabled: bool,
    pub provider: Option<&'static str>,
    pub integrated_fcm: bool,
    pub endpoint_base: Option<String>,
    pub app_id: Option<String>,
    pub subscriptions: usize,
    pub web_push_subscriptions: usize,
    pub autopush_subscriptions: usize,
    pub bridge_users: usize,
    pub bridge_channels: usize,
    pub pending_deliveries: usize,
    pub delivery_attempts: u64,
    pub delivery_successes: u64,
    pub delivery_failures: u64,
    pub delivery_retries: u64,
    pub delivery_pruned: u64,
    pub config_errors: u64,
    pub last_delivery_latency_ms: u64,
    pub max_delivery_latency_ms: u64,
    pub average_delivery_latency_ms: u64,
    pub last_success_at: u64,
    pub last_failure_at: u64,
    pub last_error: Option<String>,
}

impl PushService {
    pub fn new(settings: Autopush) -> Self {
        let config = if settings.enabled {
            match AutopushConfig::from_settings(&settings) {
                Ok(config) => Some(config),
                Err(error) => {
                    tracing::error!(%error, "autopush push disabled: invalid configuration");
                    None
                }
            }
        } else {
            None
        };

        Self {
            inner: Arc::new(Inner {
                config,
                http: Client::for_provider(),
                pending: Mutex::new(HashMap::new()),
                sequence: AtomicU64::new(0),
                config_error_logged: AtomicBool::new(false),
                delivery_attempts: AtomicU64::new(0),
                delivery_successes: AtomicU64::new(0),
                delivery_failures: AtomicU64::new(0),
                delivery_retries: AtomicU64::new(0),
                delivery_pruned: AtomicU64::new(0),
                config_errors: AtomicU64::new(0),
                delivery_latency_total_ms: AtomicU64::new(0),
                last_delivery_latency_ms: AtomicU64::new(0),
                max_delivery_latency_ms: AtomicU64::new(0),
                last_success_at: AtomicU64::new(0),
                last_failure_at: AtomicU64::new(0),
                last_error: Mutex::new(None),
            }),
        }
    }

    pub fn config(&self) -> Option<&AutopushConfig> {
        self.inner.config.as_ref()
    }

    pub async fn status(&self) -> laravel::Result<PushStatus> {
        let subscriptions = PushSubscription::query().get().await?;
        let web_push_subscriptions = subscriptions
            .iter()
            .filter(|subscription| subscription.provider == "webpush")
            .count();
        let autopush_subscriptions = subscriptions.len().saturating_sub(web_push_subscriptions);
        let bridge_users = PushBridgeUser::query().get().await?.len();
        let bridge_channels = PushBridgeChannel::query().get().await?.len();
        let pending_deliveries = self
            .inner
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .len();
        let config = self.inner.config.as_ref();
        let last_error = self
            .inner
            .last_error
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        let delivery_attempts = self.inner.delivery_attempts.load(Ordering::Relaxed);
        let latency_total = self.inner.delivery_latency_total_ms.load(Ordering::Relaxed);
        Ok(PushStatus {
            enabled: config.is_some(),
            provider: config.map(|_| "autopush"),
            integrated_fcm: config.is_some_and(|config| config.integrated()),
            endpoint_base: config.map(|config| config.endpoint_base().to_owned()),
            app_id: config.map(|config| config.app_id().to_owned()),
            subscriptions: subscriptions.len(),
            web_push_subscriptions,
            autopush_subscriptions,
            bridge_users,
            bridge_channels,
            pending_deliveries,
            delivery_attempts,
            delivery_successes: self.inner.delivery_successes.load(Ordering::Relaxed),
            delivery_failures: self.inner.delivery_failures.load(Ordering::Relaxed),
            delivery_retries: self.inner.delivery_retries.load(Ordering::Relaxed),
            delivery_pruned: self.inner.delivery_pruned.load(Ordering::Relaxed),
            config_errors: self.inner.config_errors.load(Ordering::Relaxed),
            last_delivery_latency_ms: self.inner.last_delivery_latency_ms.load(Ordering::Relaxed),
            max_delivery_latency_ms: self.inner.max_delivery_latency_ms.load(Ordering::Relaxed),
            average_delivery_latency_ms: latency_total.checked_div(delivery_attempts).unwrap_or(0),
            last_success_at: self.inner.last_success_at.load(Ordering::Relaxed),
            last_failure_at: self.inner.last_failure_at.load(Ordering::Relaxed),
            last_error,
        })
    }

    pub fn notify(&self, user_id: &str, exclude_session_id: &str) {
        if self.inner.config.is_none() {
            return;
        }
        let service = self.clone();
        let user_id = user_id.to_owned();
        let exclude_session_id = exclude_session_id.to_owned();
        if let Err(error) =
            laravel::task::background(async move { service.enqueue_for_user(&user_id, &exclude_session_id).await })
        {
            tracing::warn!(%error, "failed to schedule autopush notification");
        }
    }

    async fn enqueue_for_user(&self, user_id: &str, exclude_session_id: &str) -> laravel::Result<()> {
        let subscriptions = PushSubscription::query()
            .filter(PushSubscription::user_id.eq(user_id))
            .get()
            .await?;
        for subscription in subscriptions {
            if !exclude_session_id.is_empty() && subscription.session_id == exclude_session_id {
                continue;
            }
            let generation = self.inner.sequence.fetch_add(1, Ordering::Relaxed) + 1;
            self.inner
                .pending
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .insert(subscription.id, generation);

            let service = self.clone();
            let subscription_id = subscription.id;
            if let Err(error) = laravel::task::background(async move {
                tokio::time::sleep(Duration::from_millis(DEBOUNCE_MS)).await;
                service.flush(subscription_id, generation).await
            }) {
                tracing::warn!(%error, subscription_id, "failed to schedule autopush delivery");
            }
        }
        Ok(())
    }

    fn is_latest(&self, subscription_id: i64, generation: u64) -> bool {
        self.inner
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(&subscription_id)
            .is_some_and(|current| *current == generation)
    }

    fn finish_pending(&self, subscription_id: i64, generation: u64) {
        let mut pending = self
            .inner
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if pending.get(&subscription_id) == Some(&generation) {
            pending.remove(&subscription_id);
        }
    }

    async fn flush(&self, subscription_id: i64, generation: u64) -> laravel::Result<()> {
        let result = self.flush_inner(subscription_id, generation).await;
        self.finish_pending(subscription_id, generation);
        result
    }

    async fn flush_inner(&self, subscription_id: i64, generation: u64) -> laravel::Result<()> {
        let Some(config) = self.inner.config.as_ref() else {
            return Ok(());
        };

        for attempt in 0..MAX_DELIVERY_ATTEMPTS {
            if !self.is_latest(subscription_id, generation) {
                return Ok(());
            }
            let Some(subscription) = PushSubscription::query()
                .filter(PushSubscription::id.eq(subscription_id))
                .first()
                .await?
            else {
                return Ok(());
            };

            let delivery_started = Instant::now();
            let action = if subscription.provider == "webpush" {
                self.deliver_webpush(config, &subscription.endpoint, subscription_id)
                    .await?
            } else if let Some(fcm) = config.fcm.as_ref()
                && let Some(endpoint_token) = config.local_endpoint_token(&subscription.endpoint)
            {
                self.deliver_fcm(config, fcm, &endpoint_token, subscription_id).await?
            } else {
                self.deliver_external(config, &subscription.endpoint, subscription_id)
                    .await?
            };
            let latency_ms = delivery_started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
            self.inner.delivery_attempts.fetch_add(1, Ordering::Relaxed);
            self.inner
                .delivery_latency_total_ms
                .fetch_add(latency_ms, Ordering::Relaxed);
            self.inner.last_delivery_latency_ms.store(latency_ms, Ordering::Relaxed);
            self.inner
                .max_delivery_latency_ms
                .fetch_max(latency_ms, Ordering::Relaxed);

            match action {
                DeliveryAction::Success => {
                    self.inner.delivery_successes.fetch_add(1, Ordering::Relaxed);
                    self.inner
                        .last_success_at
                        .store(now_ms().max(0) as u64, Ordering::Relaxed);
                    self.record_success(subscription_id).await?;
                    return Ok(());
                }
                DeliveryAction::Prune => {
                    self.inner.delivery_pruned.fetch_add(1, Ordering::Relaxed);
                    tracing::info!(subscription_id, "autopush rejected subscription; removing it");
                    PushSubscription::query()
                        .filter(PushSubscription::id.eq(subscription_id))
                        .delete()
                        .await?;
                    return Ok(());
                }
                DeliveryAction::ConfigError(status) => {
                    self.inner.config_errors.fetch_add(1, Ordering::Relaxed);
                    self.log_config_error(status, "autopush rejected push delivery; check VAPID configuration");
                    self.record_failure(subscription_id).await?;
                    return Ok(());
                }
                DeliveryAction::Retry => {
                    if attempt + 1 >= MAX_DELIVERY_ATTEMPTS {
                        self.inner.delivery_failures.fetch_add(1, Ordering::Relaxed);
                        self.note_failure("push delivery failed after retries");
                        tracing::warn!(subscription_id, "autopush delivery failed after retries");
                        self.record_failure(subscription_id).await?;
                        return Ok(());
                    }
                    self.inner.delivery_retries.fetch_add(1, Ordering::Relaxed);
                    if let Some(delay) = RETRY_DELAYS_MS.get(attempt) {
                        tokio::time::sleep(Duration::from_millis(*delay)).await;
                    }
                }
            }
        }
        Ok(())
    }

    async fn deliver_webpush(
        &self,
        config: &AutopushConfig,
        endpoint: &str,
        subscription_id: i64,
    ) -> laravel::Result<DeliveryAction> {
        let Ok(url) = Url::parse(endpoint) else {
            return Ok(DeliveryAction::ConfigError(0));
        };
        let audience = url.origin().ascii_serialization();
        let authorization = match config.authorization_for_audience(&audience) {
            Ok(authorization) => authorization,
            Err(error) => {
                self.log_config_error(0, &error);
                return Ok(DeliveryAction::ConfigError(0));
            }
        };
        let action = match self
            .inner
            .http
            .post(endpoint)
            .header("TTL", config.ttl_seconds.to_string())
            .header("Topic", PUSH_TOPIC)
            .header("Authorization", authorization)
            .redact_url()
            .await
        {
            Ok(response) => classify_delivery_status(response.status().as_u16()),
            Err(error) => {
                tracing::warn!(%error, subscription_id, "web push delivery failed");
                DeliveryAction::Retry
            }
        };
        Ok(action)
    }

    async fn deliver_external(
        &self,
        config: &AutopushConfig,
        endpoint: &str,
        subscription_id: i64,
    ) -> laravel::Result<DeliveryAction> {
        let authorization = match config.authorization() {
            Ok(authorization) => authorization,
            Err(error) => {
                self.log_config_error(0, &error);
                return Ok(DeliveryAction::ConfigError(0));
            }
        };
        let action = match self
            .inner
            .http
            .post(endpoint)
            .header("TTL", config.ttl_seconds.to_string())
            .header("Topic", PUSH_TOPIC)
            .header("Authorization", authorization)
            .redact_url()
            .await
        {
            Ok(response) => classify_delivery_status(response.status().as_u16()),
            Err(error) => {
                tracing::warn!(%error, subscription_id, "autopush delivery failed");
                DeliveryAction::Retry
            }
        };
        Ok(action)
    }

    async fn deliver_fcm(
        &self,
        config: &AutopushConfig,
        fcm: &FcmClient,
        endpoint_token: &str,
        subscription_id: i64,
    ) -> laravel::Result<DeliveryAction> {
        let Some(channel) = PushBridgeChannel::query()
            .filter(PushBridgeChannel::endpoint_token.eq(endpoint_token))
            .first()
            .await?
        else {
            tracing::info!(subscription_id, "push bridge channel not found; pruning subscription");
            return Ok(DeliveryAction::Prune);
        };
        let Some(user) = PushBridgeUser::query()
            .filter(PushBridgeUser::uaid.eq(&channel.uaid))
            .first()
            .await?
        else {
            tracing::info!(subscription_id, "push bridge user not found; pruning subscription");
            return Ok(DeliveryAction::Prune);
        };
        if user.app_id != config.app_id {
            return Ok(DeliveryAction::Prune);
        }
        if now_ms().saturating_sub(user.last_seen) > fcm.registration_ttl_ms() {
            let _ = delete_bridge_user(&user.uaid).await;
            return Ok(DeliveryAction::Prune);
        }
        match fcm
            .send_wake(&user.fcm_token, &channel.channel_id, config.ttl_seconds)
            .await
        {
            Ok(()) => Ok(DeliveryAction::Success),
            Err(FcmError::Prune(message)) => {
                tracing::info!(subscription_id, %message, "FCM token is no longer registered");
                let _ = delete_bridge_user(&user.uaid).await;
                Ok(DeliveryAction::Prune)
            }
            Err(FcmError::Retry(message)) => {
                tracing::warn!(subscription_id, %message, "FCM delivery failed; will retry");
                Ok(DeliveryAction::Retry)
            }
            Err(FcmError::Config(message)) => {
                self.log_config_error(0, &format!("FCM delivery configuration error: {message}"));
                Ok(DeliveryAction::ConfigError(0))
            }
        }
    }

    pub async fn cleanup_bridge_registrations(&self) -> laravel::Result<()> {
        let Some(ttl_ms) = self
            .inner
            .config
            .as_ref()
            .and_then(|config| config.fcm.as_ref())
            .map(|fcm| fcm.registration_ttl_ms())
        else {
            return Ok(());
        };
        cleanup_expired_bridge_registrations(ttl_ms).await
    }

    fn log_config_error(&self, status: u16, message: &str) {
        self.note_failure(message);
        if !self.inner.config_error_logged.swap(true, Ordering::Relaxed) {
            tracing::error!(status, "{message}");
        } else {
            tracing::debug!(status, "{message}");
        }
    }

    fn note_failure(&self, message: &str) {
        self.inner
            .last_failure_at
            .store(now_ms().max(0) as u64, Ordering::Relaxed);
        *self
            .inner
            .last_error
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(message.to_owned());
    }

    async fn record_success(&self, subscription_id: i64) -> laravel::Result<()> {
        let last_success_at = now_ms();
        update!(PushSubscription::query().filter(PushSubscription::id.eq(subscription_id)) {
            last_success: last_success_at,
            failures: 0,
        })
        .await?;
        Ok(())
    }

    async fn record_failure(&self, subscription_id: i64) -> laravel::Result<()> {
        db::query!("UPDATE push_subscriptions SET FailureCount = FailureCount + 1 WHERE ID = {subscription_id}")
            .update()
            .await?;
        Ok(())
    }
}

pub async fn upsert_subscription(
    user_id: &str,
    session_id: &str,
    provider: &str,
    transport: &str,
    endpoint: &str,
    uaid: &str,
    channel_id: &str,
) -> laravel::Result<()> {
    let now = now_ms();
    db::query!(
        "INSERT INTO push_subscriptions (UserID, SessionID, Provider, Transport, Endpoint, UAID, ChannelID, CreatedAt, LastSuccessAt, FailureCount) VALUES ({user_id}, {session_id}, {provider}, {transport}, {endpoint}, {uaid}, {channel_id}, {now}, 0, 0) ON CONFLICT(SessionID, Provider, Transport) DO UPDATE SET UserID = excluded.UserID, Endpoint = excluded.Endpoint, UAID = excluded.UAID, ChannelID = excluded.ChannelID, FailureCount = 0, LastSuccessAt = 0"
    )
    .insert()
    .await?;
    Ok(())
}

pub async fn delete_session_subscriptions(session_id: &str) -> laravel::Result<()> {
    PushSubscription::query()
        .filter(PushSubscription::session_id.eq(session_id))
        .delete()
        .await?;
    Ok(())
}

pub async fn delete_user_subscriptions(user_id: &str) -> laravel::Result<()> {
    PushSubscription::query()
        .filter(PushSubscription::user_id.eq(user_id))
        .delete()
        .await?;
    Ok(())
}

pub async fn delete_bridge_user(uaid: &str) -> laravel::Result<()> {
    PushBridgeChannel::query()
        .filter(PushBridgeChannel::uaid.eq(uaid))
        .delete()
        .await?;
    PushBridgeUser::query()
        .filter(PushBridgeUser::uaid.eq(uaid))
        .delete()
        .await?;
    Ok(())
}

pub async fn cleanup_expired_bridge_registrations(ttl_ms: i64) -> laravel::Result<()> {
    let now = now_ms();
    let users = PushBridgeUser::query().get().await?;
    for user in users {
        if now.saturating_sub(user.last_seen) > ttl_ms {
            delete_bridge_user(&user.uaid).await?;
        }
    }
    let users = PushBridgeUser::query().get().await?;
    let user_ids: HashSet<String> = users.into_iter().map(|user| user.uaid).collect();
    let channels = PushBridgeChannel::query().get().await?;
    for channel in channels {
        if !user_ids.contains(&channel.uaid) {
            PushBridgeChannel::query()
                .filter(PushBridgeChannel::channel_id.eq(&channel.channel_id))
                .delete()
                .await?;
        }
    }
    Ok(())
}

pub async fn cleanup_orphan_subscriptions() -> laravel::Result<()> {
    let subscriptions = PushSubscription::query().get().await?;
    if subscriptions.is_empty() {
        return Ok(());
    }
    let session_ids: HashSet<String> = Session::query()
        .get()
        .await?
        .into_iter()
        .map(|session| session.id)
        .collect();
    let user_ids: HashSet<String> = User::query().get().await?.into_iter().map(|user| user.id).collect();
    for subscription in subscriptions {
        if !session_ids.contains(&subscription.session_id) || !user_ids.contains(&subscription.user_id) {
            PushSubscription::query()
                .filter(PushSubscription::id.eq(subscription.id))
                .delete()
                .await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRIVATE_KEY: &str = "NW4c6KR9L05fZI3uBEYQwKW891lSHujXXCat3WgWa3E";
    const PUBLIC_KEY: &str = "BFEJ__6DS3QVP0wL6T3uU0fdaM8WUCBVEN2eaeSalq7VSF92SAcdhNzEFvTQzBkuYYOa-ntDeyRVdhJgMHHMOAo";

    fn settings() -> Autopush {
        Autopush {
            enabled: true,
            endpoint_url: "https://push.example.com/".to_owned(),
            app_id: "untamo".to_owned(),
            vapid_public_key: PUBLIC_KEY.to_owned(),
            vapid_private_key: PRIVATE_KEY.to_owned(),
            vapid_subject: "mailto:admin@example.com".to_owned(),
            push_ttl_seconds: 300,
            fcm_credentials: String::new(),
            fcm_base_url: "https://fcm.googleapis.com".to_owned(),
            fcm_registration_ttl_days: 60,
        }
    }

    #[test]
    fn validates_web_push_endpoint_allowlist() {
        assert!(validate_web_push_endpoint("https://fcm.googleapis.com/fcm/send/token"));
        assert!(validate_web_push_endpoint(
            "https://updates.push.services.mozilla.com/wpush/v2/token"
        ));
        assert!(validate_web_push_endpoint("https://web.push.apple.com/abc"));
        assert!(validate_web_push_endpoint(
            "https://wns2-par02p.notify.windows.com/w/?token=abc"
        ));
        assert!(!validate_web_push_endpoint("https://evil.example/fcm/send/token"));
        assert!(!validate_web_push_endpoint("http://fcm.googleapis.com/fcm/send/token"));
        assert!(!validate_web_push_endpoint(
            "https://fcm.googleapis.com:8443/fcm/send/token"
        ));
        assert!(!validate_web_push_endpoint(
            "https://user@fcm.googleapis.com/fcm/send/token"
        ));
        assert!(!validate_web_push_endpoint("https://fcm.googleapis.com/fcm/send/"));
        assert!(!validate_web_push_endpoint(
            "https://updates.push.services.mozilla.com/other/token"
        ));
    }

    #[test]
    fn validates_configuration_and_vapid_header() {
        let config = AutopushConfig::from_settings(&settings()).expect("valid config");
        assert_eq!(config.endpoint_base(), "https://push.example.com");
        assert_eq!(config.app_id(), "untamo");
        assert_eq!(config.public_key(), PUBLIC_KEY);

        let authorization = config.authorization().expect("vapid header");
        let data = authorization.strip_prefix("vapid ").expect("vapid scheme");
        let mut parts = data.split(',');
        let token = parts.next().unwrap().strip_prefix("t=").unwrap();
        let key = parts.next().unwrap().strip_prefix("k=").unwrap();
        assert!(parts.next().is_none());
        assert_eq!(key, PUBLIC_KEY);

        let mut token_parts = token.split('.');
        let header = token_parts.next().unwrap();
        let claims = token_parts.next().unwrap();
        let signature = token_parts.next().unwrap();
        assert!(token_parts.next().is_none());

        let header_json: serde_json::Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(header).unwrap()).unwrap();
        assert_eq!(header_json["alg"], "ES256");
        assert_eq!(header_json["typ"], "JWT");

        let claims_json: serde_json::Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(claims).unwrap()).unwrap();
        assert_eq!(claims_json["aud"], "https://push.example.com");
        assert_eq!(claims_json["sub"], "mailto:admin@example.com");
        let exp = claims_json["exp"].as_u64().unwrap();
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
        assert!(exp > now);
        assert!(exp <= now + 24 * 60 * 60);

        let verifying_key = VerifyingKey::from_sec1_bytes(&URL_SAFE_NO_PAD.decode(PUBLIC_KEY).unwrap()).unwrap();
        let signature = Signature::from_slice(&URL_SAFE_NO_PAD.decode(signature).unwrap()).unwrap();
        use p256::ecdsa::signature::Verifier;
        verifying_key
            .verify(format!("{header}.{claims}").as_bytes(), &signature)
            .expect("valid VAPID signature");
    }

    #[test]
    fn rejects_invalid_configuration() {
        let mut bad = settings();
        bad.vapid_private_key = "not-a-key".to_owned();
        assert!(AutopushConfig::from_settings(&bad).is_err());

        let mut http = settings();
        http.endpoint_url = "http://push.example.com".to_owned();
        assert!(AutopushConfig::from_settings(&http).is_err());

        let mut path = settings();
        path.endpoint_url = "https://push.example.com/some/path".to_owned();
        assert!(AutopushConfig::from_settings(&path).is_err());

        let mut subject = settings();
        subject.vapid_subject = "admin@example.com".to_owned();
        assert!(AutopushConfig::from_settings(&subject).is_err());

        let mut ttl = settings();
        ttl.push_ttl_seconds = 0;
        assert!(AutopushConfig::from_settings(&ttl).is_err());
    }

    #[test]
    fn validates_only_https_autopush_endpoints_on_the_configured_origin() {
        let config = AutopushConfig::from_settings(&settings()).unwrap();
        assert!(config.validate_subscription_endpoint("https://push.example.com/wpush/v2/abcDEF_123-xyz"));
        for invalid in [
            "http://push.example.com/wpush/v2/abc",
            "https://push.example.com/wpush/v1/abc",
            "https://push.example.com/wpush/v2/",
            "https://push.example.com/wpush/v2/abc?x=1",
            "https://push.example.com/wpush/v2/abc#frag",
            "https://user:pass@push.example.com/wpush/v2/abc",
            "https://push.example.com.evil/wiki/wpush/v2/abc",
            "https://evil.example.com/wpush/v2/abc",
        ] {
            assert!(!config.validate_subscription_endpoint(invalid), "accepted {invalid}");
        }
    }

    #[test]
    fn classifies_autopush_response_statuses() {
        assert_eq!(classify_delivery_status(201), DeliveryAction::Success);
        assert_eq!(classify_delivery_status(404), DeliveryAction::Prune);
        assert_eq!(classify_delivery_status(410), DeliveryAction::Prune);
        assert_eq!(classify_delivery_status(400), DeliveryAction::ConfigError(400));
        assert_eq!(classify_delivery_status(401), DeliveryAction::ConfigError(401));
        assert_eq!(classify_delivery_status(403), DeliveryAction::ConfigError(403));
        assert_eq!(classify_delivery_status(429), DeliveryAction::Retry);
        assert_eq!(classify_delivery_status(500), DeliveryAction::Retry);
        assert_eq!(classify_delivery_status(503), DeliveryAction::Retry);
    }

    #[test]
    fn disabled_or_invalid_configuration_yields_no_service_config() {
        let mut disabled = settings();
        disabled.enabled = false;
        assert!(PushService::new(disabled).config().is_none());

        let mut invalid = settings();
        invalid.vapid_public_key = PRIVATE_KEY.to_owned();
        assert!(PushService::new(invalid).config().is_none());
    }
}
