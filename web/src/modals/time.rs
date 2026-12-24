use std::cell::RefCell;

use leptos::prelude::*;
use wasm_bindgen::JsCast;

use crate::icons::{Icon, LucideIcon};
use crate::state::Store;

thread_local! {
    static TIME_WHEEL_STATE: RefCell<(f64, Vec<f64>)> = const { RefCell::new((0.0, Vec::new())) };
}

#[component]
pub(super) fn TimeSelector(#[prop(into)] on_open: Callback<()>) -> impl IntoView {
    let store = expect_context::<Store>();
    let clock24 = move || store.data.with(|data| data.state.clock24);
    let display = move || {
        let time = store.data.with(|data| data.editor.time);
        if clock24() {
            format!("{:02}:{:02}", time[0], time[1])
        } else {
            let (converted, _) = untamo_core::domain::formatting::time24h_to_time12h(time);
            format!("{:02}:{:02}", converted[0], converted[1])
        }
    };
    let suffix = move || {
        let time = store.data.with(|data| data.editor.time);
        let (_, suffix) = untamo_core::domain::formatting::time24h_to_time12h(time);
        suffix
    };
    let on_wheel = move |ev: web_sys::WheelEvent| {
        ev.prevent_default();
        let now = js_sys::Date::now();
        let delta = TIME_WHEEL_STATE.with(|state| {
            let mut state = state.borrow_mut();
            if now - state.0 < 20.0 {
                return 0i64;
            }
            state.0 = now;
            state.1.retain(|stamp| now - *stamp < 150.0);
            let recent = state.1.len();
            state.1.push(now);
            let mut multiplier: i64 = if recent > 4 {
                4
            } else if recent > 3 {
                3
            } else {
                1
            };
            let width = ev
                .current_target()
                .and_then(|target| target.dyn_into::<web_sys::HtmlElement>().ok())
                .map(|element| element.offset_width())
                .unwrap_or(170);
            if ev.offset_x() < width / 2 {
                multiplier *= 60;
            }
            if ev.delta_y() > 0.0 {
                -multiplier
            } else if ev.delta_y() < 0.0 {
                multiplier
            } else {
                0
            }
        });
        if delta != 0 {
            store.data.update(|data| {
                let total = (data.editor.time[0] as i64 * 60 + data.editor.time[1] as i64 + delta)
                    .rem_euclid(1440);
                data.editor.time = [(total / 60) as u8, (total % 60) as u8];
            });
        }
    };
    view! {
        <div class="alarm-time-selector">
            <button type="button" class="time-input" title="Click to open time picker; scroll to adjust"
                on:click=move |_| on_open.run(())
                on:wheel=on_wheel>
                {move || display()}
            </button>
            {move || if clock24() {
                None
            } else {
                Some(view! { <b class="time-suffix">{suffix()}</b> })
            }}
        </div>
    }
}

const CLOCK_SLIDER_SIZE: f64 = 125.0;
const CLOCK_TRACK_WIDTH: f64 = 4.0;
const CLOCK_SHADOW_WIDTH: f64 = 20.0;
const CLOCK_INNER_RADIUS: f64 = CLOCK_SLIDER_SIZE / 2.0 - CLOCK_TRACK_WIDTH - CLOCK_SHADOW_WIDTH;
const CLOCK_HANDLE_RADIUS: f64 = CLOCK_INNER_RADIUS + CLOCK_TRACK_WIDTH / 2.0;

fn clock_fmt(value: f64) -> String {
    let rounded = (value * 1_000_000.0).round() / 1_000_000.0;
    if (rounded - rounded.round()).abs() < 1e-9 {
        format!("{}", rounded.round() as i64)
    } else {
        let mut text = format!("{rounded:.6}");
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
        text
    }
}

fn clock_angle_position(degree: f64, radius: f64) -> (f64, f64) {
    let reversed = if degree == 0.0 { 0.0 } else { 360.0 - degree };
    let converted = (270.0 + reversed).rem_euclid(360.0);
    let radians = converted.to_radians();
    (
        CLOCK_SLIDER_SIZE / 2.0 + radians.cos() * radius,
        CLOCK_SLIDER_SIZE / 2.0 - radians.sin() * radius,
    )
}

