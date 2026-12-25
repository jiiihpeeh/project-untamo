use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

use reqwest::header::{CONTENT_TYPE, HeaderMap};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// Media type used for CBOR HTTP request and response bodies.
pub const CBOR_MEDIA_TYPE: &str = "application/cbor";
/// Media type used for JSON HTTP request and response bodies.
pub const JSON_MEDIA_TYPE: &str = "application/json";
/// WebSocket subprotocol opting into CBOR binary frames.
pub const CBOR_WS_SUBPROTOCOL: &str = "untamo.cbor";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WireFormat {
    Json,
    Cbor,
}

/// How the native client selects its wire encoding for a server.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WireMode {
    /// Prefer CBOR, falling back to JSON when talking to a legacy/JSON-only server.
    #[default]
    Auto,
    /// Always use JSON (diagnostics / compatibility tests).
    Json,
    /// Always use CBOR (tests / diagnostics; no automatic fallback).
    Cbor,
}

impl WireMode {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "json" => Some(Self::Json),
            "cbor" => Some(Self::Cbor),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Json => "json",
            Self::Cbor => "cbor",
        }
    }

    pub fn resolve(self, base_url: &str) -> WireFormat {
        match self {
            Self::Json => WireFormat::Json,
            Self::Cbor => WireFormat::Cbor,
            Self::Auto => {
                if is_json_fallback(base_url) {
                    WireFormat::Json
                } else {
                    WireFormat::Cbor
                }
            }
        }
    }
}

fn fallback_bases() -> &'static Mutex<HashSet<String>> {
    static BASES: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    BASES.get_or_init(|| Mutex::new(HashSet::new()))
}

fn normalize_base(base_url: &str) -> String {
    base_url.trim().trim_end_matches('/').to_owned()
}

/// Remember that a server rejected a CBOR body request with a JSON error and
/// should be spoken to as JSON for the rest of this process.
pub fn mark_json_fallback(base_url: &str) {
    fallback_bases()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(normalize_base(base_url));
}

pub fn is_json_fallback(base_url: &str) -> bool {
    fallback_bases()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .contains(&normalize_base(base_url))
}

#[cfg(test)]
pub fn clear_json_fallback_cache() {
    fallback_bases()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clear();
}

pub const fn format_name(format: WireFormat) -> &'static str {
    match format {
        WireFormat::Json => "json",
        WireFormat::Cbor => "cbor",
    }
}

pub fn response_format_name(headers: &HeaderMap) -> &'static str {
    if response_is_cbor(headers) {
        "cbor"
    } else if response_is_json(headers) {
        "json"
    } else {
        "raw"
    }
}

pub fn encode_cbor<T: Serialize>(value: &T) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    ciborium::into_writer(value, &mut out).map_err(|err| err.to_string())?;
    Ok(out)
}

pub fn decode_cbor<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    ciborium::from_reader(bytes).map_err(|err| err.to_string())
}

pub fn encode_body<T: Serialize>(body: &T, format: WireFormat) -> Result<Vec<u8>, String> {
    match format {
        WireFormat::Cbor => encode_cbor(body),
        WireFormat::Json => serde_json::to_vec(body).map_err(|err| err.to_string()),
    }
}

/// Compress an already-encoded request body with Brotli (`Content-Encoding: br`).
pub fn compress_brotli(input: &[u8]) -> Result<Vec<u8>, String> {
    use std::io::Write as _;
    let mut writer = brotli::CompressorWriter::new(Vec::new(), 4096, 4, 22);
    writer.write_all(input).map_err(|err| err.to_string())?;
    Ok(writer.into_inner())
}

/// Decompress a Brotli-compressed body (used by transport tests and callers
/// that inspect compressed request/response payloads).
pub fn decompress_brotli(input: &[u8]) -> Result<Vec<u8>, String> {
    use std::io::Read as _;
    let mut reader = brotli::Decompressor::new(input, 4096);
    let mut out = Vec::new();
    reader
        .read_to_end(&mut out)
        .map_err(|err| err.to_string())?;
    Ok(out)
}

