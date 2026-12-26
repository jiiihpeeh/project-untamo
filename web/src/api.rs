use std::collections::HashSet;
use std::fmt;
use std::sync::{Mutex, OnceLock};

use js_sys::{ArrayBuffer, Uint8Array};
use serde::Serialize;
use serde::de::DeserializeOwned;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{Headers, Request, RequestInit, RequestMode, Response, window};

use untamo_core::models::*;

pub const CBOR_MEDIA_TYPE: &str = "application/cbor";
pub const JSON_MEDIA_TYPE: &str = "application/json";
pub const CBOR_WS_SUBPROTOCOL: &str = "untamo.cbor";

#[derive(Clone, Debug, Default)]
pub struct ApiError {
    pub status: Option<u16>,
    pub message: String,
}

impl ApiError {
    pub fn network(message: impl Into<String>) -> Self {
        Self {
            status: None,
            message: message.into(),
        }
    }

    pub fn status(status: u16, message: impl Into<String>) -> Self {
        Self {
            status: Some(status),
            message: message.into(),
        }
    }

    pub fn is_unauthorized(&self) -> bool {
        self.status == Some(401)
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.status {
            Some(status) => write!(f, "HTTP {status}: {}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

impl std::error::Error for ApiError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WireFormat {
    Json,
    Cbor,
}

impl WireFormat {
    fn label(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Cbor => "cbor",
        }
    }
}

fn fallback_bases() -> &'static Mutex<HashSet<String>> {
    static BASES: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    BASES.get_or_init(|| Mutex::new(HashSet::new()))
}

fn normalize_base(base: &str) -> String {
    base.trim().trim_end_matches('/').to_owned()
}

fn is_unauthenticated_path(path: &str) -> bool {
    matches!(
        path,
        "/login" | "/register" | "/qr-login" | "/reset-password"
    ) || path.starts_with("/forgot-password/")
        || path.starts_with("/resend-activation/")
}

fn mark_json_fallback(base: &str) {
    fallback_bases()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(normalize_base(base));
}

/// Diagnostics/testing hook: setting `localStorage["untamo-force-json"] = "1"`
/// forces the web client to use JSON REST and JSON WebSocket fallback even
/// when the server supports CBOR.
pub fn force_json_fallback_requested() -> bool {
    window()
        .and_then(|win| win.local_storage().ok().flatten())
        .and_then(|storage| storage.get_item("untamo-force-json").ok().flatten())
        .is_some_and(|value| matches!(value.trim(), "1" | "true" | "TRUE" | "yes"))
}

fn is_json_fallback(base: &str) -> bool {
    if force_json_fallback_requested() {
        return true;
    }
    fallback_bases()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .contains(&normalize_base(base))
}

fn encode_cbor<T: Serialize>(value: &T) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    ciborium::into_writer(value, &mut out).map_err(|err| err.to_string())?;
    Ok(out)
}

fn decode_cbor<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    ciborium::from_reader(bytes).map_err(|err| err.to_string())
}

async fn compress_gzip(input: &[u8]) -> Result<Vec<u8>, String> {
    let bytes = Uint8Array::from(input);
    let compress = js_sys::Function::new_with_args(
        "bytes",
        "return (async () => { const stream = new CompressionStream('gzip'); const writer = stream.writable.getWriter(); const written = writer.write(bytes).then(() => writer.close()); const buffer = new Response(stream.readable).arrayBuffer(); await written; return new Uint8Array(await buffer); })()",
    );
    let value = compress
        .call1(&JsValue::UNDEFINED, &bytes.into())
        .map_err(|err| js_error(&err))?;
    let promise: js_sys::Promise = value
        .dyn_into()
        .map_err(|_| "Failed to compress request body".to_owned())?;
    let compressed = JsFuture::from(promise)
        .await
        .map_err(|err| js_error(&err))?;
    let compressed: Uint8Array = compressed
        .dyn_into()
        .map_err(|_| "Failed to compress request body".to_owned())?;
    Ok(compressed.to_vec())
}

fn media_type(value: &str) -> String {
    value
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
}

fn is_cbor_content_type(value: Option<&str>) -> bool {
    value.is_some_and(|value| media_type(value) == CBOR_MEDIA_TYPE)
}

fn is_json_content_type(value: Option<&str>) -> bool {
    value.is_some_and(|value| {
        let media = media_type(value);
        media == JSON_MEDIA_TYPE || media.ends_with("+json")
    })
}

fn response_format_label(content_type: Option<&str>) -> &'static str {
    if is_cbor_content_type(content_type) {
        "cbor"
    } else if is_json_content_type(content_type) {
        "json"
    } else {
        "raw"
    }
}

