use leptos::prelude::*;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::window;

use untamo_core::domain::alarm_time::time_for_next_alarm;
use untamo_core::models::*;

use super::types::{Route, Store, WebState};
use super::util::route_requires_session;

pub fn map_devices(devices: &[Device], ids: &[String]) -> String {
    devices
        .iter()
        .filter(|device| ids.contains(&device.id))
        .map(|device| device.device_name.clone())
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn alarm_weekday_label(alarm: &Alarm) -> String {
    use untamo_core::domain::alarm_time::weekday_display;
    if alarm.occurrence == AlarmCases::Weekly || alarm.occurrence == AlarmCases::Daily {
        let days = if alarm.occurrence == AlarmCases::Daily {
            127
        } else {
            alarm.weekdays
        };
        let formatted = weekday_display(days, alarm.date);
        if formatted.is_empty() {
            "—".to_owned()
        } else {
            formatted
        }
    } else {
        let date = format!(
            "{:04}-{:02}-{:02}",
            alarm.date[0], alarm.date[1], alarm.date[2]
        );
        let weekday = weekday_display(0, alarm.date);
        if weekday.is_empty() {
            date
        } else {
            format!("{date} {weekday}")
        }
    }
}

pub fn alarm_time_label(alarm: &Alarm, clock24: bool) -> String {
    if clock24 {
        format!("{:02}:{:02}", alarm.time[0], alarm.time[1])
    } else {
        let (time, suffix) = untamo_core::domain::formatting::time24h_to_time12h(alarm.time);
        format!("{:02}:{:02} {}", time[0], time[1], suffix)
    }
}

pub fn sorted_visible_alarms(state: &WebState) -> Vec<Alarm> {
    let mut alarms: Vec<Alarm> = state
        .alarms
        .iter()
        .filter(|alarm| {
            alarm
                .devices
                .iter()
                .any(|device| state.viewable_devices.contains(device))
        })
        .cloned()
        .collect();
    alarms.sort_by_key(|alarm| {
        time_for_next_alarm(alarm)
            .map(|time| time.timestamp_millis())
            .unwrap_or(i64::MAX)
    });
    alarms
}

#[cfg(feature = "admin")]
pub fn format_countdown(target_ms: i64, now: i64) -> String {
    let remaining = (target_ms - now).max(0) / 1000;
    let days = remaining / 86400;
    let hours = (remaining % 86400) / 3600;
    let minutes = (remaining % 3600) / 60;
    let seconds = remaining % 60;
    if days > 0 {
        format!("{days}d {hours:02}:{minutes:02}:{seconds:02}")
    } else {
        format!("{hours:02}:{minutes:02}:{seconds:02}")
    }
}

pub fn init_browser_navigation(store: Store) {
    if let Some(win) = window() {
        let callback = Closure::<dyn FnMut()>::new(move || {
            let path = window()
                .and_then(|w| w.location().pathname().ok())
                .unwrap_or_default();
            let requested = Route::from_path(&path);
            let token_empty = store
                .data
                .with_untracked(|data| data.state.token.is_empty());
            let guarded = if token_empty && route_requires_session(requested) {
                Route::Login
            } else {
                requested
            };
            store.modal.set(None);
            store.alarm_pop_open.set(false);
            if guarded != requested
                && let Some(window) = window()
                && let Ok(history) = window.history()
            {
                let _ = history.replace_state_with_url(&JsValue::NULL, "", Some(guarded.path()));
            }
            store.route.set(guarded);
            if let Some(window) = window() {
                window.scroll_to_with_x_and_y(0.0, 0.0);
            }
        });
        let _ = win.add_event_listener_with_callback("popstate", callback.as_ref().unchecked_ref());
        callback.forget();
        let key_callback = Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(
            move |event: web_sys::KeyboardEvent| {
                if event.key() != "Escape" {
                    return;
                }
                if store.modal.get_untracked().is_some() {
                    store.modal.set(None);
                    event.prevent_default();
                } else if store.alarm_pop_open.get_untracked() {
                    store.alarm_pop_open.set(false);
                    event.prevent_default();
                }
            },
        );
        let _ =
            win.add_event_listener_with_callback("keydown", key_callback.as_ref().unchecked_ref());
        key_callback.forget();
    }
}
