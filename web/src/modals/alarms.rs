use chrono::{Datelike, Local};
use gloo_timers::callback::Timeout;
use leptos::prelude::*;
use untamo_core::models::*;

use crate::components::{DeviceSelectionTable, HoldToSnoozeButton};
use crate::emoji::EmojiPicker;
use crate::icons::{Icon, LucideIcon};
use crate::state::{AlarmEditor, Store, alarm_time_label};
use crate::ui::{input_checked, input_value, select_value};

use super::time::{TimePickerModal, TimeSelector};

#[component]
pub(super) fn AlarmModal(editing: bool) -> impl IntoView {
    let store = expect_context::<Store>();
    let title = if editing {
        "Edit Alarm"
    } else {
        "Add an alarm"
    };
    let close = move || store.close_modal();
    modal_shell!(
        id = if editing { "edit_alarm_modal" } else { "add_alarm_modal" },
        no_close;
        z = "1000",
        box_class = "modal-box alarm-modal",
        close = close,
        {
            <div class="flex items-center justify-between mb-4">
                <h2 class="text-lg font-bold">{title}</h2>
                <button class="btn btn-sm btn-circle btn-ghost" aria-label="Close" title="Close" on:click=move |_| close()>
                    <LucideIcon icon=Icon::Close size=16 />
                </button>
            </div>
            <AlarmEditorForm />
            <div class="flex justify-end gap-2 mt-6">
                <button class="btn btn-outline" on:click=move |_| close()>"Cancel"</button>
                <button class="btn btn-success" on:click=move |_| store.save_editor()>"Save"</button>
            </div>
        }
    );
}

