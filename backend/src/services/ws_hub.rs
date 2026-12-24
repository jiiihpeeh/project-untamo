use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::ws::{Message, WebSocket};
use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::mpsc::{self, Sender};
use tokio::sync::watch;

use std::collections::HashMap;
use std::sync::Mutex;

use crate::http::auth::find_session_by_ws_token;
use crate::http::wire::WireFormat;
use crate::services::reliability;

const CONNECTION_QUEUE_CAPACITY: usize = 64;

#[cfg(debug_assertions)]
static SESSION_CHECK_INTERVAL_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(60_000);

fn session_check_interval() -> std::time::Duration {
    #[cfg(debug_assertions)]
    {
        std::time::Duration::from_millis(
            SESSION_CHECK_INTERVAL_MS
                .load(std::sync::atomic::Ordering::Relaxed)
                .max(1),
        )
    }
    #[cfg(not(debug_assertions))]
    {
        std::time::Duration::from_secs(60)
    }
}

/// Test-only override for the periodic WebSocket session-revalidation interval.
#[cfg(debug_assertions)]
pub fn set_session_check_interval_for_tests(interval: std::time::Duration) {
    SESSION_CHECK_INTERVAL_MS.store(
        interval.as_millis().clamp(1, u128::from(u64::MAX)) as u64,
        std::sync::atomic::Ordering::Relaxed,
    );
}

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
    next_id: u64,
}

struct Connection {
    id: u64,
    tx: Sender<Message>,
    ready: bool,
    format: WireFormat,
    close: watch::Sender<bool>,
}

