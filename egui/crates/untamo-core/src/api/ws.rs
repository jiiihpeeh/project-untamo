use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::Message;

use crate::models::{ActionEnvelope, RegisterCheckResponse, RegisterRequest};

use super::ApiError;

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
    let (mut socket, _) = tokio_tungstenite::connect_async(&url)
        .await
        .map_err(|err| ApiError::network(format!("Password check connection failed: {err}")))?;
    let payload = serde_json::to_string(request)
        .map_err(|err| ApiError::network(format!("Invalid request: {err}")))?;
    socket
        .send(Message::Text(payload.into()))
        .await
        .map_err(|err| ApiError::network(format!("Password check send failed: {err}")))?;
    let deadline = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(message) = socket.next().await {
            let message = message.map_err(|err| ApiError::network(err.to_string()))?;
            match message {
                Message::Text(text) => {
                    return serde_json::from_str::<RegisterCheckResponse>(&text)
                        .map_err(|err| ApiError::network(format!("Invalid response: {err}")));
                }
                Message::Binary(bytes) => {
                    return serde_json::from_slice::<RegisterCheckResponse>(&bytes)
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
}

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
    mut stop: watch::Receiver<bool>,
) {
    let url = ws_from_http(&base, &format!("/action/{ws_token}"));
    loop {
        if *stop.borrow() {
            break;
        }
        if ws_token.len() < 10 || ws_pair.is_empty() {
            let _ = tx.send(ActionEvent::Disconnected);
            if sleep_or_stop(Duration::from_secs(5), &mut stop).await {
                break;
            }
            continue;
        }
        match tokio_tungstenite::connect_async(&url).await {
            Ok((mut socket, _)) => {
                let _ = tx.send(ActionEvent::Connected);
                if sleep_or_stop(Duration::from_secs(1), &mut stop).await {
                    let _ = socket.close(None).await;
                    break;
                }
                if socket
                    .send(Message::Text(ws_pair.to_owned().into()))
                    .await
                    .is_err()
                {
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
                                    if let Ok(envelope) = serde_json::from_str::<ActionEnvelope>(&text) {
                                        let _ = tx.send(ActionEvent::Envelope(envelope));
                                    }
                                }
                                Some(Ok(Message::Binary(bytes))) => {
                                    let _ = socket.send(Message::Text(".".to_owned().into())).await;
                                    if let Ok(envelope) = serde_json::from_slice::<ActionEnvelope>(&bytes) {
                                        let _ = tx.send(ActionEvent::Envelope(envelope));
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
                let _ = tx.send(ActionEvent::Disconnected);
            }
            Err(err) => {
                tracing::debug!("action socket connection failed: {err}");
                let _ = tx.send(ActionEvent::Disconnected);
            }
        }
        if sleep_or_stop(Duration::from_secs(15), &mut stop).await {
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
