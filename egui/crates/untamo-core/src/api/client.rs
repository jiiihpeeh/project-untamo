use std::time::Duration;

use reqwest::Method;
use reqwest::header::{CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::models::*;

use super::ApiError;

#[derive(Clone)]
pub struct ApiClient {
    http: reqwest::Client,
    base: String,
    token: String,
    admin_token: String,
}

impl ApiClient {
    pub fn new(base: impl Into<String>) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .connect_timeout(Duration::from_secs(8))
            .user_agent("Untamo/0.1 egui")
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            http,
            base: normalize_base(base.into()),
            token: String::new(),
            admin_token: String::new(),
        }
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    pub fn set_base(&mut self, base: impl Into<String>) {
        self.base = normalize_base(base.into());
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

    async fn request<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<&impl Serialize>,
    ) -> Result<T, ApiError> {
        let url = format!("{}{}", self.base, path);
        let mut req = self.http.request(method, url).headers(self.auth_headers());
        if let Some(body) = body {
            req = req.header(CONTENT_TYPE, "application/json").json(body);
        }
        let response = req
            .send()
            .await
            .map_err(|err| ApiError::network(format!("Can not contact server: {err}")))?;
        let status = response.status();
        let bytes = response
            .bytes()
            .await
            .map_err(|err| ApiError::network(format!("Failed to read response: {err}")))?;
        if !status.is_success() {
            let message = serde_json::from_slice::<ErrorBody>(&bytes)
                .ok()
                .and_then(|body| body.message)
                .filter(|msg| !msg.is_empty())
                .unwrap_or_else(|| {
                    status
                        .canonical_reason()
                        .unwrap_or("Request failed")
                        .to_owned()
                });
            return Err(ApiError::status(status.as_u16(), message));
        }
        if bytes.is_empty() {
            return serde_json::from_slice::<serde_json::Value>(b"null")
                .map_err(|err| ApiError::network(err.to_string()))
                .and_then(|_| {
                    serde_json::from_str::<T>("null")
                        .map_err(|err| ApiError::network(format!("Invalid response: {err}")))
                });
        }
        serde_json::from_slice::<T>(&bytes)
            .map_err(|err| ApiError::network(format!("Invalid response: {err}")))
    }

    async fn request_bytes(&self, path: &str) -> Result<Vec<u8>, ApiError> {
        let url = format!("{}{}", self.base, path);
        let response = self
            .http
            .get(url)
            .headers(self.auth_headers())
            .send()
            .await
            .map_err(|err| ApiError::network(format!("Can not contact server: {err}")))?;
        let status = response.status();
        let bytes = response
            .bytes()
            .await
            .map_err(|err| ApiError::network(format!("Failed to read response: {err}")))?;
        if !status.is_success() {
            return Err(ApiError::status(
                status.as_u16(),
                status
                    .canonical_reason()
                    .unwrap_or("Request failed")
                    .to_owned(),
            ));
        }
        Ok(bytes.to_vec())
    }

    pub async fn ping(base: &str) -> Result<(), ApiError> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .map_err(|err| ApiError::network(err.to_string()))?;
        let url = format!("{}/ping", normalize_base(base.to_owned()));
        let response = client
            .get(url)
            .send()
            .await
            .map_err(|err| ApiError::network(format!("Server is not responding: {err}")))?;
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
        self.request_bytes(&format!("/audio-resources/{}.opus", encode_segment(name)))
            .await
    }

    pub async fn audio_file_wav(&self, name: &str) -> Result<Vec<u8>, ApiError> {
        self.request_bytes(&format!("/audio-resources/{}.wav", encode_segment(name)))
            .await
    }

    pub async fn audio_file_opus(&self, name: &str) -> Result<Vec<u8>, ApiError> {
        self.request_bytes(&format!("/audio-resources/{}.opus", encode_segment(name)))
            .await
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
