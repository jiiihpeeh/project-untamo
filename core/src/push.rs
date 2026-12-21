use std::fmt;
use std::time::Duration;

use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE};
use reqwest::{Client, Method, StatusCode};
use serde::{Deserialize, Serialize};

use super::api::wire::{self, WireFormat};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeRegistration {
    pub uaid: String,
    #[serde(rename = "channelID")]
    pub channel_id: String,
    pub endpoint: String,
    pub secret: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PushBridgeError {
    Network(String),
    Http { status: u16, message: String },
    InvalidResponse(String),
}

impl PushBridgeError {
    pub fn is_reregister(&self) -> bool {
        matches!(
            self,
            Self::Http { status, .. } if matches!(*status, 401 | 404 | 410)
        )
    }

    pub fn is_cleanup_done(&self) -> bool {
        matches!(
            self,
            Self::Http { status, .. } if matches!(*status, 401 | 403 | 404 | 410)
        )
    }

    pub fn is_retryable(&self) -> bool {
        match self {
            Self::Network(_) => true,
            Self::Http { status, .. } => *status == 429 || *status >= 500,
            Self::InvalidResponse(_) => false,
        }
    }

    pub fn status(&self) -> Option<u16> {
        match self {
            Self::Http { status, .. } => Some(*status),
            Self::Network(_) | Self::InvalidResponse(_) => None,
        }
    }
}

impl fmt::Display for PushBridgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Network(message) => write!(f, "Network error: {message}"),
            Self::Http { status, message } => {
                write!(f, "Push bridge returned HTTP {status}: {message}")
            }
            Self::InvalidResponse(message) => write!(f, "Invalid push bridge response: {message}"),
        }
    }
}

impl std::error::Error for PushBridgeError {}

fn http_client() -> Client {
    Client::builder()
        .timeout(Duration::from_secs(15))
        .connect_timeout(Duration::from_secs(8))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("Untamo/0.1 egui")
        .build()
        .unwrap_or_else(|_| Client::new())
}

fn registration_url(
    endpoint_base: &str,
    app_id: &str,
    uaid: Option<&str>,
) -> Result<String, PushBridgeError> {
    let base = endpoint_base.trim().trim_end_matches('/');
    let app_id = app_id.trim();
    let test_local_http = cfg!(test)
        && (base.starts_with("http://127.0.0.1:") || base.starts_with("http://localhost:"));
    if !base.starts_with("https://") && !test_local_http
        || app_id.is_empty()
        || !app_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
    {
        return Err(PushBridgeError::InvalidResponse(
            "Invalid push endpoint base or app id".to_owned(),
        ));
    }
    let mut url = format!("{base}/v1/fcm/{app_id}/registration");
    if let Some(uaid) = uaid {
        if uaid.is_empty() {
            return Err(PushBridgeError::InvalidResponse("Missing UAID".to_owned()));
        }
        url.push('/');
        url.push_str(uaid);
    }
    Ok(url)
}

fn path_from_url(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    match rest.find('/') {
        Some(index) => &rest[index..],
        None => "/",
    }
}

struct BridgeHttpResponse {
    status: StatusCode,
    headers: reqwest::header::HeaderMap,
    bytes: Vec<u8>,
}