fn clock_arc_path(start_angle: f64, mut end_angle: f64) -> String {
    if (start_angle % 360.0 - end_angle % 360.0).abs() < 1e-9
        && (start_angle - end_angle).abs() > 1e-9
    {
        end_angle -= 0.001;
    }
    let large_arc = if end_angle - start_angle >= 180.0 {
        1
    } else {
        0
    };
    let inner_radius = CLOCK_INNER_RADIUS;
    let outer_radius = inner_radius + CLOCK_TRACK_WIDTH;
    let half = CLOCK_TRACK_WIDTH / 2.0;
    let inner_start = clock_angle_position(start_angle, inner_radius);
    let inner_end = clock_angle_position(end_angle, inner_radius);
    let outer_start = clock_angle_position(end_angle, outer_radius);
    let outer_end = clock_angle_position(start_angle, outer_radius);
    format!(
        "M {},{} A {} {} 0 {} 1 {},{} A {} {} 0 {} 0 {},{} A {} {} 0 {} 0 {},{} A {} {} 0 {} 0 {},{} Z",
        clock_fmt(inner_start.0),
        clock_fmt(inner_start.1),
        clock_fmt(inner_radius),
        clock_fmt(inner_radius),
        large_arc,
        clock_fmt(inner_end.0),
        clock_fmt(inner_end.1),
        clock_fmt(half),
        clock_fmt(half),
        large_arc,
        clock_fmt(outer_start.0),
        clock_fmt(outer_start.1),
        clock_fmt(outer_radius),
        clock_fmt(outer_radius),
        large_arc,
        clock_fmt(outer_end.0),
        clock_fmt(outer_end.1),
        clock_fmt(half),
        clock_fmt(half),
        large_arc,
        clock_fmt(inner_start.0),
        clock_fmt(inner_start.1),
    )
}

fn clock_event_value_at(
    target: Option<web_sys::EventTarget>,
    client_x: f64,
    client_y: f64,
) -> Option<f64> {
    let target = target?;
    let element = target.dyn_into::<web_sys::Element>().ok()?;
    let rect = element.get_bounding_client_rect();
    let width = rect.width().max(1.0);
    let height = rect.height().max(1.0);
    let x = (client_x - rect.left()) * (CLOCK_SLIDER_SIZE / width);
    let y = (client_y - rect.top()) * (CLOCK_SLIDER_SIZE / height);
    let dx = x - CLOCK_SLIDER_SIZE / 2.0;
    let dy = CLOCK_SLIDER_SIZE / 2.0 - y;
    let mut theta = dy.atan2(dx);
    if theta < 0.0 {
        theta += std::f64::consts::TAU;
    }
    let degree = theta.to_degrees();
    let reversed = if degree == 0.0 { 0.0 } else { 360.0 - degree };
    let angle = (270.0 + reversed).rem_euclid(360.0);
    Some((angle / 360.0 * 100.0).clamp(0.0, 100.0))
}

fn clock_event_value(ev: &web_sys::MouseEvent) -> Option<f64> {
    clock_event_value_at(
        ev.current_target(),
        ev.client_x() as f64,
        ev.client_y() as f64,
    )
}

fn clock_touch_value(ev: &web_sys::TouchEvent) -> Option<f64> {
    let touch = ev
        .touches()
        .get(0)
        .or_else(|| ev.changed_touches().get(0))?;
    clock_event_value_at(
        ev.current_target(),
        touch.client_x() as f64,
        touch.client_y() as f64,
    )
}

