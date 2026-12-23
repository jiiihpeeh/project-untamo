//! Inline alarm-clock SVG with CSS-transform cartoon animation.
//!
//! The SVG markup is generated at build time from the canonical
//! `native-gui/assets/icons/alarm-clock.svg` with uniquely prefixed IDs and
//! wrappers for each animated part. Animation is pure CSS keyframes on
//! `transform` (see `assets/extra.css`); no per-frame JS or raster copies.

use leptos::prelude::*;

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

const HAND_SEEK_MS: f64 = 15_000.0;

fn hand_angles_at(hour: u8, minute: u8, seconds: f32) -> (f32, f32) {
    let total_minutes =
        (hour % 12) as f32 * 60.0 + minute as f32 + seconds.clamp(0.0, 59.999) / 60.0;
    (
        (total_minutes * 0.5).rem_euclid(360.0),
        (total_minutes * 6.0).rem_euclid(360.0),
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

fn shortest_delta(target: f32, start: f32) -> f32 {
    ((target - start + 180.0).rem_euclid(360.0)) - 180.0
}

/// Alarm-panel hands: start on the set alarm time (elapsed = 0), ease to the
/// live wall-clock time over 15 s, then track the current time continuously.
fn hands_style_ring(hour: u8, minute: u8, elapsed_ms: f64) -> String {
    let (start_hour, start_minute) = base_angles(hour, minute);
    let (target_hour, target_minute) = wall_angles_now();
    let progress = (elapsed_ms.max(0.0) / HAND_SEEK_MS).clamp(0.0, 1.0) as f32;
    let eased = progress * progress * (3.0 - 2.0 * progress);
    let hour_deg = start_hour + shortest_delta(target_hour, start_hour) * eased;
    let minute_deg = start_minute + shortest_delta(target_minute, start_minute) * eased;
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
/// - `ClockSlot::Alarm` with `alarm_time`: ringing panel starts with hands at
///   the set alarm time, eases to the live wall-clock time over 15 s, then
///   tracks the current time.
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
    let initial_style = if live_time {
        let [hour, minute] = local_time_now();
        hands_style(hour, minute)
    } else if let Some([hour, minute]) = alarm_time {
        hands_style(hour, minute)
    } else {
        String::new()
    };
    let style = RwSignal::new(initial_style);

    if live_time {
        let _ticker = StoredValue::new_local(gloo_timers::callback::Interval::new(1_000, move || {
            let [hour, minute] = local_time_now();
            let next = hands_style(hour, minute);
            if style.get_untracked() != next {
                style.set(next);
            }
        }));
    } else if variant == ClockSlot::Alarm
        && let Some([hour, minute]) = alarm_time
    {
        let started_ms = js_sys::Date::now();
        let _ticker = StoredValue::new_local(gloo_timers::callback::Interval::new(250, move || {
            let elapsed_ms = js_sys::Date::now() - started_ms;
            let next = hands_style_ring(hour, minute, elapsed_ms);
            if style.get_untracked() != next {
                style.set(next);
            }
        }));
    }

    view! {
        <span class="untamo-clock" data-clock-mode=mode style=move || style.get() inner_html=markup></span>
    }
}