async fn send_bridge_request<B: Serialize>(
    endpoint_base: &str,
    method: Method,
    url: String,
    auth: Option<&str>,
    body: Option<&B>,
) -> Result<BridgeHttpResponse, PushBridgeError> {
    let client = http_client();
    let mut format = wire::WireMode::Auto.resolve(endpoint_base);
    let path = path_from_url(&url);

    loop {
        let media_type = match format {
            WireFormat::Cbor => wire::CBOR_MEDIA_TYPE,
            WireFormat::Json => wire::JSON_MEDIA_TYPE,
        };
        let mut request = client
            .request(method.clone(), &url)
            .header(ACCEPT, media_type);
        if let Some(auth) = auth {
            request = request.header(AUTHORIZATION, format!("Bearer {auth}"));
        }
        let mut body_bytes = 0usize;
        if let Some(body) = body {
            let encoded = wire::encode_body(body, format).map_err(|error| {
                PushBridgeError::InvalidResponse(format!("Invalid request: {error}"))
            })?;
            body_bytes = encoded.len();
            request = request.header(CONTENT_TYPE, media_type).body(encoded);
        }
        if cfg!(debug_assertions) {
            tracing::info!(
                target: "untamo_wire",
                "wire HTTP {} {} wire={} body_bytes={}",
                method.as_str(),
                path,
                wire::format_name(format),
                body_bytes,
            );
        }
        let response = request
            .send()
            .await
            .map_err(|error| PushBridgeError::Network(error.to_string()))?;
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = response
            .bytes()
            .await
            .map_err(|error| PushBridgeError::Network(error.to_string()))?
            .to_vec();

        if !status.is_success()
            && format == WireFormat::Cbor
            && body.is_some()
            && matches!(status.as_u16(), 400 | 415)
            && wire::response_is_json(&headers)
            && !wire::response_is_cbor(&headers)
        {
            if cfg!(debug_assertions) {
                tracing::info!(
                    target: "untamo_wire",
                    "wire HTTP {} {} wire=cbor rejected by legacy bridge (status={}); falling back to json",
                    method.as_str(),
                    path,
                    status.as_u16(),
                );
            }
            wire::mark_json_fallback(endpoint_base);
            format = WireFormat::Json;
            continue;
        }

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
        return Ok(BridgeHttpResponse {
            status,
            headers,
            bytes,
        });
    }
}

fn error_from_bridge_response(response: BridgeHttpResponse) -> PushBridgeError {
    let status = response.status;
    if let Some(message) = wire::decode_error_message(&response.headers, &response.bytes) {
        return PushBridgeError::Http {
            status: status.as_u16(),
            message,
        };
    }
    let text: String = String::from_utf8_lossy(&response.bytes)
        .trim()
        .chars()
        .take(240)
        .collect();
    PushBridgeError::Http {
        status: status.as_u16(),
        message: if text.is_empty() {
            status
                .canonical_reason()
                .unwrap_or("Request failed")
                .to_owned()
        } else {
            text
        },
    }
}

fn decode_bridge_body<T: serde::de::DeserializeOwned>(
    response: &BridgeHttpResponse,
) -> Result<T, PushBridgeError> {
    wire::decode_body(&response.headers, &response.bytes).map_err(PushBridgeError::InvalidResponse)
}

#[derive(Serialize)]
struct BridgeRegisterBody<'a> {
    token: &'a str,
    key: &'a str,
}

#[derive(Serialize)]
struct BridgeUpdateTokenBody<'a> {
    token: &'a str,
}

pub async fn bridge_register(
    endpoint_base: &str,
    app_id: &str,
    fcm_token: &str,
    vapid_public_key: &str,
) -> Result<BridgeRegistration, PushBridgeError> {
    if fcm_token.trim().is_empty() || vapid_public_key.trim().is_empty() {
        return Err(PushBridgeError::InvalidResponse(
            "Missing FCM token or VAPID public key".to_owned(),
        ));
    }
    let url = registration_url(endpoint_base, app_id, None)?;
    let body = BridgeRegisterBody {
        token: fcm_token,
        key: vapid_public_key,
    };
    let response = send_bridge_request(endpoint_base, Method::POST, url, None, Some(&body)).await?;
    if !response.status.is_success() {
        return Err(error_from_bridge_response(response));
    }
    let registration: BridgeRegistration = decode_bridge_body(&response)?;
    if registration.uaid.trim().is_empty()
        || registration.channel_id.trim().is_empty()
        || registration.endpoint.trim().is_empty()
        || !registration.endpoint.starts_with("https://")
        || registration.secret.trim().is_empty()
    {
        return Err(PushBridgeError::InvalidResponse(
            "Push bridge response was incomplete".to_owned(),
        ));
    }
    Ok(registration)
}

