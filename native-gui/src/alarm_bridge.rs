use std::collections::HashMap;

use chrono::{DateTime, Local};
use untamo_core::PersistedState;
use untamo_core::domain::alarm_time::{
    ALARM_CATCH_UP_MS, alarm_occurs_at_ms, next_alarm_due_ms, next_alarm_timestamp_at,
};
use untamo_core::domain::reminder::{next_timer_reminder_at, timer_reminder_due};
use untamo_core::models::Alarm;

/// Computes the earliest active alarm for the current device from persisted
/// state so Kotlin's AlarmManager scheduler shares the exact same date/time
/// logic as the foreground alarm watcher. Returns an empty string when nothing
/// should be scheduled.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn next_alarm_json(state_json: &str, now: DateTime<Local>) -> String {
    next_alarm_json_with_catch_up(state_json, now, false)
}

/// Catch-up variant used when scheduling from a persisted snapshot (app start,
/// boot, WorkManager/FCM sync): an occurrence missed within the grace window
/// is scheduled immediately, while an occurrence already rung is skipped.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn next_alarm_catch_up_json(state_json: &str, now: DateTime<Local>) -> String {
    next_alarm_json_with_catch_up_and_fired(state_json, now, true, &HashMap::new())
}

/// Catch-up scheduling that skips already-fired `(alarm_id, due_at)` pairs so
/// another alarm that was due at the same time is still scheduled.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn next_alarm_catch_up_json_with_fired(
    state_json: &str,
    now: DateTime<Local>,
    fired_json: &str,
) -> String {
    let fired: HashMap<String, i64> = serde_json::from_str(fired_json).unwrap_or_default();
    next_alarm_json_with_catch_up_and_fired(state_json, now, true, &fired)
}

fn next_alarm_json_with_catch_up(state_json: &str, now: DateTime<Local>, catch_up: bool) -> String {
    next_alarm_json_with_catch_up_and_fired(state_json, now, catch_up, &HashMap::new())
}

fn next_alarm_json_with_catch_up_and_fired(
    state_json: &str,
    now: DateTime<Local>,
    catch_up: bool,
    fired: &HashMap<String, i64>,
) -> String {
    let Ok(state) = serde_json::from_str::<PersistedState>(state_json) else {
        return String::new();
    };
    if state.token.is_empty() && !state.guest {
        return String::new();
    }
    let Some(current_device) = state.current_device.as_ref() else {
        return String::new();
    };
    let mut earliest: Option<(&Alarm, i64)> = None;
    for alarm in &state.alarms {
        if !alarm.active || !alarm.devices.contains(current_device) {
            continue;
        }
        let due_at = if catch_up {
            match next_alarm_due_ms(alarm, now, ALARM_CATCH_UP_MS)
                .or_else(|| next_alarm_timestamp_at(alarm, now))
            {
                Some(due) if fired.get(&alarm.id) == Some(&due) => {
                    next_alarm_timestamp_at(alarm, now)
                }
                other => other,
            }
        } else {
            next_alarm_timestamp_at(alarm, now)
        };
        let Some(due_at) = due_at else {
            continue;
        };
        if earliest
            .as_ref()
            .is_none_or(|(_, current_due)| due_at < *current_due)
        {
            earliest = Some((alarm, due_at));
        }
    }
    let Some((alarm, due_at)) = earliest else {
        return String::new();
    };
    serde_json::json!({
        "id": alarm.id,
        "dueAt": due_at,
        "modified": alarm.modified,
        "label": alarm.label,
        "tune": alarm.tune,
        "volume": state.volume,
        "closeTask": alarm.close_task,
        "snoozePressMs": state.snooze_press,
    })
    .to_string()
}

/// Validates that a platform alarm broadcast/action still refers to a live
/// occurrence in the persisted snapshot. Rejects stale intents after delete,
/// disable, device switch, snooze/stop/dismiss, or time edits.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn alarm_is_current(state_json: &str, alarm_id: &str, due_at: i64) -> bool {
    if alarm_id.is_empty() || due_at <= 0 {
        return false;
    }
    let Ok(state) = serde_json::from_str::<PersistedState>(state_json) else {
        return false;
    };
    if state.token.is_empty() && !state.guest {
        return false;
    }
    let Some(current_device) = state.current_device.as_deref() else {
        return false;
    };
    state.alarms.iter().any(|alarm| {
        alarm.id == alarm_id
            && alarm.active
            && alarm.devices.iter().any(|device| device == current_device)
            && alarm.modified < due_at
            && alarm_occurs_at_ms(alarm, due_at)
    })
}