fn decode_error_message(content_type: Option<&str>, bytes: &[u8]) -> Option<String> {
    let body: ErrorBody = if is_cbor_content_type(content_type) {
        ciborium::from_reader(bytes).ok()?
    } else {
        serde_json::from_slice(bytes).ok()?
    };
    body.message.filter(|message| !message.is_empty())
}

struct HttpReply {
    status: u16,
    content_type: Option<String>,
    bytes: Vec<u8>,
}

async fn fetch_raw(
    url: &str,
    method: &str,
    headers: &[(&str, String)],
    body: Option<Vec<u8>>,
) -> Result<HttpReply, ApiError> {
    let headers_obj = Headers::new().map_err(|err| ApiError::network(js_error(&err)))?;
    for (name, value) in headers {
        headers_obj
            .append(name, value)
            .map_err(|err| ApiError::network(js_error(&err)))?;
    }
    let init = RequestInit::new();
    init.set_method(method);
    init.set_mode(RequestMode::Cors);
    init.set_redirect(web_sys::RequestRedirect::Error);
    init.set_headers_headers(&headers_obj);
    if let Some(body) = body {
        let array = Uint8Array::from(body.as_slice());
        init.set_body(&JsValue::from(array));
    }
    let request = Request::new_with_str_and_init(url, &init)
        .map_err(|err| ApiError::network(js_error(&err)))?;
    let window = window().ok_or_else(|| ApiError::network("No browser window"))?;
    let promise = window.fetch_with_request(&request);
    let value = JsFuture::from(promise)
        .await
        .map_err(|err| ApiError::network(format!("Can not contact server: {}", js_error(&err))))?;
    let response: Response = value
        .dyn_into()
        .map_err(|_| ApiError::network("Invalid fetch response"))?;
    let status = response.status();
    let content_type = response.headers().get("content-type").ok().flatten();
    let buffer = JsFuture::from(
        response
            .array_buffer()
            .map_err(|err| ApiError::network(js_error(&err)))?,
    )
    .await
    .map_err(|err| ApiError::network(format!("Failed to read response: {}", js_error(&err))))?;
    let buffer: ArrayBuffer = buffer
        .dyn_into()
        .map_err(|_| ApiError::network("Invalid response body"))?;
    let bytes = Uint8Array::new(&buffer).to_vec();
    Ok(HttpReply {
        status,
        content_type,
        bytes,
    })
}

pub fn js_error(value: &JsValue) -> String {
    value
        .as_string()
        .or_else(|| {
            js_sys::Reflect::get(value, &JsValue::from_str("message"))
                .ok()
                .and_then(|v| v.as_string())
        })
        .unwrap_or_else(|| format!("{value:?}"))
}

fn dev_log(message: impl AsRef<str>) {
    if cfg!(debug_assertions) {
        web_sys::console::log_1(&format!("[wire] {}", message.as_ref()).into());
    }
}

#[derive(Clone, Debug, Default)]
pub struct WebClient {
    pub base: String,
    pub token: String,
    #[cfg(feature = "admin")]
    pub admin_token: String,
}

impl WebClient {
    pub fn new(base: impl Into<String>) -> Self {
        Self {
            base: normalize_base(&base.into()),
            token: String::new(),
            #[cfg(feature = "admin")]
            admin_token: String::new(),
        }
    }

    fn auth_headers_for_path(
        &self,
        path: &str,
        format: WireFormat,
        has_body: bool,
    ) -> Vec<(&'static str, String)> {
        let mut headers = Vec::new();
        if !is_unauthenticated_path(path) {
            if !self.token.is_empty() {
                headers.push(("token", self.token.clone()));
            }
            #[cfg(feature = "admin")]
            if !self.admin_token.is_empty() {
                headers.push(("admintoken", self.admin_token.clone()));
            }
        }
        headers.push((
            "accept",
            match format {
                WireFormat::Cbor => CBOR_MEDIA_TYPE,
                WireFormat::Json => JSON_MEDIA_TYPE,
            }
            .to_owned(),
        ));
        if has_body {
            headers.push((
                "content-type",
                match format {
                    WireFormat::Cbor => CBOR_MEDIA_TYPE,
                    WireFormat::Json => JSON_MEDIA_TYPE,
                }
                .to_owned(),
            ));
        }
        headers
    }

