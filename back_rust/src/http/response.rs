use laravel::http::{IntoResponse, IntoStatusCode, Json, Response};
use serde::de::DeserializeOwned;
use serde_json::json;

pub fn message(status: impl IntoStatusCode, text: impl Into<String>) -> Response {
    Json(json!({ "message": text.into() }))
        .with_status(status)
        .into_response()
}

pub fn ok_message(text: impl Into<String>) -> Response {
    message(200, text)
}

pub fn data<T: serde::Serialize>(value: T) -> Response {
    Json(value).into_response()
}

pub fn data_with_status<T: serde::Serialize>(status: impl IntoStatusCode, value: T) -> Response {
    Json(value).with_status(status).into_response()
}

pub fn bad_request() -> Response {
    message(400, "Bad request")
}

pub fn unauthorized() -> Response {
    message(401, "Unauthorized")
}

pub fn parse_body<T: DeserializeOwned>(request: &laravel::http::Request) -> Result<T, Response> {
    let Some(content) = request.content() else {
        return Err(bad_request());
    };

    if crate::http::wire::has_cbor_content_type(request.headers()) {
        ciborium::from_reader(content.as_ref()).map_err(|_| bad_request())
    } else {
        serde_json::from_slice(content).map_err(|_| bad_request())
    }
}

pub fn server_error(text: impl Into<String>) -> Response {
    message(500, text)
}
