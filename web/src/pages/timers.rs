use std::future::Future;
use std::pin::Pin;

use chrono::Local;
use leptos::prelude::*;
use leptos::wasm_split::SplitLoaderError;
use untamo_core::models::*;

use crate::components::DeviceSelectionTable;
use crate::icons::{Icon, LucideIcon};
use crate::modals::TimerPickerModal;
use crate::state::{Route, Store, map_devices};
use crate::ui::input_value;

#[component]
fn TimerSpinbox(
    label: &'static str,
    field: &'static str,
    max: u64,
    circular: bool,
    on_open: Callback<()>,
) -> impl IntoView {
    let store = expect_context::<Store>();
    let value = move || {
        store.data.with(|data| match field {
            "hours" => data.timer_editor.hours,
            "minutes" => data.timer_editor.minutes,
            _ => data.timer_editor.seconds,
        })
    };
    let step = move |delta: i64| {
        store.data.update(|data| {
            let slot = match field {
                "hours" => &mut data.timer_editor.hours,
                "minutes" => &mut data.timer_editor.minutes,
                _ => &mut data.timer_editor.seconds,
            };
            *slot = if max == 0 {
                0
            } else if delta > 0 {
                if *slot >= max {
                    if circular { 0 } else { max }
                } else {
                    *slot + 1
                }
            } else if *slot == 0 {
                if circular { max } else { 0 }
            } else {
                *slot - 1
            };
        });
    };
    view! {
        <div class="flex flex-col items-center gap-1">
            <button type="button" class="btn btn-xs" aria-label="Increase" on:click=move |_| step(1)>
                <LucideIcon icon=Icon::Plus size=14 />
            </button>
            <button type="button"
                class="text-2xl font-bold cursor-pointer bg-transparent border-0 p-0 text-inherit"
                style="font-variant-numeric: tabular-nums;"
                on:click=move |_| on_open.run(())>
                {move || format!("{:02}", value())}
            </button>
            <button type="button" class="btn btn-xs" aria-label="Decrease" on:click=move |_| step(-1)>
                <LucideIcon icon=Icon::Minus size=14 />
            </button>
            <span class="text-xs opacity-60">{label}</span>
        </div>
    }
}

#[component]
fn DeleteTimerButton(id: String) -> impl IntoView {
    let store = expect_context::<Store>();
    view! {
        <button class="btn btn-xs btn-error" on:click=move |_| store.delete_timer(id.clone())>
            <LucideIcon icon=Icon::Trash size=12 />
            "Delete"
        </button>
    }
}