/// Snapshot-based occurrence validation used for alarm fires scheduled with a
/// known alarm `modified` timestamp. It still rejects edits/deletes/device
/// changes, but tolerates an offset/DST shift between scheduling and firing.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn alarm_is_current_with_snapshot(
    state_json: &str,
    alarm_id: &str,
    due_at: i64,
    scheduled_modified: i64,
) -> bool {
    if scheduled_modified < 0 {
        return alarm_is_current(state_json, alarm_id, due_at);
    }
    if alarm_id.is_empty() || due_at <= 0 {
        return false;
    }
    let Ok(state) = serde_json::from_str::<PersistedState>(state_json) else {
        return false;
    };
    if state.token.is_empty() && !state.guest {
        return false;
    }
    let Some(current_device) = state.current_device.as_deref() else {
        return false;
    };
    state.alarms.iter().any(|alarm| {
        alarm.id == alarm_id
            && alarm.active
            && alarm.devices.iter().any(|device| device == current_device)
            && alarm.modified == scheduled_modified
            && alarm.modified < due_at
    })
}

/// Computes the earliest running countdown-timer reminder for the current
/// device from the persisted snapshot. Returns an empty string when no
/// reminder should be scheduled.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn next_reminder_json(state_json: &str, now_ms: i64) -> String {
    let Ok(state) = serde_json::from_str::<PersistedState>(state_json) else {
        return String::new();
    };
    if state.token.is_empty() && !state.guest {
        return String::new();
    }
    let Some(reminder) =
        next_timer_reminder_at(&state.timers, state.current_device.as_deref(), now_ms)
    else {
        return String::new();
    };
    serde_json::json!({
        "id": reminder.id,
        "title": reminder.title,
        "dueAt": reminder.due_at,
    })
    .to_string()
}

