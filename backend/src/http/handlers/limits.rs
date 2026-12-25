use std::collections::HashMap;

use crate::models::{AlarmOut, DevicePayload, TimerOut};

use super::users::CardColors;

pub(super) const MAX_ALARMS_PER_USER: usize = 100;
pub(super) const MAX_DEVICES_PER_USER: usize = 32;
pub(super) const MAX_TIMERS_PER_USER: usize = 100;

const MAX_ALARM_LABEL_CHARS: usize = 256;
const MAX_TUNE_CHARS: usize = 128;
const MAX_ALARM_DEVICES: usize = 64;
const MAX_DEVICE_ID_CHARS: usize = 128;
const MAX_SNOOZE_ENTRIES: usize = 256;

const MAX_DEVICE_NAME_CHARS: usize = 128;
const MAX_DEVICE_TYPE_CHARS: usize = 32;

const MAX_TIMER_TITLE_CHARS: usize = 256;
const MAX_TIMER_LAPS: usize = 10_000;
const MAX_TIMER_DEVICES: usize = 64;

const MAX_COLOR_NAME_CHARS: usize = 64;
const MAX_COLOR_VALUE_CHARS: usize = 64;
const MAX_COLOR_ENTRIES: usize = 20;

pub(super) fn valid_device_id(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= MAX_DEVICE_ID_CHARS
}

pub(super) fn valid_alarm_payload(alarm: &AlarmOut) -> bool {
    alarm.label.chars().count() <= MAX_ALARM_LABEL_CHARS
        && alarm.tune.chars().count() <= MAX_TUNE_CHARS
        && alarm.devices.len() <= MAX_ALARM_DEVICES
        && alarm.devices.iter().all(|id| valid_device_id(id))
        && alarm.snooze.len() <= MAX_SNOOZE_ENTRIES
}

pub(super) fn valid_device_payload(payload: &DevicePayload) -> bool {
    let name = payload.device_name.trim();
    name.chars().count() <= MAX_DEVICE_NAME_CHARS && payload.device_type.chars().count() <= MAX_DEVICE_TYPE_CHARS
}

pub(super) fn valid_timer_payload(timer: &TimerOut) -> bool {
    timer.title.chars().count() <= MAX_TIMER_TITLE_CHARS
        && timer.laps.len() <= MAX_TIMER_LAPS
        && timer.devices.len() <= MAX_TIMER_DEVICES
        && timer.devices.iter().all(|id| valid_device_id(id))
}

fn valid_card_colors(colors: &CardColors) -> bool {
    [
        colors.inactive.as_str(),
        colors.even.as_str(),
        colors.odd.as_str(),
        colors.background.as_str(),
    ]
    .into_iter()
    .all(|value| value.chars().count() <= MAX_COLOR_VALUE_CHARS)
}

pub(super) fn valid_web_colors(colors: &HashMap<String, CardColors>) -> bool {
    colors.len() <= MAX_COLOR_ENTRIES
        && colors.iter().all(|(name, value)| {
            !name.is_empty() && name.chars().count() <= MAX_COLOR_NAME_CHARS && valid_card_colors(value)
        })
}