#[component]
fn ClockCircularSlider(
    value: Signal<f64>,
    on_change: Callback<f64>,
    arc_color: &'static str,
    arc_background_color: &'static str,
    #[prop(default = 1.0)] wheel_step: f64,
    #[prop(into)] aria_label: String,
) -> impl IntoView {
    let dragging = RwSignal::new(false);
    let handle_angle = move || value.get().clamp(0.0, 100.0) * 3.6;
    let active_path = move || clock_arc_path(0.0, handle_angle());
    let background_path = move || clock_arc_path(handle_angle(), 360.0);
    let handle_position = move || clock_angle_position(handle_angle(), CLOCK_HANDLE_RADIUS);
    let handle_x = move || clock_fmt(handle_position().0);
    let handle_y = move || clock_fmt(handle_position().1);

    let on_mousedown = move |ev: web_sys::MouseEvent| {
        ev.prevent_default();
        dragging.set(true);
        if let Some(next) = clock_event_value(&ev) {
            on_change.run(next);
        }
    };
    let on_mousemove = move |ev: web_sys::MouseEvent| {
        if dragging.get_untracked()
            && let Some(next) = clock_event_value(&ev)
        {
            on_change.run(next);
        }
    };
    let on_mouseenter = move |ev: web_sys::MouseEvent| {
        if ev.buttons() == 1 {
            dragging.set(true);
            if let Some(next) = clock_event_value(&ev) {
                on_change.run(next);
            }
        }
    };
    let on_touchstart = move |ev: web_sys::TouchEvent| {
        ev.prevent_default();
        dragging.set(true);
        if let Some(next) = clock_touch_value(&ev) {
            on_change.run(next);
        }
    };
    let on_touchmove = move |ev: web_sys::TouchEvent| {
        if dragging.get_untracked() {
            ev.prevent_default();
            if let Some(next) = clock_touch_value(&ev) {
                on_change.run(next);
            }
        }
    };
    let on_touchend = move |ev: web_sys::TouchEvent| {
        ev.prevent_default();
        dragging.set(false);
    };
    let on_wheel = move |ev: web_sys::WheelEvent| {
        ev.prevent_default();
        let delta = if ev.delta_y() != 0.0 {
            ev.delta_y()
        } else {
            ev.delta_x()
        };
        if delta == 0.0 {
            return;
        }
        let step = if delta > 0.0 { wheel_step } else { -wheel_step };
        let next = (value.get_untracked() + step).clamp(0.0, 100.0);
        on_change.run(next);
    };
    view! {
        <svg class="clock-slider" width="125" height="125" role="slider"
            aria-label=aria_label
            aria-valuemin="0" aria-valuemax="100"
            aria-valuenow=move || format!("{:.0}", value.get())
            on:mousedown=on_mousedown
            on:mousemove=on_mousemove
            on:mouseup=move |_| dragging.set(false)
            on:mouseleave=move |_| dragging.set(false)
            on:mouseenter=on_mouseenter
            on:touchstart=on_touchstart
            on:touchmove=on_touchmove
            on:touchend=on_touchend
            on:touchcancel=on_touchend
            on:wheel=on_wheel>
            <path d=background_path fill=arc_background_color />
            <path d=active_path fill=arc_color />
            <circle class="clock-slider-handle" r="8"
                cx=handle_x
                cy=handle_y
                fill="#ffffff" />
        </svg>
    }
}

