use axum::body::{Body, HttpBody as _, to_bytes};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::IntoResponse as _;
use laravel::http::{Middleware, Next, Request, Response};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// Media type used for CBOR HTTP request and response bodies.
pub const CBOR_MEDIA_TYPE: &str = "application/cbor";
/// Media type used for JSON HTTP request and response bodies.
pub const JSON_MEDIA_TYPE: &str = "application/json";
/// WebSocket subprotocol opting into CBOR binary frames.
pub const CBOR_WS_SUBPROTOCOL: &str = "untamo.cbor";

/// Upper bound for buffering an in-memory JSON response while transcoding it to CBOR.
/// JSON API responses in this app are small (well below this); larger/streamed responses
/// are left as JSON instead of being buffered.
pub const MAX_CBOR_RESPONSE_BYTES: usize = 32 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WireFormat {
    #[default]
    Json,
    Cbor,
}

impl WireFormat {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Cbor => "cbor",
        }
    }
}

/// Encode a value as CBOR bytes.
pub fn encode_cbor<T: Serialize>(value: &T) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    ciborium::into_writer(value, &mut out).map_err(|err| err.to_string())?;
    Ok(out)
}

/// Decode CBOR bytes into a value.
pub fn decode_cbor<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    ciborium::from_reader(bytes).map_err(|err| err.to_string())
}

/// Base media type without parameters, lowercased.
pub fn media_type(value: &str) -> String {
    value.split(';').next().unwrap_or_default().trim().to_ascii_lowercase()
}

