use chrono::{Local, TimeZone};
use leptos::prelude::*;
use untamo_core::models::{
    Alarm, AlarmCases, AudioFormat, ColorMode, SessionStatus, UpdateResponse, default_web_colors,
};
use wasm_bindgen_test::wasm_bindgen_test;

use super::alarms::{clear_rung_history, mark_rung, next_due_ms, was_rung};
use super::audio::{audio_db_clear, cache_audio_bytes, cached_audio_bytes};
use super::runtime::{bump_session_generation, session_generation, session_is_current};
use super::storage::{decode_envelope, encode_envelope, load_state, storage};
use super::types::{
    AppData, Route, StopwatchState, Store, StoredEnvelope, TimerEditorState, WebPushState, WebState,
};
use super::util::{
    clear_session_fields, default_editor, route_requires_session, validate_server_url,
};

fn test_app_data() -> AppData {
    let state = WebState::default();
    let editor = default_editor(&state);
    AppData {
        state,
        stopwatch: StopwatchState::default(),
        timer_editor: TimerEditorState::default(),
        session_status: SessionStatus::Validating,
        toasts: Vec::new(),
        editor,
        #[cfg(feature = "admin")]
        admin_token: String::new(),
        #[cfg(feature = "admin")]
        admin_expire: 0,
        #[cfg(feature = "admin")]
        admin_users: Vec::new(),
        #[cfg(feature = "admin")]
        admin_quotas: untamo_core::models::QuotaSettings::default(),
        #[cfg(feature = "admin")]
        owner_config: None,
        audio_tracks: Vec::new(),
        ringing_alarm: None,
        finished_timers: Vec::new(),
        now: 0,
        toast_seq: 0,
        web_push_state: WebPushState::Unknown,
    }
}

fn test_store() -> Store {
    Store {
        data: RwSignal::new(test_app_data()),
        fast_now: RwSignal::new(0),
        route: RwSignal::new(Route::Login),
        modal: RwSignal::new(None),
        alarm_pop_open: RwSignal::new(false),
    }
}

