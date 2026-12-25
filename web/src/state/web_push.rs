use js_sys::Uint8Array;
use leptos::prelude::*;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::window;

use untamo_core::models::*;

use super::runtime::{session_generation, session_is_current};
use super::types::{Store, ToastKind, WebPushState};

pub(super) fn service_worker_container() -> Option<web_sys::ServiceWorkerContainer> {
    let win = web_sys::window()?;
    let navigator = win.navigator();
    if !js_sys::Reflect::has(&navigator, &JsValue::from_str("serviceWorker")).unwrap_or(false) {
        return None;
    }
    Some(web_sys::Navigator::service_worker(&navigator))
}

fn web_push_supported() -> bool {
    let Some(win) = web_sys::window() else {
        return false;
    };
    js_sys::Reflect::has(&win, &JsValue::from_str("PushManager")).unwrap_or(false)
        && service_worker_container().is_some()
}

fn post_worker_message(message: &JsValue) {
    let Some(container) = service_worker_container() else {
        return;
    };
    let Ok(ready) = container.ready() else {
        return;
    };
    let message = message.clone();
    spawn_local(async move {
        let Ok(value) = JsFuture::from(ready).await else {
            return;
        };
        let Ok(registration) = value.dyn_into::<web_sys::ServiceWorkerRegistration>() else {
            return;
        };
        if let Some(worker) = registration
            .active()
            .or_else(|| registration.waiting())
            .or_else(|| registration.installing())
        {
            let _ = worker.post_message(&message);
        }
    });
}

pub(super) fn worker_message(kind: &str, address: Option<&str>, token: Option<&str>) {
    let message = js_sys::Object::new();
    let _ = js_sys::Reflect::set(
        &message,
        &JsValue::from_str("type"),
        &JsValue::from_str(kind),
    );
    if let Some(address) = address {
        let _ = js_sys::Reflect::set(
            &message,
            &JsValue::from_str("address"),
            &JsValue::from_str(address),
        );
    }
    if let Some(token) = token {
        let _ = js_sys::Reflect::set(
            &message,
            &JsValue::from_str("token"),
            &JsValue::from_str(token),
        );
    }
    post_worker_message(&message.into());
}

pub(super) fn secure_notifications(address: &str) -> bool {
    address.trim().starts_with("https://")
}

pub(super) fn spawn_browser_notification(title: String, description: String) {
    use wasm_bindgen::JsValue;
    use web_sys::{Notification, NotificationOptions, NotificationPermission};

    let options = NotificationOptions::new();
    options.set_body(&description);
    options.set_icon("/logo.svg");
    match Notification::permission() {
        NotificationPermission::Granted => {
            let _ = Notification::new_with_options(&title, &options);
        }
        NotificationPermission::Denied => {}
        NotificationPermission::Default => {
            if let Ok(promise) = Notification::request_permission() {
                spawn_local(async move {
                    let granted = wasm_bindgen_futures::JsFuture::from(promise)
                        .await
                        .ok()
                        .and_then(|value| value.as_string())
                        .is_some_and(|value| value == "granted");
                    if granted {
                        let _ = Notification::new_with_options(&title, &options);
                    }
                });
            }
        }
        _ => {}
    }
    let _ = JsValue::NULL;
}

impl Store {
    pub fn update_web_push_auth(&self) {
        let (address, token) = self
            .data
            .with_untracked(|data| (data.state.address.clone(), data.state.token.clone()));
        if token.is_empty() {
            worker_message("untamo-signout", None, None);
        } else {
            worker_message("untamo-auth", Some(&address), Some(&token));
        }
    }

