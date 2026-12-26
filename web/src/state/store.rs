use gloo_timers::callback::{Interval, Timeout};
use leptos::prelude::*;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::spawn_local;
use web_sys::window;

use untamo_core::models::*;

use crate::api::WebClient;

use super::alarms::clear_rung_history;
use super::audio::{audio_db_clear, stop_audio};
use super::runtime::{
    ACTION_JSON_FALLBACK, bump_session_generation, session_generation, session_is_current,
};
use super::storage::{apply_theme, load_state, persist, resolve_light};
use super::types::{
    AppData, Modal, Route, StopwatchState, Store, TimerEditorState, Toast, ToastKind, WebPushState,
};
use super::util::{
    clear_session_fields, default_editor, now_ms, route_requires_session, validate_server_url,
    websocket_base,
};
use super::web_push::{
    apply_cached_push_update, secure_notifications, service_worker_container,
    spawn_browser_notification, worker_message,
};

impl Store {
    pub fn new() -> Self {
        let state = load_state();
        apply_theme(&state);
        let route = window()
            .and_then(|w| w.location().pathname().ok())
            .map(|path| Route::from_path(&path))
            .unwrap_or(Route::Login);
        let session_status = if state.token.is_empty() {
            SessionStatus::NotValid
        } else {
            SessionStatus::Validating
        };
        let editor = default_editor(&state);
        let mut timer_editor = TimerEditorState::default();
        timer_editor.init_devices(state.current_device.as_deref());
        let data = RwSignal::new(AppData {
            state,
            stopwatch: StopwatchState::default(),
            timer_editor,
            session_status,
            toasts: Vec::new(),
            editor,
            #[cfg(feature = "admin")]
            admin_token: String::new(),
            #[cfg(feature = "admin")]
            admin_expire: 0,
            #[cfg(feature = "admin")]
            admin_users: Vec::new(),
            #[cfg(feature = "admin")]
            admin_quotas: QuotaSettings::default(),
            #[cfg(feature = "admin")]
            owner_config: None,
            audio_tracks: Vec::new(),
            ringing_alarm: None,
            finished_timers: Vec::new(),
            now: now_ms(),
            toast_seq: 0,
            web_push_state: WebPushState::Unknown,
        });
        let store = Self {
            data,
            fast_now: RwSignal::new(now_ms()),
            route: RwSignal::new(route),
            modal: RwSignal::new(None),
            alarm_pop_open: RwSignal::new(false),
        };
        store.start();
        store
    }

    pub fn client(&self) -> WebClient {
        let (base, token) = self
            .data
            .with_untracked(|data| (data.state.address.clone(), data.state.token.clone()));
        #[cfg(feature = "admin")]
        let admin_token = self.data.with_untracked(|data| data.admin_token.clone());
        WebClient {
            base,
            token,
            #[cfg(feature = "admin")]
            admin_token,
        }
    }

    fn start(&self) {
        let store = *self;
        spawn_local(async move {
            store.boot_async().await;
        });
        let tick_store = *self;
        Interval::new(1000, move || {
            tick_store.tick();
        })
        .forget();
        let fast_store = *self;
        Interval::new(33, move || {
            fast_store.fast_tick();
        })
        .forget();
        let resize_store = *self;
        if let Some(window) = window() {
            let callback = Closure::<dyn FnMut()>::new(move || {
                resize_store.data.update(|data| data.now = now_ms());
            });
            let _ = window
                .add_event_listener_with_callback("resize", callback.as_ref().unchecked_ref());
            callback.forget();
            if let Some(container) = service_worker_container() {
                let listener_store = *self;
                let listener = Closure::<dyn FnMut(web_sys::MessageEvent)>::new(
                    move |event: web_sys::MessageEvent| {
                        let data = event.data();
                        let kind = js_sys::Reflect::get(&data, &JsValue::from_str("type"))
                            .ok()
                            .and_then(|value| value.as_string());
                        if kind.as_deref() == Some("untamo-push-sync") {
                            listener_store.background_refresh_force();
                        } else if kind.as_deref() == Some("untamo-push-subscription-change") {
                            listener_store.check_web_push_status();
                        }
                    },
                );
                let _ = container
                    .add_event_listener_with_callback("message", listener.as_ref().unchecked_ref());
                listener.forget();
                let controller_store = *self;
                let controller_change = Closure::<dyn FnMut()>::new(move || {
                    controller_store.update_web_push_auth();
                    controller_store.check_web_push_status();
                });
                let _ = container.add_event_listener_with_callback(
                    "controllerchange",
                    controller_change.as_ref().unchecked_ref(),
                );
                controller_change.forget();
            }
            for event_name in ["online", "focus"] {
                let refresh_store = *self;
                let refresh = Closure::<dyn FnMut()>::new(move || {
                    refresh_store.background_refresh_now();
                });
                let _ = window
                    .add_event_listener_with_callback(event_name, refresh.as_ref().unchecked_ref());
                refresh.forget();
            }
            let visibility_store = *self;
            let visibility = Closure::<dyn FnMut()>::new(move || {
                let visible = web_sys::window()
                    .and_then(|win| win.document())
                    .is_some_and(|document| !document.hidden());
                if visible {
                    visibility_store.background_refresh_now();
                }
            });
            let _ = window.add_event_listener_with_callback(
                "visibilitychange",
                visibility.as_ref().unchecked_ref(),
            );
            visibility.forget();
            if let Ok(Some(query)) = window.match_media("(prefers-color-scheme: dark)") {
                let media_store = *self;
                let listener = Closure::<dyn FnMut()>::new(move || {
                    let is_system = media_store
                        .data
                        .with_untracked(|data| data.state.color_mode == ColorMode::System);
                    if is_system {
                        media_store.data.update(|data| {
                            data.state.is_light = resolve_light(&ColorMode::System);
                        });
                        persist(media_store);
                    }
                });
                let _ = query
                    .add_event_listener_with_callback("change", listener.as_ref().unchecked_ref());
                listener.forget();
            }
        }
        self.update_web_push_auth();
        self.check_web_push_status();
    }