#[component]
pub fn StopwatchPage() -> impl IntoView {
    let store = expect_context::<Store>();
    let has_saved = move || {
        store.data.with(|data| {
            data.state
                .timers
                .iter()
                .any(|timer| timer.kind == TimerKind::Stopwatch)
        })
    };

    view! {
        <div class="mx-auto w-full max-w-2xl px-4 py-4">
            <h1 class="text-2xl font-bold mb-4">"Stopwatch"</h1>
            <div class="card bg-base-200 shadow-sm mb-4">
                <div class="card-body items-center gap-4">
                    <div class="stopwatch-face">
                        {move || {
                            let now = store.fast_now.get();
                            let elapsed = store.data.with(|data| data.stopwatch.elapsed_ms(now));
                            untamo_core::domain::format_stopwatch(elapsed)
                        }}
                    </div>
                    <div class="flex items-center justify-center gap-2 flex-wrap">
                        {move || {
                            let running = store.data.with(|data| data.stopwatch.running);
                            let has_progress = store.data.with(|data| {
                                data.stopwatch.elapsed_ms(store.fast_now.get_untracked()) > 0
                                    || !data.stopwatch.laps.is_empty()
                            });
                            if running {
                                view! {
                                    <button class="btn btn-sm" on:click=move |_| store.stopwatch_lap()>
                                        <LucideIcon icon=Icon::Flag size=14 />
                                        "Lap"
                                    </button>
                                    <button class="btn btn-error btn-sm" on:click=move |_| store.stopwatch_stop()>
                                        <LucideIcon icon=Icon::Square size=14 />
                                        "Stop"
                                    </button>
                                }.into_any()
                            } else {
                                view! {
                                    <button class="btn btn-success btn-sm" on:click=move |_| store.stopwatch_start()>
                                        <LucideIcon icon=Icon::Play size=14 />
                                        {if has_progress { "Resume" } else { "Start" }}
                                    </button>
                                    {has_progress.then(|| view! {
                                        <button class="btn btn-sm" on:click=move |_| store.stopwatch_reset()>
                                            <LucideIcon icon=Icon::RotateCcw size=14 />
                                            "Reset"
                                        </button>
                                    })}
                                }.into_any()
                            }
                        }}
                    </div>
                    <div class="flex items-center gap-2 w-full">
                        <input class="input input-bordered flex-1" type="text" placeholder="Session title"
                            prop:value=move || store.data.with(|data| data.stopwatch.title.clone())
                            on:input=move |ev| store.data.update(|data| data.stopwatch.title = input_value(&ev)) />
                        <button class="btn btn-primary"
                            disabled=move || {
                                let now = store.fast_now.get();
                                store.data.with(|data| {
                                    data.stopwatch.running
                                        || data.stopwatch.elapsed_ms(now) == 0
                                })
                            }
                            on:click=move |_| {
                                let now = js_sys::Date::now() as i64;
                                let (title, laps, elapsed) = store.data.with(|data| {
                                    let elapsed = data.stopwatch.elapsed_ms(now);
                                    let title = if data.stopwatch.title.trim().is_empty() {
                                        format!("Timer {}", Local::now().format("%Y-%m-%d %H:%M"))
                                    } else {
                                        data.stopwatch.title.trim().to_owned()
                                    };
                                    let mut laps = data.stopwatch.laps.clone();
                                    if laps.is_empty() && elapsed > 0 {
                                        laps.push(elapsed);
                                    }
                                    (title, laps, elapsed)
                                });
                                if elapsed > 0 {
                                    let timer = Timer::new_stopwatch(title, laps, now);
                                    store.create_timer(timer);
                                    store.stopwatch_reset();
                                }
                            }>
                            <LucideIcon icon=Icon::Save size=14 />
                            "Save"
                        </button>
                    </div>
                </div>
            </div>

            <div class="card bg-base-200 shadow-sm mb-4">
                <div class="card-body">
                    <h2 class="font-semibold text-base flex items-center gap-1">
                        <LucideIcon icon=Icon::Flag size=16 />
                        "Current Laps"
                    </h2>
                    {move || {
                        let laps = store.data.with(|data| data.stopwatch.laps.clone());
                        if laps.is_empty() {
                            view! { <p class="text-sm opacity-60">"Tap Lap while running to record split times."</p> }.into_any()
                        } else {
                            view! {
                                <div class="flex flex-col gap-2">
                                    {laps.iter().enumerate().rev().map(|(index, lap)| {
                                        let split = untamo_core::domain::lap_split(&laps, index);
                                        view! {
                                            <div class="flex justify-between text-sm">
                                                <span class="font-semibold">{format!("Lap {}", index + 1)}</span>
                                                <span class="opacity-70">
                                                    {format!("{}  +{}", untamo_core::domain::format_stopwatch(*lap), untamo_core::domain::format_stopwatch(split))}
                                                </span>
                                            </div>
                                        }
                                    }).collect_view()}
                                </div>
                            }.into_any()
                        }
                    }}
                </div>
            </div>

            <div class="card bg-base-200 shadow-sm mb-8">
                <div class="card-body">
                    <div class="flex items-center justify-between gap-2 mb-2" style="flex-wrap: wrap;">
                        <h2 class="font-semibold text-base flex items-center gap-1">
                            <LucideIcon icon=Icon::FolderOpen size=16 />
                            "Saved Stopwatch Sessions"
                        </h2>
                        <div class="flex gap-1">
                            <button class="btn btn-xs"
                                disabled=move || !has_saved()
                                on:click=move |_| store.export_stopwatch_csv()>
                                <LucideIcon icon=Icon::FileText size=12 />
                                "Export CSV"
                            </button>
                            <button class="btn btn-xs"
                                disabled=move || !has_saved()
                                on:click=move |_| store.export_stopwatch_xlsx()>
                                <LucideIcon icon=Icon::FileSpreadsheet size=12 />
                                "Export XLSX"
                            </button>
                        </div>
                    </div>
                    {move || {
                        let timers: Vec<Timer> = store.data.with(|data| {
                            data.state
                                .timers
                                .iter()
                                .filter(|timer| timer.kind == TimerKind::Stopwatch)
                                .cloned()
                                .collect()
                        });
                        if timers.is_empty() {
                            view! { <p class="text-sm opacity-60">"No saved stopwatch sessions yet."</p> }.into_any()
                        } else {
                            view! {
                                <div class="flex flex-col gap-2">
                                    {timers.into_iter().map(|timer| {
                                        let title = if timer.title.trim().is_empty() {
                                            "Timer".to_owned()
                                        } else {
                                            timer.title.clone()
                                        };
                                        let total = timer.laps.last().copied().unwrap_or(0);
                                        let id_delete = timer.id.clone();
                                        view! {
                                            <div class="flex items-center justify-between gap-2">
                                                <div>
                                                    <div class="font-semibold text-sm">{title}</div>
                                                    <div class="text-xs opacity-60">
                                                        {format!("{} laps · {}", timer.laps.len(), untamo_core::domain::format_stopwatch(total))}
                                                    </div>
                                                </div>
                                                <div class="flex gap-1">
                                                    <button class="btn btn-xs" on:click=move |_| store.stopwatch_load(&timer)>
                                                        <LucideIcon icon=Icon::FolderOpen size=12 />
                                                        "Load"
                                                    </button>
                                                    <DeleteTimerButton id=id_delete.clone() />
                                                </div>
                                            </div>
                                        }
                                    }).collect_view()}
                                </div>
                            }.into_any()
                        }
                    }}
                </div>
            </div>
        </div>
    }
}

