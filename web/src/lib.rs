mod api;
mod clock;
mod components;
mod emoji;
mod icons;
mod modals;
mod pages;
mod state;
mod ui;

use leptos::prelude::*;

use crate::modals::ModalHost;
#[cfg(feature = "admin")]
use crate::pages::LazyAdminArea;
use crate::pages::{CluelessPage, LazyAlarmsArea, LazyAuthArea, LazyTimersArea};
use gloo_timers::callback::Timeout;

use crate::clock::{AnimatedClock, ClockSlot};
use crate::icons::{Icon, LucideIcon};
use untamo_core::domain::alarm_time::{time_for_next_alarm, time_to_next_alarm, time_to_units};
use untamo_core::models::Alarm;

#[cfg(feature = "admin")]
use crate::state::format_countdown;
use crate::state::{Modal, Route, Store, ToastKind, alarm_time_label, init_browser_navigation};

#[cfg(test)]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    #[cfg(debug_assertions)]
    {
        use std::panic;
        panic::set_hook(Box::new(|info| {
            web_sys::console::error_1(&format!("untamo panic: {info}").into());
        }));
    }
    leptos::mount::mount_to_body(App);
    register_service_worker();
}

fn register_service_worker() {
    let Some(window) = web_sys::window() else {
        return;
    };
    let container = web_sys::Navigator::service_worker(&window.navigator());
    let promise = container.register("/sw.js");
    wasm_bindgen_futures::spawn_local(async move {
        if let Err(error) = wasm_bindgen_futures::JsFuture::from(promise).await {
            #[cfg(debug_assertions)]
            web_sys::console::warn_1(
                &format!("[pwa] service worker registration failed: {error:?}").into(),
            );
            let _ = error;
        }
    });
}

#[component]
fn App() -> impl IntoView {
    let store = Store::new();
    provide_context(store);
    init_browser_navigation(store);
    let main_style = move || {
        store.data.with(|data| {
            format!(
                "margin-top: {}px; margin-bottom: {}px; min-height: calc(100vh - {}px);",
                data.state.mt + 2,
                data.state.mb + data.state.height,
                data.state.mt + data.state.mb + data.state.height + 2
            )
        })
    };
    view! {
        <div class="App">
            <NavBar />
            <AlarmPop />
            <main id="App-Container" style=main_style>
                {move || match store.route.get() {
                    Route::Login
                    | Route::Register
                    | Route::Activate
                    | Route::ResetPassword => view! { <LazyAuthArea /> }.into_any(),
                    Route::Welcome | Route::Alarms | Route::PlayAlarm => {
                        view! { <LazyAlarmsArea /> }.into_any()
                    }
                    Route::Stopwatch | Route::Timers => {
                        view! { <LazyTimersArea /> }.into_any()
                    }
                    #[cfg(feature = "admin")]
                    Route::Admin | Route::Owner => view! { <LazyAdminArea /> }.into_any(),
                    Route::Clueless => view! { <CluelessPage /> }.into_any(),
                }}
            </main>
            <ModalHost />
            <TimerFinishedPop />
            <ToastHost />
        </div>
    }
}