    async fn request<T: DeserializeOwned, B: Serialize>(
        &self,
        method: &str,
        path: &str,
        body: Option<&B>,
    ) -> Result<T, ApiError> {
        let url = format!("{}{}", self.base, path);
        let mut format = if is_json_fallback(&self.base) {
            WireFormat::Json
        } else {
            WireFormat::Cbor
        };
        let mut compress_request = true;
        loop {
            let encoded = match body {
                Some(body) => Some(match format {
                    WireFormat::Cbor => encode_cbor(body)
                        .map_err(|err| ApiError::network(format!("Invalid request: {err}")))?,
                    WireFormat::Json => serde_json::to_vec(body)
                        .map_err(|err| ApiError::network(format!("Invalid request: {err}")))?,
                }),
                None => None,
            };
            let (encoded, encoding) = match encoded {
                Some(bytes) if compress_request && !bytes.is_empty() => {
                    let compressed = compress_gzip(&bytes)
                        .await
                        .map_err(|err| ApiError::network(format!("Invalid request: {err}")))?;
                    (Some(compressed), "gzip")
                }
                other => (other, "identity"),
            };
            let compressed = encoding != "identity";
            let body_len = encoded.as_ref().map_or(0, Vec::len);
            dev_log(format!(
                "HTTP {} {} wire={} enc={} body_bytes={}",
                method,
                path,
                format.label(),
                encoding,
                body_len
            ));
            let mut headers = self.auth_headers_for_path(path, format, encoded.is_some());
            if compressed {
                headers.push(("content-encoding", encoding.to_owned()));
            }
            let reply = fetch_raw(&url, method, &headers, encoded).await?;
            dev_log(format!(
                "HTTP {} {} wire={} -> status={} resp={} resp_ct={} resp_bytes={}",
                method,
                path,
                format.label(),
                reply.status,
                response_format_label(reply.content_type.as_deref()),
                reply.content_type.as_deref().unwrap_or("-"),
                reply.bytes.len()
            ));
            if !(200..300).contains(&reply.status) {
                if compressed && matches!(reply.status, 400 | 415) {
                    let legacy_cbor = format == WireFormat::Cbor
                        && body.is_some()
                        && is_json_content_type(reply.content_type.as_deref())
                        && !is_cbor_content_type(reply.content_type.as_deref());
                    if legacy_cbor {
                        mark_json_fallback(&self.base);
                        format = WireFormat::Json;
                    }
                    dev_log(format!(
                        "HTTP {} {} request encoding=gzip rejected (status={}); retrying uncompressed{}",
                        method,
                        path,
                        reply.status,
                        if legacy_cbor { " as json" } else { "" }
                    ));
                    compress_request = false;
                    continue;
                }
                if format == WireFormat::Cbor
                    && body.is_some()
                    && matches!(reply.status, 400 | 415)
                    && is_json_content_type(reply.content_type.as_deref())
                {
                    dev_log(format!(
                        "HTTP {} {} wire=cbor rejected by legacy server (status={}); falling back to json",
                        method, path, reply.status
                    ));
                    mark_json_fallback(&self.base);
                    format = WireFormat::Json;
                    continue;
                }
                let message = decode_error_message(reply.content_type.as_deref(), &reply.bytes)
                    .unwrap_or_else(|| format!("Request failed ({})", reply.status));
                return Err(ApiError::status(reply.status, message));
            }
            if reply.bytes.is_empty() {
                return serde_json::from_str::<T>("null")
                    .map_err(|err| ApiError::network(format!("Invalid response: {err}")));
            }
            return if is_cbor_content_type(reply.content_type.as_deref()) {
                decode_cbor::<T>(&reply.bytes)
                    .map_err(|err| ApiError::network(format!("Invalid response: {err}")))
            } else {
                serde_json::from_slice::<T>(&reply.bytes)
                    .map_err(|err| ApiError::network(format!("Invalid response: {err}")))
            };
        }
    }

    pub async fn request_bytes(&self, path: &str) -> Result<Vec<u8>, ApiError> {
        let url = format!("{}{}", self.base, path);
        let format = if is_json_fallback(&self.base) {
            WireFormat::Json
        } else {
            WireFormat::Cbor
        };
        let headers = self.auth_headers_for_path(path, format, false);
        dev_log(format!(
            "HTTP GET {} wire={} body_bytes=0",
            path,
            format.label()
        ));
        let reply = fetch_raw(&url, "GET", &headers, None).await?;
        dev_log(format!(
            "HTTP GET {} wire={} -> status={} resp={} resp_ct={} resp_bytes={}",
            path,
            format.label(),
            reply.status,
            response_format_label(reply.content_type.as_deref()),
            reply.content_type.as_deref().unwrap_or("-"),
            reply.bytes.len()
        ));
        if !(200..300).contains(&reply.status) {
            return Err(ApiError::status(
                reply.status,
                decode_error_message(reply.content_type.as_deref(), &reply.bytes)
                    .unwrap_or_else(|| format!("Request failed ({})", reply.status)),
            ));
        }
        if is_cbor_content_type(reply.content_type.as_deref()) {
            match decode_cbor::<ciborium::Value>(&reply.bytes) {
                Ok(ciborium::Value::Bytes(bytes)) => Ok(bytes),
                Ok(other) => Err(ApiError::network(format!(
                    "Expected CBOR byte string, got {other:?}"
                ))),
                Err(err) => Err(ApiError::network(format!("Invalid response: {err}"))),
            }
        } else {
            Ok(reply.bytes)
        }
    }

