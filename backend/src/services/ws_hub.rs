use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::ws::{Message, WebSocket};
use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

use std::collections::HashMap;
use std::sync::Mutex;

use crate::http::wire::WireFormat;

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
    format: WireFormat,
}

impl WsHub {
    fn register(&self, token: &str, user_id: &str, tx: UnboundedSender<Message>, format: WireFormat) {
        let mut state = self.inner.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());

        if let Some(previous) = state.connections.insert(
            token.to_owned(),
            Connection {
                tx,
                ready: false,
                format,
            },
        ) {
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

    fn send_encoded(
        &self,
        user_id: &str,
        exclude_token: &str,
        msg_type: &str,
        json: Option<String>,
        cbor: Option<Vec<u8>>,
    ) {
        let state = self.inner.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let json_bytes = json.as_ref().map(String::len);
        let cbor_bytes = cbor.as_ref().map(Vec::len);
        let Some(tokens) = state.user_tokens.get(user_id) else {
            if cfg!(debug_assertions) {
                tracing::info!(
                    target: "untamo_wire",
                    "wire WS broadcast type={} json_conns=0 cbor_conns=0 json_bytes={:?} cbor_bytes={:?}",
                    msg_type,
                    json_bytes,
                    cbor_bytes,
                );
            }
            return;
        };
        let json_message = json.map(|payload| Message::Text(payload.into()));
        let cbor_message = cbor.map(|payload| Message::Binary(payload.into()));
        let mut json_conns = 0usize;
        let mut cbor_conns = 0usize;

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
            let message = match connection.format {
                WireFormat::Json => json_message.as_ref(),
                WireFormat::Cbor => cbor_message.as_ref(),
            };
            if let Some(message) = message {
                let _ = connection.tx.send(message.clone());
                match connection.format {
                    WireFormat::Json => json_conns += 1,
                    WireFormat::Cbor => cbor_conns += 1,
                }
            }
        }
        if cfg!(debug_assertions) {
            tracing::info!(
                target: "untamo_wire",
                "wire WS broadcast type={} json_conns={} cbor_conns={} json_bytes={:?} cbor_bytes={:?}",
                msg_type,
                json_conns,
                cbor_conns,
                json_bytes,
                cbor_bytes,
            );
        }
    }

    pub fn broadcast<T: Serialize>(&self, user_id: &str, exclude_token: &str, msg_type: &str, data: T) {
        #[derive(Serialize)]
        struct Envelope<'a, T: Serialize> {
            #[serde(rename = "type")]
            kind: &'a str,
            data: T,
        }

        let envelope = Envelope { kind: msg_type, data };
        let json = match serde_json::to_string(&envelope) {
            Ok(json) => Some(json),
            Err(error) => {
                tracing::warn!(%error, msg_type, "failed to serialize JSON websocket broadcast");
                None
            }
        };
        let cbor = match crate::http::wire::encode_cbor(&envelope) {
            Ok(cbor) => Some(cbor),
            Err(error) => {
                tracing::warn!(%error, msg_type, "failed to serialize CBOR websocket broadcast");
                None
            }
        };
        if json.is_none() && cbor.is_none() {
            return;
        }
        self.send_encoded(user_id, exclude_token, msg_type, json, cbor);
    }

    pub fn broadcast_all<T: Serialize>(&self, user_id: &str, msg_type: &str, data: T) {
        self.broadcast(user_id, "all", msg_type, data);
    }

    pub async fn serve_action(
        &self,
        socket: WebSocket,
        token: String,
        user_id: String,
        ws_pair: String,
        format: WireFormat,
    ) {
        let (mut sink, mut stream) = socket.split();
        let (tx, mut rx) = unbounded_channel::<Message>();
        self.register(&token, &user_id, tx.clone(), format);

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
                    if text.as_str() == ws_pair && cfg!(debug_assertions) {
                        tracing::info!(
                            target: "untamo_wire",
                            "wire WS /action paired format={}",
                            format.as_str(),
                        );
                    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn recv(rx: &mut tokio::sync::mpsc::UnboundedReceiver<Message>) -> Message {
        rx.try_recv().expect("expected a websocket message")
    }

    #[test]
    fn broadcasts_json_text_and_cbor_binary_by_connection_format() {
        let hub = WsHub::default();
        let (json_tx, mut json_rx) = unbounded_channel();
        let (cbor_tx, mut cbor_rx) = unbounded_channel();
        hub.register("json-token", "user-1", json_tx, WireFormat::Json);
        hub.register("cbor-token", "user-1", cbor_tx, WireFormat::Cbor);
        hub.mark_paired("json-token", "pair", "pair");
        hub.mark_paired("cbor-token", "pair", "pair");

        let data = json!({ "id": "alarm-1", "time": [8, 0] });
        hub.broadcast("user-1", "origin-token", "alarmAdd", &data);

        let expected = json!({ "type": "alarmAdd", "data": data });
        match recv(&mut json_rx) {
            Message::Text(text) => {
                assert_eq!(serde_json::from_str::<Value>(text.as_str()).unwrap(), expected);
            }
            other => panic!("expected JSON text broadcast, got {other:?}"),
        }
        match recv(&mut cbor_rx) {
            Message::Binary(bytes) => {
                let value: Value = ciborium::from_reader(bytes.as_ref()).unwrap();
                assert_eq!(value, expected);
            }
            other => panic!("expected CBOR binary broadcast, got {other:?}"),
        }
        assert!(json_rx.try_recv().is_err());
        assert!(cbor_rx.try_recv().is_err());
    }

    #[test]
    fn broadcast_skips_origin_unpaired_and_excluded_sessions() {
        let hub = WsHub::default();
        let (origin_tx, mut origin_rx) = unbounded_channel();
        let (unpaired_tx, mut unpaired_rx) = unbounded_channel();
        let (all_tx, mut all_rx) = unbounded_channel();
        hub.register("origin", "user-1", origin_tx, WireFormat::Cbor);
        hub.register("unpaired", "user-1", unpaired_tx, WireFormat::Cbor);
        hub.register("all-json", "user-1", all_tx, WireFormat::Json);
        hub.mark_paired("origin", "pair", "pair");
        hub.mark_paired("all-json", "pair", "pair");

        hub.broadcast("user-1", "origin", "deviceDelete", "device-1");
        assert!(origin_rx.try_recv().is_err());
        assert!(unpaired_rx.try_recv().is_err());
        match recv(&mut all_rx) {
            Message::Text(text) => {
                assert_eq!(
                    serde_json::from_str::<Value>(text.as_str()).unwrap(),
                    json!({ "type": "deviceDelete", "data": "device-1" })
                );
            }
            other => panic!("expected JSON text broadcast, got {other:?}"),
        }

        hub.broadcast_all("user-1", "webColors", json!({ "Custom": { "odd": "#333" } }));
        match recv(&mut all_rx) {
            Message::Text(text) => {
                let value: Value = serde_json::from_str(text.as_str()).unwrap();
                assert_eq!(value["type"], "webColors");
            }
            other => panic!("expected JSON text broadcast_all, got {other:?}"),
        }
    }
}