#[component]
pub(super) fn AlarmEditorForm() -> impl IntoView {
    let store = expect_context::<Store>();
    let show_emoji = RwSignal::new(false);
    let show_timepicker = RwSignal::new(false);
    let append_emoji = Callback::new(move |emoji: String| {
        store.data.update(|data| data.editor.label.push_str(&emoji));
    });
    let case_options = AlarmCases::ALL
        .iter()
        .map(|case| {
            (
                case.as_str().to_owned(),
                untamo_core::domain::formatting::capitalize(case.as_str()),
            )
        })
        .collect::<Vec<_>>();
    let case_on_select = Callback::new(move |value: String| {
        if let Ok(occurrence) = value.parse::<AlarmCases>() {
            store.data.update(|data| {
                data.editor.occurrence = occurrence;
                if matches!(occurrence, AlarmCases::Once | AlarmCases::Yearly)
                    && data.editor.date[0] == 0
                {
                    let now = Local::now();
                    data.editor.date = [now.year() as u16, now.month() as u16, now.day() as u16];
                }
                if occurrence == AlarmCases::Weekly && data.editor.weekdays == 0 {
                    let index = Local::now().weekday().num_days_from_monday();
                    data.editor.weekdays = 1 << index;
                }
            });
        }
    });

    let set_editor_ev = move |update: fn(&mut AlarmEditor, web_sys::Event)| {
        move |ev| {
            store.data.update(|data| update(&mut data.editor, ev));
        }
    };
    let selected_devices =
        Signal::derive(move || store.data.with(|data| data.editor.devices.clone()));
    let toggle_device = Callback::new(move |id: String| {
        store.data.update(|data| {
            if let Some(index) = data.editor.devices.iter().position(|item| item == &id) {
                data.editor.devices.remove(index);
            } else {
                data.editor.devices.push(id);
            }
        });
    });

    view! {
        <div class="flex flex-col gap-3 w-full">
            <div class="form-control">
                <label class="label"><span class="label-text">"Message"</span></label>
                <div class="flex gap-2">
                    <input class="input input-bordered flex-1" type="text"
                        prop:value=move || store.data.with(|data| data.editor.label.clone())
                        on:input=set_editor_ev(|editor, ev| editor.label = input_value(&ev)) />
                    <button class="btn" type="button" title="Emoji"
                        on:click=move |_| show_emoji.update(|open| *open = !*open)>
                        <LucideIcon icon=Icon::Smile size=18 />
                    </button>
                </div>
                {move || if show_emoji.get() {
                    Some(view! { <div class="mt-2"><EmojiPicker on_select=append_emoji /></div> })
                } else { None }}
            </div>
            <div class="form-control">
                <label class="label"><span class="label-text alarm-field-label">"Time"</span></label>
                <TimeSelector on_open=Callback::new(move |_| show_timepicker.set(true)) />
            </div>
            <div class="form-control">
                <label class="label" for="alarmType">
                    <span class="label-text alarm-field-label">"Alarm type"</span>
                </label>
                <select
                    id="alarmType"
                    class="select select-bordered alarm-type-select"
                    prop:value=move || {
                        store.data.with(|data| data.editor.occurrence.as_str().to_owned())
                    }
                    on:change=move |ev| case_on_select.run(select_value(&ev))
                >
                    {case_options
                        .iter()
                        .map(|(value, label)| {
                            view! { <option value=value.clone()>{label.clone()}</option> }
                        })
                        .collect_view()}
                </select>
            </div>
            {move || {
                let occurrence = store.data.with(|data| data.editor.occurrence);
                if occurrence == AlarmCases::Once || occurrence == AlarmCases::Yearly {
                    let date = store.data.with(|data| data.editor.date);
                    let date_string = format!("{:04}-{:02}-{:02}", date[0], date[1], date[2]);
                    Some(view! {
                        <div class="form-control">
                            <label class="label"><span class="label-text">"Date"</span></label>
                            <input class="input input-bordered w-full" type="date"
                                prop:value=date_string
                                on:change=move |ev| {
                                    let value = input_value(&ev);
                                    let parts: Vec<u16> = value.split('-').filter_map(|part| part.parse().ok()).collect();
                                    if parts.len() == 3 {
                                        store.data.update(|data| data.editor.date = [parts[0], parts[1], parts[2]]);
                                    }
                                } />
                        </div>
                    })
                } else {
                    None
                }
            }}
            {move || {
                let occurrence = store.data.with(|data| data.editor.occurrence);
                if occurrence == AlarmCases::Weekly {
                    let weekdays = store.data.with(|data| data.editor.weekdays);
                    Some(view! {
                        <div>
                            <div class="label"><span class="label-text">"Weekdays"</span></div>
                            <div class="flex gap-1 justify-between">
                                {["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].iter().enumerate().map(|(index, label)| {
                                    let active = (weekdays & (1 << index)) != 0;
                                    let label = *label;
                                    view! {
                                        <button type="button"
                                            class=if active { "btn btn-xs weekday-toggle active" } else { "btn btn-xs weekday-toggle" }
                                            on:click=move |_| {
                                                store.data.update(|data| data.editor.weekdays ^= 1 << index);
                                            }
                                        >
                                            {label}
                                        </button>
                                    }
                                }).collect_view()}
                            </div>
                        </div>
                    })
                } else {
                    None
                }
            }}
            <DeviceSelectionTable selected=selected_devices on_toggle=toggle_device />
            <div class="flex items-center justify-center gap-4 flex-wrap">
                <label class="flex items-center gap-2 cursor-pointer">
                    <span>"Active"</span>
                    <input type="checkbox" class="toggle toggle-lg"
                        prop:checked=move || store.data.with(|data| data.editor.active)
                        on:change=move |ev| {
                            let checked = input_checked(&ev);
                            store.data.update(|data| data.editor.active = checked);
                        } />
                </label>
                <label class="flex items-center gap-2 cursor-pointer">
                    <span>"Closing Task"</span>
                    <input type="checkbox" class="toggle toggle-lg"
                        prop:checked=move || store.data.with(|data| data.editor.close_task)
                        on:change=move |ev| {
                            let checked = input_checked(&ev);
                            store.data.update(|data| data.editor.close_task = checked);
                        } />
                </label>
            </div>
            <TuneSelector />
            {move || if show_timepicker.get() {
                Some(view! { <TimePickerModal on_close=Callback::new(move |_| show_timepicker.set(false)) /> })
            } else { None }}
        </div>
    }
}

