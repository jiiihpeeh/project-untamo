use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use serde::de::DeserializeOwned;
use tokio::net::TcpStream;
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::error::ProtocolError;
use tokio_tungstenite::tungstenite::{Error as WsError, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

use crate::models::{ActionEnvelope, RegisterCheckResponse, RegisterRequest};

use super::ApiError;
use super::wire::{self, CBOR_WS_SUBPROTOCOL};

type WsStream = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// Connect preferring the CBOR binary subprotocol and fall back to a plain JSON
/// handshake when the server doesn't select any subprotocol (old backend /
/// external autopush bridge). Returns `(socket, use_cbor)`.
async fn connect_websocket(url: &str, route: &str) -> Result<(WsStream, bool), WsError> {
    let mut request = url.into_client_request()?;
    if let Ok(value) = CBOR_WS_SUBPROTOCOL.parse() {
        request
            .headers_mut()
            .insert("sec-websocket-protocol", value);
    }
    match tokio_tungstenite::connect_async(request).await {
        Ok((socket, response)) => {
            let negotiated = response
                .headers()
                .get("sec-websocket-protocol")
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| {
                    value
                        .split(',')
                        .any(|protocol| protocol.trim() == CBOR_WS_SUBPROTOCOL)
                });
            if cfg!(debug_assertions) {
                tracing::info!(
                    target: "untamo_wire",
                    "wire WS connect route={} format={} subprotocol={}",
                    route,
                    if negotiated { "cbor" } else { "json" },
                    if negotiated { CBOR_WS_SUBPROTOCOL } else { "none" },
                );
            }
            Ok((socket, negotiated))
        }
        Err(WsError::Protocol(ProtocolError::SecWebSocketSubProtocolError(_))) => {
            if cfg!(debug_assertions) {
                tracing::info!(
                    target: "untamo_wire",
                    "wire WS connect route={} subprotocol={} not selected; falling back to json",
                    route,
                    CBOR_WS_SUBPROTOCOL,
                );
            }
            let (socket, _) = tokio_tungstenite::connect_async(url).await?;
            Ok((socket, false))
        }
        Err(error) => {
            if cfg!(debug_assertions) {
                tracing::info!(
                    target: "untamo_wire",
                    "wire WS connect route={} failed error={error}",
                    route,
                );
            }
            Err(error)
        }
    }
}

fn decode_binary_payload<T: DeserializeOwned>(
    bytes: &[u8],
    prefer_cbor: bool,
) -> Result<T, String> {
    if prefer_cbor {
        wire::decode_cbor(bytes).or_else(|cbor_error| {
            serde_json::from_slice::<T>(bytes)
                .map_err(|json_error| format!("{cbor_error}; {json_error}"))
        })
    } else {
        serde_json::from_slice::<T>(bytes).or_else(|json_error| {
            wire::decode_cbor::<T>(bytes)
                .map_err(|cbor_error| format!("{json_error}; {cbor_error}"))
        })
    }
}

fn ws_from_http(base: &str, path: &str) -> String {
    let base = base.trim_end_matches('/');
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

pub async fn check_password_strength(
    base: &str,
    request: &RegisterRequest,
) -> Result<RegisterCheckResponse, ApiError> {
    let url = ws_from_http(base, "/register-check");
    let (mut socket, use_cbor) = connect_websocket(&url, "/register-check")
        .await
        .map_err(|err| ApiError::network(format!("Password check connection failed: {err}")))?;
    if use_cbor {
        let bytes = wire::encode_cbor(request)
            .map_err(|err| ApiError::network(format!("Invalid request: {err}")))?;
        if cfg!(debug_assertions) {
            tracing::info!(
                target: "untamo_wire",
                "wire WS /register-check send=cbor bytes={}",
                bytes.len(),
            );
        }
        socket
            .send(Message::Binary(bytes.into()))
            .await
            .map_err(|err| ApiError::network(format!("Password check send failed: {err}")))?;
    } else {
        let payload = serde_json::to_string(request)
            .map_err(|err| ApiError::network(format!("Invalid request: {err}")))?;
        if cfg!(debug_assertions) {
            tracing::info!(
                target: "untamo_wire",
                "wire WS /register-check send=json bytes={}",
                payload.len(),
            );
        }
        socket
            .send(Message::Text(payload.into()))
            .await
            .map_err(|err| ApiError::network(format!("Password check send failed: {err}")))?;
    }
    let deadline = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(message) = socket.next().await {
            let message = message.map_err(|err| ApiError::network(err.to_string()))?;
            match message {
                Message::Text(text) => {
                    if cfg!(debug_assertions) {
                        tracing::info!(
                            target: "untamo_wire",
                            "wire WS /register-check recv=json bytes={}",
                            text.len(),
                        );
                    }
                    return serde_json::from_str::<RegisterCheckResponse>(&text)
                        .map_err(|err| ApiError::network(format!("Invalid response: {err}")));
                }
                Message::Binary(bytes) => {
                    if cfg!(debug_assertions) {
                        tracing::info!(
                            target: "untamo_wire",
                            "wire WS /register-check recv={} bytes={}",
                            if use_cbor { "cbor" } else { "json-binary" },
                            bytes.len(),
                        );
                    }
                    return decode_binary_payload::<RegisterCheckResponse>(&bytes, use_cbor)
                        .map_err(|err| ApiError::network(format!("Invalid response: {err}")));
                }
                Message::Close(_) => {
                    return Err(ApiError::network("Password check connection closed"));
                }
                _ => {}
            }
        }
        Err(ApiError::network("Password check ended unexpectedly"))
    })
    .await;
    let _ = socket.close(None).await;
    deadline.map_err(|_| ApiError::network("Password check timed out"))?
}