#[component]
pub(super) fn TimePickerModal(#[prop(into)] on_close: Callback<()>) -> impl IntoView {
    let store = expect_context::<Store>();
    let initial = store.data.with_untracked(|data| data.editor.time);
    let hours = RwSignal::new(initial[0] as f64);
    let minutes = RwSignal::new(initial[1] as f64);
    let clock24 = store.data.with_untracked(|data| data.state.clock24);
    let hours_slider = Signal::derive(move || hours.get() * 25.0 / 6.0);
    let minutes_slider = Signal::derive(move || minutes.get() * 5.0 / 3.0);
    let on_hours_change = Callback::new(move |value: f64| hours.set(5.999 * value / 25.0));
    let on_minutes_change = Callback::new(move |value: f64| minutes.set(2.99 * value / 5.0));
    let display_hours = move || {
        let hour = hours.get().floor() as i32;
        let shown = if clock24 {
            hour
        } else {
            let wrapped = hour % 12;
            if wrapped == 0 { 12 } else { wrapped }
        };
        format!("{shown:02}")
    };
    let display_minutes = move || format!("{:02}", minutes.get().floor() as i32);
    let suffix = move || {
        if hours.get().floor() as i32 >= 12 {
            "  PM"
        } else {
            "  AM"
        }
    };
    let close = move |_| on_close.run(());
    let close_modal = move || on_close.run(());
    let accept = move |_| {
        let hour = (hours.get().floor() as i32).clamp(0, 23) as u8;
        let minute = (minutes.get().floor() as i32).clamp(0, 59) as u8;
        store.data.update(|data| data.editor.time = [hour, minute]);
        on_close.run(());
    };
    modal_shell!(
        no_close;
        z = "1020",
        box_class = "modal-box clock-modal",
        close = close_modal,
        {
            <div class="clock-modal-header">
                "Set Time"
                <button type="button" class="clock-modal-close" aria-label="Close" title="Close" on:click=close>"×"</button>
            </div>
            <div class="clock-modal-body" on:mousedown=|ev| ev.prevent_default()>
                <table class="clock-table">
                    <tbody>
                        <tr>
                            <td>
                                <div class="clock-center">
                                    <ClockCircularSlider value=hours_slider on_change=on_hours_change
                                        arc_color="#690" arc_background_color="#aaa"
                                        wheel_step=25.0 / 6.0 aria_label="Hours" />
                                </div>
                            </td>
                            <td></td>
                            <td>
                                <div class="clock-center">
                                    <ClockCircularSlider value=minutes_slider on_change=on_minutes_change
                                        arc_color="blue" arc_background_color="gray"
                                        wheel_step=5.0 / 3.0 aria_label="Minutes" />
                                </div>
                            </td>
                        </tr>
                        <tr>
                            <td>
                                <div class="clock-center">
                                    <span class="clock-value">{display_hours}</span>
                                    <div class="clock-stepper">
                                        <button type="button" class="clock-arrow-btn" aria-label="Increase hours"
                                            on:click=move |_| hours.update(|hour| *hour = (*hour + 1.0) % 24.0)>
                                            <LucideIcon icon=Icon::ChevronUp size=16 />
                                        </button>
                                        <button type="button" class="clock-arrow-btn" aria-label="Decrease hours"
                                            on:click=move |_| hours.update(|hour| {
                                                *hour = if *hour == 0.0 { 23.0 } else { ((*hour - 1.0) % 24.0).abs() };
                                            })>
                                            <LucideIcon icon=Icon::ChevronDown size=16 />
                                        </button>
                                    </div>
                                </div>
                            </td>
                            <td>
                                <div class="clock-center">
                                    <span class="clock-value">":"</span>
                                </div>
                            </td>
                            <td>
                                <div class="clock-center">
                                    <span class="clock-value">{display_minutes}</span>
                                    <div class="clock-stepper">
                                        <button type="button" class="clock-arrow-btn" aria-label="Increase minutes"
                                            on:click=move |_| minutes.update(|minute| *minute = (*minute + 1.0) % 60.0)>
                                            <LucideIcon icon=Icon::ChevronUp size=16 />
                                        </button>
                                        <button type="button" class="clock-arrow-btn" aria-label="Decrease minutes"
                                            on:click=move |_| minutes.update(|minute| {
                                                *minute = if *minute == 0.0 { 59.0 } else { (*minute - 1.0).max(0.0) };
                                            })>
                                            <LucideIcon icon=Icon::ChevronDown size=16 />
                                        </button>
                                    </div>
                                    {move || if clock24 {
                                        None
                                    } else {
                                        Some(view! { <span class="clock-suffix">{suffix()}</span> })
                                    }}
                                </div>
                            </td>
                        </tr>
                    </tbody>
                </table>
            </div>
            <div class="clock-modal-footer">
                <button type="button" class="btn btn-primary" style="margin-right: 12px;" on:click=accept>"OK"</button>
                <button type="button" class="btn btn-ghost" on:click=close>"Cancel"</button>
            </div>
        }
    );
}

const HOUR_RULER_WIDTH: f64 = 236.0;
const HOUR_RULER_STEP: f64 = 26.0;

