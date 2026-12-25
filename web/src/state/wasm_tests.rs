use chrono::{Local, TimeZone};
use untamo_core::models::{Alarm, AlarmCases, ColorMode};
use wasm_bindgen_test::wasm_bindgen_test;

use super::alarms::{clear_rung_history, mark_rung, next_due_ms, was_rung};
use super::audio::{audio_db_clear, cache_audio_bytes, cached_audio_bytes};
use super::storage::{load_state, storage};
use super::types::{Route, StoredEnvelope, WebState};
use super::util::{route_requires_session, validate_server_url};

#[wasm_bindgen_test]
fn local_storage_state_roundtrips_on_wasm() {
    let mut state = WebState::default();
    state.token = "wasm-token".to_owned();
    state.address = "https://example.test".to_owned();
    let envelope = StoredEnvelope { state, version: 0 };
    storage()
        .expect("localStorage")
        .set_item("store", &serde_json::to_string(&envelope).unwrap())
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
    assert!(cached_audio_bytes("wasm-test-tune").await.is_none());
    cache_audio_bytes("wasm-test-tune", b"tune-bytes").await;
    assert_eq!(
        cached_audio_bytes("wasm-test-tune").await,
        Some(b"tune-bytes".to_vec())
    );
    audio_db_clear().await.expect("clear audio cache");
    assert!(cached_audio_bytes("wasm-test-tune").await.is_none());
}
