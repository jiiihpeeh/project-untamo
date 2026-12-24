use std::time::{Duration, Instant};

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use futures_util::{SinkExt, StreamExt};
use laravel::http::{Response, StatusCode};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use serde::{Deserialize, Serialize};

use crate::http::auth::find_session_by_ws_token;
use crate::http::handlers::auth::RegisterRequest;
use crate::http::response::message;
use crate::http::wire::{CBOR_WS_SUBPROTOCOL, WireFormat, decode_cbor, encode_cbor};
use crate::models::User;
use crate::services::reliability;
use crate::services::ws_hub::WsHub;
use crate::support::is_valid_email;
use crate::support::strength::{check_registration_password, estimate};
use crate::support::token::WS_TOKEN_STRING_LENGTH;

const MAX_REGISTER_FRAME_BYTES: usize = 4 * 1024;
const MAX_REGISTER_PASSWORD_CHARS: usize = 1024;
const MAX_REGISTER_EMAIL_CHARS: usize = 254;
const MAX_REGISTER_NAME_CHARS: usize = 128;
const MAX_REGISTER_MESSAGES_PER_MINUTE: u32 = 30;
const REGISTER_IDLE_TIMEOUT: Duration = Duration::from_secs(30);

fn allow_register_message(window_start: &mut Instant, window_count: &mut u32) -> bool {
    let now = Instant::now();
    if now.duration_since(*window_start) >= Duration::from_secs(60) {
        *window_start = now;
        *window_count = 0;
    }
    if *window_count >= MAX_REGISTER_MESSAGES_PER_MINUTE {
        return false;
    }
    *window_count += 1;
    true
}

fn registration_request_too_large(request: &RegisterRequest) -> bool {
    request.password.chars().count() > MAX_REGISTER_PASSWORD_CHARS
        || request.email.chars().count() > MAX_REGISTER_EMAIL_CHARS
        || request.first_name.chars().count() > MAX_REGISTER_NAME_CHARS
        || request.last_name.chars().count() > MAX_REGISTER_NAME_CHARS
        || request.question.chars().count() > MAX_REGISTER_NAME_CHARS
}

