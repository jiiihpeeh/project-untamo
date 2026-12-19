use std::fs;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use laravel::http::client::Client;
use ring::rand::SystemRandom;
use ring::rsa::KeyPair as RsaKeyPair;
use ring::signature::{self, RsaEncoding};
use serde_json::{Value, json};
use url::Url;

use crate::config::Autopush;

const FCM_SCOPE: &str = "https://www.googleapis.com/auth/firebase.messaging";
const TOKEN_REFRESH_MARGIN_SECONDS: u64 = 60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FcmError {
    Retry(String),
    Config(String),
    Prune(String),
}

impl FcmError {
    pub fn message(&self) -> &str {
        match self {
            Self::Retry(message) | Self::Config(message) | Self::Prune(message) => message,
        }
    }
}

#[derive(Clone)]
struct CachedToken {
    access_token: String,
    expires_at: u64,
}

pub struct FcmClient {
    project_id: String,
    client_email: String,
    token_uri: String,
    base_url: String,
    key_pair: RsaKeyPair,
    http: Client,
    cached_token: Mutex<Option<CachedToken>>,
    registration_ttl_ms: i64,
}

impl FcmClient {
    pub fn from_settings(settings: &Autopush, app_id: &str) -> Result<Self, String> {
        let base_url = normalize_service_url(&settings.fcm_base_url, "AUTOPUSH_FCM_BASE_URL")?;
        if settings.fcm_registration_ttl_days == 0 {
            return Err("AUTOPUSH_FCM_REGISTRATION_TTL_DAYS must be greater than zero".to_owned());
        }
        let document = load_json_document(&settings.fcm_credentials)?;
        let (project_id, service_account) = select_service_account(&document, app_id)?;
        let client_email = service_account
            .get("client_email")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| "FCM credentials are missing client_email".to_owned())?
            .to_owned();
        let private_key = service_account
            .get("private_key")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| "FCM credentials are missing private_key".to_owned())?;
        let token_uri = service_account
            .get("token_uri")
            .and_then(Value::as_str)
            .unwrap_or("https://oauth2.googleapis.com/token");
        let token_uri = normalize_service_url(token_uri, "FCM token_uri")?;
        let (der, is_pkcs8) = pem_to_der(private_key)?;
        let key_pair = if is_pkcs8 {
            RsaKeyPair::from_pkcs8(&der)
                .or_else(|_| RsaKeyPair::from_der(&der))
                .map_err(|error| format!("FCM credentials private_key is invalid: {error}"))?
        } else {
            RsaKeyPair::from_der(&der)
                .or_else(|_| RsaKeyPair::from_pkcs8(&der))
                .map_err(|error| format!("FCM credentials private_key is invalid: {error}"))?
        };

        Ok(Self {
            project_id,
            client_email,
            token_uri,
            base_url,
            key_pair,
            http: Client::for_provider(),
            cached_token: Mutex::new(None),
            registration_ttl_ms: (settings.fcm_registration_ttl_days as i64) * 24 * 60 * 60 * 1000,
        })
    }

    pub fn registration_ttl_ms(&self) -> i64 {
        self.registration_ttl_ms
    }

    pub fn project_id(&self) -> &str {
        &self.project_id
    }

    pub async fn send_wake(&self, fcm_token: &str, channel_id: &str, ttl_seconds: u64) -> Result<(), FcmError> {
        let access_token = self.access_token().await?;
        let url = format!("{}/v1/projects/{}/messages:send", self.base_url, self.project_id);
        let body = json!({
            "message": {
                "token": fcm_token,
                "android": {
                    "ttl": format!("{ttl_seconds}s"),
                    "data": {
                        "chid": channel_id,
                    }
                }
            }
        });
        let response = self
            .http
            .post(&url)
            .header("Authorization", format!("Bearer {access_token}"))
            .json(&body)
            .redact_url()
            .await
            .map_err(|error| FcmError::Retry(format!("FCM request failed: {error}")))?;
        let status = response.status().as_u16();
        if (200..300).contains(&status) {
            return Ok(());
        }
        if status == 404 {
            return Err(FcmError::Prune("FCM token is not registered".to_owned()));
        }
        if status == 401 {
            self.clear_cached_token();
            return Err(FcmError::Config(
                "FCM rejected the OAuth access token (HTTP 401)".to_owned(),
            ));
        }
        if status == 429 || status >= 500 {
            return Err(FcmError::Retry(format!("FCM send failed (HTTP {status})")));
        }
        Err(FcmError::Config(format!(
            "FCM rejected the push request (HTTP {status})"
        )))
    }

    async fn access_token(&self) -> Result<String, FcmError> {
        let now = unix_seconds();
        if let Some(cached) = self
            .cached_token
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
            && cached.expires_at > now.saturating_add(TOKEN_REFRESH_MARGIN_SECONDS)
        {
            return Ok(cached.access_token);
        }

        let assertion = self.sign_assertion(now)?;
        let response = self
            .http
            .post(&self.token_uri)
            .form([
                ("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"),
                ("assertion", assertion.as_str()),
            ])
            .redact_url()
            .await
            .map_err(|error| FcmError::Retry(format!("OAuth token request failed: {error}")))?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            if status == 429 || status >= 500 {
                return Err(FcmError::Retry(format!("OAuth token request failed (HTTP {status})")));
            }
            return Err(FcmError::Config(format!(
                "FCM OAuth credentials were rejected (HTTP {status})"
            )));
        }
        let value: Value = response
            .json()
            .map_err(|error| FcmError::Retry(format!("Invalid OAuth token response: {error}")))?;
        let access_token = value
            .get("access_token")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| FcmError::Config("OAuth token response has no access_token".to_owned()))?
            .to_owned();
        let expires_in = value.get("expires_in").and_then(Value::as_u64).unwrap_or(3600).max(60);
        *self
            .cached_token
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(CachedToken {
            access_token: access_token.clone(),
            expires_at: now.saturating_add(expires_in),
        });
        Ok(access_token)
    }

    fn clear_cached_token(&self) {
        *self
            .cached_token
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
    }

    fn sign_assertion(&self, now: u64) -> Result<String, FcmError> {
        let header = URL_SAFE_NO_PAD.encode(
            serde_json::to_vec(&json!({ "alg": "RS256", "typ": "JWT" }))
                .map_err(|error| FcmError::Config(error.to_string()))?,
        );
        let claims = URL_SAFE_NO_PAD.encode(
            serde_json::to_vec(&json!({
                "iss": self.client_email,
                "scope": FCM_SCOPE,
                "aud": self.token_uri,
                "iat": now,
                "exp": now.saturating_add(3600),
            }))
            .map_err(|error| FcmError::Config(error.to_string()))?,
        );
        let signing_input = format!("{header}.{claims}");
        let mut signature = vec![0u8; self.key_pair.public().modulus_len()];
        let rng = SystemRandom::new();
        self.key_pair
            .sign(
                &signature::RSA_PKCS1_SHA256 as &dyn RsaEncoding,
                &rng,
                signing_input.as_bytes(),
                &mut signature,
            )
            .map_err(|_| FcmError::Config("Failed to sign FCM OAuth assertion".to_owned()))?;
        Ok(format!("{signing_input}.{}", URL_SAFE_NO_PAD.encode(signature)))
    }
}