#[wasm_bindgen_test]
fn local_storage_state_roundtrips_on_wasm() {
    let state = WebState {
        token: "wasm-token".to_owned(),
        address: "https://example.test".to_owned(),
        ..Default::default()
    };
    let envelope = StoredEnvelope { state, version: 0 };
    let raw = encode_envelope(&envelope).expect("encode CBOR envelope");
    assert!(
        raw.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '+' || c == '/' || c == '=')
    );
    assert!(decode_envelope(&raw).is_some());
    assert!(decode_envelope(r#"{"state":{"token":"legacy-json"}}"#).is_none());
    storage()
        .expect("localStorage")
        .set_item("store", &raw)
        .unwrap();
    storage()
        .expect("localStorage")
        .set_item("ui-theme", "dark")
        .unwrap();
    let loaded = load_state();
    assert_eq!(loaded.token, "wasm-token");
    assert_eq!(loaded.address, "https://example.test");
    assert_eq!(loaded.color_mode, ColorMode::Dark);
    let storage = storage().expect("localStorage");
    let _ = storage.remove_item("store");
    let _ = storage.remove_item("ui-theme");
}

#[wasm_bindgen_test]
fn due_window_recovers_late_recurring_alarm_once() {
    let target = Local
        .with_ymd_and_hms(2026, 7, 15, 12, 0, 0)
        .single()
        .expect("local test time");
    let target_ms = target.timestamp_millis();
    let mut alarm = Alarm {
        id: "daily".to_owned(),
        occurrence: AlarmCases::Daily,
        time: [12, 0],
        active: true,
        ..Default::default()
    };
    let late = target_ms + 30_000;
    assert_eq!(next_due_ms(&alarm, late), Some(target_ms));
    assert!(!was_rung(&alarm.id, target_ms));
    mark_rung(&alarm.id, target_ms);
    assert!(was_rung(&alarm.id, target_ms));

    alarm.modified = target_ms + 10_000;
    assert_eq!(next_due_ms(&alarm, late), None);
    clear_rung_history();
    assert!(!was_rung(&alarm.id, target_ms));
}

#[wasm_bindgen_test]
fn validates_server_urls_and_guards_authenticated_routes() {
    assert_eq!(
        validate_server_url(" https://untamo.example/ ").unwrap(),
        "https://untamo.example"
    );
    assert!(validate_server_url("").is_err());
    assert!(validate_server_url("ftp://untamo.example").is_err());
    assert!(validate_server_url("https://untamo.example/\"bad").is_err());
    assert!(validate_server_url("http://").is_err());
    assert!(route_requires_session(Route::Alarms));
    assert!(route_requires_session(Route::PlayAlarm));
    assert!(!route_requires_session(Route::Login));
    assert!(!route_requires_session(Route::Register));
}

#[wasm_bindgen_test]
async fn audio_cache_roundtrips_in_indexeddb() {
    let _ = audio_db_clear().await;
    assert!(
        cached_audio_bytes("wasm-test-tune", AudioFormat::Opus)
            .await
            .is_none()
    );
    cache_audio_bytes("wasm-test-tune", AudioFormat::Opus, b"tune-bytes").await;
    assert_eq!(
        cached_audio_bytes("wasm-test-tune", AudioFormat::Opus).await,
        Some(b"tune-bytes".to_vec())
    );
    assert!(
        cached_audio_bytes("wasm-test-tune", AudioFormat::Flac)
            .await
            .is_none()
    );
    audio_db_clear().await.expect("clear audio cache");
    assert!(
        cached_audio_bytes("wasm-test-tune", AudioFormat::Opus)
            .await
            .is_none()
    );
}

#[wasm_bindgen_test]
fn session_generation_invalidates_previous_async_results() {
    let first = session_generation();
    let next = bump_session_generation();
    assert_ne!(first, next);
    assert!(session_is_current(next));
    assert!(!session_is_current(first));
    let third = bump_session_generation();
    assert!(session_is_current(third));
    assert!(!session_is_current(next));
}

#[wasm_bindgen_test]
fn clearing_session_state_resets_editor_and_web_colors() {
    let mut data = test_app_data();
    data.session_status = SessionStatus::Valid;
    data.editor.label = "Secret alarm".to_owned();
    #[cfg(feature = "admin")]
    {
        data.admin_token = "admin".to_owned();
        data.admin_expire = 123;
        data.admin_quotas.max_alarms_per_user = 7;
    }
    data.audio_tracks = vec!["rooster".to_owned()];
    data.web_push_state = WebPushState::On;
    data.state.web_colors.insert(
        "Custom".to_owned(),
        untamo_core::models::CardColors {
            background: "#123456".to_owned(),
            ..Default::default()
        },
    );
    clear_session_fields(&mut data);
    assert_ne!(data.editor.label, "Secret alarm");
    assert_eq!(data.state.web_colors, default_web_colors());
    #[cfg(feature = "admin")]
    {
        assert_eq!(
            data.admin_quotas,
            untamo_core::models::QuotaSettings::default()
        );
        assert!(data.admin_token.is_empty());
    }
    assert!(data.audio_tracks.is_empty());
    assert_eq!(data.web_push_state, WebPushState::Unknown);
}

#[wasm_bindgen_test]
fn offline_edit_merge_only_flushes_pending_changes_that_beat_server() {
    let store = test_store();
    let local_stale = Alarm {
        id: "a".to_owned(),
        label: "local stale".to_owned(),
        modified: 100,
        offline: true,
        ..Default::default()
    };
    let local_new = Alarm {
        id: "b".to_owned(),
        label: "local new".to_owned(),
        modified: 300,
        offline: true,
        ..Default::default()
    };
    store.data.update(|data| {
        data.state.alarms = vec![local_stale, local_new];
    });
    let merged = store.update_state_with_merge(UpdateResponse {
        user: untamo_core::models::UserInfo::default(),
        alarms: vec![
            Alarm {
                id: "a".to_owned(),
                label: "server newer".to_owned(),
                modified: 200,
                ..Default::default()
            },
            Alarm {
                id: "b".to_owned(),
                label: "server older".to_owned(),
                modified: 100,
                ..Default::default()
            },
        ],
        devices: Vec::new(),
        timers: Vec::new(),
    });
    assert_eq!(merged.offline_edits.len(), 1);
    assert_eq!(merged.offline_edits[0].id, "b");
    let alarms = store.data.with_untracked(|data| data.state.alarms.clone());
    assert_eq!(
        alarms.iter().find(|alarm| alarm.id == "a").unwrap().label,
        "server newer"
    );
    assert_eq!(
        alarms.iter().find(|alarm| alarm.id == "b").unwrap().label,
        "local new"
    );
}