#[component]
fn NavBar() -> impl IntoView {
    let store = expect_context::<Store>();
    let session_status = move || store.data.with(|data| data.session_status);
    let nav_top = move || store.data.with(|data| data.state.nav_bar_top);
    let nav_height = move || store.data.with(|data| data.state.height);
    let header_style = move || {
        let top = nav_top();
        let height = nav_height();
        if top {
            format!(
                "position: fixed; left: 0; right: 0; top: 0; height: {height}px; min-height: {height}px; z-index: 500; background: radial-gradient(circle, rgba(52,124,228,0.57) 50%, rgba(157,182,225,0) 100%); box-sizing: border-box;"
            )
        } else {
            format!(
                "position: fixed; left: 0; right: 0; bottom: 0; height: {height}px; min-height: {height}px; z-index: 500; background: radial-gradient(circle, rgba(52,124,228,0.57) 50%, rgba(157,182,225,0) 100%); box-sizing: border-box;"
            )
        }
    };
    let initials = move || {
        store.data.with(|data| {
            let name = if data.state.user.screen_name.trim().is_empty() {
                data.state.user.email.clone()
            } else {
                data.state.user.screen_name.clone()
            };
            name.split_whitespace()
                .filter_map(|part| part.chars().next())
                .take(2)
                .collect::<String>()
                .to_uppercase()
        })
    };
    #[cfg(feature = "admin")]
    let admin_active = move || {
        store
            .data
            .with(|data| !data.admin_token.is_empty() && data.admin_expire > data.now)
    };
    #[cfg(feature = "admin")]
    let admin_remaining = move || {
        store.data.with(|data| {
            if data.admin_expire > 0 {
                format_countdown(data.admin_expire, data.now)
            } else {
                String::new()
            }
        })
    };
    let logo_animate = RwSignal::new(false);
    let logo_generation = RwSignal::new(0u32);
    let start_logo_animation = move || {
        logo_animate.set(true);
        let generation = logo_generation.get_untracked().wrapping_add(1);
        logo_generation.set(generation);
        Timeout::new(2000, move || {
            if logo_generation.get_untracked() == generation {
                logo_animate.set(false);
            }
        })
        .forget();
    };
    let logo_clock_mode = Signal::derive(move || if logo_animate.get() { "hello" } else { "idle" });

    view! {
        <header id="NavBar" class="navbar px-2" style=header_style on:mousedown=move |ev| ev.prevent_default()>
            <div class="navbar-start">
                <button class="btn btn-ghost gap-2 px-2"
                    style=move || format!("height: {}px; min-height: {}px;", nav_height(), nav_height())
                    on:click=move |_| {
                        start_logo_animation();
                        store.open_modal(Modal::Settings);
                    }
                    on:mouseover=move |_| start_logo_animation()
                    on:mouseleave=move |_| logo_animate.set(false)
                    on:touchstart=move |_| start_logo_animation()>
                    <span class="inline-block"
                        style=move || format!(
                            "height: {}px; width: {}px; pointer-events: none;",
                            nav_height() as f64 * 0.9,
                            nav_height() as f64 * 0.9 * (222.62 / 303.61)
                        )>
                        <AnimatedClock variant=ClockSlot::Nav mode=logo_clock_mode live_time=true />
                    </span>
                    <span class="font-bold text-base hidden sm:inline">"Untamo"</span>
                </button>
            </div>
            <div class="navbar-end gap-1">
                {move || match session_status() {
                    untamo_core::models::SessionStatus::Valid => view! {
                        <div class="flex items-center gap-1">
                            <a href="/alarms" id="link-alarm" class="btn btn-ghost btn-sm font-bold"
                                on:click=move |ev| {
                                    ev.prevent_default();
                                    let route = store.route.get_untracked();
                                    if route == Route::Alarms {
                                        store.alarm_pop_open.update(|open| *open = !*open);
                                        return;
                                    }
                                    store.alarm_pop_open.set(false);
                                    let has_current = store
                                        .data
                                        .with_untracked(|data| data.state.current_device.is_some());
                                    let target = if route != Route::PlayAlarm && has_current {
                                        Route::Alarms
                                    } else if !has_current {
                                        Route::Welcome
                                    } else {
                                        Route::PlayAlarm
                                    };
                                    store.navigate(target);
                                }>
                                "Alarms"
                                {move || {
                                    if store.data.with(|data| data.ringing_alarm.is_some()) {
                                        Some(view! {
                                            <span class="ml-1 align-middle inline-flex">
                                                <LucideIcon icon=Icon::Play size=13 />
                                            </span>
                                        })
                                    } else {
                                        None
                                    }
                                }}
                                {move || {
                                    if store.route.get() == Route::Alarms {
                                        if nav_top() {
                                            Some(view! {
                                                <span class="ml-0.5 align-middle inline-flex">
                                                    <LucideIcon icon=Icon::ChevronDown size=13 />
                                                </span>
                                            })
                                        } else {
                                            Some(view! {
                                                <span class="ml-0.5 align-middle inline-flex">
                                                    <LucideIcon icon=Icon::ChevronUp size=13 />
                                                </span>
                                            })
                                        }
                                    } else {
                                        None
                                    }
                                }}
                            </a>
                            <a href="/stopwatch" class="btn btn-ghost btn-sm font-bold"
                                on:click=move |ev| { ev.prevent_default(); store.navigate(Route::Stopwatch); }>
                                "Stopwatch"
                            </a>
                            <a href="/timers" class="btn btn-ghost btn-sm font-bold"
                                on:click=move |ev| { ev.prevent_default(); store.navigate(Route::Timers); }>
                                "Timers"
                            </a>
                            <a href="#" class="btn btn-ghost btn-sm font-bold"
                                on:click=move |ev| { ev.prevent_default(); store.open_modal(Modal::DeviceMenu); }>
                                "Devices"
                            </a>
                            {move || {
                                #[cfg(feature = "admin")]
                                {
                                    if admin_active() {
                                        return Some(view! {
                                            <a href="/admin" id="link-admin" class="btn btn-ghost btn-sm font-bold text-error"
                                                on:click=move |ev| {
                                                    ev.prevent_default();
                                                    if store.route.get_untracked() == Route::Admin {
                                                        store.open_modal(Modal::AdminPop);
                                                    } else {
                                                        store.navigate(Route::Admin);
                                                    }
                                                }>
                                                <LucideIcon icon=Icon::Clock size=13 />
                                                "Admin"
                                                <span class="text-error font-bold">{move || format!(" ({})", admin_remaining())}</span>
                                            </a>
                                        }.into_any());
                                    }
                                    None
                                }
                                #[cfg(not(feature = "admin"))]
                                {
                                    if store.data.with(|data| data.state.user.admin) {
                                        Some(view! {
                                            <a href="/admin" id="link-admin" class="btn btn-ghost btn-sm font-bold text-error">
                                                <LucideIcon icon=Icon::Clock size=13 />
                                                "Admin"
                                            </a>
                                        }.into_any())
                                    } else {
                                        None
                                    }
                                }
                            }}
                            <button class="btn btn-ghost btn-circle avatar"
                                on:click=move |_| store.open_modal(Modal::UserMenu)>
                                <span class="avatar avatar-md">{move || initials()}</span>
                            </button>
                        </div>
                    }.into_any(),
                    untamo_core::models::SessionStatus::Activate => view! {
                        <div class="flex items-center gap-1">
                            <button class="btn btn-ghost btn-sm font-bold"
                                on:click=move |_| store.navigate(Route::Activate)>
                                "Activate"
                            </button>
                            <button class="btn btn-ghost btn-circle avatar"
                                on:click=move |_| store.open_modal(Modal::UserMenu)>
                                <span class="avatar avatar-md">{move || initials()}</span>
                            </button>
                        </div>
                    }.into_any(),
                    _ => view! {
                        <div class="flex items-center gap-1">
                            <a href="/login" class="btn btn-ghost btn-sm font-bold"
                                on:click=move |ev| { ev.prevent_default(); store.navigate(Route::Login); }>
                                "LogIn"
                            </a>
                            <a href="/register" class="btn btn-ghost btn-sm font-bold"
                                on:click=move |ev| { ev.prevent_default(); store.navigate(Route::Register); }>
                                "Register"
                            </a>
                            <button class="btn btn-ghost btn-sm font-bold"
                                on:click=move |_| store.open_modal(Modal::ServerLocation)>
                                "Server"
                            </button>
                            <button class="btn btn-ghost btn-sm font-bold"
                                on:click=move |_| store.open_modal(Modal::About)>
                                "About"
                            </button>
                        </div>
                    }.into_any(),
                }}
            </div>
        </header>
    }
}

