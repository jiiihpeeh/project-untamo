//! Inline alarm-clock SVG with CSS-transform cartoon animation.
//!
//! The SVG markup is generated at build time from the canonical
//! `native-gui/assets/icons/alarm-clock.svg` with uniquely prefixed IDs and
//! wrappers for each animated part. Animation is pure CSS keyframes on
//! `transform` (see `assets/extra.css`); no per-frame JS or raster copies.

use leptos::prelude::*;
use untamo_core::domain::{HAND_SEEK_SECS, hand_angles_at, random_ring_start, ring_hand_angles};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockSlot {
    Nav,
    Alarm,
}

const NAV_SVG: &str = include_str!(concat!(env!("OUT_DIR"), "/alarm_clock_nav.svg"));
const ALARM_SVG: &str = include_str!(concat!(env!("OUT_DIR"), "/alarm_clock_alarm.svg"));

fn hands_style_angles(hour_deg: f32, minute_deg: f32) -> String {
    format!(
        "--clock-hour-base:{}deg;--clock-minute-base:{}deg;",
        (hour_deg.rem_euclid(360.0) * 1000.0).round() / 1000.0,
        (minute_deg.rem_euclid(360.0) * 1000.0).round() / 1000.0,
    )
}

fn base_angles(hour: u8, minute: u8) -> (f32, f32) {
    hand_angles_at(hour, minute, 0.0)
}

fn hands_style(hour: u8, minute: u8) -> String {
    let (hour_deg, minute_deg) = base_angles(hour, minute);
    hands_style_angles(hour_deg, minute_deg)
}

fn wall_angles_now() -> (f32, f32) {
    let now = js_sys::Date::new_0();
    let seconds = now.get_seconds() as f32 + now.get_milliseconds() as f32 / 1000.0;
    hand_angles_at(now.get_hours() as u8, now.get_minutes() as u8, seconds)
}

fn random_start_angles() -> (f32, f32) {
    random_ring_start(
        wall_angles_now(),
        js_sys::Math::random() as f32,
        js_sys::Math::random() as f32,
        js_sys::Math::random() as f32,
    )
}

/// Alarm-panel hands: start on a random wrong time at least 25 minutes and
/// 3 hours from the live time, perform the hesitant overshoot/settle
/// choreography to the current wall-clock time over 15 s, then track it
/// continuously.
fn hands_style_ring(start: (f32, f32), elapsed_ms: f64) -> String {
    let target = wall_angles_now();
    let (hour_deg, minute_deg) =
        ring_hand_angles((elapsed_ms.max(0.0) / 1000.0) as f32, start, target);
    hands_style_angles(hour_deg, minute_deg)
}

fn local_time_now() -> [u8; 2] {
    let now = js_sys::Date::new_0();
    [now.get_hours() as u8, now.get_minutes() as u8]
}

/// `mode` must be one of `"idle"`, `"ring"` or `"hello"`.
///
/// - `live_time`: toolbar logo follows the browser's local wall clock and
///   refreshes its CSS base variables on a minute tick (checked every 1 s).
/// - `ClockSlot::Alarm` with `alarm_time`: ringing panel starts with hands on
///   a random wrong time at least 25 minutes and 3 hours from the live time,
///   then runs the hesitant settle to the live wall-clock time over 15 s and
///   tracks it continuously.
/// - Otherwise `alarm_time` is a static base hand setting.
#[component]
pub fn AnimatedClock(
    variant: ClockSlot,
    #[prop(into)] mode: Signal<&'static str>,
    #[prop(optional)] alarm_time: Option<[u8; 2]>,
    #[prop(optional)] live_time: bool,
) -> impl IntoView {
    let markup = match variant {
        ClockSlot::Nav => NAV_SVG,
        ClockSlot::Alarm => ALARM_SVG,
    };
    let ring_start =
        (variant == ClockSlot::Alarm && alarm_time.is_some()).then(random_start_angles);
    let ring_mode = mode.get_untracked() == "ring";
    let initial_style = if live_time {
        let [hour, minute] = local_time_now();
        hands_style(hour, minute)
    } else if ring_mode && let Some(start) = ring_start {
        hands_style_angles(start.0, start.1)
    } else if let Some([hour, minute]) = alarm_time {
        hands_style(hour, minute)
    } else {
        String::new()
    };
    let style = RwSignal::new(initial_style);

    if live_time {
        let _ticker =
            StoredValue::new_local(gloo_timers::callback::Interval::new(1_000, move || {
                let [hour, minute] = local_time_now();
                let next = hands_style(hour, minute);
                if style.get_untracked() != next {
                    style.set(next);
                }
            }));
    } else if variant == ClockSlot::Alarm
        && let Some([hour, minute]) = alarm_time
    {
        let start = ring_start.unwrap_or_else(|| base_angles(hour, minute));
        let seek_ms = HAND_SEEK_SECS as f64 * 1000.0;
        let started_ms = js_sys::Date::now();
        let mut settled = false;
        let mut last_live_update = 0.0;
        let _ticker = StoredValue::new_local(gloo_timers::callback::Interval::new(33, move || {
            let elapsed_ms = js_sys::Date::now() - started_ms;
            if elapsed_ms >= seek_ms && !settled {
                settled = true;
                last_live_update = elapsed_ms;
            } else if settled {
                if elapsed_ms - last_live_update < 1_000.0 {
                    return;
                }
                last_live_update = elapsed_ms;
            }
            let next = hands_style_ring(start, elapsed_ms);
            if style.get_untracked() != next {
                style.set(next);
            }
        }));
    }

    view! {
        <span class="untamo-clock" data-clock-mode=mode style=move || style.get() inner_html=markup></span>
    }
}