#[derive(Debug, Clone)]
pub enum ActionEvent {
    Connected,
    Envelope(ActionEnvelope),
    Disconnected,
    Unauthorized,
}

#[derive(Clone, Copy)]
struct ActionLoopDelays {
    initial: Duration,
    reconnect: Duration,
    invalid_token: Duration,
}

const ACTION_LOOP_DELAYS: ActionLoopDelays = ActionLoopDelays {
    initial: Duration::from_secs(1),
    reconnect: Duration::from_secs(15),
    invalid_token: Duration::from_secs(5),
};

/// Runs the authenticated `/action/{ws_token}` socket loop.
///
/// The backend only delivers broadcasts after the client sends `ws_pair`
/// verbatim. The loop reconnects when the socket closes until `stop` flips to
/// true.
pub async fn action_socket_loop(
    base: String,
    ws_token: String,
    ws_pair: String,
    tx: mpsc::UnboundedSender<ActionEvent>,
    stop: watch::Receiver<bool>,
) {
    action_socket_loop_with_delays(base, ws_token, ws_pair, tx, stop, ACTION_LOOP_DELAYS).await;
}

async fn action_socket_loop_with_delays(
    base: String,
    ws_token: String,
    ws_pair: String,
    tx: mpsc::UnboundedSender<ActionEvent>,
    mut stop: watch::Receiver<bool>,
    delays: ActionLoopDelays,
) {
    let url = ws_from_http(&base, &format!("/action/{ws_token}"));
    let mut attempts = 0u64;
    loop {
        if *stop.borrow() {
            break;
        }
        if ws_token.len() < 10 || ws_pair.is_empty() {
            let _ = tx.send(ActionEvent::Disconnected);
            if sleep_or_stop(delays.invalid_token, &mut stop).await {
                break;
            }
            continue;
        }
        attempts += 1;
        let reconnect = attempts > 1;
        let connect_started = Instant::now();
        tracing::info!(
            target: "untamo_reliability",
            event = "ws_connect_attempt",
            route = "/action",
            attempt = attempts,
            reconnect,
            "websocket connect attempt"
        );
        match connect_websocket(&url, "/action").await {
            Ok((mut socket, use_cbor)) => {
                tracing::info!(
                    target: "untamo_reliability",
                    event = "ws_connect_result",
                    route = "/action",
                    outcome = "connected",
                    attempt = attempts,
                    reconnect,
                    duration_ms = connect_started.elapsed().as_millis() as u64,
                    "websocket connected"
                );
                let _ = tx.send(ActionEvent::Connected);
                if sleep_or_stop(delays.initial, &mut stop).await {
                    let _ = socket.close(None).await;
                    break;
                }
                if socket
                    .send(Message::Text(ws_pair.to_owned().into()))
                    .await
                    .is_err()
                {
                    tracing::info!(
                        target: "untamo_reliability",
                        event = "ws_disconnected",
                        route = "/action",
                        reason = "pair_send_failed",
                        "websocket disconnected"
                    );
                    let _ = tx.send(ActionEvent::Disconnected);
                    continue;
                }
                let mut heartbeat = tokio::time::interval(Duration::from_secs(15));
                heartbeat.tick().await;
                loop {
                    tokio::select! {
                        _ = stop.changed() => {
                            if *stop.borrow() {
                                let _ = socket.close(None).await;
                                let _ = tx.send(ActionEvent::Disconnected);
                                return;
                            }
                        }
                        _ = heartbeat.tick() => {
                            if socket.send(Message::Text(".".to_owned().into())).await.is_err() {
                                break;
                            }
                        }
                        incoming = socket.next() => {
                            match incoming {
                                Some(Ok(Message::Text(text))) => {
                                    let _ = socket.send(Message::Text(".".to_owned().into())).await;
                                    match serde_json::from_str::<ActionEnvelope>(&text) {
                                        Ok(envelope) => {
                                            if cfg!(debug_assertions) {
                                                tracing::info!(
                                                    target: "untamo_wire",
                                                    "wire WS /action recv=json type={} bytes={}",
                                                    envelope.kind,
                                                    text.len(),
                                                );
                                            }
                                            let _ = tx.send(ActionEvent::Envelope(envelope));
                                        }
                                        Err(error) => tracing::debug!("failed to decode JSON action envelope: {error}"),
                                    }
                                }
                                Some(Ok(Message::Binary(bytes))) => {
                                    let _ = socket.send(Message::Text(".".to_owned().into())).await;
                                    match decode_binary_payload::<ActionEnvelope>(&bytes, use_cbor) {
                                        Ok(envelope) => {
                                            if cfg!(debug_assertions) {
                                                tracing::info!(
                                                    target: "untamo_wire",
                                                    "wire WS /action recv={} type={} bytes={}",
                                                    if use_cbor { "cbor" } else { "json-binary" },
                                                    envelope.kind,
                                                    bytes.len(),
                                                );
                                            }
                                            let _ = tx.send(ActionEvent::Envelope(envelope));
                                        }
                                        Err(error) => tracing::debug!("failed to decode binary action envelope: {error}"),
                                    }
                                }
                                Some(Ok(Message::Ping(data))) => {
                                    if socket.send(Message::Pong(data)).await.is_err() {
                                        break;
                                    }
                                }
                                Some(Ok(Message::Pong(_))) | Some(Ok(Message::Frame(_))) => {}
                                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                            }
                        }
                    }
                }
                let _ = socket.close(None).await;
                tracing::info!(
                    target: "untamo_reliability",
                    event = "ws_disconnected",
                    route = "/action",
                    reason = "connection_lost",
                    "websocket disconnected"
                );
                let _ = tx.send(ActionEvent::Disconnected);
            }
            Err(WsError::Http(response)) if response.status() == 401 => {
                if cfg!(debug_assertions) {
                    tracing::info!(
                        target: "untamo_wire",
                        "wire WS connect route=/action rejected unauthorized",
                    );
                }
                tracing::info!(
                    target: "untamo_reliability",
                    event = "ws_connect_result",
                    route = "/action",
                    outcome = "unauthorized",
                    attempt = attempts,
                    reconnect,
                    duration_ms = connect_started.elapsed().as_millis() as u64,
                    "websocket rejected"
                );
                let _ = tx.send(ActionEvent::Unauthorized);
                let _ = tx.send(ActionEvent::Disconnected);
                return;
            }
            Err(err) => {
                tracing::debug!("action socket connection failed: {err}");
                tracing::info!(
                    target: "untamo_reliability",
                    event = "ws_connect_result",
                    route = "/action",
                    outcome = "error",
                    attempt = attempts,
                    reconnect,
                    duration_ms = connect_started.elapsed().as_millis() as u64,
                    "websocket connect failed"
                );
                let _ = tx.send(ActionEvent::Disconnected);
            }
        }
        if sleep_or_stop(delays.reconnect, &mut stop).await {
            break;
        }
    }
}

