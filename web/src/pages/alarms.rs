use std::future::Future;
use std::pin::Pin;

use leptos::prelude::*;
use leptos::wasm_split::SplitLoaderError;
use untamo_core::models::*;

use crate::clock::{AnimatedClock, ClockSlot};
use crate::components::HoldToSnoozeButton;
use crate::icons::{DeviceIcon, Icon, LucideIcon};
use crate::state::{
    Modal, Route, Store, alarm_time_label, alarm_weekday_label, map_devices, sorted_visible_alarms,
};
use crate::ui::input_checked;

#[component]
pub fn WelcomePage() -> impl IntoView {
    let store = expect_context::<Store>();
    let device_menu_open = RwSignal::new(false);
    let screen_name = move || store.data.with(|data| data.state.user.screen_name.clone());
    let clock24 = move || store.data.with(|data| data.state.clock24);

    view! {
        <div class="flex flex-col items-center">
            <h2 class="text-lg font-bold" style="margin: 2%;">
                {move || {
                    let name = screen_name();
                    if name.is_empty() {
                        "Welcome!".to_owned()
                    } else {
                        format!("Welcome, {name}!")
                    }
                }}
            </h2>
            <div class="divider my-1"></div>
            <div style="margin: 20px;">
                <b>"Time Format"</b>
                <div class="flex flex-col gap-3">
                    <div class="flex items-center justify-center gap-4">
                        <label class="flex items-center gap-2 cursor-pointer">
                            <input type="radio" class="radio radio-primary" name="timeFormat"
                                checked=clock24
                                on:change=move |_| store.set_clock24(true) />
                            <span>"24 h"</span>
                        </label>
                        <label class="flex items-center gap-2 cursor-pointer">
                            <input type="radio" class="radio radio-primary" name="timeFormat"
                                checked=move || !clock24()
                                on:change=move |_| store.set_clock24(false) />
                            <span>"12 h"</span>
                        </label>
                    </div>
                </div>
            </div>
            <div class="divider my-1"></div>
            <div class="flex flex-col items-center gap-3" style="margin: 20px;">
                {move || {
                    let devices = store.data.with(|data| data.state.devices.clone());
                    let current = store.data.with(|data| data.state.current_device.clone());
                    if devices.is_empty() {
                        view! {
                            <button id="add-device-button" class="btn btn-success" style="width: min(300px, 60vw);"
                                on:click=move |_| store.open_modal(Modal::AddDevice)>
                                "Add a device"
                            </button>
                        }.into_any()
                    } else {
                        let devices_for_label = devices.clone();
                        let devices_for_list = devices.clone();
                        view! {
                            <div
                                class=move || if device_menu_open.get() { "dropdown dropdown-open" } else { "dropdown" }
                                style="width: min(500px, 80vw);"
                            >
                                <button type="button" class="btn btn-outline w-full flex justify-between items-center"
                                    aria-expanded=move || device_menu_open.get().to_string()
                                    on:click=move |_| device_menu_open.update(|open| *open = !*open)>
                                    <span>
                                        {move || {
                                            let current = current.clone();
                                            devices_for_label.iter().find(|d| Some(&d.id) == current.as_ref())
                                                .map(|d| d.device_name.clone())
                                                .unwrap_or_else(|| "Select a Device".to_owned())
                                        }}
                                    </span>
                                    <LucideIcon icon=Icon::ChevronDown size=16 />
                                </button>
                                {move || if device_menu_open.get() {
                                    Some(view! {
                                        <ul class="dropdown-content z-[1] menu p-2 shadow bg-base-100 rounded-box w-full">
                                            {devices_for_list.iter().map(|device| {
                                                let id = device.id.clone();
                                                let name = device.device_name.clone();
                                                let device_type = device.device_type;
                                                view! {
                                                    <li>
                                                        <a href="#" role="menuitem" on:click=move |ev| {
                                                            ev.prevent_default();
                                                            store.set_current_device(id.clone());
                                                            device_menu_open.set(false);
                                                        }>
                                                            <span class="text-center">{name}</span>
                                                            <DeviceIcon device=device_type size=16 />
                                                        </a>
                                                    </li>
                                                }
                                            }).collect_view()}
                                        </ul>
                                    })
                                } else {
                                    None
                                }}
                            </div>
                            <span>"or"</span>
                            <button id="add-device-button" class="btn btn-success" style="width: min(360px, 70vw);"
                                on:click=move |_| store.open_modal(Modal::AddDevice)>
                                "Add a device"
                            </button>
                        }.into_any()
                    }
                }}
            </div>
        </div>
    }
}