fn unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn normalize_service_url(value: &str, name: &str) -> Result<String, String> {
    let value = value.trim();
    let url = Url::parse(value).map_err(|error| format!("{name} is invalid: {error}"))?;
    let local_http = url.scheme() == "http" && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "::1"));
    if url.scheme() != "https" && !local_http {
        return Err(format!("{name} must use https"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(format!("{name} must not contain credentials"));
    }
    let path = url.path().trim_end_matches('/');
    Ok(format!("{}{}", url.origin().ascii_serialization(), path))
}

fn load_json_document(value: &str) -> Result<Value, String> {
    let value = value.trim();
    if value.is_empty() {
        return Err("FCM credentials are empty".to_owned());
    }
    let contents = if value.starts_with('{') {
        value.to_owned()
    } else {
        fs::read_to_string(value).map_err(|error| format!("Failed to read FCM credentials file: {error}"))?
    };
    serde_json::from_str(&contents).map_err(|error| format!("FCM credentials JSON is invalid: {error}"))
}

fn select_service_account(document: &Value, app_id: &str) -> Result<(String, Value), String> {
    if document.get("type").and_then(Value::as_str) == Some("service_account") {
        let project_id = document
            .get("project_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| "FCM credentials are missing project_id".to_owned())?;
        return Ok((project_id.to_owned(), document.clone()));
    }

    let entry = document
        .get(app_id)
        .or_else(|| document.get("default"))
        .or_else(|| {
            document
                .as_object()
                .filter(|map| map.len() == 1)
                .and_then(|map| map.values().next())
        })
        .ok_or_else(|| format!("FCM credentials have no entry for app_id `{app_id}`"))?;
    if entry.get("credential").is_none()
        && entry.get("private_key").is_some()
        && entry.get("type").and_then(Value::as_str) == Some("service_account")
    {
        let project_id = entry
            .get("project_id")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| "FCM credentials are missing project_id".to_owned())?;
        return Ok((project_id.to_owned(), entry.clone()));
    }

    let project_override = entry
        .get("project_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let credential = entry
        .get("credential")
        .and_then(Value::as_str)
        .ok_or_else(|| "FCM credentials entry is missing credential".to_owned())?;
    let service_account = load_json_document(credential)?;
    if service_account.get("type").and_then(Value::as_str) != Some("service_account") {
        return Err("FCM credential is not a service account JSON document".to_owned());
    }
    let project_id = project_override
        .or_else(|| service_account.get("project_id").and_then(Value::as_str))
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "FCM credentials are missing project_id".to_owned())?
        .to_owned();
    Ok((project_id, service_account))
}

fn pem_to_der(pem: &str) -> Result<(Vec<u8>, bool), String> {
    let trimmed = pem.trim();
    let is_pkcs8 = trimmed.contains("BEGIN PRIVATE KEY");
    let is_pkcs1 = trimmed.contains("BEGIN RSA PRIVATE KEY");
    if !is_pkcs8 && !is_pkcs1 {
        return Err("FCM private_key is not a PEM private key".to_owned());
    }
    let body: String = trimmed
        .lines()
        .filter(|line| !line.trim_start().starts_with("-----"))
        .map(str::trim)
        .collect();
    let der = STANDARD
        .decode(body)
        .map_err(|error| format!("FCM private_key PEM is invalid: {error}"))?;
    Ok((der, is_pkcs8))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{TEST_FCM_PRIVATE_KEY_PEM, test_fcm_service_account_json};

    #[test]
    fn normalizes_service_urls() {
        assert_eq!(
            normalize_service_url("https://fcm.googleapis.com/", "base").unwrap(),
            "https://fcm.googleapis.com"
        );
        assert_eq!(
            normalize_service_url("http://127.0.0.1:9000/prefix/", "base").unwrap(),
            "http://127.0.0.1:9000/prefix"
        );
        assert!(normalize_service_url("http://example.com", "base").is_err());
    }

    #[test]
    fn selects_service_account_from_raw_map_and_path() {
        let raw = test_fcm_service_account_json();
        let doc: Value = serde_json::from_str(&raw).unwrap();
        let (project, account) = select_service_account(&doc, "untamo").unwrap();
        assert_eq!(project, "untamo-test");
        assert_eq!(account["client_email"], "push@untamo-test.iam.gserviceaccount.com");

        let map = json!({
            "untamo": {
                "project_id": "untamo-test",
                "credential": raw,
            }
        });
        let (project, account) = select_service_account(&map, "untamo").unwrap();
        assert_eq!(project, "untamo-test");
        assert_eq!(account["type"], "service_account");

        let path = std::env::temp_dir().join(format!("untamo-fcm-test-{}.json", std::process::id()));
        fs::write(&path, raw).unwrap();
        let map = json!({
            "untamo": {
                "project_id": "untamo-test",
                "credential": path.to_string_lossy(),
            }
        });
        let (_, account) = select_service_account(&map, "untamo").unwrap();
        assert_eq!(account["type"], "service_account");
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn parses_test_service_account() {
        let key = pem_to_der(TEST_FCM_PRIVATE_KEY_PEM).unwrap();
        assert!(key.1);
        assert!(RsaKeyPair::from_pkcs8(&key.0).is_ok());
    }
}