async fn sleep_or_stop(duration: Duration, stop: &mut watch::Receiver<bool>) -> bool {
    tokio::select! {
        _ = tokio::time::sleep(duration) => *stop.borrow(),
        changed = stop.changed() => {
            let _ = changed;
            *stop.borrow()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn action_socket_loop_retries_transient_failure_and_reconnects() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio_tungstenite::tungstenite::handshake::server::{
            ErrorResponse, Request as WsRequest, Response as WsResponse,
        };

        let (logs, _guard) = crate::test_support::capture_tracing();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            // First handshake fails transiently with 503.
            let (mut first, _) = listener.accept().await.unwrap();
            let mut buffer = [0u8; 1024];
            let _ = first.read(&mut buffer).await;
            let _ = first
                .write_all(
                    b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await;
            drop(first);

            // Retry succeeds and delivers one CBOR envelope.
            let (stream, _) = listener.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_hdr_async(
                stream,
                |_request: &WsRequest, mut response: WsResponse| {
                    response.headers_mut().insert(
                        "sec-websocket-protocol",
                        CBOR_WS_SUBPROTOCOL.parse().unwrap(),
                    );
                    Ok::<_, ErrorResponse>(response)
                },
            )
            .await
            .unwrap();
            let pair = match socket.next().await.unwrap().unwrap() {
                Message::Text(text) => text.to_string(),
                other => panic!("expected pair frame, got {other:?}"),
            };
            assert_eq!(pair, "pair-secret");
            let mut bytes = Vec::new();
            ciborium::into_writer(
                &serde_json::json!({ "type": "deviceAdd", "data": { "id": "dev-1" } }),
                &mut bytes,
            )
            .unwrap();
            socket.send(Message::Binary(bytes.into())).await.unwrap();
            while let Some(message) = socket.next().await {
                match message {
                    Ok(Message::Text(text)) if text.as_str() == "." => {}
                    Ok(Message::Close(_)) | Err(_) => break,
                    _ => {}
                }
            }
        });

        let (tx, mut rx) = mpsc::unbounded_channel();
        let (stop_tx, stop_rx) = watch::channel(false);
        let base = format!("http://{address}");
        let client = tokio::spawn(action_socket_loop_with_delays(
            base,
            "ws-token-reconnect-test".to_owned(),
            "pair-secret".to_owned(),
            tx,
            stop_rx,
            ActionLoopDelays {
                initial: Duration::from_millis(5),
                reconnect: Duration::from_millis(20),
                invalid_token: Duration::from_millis(5),
            },
        ));

        let first = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("disconnected event timed out");
        assert!(matches!(first, Some(ActionEvent::Disconnected)));
        let second = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("connected event timed out");
        assert!(matches!(second, Some(ActionEvent::Connected)));
        let third = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("envelope event timed out");
        match third {
            Some(ActionEvent::Envelope(envelope)) => assert_eq!(envelope.kind, "deviceAdd"),
            other => panic!("expected reconnected envelope, got {other:?}"),
        }

        stop_tx.send(true).unwrap();
        tokio::time::timeout(Duration::from_secs(2), client)
            .await
            .expect("reconnected client should stop")
            .unwrap();
        server.await.unwrap();

        let combined = logs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .join("\n");
        assert!(combined.contains("outcome=error"));
        assert!(combined.contains("outcome=connected"));
        assert!(combined.contains("reconnect=true"));
        assert!(!combined.contains("ws-token-reconnect-test"));
    }

    #[tokio::test]
    async fn action_socket_loop_stops_after_unauthorized_handshake() {
        let (logs, _guard) = crate::test_support::capture_tracing();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buffer = [0u8; 1024];
            let _ = socket.read(&mut buffer).await;
            let _ = socket
                .write_all(
                    b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await;
            assert!(
                tokio::time::timeout(Duration::from_secs(2), listener.accept())
                    .await
                    .is_err(),
                "action socket loop must not retry an unauthorized handshake"
            );
        });

        let (tx, mut rx) = mpsc::unbounded_channel();
        let (_stop_tx, stop_rx) = watch::channel(false);
        let base = format!("http://{address}");
        let task = tokio::spawn(action_socket_loop(
            base,
            "valid-ws-token".to_owned(),
            "pair".to_owned(),
            tx,
            stop_rx,
        ));

        let first = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("unauthorized event timed out");
        assert!(matches!(first, Some(ActionEvent::Unauthorized)));
        let second = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("disconnected event timed out");
        assert!(matches!(second, Some(ActionEvent::Disconnected)));
        tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .expect("action socket loop should exit after unauthorized")
            .unwrap();
        server.await.unwrap();
        let combined = logs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .join("\n");
        assert!(combined.contains("ws_connect_attempt"));
        assert!(combined.contains("ws_connect_result"));
        assert!(combined.contains("outcome=unauthorized"));
        assert!(
            !combined.contains("valid-ws-token"),
            "websocket logs leaked token: {combined}"
        );
    }
}