impl WsHub {
    fn register(
        &self,
        token: &str,
        user_id: &str,
        tx: Sender<Message>,
        format: WireFormat,
        close: watch::Sender<bool>,
    ) -> u64 {
        let mut state = self.inner.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        state.next_id = state.next_id.wrapping_add(1);
        let id = state.next_id;

        if let Some(previous) = state.connections.insert(
            token.to_owned(),
            Connection {
                id,
                tx,
                ready: false,
                format,
                close,
            },
        ) {
            reliability::record_ws_reconnect();
            let _ = previous.close.send(true);
            let _ = previous.tx.try_send(Message::Close(None));
        }

        let tokens = state.user_tokens.entry(user_id.to_owned()).or_default();
        if !tokens.iter().any(|existing| existing == token) {
            tokens.push(token.to_owned());
        }
        id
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

    fn unregister(&self, token: &str, connection_id: u64) {
        let mut state = self.inner.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let is_current = state
            .connections
            .get(token)
            .is_some_and(|connection| connection.id == connection_id);
        if !is_current {
            return;
        }
        state.connections.remove(token);
        for tokens in state.user_tokens.values_mut() {
            tokens.retain(|existing| existing != token);
        }
        state.user_tokens.retain(|_, tokens| !tokens.is_empty());
    }

    pub fn disconnect(&self, token: &str) {
        let mut state = self.inner.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(connection) = state.connections.remove(token) {
            let _ = connection.close.send(true);
            let _ = connection.tx.try_send(Message::Close(None));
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
        let mut state = self.inner.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let json_bytes = json.as_ref().map(String::len);
        let cbor_bytes = cbor.as_ref().map(Vec::len);
        let Some(tokens) = state.user_tokens.get(user_id).cloned() else {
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
        let mut stale_tokens = Vec::new();

        for token in &tokens {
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
            let Some(message) = message else {
                continue;
            };
            match connection.tx.try_send(message.clone()) {
                Ok(()) => match connection.format {
                    WireFormat::Json => json_conns += 1,
                    WireFormat::Cbor => cbor_conns += 1,
                },
                Err(TrySendError::Full(_)) | Err(TrySendError::Closed(_)) => {
                    stale_tokens.push(token.clone());
                }
            }
        }

        if !stale_tokens.is_empty() {
            for token in stale_tokens {
                reliability::record_ws_slow_disconnect();
                if let Some(connection) = state.connections.remove(&token) {
                    let _ = connection.close.send(true);
                }
                for tokens in state.user_tokens.values_mut() {
                    tokens.retain(|existing| existing != &token);
                }
            }
            state.user_tokens.retain(|_, tokens| !tokens.is_empty());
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
        let (tx, mut rx) = mpsc::channel::<Message>(CONNECTION_QUEUE_CAPACITY);
        let (close_tx, mut close_rx) = watch::channel(false);
        let connection_id = self.register(&token, &user_id, tx.clone(), format, close_tx);
        let mut writer_close = close_rx.clone();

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
                    _ = writer_close.changed() => {
                        let _ = sink.send(Message::Close(None)).await;
                        break;
                    }
                    _ = ping.tick() => {
                        if sink.send(Message::Ping(Bytes::new())).await.is_err() {
                            break;
                        }
                    }
                }
            }
        });

        let mut session_check = tokio::time::interval(session_check_interval());
        session_check.tick().await;
        let mut client_closed = false;

        loop {
            tokio::select! {
                message = stream.next() => {
                    match message {
                        Some(Ok(Message::Text(text))) => {
                            if text.as_str() == ws_pair && cfg!(debug_assertions) {
                                tracing::info!(
                                    target: "untamo_wire",
                                    "wire WS /action paired format={}",
                                    format.as_str(),
                                );
                            }
                            self.mark_paired(&token, &ws_pair, text.as_str());
                        }
                        Some(Ok(Message::Ping(data))) => {
                            let _ = tx.try_send(Message::Pong(data));
                        }
                        Some(Ok(Message::Close(_))) | Some(Err(_)) | None => {
                            client_closed = true;
                            break;
                        }
                        _ => {}
                    }
                }
                _ = session_check.tick() => {
                    match find_session_by_ws_token(&token).await {
                        Ok(Some((session, _))) if session.ws_token == token => {}
                        _ => {
                            reliability::record_ws_session_closed();
                            break;
                        }
                    }
                }
                _ = close_rx.changed() => {
                    reliability::record_ws_server_closed();
                    break;
                }
            }
        }
        if client_closed {
            reliability::record_ws_client_closed();
        }

        self.unregister(&token, connection_id);
        let _ = tx.try_send(Message::Close(None));
        drop(tx);
        writer.abort();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use tokio::sync::mpsc::Receiver;
    use tokio::sync::watch::Receiver as CloseReceiver;

    fn recv(rx: &mut Receiver<Message>) -> Message {
        rx.try_recv().expect("expected a websocket message")
    }

    fn test_channel(
        capacity: usize,
    ) -> (
        Sender<Message>,
        Receiver<Message>,
        watch::Sender<bool>,
        CloseReceiver<bool>,
    ) {
        let (tx, rx) = mpsc::channel(capacity);
        let (close_tx, close_rx) = watch::channel(false);
        (tx, rx, close_tx, close_rx)
    }

    #[test]
    fn broadcasts_json_text_and_cbor_binary_by_connection_format() {
        let hub = WsHub::default();
        let (json_tx, mut json_rx, json_close, _json_close_rx) = test_channel(16);
        let (cbor_tx, mut cbor_rx, cbor_close, _cbor_close_rx) = test_channel(16);
        hub.register("json-token", "user-1", json_tx, WireFormat::Json, json_close);
        hub.register("cbor-token", "user-1", cbor_tx, WireFormat::Cbor, cbor_close);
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
        let (origin_tx, mut origin_rx, origin_close, _origin_close_rx) = test_channel(16);
        let (unpaired_tx, mut unpaired_rx, unpaired_close, _unpaired_close_rx) = test_channel(16);
        let (all_tx, mut all_rx, all_close, _all_close_rx) = test_channel(16);
        hub.register("origin", "user-1", origin_tx, WireFormat::Cbor, origin_close);
        hub.register("unpaired", "user-1", unpaired_tx, WireFormat::Cbor, unpaired_close);
        hub.register("all-json", "user-1", all_tx, WireFormat::Json, all_close);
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

    #[test]
    fn old_connection_cleanup_does_not_remove_reconnected_session() {
        let hub = WsHub::default();
        let (old_tx, _old_rx, old_close, old_close_rx) = test_channel(4);
        let old_id = hub.register("same-token", "user-1", old_tx, WireFormat::Json, old_close);
        let (new_tx, mut new_rx, new_close, _new_close_rx) = test_channel(4);
        hub.register("same-token", "user-1", new_tx, WireFormat::Json, new_close);
        assert!(*old_close_rx.borrow(), "reconnecting must close the old socket");

        hub.unregister("same-token", old_id);
        hub.mark_paired("same-token", "pair", "pair");
        hub.broadcast("user-1", "origin", "alarmAdd", json!({ "id": "a" }));
        match recv(&mut new_rx) {
            Message::Text(text) => {
                assert_eq!(
                    serde_json::from_str::<Value>(text.as_str()).unwrap(),
                    json!({ "type": "alarmAdd", "data": { "id": "a" } })
                );
            }
            other => panic!("expected reconnected socket to receive broadcast, got {other:?}"),
        }
    }

    #[test]
    fn slow_connections_are_dropped_and_can_recover_after_reconnect() {
        let hub = WsHub::default();
        let (tx, mut rx, close, close_rx) = test_channel(1);
        hub.register("slow", "user-1", tx, WireFormat::Json, close);
        hub.mark_paired("slow", "pair", "pair");

        hub.broadcast("user-1", "origin", "first", json!({ "index": 1 }));
        hub.broadcast("user-1", "origin", "second", json!({ "index": 2 }));

        match recv(&mut rx) {
            Message::Text(text) => assert!(text.contains("first")),
            other => panic!("expected first broadcast, got {other:?}"),
        }
        assert!(rx.try_recv().is_err());
        assert!(!hub.inner.state.lock().unwrap().connections.contains_key("slow"));
        assert!(close_rx.has_changed().unwrap_or(true));
        assert!(*close_rx.borrow());

        // A dropped slow client can reconnect and recover via a fresh paired
        // connection; no stale queue state remains.
        let (new_tx, mut new_rx, new_close, _new_close_rx) = test_channel(4);
        hub.register("slow", "user-1", new_tx, WireFormat::Json, new_close);
        hub.mark_paired("slow", "pair", "pair");
        hub.broadcast("user-1", "origin", "after_reconnect", json!({ "index": 3 }));
        match recv(&mut new_rx) {
            Message::Text(text) => assert!(text.contains("after_reconnect")),
            other => panic!("expected broadcast after reconnect, got {other:?}"),
        }
    }
}
