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

fn hands_style(hour: u8, minute: u8) -> String {
    let hour_deg = ((hour % 12) as f32 + minute as f32 / 60.0) * 30.0;
    let minute_deg = minute as f32 * 6.0;
    format!("--clock-hour-base:{hour_deg}deg;--clock-minute-base:{minute_deg}deg;")
}

fn local_time_now() -> [u8; 2] {
    let now = js_sys::Date::new_0();
    [now.get_hours() as u8, now.get_minutes() as u8]
}

/// `mode` must be one of `"idle"`, `"ring"` or `"hello"`.
///
/// When `live_time` is set (toolbar logo), the hour/minute hands follow the
/// browser's local wall clock and refresh at most once per second (the CSS
/// base variables only change on a minute tick). Otherwise `alarm_time`, when
/// provided, sets the starting hand angles (PlayAlarm/clock-test).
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
    let live_signal = live_time.then(|| {
        let time = RwSignal::new(local_time_now());
        let _ticker = StoredValue::new_local(gloo_timers::callback::Interval::new(1_000, move || {
            let next = local_time_now();
            time.update(|current| {
                if *current != next {
                    *current = next;
                }
            });
        }));
        time
    });
    let base_style = move || match live_signal {
        Some(time) => {
            let [hour, minute] = time.get();
            hands_style(hour, minute)
        }
        None => match alarm_time {
            Some([hour, minute]) => hands_style(hour, minute),
            None => String::new(),
        },
    };
    view! {
        <span class="untamo-clock" data-clock-mode=mode style=base_style inner_html=markup></span>
    }
}