    async fn boot_async(&self) {
        let generation = session_generation();
        if self.data.with_untracked(|data| data.state.token.is_empty()) {
            self.data
                .update(|data| data.session_status = SessionStatus::NotValid);
            if matches!(
                self.route.get_untracked(),
                Route::Alarms | Route::Stopwatch | Route::Timers
            ) {
                self.navigate(Route::Login);
            }
            return;
        }
        apply_cached_push_update(*self).await;
        if !session_is_current(generation) {
            return;
        }
        let client = self.client();
        let result = client.is_session_valid().await;
        if !session_is_current(generation) {
            return;
        }
        match result {
            Ok(_) => {
                self.data
                    .update(|data| data.session_status = SessionStatus::Valid);
                if !self.refresh_data_inner(true, generation).await
                    || !session_is_current(generation)
                {
                    return;
                }
                if matches!(self.route.get_untracked(), Route::Login | Route::Register) {
                    let has_device = self.data.with_untracked(|data| {
                        !data.state.devices.is_empty() && data.state.current_device.is_some()
                    });
                    self.navigate(if has_device {
                        Route::Alarms
                    } else {
                        Route::Welcome
                    });
                }
                self.connect_action_socket();
                self.update_web_push_auth();
            }
            Err(error) if error.is_unauthorized() => {
                self.clear_session();
                self.toast(ToastKind::Error, "Session", "Session invalid.");
                self.navigate(Route::Login);
            }
            Err(_) => {
                self.data
                    .update(|data| data.session_status = SessionStatus::NotValid);
                self.toast(ToastKind::Warning, "Session", "Can not contact server.");
                self.navigate(Route::Login);
            }
        }
    }

    pub fn navigate(&self, route: Route) {
        self.alarm_pop_open.set(false);
        if let Some(window) = window()
            && let Ok(history) = window.history()
        {
            let _ =
                history.push_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(route.path()));
        }
        self.route.set(route);
        if let Some(window) = window() {
            window.scroll_to_with_x_and_y(0.0, 0.0);
        }
    }

    pub fn open_modal(&self, modal: Modal) {
        self.alarm_pop_open.set(false);
        self.modal.set(Some(modal));
    }

    pub fn close_modal(&self) {
        self.modal.set(None);
    }

    pub fn toast(&self, kind: ToastKind, title: impl Into<String>, description: impl Into<String>) {
        let title = title.into();
        let description = description.into();
        let (notification_type, address) = self
            .data
            .with_untracked(|data| (data.state.notification_type, data.state.address.clone()));
        if notification_type == NotificationType::None {
            return;
        }
        let secure = secure_notifications(&address);
        let wants_desktop = matches!(
            notification_type,
            NotificationType::Desktop | NotificationType::Both
        );
        let wants_toast = matches!(
            notification_type,
            NotificationType::Toast | NotificationType::Both
        );
        if secure && wants_desktop {
            spawn_browser_notification(title.clone(), description.clone());
        }
        if !secure || wants_toast {
            let mut id = 0u64;
            self.data.update(|data| {
                data.toast_seq += 1;
                id = data.toast_seq;
            });
            let toast = Toast {
                id,
                kind,
                title,
                description,
            };
            self.data.update(|data| data.toasts.push(toast));
            let store = *self;
            Timeout::new(3500, move || {
                store
                    .data
                    .update(|data| data.toasts.retain(|toast| toast.id != id));
            })
            .forget();
        }
    }

    pub fn dismiss_toast(&self, id: u64) {
        self.data
            .update(|data| data.toasts.retain(|toast| toast.id != id));
    }

    pub(super) fn reset_account_state(&self) {
        bump_session_generation();
        self.modal.set(None);
        self.alarm_pop_open.set(false);
        self.disconnect_action_socket();
        ACTION_JSON_FALLBACK.with(|flag| *flag.borrow_mut() = false);
        clear_rung_history();
        worker_message("untamo-signout", None, None);
        stop_audio();
        spawn_local(async {
            let _ = audio_db_clear().await;
        });
        self.data.update(clear_session_fields);
        persist(*self);
    }

    pub(super) fn apply_server_address(&self, address: String) -> Result<(), String> {
        let address = validate_server_url(&address)?;
        let current = self.data.with_untracked(|data| data.state.address.clone());
        if current == address {
            return Ok(());
        }
        self.reset_account_state();
        let ws = websocket_base(&address);
        self.data.update(|data| {
            data.state.address = address.clone();
            data.state.ws_address = ws.clone();
            data.state.ws_action = format!("{ws}/action");
            data.state.ws_register = format!("{ws}/register-check");
        });
        persist(*self);
        self.update_web_push_auth();
        if route_requires_session(self.route.get_untracked()) {
            self.navigate(Route::Login);
        }
        Ok(())
    }

    pub fn set_address(&self, address: String) -> bool {
        match self.apply_server_address(address) {
            Ok(()) => true,
            Err(error) => {
                self.toast(ToastKind::Error, "Server", error);
                false
            }
        }
    }
}