#[component]
pub fn AlarmsPage() -> impl IntoView {
    let store = expect_context::<Store>();
    let expanded = RwSignal::new(None::<String>);

    view! {
        <div>
            {move || {
                let has_current = store.data.with(|data| data.state.current_device.is_some());
                if !has_current {
                    return view! {
                        <div class="flex flex-col items-center gap-3 p-6">
                            <p>"No device selected."</p>
                            <button class="btn btn-primary" on:click=move |_| store.navigate(Route::Welcome)>
                                "Choose a device"
                            </button>
                        </div>
                    }.into_any();
                }
                let data = store.data.get();
                let alarms = sorted_visible_alarms(&data.state);
                let card_colors = data.state.card_colors.clone();
                let clock24 = data.state.clock24;
                let devices = data.state.devices.clone();
                let items = alarms.into_iter().enumerate().map(|(index, alarm)| {
                    let id_toggle = alarm.id.clone();
                    let id_edit = alarm.id.clone();
                    let id_delete = alarm.id.clone();
                    let id_card = alarm.id.clone();
                    let id_tap = alarm.id.clone();
                    let id_key = alarm.id.clone();
                    let card_label = alarm.label.clone();
                    let card_class = move || {
                        if expanded.get().as_deref() == Some(id_card.as_str()) {
                            "card shadow-sm mb-1 cursor-pointer alarm-card expanded".to_owned()
                        } else {
                            "card shadow-sm mb-1 cursor-pointer alarm-card".to_owned()
                        }
                    };
                    let bg = if !alarm.active {
                        card_colors.inactive.clone()
                    } else if index % 2 == 0 {
                        card_colors.odd.clone()
                    } else {
                        card_colors.even.clone()
                    };
                    let countdown = {
                        let milliseconds = untamo_core::domain::alarm_time::time_to_next_alarm(&alarm);
                        let seconds = ((milliseconds.max(0) as f64) / 1000.0).round() as i64;
                        format!(
                            " ({})",
                            untamo_core::domain::alarm_time::format_remaining_clock(seconds)
                        )
                    };
                    let occurrence = format!(
                        "{}: ",
                        untamo_core::domain::formatting::capitalize(alarm.occurrence.as_str())
                    );
                    let label = alarm.label.clone();
                    let time_label = alarm_time_label(&alarm, clock24);
                    let device_names = map_devices(&devices, &alarm.devices);
                    let weekday = alarm_weekday_label(&alarm);
                    let weekday_title = if alarm.occurrence == AlarmCases::Weekly
                        || alarm.occurrence == AlarmCases::Daily
                    {
                        "Weekdays"
                    } else {
                        "Date"
                    };
                    let active = alarm.active;
                    view! {
                        <div class=card_class id=format!("alarmCardContainer-{index}")
                            style=format!("background-color: {bg}; margin-bottom: 8px;")
                            tabindex="0"
                            aria-label=format!("Alarm {card_label}")
                            on:click=move |_| {
                                expanded.update(|current| {
                                    if current.as_deref() == Some(id_tap.as_str()) {
                                        *current = None;
                                    } else {
                                        *current = Some(id_tap.clone());
                                    }
                                });
                            }
                            on:keydown=move |ev: web_sys::KeyboardEvent| {
                                if ev.key() == "Enter" || ev.key() == " " {
                                    ev.prevent_default();
                                    expanded.update(|current| {
                                        if current.as_deref() == Some(id_key.as_str()) {
                                            *current = None;
                                        } else {
                                            *current = Some(id_key.clone());
                                        }
                                    });
                                }
                            }>
                            <div class="card-body p-2">
                                <div class="text-sm">
                                    {occurrence} <strong>{label}</strong>
                                    <span class="text-xs ml-1 opacity-70 alarm-countdown">{countdown}</span>
                                </div>
                                <div class="flex items-center justify-around gap-2 flex-wrap">
                                    <div class="text-2xl font-bold uppercase">{time_label}</div>
                                    <div>
                                        <div class="text-xs font-semibold uppercase">"Devices"</div>
                                        <div class="text-sm pt-1">{device_names}</div>
                                    </div>
                                    <div>
                                        <div class="text-xs font-semibold uppercase">{weekday_title}</div>
                                        <div class="text-sm pt-1">{weekday}</div>
                                    </div>
                                </div>
                                <div class="alarm-actions flex items-center justify-around mt-2 pt-2 border-t border-black/10">
                                    <div class="flex flex-col items-center gap-1">
                                        <span class="text-xs font-semibold uppercase">"Edit"</span>
                                        <button class="btn btn-xs btn-warning" aria-label="Edit alarm" title="Edit alarm"
                                            on:click=move |ev: web_sys::MouseEvent| {
                                                ev.stop_propagation();
                                                store.open_edit_alarm(id_edit.clone());
                                            }>
                                            <LucideIcon icon=Icon::Pencil size=12 />
                                        </button>
                                    </div>
                                    <div class="flex flex-col items-center gap-1">
                                        <span class="text-xs font-semibold uppercase">"Active"</span>
                                        <input type="checkbox" class="toggle toggle-sm"
                                            prop:checked=active
                                            on:click=move |ev: web_sys::MouseEvent| ev.stop_propagation()
                                            on:change=move |_| store.toggle_alarm(id_toggle.clone()) />
                                    </div>
                                    <div class="flex flex-col items-center gap-1">
                                        <span class="text-xs font-semibold uppercase">"Delete"</span>
                                        <button class="btn btn-xs btn-error" aria-label="Delete alarm" title="Delete alarm"
                                            on:click=move |ev: web_sys::MouseEvent| {
                                                ev.stop_propagation();
                                                store.open_modal(Modal::DeleteAlarm(id_delete.clone()));
                                            }>
                                            <LucideIcon icon=Icon::Trash size=12 />
                                        </button>
                                    </div>
                                </div>
                            </div>
                        </div>
                    }
                }).collect_view();
                view! {
                    <div class="mx-auto w-full max-w-[80%] px-4" style="padding-bottom: 80px;">
                        {items}
                    </div>
                    <button
                        class=move || format!("btn btn-circle btn-lg shadow-lg alarm-fab {}", if store.data.with(|d| d.state.is_light) { "btn-success" } else { "btn-primary" })
                        style=move || {
                            let extra = store.data.with(|d| {
                                if d.state.nav_bar_top { 0 } else { d.state.height }
                            });
                            format!("bottom: calc(5vh + {extra}px);")
                        }
                        aria-label="Add alarm" title="Add alarm"
                        on:click=move |_| store.open_add_alarm()
                    >
                        <span class="text-white"><LucideIcon icon=Icon::Plus size=24 /></span>
                    </button>
                }.into_any()
            }}
        </div>
    }
}