/// Whether a header map's `Content-Type` is `application/cbor`.
pub fn has_cbor_content_type(headers: &HeaderMap) -> bool {
    headers
        .get_all(header::CONTENT_TYPE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .any(|value| media_type(value) == CBOR_MEDIA_TYPE)
}

/// Whether a response header map's `Content-Type` is JSON.
pub fn has_json_content_type(headers: &HeaderMap) -> bool {
    headers
        .get_all(header::CONTENT_TYPE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .any(|value| {
            let media = media_type(value);
            media == JSON_MEDIA_TYPE || media.ends_with("+json")
        })
}

/// Parse an `Accept` q-value. Returns `None` for malformed values (treated as ignored).
fn parse_q(raw: Option<&str>) -> Option<f32> {
    let Some(raw) = raw else {
        return Some(1.0);
    };
    let value = raw.trim().parse::<f32>().ok()?;
    if (0.0..=1.0).contains(&value) {
        Some(value)
    } else {
        None
    }
}

fn accept_preference(accept_values: &[&str]) -> Option<WireFormat> {
    let mut cbor_q: Option<f32> = None;
    let mut json_q: Option<f32> = None;
    let mut wildcard = false;

    for value in accept_values {
        for part in value.split(',') {
            let mut segments = part.split(';');
            let media = segments.next().unwrap_or_default().trim().to_ascii_lowercase();
            if media.is_empty() {
                continue;
            }
            let mut q = Some(1.0);
            for parameter in segments {
                let Some((name, value)) = parameter.split_once('=') else {
                    continue;
                };
                if name.trim().eq_ignore_ascii_case("q") {
                    q = parse_q(Some(value));
                    break;
                }
            }
            let Some(q) = q.filter(|q| *q > 0.0) else {
                continue;
            };
            match media.as_str() {
                "application/cbor" => {
                    cbor_q = Some(cbor_q.map_or(q, |current| current.max(q)));
                }
                "application/json" => {
                    json_q = Some(json_q.map_or(q, |current| current.max(q)));
                }
                "*/*" | "application/*" => wildcard = true,
                _ => {}
            }
        }
    }

    match (cbor_q, json_q) {
        (Some(cbor), Some(json)) => Some(if cbor >= json {
            WireFormat::Cbor
        } else {
            WireFormat::Json
        }),
        (Some(_), None) => Some(WireFormat::Cbor),
        (None, Some(_)) => Some(WireFormat::Json),
        (None, None) if wildcard => None,
        (None, None) => Some(WireFormat::Json),
    }
}

/// Whether the request prefers a CBOR response.
///
/// Explicit `application/cbor` in `Accept` wins when its q-value is at least that
/// of `application/json` (or when JSON is not listed). An absent/wildcard `Accept`
/// falls back to the request body encoding, so `Content-Type: application/cbor`
/// also yields CBOR responses. Everything else stays JSON.
pub fn request_wants_cbor(request: &Request) -> bool {
    let headers = request.headers();
    let accept_values: Vec<&str> = headers
        .get_all(header::ACCEPT)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .collect();

    if !accept_values.is_empty() {
        match accept_preference(&accept_values) {
            Some(format) => return format == WireFormat::Cbor,
            None => return has_cbor_content_type(headers),
        }
    }

    has_cbor_content_type(headers)
}

/// Append `Accept` and `Content-Type` to the response `Vary` header without duplicating tokens.
pub fn add_vary_accept_content_type(headers: &mut HeaderMap) {
    let mut tokens: Vec<String> = Vec::new();
    for value in headers.get_all(header::VARY).iter() {
        let Ok(value) = value.to_str() else {
            continue;
        };
        for token in value.split(',') {
            let token = token.trim();
            if !token.is_empty() && !tokens.iter().any(|existing| existing.eq_ignore_ascii_case(token)) {
                tokens.push(token.to_owned());
            }
        }
    }
    for required in ["Accept", "Content-Type"] {
        if !tokens.iter().any(|existing| existing.eq_ignore_ascii_case(required)) {
            tokens.push(required.to_owned());
        }
    }
    if let Ok(value) = HeaderValue::from_str(&tokens.join(", ")) {
        headers.insert(header::VARY, value);
    }
}

/// Construct a response carrying raw bytes, wrapped as a CBOR byte string when the
/// request negotiates CBOR.
pub fn negotiated_bytes_response(request: &Request, bytes: Vec<u8>, media_type: &str) -> Response {
    if request_wants_cbor(request) {
        if let Ok(encoded) = encode_cbor(&ciborium::Value::Bytes(bytes.clone())) {
            return Response::from_http(
                axum::http::Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, CBOR_MEDIA_TYPE)
                    .header(header::VARY, "Accept, Content-Type")
                    .body(Body::from(encoded))
                    .unwrap_or_else(|_| axum::http::Response::new(Body::empty())),
            );
        }
        tracing::warn!("failed to encode binary response as CBOR; returning raw bytes");
    }

    let mut response = Response::from_http(axum::http::Response::new(Body::from(bytes)));
    if let Ok(value) = HeaderValue::from_str(media_type) {
        response.headers_mut().insert(header::CONTENT_TYPE, value);
    }
    response
}

/// `/ping` response: empty `200` by default, CBOR `null` when CBOR is requested.
pub fn ping_response(request: &Request) -> Response {
    if request_wants_cbor(request) {
        if let Ok(encoded) = encode_cbor(&ciborium::Value::Null) {
            return Response::from_http(
                axum::http::Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, CBOR_MEDIA_TYPE)
                    .header(header::VARY, "Accept, Content-Type")
                    .body(Body::from(encoded))
                    .unwrap_or_else(|_| axum::http::Response::new(Body::empty())),
            );
        }
        tracing::warn!("failed to encode ping response as CBOR; returning empty response");
    }
    Response::from_http(StatusCode::OK.into_response())
}

fn restore_response(parts: axum::http::response::Parts, body: Body) -> Response {
    Response::from_http(axum::http::Response::from_parts(parts, body))
}