#[derive(Debug, Deserialize)]
pub struct ActionParams {
    pub token: String,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisterWsResponse {
    pub form_pass: bool,
    pub server_minimum: f64,
    pub guesses: f64,
    pub score: u8,
    pub feed_back: Vec<String>,
}

async fn allow_ws_request(request: &Request, name: &str, per_minute: u32) -> bool {
    let key = format!("ws:{name}:{}", request.ip());
    match rate_limit::attempt(&key, Limit::per_minute(per_minute)).await {
        Ok(Ok(_)) => true,
        Ok(Err(_)) => false,
        Err(error) => {
            tracing::error!(%error, name, "failed to apply websocket rate limit");
            false
        }
    }
}

pub async fn action(
    hub: Inject<WsHub>,
    Params(param): Params<ActionParams>,
    ws: WebSocketUpgrade,
    request: Request,
) -> Response {
    if !allow_ws_request(&request, "ws-action", 120).await {
        return message(429, "Too many requests");
    }
    tokio::time::sleep(std::time::Duration::from_millis(15)).await;
    if param.token.len() < WS_TOKEN_STRING_LENGTH as usize {
        reliability::record_ws_auth_failure();
        return StatusCode::BAD_REQUEST.into_response();
    }

    let found = match find_session_by_ws_token(&param.token).await {
        Ok(found) => found,
        Err(error) => {
            reliability::record_ws_auth_failure();
            tracing::error!(%error, "failed to look up websocket session");
            return message(401, "Unauthorized");
        }
    };
    let Some((session, user)) = found else {
        reliability::record_ws_auth_failure();
        return message(401, "Unauthorized");
    };
    reliability::record_ws_connection();

    let hub = (*hub).clone();
    let token = session.ws_token;
    let user_id = user.id;
    let ws_pair = session.ws_pair;
    let ws = ws.protocols([CBOR_WS_SUBPROTOCOL]);
    let format = if ws.selected_protocol().is_some() {
        WireFormat::Cbor
    } else {
        WireFormat::Json
    };

    if cfg!(debug_assertions) {
        tracing::info!(
            target: "untamo_wire",
            "wire WS upgrade /action format={} subprotocol={}",
            format.as_str(),
            if format == WireFormat::Cbor { CBOR_WS_SUBPROTOCOL } else { "none" },
        );
    }
    let context = laravel::context::Context::current();
    let response = ws.on_upgrade(move |socket| async move {
        let work = hub.serve_action(socket, token, user_id, ws_pair, format);
        if let Some(context) = context {
            context.scope(work).await;
        } else {
            work.await;
        }
    });
    Response::from_http(response)
}

pub async fn register_check(ws: WebSocketUpgrade, request: Request) -> Response {
    if !allow_ws_request(&request, "ws-register-check", 30).await {
        return message(429, "Too many requests");
    }
    tokio::time::sleep(std::time::Duration::from_millis(15)).await;

    let (tx, rx) = tokio::sync::oneshot::channel();
    let _worker = laravel::task::spawn(async move {
        if let Ok(socket) = rx.await {
            serve_register(socket).await;
        }
    });

    let ws = ws.protocols([CBOR_WS_SUBPROTOCOL]);
    if cfg!(debug_assertions) {
        tracing::info!(
            target: "untamo_wire",
            "wire WS upgrade /register-check format={} subprotocol={}",
            if ws.selected_protocol().is_some() { "cbor" } else { "json" },
            if ws.selected_protocol().is_some() { CBOR_WS_SUBPROTOCOL } else { "none" },
        );
    }
    let response = ws.on_upgrade(move |socket| async move {
        let _ = tx.send(socket);
    });
    Response::from_http(response)
}

async fn serve_register(socket: WebSocket) {
    let (mut sink, mut stream) = socket.split();
    let mut window_start = Instant::now();
    let mut window_count = 0u32;

    loop {
        let next = tokio::time::timeout(REGISTER_IDLE_TIMEOUT, stream.next()).await;
        let Ok(Some(message)) = next else {
            break;
        };
        match message {
            Ok(Message::Text(text)) => {
                if text.len() > MAX_REGISTER_FRAME_BYTES
                    || !allow_register_message(&mut window_start, &mut window_count)
                {
                    let _ = sink.send(Message::Close(None)).await;
                    break;
                }
                let mut request: RegisterRequest = serde_json::from_str(text.as_str()).unwrap_or_default();
                request.email = request.email.trim().to_owned();
                request.first_name = request.first_name.trim().to_owned();
                request.last_name = request.last_name.trim().to_owned();
                let response = handle_register_request(&request).await;

                if let Ok(json) = serde_json::to_string(&response) {
                    if cfg!(debug_assertions) {
                        tracing::info!(
                            target: "untamo_wire",
                            "wire WS /register-check request=json response=json bytes={}",
                            json.len(),
                        );
                    }
                    if sink.send(Message::Text(json.into())).await.is_err() {
                        break;
                    }
                }
            }
            Ok(Message::Binary(bytes)) => {
                if bytes.len() > MAX_REGISTER_FRAME_BYTES
                    || !allow_register_message(&mut window_start, &mut window_count)
                {
                    let _ = sink.send(Message::Close(None)).await;
                    break;
                }
                let mut request: RegisterRequest = decode_cbor(bytes.as_ref()).unwrap_or_default();
                request.email = request.email.trim().to_owned();
                request.first_name = request.first_name.trim().to_owned();
                request.last_name = request.last_name.trim().to_owned();
                let response = handle_register_request(&request).await;

                if let Ok(cbor) = encode_cbor(&response) {
                    if cfg!(debug_assertions) {
                        tracing::info!(
                            target: "untamo_wire",
                            "wire WS /register-check request=cbor response=cbor bytes={}",
                            cbor.len(),
                        );
                    }
                    if sink.send(Message::Binary(cbor.into())).await.is_err() {
                        break;
                    }
                }
            }
            Ok(Message::Ping(data)) => {
                if sink.send(Message::Pong(data)).await.is_err() {
                    break;
                }
            }
            Ok(Message::Close(_)) | Err(_) => break,
            _ => {}
        }
    }
}

async fn handle_register_request(request: &RegisterRequest) -> RegisterWsResponse {
    if registration_request_too_large(request) {
        return RegisterWsResponse {
            form_pass: false,
            server_minimum: 1_000_000_000.0,
            guesses: 0.0,
            score: 0,
            feed_back: vec!["Registration data is too long".to_owned()],
        };
    }
    let mut response = handle_register_message(request).await;

    if !is_valid_email(&request.email) {
        response.form_pass = false;
        response.feed_back.push("Email is not valid".to_owned());
    } else if response.form_pass {
        let exists = User::query()
            .filter(User::email.eq(&request.email))
            .first()
            .await
            .ok()
            .flatten()
            .is_some();
        if exists {
            response.form_pass = false;
            response.feed_back.push("Email is already in use".to_owned());
        }
    }

    response
}

async fn handle_register_message(request: &RegisterRequest) -> RegisterWsResponse {
    let password_check = check_registration_password(
        &request.password,
        &request.email,
        &request.first_name,
        &request.last_name,
    );
    let estimate = estimate(&request.password);
    let mut response = RegisterWsResponse {
        form_pass: password_check,
        server_minimum: 1_000_000_000.0,
        guesses: estimate.guesses,
        score: estimate.score,
        feed_back: Vec::new(),
    };

    if request.password.len() < 6 {
        response
            .feed_back
            .push("Password must be at least 6 characters long".to_owned());
        response.form_pass = false;
    }
    if response.guesses < response.server_minimum {
        response.feed_back.push("Password is too weak".to_owned());
        response.form_pass = false;
    }
    if response.score < 3 {
        response.feed_back.push("Password is too weak".to_owned());
        response.form_pass = false;
    }

    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn register_message_rate_window_is_bounded() {
        let mut start = Instant::now() - Duration::from_secs(61);
        let mut count = 0;
        for _ in 0..MAX_REGISTER_MESSAGES_PER_MINUTE {
            assert!(allow_register_message(&mut start, &mut count));
        }
        assert!(!allow_register_message(&mut start, &mut count));
    }

    #[tokio::test]
    async fn oversized_register_request_is_rejected_before_strength_check() {
        let request = RegisterRequest {
            email: "user@example.com".to_owned(),
            password: "a".repeat(MAX_REGISTER_PASSWORD_CHARS + 1),
            first_name: String::new(),
            last_name: String::new(),
            question: String::new(),
        };
        let response = handle_register_request(&request).await;
        assert!(!response.form_pass);
        assert_eq!(response.feed_back, vec!["Registration data is too long"]);
    }
}
