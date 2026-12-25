use super::*;
use untamo_core::api::ActionEvent;
use untamo_core::merge_server_alarms;

fn test_alarm(id: &str, modified: i64, offline: bool) -> Alarm {
    let mut alarm = Alarm::new_draft(Some("dev-1"), Local::now());
    alarm.id = id.to_owned();
    alarm.modified = modified;
    alarm.offline = offline;
    alarm
}

#[test]
fn merges_offline_alarms_and_edits_against_server_snapshot() {
    let original = test_alarm("a", 100, false);
    let local_edit = test_alarm("a", 200, true);
    let stale_local_edit = test_alarm("b", 50, true);
    let server_b = test_alarm("b", 100, false);
    let local_new = test_alarm("newOFFLINE", 300, true);
    let deleted_server = test_alarm("gone", 10, true);

    let result = merge_server_alarms(
        vec![
            local_edit.clone(),
            stale_local_edit,
            local_new.clone(),
            deleted_server,
        ],
        vec![original, server_b],
    );
    assert_eq!(result.alarms.len(), 3);
    let a = result.alarms.iter().find(|a| a.id == "a").unwrap();
    assert!(a.offline);
    assert_eq!(a.modified, 200);
    let b = result.alarms.iter().find(|b| b.id == "b").unwrap();
    assert!(!b.offline);
    assert_eq!(b.modified, 100);
    assert!(result.alarms.iter().any(|a| a.id == "newOFFLINE"));
    assert!(!result.alarms.iter().any(|a| a.id == "gone"));
    assert_eq!(result.offline_edits.len(), 1);
    assert_eq!(result.offline_edits[0].id, "a");
    assert_eq!(result.offline_inserts.len(), 1);
    assert_eq!(result.offline_inserts[0].id, local_new.id);
}

#[test]
fn tray_toggle_shows_hidden_minimized_or_wayland_windows() {
    assert!(tray_toggle_shows_window(true, true, false));
    assert!(tray_toggle_shows_window(true, false, true));
    assert!(!tray_toggle_shows_window(true, false, false));
    assert!(tray_toggle_shows_window(false, false, false));
}

#[test]
fn timezone_change_recomputes_scheduled_alarm() {
    let ctx = Context::default();
    let mut state = PersistedState {
        token: "persisted-session".to_owned(),
        current_device: Some("dev-1".to_owned()),
        devices: vec![Device {
            id: "dev-1".to_owned(),
            device_name: "Desktop".to_owned(),
            device_type: DeviceType::Desktop,
        }],
        ..Default::default()
    };
    let mut alarm = Alarm::new_draft(Some("dev-1"), Local::now());
    alarm.id = "alarm-1".to_owned();
    alarm.occurrence = AlarmCases::Daily;
    state.alarms = vec![alarm];
    let mut app = UntamoApp::new_for_test(&ctx, state);
    app.session = SessionStatus::Valid;
    let far_future = Local::now().timestamp_millis() + 30 * 24 * 60 * 60 * 1000;
    app.scheduled_alarm = Some(("alarm-1".to_owned(), far_future));
    let offset = Local::now().offset().local_minus_utc();
    app.last_utc_offset = Some(offset + 3600);
    app.tick_alarm_watcher(&ctx);
    let (id, due) = app.scheduled_alarm.clone().expect("rescheduled alarm");
    assert_eq!(id, "alarm-1");
    assert!(due < far_future);
}

#[test]
fn concurrent_gui_save_merges_background_state_changes() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let state = PersistedState {
        token: "merge-token".to_owned(),
        fingerprint: format!("merge-test-{unique}"),
        ..Default::default()
    };
    let ctx = Context::default();
    let mut app = UntamoApp::new_for_test(&ctx, state);
    let _ = std::fs::remove_file(&app.state_path);
    app.save();

    let mut disk = untamo_core::load_state(&app.state_path);
    disk.alarms.push(test_alarm("remote-alarm", 10, false));
    disk.volume = 0.9;
    untamo_core::save_state(&app.state_path, &disk).unwrap();

    app.state.volume = 0.2;
    app.state.alarms.push(test_alarm("localOFFLINE", 20, true));
    app.save();

    let saved = untamo_core::load_state(&app.state_path);
    assert_eq!(saved.volume, 0.2);
    assert!(saved.alarms.iter().any(|alarm| alarm.id == "remote-alarm"));
    assert!(
        saved
            .alarms
            .iter()
            .any(|alarm| alarm.id == "localOFFLINE" && alarm.offline)
    );
    assert!(
        app.state
            .alarms
            .iter()
            .any(|alarm| alarm.id == "remote-alarm")
    );
    assert!(saved.revision > disk.revision);
    let _ = std::fs::remove_file(&app.state_path);
}

