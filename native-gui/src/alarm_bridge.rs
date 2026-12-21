use chrono::{DateTime, Local};
use untamo_core::PersistedState;
use untamo_core::domain::time_to_next_alarm_at;
use untamo_core::models::Alarm;

/// Computes the earliest active alarm for the current device from persisted
/// state so Kotlin's AlarmManager scheduler shares the exact same date/time
/// logic as the foreground alarm watcher. Returns an empty string when nothing
/// should be scheduled.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn next_alarm_json(state_json: &str, now: DateTime<Local>) -> String {
    let Ok(state) = serde_json::from_str::<PersistedState>(state_json) else {
        return String::new();
    };
    if state.token.is_empty() {
        return String::new();
    }
    let Some(current_device) = state.current_device.as_ref() else {
        return String::new();
    };
    let now_ms = now.timestamp_millis();
    let mut earliest: Option<(&Alarm, i64)> = None;
    for alarm in &state.alarms {
        if !alarm.active || !alarm.devices.contains(current_device) {
            continue;
        }
        let remaining = time_to_next_alarm_at(alarm, now);
        if remaining <= 0 {
            continue;
        }
        let due = now_ms.saturating_add(remaining);
        if earliest
            .as_ref()
            .is_none_or(|(_, current_due)| due < *current_due)
        {
            earliest = Some((alarm, due));
        }
    }
    let Some((alarm, due_at)) = earliest else {
        return String::new();
    };
    serde_json::json!({
        "id": alarm.id,
        "dueAt": due_at,
        "label": alarm.label,
        "tune": alarm.tune,
        "volume": state.volume,
        "closeTask": alarm.close_task,
        "snoozePressMs": state.snooze_press,
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use untamo_core::models::{AlarmCases, Device, DeviceType};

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