#[component]
fn TuneSelector() -> impl IntoView {
    let store = expect_context::<Store>();
    let open = RwSignal::new(false);
    let playing = RwSignal::new(false);
    let current = move || store.data.with(|data| data.editor.tune.clone());
    let tracks = move || {
        store.data.with(|data| {
            let mut tracks = data.audio_tracks.clone();
            let selected = data.editor.tune.clone();
            if !selected.is_empty() && !tracks.contains(&selected) {
                tracks.push(selected);
            }
            tracks
        })
    };
    let toggle_preview = move |tune: String| {
        if playing.get() {
            store.stop_audio();
            playing.set(false);
        } else {
            store.preview_tune(tune);
            playing.set(true);
        }
    };
    view! {
        <div class="flex items-center gap-2 mb-4">
            <div class="w-full">
                <button type="button" class="btn w-full flex justify-between items-center"
                    on:click=move |_| open.update(|value| *value = !*value)>
                    <span class="truncate">{move || format!("Choose the alarm tune: {}", current())}</span>
                    <LucideIcon icon=Icon::ChevronDown size=14 />
                </button>
                {move || if open.get() {
                    let selected = current();
                    Some(view! {
                        <ul class="menu p-1 shadow bg-base-100 rounded-box max-h-60 overflow-y-auto flex-nowrap w-full mt-1">
                            {tracks().into_iter().map(|tune| {
                                let tune_select = tune.clone();
                                let tune_play = tune.clone();
                                let is_playing = playing.get() && tune == selected;
                                view! {
                                    <li>
                                        <div class="flex items-center justify-between gap-2 px-2 py-1">
                                            <span class="flex-1 truncate cursor-pointer"
                                                on:click=move |_| {
                                                    let tune = tune_select.clone();
                                                    store.data.update(|data| data.editor.tune = tune);
                                                    open.set(false);
                                                }>
                                                {tune.clone()}
                                            </span>
                                            <button type="button" class="btn btn-xs btn-info"
                                                title=if is_playing { "Stop" } else { "Play" }
                                                on:click=move |_| toggle_preview(tune_play.clone())>
                                                <LucideIcon icon=if is_playing { Icon::Square } else { Icon::Play } size=12 />
                                            </button>
                                        </div>
                                    </li>
                                }
                            }).collect_view()}
                        </ul>
                    })
                } else { None }}
            </div>
            <button type="button" class="btn btn-xs btn-primary flex-shrink-0" title="Refresh alarm tunes"
                on:click=move |_| store.refresh_audio_tracks()>
                <LucideIcon icon=Icon::RefreshCw size=12 />
            </button>
        </div>
    }
}

#[component]
pub(super) fn DeleteAlarmModal(id: String) -> impl IntoView {
    let store = expect_context::<Store>();
    let id_save = id.clone();
    let close = move || store.close_modal();
    let summary = move || {
        store
            .data
            .with(|data| {
                data.state
                    .alarms
                    .iter()
                    .find(|alarm| alarm.id == id)
                    .cloned()
            })
            .map(|alarm| {
                format!(
                    "Delete alarm ({}, {} for {} devices)?",
                    alarm.occurrence.as_str(),
                    alarm_time_label(&alarm, true),
                    alarm.devices.len()
                )
            })
            .unwrap_or_else(|| "Delete alarm?".to_owned())
    };
    modal_shell!(
        no_close;
        z = "1000",
        box_class = "modal-box max-w-sm",
        close = close,
        {
            <h3 class="font-bold text-lg mb-4">{summary}</h3>
            <p>"Are you sure?"</p>
            <div class="modal-action">
                <button class="btn" on:click=move |_| close()>"Cancel"</button>
                <button class="btn btn-error" on:click=move |_| store.delete_alarm(id_save.clone())>"OK"</button>
            </div>
        }
    );
}