fn hour_ruler_offset_at(target: Option<web_sys::EventTarget>, client_x: f64) -> Option<f64> {
    let target = target?;
    let element = target.dyn_into::<web_sys::Element>().ok()?;
    let rect = element.get_bounding_client_rect();
    let width = rect.width().max(1.0);
    let x = (client_x - rect.left()) * (HOUR_RULER_WIDTH / width);
    Some(x - HOUR_RULER_WIDTH / 2.0)
}

fn hour_ruler_offset(ev: &web_sys::MouseEvent) -> Option<f64> {
    hour_ruler_offset_at(ev.current_target(), ev.client_x() as f64)
}

fn hour_ruler_touch_offset(ev: &web_sys::TouchEvent) -> Option<f64> {
    let touch = ev
        .touches()
        .get(0)
        .or_else(|| ev.changed_touches().get(0))?;
    hour_ruler_offset_at(ev.current_target(), touch.client_x() as f64)
}

fn apply_timer_digit(
    digits: &mut String,
    focus: u8,
    ch: char,
    hours: &mut f64,
    minutes: &mut f64,
    seconds: &mut f64,
) {
    if !ch.is_ascii_digit() {
        return;
    }
    let candidate = format!("{digits}{ch}");
    let limit = if focus == 0 { u64::MAX } else { 59 };
    let (next_digits, value) = match candidate.parse::<u64>() {
        Ok(value) if value <= limit && candidate.len() <= 6 => (candidate, value),
        _ => (ch.to_string(), ch.to_digit(10).unwrap_or(0) as u64),
    };
    *digits = next_digits;
    match focus {
        0 => *hours = value as f64,
        1 => *minutes = value as f64,
        2 => *seconds = value as f64,
        _ => {}
    }
}

