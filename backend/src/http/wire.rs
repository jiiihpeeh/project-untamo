use axum::body::{Body, Bytes, HttpBody as _, to_bytes};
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
/// Upper bound for buffering a response body to compress it with Brotli.
const MAX_COMPRESS_RESPONSE_BYTES: usize = 32 * 1024 * 1024;
/// Fast Brotli quality suitable for on-the-fly HTTP compression.
const BROTLI_QUALITY: u32 = 4;
/// Brotli sliding window (2^22 = 4 MiB) for on-the-fly compression.
const BROTLI_LGWIN: u32 = 22;
/// Upper bound for buffering a compressed request body before decompression.
const MAX_COMPRESSED_REQUEST_BYTES: usize = 32 * 1024 * 1024;
/// Upper bound for a decompressed request body (guards against decompression bombs).
const MAX_DECOMPRESSED_REQUEST_BYTES: usize = 32 * 1024 * 1024;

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

fn request_encoding_qualities(request: &Request) -> (Option<f32>, Option<f32>) {
    let Some(header_value) = request.header(header::ACCEPT_ENCODING) else {
        return (None, None);
    };
    let mut br_quality: Option<f32> = None;
    let mut zstd_quality: Option<f32> = None;
    let mut wildcard_quality: Option<f32> = None;
    for part in header_value.split(',') {
        let mut segments = part.split(';');
        let coding = segments.next().unwrap_or_default().trim();
        let mut quality = 1.0f32;
        for parameter in segments {
            if let Some((name, value)) = parameter.trim().split_once('=')
                && name.trim().eq_ignore_ascii_case("q")
            {
                quality = value.trim().parse::<f32>().unwrap_or(0.0);
            }
        }
        if coding.eq_ignore_ascii_case("br") {
            br_quality = Some(br_quality.map_or(quality, |current| current.max(quality)));
        } else if coding.eq_ignore_ascii_case("zstd") {
            zstd_quality = Some(zstd_quality.map_or(quality, |current| current.max(quality)));
        } else if coding == "*" {
            wildcard_quality = Some(wildcard_quality.map_or(quality, |current| current.max(quality)));
        }
    }
    let br = br_quality.or(wildcard_quality);
    let zstd = zstd_quality.or(wildcard_quality);
    (
        br.filter(|quality| *quality > 0.0),
        zstd.filter(|quality| *quality > 0.0),
    )
}

fn header_has_non_identity_encoding(headers: &HeaderMap) -> bool {
    headers
        .get_all(header::CONTENT_ENCODING)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(|token| token.trim())
        .any(|token| !token.is_empty() && !token.eq_ignore_ascii_case("identity"))
}

fn is_compressible_response(response: &Response) -> bool {
    let status = response.status();
    if status.is_informational()
        || status == StatusCode::NO_CONTENT
        || status == StatusCode::NOT_MODIFIED
        || status == StatusCode::PARTIAL_CONTENT
    {
        return false;
    }
    if response.headers().contains_key(header::CONTENT_RANGE) {
        return false;
    }
    if let Some(cache_control) = response
        .headers()
        .get(header::CACHE_CONTROL)
        .and_then(|value| value.to_str().ok())
        && cache_control
            .split(',')
            .any(|token| token.trim().eq_ignore_ascii_case("no-transform"))
    {
        return false;
    }
    let Some(content_type) = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
    else {
        return false;
    };
    let media = media_type(content_type);
    if media == "text/event-stream" {
        return false;
    }
    media.starts_with("text/")
        || media == JSON_MEDIA_TYPE
        || media.ends_with("+json")
        || media == CBOR_MEDIA_TYPE
        || media == "application/javascript"
        || media == "application/x-javascript"
        || media == "application/xml"
        || media.ends_with("+xml")
        || media == "image/svg+xml"
        || media == "application/wasm"
}

fn add_vary_accept_encoding(headers: &mut HeaderMap) {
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
    if !tokens
        .iter()
        .any(|existing| existing.eq_ignore_ascii_case("Accept-Encoding"))
    {
        tokens.push("Accept-Encoding".to_owned());
    }
    if let Ok(value) = HeaderValue::from_str(&tokens.join(", ")) {
        headers.insert(header::VARY, value);
    }
}