#[component]
pub(super) fn PressSnoozeSlider() -> impl IntoView {
    let store = expect_context::<Store>();
    let show_tooltip = RwSignal::new(false);
    let value = move || store.data.with(|data| data.state.snooze_press);
    view! {
        <div class="relative w-full pt-6">
            <div class="flex justify-between text-xs px-1 mb-1 pointer-events-none select-none">
                <span>"3"</span><span>"200"</span><span>"400"</span><span>"600"</span><span>"800"</span>
            </div>
            <div class="relative">
                <input type="range" class="range range-primary w-full" min="3" max="800"
                    prop:value=move || value().to_string()
                    on:input=move |ev| {
                        if let Ok(value) = input_value(&ev).parse::<i64>() {
                            store.set_snooze_press(value);
                        }
                    }
                    on:mouseenter=move |_| show_tooltip.set(true)
                    on:mouseleave=move |_| show_tooltip.set(false) />
                {move || if show_tooltip.get() {
                    let current = value();
                    let left = ((current - 3) as f64 / (800.0 - 3.0) * 100.0).clamp(0.0, 100.0);
                    Some(view! {
                        <div class="absolute -top-7 bg-teal-500 text-white text-xs rounded px-2 py-0.5 pointer-events-none"
                            style=format!("left: {left}%; transform: translateX(-50%);")>
                            {format!("{current} ms")}
                        </div>
                    })
                } else { None }}
            </div>
        </div>
    }
}

#[component]
pub(super) fn TaskModal() -> impl IntoView {
    let store = expect_context::<Store>();
    let left = (js_sys::Math::random() * 20.0).floor() as i32;
    let right = (js_sys::Math::random() * 20.0).floor() as i32;
    let op_index = (js_sys::Math::random() * 3.0).floor() as usize % 3;
    let (op_symbol, result) = match op_index {
        0 => ("·", left * right),
        1 => ("+", left + right),
        _ => ("-", left - right),
    };
    let expression = format!("{left} {op_symbol} {right}");
    let answer = RwSignal::new(String::new());
    let is_ok = RwSignal::new(None::<bool>);
    modal_shell!(
        no_close,
        static_backdrop;
        z = "1020",
        box_class = "modal-box max-w-sm",
        {
            <h3 class="font-bold text-lg mb-4">"Solve this"</h3>
            <div class="flex flex-col items-center gap-4 py-2">
                <div style="font-size: 2rem; font-weight: bold;">{expression}</div>
                <div class="flex flex-col items-center gap-2">
                    <input class="input input-bordered w-32 text-center" type="number"
                        prop:value=move || answer.get()
                        on:input=move |ev| {
                            let value = input_value(&ev);
                            if value.trim().is_empty() {
                                is_ok.set(None);
                                answer.set(value);
                                return;
                            }
                            let parsed = value.trim().parse::<i32>().ok();
                            answer.set(value);
                            if parsed == Some(result) {
                                is_ok.set(Some(true));
                                Timeout::new(400, move || store.turn_off_alarm()).forget();
                            } else {
                                is_ok.set(Some(false));
                            }
                        } />
                    {move || match is_ok.get() {
                        Some(true) => Some(view! { <span class="text-success font-bold">"Correct"</span> }),
                        Some(false) => Some(view! { <span class="text-error font-bold">"Wrong"</span> }),
                        None => None,
                    }}
                </div>
            </div>
            <div class="modal-action">
                <HoldToSnoozeButton class="btn btn-primary">
                    "Brain Freeze - Snooze"
                </HoldToSnoozeButton>
            </div>
            <p class="text-xs opacity-60 text-center mt-2">"Press and hold the snooze button to snooze."</p>
        }
    );
}