#[component]
pub fn PlayAlarmPage() -> impl IntoView {
    let store = expect_context::<Store>();
    // Memoize the ringing alarm so the one-second `data.now` tick does not
    // recreate the AnimatedClock child (which would reset its seek timer).
    let ringing = Memo::new(move |_| store.data.with(|data| data.ringing_alarm.clone()));
    let turn_off = RwSignal::new(false);
    view! {
        <div class="flex flex-col items-center gap-4 pt-20">
            {move || {
                let alarm = ringing.get();
                if let Some(alarm) = alarm {
                    let time = alarm_time_label(&alarm, true);
                    view! {
                        <h1 class="text-5xl font-bold text-red-500 AlarmMessage" style="text-shadow: 2px 4px #ff0000;">
                            {alarm.label.clone()}
                            <span class="text-sm ml-2" style="text-shadow: 1px 1px #ff0000;">
                                {format!("({time})")}
                            </span>
                        </h1>
                        <h3 class="text-lg font-medium">"Snooze the Alarm by clicking the clock below"</h3>
                        <HoldToSnoozeButton
                            id="Snooze-Button"
                            class="btn btn-circle p-2"
                            title="Press and hold to snooze"
                            style="width: 220px; height: 220px; min-height: 220px; border-radius: 50%; background: radial-gradient(circle, rgba(145,201,179,1) 0%, rgba(9,9,121,1) 0%, rgba(108,27,160,0.79) 0%, rgba(136,32,171,1) 30%, rgba(16,23,135,1) 73%, rgba(50,96,210,1) 99%);"
                        >
                            <span style="width: 60%; aspect-ratio: 222.62 / 303.61; pointer-events: none;">
                                <AnimatedClock variant=ClockSlot::Alarm mode=Signal::derive(|| "ring") alarm_time=alarm.time />
                            </span>
                        </HoldToSnoozeButton>
                        <div class="flex flex-col items-center gap-2 mt-4">
                            <label class="font-bold">"Turn alarm OFF"</label>
                            <input type="checkbox" class="toggle toggle-lg"
                                prop:checked=move || turn_off.get()
                                on:change=move |ev| {
                                    let checked = input_checked(&ev);
                                    turn_off.set(false);
                                    if checked {
                                        store.attempt_turn_off_alarm();
                                    }
                                } />
                        </div>
                    }.into_any()
                } else {
                    view! {
                        <div class="flex flex-col items-center gap-3">
                            <p>"No alarm is ringing."</p>
                            <button class="btn btn-primary" on:click=move |_| store.navigate(Route::Alarms)>"Back to Alarms"</button>
                        </div>
                    }.into_any()
                }
            }}
        </div>
    }
}

#[component]
fn AlarmsRouteArea() -> impl IntoView {
    let store = expect_context::<Store>();
    move || match store.route.get() {
        Route::Welcome => view! { <WelcomePage /> }.into_any(),
        Route::PlayAlarm => view! { <PlayAlarmPage /> }.into_any(),
        _ => view! { <AlarmsPage /> }.into_any(),
    }
}

#[cfg_attr(not(test), leptos::wasm_split::wasm_split(alarms_area, wasm_split_path = ::leptos::wasm_split, fallible))]
fn load_alarms_area() -> Result<AnyView, SplitLoaderError> {
    Ok(view! { <AlarmsRouteArea /> }.into_any())
}

fn boxed_load_alarms_area()
-> Pin<Box<dyn Future<Output = Result<AnyView, SplitLoaderError>> + Send>> {
    #[cfg(not(test))]
    {
        Box::pin(load_alarms_area())
    }
    #[cfg(test)]
    {
        Box::pin(async { load_alarms_area() })
    }
}

#[component]
pub fn LazyAlarmsArea() -> impl IntoView {
    view! { <super::LazyArea loader=boxed_load_alarms_area loading="Loading alarms…" /> }
}
