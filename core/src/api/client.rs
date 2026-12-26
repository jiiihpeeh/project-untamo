use std::time::Duration;

use reqwest::Method;
use reqwest::header::{ACCEPT, CONTENT_ENCODING, CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::models::*;

use super::ApiError;
use super::wire::{self, WireFormat, WireMode};

#[derive(Clone)]
pub struct ApiClient {
    http: reqwest::Client,
    base: String,
    token: String,
    admin_token: String,
    wire_mode: WireMode,
}

impl ApiClient {
    pub fn new(base: impl Into<String>) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .connect_timeout(Duration::from_secs(8))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent("Untamo/0.1 egui")
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            http,
            base: normalize_base(base.into()),
            token: String::new(),
            admin_token: String::new(),
            wire_mode: WireMode::Auto,
        }
    }

    /// Create a client with an explicit wire mode (useful for tests and diagnostics).
    pub fn with_wire_mode(base: impl Into<String>, wire_mode: WireMode) -> Self {
        let mut client = Self::new(base);
        client.wire_mode = wire_mode;
        client
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    pub fn wire_mode(&self) -> WireMode {
        self.wire_mode
    }

    pub fn set_wire_mode(&mut self, wire_mode: WireMode) {
        self.wire_mode = wire_mode;
    }

    pub fn set_base(&mut self, base: impl Into<String>) {
        let next = normalize_base(base.into());
        if next != self.base {
            self.token.clear();
            self.admin_token.clear();
        }
        self.base = next;
    }

    pub fn set_token(&mut self, token: impl Into<String>) {
        self.token = token.into();
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    pub fn set_admin_token(&mut self, token: impl Into<String>) {
        self.admin_token = token.into();
    }

    pub fn admin_token(&self) -> &str {
        &self.admin_token
    }

    pub fn ws_url(&self, suffix: &str) -> String {
        let mut base = self.base.clone();
        if let Some(rest) = base.strip_prefix("https://") {
            base = format!("wss://{rest}");
        } else if let Some(rest) = base.strip_prefix("http://") {
            base = format!("ws://{rest}");
        }
        format!("{base}{suffix}")
    }

    fn auth_headers(&self) -> HeaderMap {
        let mut headers = HeaderMap::new();
        if let Ok(value) = HeaderValue::from_str(&self.token) {
            headers.insert(HeaderName::from_static("token"), value);
        }
        if let Ok(value) = HeaderValue::from_str(&self.admin_token) {
            headers.insert(HeaderName::from_static("admintoken"), value);
        }
        headers
    }

    fn auth_headers_for_path(&self, path: &str) -> HeaderMap {
        if is_unauthenticated_path(path) {
            HeaderMap::new()
        } else {
            self.auth_headers()
        }
    }

    async fn request<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<&impl Serialize>,
    ) -> Result<T, ApiError> {
        let url = format!("{}{}", self.base, path);
        let mut format = self.wire_mode.resolve(&self.base);
        let mut compress_request = true;

        loop {
            let mut req = self
                .http
                .request(method.clone(), &url)
                .headers(self.auth_headers_for_path(path))
                .header(
                    ACCEPT,
                    match format {
                        WireFormat::Cbor => wire::CBOR_MEDIA_TYPE,
                        WireFormat::Json => wire::JSON_MEDIA_TYPE,
                    },
                );

            let mut request_bytes = 0usize;
            let mut compressed = false;
            if let Some(body) = body {
                let encoded = wire::encode_body(body, format)
                    .map_err(|err| ApiError::network(format!("Invalid request: {err}")))?;
                request_bytes = encoded.len();
                req = req.header(
                    CONTENT_TYPE,
                    match format {
                        WireFormat::Cbor => wire::CBOR_MEDIA_TYPE,
                        WireFormat::Json => wire::JSON_MEDIA_TYPE,
                    },
                );
                if compress_request && !encoded.is_empty() {
                    let compressed_body = wire::compress_brotli(&encoded)
                        .map_err(|err| ApiError::network(format!("Invalid request: {err}")))?;
                    request_bytes = compressed_body.len();
                    compressed = true;
                    req = req.header(CONTENT_ENCODING, "br").body(compressed_body);
                } else {
                    req = req.body(encoded);
                }
            }
            if cfg!(debug_assertions) {
                tracing::info!(
                    target: "untamo_wire",
                    "wire HTTP {} {} wire={} enc={} body_bytes={}",
                    method.as_str(),
                    path,
                    wire::format_name(format),
                    if compressed { "br" } else { "identity" },
                    request_bytes,
                );
            }

            let response = req
                .send()
                .await
                .map_err(|err| ApiError::network(format!("Can not contact server: {err}")))?;
            let status = response.status();
            let headers = response.headers().clone();
            let bytes = response
                .bytes()
                .await
                .map_err(|err| ApiError::network(format!("Failed to read response: {err}")))?;
            if cfg!(debug_assertions) {
                let response_content_type = headers
                    .get(CONTENT_TYPE)
                    .and_then(|value| value.to_str().ok())
                    .unwrap_or("-");
                tracing::info!(
                    target: "untamo_wire",
                    "wire HTTP {} {} wire={} -> status={} resp={} resp_ct={} resp_bytes={}",
                    method.as_str(),
                    path,
                    wire::format_name(format),
                    status.as_u16(),
                    wire::response_format_name(&headers),
                    response_content_type,
                    bytes.len(),
                );
            }

            if !status.is_success() {
                // Older servers do not understand Brotli-compressed request bodies.
                // Retry once uncompressed (and combine with the CBOR -> JSON legacy
                // fallback when the server rejected CBOR as JSON).
                if compressed && matches!(status.as_u16(), 400 | 415) {
                    let legacy_cbor = format == WireFormat::Cbor
                        && self.wire_mode == WireMode::Auto
                        && body.is_some()
                        && wire::response_is_json(&headers)
                        && !wire::response_is_cbor(&headers);
                    if legacy_cbor {
                        wire::mark_json_fallback(&self.base);
                        format = WireFormat::Json;
                    }
                    if cfg!(debug_assertions) {
                        tracing::info!(
                            target: "untamo_wire",
                            "wire HTTP {} {} request encoding=br rejected (status={}); retrying uncompressed{}",
                            method.as_str(),
                            path,
                            status.as_u16(),
                            if legacy_cbor { " as json" } else { "" },
                        );
                    }
                    compress_request = false;
                    continue;
                }
                // A legacy/JSON-only server rejects a CBOR request body with a JSON
                // error before mutating anything. Retry once as JSON and remember
                // the fallback for this server base.
                if format == WireFormat::Cbor
                    && self.wire_mode == WireMode::Auto
                    && body.is_some()
                    && matches!(status.as_u16(), 400 | 415)
                    && wire::response_is_json(&headers)
                    && !wire::response_is_cbor(&headers)
                {
                    if cfg!(debug_assertions) {
                        tracing::info!(
                            target: "untamo_wire",
                            "wire HTTP {} {} wire=cbor rejected by legacy server (status={}); falling back to json",
                            method.as_str(),
                            path,
                            status.as_u16(),
                        );
                    }
                    wire::mark_json_fallback(&self.base);
                    format = WireFormat::Json;
                    continue;
                }

                let message = wire::decode_error_message(&headers, &bytes).unwrap_or_else(|| {
                    status
                        .canonical_reason()
                        .unwrap_or("Request failed")
                        .to_owned()
                });
                return Err(ApiError::status(status.as_u16(), message));
            }

            if bytes.is_empty() {
                return serde_json::from_str::<T>("null")
                    .map_err(|err| ApiError::network(format!("Invalid response: {err}")));
            }
            return wire::decode_body::<T>(&headers, &bytes)
                .map_err(|err| ApiError::network(format!("Invalid response: {err}")));
        }
    }

    async fn request_bytes(&self, path: &str) -> Result<Vec<u8>, ApiError> {
        let url = format!("{}{}", self.base, path);
        let response = self
            .http
            .get(url)
            .headers(self.auth_headers())
            .header(ACCEPT, wire::CBOR_MEDIA_TYPE)
            .send()
            .await
            .map_err(|err| ApiError::network(format!("Can not contact server: {err}")))?;
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = response
            .bytes()
            .await
            .map_err(|err| ApiError::network(format!("Failed to read response: {err}")))?;
        if cfg!(debug_assertions) {
            let response_content_type = headers
                .get(CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .unwrap_or("-");
            tracing::info!(
                target: "untamo_wire",
                "wire HTTP GET {} wire=cbor -> status={} resp={} resp_ct={} resp_bytes={}",
                path,
                status.as_u16(),
                wire::response_format_name(&headers),
                response_content_type,
                bytes.len(),
            );
        }
        if !status.is_success() {
            return Err(ApiError::status(
                status.as_u16(),
                status
                    .canonical_reason()
                    .unwrap_or("Request failed")
                    .to_owned(),
            ));
        }
        if wire::response_is_cbor(&headers) {
            wire::decode_cbor_byte_string(&bytes)
                .map_err(|err| ApiError::network(format!("Invalid response: {err}")))
        } else {
            Ok(bytes.to_vec())
        }
    }

    pub async fn ping(base: &str) -> Result<(), ApiError> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|err| ApiError::network(err.to_string()))?;
        let url = format!("{}/ping", normalize_base(base.to_owned()));
        let response = client
            .get(url)
            .send()
            .await
            .map_err(|err| ApiError::network(format!("Server is not responding: {err}")))?;
        if cfg!(debug_assertions) {
            tracing::info!(
                target: "untamo_wire",
                "wire HTTP GET /ping -> status={} resp=raw",
                response.status().as_u16(),
            );
        }
        if response.status().is_success() {
            Ok(())
        } else {
            Err(ApiError::status(
                response.status().as_u16(),
                "Server is not responding",
            ))
        }
    }

    pub async fn login(&self, email: &str, password: &str) -> Result<LoginResponse, ApiError> {
        let body = LoginRequest {
            email: email.to_owned(),
            password: password.to_owned(),
        };
        self.request(Method::POST, "/login", Some(&body)).await
    }

    pub async fn logout(&self) -> Result<ApiMessage, ApiError> {
        #[derive(Serialize)]
        struct Body<'a> {
            msg: &'a str,
        }
        self.request(
            Method::POST,
            "/logout",
            Some(&Body {
                msg: "smell you later",
            }),
        )
        .await
    }

    pub async fn register(&self, body: &RegisterRequest) -> Result<ApiMessage, ApiError> {
        self.request(Method::POST, "/register", Some(body)).await
    }

    pub async fn is_session_valid(&self) -> Result<ApiMessage, ApiError> {
        self.request::<ApiMessage>(Method::GET, "/api/is-session-valid", Option::<&()>::None)
            .await
    }

    pub async fn get_user(&self) -> Result<UserInfo, ApiError> {
        self.request(Method::GET, "/api/user", Option::<&()>::None)
            .await
    }

    pub async fn update(&self) -> Result<UpdateResponse, ApiError> {
        self.request(Method::GET, "/api/update", Option::<&()>::None)
            .await
    }

    pub async fn refresh_token(&self) -> Result<RefreshTokenResponse, ApiError> {
        self.request(Method::GET, "/api/refresh-token", Option::<&()>::None)
            .await
    }

    pub async fn update_ws_token(&self) -> Result<WsTokenResponse, ApiError> {
        self.request(Method::GET, "/api/ws-token", Option::<&()>::None)
            .await
    }

    pub async fn get_web_colors(&self) -> Result<UserColors, ApiError> {
        self.request(Method::GET, "/api/web-colors", Option::<&()>::None)
            .await
    }

    pub async fn set_web_colors(&self, colors: &UserColors) -> Result<ApiMessage, ApiError> {
        let filtered: std::collections::BTreeMap<&String, &CardColors> = colors
            .iter()
            .filter(|(name, _)| name.as_str() != "Light" && name.as_str() != "Dark")
            .collect();
        self.request(Method::POST, "/api/web-colors", Some(&filtered))
            .await
    }

    pub async fn edit_user(
        &self,
        email: &str,
        body: &EditUserRequest,
    ) -> Result<ApiMessage, ApiError> {
        self.request(
            Method::PUT,
            &format!("/api/edit-user/{}", encode_segment(email)),
            Some(body),
        )
        .await
    }

    pub async fn devices(&self) -> Result<Vec<Device>, ApiError> {
        self.request(Method::GET, "/api/devices", Option::<&()>::None)
            .await
    }

    pub async fn create_device(
        &self,
        name: &str,
        device_type: DeviceType,
    ) -> Result<Device, ApiError> {
        let body = DevicePayload {
            id: String::new(),
            device_name: name.to_owned(),
            device_type,
        };
        self.request(Method::POST, "/api/device", Some(&body)).await
    }

    pub async fn update_device(&self, device: &Device) -> Result<Device, ApiError> {
        let body = DevicePayload::from_device(device);
        self.request(
            Method::PUT,
            &format!("/api/device/{}", encode_segment(&device.id)),
            Some(&body),
        )
        .await
    }

    pub async fn delete_device(&self, id: &str) -> Result<ApiMessage, ApiError> {
        self.request(
            Method::DELETE,
            &format!("/api/device/{}", encode_segment(id)),
            Option::<&()>::None,
        )
        .await
    }

    pub async fn alarms(&self) -> Result<Vec<Alarm>, ApiError> {
        self.request(Method::GET, "/api/alarms", Option::<&()>::None)
            .await
    }

    pub async fn create_alarm(&self, alarm: &Alarm) -> Result<Alarm, ApiError> {
        self.request(Method::POST, "/api/alarm", Some(alarm)).await
    }

    pub async fn update_alarm(&self, alarm: &Alarm) -> Result<Alarm, ApiError> {
        self.request(
            Method::PUT,
            &format!("/api/alarm/{}", encode_segment(&alarm.id)),
            Some(alarm),
        )
        .await
    }

    pub async fn delete_alarm(&self, id: &str) -> Result<ApiMessage, ApiError> {
        self.request(
            Method::DELETE,
            &format!("/api/alarm/{}", encode_segment(id)),
            Option::<&()>::None,
        )
        .await
    }

    pub async fn timers(&self) -> Result<Vec<Timer>, ApiError> {
        self.request(Method::GET, "/api/timers", Option::<&()>::None)
            .await
    }

    pub async fn create_timer(&self, timer: &Timer) -> Result<Timer, ApiError> {
        self.request(Method::POST, "/api/timer", Some(timer)).await
    }

    pub async fn update_timer(&self, timer: &Timer) -> Result<Timer, ApiError> {
        self.request(
            Method::PUT,
            &format!("/api/timer/{}", encode_segment(&timer.id)),
            Some(timer),
        )
        .await
    }

    pub async fn delete_timer(&self, id: &str) -> Result<ApiMessage, ApiError> {
        self.request(
            Method::DELETE,
            &format!("/api/timer/{}", encode_segment(id)),
            Option::<&()>::None,
        )
        .await
    }

    pub async fn activation_captcha(&self) -> Result<Vec<u8>, ApiError> {
        self.request_bytes("/api/activation-captcha").await
    }

    pub async fn activate_account(
        &self,
        verification: &str,
        captcha: &str,
        accepted: bool,
    ) -> Result<ApiMessage, ApiError> {
        let body = ActivationRequest {
            verification: verification.to_owned(),
            accepted,
            captcha: captcha.to_owned(),
        };
        self.request(Method::POST, "/api/activate-account", Some(&body))
            .await
    }

    pub async fn resend_activation(&self, email: &str) -> Result<ApiMessage, ApiError> {
        self.request(
            Method::PUT,
            &format!("/resend-activation/{}", encode_segment(email)),
            Option::<&()>::None,
        )
        .await
    }

    pub async fn forgot_password(&self, email: &str) -> Result<ApiMessage, ApiError> {
        self.request(
            Method::PUT,
            &format!("/forgot-password/{}", encode_segment(email)),
            Option::<&()>::None,
        )
        .await
    }

    pub async fn reset_password(
        &self,
        body: &ResetPasswordRequest,
    ) -> Result<ApiMessage, ApiError> {
        self.request(Method::POST, "/reset-password", Some(body))
            .await
    }

    pub async fn qr_token(&self) -> Result<QrTokenResponse, ApiError> {
        self.request(Method::GET, "/api/qr-token", Option::<&()>::None)
            .await
    }

    pub async fn qr_login(&self, qr_token: &str) -> Result<LoginResponse, ApiError> {
        let body = QrTokenRequest {
            qr_token: qr_token.to_owned(),
        };
        self.request(Method::POST, "/qr-login", Some(&body)).await
    }

    pub async fn audio_list(&self) -> Result<Vec<String>, ApiError> {
        self.request(
            Method::GET,
            "/audio-resources/resource_list.json",
            Option::<&()>::None,
        )
        .await
    }

    pub async fn audio_file(&self, name: &str) -> Result<Vec<u8>, ApiError> {
        self.audio_file_opus(name).await
    }

    pub async fn audio_file_format(
        &self,
        name: &str,
        format: AudioFormat,
    ) -> Result<Vec<u8>, ApiError> {
        self.request_bytes(&format!(
            "/audio-resources/{}.{}",
            encode_segment(name),
            format.extension()
        ))
        .await
    }

    pub async fn audio_file_opus(&self, name: &str) -> Result<Vec<u8>, ApiError> {
        self.audio_file_format(name, AudioFormat::Opus).await
    }

    pub async fn audio_file_flac(&self, name: &str) -> Result<Vec<u8>, ApiError> {
        self.audio_file_format(name, AudioFormat::Flac).await
    }

    pub async fn audio_file_wav(&self, name: &str) -> Result<Vec<u8>, ApiError> {
        self.audio_file_format(name, AudioFormat::Wav).await
    }

    pub async fn emoji_data(&self) -> Result<serde_json::Value, ApiError> {
        self.request(Method::GET, "/assets/emoji-data.json", Option::<&()>::None)
            .await
    }

    pub async fn admin_login(&self, password: &str) -> Result<AdminLoginResponse, ApiError> {
        #[derive(Serialize)]
        struct Body<'a> {
            password: &'a str,
        }
        self.request(Method::POST, "/api/admin", Some(&Body { password }))
            .await
    }

    pub async fn admin_users(&self) -> Result<Vec<AdminUser>, ApiError> {
        self.request(Method::GET, "/admin/users", Option::<&()>::None)
            .await
    }

    pub async fn admin_update_user(
        &self,
        id: &str,
        active: bool,
        admin: bool,
    ) -> Result<Vec<AdminUser>, ApiError> {
        let body = AdminUserUpdate { active, admin };
        self.request(
            Method::PUT,
            &format!("/admin/user/{}", encode_segment(id)),
            Some(&body),
        )
        .await
    }

    pub async fn admin_delete_user(&self, id: &str) -> Result<Vec<AdminUser>, ApiError> {
        self.request(
            Method::DELETE,
            &format!("/admin/user/{}", encode_segment(id)),
            Option::<&()>::None,
        )
        .await
    }

    pub async fn admin_quotas(&self) -> Result<QuotaSettings, ApiError> {
        self.request(Method::GET, "/admin/quotas", Option::<&()>::None)
            .await
    }

    pub async fn set_admin_quotas(
        &self,
        quotas: &QuotaSettings,
    ) -> Result<QuotaSettings, ApiError> {
        self.request(Method::POST, "/admin/quotas", Some(quotas))
            .await
    }

    pub async fn owner_settings(&self) -> Result<OwnerConfig, ApiError> {
        self.request(Method::GET, "/admin/owner-settings", Option::<&()>::None)
            .await
    }

    pub async fn set_owner_settings(&self, config: &OwnerConfig) -> Result<OwnerConfig, ApiError> {
        self.request(Method::POST, "/admin/owner-settings", Some(config))
            .await
    }

    pub async fn push_config(&self) -> Result<PushConfig, ApiError> {
        self.request(Method::GET, "/api/push/config", Option::<&()>::None)
            .await
    }

    pub async fn register_push_subscription(
        &self,
        subscription: &PushSubscriptionRequest,
    ) -> Result<ApiMessage, ApiError> {
        self.request(Method::POST, "/api/push/subscription", Some(subscription))
            .await
    }

    pub async fn delete_push_subscription(&self) -> Result<ApiMessage, ApiError> {
        self.request(
            Method::DELETE,
            "/api/push/subscription",
            Option::<&()>::None,
        )
        .await
    }
}

