use axum::body::{Body, Bytes};
use axum::http::{StatusCode, header};
use laravel::prelude::*;
use serde::Deserialize;

use crate::http::middleware::session_context;
use crate::http::response::{data, message};
use crate::http::wire;

const AUDIO_FILES: &[(&str, &[u8], &str)] = &[
    (
        "analog-watch.opus",
        include_bytes!("../../../audio-resources/analog-watch.opus"),
        "audio/opus",
    ),
    (
        "analog-watch.flac",
        include_bytes!("../../../audio-resources/analog-watch.flac"),
        "audio/flac",
    ),
    (
        "analog-watch.wav",
        include_bytes!("../../../audio-resources/analog-watch.wav"),
        "audio/wav",
    ),
    (
        "rooster.opus",
        include_bytes!("../../../audio-resources/rooster.opus"),
        "audio/opus",
    ),
    (
        "rooster.flac",
        include_bytes!("../../../audio-resources/rooster.flac"),
        "audio/flac",
    ),
    (
        "rooster.wav",
        include_bytes!("../../../audio-resources/rooster.wav"),
        "audio/wav",
    ),
];

const AUDIO_RESOURCE_LIST: &[&str] = &["analog-watch", "rooster"];

#[derive(Debug, Deserialize)]
pub struct FileNameParam {
    pub filename: String,
}

pub async fn audio_resource_list(request: Request) -> Response {
    if session_context(&request).is_none() {
        return message(401, "Unauthorized");
    }
    data(AUDIO_RESOURCE_LIST)
}

pub async fn audio_resource(Params(param): Params<FileNameParam>, request: Request) -> Response {
    if session_context(&request).is_none() {
        return message(401, "Unauthorized");
    }

    let Some((_, bytes, content_type)) = AUDIO_FILES.iter().find(|(name, _, _)| *name == param.filename) else {
        return message(404, "File not found");
    };

    wire::negotiated_bytes_response(&request, bytes.to_vec(), content_type)
}

pub async fn emoji_data_cbor(_request: Request) -> Response {
    let Some(bytes) = crate::embedded_assets::asset("/assets/emoji-data.cbor") else {
        return message(404, "Not found");
    };
    Response::from_http(
        axum::http::Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "application/cbor")
            .header(header::VARY, "Accept, Content-Type")
            .body(Body::from(Bytes::from_static(bytes)))
            .unwrap_or_else(|_| axum::http::Response::new(Body::empty())),
    )
}

pub async fn ping(request: Request) -> Response {
    wire::ping_response(&request)
}

pub async fn index(request: Request) -> Response {
    let Some(bytes) = crate::embedded_assets::asset("/index.html") else {
        return message(500, "Failed to read index.html");
    };
    let Ok(mut html) = String::from_utf8(bytes.to_vec()) else {
        return message(500, "Failed to read index.html");
    };

    let uri = sanitize_forwarded_uri(request.header("x-forwarded-uri").unwrap_or_default());
    if !uri.is_empty() {
        let escaped_uri = escape_attribute(&uri);
        html = html.replace("href=\"", &format!("href=\"{escaped_uri}"));
        html = html.replace("src=\"", &format!("src=\"{escaped_uri}"));
        html = add_meta_attribute(&html, "url", "extend", &uri);
    }

    let host = request.header("x-forwarded-host").unwrap_or_default();
    let proto = request.header("x-forwarded-proto").unwrap_or_default();
    if !proto.is_empty()
        && !host.is_empty()
        && matches!(proto, "http" | "https")
        && host
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b':' | b'[' | b']'))
    {
        let address = format!("{proto}://{host}{uri}");
        html = add_meta_attribute(&html, "server", "address", &address);
    }

    Response::new(html).with_header("content-type", "text/html; charset=utf-8")
}

fn sanitize_forwarded_uri(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || !trimmed.starts_with('/')
        || trimmed.len() > 2048
        || trimmed.bytes().any(|byte| {
            !(byte.is_ascii_alphanumeric()
                || matches!(
                    byte,
                    b'/' | b'-' | b'_' | b'.' | b'~' | b'@' | b':' | b',' | b';' | b'=' | b'&' | b'+' | b'%' | b'#'
                ))
        })
    {
        return String::new();
    }
    trimmed.to_owned()
}

fn escape_attribute(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn add_meta_attribute(html: &str, property: &str, attribute: &str, value: &str) -> String {
    let needle = format!("property=\"{property}\"");
    let escaped = escape_attribute(value);
    let mut result = String::with_capacity(html.len() + attribute.len() + escaped.len() + 4);
    let mut rest = html;

    while let Some(position) = rest.find("<meta") {
        let (before, tag_and_after) = rest.split_at(position);
        result.push_str(before);

        let Some(tag_end) = tag_and_after.find('>') else {
            result.push_str(tag_and_after);
            rest = "";
            break;
        };
        let tag = &tag_and_after[..=tag_end];
        if tag.contains(&needle) {
            if let Some(close) = tag.rfind("/>") {
                result.push_str(&tag[..close]);
                result.push_str(&format!(" {attribute}=\"{escaped}\" "));
                result.push_str(&tag[close..]);
            } else {
                result.push_str(&tag[..tag_end]);
                result.push_str(&format!(" {attribute}=\"{escaped}\""));
                result.push('>');
            }
        } else {
            result.push_str(tag);
        }
        rest = &tag_and_after[tag_end + 1..];
    }
    result.push_str(rest);
    result
}