fn alarm_is_snoozed(alarm: &Alarm) -> bool {
    let base = time_for_next_alarm(alarm)
        .map(|time| time.timestamp_millis() - js_sys::Date::now() as i64)
        .unwrap_or(0);
    let next = time_to_next_alarm(alarm);
    (next - base).abs() >= 20
}

#[component]
fn AlarmPop() -> impl IntoView {
    let store = expect_context::<Store>();
    let screen_name = move || store.data.with(|data| data.state.user.screen_name.clone());
    let device_name = move || {
        store.data.with(|data| {
            let Some(current) = data.state.current_device.as_ref() else {
                return String::new();
            };
            data.state
                .devices
                .iter()
                .find(|device| &device.id == current)
                .map(|device| device.device_name.clone())
                .unwrap_or_default()
        })
    };
    let next_alarm = move || -> Option<(Alarm, i64)> {
        store.data.with(|data| {
            let _ = data.now;
            let current = data.state.current_device.as_ref()?;
            let mut best: Option<(Alarm, i64)> = None;
            for alarm in &data.state.alarms {
                if !alarm.active {
                    continue;
                }
                if !alarm.devices.iter().any(|device| device == current) {
                    continue;
                }
                let remaining = time_to_next_alarm(alarm);
                if remaining <= 100 {
                    continue;
                }
                if best
                    .as_ref()
                    .is_none_or(|(_, best_remaining)| remaining < *best_remaining)
                {
                    best = Some((alarm.clone(), remaining));
                }
            }
            best
        })
    };
    let pop_style = move || {
        let left = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.get_element_by_id("link-alarm"))
            .map(|element| element.get_bounding_client_rect().left() - 100.0)
            .unwrap_or(8.0);
        let top = store.data.with(|data| {
            let _ = data.now;
            if data.state.nav_bar_top {
                data.state.height as f64
            } else {
                web_sys::window()
                    .and_then(|window| window.inner_height().ok())
                    .and_then(|value| value.as_f64())
                    .unwrap_or(0.0)
                    - data.state.height as f64
            }
        });
        format!("position: fixed; left: {left}px; top: {top}px; z-index: 510;")
    };
    let pop_open = move || store.alarm_pop_open.get() && store.route.get() == Route::Alarms;
    view! {
        {move || {
            if pop_open() {
                Some(view! {
                    <div
                        style="position: fixed; inset: 0; z-index: 490;"
                        on:click=move |_| store.alarm_pop_open.set(false)>
                    </div>
                })
            } else {
                None
            }
        }}
        {move || {
            if !pop_open() {
                return None;
            }
            let body = match next_alarm() {
                Some((alarm, remaining)) => {
                    let clock24 = store.data.with(|data| data.state.clock24);
                    let time_label = alarm_time_label(&alarm, clock24);
                    let id_edit = alarm.id.clone();
                    let id_reset = alarm.id.clone();
                    let snoozed = alarm_is_snoozed(&alarm);
                    let seconds = (remaining.max(0) as f64 / 1000.0).round() as i64;
                    let units = time_to_units(seconds);
                    let time_left = if units.days == 0 {
                        if units.hours == 0 {
                            format!("{:02}:{:02}", units.minutes, units.seconds)
                        } else {
                            format!("{:02}:{:02}", units.hours, units.minutes)
                        }
                    } else {
                        format!(
                            "{} days {:02}:{:02}",
                            units.days, units.hours, units.minutes
                        )
                    };
                    let ringing = store.data.with(|data| data.ringing_alarm.is_some());
                    view! {
                        <div class="p-3">
                            <div class="flex flex-col gap-2">
                                <div class="font-bold text-sm text-center">
                                    {format!("Coming Up: {time_label}")}
                                </div>
                                <div class="flex gap-2 justify-center">
                                    <button class="btn btn-xs btn-primary"
                                        on:click=move |_| store.open_edit_alarm(id_edit.clone())>
                                        "Edit the Alarm"
                                    </button>
                                    {snoozed.then(|| view! {
                                        <button class="btn btn-xs"
                                            on:click=move |_| store.reset_snooze(id_reset.clone())>
                                            "Reset Snooze"
                                        </button>
                                    })}
                                </div>
                            </div>
                            {ringing.then(|| view! {
                                <div class="flex justify-center mt-2">
                                    <button class="btn btn-sm"
                                        on:click=move |_| store.stop_audio()>
                                        "Turn off Sound"
                                    </button>
                                </div>
                            })}
                        </div>
                        <div class="p-3 border-t border-base-200">
                            <div class="text-sm text-center">
                                {format!("Time left to next alarm: {time_left}")}
                            </div>
                            <button class="btn btn-sm w-full mt-2"
                                on:click=move |_| {
                                    store.alarm_pop_open.set(false);
                                    store.open_add_alarm();
                                }>
                                "Add an Alarm"
                            </button>
                        </div>
                    }.into_any()
                }
                None => view! {
                    <div class="p-3 border-t border-base-200">
                        <div class="text-sm text-center">"No alarms for this device"</div>
                        <button class="btn btn-sm w-full mt-2"
                            on:click=move |_| {
                                store.alarm_pop_open.set(false);
                                store.open_add_alarm();
                            }>
                            "Add an Alarm"
                        </button>
                    </div>
                }.into_any(),
            };
            Some(view! {
                <div
                    class="alarm-pop bg-base-100 rounded-box shadow-lg border border-base-300 min-w-52 max-w-xs"
                    style=pop_style
                    on:mousedown=move |ev| ev.prevent_default()>
                    <div class="p-3 border-b border-base-200 text-center font-semibold text-sm">
                        {move || format!("Alarms for {} on {}", screen_name(), device_name())}
                    </div>
                    {body}
                </div>
            })
        }}
    }
}