#[test]
fn stale_auth_event_after_transition_is_ignored() {
    let ctx = Context::default();
    let state = PersistedState {
        token: "session-b".to_owned(),
        ..Default::default()
    };
    let mut app = UntamoApp::new_for_test(&ctx, state);
    app.session = SessionStatus::Valid;
    let stale_generation = app.auth_generation;
    app.bump_auth_generation();
    app.handle_event(
        &ctx,
        AppEvent::Updated {
            generation: stale_generation,
            result: Ok(UpdateResponse {
                user: UserInfo {
                    email: "old@example.com".to_owned(),
                    ..Default::default()
                },
                alarms: vec![test_alarm("stale", 1, false)],
                devices: vec![],
                timers: vec![],
            }),
        },
    );
    assert!(app.state.alarms.is_empty());
    assert_ne!(app.state.user.email, "old@example.com");
    assert_eq!(app.session, SessionStatus::Valid);
}

#[test]
fn logout_clears_client_tokens_and_admin_state() {
    let ctx = Context::default();
    let state = PersistedState {
        token: "session-token".to_owned(),
        ..Default::default()
    };
    let mut app = UntamoApp::new_for_test(&ctx, state);
    app.session = SessionStatus::Valid;
    app.api.set_admin_token("admin-token");
    app.admin.token = "admin-token".to_owned();
    app.logout_local(&ctx, false);
    assert!(app.api.token().is_empty());
    assert!(app.api.admin_token().is_empty());
    assert!(app.admin.token.is_empty());
    assert_eq!(app.session, SessionStatus::NotValid);
}

#[test]
fn unreachable_server_keeps_cached_session_usable_offline() {
    let ctx = Context::default();
    let mut state = PersistedState {
        token: "persisted-session".to_owned(),
        current_device: Some("dev-1".to_owned()),
        devices: vec![Device {
            id: "dev-1".to_owned(),
            device_name: "Phone".to_owned(),
            device_type: DeviceType::Phone,
        }],
        ..Default::default()
    };
    let mut alarm = test_alarm("cached-alarm", 1, false);
    alarm.devices = vec!["dev-1".to_owned()];
    state.alarms = vec![alarm];
    let mut app = UntamoApp::new_for_test(&ctx, state);
    app.session = SessionStatus::Valid;
    app.route = Route::Alarms;
    let generation = app.auth_generation;
    app.handle_event(
        &ctx,
        AppEvent::SessionChecked {
            generation,
            result: Err(untamo_core::ApiError::network("offline")),
        },
    );
    assert_eq!(app.session, SessionStatus::Valid);
    assert!(app.session_offline);
    assert_eq!(app.route, Route::Alarms);
    assert_eq!(app.state.token, "persisted-session");
    assert_eq!(app.state.alarms.len(), 1);

    // A later collapsed validation failure keeps the session usable and
    // shows no repeated offline toast.
    let toasts = app.toasts.len();
    app.handle_event(
        &ctx,
        AppEvent::SessionChecked {
            generation,
            result: Err(untamo_core::ApiError::network("offline")),
        },
    );
    assert_eq!(app.session, SessionStatus::Valid);
    assert_eq!(app.route, Route::Alarms);
    assert_eq!(app.toasts.len(), toasts);
}

#[test]
fn unauthorized_session_still_clears_cached_state() {
    let ctx = Context::default();
    let state = PersistedState {
        token: "expired-session".to_owned(),
        current_device: Some("dev-1".to_owned()),
        devices: vec![Device {
            id: "dev-1".to_owned(),
            device_name: "Phone".to_owned(),
            device_type: DeviceType::Phone,
        }],
        ..Default::default()
    };
    let mut app = UntamoApp::new_for_test(&ctx, state);
    app.session = SessionStatus::Valid;
    app.route = Route::Alarms;
    let generation = app.auth_generation;
    app.handle_event(
        &ctx,
        AppEvent::SessionChecked {
            generation,
            result: Err(untamo_core::ApiError::status(401, "Unauthorized")),
        },
    );
    assert_eq!(app.session, SessionStatus::NotValid);
    assert!(!app.session_offline);
    assert!(app.state.token.is_empty());
    assert_eq!(app.route, Route::Login);
}