/// Validates that a reminder broadcast still refers to a due timer for the
/// current device (guards against stale broadcasts after pause/delete/sync).
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn reminder_due(state_json: &str, timer_id: &str, now_ms: i64) -> bool {
    let Ok(state) = serde_json::from_str::<PersistedState>(state_json) else {
        return false;
    };
    if state.token.is_empty() && !state.guest {
        return false;
    }
    state.timers.iter().any(|timer| {
        timer.id == timer_id && timer_reminder_due(timer, state.current_device.as_deref(), now_ms)
    })
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use untamo_core::models::{AlarmCases, Device, DeviceType, Timer, TimerKind};

    use super::*;

    fn state_with_alarm(active: bool, devices: Vec<&str>) -> PersistedState {
        PersistedState {
            token: "secret".to_owned(),
            current_device: Some("dev-phone".to_owned()),
            devices: vec![Device {
                id: "dev-phone".to_owned(),
                device_name: "Phone".to_owned(),
                device_type: DeviceType::Phone,
            }],
            alarms: vec![Alarm {
                id: "alarm-1".to_owned(),
                occurrence: AlarmCases::Weekly,
                time: [8, 0],
                weekdays: 0b1111111,
                date: [0, 0, 0],
                label: "Wake up".to_owned(),
                devices: devices.into_iter().map(str::to_owned).collect(),
                snooze: vec![0],
                tune: "rooster".to_owned(),
                active,
                modified: 0,
                fingerprint: String::new(),
                close_task: true,
                offline: false,
            }],
            ..Default::default()
        }
    }

    #[test]
    fn computes_next_alarm_for_current_device() {
        let state = state_with_alarm(true, vec!["dev-phone"]);
        let json = serde_json::to_string(&state).unwrap();
        let now = Local.with_ymd_and_hms(2026, 12, 19, 7, 30, 0).unwrap();
        let result = next_alarm_json(&json, now);
        let parsed: serde_json::Value = serde_json::from_str(&result).unwrap();
        assert_eq!(parsed["id"], "alarm-1");
        assert_eq!(parsed["tune"], "rooster");
        assert_eq!(parsed["closeTask"], true);
        assert_eq!(
            parsed["dueAt"].as_i64().unwrap(),
            now.timestamp_millis() + 30 * 60 * 1000
        );
    }

    #[test]
    fn ignores_inactive_foreign_device_and_logged_out_state() {
        let now = Local.with_ymd_and_hms(2026, 12, 19, 7, 30, 0).unwrap();
        let inactive = state_with_alarm(false, vec!["dev-phone"]);
        assert!(next_alarm_json(&serde_json::to_string(&inactive).unwrap(), now).is_empty());
        let foreign = state_with_alarm(true, vec!["other-device"]);
        assert!(next_alarm_json(&serde_json::to_string(&foreign).unwrap(), now).is_empty());
        let mut logged_out = state_with_alarm(true, vec!["dev-phone"]);
        logged_out.token.clear();
        assert!(next_alarm_json(&serde_json::to_string(&logged_out).unwrap(), now).is_empty());
        logged_out.guest = true;
        assert!(!next_alarm_json(&serde_json::to_string(&logged_out).unwrap(), now).is_empty());
    }

    #[test]
    fn alarm_validation_rejects_stale_or_modified_occurrences() {
        let mut state = state_with_alarm(true, vec!["dev-phone"]);
        state.alarms[0].occurrence = AlarmCases::Daily;
        state.alarms[0].time = [8, 0];
        state.alarms[0].snooze = vec![0];
        state.alarms[0].modified = 0;
        let due = Local
            .with_ymd_and_hms(2026, 7, 15, 8, 0, 0)
            .unwrap()
            .timestamp_millis();
        let json = serde_json::to_string(&state).unwrap();

        assert!(alarm_is_current(&json, "alarm-1", due));
        assert!(!alarm_is_current(&json, "missing", due));
        assert!(!alarm_is_current(&json, "alarm-1", due + 1_000));

        state.alarms[0].modified = due + 1;
        let modified_json = serde_json::to_string(&state).unwrap();
        assert!(!alarm_is_current(&modified_json, "alarm-1", due));

        state.alarms[0].modified = 0;
        state.alarms[0].active = false;
        let inactive_json = serde_json::to_string(&state).unwrap();
        assert!(!alarm_is_current(&inactive_json, "alarm-1", due));

        state.alarms[0].active = true;
        state.current_device = Some("other-device".to_owned());
        let foreign_json = serde_json::to_string(&state).unwrap();
        assert!(!alarm_is_current(&foreign_json, "alarm-1", due));

        state.current_device = Some("dev-phone".to_owned());
        state.alarms[0].snooze = vec![due];
        let snooze_json = serde_json::to_string(&state).unwrap();
        assert!(alarm_is_current(&snooze_json, "alarm-1", due + 300_000));
    }

    #[test]
    fn snapshot_validation_tolerates_offset_shift_but_rejects_edits() {
        let mut state = state_with_alarm(true, vec!["dev-phone"]);
        state.alarms[0].occurrence = AlarmCases::Daily;
        state.alarms[0].time = [8, 0];
        state.alarms[0].modified = 100;
        let due_after_offset_shift = 1_000_000_000_i64;
        let json = serde_json::to_string(&state).unwrap();
        assert!(alarm_is_current_with_snapshot(
            &json,
            "alarm-1",
            due_after_offset_shift,
            100
        ));
        assert!(!alarm_is_current_with_snapshot(
            &json,
            "alarm-1",
            due_after_offset_shift,
            101
        ));
        state.alarms[0].active = false;
        let inactive_json = serde_json::to_string(&state).unwrap();
        assert!(!alarm_is_current_with_snapshot(
            &inactive_json,
            "alarm-1",
            due_after_offset_shift,
            100
        ));
    }

    #[test]
    fn computes_next_reminder_for_current_device_and_validates_due() {
        let now = 1_000_000_i64;
        let mut state = state_with_alarm(true, vec!["dev-phone"]);
        state.timers = vec![
            Timer {
                id: "later".to_owned(),
                title: "Later".to_owned(),
                kind: TimerKind::Countdown,
                duration_ms: 10_000,
                remaining_ms: 5_000,
                running: true,
                ends_at: now + 8_000,
                devices: vec!["dev-phone".to_owned()],
                ..Timer::default()
            },
            Timer {
                id: "sooner".to_owned(),
                title: "  Sooner  ".to_owned(),
                kind: TimerKind::Countdown,
                duration_ms: 10_000,
                remaining_ms: 2_000,
                running: true,
                ends_at: now + 2_000,
                devices: vec!["dev-phone".to_owned()],
                ..Timer::default()
            },
            Timer {
                id: "foreign".to_owned(),
                title: "Foreign".to_owned(),
                kind: TimerKind::Countdown,
                duration_ms: 10_000,
                remaining_ms: 1_000,
                running: true,
                ends_at: now + 1_000,
                devices: vec!["other-device".to_owned()],
                ..Timer::default()
            },
        ];
        let json = serde_json::to_string(&state).unwrap();
        let result = next_reminder_json(&json, now);
        let parsed: serde_json::Value = serde_json::from_str(&result).unwrap();
        assert_eq!(parsed["id"], "sooner");
        assert_eq!(parsed["title"], "Sooner");
        assert_eq!(parsed["dueAt"], now + 2_000);

        assert!(!reminder_due(&json, "sooner", now + 1_000));
        assert!(reminder_due(&json, "sooner", now + 2_000));
        assert!(!reminder_due(&json, "foreign", now + 5_000));

        let mut logged_out = state.clone();
        logged_out.token.clear();
        let logged_out_json = serde_json::to_string(&logged_out).unwrap();
        assert!(next_reminder_json(&logged_out_json, now).is_empty());
        assert!(!reminder_due(&logged_out_json, "sooner", now + 2_000));
    }

    #[test]
    fn catch_up_schedules_recent_missed_occurrence_but_future_mode_does_not() {
        let mut state = state_with_alarm(true, vec!["dev-phone"]);
        state.alarms[0].occurrence = AlarmCases::Daily;
        state.alarms[0].time = [8, 0];
        state.alarms[0].snooze = vec![0];
        state.alarms[0].modified = 0;
        let json = serde_json::to_string(&state).unwrap();
        let now = Local.with_ymd_and_hms(2026, 7, 15, 8, 0, 30).unwrap();
        let target = Local
            .with_ymd_and_hms(2026, 7, 15, 8, 0, 0)
            .unwrap()
            .timestamp_millis();
        let next_day = Local
            .with_ymd_and_hms(2026, 7, 16, 8, 0, 0)
            .unwrap()
            .timestamp_millis();

        let future: serde_json::Value = serde_json::from_str(&next_alarm_json(&json, now)).unwrap();
        assert_eq!(future["dueAt"], next_day);
        let caught_up: serde_json::Value =
            serde_json::from_str(&next_alarm_catch_up_json(&json, now)).unwrap();
        assert_eq!(caught_up["id"], "alarm-1");
        assert_eq!(caught_up["dueAt"], target);
    }

    #[test]
    fn catch_up_with_fired_map_preserves_other_due_alarm() {
        let mut state = state_with_alarm(true, vec!["dev-phone"]);
        state.alarms[0].id = "alarm-a".to_owned();
        state.alarms[0].occurrence = AlarmCases::Daily;
        state.alarms[0].time = [8, 0];
        state.alarms[0].snooze = vec![0];
        let mut other = state.alarms[0].clone();
        other.id = "alarm-b".to_owned();
        state.alarms.push(other);
        let json = serde_json::to_string(&state).unwrap();
        let now = Local.with_ymd_and_hms(2026, 7, 15, 8, 0, 30).unwrap();
        let due = Local
            .with_ymd_and_hms(2026, 7, 15, 8, 0, 0)
            .unwrap()
            .timestamp_millis();
        let fired = serde_json::json!({ "alarm-a": due }).to_string();
        let result = next_alarm_catch_up_json_with_fired(&json, now, &fired);
        let parsed: serde_json::Value = serde_json::from_str(&result).unwrap();
        assert_eq!(parsed["id"], "alarm-b");
        assert_eq!(parsed["dueAt"], due);
    }

    #[test]
    fn picks_earliest_of_multiple_alarms() {
        let mut state = state_with_alarm(true, vec!["dev-phone"]);
        state.alarms[0].time = [9, 0];
        let mut earlier = state.alarms[0].clone();
        earlier.id = "alarm-2".to_owned();
        earlier.time = [7, 45];
        earlier.label = "Earlier".to_owned();
        state.alarms.push(earlier);
        let now = Local.with_ymd_and_hms(2026, 12, 19, 7, 30, 0).unwrap();
        let json = next_alarm_json(&serde_json::to_string(&state).unwrap(), now);
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["id"], "alarm-2");
        assert_eq!(parsed["label"], "Earlier");
    }
}