    pub fn check_web_push_status(&self) {
        let store = *self;
        if matches!(
            store
                .data
                .with_untracked(|data| data.web_push_state.clone()),
            WebPushState::Enabling
        ) {
            return;
        }
        if store
            .data
            .with_untracked(|data| data.state.token.is_empty())
        {
            store
                .data
                .update(|data| data.web_push_state = WebPushState::Unknown);
            return;
        }
        let generation = session_generation();
        spawn_local(async move {
            if !web_push_supported() {
                if session_is_current(generation) {
                    store
                        .data
                        .update(|data| data.web_push_state = WebPushState::Unsupported);
                }
                return;
            }
            let Some(container) = service_worker_container() else {
                if session_is_current(generation) {
                    store
                        .data
                        .update(|data| data.web_push_state = WebPushState::Unsupported);
                }
                return;
            };
            let Ok(ready) = container.ready() else {
                if session_is_current(generation) {
                    store
                        .data
                        .update(|data| data.web_push_state = WebPushState::Unsupported);
                }
                return;
            };
            let Ok(value) = JsFuture::from(ready).await else {
                if session_is_current(generation) {
                    store
                        .data
                        .update(|data| data.web_push_state = WebPushState::Unsupported);
                }
                return;
            };
            if !session_is_current(generation) {
                return;
            }
            let Ok(registration) = value.dyn_into::<web_sys::ServiceWorkerRegistration>() else {
                if session_is_current(generation) {
                    store
                        .data
                        .update(|data| data.web_push_state = WebPushState::Unsupported);
                }
                return;
            };
            let Ok(manager) = registration.push_manager() else {
                if session_is_current(generation) {
                    store
                        .data
                        .update(|data| data.web_push_state = WebPushState::Unsupported);
                }
                return;
            };
            let Ok(promise) = manager.get_subscription() else {
                if session_is_current(generation) {
                    store
                        .data
                        .update(|data| data.web_push_state = WebPushState::Unsupported);
                }
                return;
            };
            let Ok(existing) = JsFuture::from(promise).await else {
                if session_is_current(generation) {
                    store
                        .data
                        .update(|data| data.web_push_state = WebPushState::Unsupported);
                }
                return;
            };
            if !session_is_current(generation) {
                return;
            }
            let has_subscription = !existing.is_null() && !existing.is_undefined();
            if !has_subscription {
                store
                    .data
                    .update(|data| data.web_push_state = WebPushState::Off);
                return;
            }
            store.update_web_push_auth();
            match register_existing_push_subscription(store, existing, generation).await {
                Ok(()) if session_is_current(generation) => {
                    store
                        .data
                        .update(|data| data.web_push_state = WebPushState::On);
                }
                Err(WebPushEnableError::Unavailable) if session_is_current(generation) => {
                    store
                        .data
                        .update(|data| data.web_push_state = WebPushState::Unavailable);
                }
                Err(WebPushEnableError::Message(message)) if session_is_current(generation) => {
                    store
                        .data
                        .update(|data| data.web_push_state = WebPushState::Error(message));
                }
                _ => {}
            }
        });
    }

    pub fn enable_web_push(&self) {
        let store = *self;
        if matches!(
            store
                .data
                .with_untracked(|data| data.web_push_state.clone()),
            WebPushState::Enabling
        ) {
            return;
        }
        store
            .data
            .update(|data| data.web_push_state = WebPushState::Enabling);
        let permission_promise = if web_push_supported()
            && web_sys::Notification::permission() == web_sys::NotificationPermission::Default
        {
            web_sys::Notification::request_permission().ok()
        } else {
            None
        };
        let generation = session_generation();
        spawn_local(async move {
            match enable_web_push_async(store, permission_promise, generation).await {
                Ok(()) => {
                    if !session_is_current(generation) {
                        return;
                    }
                    store
                        .data
                        .update(|data| data.web_push_state = WebPushState::On);
                    store.update_web_push_auth();
                    store.toast(
                        ToastKind::Success,
                        "Background sync",
                        "Background sync enabled",
                    );
                }
                Err(WebPushEnableError::Stale) => {}
                Err(error) => {
                    if !session_is_current(generation) {
                        return;
                    }
                    let (state, message) = match error {
                        WebPushEnableError::Unavailable => (
                            WebPushState::Unavailable,
                            "Server push is not configured".to_owned(),
                        ),
                        WebPushEnableError::Message(message) => {
                            (WebPushState::Error(message.clone()), message)
                        }
                        WebPushEnableError::Stale => return,
                    };
                    store.data.update(|data| data.web_push_state = state);
                    store.toast(
                        ToastKind::Error,
                        "Background sync",
                        if message.is_empty() {
                            "Could not enable background sync".to_owned()
                        } else {
                            message
                        },
                    );
                }
            }
        });
    }