pub async fn bridge_update_token(
    endpoint_base: &str,
    app_id: &str,
    uaid: &str,
    secret: &str,
    fcm_token: &str,
) -> Result<(), PushBridgeError> {
    if fcm_token.trim().is_empty() {
        return Err(PushBridgeError::InvalidResponse(
            "Missing FCM token".to_owned(),
        ));
    }
    let url = registration_url(endpoint_base, app_id, Some(uaid))?;
    let body = BridgeUpdateTokenBody { token: fcm_token };
    let response =
        send_bridge_request(endpoint_base, Method::PUT, url, Some(secret), Some(&body)).await?;
    if response.status.is_success() {
        Ok(())
    } else {
        Err(error_from_bridge_response(response))
    }
}

pub async fn bridge_keepalive(
    endpoint_base: &str,
    app_id: &str,
    uaid: &str,
    secret: &str,
) -> Result<(), PushBridgeError> {
    let url = registration_url(endpoint_base, app_id, Some(uaid))?;
    let response =
        send_bridge_request::<()>(endpoint_base, Method::GET, url, Some(secret), None).await?;
    if response.status.is_success() {
        Ok(())
    } else {
        Err(error_from_bridge_response(response))
    }
}

pub async fn bridge_unregister(
    endpoint_base: &str,
    app_id: &str,
    uaid: &str,
    secret: &str,
) -> Result<(), PushBridgeError> {
    let url = registration_url(endpoint_base, app_id, Some(uaid))?;
    let response =
        send_bridge_request::<()>(endpoint_base, Method::DELETE, url, Some(secret), None).await?;
    if response.status.is_success() {
        Ok(())
    } else if response.status == StatusCode::GONE || response.status == StatusCode::NOT_FOUND {
        // Already unregistered on the bridge.
        Ok(())
    } else {
        Err(error_from_bridge_response(response))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    #[derive(Debug)]
    struct CapturedRequest {
        head: String,
        body: Vec<u8>,
    }

    impl CapturedRequest {
        fn header(&self, name: &str) -> Option<String> {
            self.head.lines().skip(1).find_map(|line| {
                let (key, value) = line.split_once(':')?;
                if key.trim().eq_ignore_ascii_case(name) {
                    Some(value.trim().to_owned())
                } else {
                    None
                }
            })
        }

        fn content_type(&self) -> Option<String> {
            self.header("content-type").map(|value| {
                value
                    .split(';')
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .to_ascii_lowercase()
            })
        }

        fn body_json(&self) -> Value {
            match self.content_type().as_deref() {
                Some("application/cbor") => ciborium::from_reader::<Value, _>(self.body.as_slice())
                    .expect("valid CBOR request body"),
                _ => serde_json::from_slice(&self.body).expect("valid JSON request body"),
            }
        }
    }

    fn json_http(status: &str, body: &str) -> Vec<u8> {
        format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .into_bytes()
    }

    fn cbor_http(status: &str, value: &Value) -> Vec<u8> {
        let mut body = Vec::new();
        ciborium::into_writer(value, &mut body).expect("encode CBOR response");
        let mut response = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/cbor\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        response.extend(body);
        response
    }

    fn empty_http(status: &str) -> Vec<u8> {
        format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").into_bytes()
    }

    async fn read_request(socket: &mut TcpStream) -> CapturedRequest {
        let mut request = Vec::new();
        let mut buffer = [0u8; 4096];
        loop {
            let read = socket.read(&mut buffer).await.unwrap_or(0);
            if read == 0 {
                break;
            }
            request.extend_from_slice(&buffer[..read]);
            let Some(head_end) = request.windows(4).position(|window| window == b"\r\n\r\n") else {
                continue;
            };
            let head = String::from_utf8_lossy(&request[..head_end]).to_string();
            let content_length = head
                .lines()
                .skip(1)
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    if name.trim().eq_ignore_ascii_case("content-length") {
                        value.trim().parse::<usize>().ok()
                    } else {
                        None
                    }
                })
                .unwrap_or(0);
            let body_start = head_end + 4;
            if request.len() >= body_start + content_length {
                return CapturedRequest {
                    head,
                    body: request[body_start..body_start + content_length].to_vec(),
                };
            }
        }
        panic!("connection ended before a full HTTP request was read");
    }

    async fn spawn_server<F>(
        response_count: usize,
        respond: F,
    ) -> (String, tokio::task::JoinHandle<Vec<CapturedRequest>>)
    where
        F: Fn(usize, &CapturedRequest) -> Vec<u8> + Send + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            let mut captured = Vec::with_capacity(response_count);
            for index in 0..response_count {
                let (mut socket, _) = listener.accept().await.unwrap();
                let request = read_request(&mut socket).await;
                let response = respond(index, &request);
                captured.push(request);
                let _ = socket.write_all(&response).await;
                let _ = socket.shutdown().await;
            }
            captured
        });
        (format!("http://{address}"), task)
    }

    #[test]
    fn classifies_bridge_errors() {
        let reregister = PushBridgeError::Http {
            status: 410,
            message: String::new(),
        };
        assert!(reregister.is_reregister());
        assert!(reregister.is_cleanup_done());
        assert!(!reregister.is_retryable());

        let server = PushBridgeError::Http {
            status: 503,
            message: String::new(),
        };
        assert!(!server.is_reregister());
        assert!(server.is_retryable());

        let network = PushBridgeError::Network("offline".to_owned());
        assert!(network.is_retryable());

        let bad_secret = PushBridgeError::Http {
            status: 401,
            message: String::new(),
        };
        assert!(bad_secret.is_reregister());
        assert!(bad_secret.is_cleanup_done());
    }

    #[tokio::test]
    async fn performs_bridge_registration_and_lifecycle_requests_over_cbor() {
        let registration_body = json!({
            "uaid": "uaid-1",
            "channelID": "chid-1",
            "endpoint": "https://push.example.com/wpush/v2/token",
            "secret": "bridge-secret",
        });
        let (base, server) = spawn_server(4, move |index, _request| match index {
            0 => cbor_http("200 OK", &registration_body),
            1 => empty_http("200 OK"),
            2 => cbor_http("410 Gone", &json!({ "message": "gone" })),
            _ => empty_http("404 Not Found"),
        })
        .await;

        let registration = bridge_register(&base, "untamo", "fcm-token", "vapid-key")
            .await
            .expect("registration");
        assert_eq!(registration.uaid, "uaid-1");
        assert_eq!(registration.channel_id, "chid-1");
        assert_eq!(registration.secret, "bridge-secret");

        bridge_update_token(&base, "untamo", "uaid-1", "bridge-secret", "new-token")
            .await
            .expect("update token");
        let gone = bridge_keepalive(&base, "untamo", "uaid-1", "bridge-secret")
            .await
            .expect_err("gone subscription");
        assert!(gone.is_reregister());
        match &gone {
            PushBridgeError::Http { status, message } => {
                assert_eq!(*status, 410);
                assert_eq!(message, "gone");
            }
            other => panic!("unexpected error: {other:?}"),
        }
        bridge_unregister(&base, "untamo", "uaid-1", "bridge-secret")
            .await
            .expect("missing subscription is already unregistered");

        let requests = server.await.unwrap();
        assert_eq!(requests.len(), 4);
        assert!(
            requests[0]
                .head
                .starts_with("POST /v1/fcm/untamo/registration ")
        );
        assert_eq!(
            requests[0].content_type().as_deref(),
            Some("application/cbor")
        );
        assert_eq!(
            requests[0].header("accept").as_deref(),
            Some("application/cbor")
        );
        assert_eq!(
            requests[0].body_json(),
            json!({ "token": "fcm-token", "key": "vapid-key" })
        );
        assert!(
            requests[1]
                .head
                .starts_with("PUT /v1/fcm/untamo/registration/uaid-1 ")
        );
        assert_eq!(
            requests[1].content_type().as_deref(),
            Some("application/cbor")
        );
        assert_eq!(
            requests[1].header("authorization").as_deref(),
            Some("Bearer bridge-secret")
        );
        assert_eq!(requests[1].body_json(), json!({ "token": "new-token" }));
        assert!(
            requests[2]
                .head
                .starts_with("GET /v1/fcm/untamo/registration/uaid-1 ")
        );
        assert_eq!(
            requests[2].header("accept").as_deref(),
            Some("application/cbor")
        );
        assert!(requests[2].body.is_empty());
        assert!(
            requests[3]
                .head
                .starts_with("DELETE /v1/fcm/untamo/registration/uaid-1 ")
        );
    }

    #[tokio::test]
    async fn falls_back_to_json_for_legacy_bridge_server() {
        let registration_body = json!({
            "uaid": "uaid-json",
            "channelID": "chid-json",
            "endpoint": "https://push.example.com/wpush/v2/token",
            "secret": "bridge-secret",
        });
        let (base, server) = spawn_server(3, move |index, request| match index {
            0 => json_http("400 Bad Request", r#"{"message":"Invalid JSON"}"#),
            1 => json_http("200 OK", &registration_body.to_string()),
            _ => {
                assert_eq!(request.content_type().as_deref(), Some("application/json"));
                json_http("410 Gone", r#"{"message":"legacy gone"}"#)
            }
        })
        .await;

        let registration = bridge_register(&base, "untamo", "fcm-token", "vapid-key")
            .await
            .expect("registration after fallback");
        assert_eq!(registration.uaid, "uaid-json");

        let update =
            bridge_update_token(&base, "untamo", "uaid-json", "bridge-secret", "new-token")
                .await
                .expect_err("legacy gone error");
        match update {
            PushBridgeError::Http { status, message } => {
                assert_eq!(status, 410);
                assert_eq!(message, "legacy gone");
            }
            other => panic!("unexpected error: {other:?}"),
        }

        let requests = server.await.unwrap();
        assert_eq!(requests.len(), 3);
        assert_eq!(
            requests[0].content_type().as_deref(),
            Some("application/cbor")
        );
        assert_eq!(
            requests[0].body_json(),
            json!({ "token": "fcm-token", "key": "vapid-key" })
        );
        assert_eq!(
            requests[1].content_type().as_deref(),
            Some("application/json")
        );
        assert_eq!(
            requests[1].header("accept").as_deref(),
            Some("application/json")
        );
        assert_eq!(
            requests[1].body_json(),
            json!({ "token": "fcm-token", "key": "vapid-key" })
        );
        // The cached fallback means the next body request goes straight to JSON.
        assert_eq!(
            requests[2].content_type().as_deref(),
            Some("application/json")
        );
        assert_eq!(
            requests[2].header("accept").as_deref(),
            Some("application/json")
        );
        assert_eq!(requests[2].body_json(), json!({ "token": "new-token" }));
    }

    #[test]
    fn validates_registration_urls() {
        assert_eq!(
            registration_url("https://push.example.com/", "untamo", None).unwrap(),
            "https://push.example.com/v1/fcm/untamo/registration"
        );
        assert_eq!(
            registration_url("https://push.example.com", "untamo", Some("uaid-1")).unwrap(),
            "https://push.example.com/v1/fcm/untamo/registration/uaid-1"
        );
        assert!(registration_url("http://push.example.com", "untamo", None).is_err());
        assert!(registration_url("https://push.example.com", "../bad", None).is_err());
        assert!(registration_url("https://push.example.com", "untamo", Some("")).is_err());
    }
}