#[test]
fn offline_refresh_failure_preserves_cached_session_and_pending_changes() {
    let ctx = Context::default();
    let pending = test_alarm("pendingOFFLINE", 300, true);
    let state = PersistedState {
        token: "persisted-session".to_owned(),
        current_device: Some("dev-1".to_owned()),
        alarms: vec![pending.clone()],
        ..Default::default()
    };
    let mut app = UntamoApp::new_for_test(&ctx, state);
    app.session = SessionStatus::Valid;
    app.route = Route::Alarms;
    let generation = app.auth_generation;
    app.handle_event(
        &ctx,
        AppEvent::Refresh {
            generation,
            result: Err(untamo_core::ApiError::network("offline")),
        },
    );
    assert_eq!(app.session, SessionStatus::Valid);
    assert_eq!(app.state.token, "persisted-session");
    assert_eq!(app.state.alarms.len(), 1);
    assert!(app.state.alarms[0].offline);
    assert_eq!(app.state.alarms[0].id, pending.id);
}

#[test]
fn unauthorized_refresh_clears_cached_session() {
    let ctx = Context::default();
    let state = PersistedState {
        token: "expired-session".to_owned(),
        current_device: Some("dev-1".to_owned()),
        ..Default::default()
    };
    let mut app = UntamoApp::new_for_test(&ctx, state);
    app.session = SessionStatus::Valid;
    app.route = Route::Alarms;
    let generation = app.auth_generation;
    app.handle_event(
        &ctx,
        AppEvent::Refresh {
            generation,
            result: Err(untamo_core::ApiError::status(401, "Unauthorized")),
        },
    );
    assert_eq!(app.session, SessionStatus::NotValid);
    assert!(app.state.token.is_empty());
    assert_eq!(app.route, Route::Login);
}

#[test]
fn offline_alarm_save_queues_without_network() {
    let ctx = Context::default();
    let state = PersistedState {
        token: "persisted-session".to_owned(),
        current_device: Some("dev-1".to_owned()),
        ..Default::default()
    };
    let mut app = UntamoApp::new_for_test(&ctx, state);
    let mut new_alarm = test_alarm("draft", 1, false);
    new_alarm.id.clear();
    app.save_alarm_offline(new_alarm.clone(), None);
    assert_eq!(app.state.alarms.len(), 1);
    assert!(app.state.alarms[0].offline);
    assert!(app.state.alarms[0].id.ends_with("OFFLINE"));

    let mut edit_alarm = test_alarm("existing", 2, false);
    app.state.alarms.push(edit_alarm.clone());
    edit_alarm.label = "Edited offline".to_owned();
    app.save_alarm_offline(edit_alarm, Some("existing".to_owned()));
    let saved = app
        .state
        .alarms
        .iter()
        .find(|alarm| alarm.id == "existing")
        .expect("edited alarm");
    assert!(saved.offline);
    assert_eq!(saved.label, "Edited offline");
}

#[test]
fn cached_session_route_uses_current_device_when_available() {
    let state = PersistedState::default();
    assert_eq!(cached_session_route(&state), Route::Welcome);
    let state = PersistedState {
        current_device: Some("dev-1".to_owned()),
        ..Default::default()
    };
    assert_eq!(cached_session_route(&state), Route::Alarms);
}

#[test]
fn guest_mode_creates_local_workspace_and_restores() {
    let ctx = Context::default();
    let mut app = UntamoApp::new_for_test(&ctx, PersistedState::default());
    app.enter_guest_mode();
    assert_eq!(app.session, SessionStatus::Guest);
    assert!(app.state.guest);
    assert_eq!(app.route, Route::Alarms);
    let device_id = app.state.current_device.clone().expect("guest device");
    assert_eq!(app.state.guest_device_id, device_id);
    assert_eq!(app.state.devices.len(), 1);
    assert_eq!(app.state.devices[0].device_name, "This device");
    assert!(app.state.viewable_devices.contains(&device_id));

    let mut restored = UntamoApp::new_for_test(&ctx, app.state.clone());
    assert_eq!(restored.session, SessionStatus::NotValid);
    restored.restore_initial_session();
    assert_eq!(restored.session, SessionStatus::Guest);
    assert_eq!(restored.route, Route::Alarms);
    assert_eq!(restored.state.guest_device_id, device_id);
}