fn brotli_compress(input: &[u8]) -> std::io::Result<Vec<u8>> {
    use std::io::Write as _;
    let mut writer = brotli::CompressorWriter::new(Vec::new(), 4096, BROTLI_QUALITY, BROTLI_LGWIN);
    writer.write_all(input)?;
    Ok(writer.into_inner())
}

fn request_content_encoding(headers: &HeaderMap) -> Option<String> {
    let mut encodings: Vec<String> = Vec::new();
    for value in headers.get_all(header::CONTENT_ENCODING).iter() {
        let Ok(value) = value.to_str() else {
            continue;
        };
        for token in value.split(',') {
            let token = token.trim().to_ascii_lowercase();
            if !token.is_empty() && token != "identity" && !encodings.contains(&token) {
                encodings.push(token);
            }
        }
    }
    if encodings.is_empty() {
        None
    } else {
        Some(encodings.join(","))
    }
}

enum BodyDecodeError {
    Invalid,
    TooLarge,
}

fn read_limited<R: std::io::Read>(reader: R, limit: usize) -> Result<Vec<u8>, BodyDecodeError> {
    use std::io::Read as _;
    let mut limited = reader.take(limit as u64 + 1);
    let mut out = Vec::new();
    limited.read_to_end(&mut out).map_err(|_| BodyDecodeError::Invalid)?;
    if out.len() > limit {
        return Err(BodyDecodeError::TooLarge);
    }
    Ok(out)
}

fn brotli_decompress(input: &[u8], limit: usize) -> Result<Vec<u8>, BodyDecodeError> {
    read_limited(brotli::Decompressor::new(input, 4096), limit)
}

fn gzip_decompress(input: &[u8], limit: usize) -> Result<Vec<u8>, BodyDecodeError> {
    read_limited(flate2::read::GzDecoder::new(input), limit)
}

fn wire_error_response(status: StatusCode, message: &str, wants_cbor: bool) -> Response {
    let value = serde_json::json!({ "message": message });
    let (content_type, bytes) = if wants_cbor {
        match encode_cbor(&value) {
            Ok(bytes) => (CBOR_MEDIA_TYPE, bytes),
            Err(_) => (JSON_MEDIA_TYPE, serde_json::to_vec(&value).unwrap_or_default()),
        }
    } else {
        (JSON_MEDIA_TYPE, serde_json::to_vec(&value).unwrap_or_default())
    };
    let mut headers = HeaderMap::new();
    if let Ok(value) = HeaderValue::from_str(content_type) {
        headers.insert(header::CONTENT_TYPE, value);
    }
    if let Ok(value) = HeaderValue::from_str(&bytes.len().to_string()) {
        headers.insert(header::CONTENT_LENGTH, value);
    }
    add_vary_accept_content_type(&mut headers);
    Response::from_http(
        axum::http::Response::builder()
            .status(status)
            .body(Body::from(bytes))
            .map(|mut response| {
                *response.headers_mut() = headers;
                response
            })
            .unwrap_or_else(|_| axum::http::Response::new(Body::empty())),
    )
}

