use std::fmt;
use std::time::Duration;

use reqwest::header::{AUTHORIZATION, CONTENT_TYPE};
use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};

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

async fn error_from_response(response: reqwest::Response) -> PushBridgeError {
    let status = response.status();
    let message = response
        .text()
        .await
        .unwrap_or_default()
        .chars()
        .take(240)
        .collect::<String>();
    PushBridgeError::Http {
        status: status.as_u16(),
        message: if message.is_empty() {
            status
                .canonical_reason()
                .unwrap_or("Request failed")
                .to_owned()
        } else {
            message
        },
    }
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
    let response = http_client()
        .post(url)
        .header(CONTENT_TYPE, "application/json")
        .json(&serde_json::json!({
            "token": fcm_token,
            "key": vapid_public_key,
        }))
        .send()
        .await
        .map_err(|error| PushBridgeError::Network(error.to_string()))?;
    if !response.status().is_success() {
        return Err(error_from_response(response).await);
    }
    let registration: BridgeRegistration = response
        .json()
        .await
        .map_err(|error| PushBridgeError::InvalidResponse(error.to_string()))?;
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
    let response = http_client()
        .put(url)
        .header(AUTHORIZATION, format!("Bearer {secret}"))
        .header(CONTENT_TYPE, "application/json")
        .json(&serde_json::json!({ "token": fcm_token }))
        .send()
        .await
        .map_err(|error| PushBridgeError::Network(error.to_string()))?;
    if response.status().is_success() {
        Ok(())
    } else {
        Err(error_from_response(response).await)
    }
}

pub async fn bridge_keepalive(
    endpoint_base: &str,
    app_id: &str,
    uaid: &str,
    secret: &str,
) -> Result<(), PushBridgeError> {
    let url = registration_url(endpoint_base, app_id, Some(uaid))?;
    let response = http_client()
        .get(url)
        .header(AUTHORIZATION, format!("Bearer {secret}"))
        .send()
        .await
        .map_err(|error| PushBridgeError::Network(error.to_string()))?;
    if response.status().is_success() {
        Ok(())
    } else {
        Err(error_from_response(response).await)
    }
}

pub async fn bridge_unregister(
    endpoint_base: &str,
    app_id: &str,
    uaid: &str,
    secret: &str,
) -> Result<(), PushBridgeError> {
    let url = registration_url(endpoint_base, app_id, Some(uaid))?;
    let response = http_client()
        .delete(url)
        .header(AUTHORIZATION, format!("Bearer {secret}"))
        .send()
        .await
        .map_err(|error| PushBridgeError::Network(error.to_string()))?;
    if response.status().is_success() {
        Ok(())
    } else if response.status() == StatusCode::GONE || response.status() == StatusCode::NOT_FOUND {
        // Already unregistered on the bridge.
        Ok(())
    } else {
        Err(error_from_response(response).await)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    async fn performs_bridge_registration_and_lifecycle_requests() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        fn http_response(status: &str, body: &str) -> String {
            format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
        }

        let registration_body = r#"{"uaid":"uaid-1","channelID":"chid-1","endpoint":"https://push.example.com/wpush/v2/token","secret":"bridge-secret"}"#;
        let responses = vec![
            http_response("200 OK", registration_body),
            "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned(),
            http_response("410 Gone", ""),
            http_response("404 Not Found", ""),
        ];
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let mut captured = Vec::new();
            for response in responses {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                let mut buffer = [0u8; 2048];
                loop {
                    let read = socket.read(&mut buffer).await.unwrap_or(0);
                    if read == 0 {
                        break;
                    }
                    request.extend_from_slice(&buffer[..read]);
                    let Some(head_end) =
                        request.windows(4).position(|window| window == b"\r\n\r\n")
                    else {
                        continue;
                    };
                    let headers = String::from_utf8_lossy(&request[..head_end + 4]);
                    let content_length = headers
                        .lines()
                        .find_map(|line| {
                            let lower = line.to_ascii_lowercase();
                            lower
                                .strip_prefix("content-length:")
                                .and_then(|value| value.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    if request.len() >= head_end + 4 + content_length {
                        break;
                    }
                }
                captured.push(String::from_utf8_lossy(&request).to_string());
                socket.write_all(response.as_bytes()).await.unwrap();
                let _ = socket.shutdown().await;
            }
            captured
        });

        let base = format!("http://{address}");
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
        bridge_unregister(&base, "untamo", "uaid-1", "bridge-secret")
            .await
            .expect("missing subscription is already unregistered");

        let requests = server.await.unwrap();
        assert_eq!(requests.len(), 4);
        assert!(requests[0].starts_with("POST /v1/fcm/untamo/registration "));
        assert!(requests[0].contains("\"token\":\"fcm-token\""));
        assert!(requests[0].contains("\"key\":\"vapid-key\""));
        assert!(requests[1].starts_with("PUT /v1/fcm/untamo/registration/uaid-1 "));
        assert!(
            requests[1]
                .to_ascii_lowercase()
                .contains("authorization: bearer bridge-secret")
        );
        assert!(requests[1].contains("\"token\":\"new-token\""));
        assert!(requests[2].starts_with("GET /v1/fcm/untamo/registration/uaid-1 "));
        assert!(requests[3].starts_with("DELETE /v1/fcm/untamo/registration/uaid-1 "));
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