async fn transcode_json_response(response: Response) -> Response {
    if !has_json_content_type(response.headers())
        && (response.status().is_client_error() || response.status().is_server_error())
        && !has_cbor_content_type(response.headers())
    {
        // Framework error pages (for example 405 Method Not Allowed) are HTML
        // even when the client asked for CBOR. Give REST/API clients a CBOR
        // error body with the canonical reason while preserving status/headers.
        let status = response.status();
        let message = status.canonical_reason().unwrap_or("Request failed");
        let value = serde_json::json!({ "message": message });
        if let Ok(encoded) = encode_cbor(&value) {
            let (mut parts, _body) = response.into_http().into_parts();
            parts
                .headers
                .insert(header::CONTENT_TYPE, HeaderValue::from_static(CBOR_MEDIA_TYPE));
            parts.headers.remove(header::CONTENT_LENGTH);
            add_vary_accept_content_type(&mut parts.headers);
            return restore_response(parts, Body::from(encoded));
        }
        return response;
    }
    if !has_json_content_type(response.headers()) {
        return response;
    }

    let (mut parts, body) = response.into_http().into_parts();
    if parts.status == StatusCode::NO_CONTENT || parts.status == StatusCode::NOT_MODIFIED {
        return restore_response(parts, body);
    }
    let exact = body.size_hint().exact();
    if exact.is_some_and(|len| len > MAX_CBOR_RESPONSE_BYTES as u64) {
        tracing::warn!("JSON response too large to transcode to CBOR; keeping JSON");
        return restore_response(parts, body);
    }

    let bytes = match to_bytes(body, MAX_CBOR_RESPONSE_BYTES).await {
        Ok(bytes) => bytes,
        Err(error) => {
            tracing::warn!(%error, "failed to buffer JSON response for CBOR transcode");
            parts.status = StatusCode::INTERNAL_SERVER_ERROR;
            parts.headers.remove(header::CONTENT_LENGTH);
            return restore_response(parts, Body::from("{\"message\":\"Failed to encode response\"}"));
        }
    };
    if bytes.is_empty() {
        return restore_response(parts, Body::from(bytes));
    }

    let value: serde_json::Value = match serde_json::from_slice(&bytes) {
        Ok(value) => value,
        Err(error) => {
            tracing::warn!(%error, "response claimed JSON but could not be decoded; keeping JSON");
            return restore_response(parts, Body::from(bytes));
        }
    };
    let encoded = match encode_cbor(&value) {
        Ok(encoded) => encoded,
        Err(error) => {
            tracing::warn!(%error, "failed to encode JSON response as CBOR; keeping JSON");
            return restore_response(parts, Body::from(bytes));
        }
    };

    parts
        .headers
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(CBOR_MEDIA_TYPE));
    parts.headers.remove(header::CONTENT_LENGTH);
    add_vary_accept_content_type(&mut parts.headers);
    restore_response(parts, Body::from(encoded))
}

/// Global response negotiation: transcode JSON REST responses to CBOR when the request
/// asks for it. HTML, static assets, raw media, WebSocket upgrades, and already-CBOR
/// responses are left untouched.
pub struct Negotiate;

impl Middleware for Negotiate {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        let wants_cbor = request_wants_cbor(&request);
        let method = request.method().as_str().to_owned();
        let path = request.path().to_owned();
        let log_path = if path.starts_with("/action/") {
            "/action/{token}".to_owned()
        } else {
            path
        };
        let request_content_type = request.header(header::CONTENT_TYPE).unwrap_or("-").to_owned();
        let accept = request.header(header::ACCEPT).unwrap_or("-").to_owned();
        let response = next.run(request).await;
        let response = if wants_cbor {
            transcode_json_response(response).await
        } else {
            response
        };
        if cfg!(debug_assertions) {
            let response_content_type = response
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .unwrap_or("-");
            let response_format = if has_cbor_content_type(response.headers()) {
                "cbor"
            } else if has_json_content_type(response.headers()) {
                "json"
            } else {
                "raw"
            };
            let response_bytes = response
                .body()
                .size_hint()
                .exact()
                .or_else(|| {
                    response
                        .headers()
                        .get(header::CONTENT_LENGTH)
                        .and_then(|value| value.to_str().ok())
                        .and_then(|value| value.parse::<u64>().ok())
                })
                .map(|bytes| bytes.to_string())
                .unwrap_or_else(|| "-".to_owned());
            tracing::info!(
                target: "untamo_wire",
                "wire HTTP {} {} req_ct={} accept={} want={} -> status={} resp={} resp_ct={} bytes={}",
                method,
                log_path,
                request_content_type,
                accept,
                if wants_cbor { "cbor" } else { "json" },
                response.status().as_u16(),
                response_format,
                response_content_type,
                response_bytes,
            );
        }
        Ok(response)
    }
}
