use leptos::prelude::*;

use gloo_timers::callback::Timeout;
use js_sys::{ArrayBuffer, Uint8Array};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::{BinaryType, MessageEvent, WebSocket};

use untamo_core::domain::sync::apply_server_alarm;
use untamo_core::models::*;

use crate::api::{CBOR_WS_SUBPROTOCOL, websocket_url};

use super::audio::stop_audio;
use super::runtime::{ACTION_SOCKET, ACTION_SOCKET_GENERATION};
use super::storage::persist;
use super::types::Store;
use super::util::{merge_web_colors, now_ms};

#[derive(Deserialize)]
struct ActionEnvelope {
    #[serde(rename = "type")]
    kind: String,
    data: ciborium::Value,
}

fn decode_action_value<T: DeserializeOwned>(value: ciborium::Value) -> Option<T> {
    value.deserialized().ok()
}

impl Store {
    pub(super) fn connect_action_socket(&self) {
        self.disconnect_action_socket();
        let generation = ACTION_SOCKET_GENERATION.get();
        let (base, ws_token, ws_pair, token) = self.data.with_untracked(|data| {
            (
                data.state.address.clone(),
                data.state.ws_token.clone(),
                data.state.ws_pair.clone(),
                data.state.token.clone(),
            )
        });
        if token.len() < 10 || ws_token.len() < 10 || ws_pair.is_empty() {
            return;
        }
        let url = websocket_url(&base, &format!("/action/{ws_token}"));
        let ws = WebSocket::new_with_str(&url, CBOR_WS_SUBPROTOCOL);
        let Ok(ws) = ws else {
            return;
        };
        ws.set_binary_type(BinaryType::Arraybuffer);
        let store = *self;

        let ws_open = ws.clone();
        let pair = ws_pair.clone();
        let on_open = Closure::<dyn FnMut()>::new(move || {
            if ACTION_SOCKET_GENERATION.get() != generation {
                return;
            }
            if cfg!(debug_assertions) {
                web_sys::console::log_1(
                    &format!(
                        "[wire] WS connect route=/action format=cbor subprotocol={}",
                        if ws_open.protocol() == CBOR_WS_SUBPROTOCOL {
                            CBOR_WS_SUBPROTOCOL
                        } else {
                            "none"
                        }
                    )
                    .into(),
                );
            }
            let ws_send = ws_open.clone();
            let pair = pair.clone();
            Timeout::new(1000, move || {
                if ACTION_SOCKET_GENERATION.get() != generation {
                    return;
                }
                if cfg!(debug_assertions) {
                    web_sys::console::log_1(
                        &format!("[wire] WS /action send=pair bytes={}", pair.len()).into(),
                    );
                }
                let _ = ws_send.send_with_str(&pair);
                store.data.update(|data| data.now = now_ms());
            })
            .forget();
        });
        ws.set_onopen(Some(on_open.as_ref().unchecked_ref()));
        on_open.forget();

        let ws_msg = ws.clone();
        let on_message = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
            if ACTION_SOCKET_GENERATION.get() != generation {
                return;
            }
            let data = event.data();
            let envelope = if let Ok(buffer) = data.dyn_into::<ArrayBuffer>() {
                let bytes = Uint8Array::new(&buffer).to_vec();
                let decoded = ciborium::from_reader::<ActionEnvelope, _>(bytes.as_slice()).ok();
                if cfg!(debug_assertions)
                    && let Some(envelope) = &decoded
                {
                    web_sys::console::log_1(
                        &format!(
                            "[wire] WS /action recv=cbor type={} bytes={}",
                            envelope.kind,
                            bytes.len()
                        )
                        .into(),
                    );
                }
                decoded
            } else {
                None
            };
            let _ = ws_msg.send_with_str(".");
            if let Some(envelope) = envelope {
                store.handle_envelope(envelope);
            }
        });
        ws.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
        on_message.forget();

        let store_close = *self;
        let ws_close = ws.clone();
        let on_close = Closure::<dyn FnMut()>::new(move || {
            let _ = ws_close;
            if ACTION_SOCKET_GENERATION.get() != generation {
                return;
            }
            ACTION_SOCKET.with(|slot| {
                *slot.borrow_mut() = None;
            });
            let token = store_close
                .data
                .with_untracked(|data| data.state.token.clone());
            if token.is_empty() {
                return;
            }
            Timeout::new(15000, move || {
                if ACTION_SOCKET_GENERATION.get() == generation
                    && !store_close
                        .data
                        .with_untracked(|data| data.state.token.is_empty())
                {
                    store_close.connect_action_socket();
                }
            })
            .forget();
        });
        ws.set_onclose(Some(on_close.as_ref().unchecked_ref()));
        on_close.forget();

        let ws_err = ws.clone();
        let on_error = Closure::<dyn FnMut()>::new(move || {
            let _ = ws_err.close();
        });
        ws.set_onerror(Some(on_error.as_ref().unchecked_ref()));
        on_error.forget();

        ACTION_SOCKET.with(|slot| {
            *slot.borrow_mut() = Some(ws);
        });
    }

    pub(super) fn disconnect_action_socket(&self) {
        ACTION_SOCKET_GENERATION.set(ACTION_SOCKET_GENERATION.get().wrapping_add(1));
        ACTION_SOCKET.with(|slot| {
            if let Some(ws) = slot.borrow_mut().take() {
                let _ = ws.close();
            }
        });
    }

    fn handle_envelope(&self, envelope: ActionEnvelope) {
        match envelope.kind.as_str() {
            "alarmAdd" | "alarmEdit" => {
                if let Some(alarm) = decode_action_value::<Alarm>(envelope.data) {
                    let ringing = self
                        .data
                        .with_untracked(|data| data.ringing_alarm.as_ref().map(|a| a.id.clone()));
                    let mut applied = false;
                    self.data.update(|data| {
                        applied = apply_server_alarm(&mut data.state.alarms, alarm.clone());
                    });
                    if applied {
                        if ringing.as_deref() == Some(alarm.id.as_str()) {
                            self.stop_ringing();
                        }
                        persist(*self);
                    }
                }
            }
            "alarmDelete" => {
                if let Some(id) = decode_action_value::<String>(envelope.data) {
                    if self.data.with_untracked(|data| {
                        data.ringing_alarm.as_ref().is_some_and(|a| a.id == id)
                    }) {
                        self.stop_ringing();
                    }
                    self.data
                        .update(|data| data.state.alarms.retain(|alarm| alarm.id != id));
                    persist(*self);
                }
            }
            "deviceAdd" | "deviceEdit" => {
                if let Some(device) = decode_action_value::<Device>(envelope.data) {
                    self.data.update(|data| {
                        if let Some(existing) = data
                            .state
                            .devices
                            .iter_mut()
                            .find(|item| item.id == device.id)
                        {
                            *existing = device.clone();
                        } else {
                            data.state.devices.push(device.clone());
                            data.state.viewable_devices.push(device.id.clone());
                        }
                    });
                    persist(*self);
                }
            }
            "deviceDelete" => {
                if let Some(id) = decode_action_value::<String>(envelope.data) {
                    self.data.update(|data| {
                        data.state.devices.retain(|device| device.id != id);
                        data.state.viewable_devices.retain(|item| item != &id);
                        if data.state.current_device.as_deref() == Some(id.as_str()) {
                            data.state.current_device = None;
                        }
                    });
                    persist(*self);
                }
            }
            "userEdit" => {
                if let Some(user) = decode_action_value::<UserInfo>(envelope.data) {
                    self.data.update(|data| data.state.user = user);
                    persist(*self);
                }
            }
            "webColors" => {
                if let Some(colors) = decode_action_value::<UserColors>(envelope.data) {
                    self.data
                        .update(|data| data.state.web_colors = merge_web_colors(colors));
                    persist(*self);
                }
            }
            "timerAdd" | "timerUpdate" | "timerEdit" => {
                if let Some(timer) = decode_action_value::<Timer>(envelope.data) {
                    self.upsert_timer(timer);
                }
            }
            "timerDelete" => {
                if let Some(id) = decode_action_value::<String>(envelope.data) {
                    self.data.update(|data| {
                        data.state.timers.retain(|timer| timer.id != id);
                        data.finished_timers.retain(|timer| timer.id != id);
                    });
                    if self
                        .data
                        .with_untracked(|data| data.finished_timers.is_empty())
                    {
                        stop_audio();
                    }
                    persist(*self);
                }
            }
            _ => {}
        }
    }
}
