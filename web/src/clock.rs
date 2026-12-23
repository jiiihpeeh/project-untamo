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

/// `mode` must be one of `"idle"`, `"ring"` or `"hello"`.
///
/// When `alarm_time` is set, the clock hands start at that time before the
/// animation offsets are applied (matching the egui PlayAlarm clock).
#[component]
pub fn AnimatedClock(
    variant: ClockSlot,
    #[prop(into)] mode: Signal<&'static str>,
    #[prop(optional)] alarm_time: Option<[u8; 2]>,
) -> impl IntoView {
    let markup = match variant {
        ClockSlot::Nav => NAV_SVG,
        ClockSlot::Alarm => ALARM_SVG,
    };
    let base_style = match alarm_time {
        Some([hour, minute]) => {
            let hour_deg = ((hour % 12) as f32 + minute as f32 / 60.0) * 30.0;
            let minute_deg = minute as f32 * 6.0;
            format!("--clock-hour-base:{hour_deg}deg;--clock-minute-base:{minute_deg}deg;")
        }
        None => String::new(),
    };
    view! {
        <span class="untamo-clock" data-clock-mode=mode style=base_style inner_html=markup></span>
    }
}