#[test]
fn guest_alarm_and_timer_operations_stay_local() {
    let ctx = Context::default();
    let mut app = UntamoApp::new_for_test(&ctx, PersistedState::default());
    app.enter_guest_mode();
    let device_id = app.state.current_device.clone().unwrap();
    let mut alarm = test_alarm("draft", 1, false);
    alarm.id.clear();
    alarm.devices = vec![device_id.clone()];
    app.save_alarm_offline(alarm, None);
    assert_eq!(app.state.alarms.len(), 1);
    let saved = &app.state.alarms[0];
    assert!(saved.id.ends_with("GUEST"));
    assert!(!saved.offline);
    let alarm_id = saved.id.clone();
    let mut edited = saved.clone();
    edited.label = "Guest edited".to_owned();
    app.save_alarm_offline(edited, Some(alarm_id.clone()));
    assert_eq!(app.state.alarms.len(), 1);
    assert_eq!(app.state.alarms[0].label, "Guest edited");

    let timer = Timer::new_countdown("Guest timer", 60_000, true, 1_000);
    app.spawn_create_timer(timer);
    assert_eq!(app.state.timers.len(), 1);
    assert!(app.state.timers[0].id.ends_with("GUEST"));
    assert_eq!(app.state.timers[0].devices, vec![device_id]);
    let timer_id = app.state.timers[0].id.clone();
    app.spawn_delete_timer(timer_id);
    assert!(app.state.timers.is_empty());
}

#[test]
fn guest_login_discards_local_workspace() {
    let ctx = Context::default();
    let mut app = UntamoApp::new_for_test(&ctx, PersistedState::default());
    app.enter_guest_mode();
    let device_id = app.state.current_device.clone().unwrap();
    let mut alarm = test_alarm("draft", 1, false);
    alarm.id = "guest-alarm".to_owned();
    alarm.devices = vec![device_id];
    app.state.alarms.push(alarm);
    app.state
        .timers
        .push(Timer::new_countdown("Guest timer", 60_000, false, 1_000));
    app.discard_guest_workspace_for_login();
    assert!(!app.state.guest);
    assert!(app.state.guest_device_id.is_empty());
    assert!(app.state.devices.is_empty());
    assert!(app.state.viewable_devices.is_empty());
    assert!(app.state.current_device.is_none());
    assert!(app.state.alarms.is_empty());
    assert!(app.state.timers.is_empty());
}

#[test]
fn offline_persisted_alarm_rings_while_session_is_not_valid() {
    let ctx = Context::default();
    let mut state = PersistedState {
        token: "persisted-session".to_owned(),
        current_device: Some("dev-1".to_owned()),
        devices: vec![Device {
            id: "dev-1".to_owned(),
            device_name: "Desktop".to_owned(),
            device_type: DeviceType::Desktop,
        }],
        ..Default::default()
    };
    let mut alarm = Alarm::new_draft(Some("dev-1"), Local::now());
    alarm.id = "offline-alarm".to_owned();
    state.alarms = vec![alarm];
    let mut app = UntamoApp::new_for_test(&ctx, state);
    app.session = SessionStatus::NotValid;
    app.scheduled_alarm = Some((
        "offline-alarm".to_owned(),
        Local::now().timestamp_millis() - 100,
    ));
    app.tick_alarm_watcher(&ctx);
    assert_eq!(app.ringing_alarm.as_deref(), Some("offline-alarm"));
}

#[test]
fn parse_ring_alarm_supports_split_and_equals_flags() {
    assert_eq!(
        parse_ring_alarm(["--ring".to_owned(), "alarm-1".to_owned()]),
        Some("alarm-1".to_owned())
    );
    assert_eq!(
        parse_ring_alarm(["--ring=alarm-2".to_owned()]),
        Some("alarm-2".to_owned())
    );
    assert_eq!(parse_ring_alarm(["--ring".to_owned()]), None);
    assert_eq!(parse_ring_alarm(["--background".to_owned()]), None);
}

#[test]
fn notification_route_names_are_allowlisted() {
    assert_eq!(notification_route_from_name("timers"), Some(Route::Timers));
    assert_eq!(
        notification_route_from_name(" Stopwatch "),
        Some(Route::Stopwatch)
    );
    assert_eq!(notification_route_from_name("alarms"), Some(Route::Alarms));
    assert_eq!(notification_route_from_name("settings"), None);
    assert_eq!(notification_route_from_name(""), None);
}

#[test]
fn pending_notification_route_navigates_after_session_is_valid() {
    let ctx = Context::default();
    let state = PersistedState {
        token: "persisted-session".to_owned(),
        current_device: Some("dev-1".to_owned()),
        devices: vec![Device {
            id: "dev-1".to_owned(),
            device_name: "Desktop".to_owned(),
            device_type: DeviceType::Desktop,
        }],
        ..Default::default()
    };
    let mut app = UntamoApp::new_for_test(&ctx, state);
    app.pending_notification_route = Some(Route::Timers);
    app.session = SessionStatus::Validating;
    app.handle_notification_route();
    assert_eq!(app.pending_notification_route, Some(Route::Timers));
    app.session = SessionStatus::Valid;
    app.handle_notification_route();
    assert_eq!(app.route, Route::Timers);
    assert_eq!(app.pending_notification_route, None);
}

