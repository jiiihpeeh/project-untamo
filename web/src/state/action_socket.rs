use leptos::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

use gloo_timers::callback::Timeout;
use js_sys::{ArrayBuffer, Uint8Array};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{BinaryType, MessageEvent, WebSocket};

use untamo_core::domain::sync::apply_server_alarm;
use untamo_core::models::*;

use crate::api::{CBOR_WS_SUBPROTOCOL, websocket_url};

use super::audio::stop_audio;
use super::runtime::{ACTION_JSON_FALLBACK, ACTION_SOCKET, ACTION_SOCKET_GENERATION};
use super::storage::persist;
use super::types::Store;
use super::util::{merge_web_colors, now_ms};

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
        let use_json = crate::api::force_json_fallback_requested()
            || ACTION_JSON_FALLBACK.with(|flag| *flag.borrow());
        let url = websocket_url(&base, &format!("/action/{ws_token}"));
        let ws = if use_json {
            WebSocket::new(&url)
        } else {
            WebSocket::new_with_str(&url, CBOR_WS_SUBPROTOCOL)
        };
        let Ok(ws) = ws else {
            return;
        };
        ws.set_binary_type(BinaryType::Arraybuffer);
        let store = *self;
        let opened = Rc::new(Cell::new(false));

        let ws_open = ws.clone();
        let pair = ws_pair.clone();
        let opened_open = opened.clone();
        let on_open = Closure::<dyn FnMut()>::new(move || {
            if ACTION_SOCKET_GENERATION.get() != generation {
                return;
            }
            opened_open.set(true);
            let use_cbor = ws_open.protocol() == CBOR_WS_SUBPROTOCOL;
            if cfg!(debug_assertions) {
                web_sys::console::log_1(
                    &format!(
                        "[wire] WS connect route=/action format={} subprotocol={}",
                        if use_cbor { "cbor" } else { "json" },
                        if use_cbor {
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
            let envelope = if let Some(text) = data.as_string() {
                if cfg!(debug_assertions) {
                    web_sys::console::log_1(
                        &format!("[wire] WS /action recv=json bytes={}", text.len()).into(),
                    );
                }
                serde_json::from_str::<ActionEnvelope>(&text).ok()
            } else if let Ok(buffer) = data.dyn_into::<ArrayBuffer>() {
                let bytes = Uint8Array::new(&buffer).to_vec();
                let use_cbor = ws_msg.protocol() == CBOR_WS_SUBPROTOCOL;
                let decoded = if use_cbor {
                    ciborium::from_reader::<ActionEnvelope, _>(bytes.as_slice()).ok()
                } else {
                    serde_json::from_slice::<ActionEnvelope>(&bytes)
                        .ok()
                        .or_else(|| {
                            ciborium::from_reader::<ActionEnvelope, _>(bytes.as_slice()).ok()
                        })
                };
                if cfg!(debug_assertions)
                    && let Some(envelope) = &decoded
                {
                    web_sys::console::log_1(
                        &format!(
                            "[wire] WS /action recv={} type={} bytes={}",
                            if use_cbor { "cbor" } else { "json-binary" },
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
        let opened_close = opened.clone();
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
            if !opened_close.get()
                && !crate::api::force_json_fallback_requested()
                && !ACTION_JSON_FALLBACK.with(|flag| *flag.borrow())
            {
                ACTION_JSON_FALLBACK.with(|flag| *flag.borrow_mut() = true);
                if cfg!(debug_assertions) {
                    web_sys::console::log_1(&JsValue::from_str(
                        "[wire] WS /action cbor handshake failed; falling back to json",
                    ));
                }
                Timeout::new(100, move || {
                    if ACTION_SOCKET_GENERATION.get() == generation
                        && !store_close
                            .data
                            .with_untracked(|data| data.state.token.is_empty())
                    {
                        store_close.connect_action_socket();
                    }
                })
                .forget();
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
                if let Ok(alarm) = serde_json::from_value::<Alarm>(envelope.data) {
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
                if let Ok(id) = serde_json::from_value::<String>(envelope.data) {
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
                if let Ok(device) = serde_json::from_value::<Device>(envelope.data) {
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
                if let Ok(id) = serde_json::from_value::<String>(envelope.data) {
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
                if let Ok(user) = serde_json::from_value::<UserInfo>(envelope.data) {
                    self.data.update(|data| data.state.user = user);
                    persist(*self);
                }
            }
            "webColors" => {
                if let Ok(colors) = serde_json::from_value::<UserColors>(envelope.data) {
                    self.data
                        .update(|data| data.state.web_colors = merge_web_colors(colors));
                    persist(*self);
                }
            }
            "timerAdd" | "timerUpdate" | "timerEdit" => {
                if let Ok(timer) = serde_json::from_value::<Timer>(envelope.data) {
                    self.upsert_timer(timer);
                }
            }
            "timerDelete" => {
                if let Ok(id) = serde_json::from_value::<String>(envelope.data) {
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