fn normalize_base(base: String) -> String {
    base.trim().trim_end_matches('/').to_owned()
}

fn is_unauthenticated_path(path: &str) -> bool {
    matches!(
        path,
        "/login" | "/register" | "/qr-login" | "/reset-password"
    ) || path.starts_with("/forgot-password/")
        || path.starts_with("/resend-activation/")
}

fn encode_segment(value: &str) -> String {
    // Emails and ULIDs are normally path-safe. Percent-encode bytes that could
    // change the path structure while keeping '@' readable.
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'@' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{:02X}", byte)),
        }
    }
    out
}

pub fn normalize_blob(data: &[u8]) -> Vec<u8> {
    data.to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unauthenticated_paths_do_not_send_tokens() {
        let mut client = ApiClient::new("https://untamo.example");
        client.set_token("session-token");
        client.set_admin_token("admin-token");

        for path in [
            "/login",
            "/register",
            "/qr-login",
            "/reset-password",
            "/forgot-password/user@example.com",
            "/resend-activation/user@example.com",
        ] {
            let headers = client.auth_headers_for_path(path);
            assert!(headers.is_empty(), "path should be unauthenticated: {path}");
        }

        let headers = client.auth_headers_for_path("/api/update");
        assert_eq!(headers.get("token").unwrap(), "session-token");
        assert_eq!(headers.get("admintoken").unwrap(), "admin-token");
    }

    #[test]
    fn changing_base_clears_credentials() {
        let mut client = ApiClient::new("https://untamo.example");
        client.set_token("session-token");
        client.set_admin_token("admin-token");
        client.set_base("https://untamo.example/");
        assert_eq!(client.token(), "session-token");
        assert_eq!(client.admin_token(), "admin-token");

        client.set_base("https://other.example");
        assert!(client.token().is_empty());
        assert!(client.admin_token().is_empty());
    }
}