    pub fn disable_web_push(&self) {
        let store = *self;
        if matches!(
            store
                .data
                .with_untracked(|data| data.web_push_state.clone()),
            WebPushState::Enabling
        ) {
            return;
        }
        let generation = session_generation();
        spawn_local(async move {
            let client = store.client();
            let _ = client.delete_push_subscription().await;
            if let Some(container) = service_worker_container()
                && let Ok(ready) = container.ready()
                && let Ok(value) = JsFuture::from(ready).await
                && let Ok(registration) = value.dyn_into::<web_sys::ServiceWorkerRegistration>()
                && let Ok(manager) = registration.push_manager()
                && let Ok(promise) = manager.get_subscription()
                && let Ok(existing) = JsFuture::from(promise).await
                && !existing.is_null()
                && !existing.is_undefined()
                && let Ok(subscription) = existing.dyn_into::<web_sys::PushSubscription>()
                && let Ok(unsubscribe) = subscription.unsubscribe()
            {
                let _ = JsFuture::from(unsubscribe).await;
            }
            if !session_is_current(generation) {
                return;
            }
            worker_message("untamo-signout", None, None);
            store
                .data
                .update(|data| data.web_push_state = WebPushState::Off);
            store.toast(
                ToastKind::Info,
                "Background sync",
                "Background sync disabled",
            );
        });
    }
}

pub(super) async fn apply_cached_push_update(store: Store) {
    let Some(win) = window() else {
        return;
    };
    let Ok(caches) = win.caches() else {
        return;
    };
    let open = caches.open("untamo-runtime-v1");
    let Ok(cache_value) = JsFuture::from(open).await else {
        return;
    };
    let Ok(cache) = cache_value.dyn_into::<web_sys::Cache>() else {
        return;
    };
    let match_promise = cache.match_with_str("/__untamo_update");
    let Ok(response_value) = JsFuture::from(match_promise).await else {
        return;
    };
    if response_value.is_null() || response_value.is_undefined() {
        return;
    }
    let Ok(response) = response_value.dyn_into::<web_sys::Response>() else {
        return;
    };
    let Ok(json_promise) = response.json() else {
        return;
    };
    let Ok(json_value) = JsFuture::from(json_promise).await else {
        return;
    };
    let Ok(text) = js_sys::JSON::stringify(&json_value) else {
        return;
    };
    let Some(text) = text.as_string() else {
        return;
    };
    let Ok(payload) = serde_json::from_str::<serde_json::Value>(&text) else {
        return;
    };
    let stored_token = payload
        .get("token")
        .and_then(|value| value.as_str())
        .unwrap_or_default();
    let current_token = store.data.with_untracked(|data| data.state.token.clone());
    if stored_token.is_empty() || stored_token != current_token {
        return;
    }
    let Some(update_value) = payload.get("update").cloned() else {
        return;
    };
    let Ok(update) = serde_json::from_value::<UpdateResponse>(update_value) else {
        return;
    };
    store.update_state(update);
    let delete = cache.delete_with_str("/__untamo_update");
    let _ = JsFuture::from(delete).await;
}

enum WebPushEnableError {
    Unavailable,
    Message(String),
    Stale,
}

impl From<String> for WebPushEnableError {
    fn from(message: String) -> Self {
        Self::Message(message)
    }
}

fn push_subscription_request(
    subscription: &web_sys::PushSubscription,
) -> Result<PushSubscriptionRequest, WebPushEnableError> {
    let endpoint = subscription.endpoint();
    if endpoint.is_empty() {
        return Err("Browser returned an empty push endpoint".to_owned().into());
    }
    Ok(PushSubscriptionRequest {
        provider: "webpush".to_owned(),
        transport: "webpush".to_owned(),
        endpoint,
        uaid: String::new(),
        channel_id: String::new(),
    })
}

