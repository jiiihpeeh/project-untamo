use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::ws::{Message, WebSocket};
use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Clone, Default)]
pub struct WsHub {
    inner: Arc<Inner>,
}

#[derive(Default)]
struct Inner {
    state: Mutex<HubState>,
}

#[derive(Default)]
struct HubState {
    connections: HashMap<String, Connection>,
    user_tokens: HashMap<String, Vec<String>>,
}

struct Connection {
    tx: UnboundedSender<Message>,
    ready: bool,
}

impl WsHub {
    fn register(&self, token: &str, user_id: &str, tx: UnboundedSender<Message>) {
        let mut state = self.inner.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());

        if let Some(previous) = state
            .connections
            .insert(token.to_owned(), Connection { tx, ready: false })
        {
            let _ = previous.tx.send(Message::Close(None));
        }

        let tokens = state.user_tokens.entry(user_id.to_owned()).or_default();
        if !tokens.iter().any(|existing| existing == token) {
            tokens.push(token.to_owned());
        }
    }

    fn mark_paired(&self, token: &str, pair: &str, message: &str) {
        if message != pair {
            return;
        }

        let mut state = self.inner.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(connection) = state.connections.get_mut(token) {
            connection.ready = true;
        }
    }

    fn unregister(&self, token: &str) {
        let mut state = self.inner.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        state.connections.remove(token);
        for tokens in state.user_tokens.values_mut() {
            tokens.retain(|existing| existing != token);
        }
        state.user_tokens.retain(|_, tokens| !tokens.is_empty());
    }

    pub fn disconnect(&self, token: &str) {
        let mut state = self.inner.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(connection) = state.connections.remove(token) {
            let _ = connection.tx.send(Message::Close(None));
        }
        for tokens in state.user_tokens.values_mut() {
            tokens.retain(|existing| existing != token);
        }
        state.user_tokens.retain(|_, tokens| !tokens.is_empty());
    }

    pub fn send_to_user(&self, user_id: &str, exclude_token: &str, payload: String) {
        let state = self.inner.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(tokens) = state.user_tokens.get(user_id) else {
            return;
        };

        for token in tokens {
            if token == exclude_token {
                continue;
            }
            let Some(connection) = state.connections.get(token) else {
                continue;
            };
            if !connection.ready {
                continue;
            }
            let _ = connection.tx.send(Message::Text(payload.clone().into()));
        }
    }

    pub fn broadcast<T: Serialize>(&self, user_id: &str, exclude_token: &str, msg_type: &str, data: T) {
        let payload = serde_json::json!({ "type": msg_type, "data": data }).to_string();
        self.send_to_user(user_id, exclude_token, payload);
    }

    pub fn broadcast_all<T: Serialize>(&self, user_id: &str, msg_type: &str, data: T) {
        self.broadcast(user_id, "all", msg_type, data);
    }

    pub async fn serve_action(&self, socket: WebSocket, token: String, user_id: String, ws_pair: String) {
        let (mut sink, mut stream) = socket.split();
        let (tx, mut rx) = unbounded_channel::<Message>();
        self.register(&token, &user_id, tx.clone());

        let writer = tokio::spawn(async move {
            let mut ping = tokio::time::interval(std::time::Duration::from_secs(10));
            ping.tick().await;
            loop {
                tokio::select! {
                    message = rx.recv() => {
                        let Some(message) = message else { break; };
                        if sink.send(message).await.is_err() {
                            break;
                        }
                    }
                    _ = ping.tick() => {
                        if sink.send(Message::Ping(Bytes::new())).await.is_err() {
                            break;
                        }
                    }
                }
            }
        });

        while let Some(message) = stream.next().await {
            match message {
                Ok(Message::Text(text)) => {
                    self.mark_paired(&token, &ws_pair, text.as_str());
                }
                Ok(Message::Ping(data)) => {
                    let _ = tx.send(Message::Pong(data));
                }
                Ok(Message::Close(_)) | Err(_) => break,
                _ => {}
            }
        }

        self.unregister(&token);
        let _ = tx.send(Message::Close(None));
        drop(tx);
        writer.abort();
    }
}