    pub async fn login(&self, email: &str, password: &str) -> Result<LoginResponse, ApiError> {
        let body = LoginRequest {
            email: email.to_owned(),
            password: password.to_owned(),
        };
        self.request::<LoginResponse, _>("POST", "/login", Some(&body))
            .await
    }

    pub async fn register(&self, body: &RegisterRequest) -> Result<ApiMessage, ApiError> {
        self.request::<ApiMessage, _>("POST", "/register", Some(body))
            .await
    }

    pub async fn refresh_token(&self) -> Result<RefreshTokenResponse, ApiError> {
        self.request::<RefreshTokenResponse, ()>("GET", "/api/refresh-token", None)
            .await
    }

    pub async fn is_session_valid(&self) -> Result<ApiMessage, ApiError> {
        self.request::<ApiMessage, ()>("GET", "/api/is-session-valid", None)
            .await
    }

    pub async fn update(&self) -> Result<UpdateResponse, ApiError> {
        self.request::<UpdateResponse, ()>("GET", "/api/update", None)
            .await
    }

    pub async fn get_web_colors(&self) -> Result<UserColors, ApiError> {
        self.request::<UserColors, ()>("GET", "/api/web-colors", None)
            .await
    }

    pub async fn set_web_colors(&self, colors: &UserColors) -> Result<ApiMessage, ApiError> {
        let filtered: std::collections::BTreeMap<&String, &CardColors> = colors
            .iter()
            .filter(|(name, _)| name.as_str() != "Light" && name.as_str() != "Dark")
            .collect();
        self.request::<ApiMessage, _>("POST", "/api/web-colors", Some(&filtered))
            .await
    }

    pub async fn edit_user(
        &self,
        email: &str,
        body: &EditUserRequest,
    ) -> Result<ApiMessage, ApiError> {
        self.request::<ApiMessage, _>(
            "PUT",
            &format!("/api/edit-user/{}", encode_segment(email)),
            Some(body),
        )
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
        self.request::<Device, _>("POST", "/api/device", Some(&body))
            .await
    }

    pub async fn update_device(&self, device: &Device) -> Result<Device, ApiError> {
        let body = DevicePayload::from_device(device);
        self.request::<Device, _>(
            "PUT",
            &format!("/api/device/{}", encode_segment(&device.id)),
            Some(&body),
        )
        .await
    }

    pub async fn delete_device(&self, id: &str) -> Result<ApiMessage, ApiError> {
        self.request::<ApiMessage, ()>(
            "DELETE",
            &format!("/api/device/{}", encode_segment(id)),
            None,
        )
        .await
    }

    pub async fn create_alarm(&self, alarm: &Alarm) -> Result<Alarm, ApiError> {
        self.request::<Alarm, _>("POST", "/api/alarm", Some(alarm))
            .await
    }

    pub async fn update_alarm(&self, alarm: &Alarm) -> Result<Alarm, ApiError> {
        self.request::<Alarm, _>(
            "PUT",
            &format!("/api/alarm/{}", encode_segment(&alarm.id)),
            Some(alarm),
        )
        .await
    }

    pub async fn delete_alarm(&self, id: &str) -> Result<ApiMessage, ApiError> {
        self.request::<ApiMessage, ()>(
            "DELETE",
            &format!("/api/alarm/{}", encode_segment(id)),
            None,
        )
        .await
    }

    pub async fn create_timer(&self, timer: &Timer) -> Result<Timer, ApiError> {
        self.request::<Timer, _>("POST", "/api/timer", Some(timer))
            .await
    }

    pub async fn update_timer(&self, timer: &Timer) -> Result<Timer, ApiError> {
        self.request::<Timer, _>(
            "PUT",
            &format!("/api/timer/{}", encode_segment(&timer.id)),
            Some(timer),
        )
        .await
    }