pub fn response_is_cbor(headers: &HeaderMap) -> bool {
    media_type(headers).is_some_and(|value| value == CBOR_MEDIA_TYPE)
}

pub fn response_is_json(headers: &HeaderMap) -> bool {
    media_type(headers).is_some_and(|value| value == JSON_MEDIA_TYPE || value.ends_with("+json"))
}

fn media_type(headers: &HeaderMap) -> Option<String> {
    headers
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(|value| {
            value
                .split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase()
        })
}

pub fn decode_body<T: DeserializeOwned>(headers: &HeaderMap, bytes: &[u8]) -> Result<T, String> {
    if response_is_cbor(headers) {
        decode_cbor(bytes)
    } else {
        serde_json::from_slice(bytes).map_err(|err| err.to_string())
    }
}

#[derive(serde::Deserialize)]
struct ErrorMessageBody {
    #[serde(default)]
    message: Option<String>,
}

pub fn decode_error_message(headers: &HeaderMap, bytes: &[u8]) -> Option<String> {
    let body: ErrorMessageBody = if response_is_cbor(headers) {
        ciborium::from_reader(bytes).ok()?
    } else {
        // Preserve the old behavior for legacy/JSON servers that omit an exact
        // message/json content type: try to parse the body as JSON.
        serde_json::from_slice(bytes).ok()?
    };
    body.message.filter(|message| !message.is_empty())
}