#[component]
fn InfiniteHourRuler(value: RwSignal<f64>) -> impl IntoView {
    let dragging = RwSignal::new(false);
    let last_x = RwSignal::new(0.0f64);
    let on_mousedown = move |ev: web_sys::MouseEvent| {
        ev.prevent_default();
        dragging.set(true);
        last_x.set(ev.client_x() as f64);
        if let Some(offset) = hour_ruler_offset(&ev) {
            value.update(|v| *v = (*v + offset / HOUR_RULER_STEP).max(0.0).round());
        }
    };
    let on_mousemove = move |ev: web_sys::MouseEvent| {
        if !dragging.get_untracked() {
            return;
        }
        let x = ev.client_x() as f64;
        let delta = x - last_x.get_untracked();
        last_x.set(x);
        if delta != 0.0 {
            value.update(|v| *v = (*v - delta / HOUR_RULER_STEP).max(0.0));
        }
    };
    let on_mouseup = move |_| {
        if dragging.get_untracked() {
            dragging.set(false);
            value.update(|v| *v = v.round().max(0.0));
        }
    };
    let on_mouseleave = move |_| {
        if dragging.get_untracked() {
            dragging.set(false);
            value.update(|v| *v = v.round().max(0.0));
        }
    };
    let on_touchstart = move |ev: web_sys::TouchEvent| {
        ev.prevent_default();
        dragging.set(true);
        let touch = ev.touches().get(0).or_else(|| ev.changed_touches().get(0));
        if let Some(touch) = touch {
            last_x.set(touch.client_x() as f64);
        }
        if let Some(offset) = hour_ruler_touch_offset(&ev) {
            value.update(|v| *v = (*v + offset / HOUR_RULER_STEP).max(0.0).round());
        }
    };
    let on_touchmove = move |ev: web_sys::TouchEvent| {
        if !dragging.get_untracked() {
            return;
        }
        ev.prevent_default();
        let Some(touch) = ev.touches().get(0).or_else(|| ev.changed_touches().get(0)) else {
            return;
        };
        let x = touch.client_x() as f64;
        let delta = x - last_x.get_untracked();
        last_x.set(x);
        if delta != 0.0 {
            value.update(|v| *v = (*v - delta / HOUR_RULER_STEP).max(0.0));
        }
    };
    let on_touchend = move |ev: web_sys::TouchEvent| {
        ev.prevent_default();
        if dragging.get_untracked() {
            dragging.set(false);
            value.update(|v| *v = v.round().max(0.0));
        }
    };
    let on_wheel = move |ev: web_sys::WheelEvent| {
        ev.prevent_default();
        let delta = if ev.delta_y() != 0.0 {
            ev.delta_y()
        } else {
            ev.delta_x()
        };
        if delta == 0.0 {
            return;
        }
        let step = if delta > 0.0 { 1.0 } else { -1.0 };
        value.update(|v| *v = (*v + step).max(0.0).round());
    };
    let ticks = move || {
        let current = value.get();
        let base = current.round() as i64;
        let first = (base - 10).max(0);
        let last = base + 10;
        (first..=last)
            .map(|tick| {
                let x = HOUR_RULER_WIDTH / 2.0 + (tick as f64 - current) * HOUR_RULER_STEP;
                let x_attr = format!("{x:.2}");
                let label = format!("{tick:02}");
                let selected = tick == base;
                let fill = if selected {
                    "var(--color-primary)"
                } else {
                    "currentColor"
                };
                let weight = if selected { "700" } else { "400" };
                view! {
                    <g>
                        <text x=x_attr.clone() y="20" text-anchor="middle" font-size="12"
                            font-weight=weight fill=fill>{label}</text>
                        <line x1=x_attr.clone() x2=x_attr y1="36" y2="58"
                            stroke=fill stroke-width="1.5" />
                    </g>
                }
            })
            .collect_view()
    };
    view! {
        <svg class="infinite-hour-ruler" width="236" height="68" viewBox="0 0 236 68"
            role="slider" aria-label="Hours" aria-valuemin="0"
            aria-valuenow=move || format!("{:.0}", value.get().round().max(0.0))
            on:mousedown=on_mousedown
            on:mousemove=on_mousemove
            on:mouseup=on_mouseup
            on:mouseleave=on_mouseleave
            on:touchstart=on_touchstart
            on:touchmove=on_touchmove
            on:touchend=on_touchend
            on:touchcancel=on_touchend
            on:wheel=on_wheel>
            <rect x="0" y="0" width="236" height="68" rx="8" fill="var(--color-base-200)" />
            <rect class="ruler-band" x="101" y="10" width="34" height="48" rx="6" />
            {ticks}
            <line class="ruler-center" x1="118" x2="118" y1="4" y2="14" />
            <line class="ruler-center" x1="118" x2="118" y1="54" y2="64" />
        </svg>
    }
}