    pub async fn delete_timer(&self, id: &str) -> Result<ApiMessage, ApiError> {
        self.request::<ApiMessage, ()>(
            "DELETE",
            &format!("/api/timer/{}", encode_segment(id)),
            None,
        )
        .await
    }

    pub async fn export_stopwatch_xlsx(&self) -> Result<Vec<u8>, ApiError> {
        self.request_bytes("/api/stopwatch/export.xlsx").await
    }

    pub async fn push_config(&self) -> Result<PushConfig, ApiError> {
        self.request::<PushConfig, ()>("GET", "/api/push/config", None)
            .await
    }

    pub async fn register_push_subscription(
        &self,
        subscription: &PushSubscriptionRequest,
    ) -> Result<ApiMessage, ApiError> {
        self.request::<ApiMessage, _>("POST", "/api/push/subscription", Some(subscription))
            .await
    }

    pub async fn delete_push_subscription(&self) -> Result<ApiMessage, ApiError> {
        self.request::<ApiMessage, ()>("DELETE", "/api/push/subscription", None)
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
        self.request::<ApiMessage, _>("POST", "/api/activate-account", Some(&body))
            .await
    }

    pub async fn resend_activation(&self, email: &str) -> Result<ApiMessage, ApiError> {
        self.request::<ApiMessage, ()>(
            "PUT",
            &format!("/resend-activation/{}", encode_segment(email)),
            None,
        )
        .await
    }

    pub async fn forgot_password(&self, email: &str) -> Result<ApiMessage, ApiError> {
        self.request::<ApiMessage, ()>(
            "PUT",
            &format!("/forgot-password/{}", encode_segment(email)),
            None,
        )
        .await
    }

    pub async fn reset_password(
        &self,
        body: &ResetPasswordRequest,
    ) -> Result<ApiMessage, ApiError> {
        self.request::<ApiMessage, _>("POST", "/reset-password", Some(body))
            .await
    }

    pub async fn qr_token(&self) -> Result<QrTokenResponse, ApiError> {
        self.request::<QrTokenResponse, ()>("GET", "/api/qr-token", None)
            .await
    }

    pub async fn qr_login(&self, qr_token: &str) -> Result<LoginResponse, ApiError> {
        let body = QrTokenRequest {
            qr_token: qr_token.to_owned(),
        };
        self.request::<LoginResponse, _>("POST", "/qr-login", Some(&body))
            .await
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

    pub async fn audio_list(&self) -> Result<Vec<String>, ApiError> {
        self.request::<Vec<String>, ()>("GET", "/audio-resources/resource_list.json", None)
            .await
    }

    pub async fn get_cbor_asset<T: DeserializeOwned>(&self, path: &str) -> Result<T, ApiError> {
        let url = format!("{}{}", self.base, path);
        let headers = self.auth_headers_for_path(path, WireFormat::Cbor, false);
        dev_log(format!("HTTP GET {} wire=cbor body_bytes=0", path));
        let reply = fetch_raw(&url, "GET", &headers, None).await?;
        dev_log(format!(
            "HTTP GET {} wire=cbor -> status={} resp={} resp_ct={} resp_bytes={}",
            path,
            reply.status,
            response_format_label(reply.content_type.as_deref()),
            reply.content_type.as_deref().unwrap_or("-"),
            reply.bytes.len()
        ));
        if !(200..300).contains(&reply.status) {
            return Err(ApiError::status(
                reply.status,
                decode_error_message(reply.content_type.as_deref(), &reply.bytes)
                    .unwrap_or_else(|| format!("Request failed ({})", reply.status)),
            ));
        }
        if is_cbor_content_type(reply.content_type.as_deref()) {
            decode_cbor::<T>(&reply.bytes)
                .map_err(|err| ApiError::network(format!("Invalid response: {err}")))
        } else if is_json_content_type(reply.content_type.as_deref()) {
            serde_json::from_slice::<T>(&reply.bytes)
                .map_err(|err| ApiError::network(format!("Invalid response: {err}")))
        } else {
            decode_cbor::<T>(&reply.bytes).or_else(|_| {
                serde_json::from_slice::<T>(&reply.bytes)
                    .map_err(|err| ApiError::network(format!("Invalid response: {err}")))
            })
        }
    }

    pub async fn get_json<T: DeserializeOwned>(&self, path: &str) -> Result<T, ApiError> {
        let url = format!("{}{}", self.base, path);
        let headers = self.auth_headers_for_path(path, WireFormat::Json, false);
        dev_log(format!("HTTP GET {} wire=json body_bytes=0", path));
        let reply = fetch_raw(&url, "GET", &headers, None).await?;
        dev_log(format!(
            "HTTP GET {} wire=json -> status={} resp={} resp_ct={} resp_bytes={}",
            path,
            reply.status,
            response_format_label(reply.content_type.as_deref()),
            reply.content_type.as_deref().unwrap_or("-"),
            reply.bytes.len()
        ));
        if !(200..300).contains(&reply.status) {
            return Err(ApiError::status(
                reply.status,
                decode_error_message(reply.content_type.as_deref(), &reply.bytes)
                    .unwrap_or_else(|| format!("Request failed ({})", reply.status)),
            ));
        }
        if is_cbor_content_type(reply.content_type.as_deref()) {
            decode_cbor::<T>(&reply.bytes)
                .map_err(|err| ApiError::network(format!("Invalid response: {err}")))
        } else {
            serde_json::from_slice::<T>(&reply.bytes)
                .map_err(|err| ApiError::network(format!("Invalid response: {err}")))
        }
    }

    #[cfg(feature = "admin")]
    pub async fn admin_login(&self, password: &str) -> Result<AdminLoginResponse, ApiError> {
        #[derive(Serialize)]
        struct Body<'a> {
            password: &'a str,
        }
        self.request::<AdminLoginResponse, _>("POST", "/api/admin", Some(&Body { password }))
            .await
    }

