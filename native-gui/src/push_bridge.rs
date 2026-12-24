use std::collections::VecDeque;
use std::sync::Mutex;

static PUSH_STATUS_JSON: Mutex<Option<String>> = Mutex::new(None);
static PUSH_SYNC_EVENTS: Mutex<VecDeque<(PushSyncEvent, String)>> = Mutex::new(VecDeque::new());

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PushSyncEvent {
    Updated,
    Unauthorized,
}

pub fn latest_push_status() -> Option<String> {
    PUSH_STATUS_JSON.lock().ok().and_then(|slot| slot.clone())
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn push_sync_event(event: PushSyncEvent, token: String) {
    if let Ok(mut queue) = PUSH_SYNC_EVENTS.lock() {
        if queue.len() >= 16 {
            queue.pop_front();
        }
        queue.push_back((event, token));
    }
}

pub fn take_push_sync_event() -> Option<(PushSyncEvent, String)> {
    PUSH_SYNC_EVENTS
        .lock()
        .ok()
        .and_then(|mut queue| queue.pop_front())
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn store_push_status(json: String) {
    if let Ok(mut slot) = PUSH_STATUS_JSON.lock() {
        *slot = Some(json);
    }
}

#[allow(unsafe_code)]
#[cfg(target_os = "android")]
mod android {
    use std::path::Path;
    use std::sync::OnceLock;

    use jni::JNIEnv;
    use jni::objects::{JClass, JString};
    use jni::sys::{jboolean, jstring};
    use serde_json::{Value, json};

    use untamo_core::api::ApiClient;
    use untamo_core::models::PushSubscriptionRequest;
    use untamo_core::{load_state, sync_engine};

    use super::{PushSyncEvent, push_sync_event, store_push_status};

    static PUSH_RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();

    fn runtime() -> &'static tokio::runtime::Runtime {
        PUSH_RUNTIME.get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .worker_threads(2)
                .thread_name("untamo-push-bridge")
                .build()
                .expect("failed to create push bridge runtime")
        })
    }

    fn jstring_to_string(env: &mut JNIEnv, value: &JString) -> Option<String> {
        env.get_string(value).ok().map(Into::into)
    }

    fn return_json(env: &mut JNIEnv, value: Value) -> jstring {
        match env.new_string(value.to_string()) {
            Ok(value) => value.into_raw(),
            Err(_) => std::ptr::null_mut(),
        }
    }

    fn return_text(env: &mut JNIEnv, value: String) -> jstring {
        match env.new_string(value) {
            Ok(value) => value.into_raw(),
            Err(_) => std::ptr::null_mut(),
        }
    }

    fn error_json(kind: &str, message: &str, retryable: bool) -> Value {
        json!({
            "status": "error",
            "kind": kind,
            "message": message,
            "retryable": retryable,
        })
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_untamo_app_PushNativeKt_nativeOnPushStatus(
        mut env: JNIEnv,
        _class: JClass,
        status: JString,
    ) {
        if let Some(status) = jstring_to_string(&mut env, &status) {
            store_push_status(status);
        }
    }

    async fn register_push(state_path: &str, fcm_token: &str) -> Value {
        let state = load_state(Path::new(state_path));
        if state.token.is_empty() {
            return error_json("session_expired", "Not signed in", false);
        }

        let mut api = ApiClient::new(state.address.clone());
        api.set_token(state.token.clone());
        let config = match api.push_config().await {
            Ok(config) => config,
            Err(error) if error.is_unauthorized() => {
                return error_json("session_expired", "Session expired", false);
            }
            Err(error) => {
                return error_json(
                    "error",
                    &format!("Could not check push configuration: {}", error.message),
                    true,
                );
            }
        };
        if !config.enabled {
            return error_json(
                "disabled",
                "Background sync is disabled on this server",
                false,
            );
        }
        if config.provider.as_deref() != Some("autopush") {
            return error_json("disabled", "Unsupported push provider", false);
        }

        let endpoint_base = config.endpoint_base.unwrap_or_default();
        let app_id = config.app_id.unwrap_or_default();
        let vapid_public_key = config.vapid_public_key.unwrap_or_default();
        if endpoint_base.trim().is_empty()
            || app_id.trim().is_empty()
            || vapid_public_key.trim().is_empty()
        {
            return error_json("disabled", "Push configuration is incomplete", false);
        }

        let registration = match untamo_core::push::bridge_register(
            &endpoint_base,
            &app_id,
            fcm_token,
            &vapid_public_key,
        )
        .await
        {
            Ok(registration) => registration,
            Err(error) => {
                return error_json(
                    "bridge",
                    &format!("Failed to register with push service: {error}"),
                    error.is_retryable(),
                );
            }
        };

        let request = PushSubscriptionRequest {
            provider: "autopush".to_owned(),
            transport: "fcm".to_owned(),
            endpoint: registration.endpoint.clone(),
            uaid: registration.uaid.clone(),
            channel_id: registration.channel_id.clone(),
        };
        if let Err(error) = api.register_push_subscription(&request).await {
            let _ = untamo_core::push::bridge_unregister(
                &endpoint_base,
                &app_id,
                &registration.uaid,
                &registration.secret,
            )
            .await;
            if error.is_unauthorized() {
                return error_json("session_expired", "Session expired", false);
            }
            return error_json(
                "backend",
                &format!("Failed to register push subscription: {}", error.message),
                error
                    .status
                    .is_none_or(|status| status >= 500 || status == 429),
            );
        }

        json!({
            "status": "ok",
            "registration": registration,
            "endpointBase": endpoint_base,
            "appId": app_id,
        })
    }

    async fn update_token(
        endpoint_base: &str,
        app_id: &str,
        uaid: &str,
        secret: &str,
        fcm_token: &str,
    ) -> Value {
        match untamo_core::push::bridge_update_token(endpoint_base, app_id, uaid, secret, fcm_token)
            .await
        {
            Ok(()) => json!({ "status": "ok" }),
            Err(error) if error.is_reregister() => json!({
                "status": "reregister",
                "message": error.to_string(),
            }),
            Err(error) => error_json("bridge", &error.to_string(), error.is_retryable()),
        }
    }

    async fn keepalive(endpoint_base: &str, app_id: &str, uaid: &str, secret: &str) -> Value {
        match untamo_core::push::bridge_keepalive(endpoint_base, app_id, uaid, secret).await {
            Ok(()) => json!({ "status": "ok" }),
            Err(error) if error.is_reregister() => json!({
                "status": "reregister",
                "message": error.to_string(),
            }),
            Err(error) => error_json("bridge", &error.to_string(), error.is_retryable()),
        }
    }

    async fn unregister_push(
        state_path: &str,
        endpoint_base: &str,
        app_id: &str,
        uaid: &str,
        secret: &str,
        delete_backend: bool,
    ) -> Value {
        let mut retryable = false;
        let mut messages = Vec::new();
        match untamo_core::push::bridge_unregister(endpoint_base, app_id, uaid, secret).await {
            Ok(()) => {}
            Err(error) if error.is_cleanup_done() => {}
            Err(error) => {
                if error.is_retryable() {
                    retryable = true;
                }
                messages.push(error.to_string());
            }
        }

        if delete_backend {
            let state = load_state(Path::new(state_path));
            if !state.token.is_empty() {
                let mut api = ApiClient::new(state.address);
                api.set_token(state.token);
                if let Err(error) = api.delete_push_subscription().await
                    && !error.is_unauthorized()
                {
                    if error
                        .status
                        .is_none_or(|status| status >= 500 || status == 429)
                    {
                        retryable = true;
                    }
                    messages.push(error.message);
                }
            }
        }

        if retryable {
            json!({
                "status": "retry",
                "message": messages.join("; "),
            })
        } else {
            json!({ "status": "ok" })
        }
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_untamo_app_PushNativeKt_nativeRegisterPush(
        mut env: JNIEnv,
        _class: JClass,
        state_path: JString,
        fcm_token: JString,
    ) -> jstring {
        let (Some(state_path), Some(fcm_token)) = (
            jstring_to_string(&mut env, &state_path),
            jstring_to_string(&mut env, &fcm_token),
        ) else {
            return return_json(
                &mut env,
                error_json("input", "Invalid registration input", false),
            );
        };
        let result = runtime().block_on(register_push(&state_path, &fcm_token));
        return_json(&mut env, result)
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_untamo_app_PushNativeKt_nativeUpdateToken(
        mut env: JNIEnv,
        _class: JClass,
        endpoint_base: JString,
        app_id: JString,
        uaid: JString,
        secret: JString,
        fcm_token: JString,
    ) -> jstring {
        let values = [
            jstring_to_string(&mut env, &endpoint_base),
            jstring_to_string(&mut env, &app_id),
            jstring_to_string(&mut env, &uaid),
            jstring_to_string(&mut env, &secret),
            jstring_to_string(&mut env, &fcm_token),
        ];
        let [
            Some(endpoint_base),
            Some(app_id),
            Some(uaid),
            Some(secret),
            Some(fcm_token),
        ] = values
        else {
            return return_json(
                &mut env,
                error_json("input", "Invalid token update input", false),
            );
        };
        let result = runtime().block_on(update_token(
            &endpoint_base,
            &app_id,
            &uaid,
            &secret,
            &fcm_token,
        ));
        return_json(&mut env, result)
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_untamo_app_PushNativeKt_nativeKeepalive(
        mut env: JNIEnv,
        _class: JClass,
        endpoint_base: JString,
        app_id: JString,
        uaid: JString,
        secret: JString,
    ) -> jstring {
        let values = [
            jstring_to_string(&mut env, &endpoint_base),
            jstring_to_string(&mut env, &app_id),
            jstring_to_string(&mut env, &uaid),
            jstring_to_string(&mut env, &secret),
        ];
        let [Some(endpoint_base), Some(app_id), Some(uaid), Some(secret)] = values else {
            return return_json(
                &mut env,
                error_json("input", "Invalid keepalive input", false),
            );
        };
        let result = runtime().block_on(keepalive(&endpoint_base, &app_id, &uaid, &secret));
        return_json(&mut env, result)
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_untamo_app_PushNativeKt_nativeUnregisterPush(
        mut env: JNIEnv,
        _class: JClass,
        state_path: JString,
        endpoint_base: JString,
        app_id: JString,
        uaid: JString,
        secret: JString,
        delete_backend: jboolean,
    ) -> jstring {
        let values = [
            jstring_to_string(&mut env, &state_path),
            jstring_to_string(&mut env, &endpoint_base),
            jstring_to_string(&mut env, &app_id),
            jstring_to_string(&mut env, &uaid),
            jstring_to_string(&mut env, &secret),
        ];
        let [
            Some(state_path),
            Some(endpoint_base),
            Some(app_id),
            Some(uaid),
            Some(secret),
        ] = values
        else {
            return return_json(
                &mut env,
                error_json("input", "Invalid unregister input", false),
            );
        };
        let result = runtime().block_on(unregister_push(
            &state_path,
            &endpoint_base,
            &app_id,
            &uaid,
            &secret,
            delete_backend != 0,
        ));
        return_json(&mut env, result)
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_untamo_app_AlarmNativeKt_nativeApplyAlarmAction(
        mut env: JNIEnv,
        _class: JClass,
        state_path: JString,
        action: JString,
        alarm_id: JString,
    ) -> jstring {
        let Some(state_path) = jstring_to_string(&mut env, &state_path) else {
            return return_json(&mut env, error_json("input", "Invalid action input", false));
        };
        let Some(action) = jstring_to_string(&mut env, &action) else {
            return return_json(&mut env, error_json("input", "Invalid action input", false));
        };
        let Some(alarm_id) = jstring_to_string(&mut env, &alarm_id) else {
            return return_json(&mut env, error_json("input", "Invalid action input", false));
        };
        let Some(action) = sync_engine::AlarmActionKind::parse(&action) else {
            return return_json(&mut env, error_json("input", "Unknown alarm action", false));
        };
        let outcome = sync_engine::apply_alarm_notification_action_local(
            Path::new(&state_path),
            action,
            &alarm_id,
        );
        return_text(&mut env, outcome.to_json())
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_untamo_app_AlarmNativeKt_nativeCompleteTimerReminder(
        mut env: JNIEnv,
        _class: JClass,
        state_path: JString,
        timer_id: JString,
    ) -> jstring {
        let Some(state_path) = jstring_to_string(&mut env, &state_path) else {
            return return_json(
                &mut env,
                error_json("input", "Invalid reminder input", false),
            );
        };
        let Some(timer_id) = jstring_to_string(&mut env, &timer_id) else {
            return return_json(
                &mut env,
                error_json("input", "Invalid reminder input", false),
            );
        };
        let outcome = sync_engine::complete_timer_reminder_local(Path::new(&state_path), &timer_id);
        return_text(&mut env, outcome.to_json())
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_untamo_app_AlarmNativeKt_nativeTakeDueReminders(
        mut env: JNIEnv,
        _class: JClass,
        state_path: JString,
    ) -> jstring {
        let Some(state_path) = jstring_to_string(&mut env, &state_path) else {
            return return_json(
                &mut env,
                error_json("input", "Invalid reminder input", false),
            );
        };
        let reminders = sync_engine::complete_due_timer_reminders_local(
            Path::new(&state_path),
            chrono::Local::now().timestamp_millis(),
        );
        let items: Vec<Value> = reminders
            .into_iter()
            .map(|reminder| {
                json!({
                    "id": reminder.id,
                    "title": reminder.title,
                    "dueAt": reminder.due_at,
                })
            })
            .collect();
        return_text(&mut env, json!({ "reminders": items }).to_string())
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_untamo_app_PushNativeKt_nativeSyncBaseline(
        mut env: JNIEnv,
        _class: JClass,
        state_path: JString,
    ) -> jstring {
        let Some(state_path) = jstring_to_string(&mut env, &state_path) else {
            return return_json(&mut env, error_json("input", "Invalid sync input", true));
        };
        let path = Path::new(&state_path);
        let used_token = load_state(path).token;
        let outcome = runtime().block_on(sync_engine::sync_baseline(path));
        match &outcome {
            sync_engine::BaselineSyncOutcome::Updated { .. } => {
                push_sync_event(PushSyncEvent::Updated, used_token);
            }
            sync_engine::BaselineSyncOutcome::Unauthorized => {
                push_sync_event(PushSyncEvent::Unauthorized, used_token);
            }
            _ => {}
        }
        return_text(&mut env, outcome.to_json())
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_untamo_app_PushNativeKt_nativeSyncFromPush(
        mut env: JNIEnv,
        _class: JClass,
        state_path: JString,
    ) -> jstring {
        let Some(state_path) = jstring_to_string(&mut env, &state_path) else {
            return return_json(&mut env, error_json("input", "Invalid sync input", true));
        };
        let path = Path::new(&state_path);
        let used_token = load_state(path).token;
        let outcome = runtime().block_on(sync_engine::sync_from_push(path));
        match &outcome {
            sync_engine::SyncOutcome::Updated { .. } => {
                push_sync_event(PushSyncEvent::Updated, used_token);
            }
            sync_engine::SyncOutcome::Unauthorized => {
                push_sync_event(PushSyncEvent::Unauthorized, used_token);
            }
            sync_engine::SyncOutcome::Error { .. } => {}
        }
        return_text(&mut env, outcome.to_json())
    }

    #[allow(dead_code)]
    fn _assert_event_enum_used(_: PushSyncEvent) {}
}