/// Decode a Brotli- or gzip-compressed request body (`Content-Encoding: br` / `gzip`)
/// before the handler reads it. Requests without a non-identity `Content-Encoding` pass
/// through untouched, and unsupported or malformed encodings fail with a clean 4xx response.
async fn decompress_request(request: Request, wants_cbor: bool) -> Result<Request, Response> {
    let Some(encoding) = request_content_encoding(request.headers()) else {
        return Ok(request);
    };
    let encoding_kind = match encoding.as_str() {
        "br" => "br",
        "gzip" | "x-gzip" => "gzip",
        _ => {
            return Err(wire_error_response(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "Unsupported Content-Encoding",
                wants_cbor,
            ));
        }
    };
    let (mut parts, body) = request.into_http().into_parts();
    let bytes = match to_bytes(body, MAX_COMPRESSED_REQUEST_BYTES).await {
        Ok(bytes) => bytes,
        Err(error) => {
            tracing::warn!(%error, encoding = encoding_kind, "failed to read compressed request body");
            return Err(wire_error_response(
                StatusCode::BAD_REQUEST,
                "Invalid request body",
                wants_cbor,
            ));
        }
    };
    let decoded = if encoding_kind == "br" {
        brotli_decompress(&bytes, MAX_DECOMPRESSED_REQUEST_BYTES)
    } else {
        gzip_decompress(&bytes, MAX_DECOMPRESSED_REQUEST_BYTES)
    };
    let decompressed = match decoded {
        Ok(decompressed) => decompressed,
        Err(BodyDecodeError::TooLarge) => {
            return Err(wire_error_response(
                StatusCode::PAYLOAD_TOO_LARGE,
                "Request body too large",
                wants_cbor,
            ));
        }
        Err(BodyDecodeError::Invalid) => {
            return Err(wire_error_response(
                StatusCode::BAD_REQUEST,
                "Invalid compressed request body",
                wants_cbor,
            ));
        }
    };
    parts.headers.remove(header::CONTENT_ENCODING);
    if let Ok(value) = HeaderValue::from_str(&decompressed.len().to_string()) {
        parts.headers.insert(header::CONTENT_LENGTH, value);
    } else {
        parts.headers.remove(header::CONTENT_LENGTH);
    }
    Ok(Request::from_http(axum::http::Request::from_parts(
        parts,
        Body::from(decompressed),
    )))
}

/// Compress a response body with Brotli when the client accepts `br` and the
/// response is not already encoded. Precompressed embedded assets (`.br` / `.zst`
/// sidecars) carry a `Content-Encoding` header and are returned untouched, and
/// already-compressed media such as PNG/audio/fonts is never re-compressed.
async fn compress_brotli_response(method: &str, accepts_brotli: bool, response: Response) -> Response {
    if method.eq_ignore_ascii_case("HEAD") {
        return response;
    }
    if header_has_non_identity_encoding(response.headers()) {
        return response;
    }
    if !is_compressible_response(&response) {
        return response;
    }
    let mut response = response;
    add_vary_accept_encoding(response.headers_mut());
    if !accepts_brotli {
        return response;
    }
    let (mut parts, body) = response.into_http().into_parts();
    let exact = body.size_hint().exact();
    if exact == Some(0) {
        return restore_response(parts, body);
    }
    if exact.is_some_and(|len| len > MAX_COMPRESS_RESPONSE_BYTES as u64) {
        tracing::warn!("response too large to compress with brotli; keeping uncompressed");
        return restore_response(parts, body);
    }
    let bytes = match to_bytes(body, MAX_COMPRESS_RESPONSE_BYTES).await {
        Ok(bytes) => bytes,
        Err(error) => {
            tracing::warn!(%error, "failed to buffer response for brotli compression");
            parts.status = StatusCode::INTERNAL_SERVER_ERROR;
            parts.headers.remove(header::CONTENT_ENCODING);
            parts.headers.remove(header::CONTENT_LENGTH);
            return restore_response(parts, Body::from("{\"message\":\"Failed to encode response\"}"));
        }
    };
    if bytes.is_empty() {
        return restore_response(parts, Body::from(bytes));
    }
    let compressed = match brotli_compress(&bytes) {
        Ok(compressed) => compressed,
        Err(error) => {
            tracing::warn!(%error, "failed to compress response with brotli; keeping uncompressed");
            return restore_response(parts, Body::from(bytes));
        }
    };
    parts
        .headers
        .insert(header::CONTENT_ENCODING, HeaderValue::from_static("br"));
    if let Ok(value) = HeaderValue::from_str(&compressed.len().to_string()) {
        parts.headers.insert(header::CONTENT_LENGTH, value);
    } else {
        parts.headers.remove(header::CONTENT_LENGTH);
    }
    restore_response(parts, Body::from(compressed))
}

fn static_content_type(path: &str) -> &'static str {
    let extension = path.rsplit('.').next().unwrap_or_default();
    match extension.to_ascii_lowercase().as_str() {
        "wasm" => "application/wasm",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "cbor" => "application/cbor",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "html" => "text/html; charset=utf-8",
        "woff2" => "font/woff2",
        "png" => "image/png",
        "webmanifest" => "application/manifest+json",
        _ => "application/octet-stream",
    }
}