#[component]
pub fn TimersPage() -> impl IntoView {
    let store = expect_context::<Store>();
    let timer_picker_open = RwSignal::new(false);
    let timer_picker_focus = RwSignal::new(0u8);
    let selected_devices =
        Signal::derive(move || store.data.with(|data| data.timer_editor.devices.clone()));
    let toggle_device = Callback::new(move |id: String| {
        store.data.update(|data| {
            data.timer_editor.devices_initialized = true;
            if let Some(index) = data
                .timer_editor
                .devices
                .iter()
                .position(|item| item == &id)
            {
                data.timer_editor.devices.remove(index);
            } else {
                data.timer_editor.devices.push(id);
            }
        });
    });

    view! {
        <div class="mx-auto w-full max-w-2xl px-4 py-4">
            <h1 class="text-2xl font-bold mb-4">"Timers"</h1>
            <div class="card bg-base-200 shadow-sm mb-4">
                <div class="card-body">
                    <h2 class="font-semibold text-base flex items-center gap-1">
                        <LucideIcon icon=Icon::Timer size=16 />
                        "New Countdown Timer"
                    </h2>
                    <input class="input input-bordered w-full" type="text" placeholder="Timer title (optional)"
                        prop:value=move || store.data.with(|data| data.timer_editor.title.clone())
                        on:input=move |ev| store.data.update(|data| data.timer_editor.title = input_value(&ev)) />
                    <div class="flex items-center justify-center gap-2 my-2">
                        <TimerSpinbox label="Hours" field="hours" max=u64::MAX circular=false
                            on_open=Callback::new(move |_| {
                                timer_picker_focus.set(0);
                                timer_picker_open.set(true);
                            }) />
                        <span class="text-2xl font-bold opacity-60">":"</span>
                        <TimerSpinbox label="Minutes" field="minutes" max=59 circular=true
                            on_open=Callback::new(move |_| {
                                timer_picker_focus.set(1);
                                timer_picker_open.set(true);
                            }) />
                        <span class="text-2xl font-bold opacity-60">":"</span>
                        <TimerSpinbox label="Seconds" field="seconds" max=59 circular=true
                            on_open=Callback::new(move |_| {
                                timer_picker_focus.set(2);
                                timer_picker_open.set(true);
                            }) />
                    </div>
                    <div>
                        <DeviceSelectionTable selected=selected_devices on_toggle=toggle_device />
                        {move || store.data.with(|data| {
                            (data.timer_editor.devices.is_empty()).then(|| view! {
                                <p class="text-xs opacity-60 mt-1">"Select at least one device for this timer."</p>
                            })
                        })}
                    </div>
                    <button class="btn btn-success"
                        disabled=move || store.data.with(|data| {
                            data.timer_editor.duration_ms() == 0 || data.timer_editor.devices.is_empty()
                        })
                        on:click=move |_| {
                            let now = js_sys::Date::now() as i64;
                            let (title, duration, devices) = store.data.with(|data| {
                                let title = if data.timer_editor.title.trim().is_empty() {
                                    format!("Timer {}", Local::now().format("%Y-%m-%d %H:%M"))
                                } else {
                                    data.timer_editor.title.trim().to_owned()
                                };
                                (title, data.timer_editor.duration_ms(), data.timer_editor.devices.clone())
                            });
                            if duration > 0 && !devices.is_empty() {
                                let mut timer = Timer::new_countdown(title, duration, true, now);
                                timer.devices = devices;
                                store.create_timer(timer);
                                store.data.update(|data| data.timer_editor.title.clear());
                            }
                        }>
                        <LucideIcon icon=Icon::Play size=14 />
                        "Start Timer"
                    </button>
                </div>
            </div>

            {move || {
                let now = store.fast_now.get();
                let timers: Vec<Timer> = store.data.with(|data| {
                    data.state
                        .timers
                        .iter()
                        .filter(|timer| timer.is_countdown())
                        .cloned()
                        .collect()
                });
                if timers.is_empty() {
                    view! { <p class="text-sm opacity-60 text-center">"No countdown timers yet. Create one above."</p> }.into_any()
                } else {
                    view! {
                        <div class="flex flex-col gap-2 mb-8">
                            {timers.into_iter().map(|timer| {
                                let title = if timer.title.trim().is_empty() {
                                    "Timer".to_owned()
                                } else {
                                    timer.title.clone()
                                };
                                let remaining = timer.remaining_at(now);
                                let finished = !timer.running && remaining == 0 && timer.duration_ms > 0;
                                let fraction = if timer.duration_ms > 0 {
                                    (remaining as f64 / timer.duration_ms as f64).clamp(0.0, 1.0)
                                } else {
                                    0.0
                                };
                                let status = if finished {
                                    "Finished".to_owned()
                                } else if timer.running {
                                    format!("{} remaining", untamo_core::domain::format_countdown(remaining))
                                } else {
                                    format!("Paused · {}", untamo_core::domain::format_countdown(remaining))
                                };
                                let id_delete = timer.id.clone();
                                let pause_timer = timer.clone();
                                let resume_timer = timer.clone();
                                let reset_timer = timer.clone();
                                let devices = store.data.with(|data| data.state.devices.clone());
                                let device_names = if timer.devices.is_empty() {
                                    "All devices".to_owned()
                                } else {
                                    map_devices(&devices, &timer.devices)
                                };
                                view! {
                                    <div class="card bg-base-200 shadow-sm">
                                        <div class="card-body gap-2">
                                            <div class="flex items-center justify-between gap-2">
                                                <div>
                                                    <div class="font-semibold text-sm">{title}</div>
                                                    <div class="text-xs opacity-60">{format!("Devices: {device_names}")}</div>
                                                    <div class=move || if finished { "text-2xl font-bold text-error" } else { "text-2xl font-bold" }>
                                                        {status}
                                                    </div>
                                                </div>
                                                <div class="flex gap-1 flex-wrap justify-end">
                                                    {if timer.running {
                                                        view! {
                                                            <button class="btn btn-xs" on:click=move |_| {
                                                                let mut next = pause_timer.clone();
                                                                next.pause_at(js_sys::Date::now() as i64);
                                                                store.update_timer(next);
                                                            }>
                                                                <LucideIcon icon=Icon::Pause size=12 />
                                                                "Pause"
                                                            </button>
                                                        }.into_any()
                                                    } else if remaining > 0 {
                                                        view! {
                                                            <button class="btn btn-xs btn-success" on:click=move |_| {
                                                                let mut next = resume_timer.clone();
                                                                next.resume_at(js_sys::Date::now() as i64);
                                                                store.update_timer(next);
                                                            }>
                                                                <LucideIcon icon=Icon::Play size=12 />
                                                                "Resume"
                                                            </button>
                                                        }.into_any()
                                                    } else { ().into_any() }}
                                                    <button class="btn btn-xs" on:click=move |_| {
                                                        let mut next = reset_timer.clone();
                                                        next.reset_at(js_sys::Date::now() as i64);
                                                        store.update_timer(next);
                                                    }>
                                                        <LucideIcon icon=Icon::RotateCcw size=12 />
                                                        "Reset"
                                                    </button>
                                                    <DeleteTimerButton id=id_delete.clone() />
                                                </div>
                                            </div>
                                            <div class="timer-progress">
                                                <div style=format!("width: {:.1}%;", fraction * 100.0)></div>
                                            </div>
                                        </div>
                                    </div>
                                }
                            }).collect_view()}
                        </div>
                    }.into_any()
                }
            }}
            {move || if timer_picker_open.get() {
                Some(view! {
                    <TimerPickerModal
                        initial_focus=timer_picker_focus.get()
                        on_close=Callback::new(move |_| timer_picker_open.set(false)) />
                })
            } else { None }}
        </div>
    }
}

#[component]
fn TimersRouteArea() -> impl IntoView {
    let store = expect_context::<Store>();
    move || match store.route.get() {
        Route::Stopwatch => view! { <StopwatchPage /> }.into_any(),
        _ => view! { <TimersPage /> }.into_any(),
    }
}

#[cfg_attr(not(test), leptos::wasm_split::wasm_split(timers_area, wasm_split_path = ::leptos::wasm_split, fallible))]
fn load_timers_area() -> Result<AnyView, SplitLoaderError> {
    Ok(view! { <TimersRouteArea /> }.into_any())
}

fn boxed_load_timers_area()
-> Pin<Box<dyn Future<Output = Result<AnyView, SplitLoaderError>> + Send>> {
    #[cfg(not(test))]
    {
        Box::pin(load_timers_area())
    }
    #[cfg(test)]
    {
        Box::pin(async { load_timers_area() })
    }
}

#[component]
pub fn LazyTimersArea() -> impl IntoView {
    view! { <super::LazyArea loader=boxed_load_timers_area loading="Loading timers…" /> }
}