#[component]
fn TimerFinishedPop() -> impl IntoView {
    let store = expect_context::<Store>();
    view! {
        {move || {
            let timer = store.data.with(|data| data.finished_timers.first().cloned())?;
            let title = if timer.title.trim().is_empty() {
                "Timer".to_owned()
            } else {
                timer.title.clone()
            };
            let duration = untamo_core::domain::format_countdown(timer.duration_ms);
            Some(view! {
                <div class="timer-finished-backdrop" role="presentation">
                    <div class="timer-finished-card bg-base-100 rounded-box shadow-xl border border-base-300"
                        role="dialog" aria-modal="true" aria-label="Timer finished">
                        <div class="timer-finished-icon">
                            <LucideIcon icon=Icon::Timer size=42 />
                        </div>
                        <div class="text-xs font-semibold uppercase tracking-wide opacity-60">
                            "Timer finished"
                        </div>
                        <div class="text-2xl font-bold text-center break-words">{title}</div>
                        <div class="text-sm opacity-60">{format!("Time is up · {duration}")}</div>
                        <div class="flex items-center justify-center gap-2 mt-2">
                            <button class="btn btn-sm"
                                on:click=move |_| store.restart_finished_timer()>
                                "Restart"
                            </button>
                            <button class="btn btn-primary btn-sm"
                                on:click=move |_| store.dismiss_finished_timer()>
                                "Dismiss"
                            </button>
                        </div>
                    </div>
                </div>
            })
        }}
    }
}

#[component]
fn ToastHost() -> impl IntoView {
    let store = expect_context::<Store>();
    view! {
        <div class="toast toast-top toast-end z-[9999]" role="status" aria-live="polite" aria-atomic="true">
            {move || {
                store.data.with(|data| data.toasts.clone()).into_iter().map(|toast| {
                    let class = match toast.kind {
                        ToastKind::Success => "alert alert-success flex-row gap-3",
                        ToastKind::Error => "alert alert-error flex-row gap-3",
                        ToastKind::Warning => "alert alert-warning flex-row gap-3",
                        ToastKind::Info => "alert alert-info flex-row gap-3",
                    };
                    let id = toast.id;
                    view! {
                        <div class=class>
                            <div class="flex-1">
                                <div class="font-semibold text-sm">{toast.title}</div>
                                <div class="text-xs opacity-80">{toast.description}</div>
                            </div>
                            <button class="btn btn-xs btn-circle btn-ghost" aria-label="Dismiss notification" title="Dismiss notification"
                                on:click=move |_| store.dismiss_toast(id)>
                                <LucideIcon icon=Icon::Close size=14 />
                            </button>
                        </div>
                    }
                }).collect_view()
            }}
        </div>
    }
}