#[derive(Clone, Copy)]
enum PrecompressedEncoding {
    Brotli,
    Zstd,
}

impl PrecompressedEncoding {
    fn extension(self) -> &'static str {
        match self {
            Self::Brotli => "br",
            Self::Zstd => "zst",
        }
    }

    fn header_value(self) -> &'static str {
        match self {
            Self::Brotli => "br",
            Self::Zstd => "zstd",
        }
    }
}

fn embedded_response(
    bytes: &'static [u8],
    content_type: &'static str,
    content_encoding: Option<&'static str>,
    method: &str,
) -> Option<Response> {
    let length = bytes.len();
    let body = if method == "HEAD" {
        Body::empty()
    } else {
        Body::from(Bytes::from_static(bytes))
    };
    let mut builder = axum::http::Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::VARY, "Accept-Encoding")
        .header(header::CONTENT_LENGTH, length);
    if let Some(encoding) = content_encoding {
        builder = builder.header(header::CONTENT_ENCODING, encoding);
    }
    builder.body(body).ok().map(Response::from_http)
}

/// Serve a frontend asset embedded into the binary. Precompressed `*.br` / `*.zst`
/// sidecars are selected from `Accept-Encoding` (highest q-value wins; ties prefer
/// Brotli), falling back to the uncompressed embedded asset.
fn embedded_asset_response(request: &Request, method: &str) -> Option<Response> {
    let path = request.path();
    if path.contains("..") || path.contains('\\') || path.contains('\0') {
        return None;
    }
    let (br_quality, zstd_quality) = request_encoding_qualities(request);
    let mut candidates: Vec<(f32, PrecompressedEncoding)> = Vec::new();
    if let Some(quality) = br_quality {
        candidates.push((quality, PrecompressedEncoding::Brotli));
    }
    if let Some(quality) = zstd_quality {
        candidates.push((quality, PrecompressedEncoding::Zstd));
    }
    candidates.sort_by(|left, right| right.0.partial_cmp(&left.0).unwrap_or(std::cmp::Ordering::Equal));
    let content_type = static_content_type(path);
    for (_, encoding) in candidates {
        let sidecar = format!("{path}.{}", encoding.extension());
        if let Some(bytes) = crate::embedded_assets::asset(&sidecar) {
            return embedded_response(bytes, content_type, Some(encoding.header_value()), method);
        }
    }
    let bytes = crate::embedded_assets::asset(path)?;
    embedded_response(bytes, content_type, None, method)
}

/// Global response negotiation: transcode JSON REST responses to CBOR when the request
/// asks for it, and serve embedded frontend assets (with precompressed Brotli/zstd
/// sidecars when accepted). HTML, raw media, WebSocket upgrades, and already-CBOR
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
        let request_encoding = request_content_encoding(request.headers()).unwrap_or_else(|| "identity".to_owned());
        let accept = request.header(header::ACCEPT).unwrap_or("-").to_owned();
        let accepts_brotli = request_encoding_qualities(&request).0.is_some();
        let response = match decompress_request(request, wants_cbor).await {
            Err(response) => response,
            Ok(request) => {
                let embedded = if method == "GET" || method == "HEAD" {
                    embedded_asset_response(&request, &method)
                } else {
                    None
                };
                if let Some(response) = embedded {
                    response
                } else {
                    let response = next.run(request).await;
                    if wants_cbor {
                        transcode_json_response(response).await
                    } else {
                        response
                    }
                }
            }
        };
        let response = compress_brotli_response(&method, accepts_brotli, response).await;
        if cfg!(debug_assertions) {
            let response_content_type = response
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .unwrap_or("-");
            let response_encoding = response
                .headers()
                .get(header::CONTENT_ENCODING)
                .and_then(|value| value.to_str().ok())
                .unwrap_or("-");
            let response_format = if response_encoding.eq_ignore_ascii_case("br") {
                "br"
            } else if response_encoding.eq_ignore_ascii_case("zstd") {
                "zstd"
            } else if has_cbor_content_type(response.headers()) {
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
                "wire HTTP {} {} req_ct={} req_ce={} accept={} want={} -> status={} resp={} resp_ct={} bytes={}",
                method,
                log_path,
                request_content_type,
                request_encoding,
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