#[test]
fn launch_ring_alarm_opens_play_alarm_on_first_tick() {
    let ctx = Context::default();
    let mut state = PersistedState {
        token: "persisted-session".to_owned(),
        current_device: Some("dev-1".to_owned()),
        devices: vec![Device {
            id: "dev-1".to_owned(),
            device_name: "Desktop".to_owned(),
            device_type: DeviceType::Desktop,
        }],
        ..Default::default()
    };
    let mut alarm = Alarm::new_draft(Some("dev-1"), Local::now());
    alarm.id = "ring-alarm".to_owned();
    state.alarms = vec![alarm];
    let mut app = UntamoApp::new_for_test(&ctx, state);
    app.launch_ring_alarm = Some("ring-alarm".to_owned());
    app.handle_launch_ring_alarm(&ctx);
    assert_eq!(app.route, Route::PlayAlarm);
    assert_eq!(app.ringing_alarm.as_deref(), Some("ring-alarm"));
    assert!(app.launch_ring_alarm.is_none());
}

#[test]
fn launch_ring_alarm_ignores_inactive_alarm() {
    let ctx = Context::default();
    let mut state = PersistedState {
        token: "persisted-session".to_owned(),
        current_device: Some("dev-1".to_owned()),
        devices: vec![Device {
            id: "dev-1".to_owned(),
            device_name: "Desktop".to_owned(),
            device_type: DeviceType::Desktop,
        }],
        ..Default::default()
    };
    let mut alarm = Alarm::new_draft(Some("dev-1"), Local::now());
    alarm.id = "inactive-alarm".to_owned();
    alarm.active = false;
    state.alarms = vec![alarm];
    let mut app = UntamoApp::new_for_test(&ctx, state);
    app.launch_ring_alarm = Some("inactive-alarm".to_owned());
    app.handle_launch_ring_alarm(&ctx);
    assert_eq!(app.ringing_alarm, None);
    assert_ne!(app.route, Route::PlayAlarm);
    assert!(app.launch_ring_alarm.is_none());
}

#[test]
fn stale_account_events_after_transition_are_ignored() {
    let ctx = Context::default();
    let state = PersistedState {
        token: "session-b".to_owned(),
        ..Default::default()
    };
    let mut app = UntamoApp::new_for_test(&ctx, state);
    app.session = SessionStatus::Valid;
    let stale_generation = app.auth_generation;
    app.bump_auth_generation();

    let mut colors = UserColors::new();
    colors.insert(
        "OldAccount".to_owned(),
        CardColors {
            background: "#000000".to_owned(),
            ..Default::default()
        },
    );
    app.handle_event(
        &ctx,
        AppEvent::WebColors {
            generation: stale_generation,
            result: Ok(colors),
        },
    );
    app.handle_event(
        &ctx,
        AppEvent::Action {
            generation: stale_generation,
            action: ActionEvent::Envelope(ActionEnvelope {
                kind: "alarmAdd".to_owned(),
                data: serde_json::to_value(test_alarm("old-alarm", 1, false)).unwrap(),
            }),
        },
    );
    app.handle_event(
        &ctx,
        AppEvent::DeviceCreated {
            generation: stale_generation,
            result: Ok(Device {
                id: "old-device".to_owned(),
                device_name: "Old Phone".to_owned(),
                device_type: DeviceType::Phone,
            }),
        },
    );
    app.handle_event(
        &ctx,
        AppEvent::Action {
            generation: stale_generation,
            action: ActionEvent::Unauthorized,
        },
    );

    assert!(app.state.alarms.is_empty());
    assert!(app.state.devices.is_empty());
    assert_eq!(app.state.web_colors, default_web_colors());
    assert_eq!(app.session, SessionStatus::Valid);
}

#[test]
fn dismissing_finished_timer_does_not_silence_ringing_alarm() {
    let ctx = Context::default();
    let state = PersistedState {
        token: "session".to_owned(),
        ..Default::default()
    };
    let mut app = UntamoApp::new_for_test(&ctx, state);
    app.ringing_alarm = Some("alarm-1".to_owned());
    app.audio_playing = true;
    app.finished_timers
        .push(Timer::new_countdown("Tea", 60_000, true, 0));
    app.dismiss_finished_timer();
    assert!(app.ringing_alarm.is_some());
    assert!(app.audio_playing);
    assert!(app.finished_timers.is_empty());
}