#[component]
pub fn TimerPickerModal(#[prop(into)] on_close: Callback<()>, initial_focus: u8) -> impl IntoView {
    let store = expect_context::<Store>();
    let initial = store.data.with_untracked(|data| {
        (
            data.timer_editor.hours,
            data.timer_editor.minutes,
            data.timer_editor.seconds,
        )
    });
    let hours = RwSignal::new(initial.0 as f64);
    let minutes = RwSignal::new(initial.1 as f64);
    let seconds = RwSignal::new(initial.2 as f64);
    let focus = RwSignal::new(initial_focus.min(2));
    let digits = RwSignal::new(String::new());
    let digits_at = RwSignal::new(0.0f64);
    let minutes_slider = Signal::derive(move || minutes.get() * 5.0 / 3.0);
    let seconds_slider = Signal::derive(move || seconds.get() * 5.0 / 3.0);
    let on_minutes_change = Callback::new(move |value: f64| minutes.set(2.99 * value / 5.0));
    let on_seconds_change = Callback::new(move |value: f64| seconds.set(2.99 * value / 5.0));
    let display_hours = move || format!("{:02}", hours.get().round().max(0.0) as u64);
    let display_minutes = move || format!("{:02}", minutes.get().floor() as i32);
    let display_seconds = move || format!("{:02}", seconds.get().floor() as i32);
    let close = Callback::new(move |_| on_close.run(()));
    let close_modal = move || on_close.run(());
    let accept = Callback::new(move |_| {
        let hours_value = hours.get().round().max(0.0);
        let hours_u64 = if hours_value >= u64::MAX as f64 {
            u64::MAX
        } else {
            hours_value as u64
        };
        let minute_value = (minutes.get().floor() as i32).clamp(0, 59) as u64;
        let second_value = (seconds.get().floor() as i32).clamp(0, 59) as u64;
        store.data.update(|data| {
            data.timer_editor.hours = hours_u64;
            data.timer_editor.minutes = minute_value;
            data.timer_editor.seconds = second_value;
        });
        on_close.run(());
    });
    let key_handle = leptos::leptos_dom::helpers::window_event_listener(
        leptos::ev::keydown,
        move |ev: web_sys::KeyboardEvent| {
            let key = ev.key();
            if key == "Backspace" {
                ev.prevent_default();
                let now = js_sys::Date::now();
                let mut buffer = if now - digits_at.get_untracked() > 1200.0 {
                    String::new()
                } else {
                    digits.get_untracked()
                };
                buffer.pop();
                let value = buffer.parse::<u64>().unwrap_or(0);
                match focus.get_untracked() {
                    0 => hours.set(value as f64),
                    1 => minutes.set(value as f64),
                    _ => seconds.set(value as f64),
                }
                digits.set(buffer);
                digits_at.set(now);
                return;
            }
            if key == "Enter" {
                ev.prevent_default();
                accept.run(());
                return;
            }
            if key == "Tab" {
                ev.prevent_default();
                focus.update(|f| *f = (*f + 1) % 3);
                digits.set(String::new());
                return;
            }
            if key == "Escape" {
                ev.prevent_default();
                on_close.run(());
                return;
            }
            let digit = key
                .chars()
                .next()
                .filter(|c| c.is_ascii_digit())
                .or_else(|| match ev.code().as_str() {
                    "Numpad0" | "Digit0" => Some('0'),
                    "Numpad1" | "Digit1" => Some('1'),
                    "Numpad2" | "Digit2" => Some('2'),
                    "Numpad3" | "Digit3" => Some('3'),
                    "Numpad4" | "Digit4" => Some('4'),
                    "Numpad5" | "Digit5" => Some('5'),
                    "Numpad6" | "Digit6" => Some('6'),
                    "Numpad7" | "Digit7" => Some('7'),
                    "Numpad8" | "Digit8" => Some('8'),
                    "Numpad9" | "Digit9" => Some('9'),
                    _ => None,
                });
            if let Some(ch) = digit {
                ev.prevent_default();
                let now = js_sys::Date::now();
                let mut buffer = if now - digits_at.get_untracked() > 1200.0 {
                    String::new()
                } else {
                    digits.get_untracked()
                };
                let current_focus = focus.get_untracked();
                let (mut h, mut m, mut s) = (
                    hours.get_untracked(),
                    minutes.get_untracked(),
                    seconds.get_untracked(),
                );
                apply_timer_digit(&mut buffer, current_focus, ch, &mut h, &mut m, &mut s);
                hours.set(h);
                minutes.set(m);
                seconds.set(s);
                digits.set(buffer);
                digits_at.set(now);
            }
        },
    );
    on_cleanup(move || key_handle.remove());
    modal_shell!(
        no_close;
        z = "1020",
        box_class = "modal-box clock-modal timer-picker-modal",
        close = close_modal,
        {
            <div class="clock-modal-header">
                "Set Timer"
                <button type="button" class="clock-modal-close" aria-label="Close" title="Close"
                    on:click=move |_| close.run(())>"×"</button>
            </div>
            <div class="clock-modal-body" on:mousedown=move |ev| {
                ev.prevent_default();
                digits.set(String::new());
            }>
                <div class="timer-hours">
                    <span class="timer-hours-label">"Hours"</span>
                    <div class="timer-hour-row">
                        <button type="button"
                            class=move || if focus.get() == 0 {
                                "clock-value clock-value-button active"
                            } else {
                                "clock-value clock-value-button"
                            }
                            on:click=move |_| {
                                focus.set(0);
                                digits.set(String::new());
                            }>{display_hours}</button>
                        <InfiniteHourRuler value=hours />
                    </div>
                </div>
                <table class="clock-table">
                    <tbody>
                        <tr>
                            <td>
                                <div class="clock-center">
                                    <ClockCircularSlider value=minutes_slider on_change=on_minutes_change
                                        arc_color="blue" arc_background_color="gray"
                                        wheel_step=5.0 / 3.0 aria_label="Minutes" />
                                </div>
                            </td>
                            <td></td>
                            <td>
                                <div class="clock-center">
                                    <ClockCircularSlider value=seconds_slider on_change=on_seconds_change
                                        arc_color="#690" arc_background_color="gray"
                                        wheel_step=5.0 / 3.0 aria_label="Seconds" />
                                </div>
                            </td>
                        </tr>
                        <tr>
                            <td>
                                <div class="clock-center">
                                    <button type="button"
                                        class=move || if focus.get() == 1 {
                                            "clock-value clock-value-button active"
                                        } else {
                                            "clock-value clock-value-button"
                                        }
                                        on:click=move |_| {
                                            focus.set(1);
                                            digits.set(String::new());
                                        }>{display_minutes}</button>
                                    <div class="clock-stepper">
                                        <button type="button" class="clock-arrow-btn" aria-label="Increase minutes"
                                            on:click=move |_| {
                                                focus.set(1);
                                                digits.set(String::new());
                                                minutes.update(|minute| {
                                                    *minute = (minute.floor() + 1.0) % 60.0;
                                                });
                                            }>
                                            <LucideIcon icon=Icon::ChevronUp size=16 />
                                        </button>
                                        <button type="button" class="clock-arrow-btn" aria-label="Decrease minutes"
                                            on:click=move |_| {
                                                focus.set(1);
                                                digits.set(String::new());
                                                minutes.update(|minute| {
                                                    let current = minute.floor();
                                                    *minute = if current == 0.0 { 59.0 } else { current - 1.0 };
                                                });
                                            }>
                                            <LucideIcon icon=Icon::ChevronDown size=16 />
                                        </button>
                                    </div>
                                </div>
                            </td>
                            <td>
                                <div class="clock-center">
                                    <span class="clock-value">":"</span>
                                </div>
                            </td>
                            <td>
                                <div class="clock-center">
                                    <button type="button"
                                        class=move || if focus.get() == 2 {
                                            "clock-value clock-value-button active"
                                        } else {
                                            "clock-value clock-value-button"
                                        }
                                        on:click=move |_| {
                                            focus.set(2);
                                            digits.set(String::new());
                                        }>{display_seconds}</button>
                                    <div class="clock-stepper">
                                        <button type="button" class="clock-arrow-btn" aria-label="Increase seconds"
                                            on:click=move |_| {
                                                focus.set(2);
                                                digits.set(String::new());
                                                seconds.update(|second| {
                                                    *second = (second.floor() + 1.0) % 60.0;
                                                });
                                            }>
                                            <LucideIcon icon=Icon::ChevronUp size=16 />
                                        </button>
                                        <button type="button" class="clock-arrow-btn" aria-label="Decrease seconds"
                                            on:click=move |_| {
                                                focus.set(2);
                                                digits.set(String::new());
                                                seconds.update(|second| {
                                                    let current = second.floor();
                                                    *second = if current == 0.0 { 59.0 } else { current - 1.0 };
                                                });
                                            }>
                                            <LucideIcon icon=Icon::ChevronDown size=16 />
                                        </button>
                                    </div>
                                </div>
                            </td>
                        </tr>
                    </tbody>
                </table>
                <div class="timer-hint">
                    "Type digits or numpad · Tab switches field · Enter confirms"
                </div>
            </div>
            <div class="clock-modal-footer">
                <button type="button" class="btn btn-ghost" on:click=move |_| close.run(())>"Cancel"</button>
                <button type="button" class="btn btn-primary" on:click=move |_| accept.run(())>"OK"</button>
            </div>
        }
    );
}