    #[cfg(feature = "admin")]
    pub async fn admin_users(&self) -> Result<Vec<AdminUser>, ApiError> {
        self.request::<Vec<AdminUser>, ()>("GET", "/admin/users", None)
            .await
    }

    #[cfg(feature = "admin")]
    pub async fn admin_update_user(
        &self,
        id: &str,
        active: bool,
        admin: bool,
    ) -> Result<Vec<AdminUser>, ApiError> {
        let body = AdminUserUpdate { active, admin };
        self.request::<Vec<AdminUser>, _>(
            "PUT",
            &format!("/admin/user/{}", encode_segment(id)),
            Some(&body),
        )
        .await
    }

    #[cfg(feature = "admin")]
    pub async fn admin_delete_user(&self, id: &str) -> Result<Vec<AdminUser>, ApiError> {
        self.request::<Vec<AdminUser>, ()>(
            "DELETE",
            &format!("/admin/user/{}", encode_segment(id)),
            None,
        )
        .await
    }

    #[cfg(feature = "admin")]
    pub async fn admin_quotas(&self) -> Result<QuotaSettings, ApiError> {
        self.request::<QuotaSettings, ()>("GET", "/admin/quotas", None)
            .await
    }

    #[cfg(feature = "admin")]
    pub async fn set_admin_quotas(
        &self,
        quotas: &QuotaSettings,
    ) -> Result<QuotaSettings, ApiError> {
        self.request::<QuotaSettings, _>("POST", "/admin/quotas", Some(quotas))
            .await
    }

    #[cfg(feature = "admin")]
    pub async fn owner_settings(&self) -> Result<OwnerConfig, ApiError> {
        self.request::<OwnerConfig, ()>("GET", "/admin/owner-settings", None)
            .await
    }

    #[cfg(feature = "admin")]
    pub async fn set_owner_settings(&self, config: &OwnerConfig) -> Result<OwnerConfig, ApiError> {
        self.request::<OwnerConfig, _>("POST", "/admin/owner-settings", Some(config))
            .await
    }

    pub async fn logout(&self) -> Result<ApiMessage, ApiError> {
        #[derive(Serialize)]
        struct Body<'a> {
            msg: &'a str,
        }
        self.request::<ApiMessage, _>(
            "POST",
            "/logout",
            Some(&Body {
                msg: "smell you later",
            }),
        )
        .await
    }

    pub async fn ping(base: &str) -> Result<(), ApiError> {
        let url = format!("{}/ping", normalize_base(base));
        let reply = fetch_raw(&url, "GET", &[], None).await?;
        dev_log(format!(
            "HTTP GET /ping -> status={} resp=raw",
            reply.status
        ));
        if (200..300).contains(&reply.status) {
            Ok(())
        } else {
            Err(ApiError::status(reply.status, "Server is not responding"))
        }
    }
}

fn encode_segment(value: &str) -> String {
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

pub fn websocket_url(base: &str, path: &str) -> String {
    let base = base.trim().trim_end_matches('/');
    let mut ws = if let Some(rest) = base.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = base.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        base.to_owned()
    };
    if !path.is_empty() {
        ws.push_str(path);
    }
    ws
}