async fn register_existing_push_subscription(
    store: Store,
    existing: JsValue,
    generation: u64,
) -> Result<(), WebPushEnableError> {
    let client = store.client();
    if client.token.is_empty() {
        return Err(WebPushEnableError::Unavailable);
    }
    let config = client.push_config().await.map_err(|error| error.message)?;
    if !session_is_current(generation) {
        return Err(WebPushEnableError::Stale);
    }
    if !config.enabled {
        return Err(WebPushEnableError::Unavailable);
    }
    let subscription = existing
        .dyn_into::<web_sys::PushSubscription>()
        .map_err(|_| "Browser returned an invalid push subscription".to_owned())?;
    let request = push_subscription_request(&subscription)?;
    client
        .register_push_subscription(&request)
        .await
        .map_err(|error| error.message)?;
    if !session_is_current(generation) {
        return Err(WebPushEnableError::Stale);
    }
    Ok(())
}

async fn enable_web_push_async(
    store: Store,
    permission_promise: Option<js_sys::Promise>,
    generation: u64,
) -> Result<(), WebPushEnableError> {
    use base64::Engine as _;
    if !web_push_supported() {
        return Err("Push is not supported in this browser".to_owned().into());
    }
    if let Some(promise) = permission_promise {
        JsFuture::from(promise)
            .await
            .map_err(|error| crate::api::js_error(&error))?;
    }
    if !session_is_current(generation) {
        return Err(WebPushEnableError::Stale);
    }
    let permission = web_sys::Notification::permission();
    if permission != web_sys::NotificationPermission::Granted {
        return Err("Notification permission was denied".to_owned().into());
    }

    let client = store.client();
    let config = client.push_config().await.map_err(|error| error.message)?;
    if !session_is_current(generation) {
        return Err(WebPushEnableError::Stale);
    }
    if !config.enabled {
        return Err(WebPushEnableError::Unavailable);
    }
    let Some(vapid_public_key) = config.vapid_public_key else {
        return Err("Server push has no VAPID public key".to_owned().into());
    };

    let container =
        service_worker_container().ok_or_else(|| "Service workers are unavailable".to_owned())?;
    let ready = container
        .ready()
        .map_err(|error| crate::api::js_error(&error))?;
    let value = JsFuture::from(ready)
        .await
        .map_err(|error| crate::api::js_error(&error))?;
    if !session_is_current(generation) {
        return Err(WebPushEnableError::Stale);
    }
    let registration = value
        .dyn_into::<web_sys::ServiceWorkerRegistration>()
        .map_err(|_| "Service worker registration is unavailable".to_owned())?;
    let manager = registration
        .push_manager()
        .map_err(|error| crate::api::js_error(&error))?;
    let existing_promise = manager
        .get_subscription()
        .map_err(|error| crate::api::js_error(&error))?;
    let existing = JsFuture::from(existing_promise)
        .await
        .map_err(|error| crate::api::js_error(&error))?;
    if !session_is_current(generation) {
        return Err(WebPushEnableError::Stale);
    }
    let subscription = if !existing.is_null() && !existing.is_undefined() {
        existing
            .dyn_into::<web_sys::PushSubscription>()
            .map_err(|_| "Browser returned an invalid push subscription".to_owned())?
    } else {
        let key_bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(vapid_public_key.trim().trim_end_matches('='))
            .map_err(|_| "Server VAPID public key is invalid".to_owned())?;
        let key = Uint8Array::from(key_bytes.as_slice());
        let options = web_sys::PushSubscriptionOptionsInit::new();
        options.set_user_visible_only(true);
        options.set_application_server_key_opt_u8_array(Some(&key));
        let promise = manager
            .subscribe_with_options(&options)
            .map_err(|error| crate::api::js_error(&error))?;
        let value = JsFuture::from(promise)
            .await
            .map_err(|error| crate::api::js_error(&error))?;
        if !session_is_current(generation) {
            return Err(WebPushEnableError::Stale);
        }
        value
            .dyn_into::<web_sys::PushSubscription>()
            .map_err(|_| "Browser returned an invalid push subscription".to_owned())?
    };
    let request = push_subscription_request(&subscription)?;
    client
        .register_push_subscription(&request)
        .await
        .map_err(|error| error.message)?;
    if !session_is_current(generation) {
        return Err(WebPushEnableError::Stale);
    }
    Ok(())
}