pub fn decode_cbor_byte_string(bytes: &[u8]) -> Result<Vec<u8>, String> {
    match decode_cbor::<ciborium::Value>(bytes)? {
        ciborium::Value::Bytes(bytes) => Ok(bytes),
        other => Err(format!("expected CBOR byte string, got {other:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::*;
    use serde_json::json;

    #[test]
    fn cbor_and_json_roundtrip_shared_models() {
        let update = UpdateResponse {
            user: UserInfo {
                user: "user-1".to_owned(),
                email: "user@example.com".to_owned(),
                screen_name: "User".to_owned(),
                first_name: "First".to_owned(),
                last_name: "Last".to_owned(),
                admin: true,
                owner: false,
                active: true,
            },
            alarms: vec![Alarm {
                id: "alarm-1".to_owned(),
                occurrence: AlarmCases::Weekly,
                time: [8, 30],
                weekdays: 0b0011111,
                date: [2026, 12, 20],
                label: "Wake".to_owned(),
                devices: vec!["dev-1".to_owned()],
                snooze: vec![0, 1_700_000_000_000],
                tune: "rooster".to_owned(),
                active: false,
                modified: 123,
                fingerprint: "fp".to_owned(),
                close_task: true,
                offline: true,
            }],
            devices: vec![Device {
                id: "dev-1".to_owned(),
                device_name: "Phone".to_owned(),
                device_type: DeviceType::Phone,
            }],
            timers: vec![
                Timer::new_stopwatch("Saved", vec![1000, 2500], 123),
                Timer::new_countdown("Tea", 180_000, true, 456),
            ],
        };
        let expected = serde_json::to_value(&update).unwrap();
        let cbor = encode_cbor(&update).unwrap();
        let decoded: UpdateResponse = decode_cbor(&cbor).unwrap();
        assert_eq!(serde_json::to_value(&decoded).unwrap(), expected);

        let mut colors = UserColors::new();
        colors.insert("Custom".to_owned(), default_card_light());
        let colors_expected = serde_json::to_value(&colors).unwrap();
        let decoded_colors: UserColors = decode_cbor(&encode_cbor(&colors).unwrap()).unwrap();
        assert_eq!(
            serde_json::to_value(&decoded_colors).unwrap(),
            colors_expected
        );

        let owner = OwnerConfig {
            owner_id: "user-1".to_owned(),
            email: "mail@example.com".to_owned(),
            email_identity: "mail".to_owned(),
            password: "secret".to_owned(),
            email_port: 587,
            email_server: "smtp.example.com".to_owned(),
            email_plain_auth: true,
            activate_auto: false,
            activate_email: true,
            session_length: 60_000,
            database_path: "sqlite://db".to_owned(),
            database_type: "turso-local".to_owned(),
            database_auth_configured: false,
        };
        let owner_expected = serde_json::to_value(&owner).unwrap();
        let decoded_owner: OwnerConfig = decode_cbor(&encode_cbor(&owner).unwrap()).unwrap();
        assert_eq!(
            serde_json::to_value(&decoded_owner).unwrap(),
            owner_expected
        );

        let quotas = QuotaSettings {
            max_alarms_per_user: 42,
            max_devices_per_user: 7,
            max_timers_per_user: 9,
        };
        let quotas_expected = serde_json::to_value(&quotas).unwrap();
        let decoded_quotas: QuotaSettings = decode_cbor(&encode_cbor(&quotas).unwrap()).unwrap();
        assert_eq!(
            serde_json::to_value(&decoded_quotas).unwrap(),
            quotas_expected
        );

        let check = RegisterCheckResponse {
            form_pass: true,
            password: "secret".to_owned(),
            guesses: 1_000_000_000.0,
            score: 4,
            server_minimum: 1_000_000_000.0,
            feed_back: vec!["Strong".to_owned()],
        };
        let check_expected = serde_json::to_value(&check).unwrap();
        let decoded_check: RegisterCheckResponse =
            decode_cbor(&encode_cbor(&check).unwrap()).unwrap();
        assert_eq!(
            serde_json::to_value(&decoded_check).unwrap(),
            check_expected
        );

        let envelope = ActionEnvelope {
            kind: "alarmAdd".to_owned(),
            data: json!({ "id": "alarm-1", "time": [8, 30], "active": true }),
        };
        let envelope_expected = serde_json::to_value(&envelope).unwrap();
        let decoded_envelope: ActionEnvelope =
            decode_cbor(&encode_cbor(&envelope).unwrap()).unwrap();
        assert_eq!(
            serde_json::to_value(&decoded_envelope).unwrap(),
            envelope_expected
        );
    }

    #[test]
    fn wire_mode_parsing_and_fallback_cache() {
        assert_eq!(WireMode::parse("auto"), Some(WireMode::Auto));
        assert_eq!(WireMode::parse("JSON"), Some(WireMode::Json));
        assert_eq!(WireMode::parse("cbor"), Some(WireMode::Cbor));
        assert_eq!(WireMode::parse("unknown"), None);

        let base = "https://wire-mode-test.example";
        clear_json_fallback_cache();
        assert_eq!(WireMode::Auto.resolve(base), WireFormat::Cbor);
        mark_json_fallback(&format!("{base}/"));
        assert_eq!(WireMode::Auto.resolve(base), WireFormat::Json);
        assert_eq!(WireMode::Cbor.resolve(base), WireFormat::Cbor);
        assert_eq!(WireMode::Json.resolve(base), WireFormat::Json);
        clear_json_fallback_cache();
    }

    #[test]
    fn decodes_error_messages_and_byte_strings() {
        let mut headers = HeaderMap::new();
        headers.insert(
            CONTENT_TYPE,
            reqwest::header::HeaderValue::from_static(CBOR_MEDIA_TYPE),
        );
        let mut body = Vec::new();
        ciborium::into_writer(&json!({ "message": "CBOR error" }), &mut body).unwrap();
        assert_eq!(
            decode_error_message(&headers, &body).as_deref(),
            Some("CBOR error")
        );

        let mut byte_body = Vec::new();
        ciborium::into_writer(&ciborium::Value::Bytes(vec![1, 2, 3]), &mut byte_body).unwrap();
        assert_eq!(decode_cbor_byte_string(&byte_body).unwrap(), vec![1, 2, 3]);
        let mut wrong = Vec::new();
        ciborium::into_writer(&json!({ "not": "bytes" }), &mut wrong).unwrap();
        assert!(decode_cbor_byte_string(&wrong).is_err());
    }
    #[test]
    fn cbor_ws_broadcast_envelopes_support_all_action_kinds() {
        let alarm = Alarm {
            id: "alarm-1".to_owned(),
            occurrence: AlarmCases::Once,
            time: [6, 45],
            weekdays: 0,
            date: [2026, 12, 20],
            label: "Once".to_owned(),
            devices: vec!["dev-1".to_owned()],
            snooze: vec![0],
            tune: "analog-watch".to_owned(),
            active: true,
            modified: 5,
            fingerprint: "fp".to_owned(),
            close_task: false,
            offline: false,
        };
        let device = Device {
            id: "dev-1".to_owned(),
            device_name: "Phone".to_owned(),
            device_type: DeviceType::Phone,
        };
        let user = UserInfo {
            user: "user-1".to_owned(),
            email: "user@example.com".to_owned(),
            screen_name: "User".to_owned(),
            first_name: "First".to_owned(),
            last_name: "Last".to_owned(),
            admin: false,
            owner: true,
            active: true,
        };
        let mut colors = UserColors::new();
        colors.insert("Custom".to_owned(), default_card_light());

        let alarm_value = serde_json::to_value(&alarm).unwrap();
        let device_value = serde_json::to_value(&device).unwrap();
        let user_value = serde_json::to_value(&user).unwrap();
        let colors_value = serde_json::to_value(&colors).unwrap();

        let cases = vec![
            ("alarmAdd", alarm_value.clone()),
            ("alarmEdit", alarm_value.clone()),
            ("alarmDelete", json!("alarm-1")),
            ("deviceAdd", device_value.clone()),
            ("deviceEdit", device_value.clone()),
            ("deviceDelete", json!("dev-1")),
            (
                "timerAdd",
                json!({ "id": "timer-1", "title": "Timer", "laps": [1000, 2000] }),
            ),
            (
                "timerAdd",
                json!({
                    "id": "timer-2",
                    "title": "Tea",
                    "kind": "countdown",
                    "durationMs": 180000,
                    "remainingMs": 120000,
                    "running": true,
                    "endsAt": 1700000120000i64,
                    "updated": 1700000000000i64
                }),
            ),
            (
                "timerUpdate",
                json!({ "id": "timer-1", "title": "Timer", "laps": [1000, 2000] }),
            ),
            ("timerDelete", json!("timer-1")),
            ("userEdit", user_value.clone()),
            ("webColors", colors_value.clone()),
        ];

        for (kind, data) in cases {
            let envelope_value = json!({ "type": kind, "data": data });
            let cbor = encode_cbor(&envelope_value).unwrap();
            let envelope: ActionEnvelope = decode_cbor(&cbor).unwrap();
            assert_eq!(envelope.kind, kind);
            assert_eq!(envelope.data, envelope_value["data"]);

            match kind {
                "alarmAdd" | "alarmEdit" => {
                    let decoded: Alarm = serde_json::from_value(envelope.data.clone()).unwrap();
                    assert_eq!(decoded, alarm);
                }
                "alarmDelete" => {
                    let id: String = serde_json::from_value(envelope.data).unwrap();
                    assert_eq!(id, "alarm-1");
                }
                "deviceAdd" | "deviceEdit" => {
                    let decoded: Device = serde_json::from_value(envelope.data.clone()).unwrap();
                    assert_eq!(decoded, device);
                }
                "deviceDelete" => {
                    let id: String = serde_json::from_value(envelope.data).unwrap();
                    assert_eq!(id, "dev-1");
                }
                "timerDelete" => {
                    let id: String = serde_json::from_value(envelope.data).unwrap();
                    assert_eq!(id, "timer-1");
                }
                "userEdit" => {
                    let decoded: UserInfo = serde_json::from_value(envelope.data.clone()).unwrap();
                    assert_eq!(decoded, user);
                }
                "webColors" => {
                    let decoded: UserColors =
                        serde_json::from_value(envelope.data.clone()).unwrap();
                    assert_eq!(serde_json::to_value(&decoded).unwrap(), colors_value);
                }
                _ => {}
            }
        }
    }
}