/// Check password strength over the `/register-check` WebSocket, preferring
/// binary CBOR frames with `untamo.cbor` and falling back to JSON text frames.
pub async fn check_password_strength(
    base: &str,
    request: &RegisterRequest,
) -> Result<RegisterCheckResponse, ApiError> {
    let mut last_error = None;
    for subprotocol in [Some(CBOR_WS_SUBPROTOCOL), None] {
        match attempt_check_password(base, request, subprotocol).await {
            Ok(response) => return Ok(response),
            Err(error) => {
                dev_log(format!(
                    "WS /register-check format={} failed ({}); trying next transport",
                    if subprotocol.is_some() {
                        "cbor"
                    } else {
                        "json"
                    },
                    error.message
                ));
                last_error = Some(error);
            }
        }
    }
    Err(last_error.unwrap_or_else(|| ApiError::network("Password check failed")))
}

#[cfg(test)]
mod wasm_tests {
    use super::*;
    use serde_json::json;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn cbor_and_json_content_helpers_roundtrip_on_wasm() {
        assert_eq!(
            media_type("Application/CBOR; charset=utf-8"),
            CBOR_MEDIA_TYPE
        );
        assert!(is_cbor_content_type(Some("application/cbor")));
        assert!(is_json_content_type(Some(
            "application/json; charset=utf-8"
        )));
        assert!(is_json_content_type(Some("application/problem+json")));
        assert_eq!(response_format_label(Some("application/cbor")), "cbor");
        assert_eq!(response_format_label(Some("application/json")), "json");
        assert_eq!(response_format_label(None), "raw");

        let value = json!({
            "id": "alarm-1",
            "time": [7, 30],
            "devices": ["dev-1"],
            "active": true,
        });
        let encoded = encode_cbor(&value).expect("encode CBOR");
        let decoded: serde_json::Value = decode_cbor(&encoded).expect("decode CBOR");
        assert_eq!(decoded, value);

        assert_eq!(
            decode_error_message(Some("application/cbor"), &encoded_error("Session expired")),
            Some("Session expired".to_owned())
        );
        assert_eq!(
            decode_error_message(Some("application/json"), br#"{"message":"Bad request"}"#),
            Some("Bad request".to_owned())
        );

        let storage = window().and_then(|win| win.local_storage().ok().flatten());
        if let Some(storage) = storage {
            let _ = storage.remove_item("untamo-force-json");
            assert!(!force_json_fallback_requested());
            assert!(!is_json_fallback("http://legacy.example"));
            let _ = storage.set_item("untamo-force-json", "1");
            assert!(force_json_fallback_requested());
            assert!(is_json_fallback("http://legacy.example"));
            let _ = storage.remove_item("untamo-force-json");
            assert!(!force_json_fallback_requested());
        }
    }

    fn encoded_error(message: &str) -> Vec<u8> {
        let mut out = Vec::new();
        ciborium::into_writer(&json!({ "message": message }), &mut out).expect("encode error");
        out
    }

    #[wasm_bindgen_test]
    fn model_and_domain_helpers_work_on_wasm() {
        use untamo_core::domain::alarm_time::{
            format_remaining_clock, next_alarm_daily, time_to_units,
        };
        use untamo_core::domain::formatting::{
            h24_to_h12, stringify_date_arr, stringify_time, time24h_to_time12h,
        };
        use untamo_core::models::{Alarm, AlarmCases, Device, DeviceType};

        assert_eq!(h24_to_h12(0), 12);
        assert_eq!(h24_to_h12(13), 1);
        assert_eq!(time24h_to_time12h([19, 10]), ([7, 10], "PM"));
        assert_eq!(stringify_time([7, 5]), "07:05");
        assert_eq!(stringify_date_arr([2099, 1, 2]), "2099-01-02");
        assert_eq!(format_remaining_clock(3661), "01:01:01");
        assert_eq!(time_to_units(3661).hours, 1);

        let alarm = Alarm {
            id: "a1".to_owned(),
            occurrence: AlarmCases::Daily,
            time: [7, 30],
            weekdays: 0,
            date: [0, 0, 0],
            label: "Wake".to_owned(),
            devices: vec!["d1".to_owned()],
            snooze: vec![0],
            tune: "rooster".to_owned(),
            active: true,
            modified: 0,
            fingerprint: String::new(),
            close_task: false,
            offline: false,
        };
        let next = next_alarm_daily([7, 30], chrono::Local::now());
        assert!(next.timestamp() > chrono::Local::now().timestamp());
        let device = Device {
            id: "d1".to_owned(),
            device_name: "Phone".to_owned(),
            device_type: DeviceType::Phone,
        };
        let roundtrip: Device =
            serde_json::from_str(&serde_json::to_string(&device).unwrap()).unwrap();
        assert_eq!(roundtrip.device_name, "Phone");
        assert_eq!(alarm.time, [7, 30]);
    }
}

async fn attempt_check_password(
    base: &str,
    request: &RegisterRequest,
    subprotocol: Option<&str>,
) -> Result<RegisterCheckResponse, ApiError> {
    use futures_channel::oneshot;
    use wasm_bindgen::closure::Closure;
    use web_sys::{BinaryType, MessageEvent, WebSocket};

    let url = websocket_url(base, "/register-check");
    let ws = match subprotocol {
        Some(protocol) => WebSocket::new_with_str(&url, protocol),
        None => WebSocket::new(&url),
    }
    .map_err(|err| {
        ApiError::network(format!(
            "Password check connection failed: {}",
            js_error(&err)
        ))
    })?;
    ws.set_binary_type(BinaryType::Arraybuffer);
    let (tx, rx) = oneshot::channel::<Result<RegisterCheckResponse, String>>();
    let tx = std::rc::Rc::new(std::cell::RefCell::new(Some(tx)));
    let request_json =
        serde_json::to_string(request).map_err(|err| ApiError::network(err.to_string()))?;
    let request_cbor = encode_cbor(request).map_err(|err| ApiError::network(err.to_string()))?;

    let ws_open = ws.clone();
    let tx_open = tx.clone();
    let on_open = Closure::<dyn FnMut()>::new(move || {
        let use_cbor = ws_open.protocol() == CBOR_WS_SUBPROTOCOL;
        dev_log(format!(
            "WS connect route=/register-check format={} subprotocol={}",
            if use_cbor { "cbor" } else { "json" },
            if use_cbor {
                CBOR_WS_SUBPROTOCOL
            } else {
                "none"
            }
        ));
        if use_cbor {
            dev_log(format!(
                "WS /register-check send=cbor bytes={}",
                request_cbor.len()
            ));
            let _ = ws_open.send_with_u8_array(&request_cbor);
        } else {
            dev_log(format!(
                "WS /register-check send=json bytes={}",
                request_json.len()
            ));
            let _ = ws_open.send_with_str(&request_json);
        }
        let _ = tx_open;
    });
    ws.set_onopen(Some(on_open.as_ref().unchecked_ref()));
    on_open.forget();

    let ws_msg = ws.clone();
    let tx_msg = tx.clone();
    let on_message = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
        let data = event.data();
        let result = if let Some(text) = data.as_string() {
            dev_log(format!("WS /register-check recv=json bytes={}", text.len()));
            serde_json::from_str::<RegisterCheckResponse>(&text).map_err(|err| err.to_string())
        } else if let Ok(buffer) = data.dyn_into::<ArrayBuffer>() {
            let bytes = Uint8Array::new(&buffer).to_vec();
            let use_cbor = ws_msg.protocol() == CBOR_WS_SUBPROTOCOL;
            dev_log(format!(
                "WS /register-check recv={} bytes={}",
                if use_cbor { "cbor" } else { "json-binary" },
                bytes.len()
            ));
            if use_cbor {
                decode_cbor::<RegisterCheckResponse>(&bytes)
            } else {
                serde_json::from_slice::<RegisterCheckResponse>(&bytes)
                    .map_err(|err| err.to_string())
                    .or_else(|_| decode_cbor::<RegisterCheckResponse>(&bytes))
            }
        } else {
            Err("Invalid password check response".to_owned())
        };
        if let Some(tx) = tx_msg.borrow_mut().take() {
            let _ = tx.send(result);
        }
        let _ = ws_msg.close();
    });
    ws.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
    on_message.forget();

    let tx_err = tx.clone();
    let ws_err = ws.clone();
    let on_error = Closure::<dyn FnMut()>::new(move || {
        if let Some(tx) = tx_err.borrow_mut().take() {
            let _ = tx.send(Err("Password check connection failed".to_owned()));
        }
        let _ = ws_err.close();
    });
    ws.set_onerror(Some(on_error.as_ref().unchecked_ref()));
    on_error.forget();

    let tx_close = tx.clone();
    let on_close = Closure::<dyn FnMut()>::new(move || {
        if let Some(tx) = tx_close.borrow_mut().take() {
            let _ = tx.send(Err("Password check connection closed".to_owned()));
        }
    });
    ws.set_onclose(Some(on_close.as_ref().unchecked_ref()));
    on_close.forget();

    let result = rx
        .await
        .map_err(|_| ApiError::network("Password check connection closed"))?;
    result.map_err(ApiError::network)
}
