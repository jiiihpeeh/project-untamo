use std::cell::RefCell;

use base64::Engine as _;
use chrono::{Datelike, Local};
use gloo_timers::callback::{Interval, Timeout};
use gloo_timers::future::TimeoutFuture;
use js_sys::{Array, Function, Reflect};
use leptos::prelude::*;
use untamo_core::models::*;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{HtmlVideoElement, MediaStream, MediaStreamConstraints, MediaStreamTrack, window};

use crate::api::WebClient;
use crate::emoji::EmojiPicker;
use crate::icons::{DeviceIcon, Icon, LucideIcon};
use crate::state::{
    AdminAction, AlarmEditor, Modal, Store, ToastKind, WebPushState, alarm_time_label,
    format_countdown,
};
use crate::ui::{input_checked, input_value, select_value};

#[component]
fn WheelMenu(
    options: Vec<(String, String)>,
    selected: Signal<String>,
    on_select: Callback<String>,
    #[prop(optional, into)] prefix: String,
    #[prop(optional, into)] button_class: String,
    #[prop(optional)] menu_capitalize: bool,
) -> impl IntoView {
    let open = RwSignal::new(false);
    let last_wheel = RwSignal::new(0.0f64);
    let options_display = options.clone();
    let options_wheel = options.clone();
    let options_list = options;
    let display = move || {
        let current = selected.get();
        options_display
            .iter()
            .find(|(value, _)| value == &current)
            .map(|(_, label)| label.clone())
            .unwrap_or(current)
    };
    let on_wheel = move |ev: web_sys::WheelEvent| {
        ev.prevent_default();
        let now = js_sys::Date::now();
        if now - last_wheel.get_untracked() < 200.0 {
            return;
        }
        last_wheel.set(now);
        let current = selected.get_untracked();
        let Some(index) = options_wheel
            .iter()
            .position(|(value, _)| value == &current)
        else {
            return;
        };
        let next = if ev.delta_y() > 0.0 {
            (index + 1 < options_wheel.len()).then_some(index + 1)
        } else if ev.delta_y() < 0.0 {
            index.checked_sub(1)
        } else {
            None
        };
        if let Some(next) = next {
            on_select.run(options_wheel[next].0.clone());
        }
    };
    view! {
        <div class="w-full" on:wheel=on_wheel>
            <button type="button"
                class=format!("btn w-full flex justify-between items-center {button_class}")
                aria-expanded=move || open.get().to_string()
                on:click=move |_| open.update(|value| *value = !*value)>
                <span>
                    {move || {
                        let value = display();
                        if prefix.is_empty() { value } else { format!("{prefix}: {value}") }
                    }}
                </span>
                <LucideIcon icon=Icon::ChevronDown size=14 />
            </button>
            {move || if open.get() {
                let list = options_list.clone();
                Some(view! {
                    <ul class="menu p-1 shadow bg-base-100 rounded-box w-full mt-1"
                        style=if menu_capitalize {
                            "max-height: 220px; overflow-y: auto; text-transform: capitalize;"
                        } else {
                            "max-height: 220px; overflow-y: auto;"
                        }>
                        {list.into_iter().map(|(value, label)| {
                            let value_select = value.clone();
                            view! {
                                <li>
                                    <a href="#" on:click=move |ev| {
                                        ev.prevent_default();
                                        on_select.run(value_select.clone());
                                        open.set(false);
                                    }>{label}</a>
                                </li>
                            }
                        }).collect_view()}
                    </ul>
                })
            } else { None }}
        </div>
    }
}

thread_local! {
    static TIME_WHEEL_STATE: RefCell<(f64, Vec<f64>)> = const { RefCell::new((0.0, Vec::new())) };
}

#[component]
fn TimeSelector(#[prop(into)] on_open: Callback<()>) -> impl IntoView {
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

#[component]
pub fn ModalHost() -> impl IntoView {
    let store = expect_context::<Store>();
    move || {
        let modal = store.modal.get();
        match modal {
            Some(Modal::AddDevice) => view! { <AddDeviceModal /> }.into_any(),
            Some(Modal::EditDevice(device)) => {
                view! { <EditDeviceModal device=device /> }.into_any()
            }
            Some(Modal::DeleteDevice(device)) => {
                view! { <DeleteDeviceModal device=device /> }.into_any()
            }
            Some(Modal::DeviceMenu) => view! { <DeviceMenuModal /> }.into_any(),
            Some(Modal::AddAlarm) => view! { <AlarmModal editing=false /> }.into_any(),
            Some(Modal::EditAlarm) => view! { <AlarmModal editing=true /> }.into_any(),
            Some(Modal::DeleteAlarm(id)) => view! { <DeleteAlarmModal id=id /> }.into_any(),
            Some(Modal::Settings) => view! { <SettingsModal /> }.into_any(),
            Some(Modal::AlarmColors) => view! { <AlarmColorsModal /> }.into_any(),
            Some(Modal::SaveColorScheme) => view! { <SaveColorSchemeModal /> }.into_any(),
            Some(Modal::ClearSettings) => view! { <ClearSettingsModal /> }.into_any(),
            Some(Modal::About) => view! { <AboutModal /> }.into_any(),
            Some(Modal::ServerLocation) => view! { <ServerLocationModal /> }.into_any(),
            Some(Modal::Profile) => view! { <ProfileModal /> }.into_any(),
            Some(Modal::AdminLogin) => view! { <AdminLoginModal /> }.into_any(),
            Some(Modal::AdminConfirm(action, user)) => {
                view! { <AdminConfirmModal action=action user=user /> }.into_any()
            }
            Some(Modal::AdminPop) => view! { <AdminPopModal /> }.into_any(),
            Some(Modal::UserMenu) => view! { <UserMenuModal /> }.into_any(),
            Some(Modal::ForgotPassword) => view! { <ForgotPasswordModal /> }.into_any(),
            Some(Modal::ResendActivation) => view! { <ResendActivationModal /> }.into_any(),
            Some(Modal::QrLogin) => view! { <QrLoginModal /> }.into_any(),
            Some(Modal::QrPairing) => view! { <QrPairingModal /> }.into_any(),
            Some(Modal::Task) => view! { <TaskModal /> }.into_any(),
            Some(Modal::ChangeAlarmColors) => view! { <ChangeAlarmColorsModal /> }.into_any(),
            None => ().into_any(),
        }
    }
}

#[component]
fn AddDeviceModal() -> impl IntoView {
    let store = expect_context::<Store>();
    let name = RwSignal::new(String::new());
    let device_type = RwSignal::new(DeviceType::Browser);
    let show_emoji = RwSignal::new(false);
    let close = move || store.close_modal();
    let append_emoji = Callback::new(move |emoji: String| {
        name.update(|value| value.push_str(&emoji));
    });
    let device_options = DeviceType::ALL
        .iter()
        .map(|kind| (kind.as_str().to_owned(), kind.as_str().to_owned()))
        .collect::<Vec<_>>();
    let device_selected = Signal::derive(move || device_type.get().as_str().to_owned());
    let device_on_select = Callback::new(move |value: String| {
        if let Ok(kind) = value.parse::<DeviceType>() {
            device_type.set(kind);
        }
    });
    view! {
        <div class="modal modal-open" role="dialog" aria-modal="true" style="z-index: 1010;">
            <div class="modal-box max-w-sm">
                <button class="btn btn-sm btn-circle btn-ghost absolute right-2 top-2" aria-label="Close" title="Close" on:click=move |_| close()>
                    <LucideIcon icon=Icon::Close size=16 />
                </button>
                <h3 class="font-bold text-lg mb-4">"Insert Device Name"</h3>
                <div class="flex flex-col gap-3">
                    <div class="flex gap-2">
                        <input class="input input-bordered flex-1" type="text" placeholder="Device name"
                            prop:value=move || name.get()
                            on:input=move |ev| name.set(input_value(&ev)) />
                        <button class="btn" type="button" title="Emoji"
                            on:click=move |_| show_emoji.update(|open| *open = !*open)>
                            <LucideIcon icon=Icon::Smile size=18 />
                        </button>
                    </div>
                    {move || if show_emoji.get() {
                        Some(view! { <EmojiPicker on_select=append_emoji /> })
                    } else { None }}
                    <WheelMenu
                        options=device_options
                        selected=device_selected
                        on_select=device_on_select
                        prefix="Device type"
                    />
                </div>
                <div class="modal-action">
                    <button class="btn btn-outline" on:click=move |_| close()>"Cancel"</button>
                    <button class="btn btn-primary" on:click=move |_| {
                        store.add_device(name.get(), device_type.get());
                    }>"Add"</button>
                </div>
            </div>
            <div class="modal-backdrop" on:click=move |_| close()></div>
        </div>
    }
}

#[component]
fn EditDeviceModal(device: Device) -> impl IntoView {
    let store = expect_context::<Store>();
    let name = RwSignal::new(device.device_name.clone());
    let device_type = RwSignal::new(device.device_type);
    let show_emoji = RwSignal::new(false);
    let id = device.id.clone();
    let initial = device.clone();
    let close = move || store.close_modal();
    let append_emoji = Callback::new(move |emoji: String| {
        name.update(|value| value.push_str(&emoji));
    });
    let device_options = DeviceType::ALL
        .iter()
        .map(|kind| (kind.as_str().to_owned(), kind.as_str().to_owned()))
        .collect::<Vec<_>>();
    let device_selected = Signal::derive(move || device_type.get().as_str().to_owned());
    let device_on_select = Callback::new(move |value: String| {
        if let Ok(kind) = value.parse::<DeviceType>() {
            device_type.set(kind);
        }
    });
    let changed =
        move || name.get() != initial.device_name || device_type.get() != initial.device_type;
    view! {
        <div class="modal modal-open" role="dialog" aria-modal="true" style="z-index: 1010;">
            <div class="modal-box max-w-sm">
                <button class="btn btn-sm btn-circle btn-ghost absolute right-2 top-2" aria-label="Close" title="Close" on:click=move |_| close()>
                    <LucideIcon icon=Icon::Close size=16 />
                </button>
                <h3 class="font-bold text-lg mb-4">"Edit Device"</h3>
                <div class="flex flex-col gap-3">
                    <div class="flex gap-2">
                        <input class="input input-bordered flex-1" type="text" placeholder="Device name"
                            prop:value=move || name.get()
                            on:input=move |ev| name.set(input_value(&ev)) />
                        <button class="btn" type="button" title="Emoji"
                            on:click=move |_| show_emoji.update(|open| *open = !*open)>
                            <LucideIcon icon=Icon::Smile size=18 />
                        </button>
                    </div>
                    {move || if show_emoji.get() {
                        Some(view! { <EmojiPicker on_select=append_emoji /> })
                    } else { None }}
                    <WheelMenu
                        options=device_options
                        selected=device_selected
                        on_select=device_on_select
                        prefix="Device type"
                    />
                </div>
                <div class="modal-action">
                    <button class="btn btn-outline" on:click=move |_| close()>"Cancel"</button>
                    <button class="btn btn-primary" disabled=move || !changed() on:click=move |_| {
                        store.edit_device(Device {
                            id: id.clone(),
                            device_name: name.get(),
                            device_type: device_type.get(),
                        });
                    }>"Edit"</button>
                </div>
            </div>
            <div class="modal-backdrop" on:click=move |_| close()></div>
        </div>
    }
}

#[component]
fn DeleteDeviceModal(device: Device) -> impl IntoView {
    let store = expect_context::<Store>();
    let id = device.id.clone();
    let name = device.device_name.clone();
    let close = move || store.close_modal();
    view! {
        <div class="modal modal-open" role="dialog" aria-modal="true" style="z-index: 1010;" id="DeviceDeletePopUp">
            <div class="modal-box max-w-sm">
                <h3 class="font-bold text-lg mb-4">
                    "Delete device " <strong>{name}</strong> "?"
                </h3>
                <p>"Are you sure?"</p>
                <div class="modal-action">
                    <button class="btn" on:click=move |_| close()>"Cancel"</button>
                    <button class="btn btn-error" on:click=move |_| store.delete_device(id.clone())>"Delete"</button>
                </div>
            </div>
            <div class="modal-backdrop" on:click=move |_| close()></div>
        </div>
    }
}

#[component]
fn DeviceMenuModal() -> impl IntoView {
    let store = expect_context::<Store>();
    let close = move || store.close_modal();
    view! {
        <div class="modal modal-open" role="dialog" aria-modal="true" style="z-index: 1000;">
            <div class="modal-box">
                <button class="btn btn-sm btn-circle btn-ghost absolute right-2 top-2" aria-label="Close" title="Close" on:click=move |_| close()>
                    <LucideIcon icon=Icon::Close size=16 />
                </button>
                <h3 class="font-bold text-lg mb-4">"Device Options"</h3>
                <div class="overflow-x-auto">
                    <table class="table table-sm">
                        <thead>
                            <tr>
                                <th>"Device"</th>
                                <th class="text-center">"Show"</th>
                                <th class="text-center">"Opt"</th>
                                <th class="text-center">"Edit"</th>
                                <th class="text-center">"Delete"</th>
                            </tr>
                        </thead>
                        <tbody>
                            {move || {
                                let devices = store.data.with(|data| data.state.devices.clone());
                                let viewable = store.data.with(|data| data.state.viewable_devices.clone());
                                let current = store.data.with(|data| data.state.current_device.clone());
                                devices.into_iter().map(|device| {
                                    let id_show = device.id.clone();
                                    let id_opt = device.id.clone();
                                    let device_edit = device.clone();
                                    let device_delete = device.clone();
                                    let shown = viewable.contains(&device.id);
                                    let selected = current.as_deref() == Some(device.id.as_str());
                                    let device_type = device.device_type;
                                    view! {
                                        <tr>
                                            <td>
                                                <span class="text-sm flex items-center gap-1">
                                                    {device.device_name.clone()}
                                                    <DeviceIcon device=device_type size=16 />
                                                </span>
                                            </td>
                                            <td class="text-center">
                                                <input type="checkbox" class="checkbox checkbox-sm"
                                                    prop:checked=shown
                                                    on:change=move |_| store.toggle_viewable_device(&id_show) />
                                            </td>
                                            <td class="text-center">
                                                <input type="radio" class="radio radio-sm" name="currentDevice"
                                                    prop:checked=selected
                                                    on:change=move |_| store.set_current_device(id_opt.clone()) />
                                            </td>
                                            <td class="text-center">
                                                <button class="btn btn-xs btn-ghost" title="Edit device"
                                                    on:click=move |_| store.open_modal(Modal::EditDevice(device_edit.clone()))>
                                                    <LucideIcon icon=Icon::Pencil size=13 />
                                                </button>
                                            </td>
                                            <td class="text-center">
                                                <button class="btn btn-xs btn-ghost text-error" title="Delete device"
                                                    on:click=move |_| store.open_modal(Modal::DeleteDevice(device_delete.clone()))>
                                                    <LucideIcon icon=Icon::Trash size=13 />
                                                </button>
                                            </td>
                                        </tr>
                                    }
                                }).collect_view()
                            }}
                        </tbody>
                    </table>
                </div>
                <div class="flex flex-col gap-2 mt-4">
                    <button class="btn btn-block" on:click=move |_| store.open_modal(Modal::QrPairing)>
                        "Pair a device (QR code)"
                    </button>
                    <button id="add-device-button" class="btn btn-block"
                        on:click=move |_| store.open_modal(Modal::AddDevice)>
                        "Add a device"
                    </button>
                </div>
            </div>
            <div class="modal-backdrop" on:click=move |_| close()></div>
        </div>
    }
}

#[component]
fn AlarmModal(editing: bool) -> impl IntoView {
    let store = expect_context::<Store>();
    let title = if editing {
        "Edit Alarm"
    } else {
        "Add an alarm"
    };
    let close = move || store.close_modal();
    view! {
        <div class="modal modal-open" role="dialog" aria-modal="true" style="z-index: 1000;" id=if editing { "edit_alarm_modal" } else { "add_alarm_modal" }>
            <div class="modal-box alarm-modal">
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
            </div>
            <div class="modal-backdrop" on:click=move |_| close()></div>
        </div>
    }
}

#[component]
fn AlarmEditorForm() -> impl IntoView {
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
            <div>
                <div class="label"><span class="label-text">"Devices"</span></div>
                <div class="overflow-x-auto">
                    <table class="table table-sm">
                        <thead>
                            <tr><th>"Device"</th><th>"Type"</th></tr>
                        </thead>
                        <tbody>
                            {move || {
                                let devices = store.data.with(|data| data.state.devices.clone());
                                let selected = store.data.with(|data| data.editor.devices.clone());
                                devices.into_iter().map(|device| {
                                    let id = device.id.clone();
                                    let checked = selected.contains(&device.id);
                                    let device_type = device.device_type;
                                    view! {
                                        <tr>
                                            <td>
                                                <label class="flex items-center gap-2 cursor-pointer">
                                                    <input type="checkbox" class="checkbox checkbox-sm"
                                                        prop:checked=checked
                                                        on:change=move |_| {
                                                            store.data.update(|data| {
                                                                if let Some(index) = data.editor.devices.iter().position(|item| item == &id) {
                                                                    data.editor.devices.remove(index);
                                                                } else {
                                                                    data.editor.devices.push(id.clone());
                                                                }
                                                            });
                                                        } />
                                                    <span class="flex items-center gap-1">
                                                        {device.device_name.clone()}
                                                        <DeviceIcon device=device_type size=15 />
                                                    </span>
                                                </label>
                                            </td>
                                            <td>{device_type.as_str()}</td>
                                        </tr>
                                    }
                                }).collect_view()
                            }}
                        </tbody>
                    </table>
                </div>
            </div>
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
fn TimePickerModal(#[prop(into)] on_close: Callback<()>) -> impl IntoView {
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
    let accept = move |_| {
        let hour = (hours.get().floor() as i32).clamp(0, 23) as u8;
        let minute = (minutes.get().floor() as i32).clamp(0, 59) as u8;
        store.data.update(|data| data.editor.time = [hour, minute]);
        on_close.run(());
    };
    view! {
        <div class="modal modal-open" role="dialog" aria-modal="true" style="z-index: 1020;">
            <div class="modal-box clock-modal">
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
            </div>
            <div class="modal-backdrop" on:click=close></div>
        </div>
    }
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
    view! {
        <div class="modal modal-open" role="dialog" aria-modal="true" style="z-index: 1020;">
            <div class="modal-box clock-modal timer-picker-modal">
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
            </div>
            <div class="modal-backdrop" on:click=move |_| close.run(())></div>
        </div>
    }
}

#[component]
fn DeleteAlarmModal(id: String) -> impl IntoView {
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
    view! {
        <div class="modal modal-open" role="dialog" aria-modal="true" style="z-index: 1000;">
            <div class="modal-box max-w-sm">
                <h3 class="font-bold text-lg mb-4">{summary}</h3>
                <p>"Are you sure?"</p>
                <div class="modal-action">
                    <button class="btn" on:click=move |_| close()>"Cancel"</button>
                    <button class="btn btn-error" on:click=move |_| store.delete_alarm(id_save.clone())>"OK"</button>
                </div>
            </div>
            <div class="modal-backdrop" on:click=move |_| close()></div>
        </div>
    }
}

#[component]
fn SettingsModal() -> impl IntoView {
    let store = expect_context::<Store>();
    store.check_web_push_status();
    let close = move || store.close_modal();
    let web_push_state =
        Signal::derive(move || store.data.with(|data| data.web_push_state.clone()));
    let theme = move || store.data.with(|data| data.state.color_mode);
    let nav_top = move || store.data.with(|data| data.state.nav_bar_top);
    let clock24 = move || store.data.with(|data| data.state.clock24);
    let dialog_size = RwSignal::new(1i64);
    let max_size = move || {
        let height = window()
            .and_then(|win| win.inner_height().ok())
            .and_then(|value| value.as_f64())
            .unwrap_or(900.0);
        if height < 745.0 {
            0
        } else if height < 920.0 {
            1
        } else {
            2
        }
    };
    let cell_class = move || {
        if dialog_size.get() == 0 {
            "py-1 px-2 text-sm"
        } else {
            "py-2 px-3"
        }
    };
    let can_increase = move || dialog_size.get() < max_size();
    let can_decrease = move || dialog_size.get() > 0;
    let close_task_options = CloseTask::ALL
        .iter()
        .map(|task| {
            (
                task.as_str().to_owned(),
                untamo_core::domain::formatting::capitalize(task.as_str()),
            )
        })
        .collect::<Vec<_>>();
    let close_task_selected = Signal::derive(move || {
        store
            .data
            .with(|data| data.state.close_task.as_str().to_owned())
    });
    let close_task_on_select = Callback::new(move |value: String| {
        if let Ok(task) = value.parse::<CloseTask>() {
            store.set_close_task(task);
        }
    });
    let notification_options = NotificationType::ALL
        .iter()
        .map(|kind| {
            (
                kind.as_str().to_owned(),
                untamo_core::domain::formatting::capitalize(kind.as_str()),
            )
        })
        .collect::<Vec<_>>();
    let notification_selected = Signal::derive(move || {
        store
            .data
            .with(|data| data.state.notification_type.as_str().to_owned())
    });
    let notification_on_select = Callback::new(move |value: String| {
        if let Ok(kind) = value.parse::<NotificationType>() {
            store.set_notification_type(kind);
        }
    });
    view! {
        <div class="modal modal-open" role="dialog" aria-modal="true" style="z-index: 1000;">
            <div class="modal-box max-w-lg overflow-y-auto">
                <button class="btn btn-sm btn-circle btn-ghost absolute right-2 top-2" aria-label="Close" title="Close" on:click=move |_| close()>
                    <LucideIcon icon=Icon::Close size=16 />
                </button>
                <div class="flex items-center gap-2 mb-4">
                    <h3 class="font-bold text-lg">"Settings"</h3>
                    <button type="button" class="btn btn-xs btn-primary"
                        aria-label="Increase dialog size"
                        disabled=move || !can_increase()
                        on:click=move |_| {
                            dialog_size.update(|size| *size = (*size + 1).min(max_size()));
                        }>
                        <LucideIcon icon=Icon::Plus size=12 />
                    </button>
                    <button type="button" class="btn btn-xs btn-primary"
                        aria-label="Decrease dialog size"
                        disabled=move || !can_decrease()
                        on:click=move |_| {
                            dialog_size.update(|size| *size = (*size - 1).max(0));
                        }>
                        <LucideIcon icon=Icon::Minus size=12 />
                    </button>
                </div>
                <table class="table table-zebra w-full">
                    <tbody>
                        <tr>
                            <td class=cell_class>"Color Mode"</td>
                            <td class=cell_class>
                                <div class="flex justify-center gap-3 flex-wrap">
                                    {ColorMode::ALL.iter().map(|mode| {
                                        let mode = *mode;
                                        view! {
                                            <label class="flex items-center gap-1 cursor-pointer">
                                                <input type="radio" class="radio radio-sm" name="theme"
                                                    prop:checked=move || theme() == mode
                                                    on:change=move |_| store.set_color_mode(mode) />
                                                <span>{untamo_core::domain::formatting::capitalize(mode.as_str())}</span>
                                            </label>
                                        }
                                    }).collect_view()}
                                </div>
                            </td>
                        </tr>
                        <tr>
                            <td class=cell_class>"Toolbar Position"</td>
                            <td class=cell_class>
                                <div class="flex justify-center gap-3">
                                    <label class="flex items-center gap-1 cursor-pointer">
                                        <input type="radio" class="radio radio-sm" name="toolbar"
                                            prop:checked=nav_top
                                            on:change=move |_| store.set_nav_bar_top(true) />
                                        <span>"Top"</span>
                                    </label>
                                    <label class="flex items-center gap-1 cursor-pointer">
                                        <input type="radio" class="radio radio-sm" name="toolbar"
                                            prop:checked=move || !nav_top()
                                            on:change=move |_| store.set_nav_bar_top(false) />
                                        <span>"Bottom"</span>
                                    </label>
                                </div>
                            </td>
                        </tr>
                        <tr>
                            <td class=cell_class>"Panel Size"</td>
                            <td class=cell_class>
                                <input type="range" class="range range-primary w-full" min="25" max="80" step="1"
                                    prop:value=move || store.data.with(|data| data.state.height.to_string())
                                    on:input=move |ev| {
                                        if let Ok(value) = input_value(&ev).parse::<i64>() {
                                            store.set_panel_size(value);
                                        }
                                    } />
                            </td>
                        </tr>
                        <tr>
                            <td class=cell_class>"Alarm Colors"</td>
                            <td class=cell_class>
                                <button class="btn btn-sm w-full" on:click=move |_| store.open_modal(Modal::AlarmColors)>
                                    "Set Alarm Colors"
                                </button>
                            </td>
                        </tr>
                        <tr>
                            <td class=cell_class>"Time Format"</td>
                            <td class=cell_class>
                                <div class="flex justify-center gap-3">
                                    <label class="flex items-center gap-1 cursor-pointer">
                                        <input type="radio" class="radio radio-sm" name="clock"
                                            prop:checked=clock24
                                            on:change=move |_| store.set_clock24(true) />
                                        <span>"24 h"</span>
                                    </label>
                                    <label class="flex items-center gap-1 cursor-pointer">
                                        <input type="radio" class="radio radio-sm" name="clock"
                                            prop:checked=move || !clock24()
                                            on:change=move |_| store.set_clock24(false) />
                                        <span>"12 h"</span>
                                    </label>
                                </div>
                            </td>
                        </tr>
                        <tr>
                            <td class=cell_class>"Press time for snooze (ms)"</td>
                            <td class=cell_class><PressSnoozeSlider /></td>
                        </tr>
                        <tr>
                            <td class=cell_class>"Alarm volume"</td>
                            <td class=cell_class>
                                <input type="range" class="range range-primary w-full" min="0" max="1" step="0.01"
                                    prop:value=move || store.data.with(|data| data.state.volume.to_string())
                                    on:input=move |ev| {
                                        if let Ok(value) = input_value(&ev).parse::<f64>() {
                                            store.set_volume(value);
                                        }
                                    } />
                            </td>
                        </tr>
                        <tr>
                            <td class=cell_class>"Close Task"</td>
                            <td class=cell_class>
                                <WheelMenu
                                    options=close_task_options
                                    selected=close_task_selected
                                    on_select=close_task_on_select
                                    button_class="btn-outline"
                                />
                            </td>
                        </tr>
                        <tr>
                            <td class=cell_class>"Clear Settings (Log Out)"</td>
                            <td class=cell_class>
                                <button class="btn btn-sm w-full" on:click=move |_| store.open_modal(Modal::ClearSettings)>
                                    "Clear Settings"
                                </button>
                            </td>
                        </tr>
                        <tr>
                            <td class=cell_class>"Notification"</td>
                            <td class=cell_class>
                                <WheelMenu
                                    options=notification_options
                                    selected=notification_selected
                                    on_select=notification_on_select
                                    button_class="btn-outline"
                                />
                            </td>
                        </tr>
                        <tr>
                            <td class=cell_class>"Background sync"</td>
                            <td class=cell_class>
                                {move || match web_push_state.get() {
                                    WebPushState::Unknown => view! {
                                        <span class="text-xs opacity-70">"Checking…"</span>
                                    }.into_any(),
                                    WebPushState::Unsupported => view! {
                                        <span class="text-xs opacity-70">"Not supported in this browser"</span>
                                    }.into_any(),
                                    WebPushState::Unavailable => view! {
                                        <div class="flex items-center justify-between gap-2">
                                            <span class="text-xs opacity-70">"Server push is not configured"</span>
                                            <button class="btn btn-xs" on:click=move |_| store.enable_web_push()>
                                                "Retry"
                                            </button>
                                        </div>
                                    }.into_any(),
                                    WebPushState::Off => view! {
                                        <button class="btn btn-sm w-full" on:click=move |_| store.enable_web_push()>
                                            "Enable"
                                        </button>
                                    }.into_any(),
                                    WebPushState::Enabling => view! {
                                        <button class="btn btn-sm w-full" disabled=true>
                                            "Enabling…"
                                        </button>
                                    }.into_any(),
                                    WebPushState::On => view! {
                                        <div class="flex items-center justify-between gap-2">
                                            <span class="text-sm font-medium">"On"</span>
                                            <button class="btn btn-sm" on:click=move |_| store.disable_web_push()>
                                                "Disable"
                                            </button>
                                        </div>
                                    }.into_any(),
                                    WebPushState::Error(message) => view! {
                                        <div class="flex items-center justify-between gap-2">
                                            <span class="text-xs text-error">{message}</span>
                                            <button class="btn btn-xs" on:click=move |_| store.enable_web_push()>
                                                "Retry"
                                            </button>
                                        </div>
                                    }.into_any(),
                                }}
                            </td>
                        </tr>
                    </tbody>
                </table>
                <p class="text-xs opacity-70 mt-3">
                    "Alarms ring only while this tab or installed app is open in your browser. Keep it open or install Untamo and leave it running in the background. Background sync wakes the app shell for remote updates while it is closed."
                </p>
            </div>
            <div class="modal-backdrop" on:click=move |_| close()></div>
        </div>
    }
}

#[component]
fn PressSnoozeSlider() -> impl IntoView {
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

fn normalize_hex(value: &str) -> Option<String> {
    let trimmed = value.trim().trim_start_matches('#');
    let expanded = match trimmed.len() {
        3 => trimmed.chars().flat_map(|ch| [ch, ch]).collect::<String>(),
        6 => trimmed.to_owned(),
        _ => return None,
    };
    if !expanded.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("#{}", expanded.to_ascii_lowercase()))
}

fn hex_to_rgb(value: &str) -> Option<(u8, u8, u8)> {
    let normalized = normalize_hex(value)?;
    let red = u8::from_str_radix(&normalized[1..3], 16).ok()?;
    let green = u8::from_str_radix(&normalized[3..5], 16).ok()?;
    let blue = u8::from_str_radix(&normalized[5..7], 16).ok()?;
    Some((red, green, blue))
}

fn rgb_to_hsv(red: u8, green: u8, blue: u8) -> (f64, f64, f64) {
    let r = red as f64 / 255.0;
    let g = green as f64 / 255.0;
    let b = blue as f64 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let hue = if delta.abs() < f64::EPSILON {
        0.0
    } else if max == r {
        60.0 * (((g - b) / delta) % 6.0)
    } else if max == g {
        60.0 * (((b - r) / delta) + 2.0)
    } else {
        60.0 * (((r - g) / delta) + 4.0)
    };
    let hue = if hue < 0.0 { hue + 360.0 } else { hue };
    let saturation = if max.abs() < f64::EPSILON {
        0.0
    } else {
        delta / max
    };
    (hue, saturation * 100.0, max * 100.0)
}

fn hsv_to_rgb(hue: f64, saturation: f64, value: f64) -> (u8, u8, u8) {
    let h = ((hue % 360.0) + 360.0) % 360.0;
    let s = (saturation / 100.0).clamp(0.0, 1.0);
    let v = (value / 100.0).clamp(0.0, 1.0);
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match h as u32 / 60 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    (
        ((r + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    )
}

fn hsv_to_hex(hue: f64, saturation: f64, value: f64) -> String {
    let (r, g, b) = hsv_to_rgb(hue, saturation, value);
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn hex_to_hsv(value: &str) -> (f64, f64, f64) {
    match hex_to_rgb(value) {
        Some((r, g, b)) => rgb_to_hsv(r, g, b),
        None => (0.0, 0.0, 0.0),
    }
}

fn contrast_text(value: &str) -> &'static str {
    let Some((r, g, b)) = hex_to_rgb(value) else {
        return "#111827";
    };
    let luminance = (0.299 * r as f64 + 0.587 * g as f64 + 0.114 * b as f64) / 255.0;
    if luminance > 0.6 {
        "#111827"
    } else {
        "#ffffff"
    }
}

fn card_color(store: Store, field: &str) -> String {
    store.data.with_untracked(|data| match field {
        "even" => data.state.card_colors.even.clone(),
        "odd" => data.state.card_colors.odd.clone(),
        "inactive" => data.state.card_colors.inactive.clone(),
        _ => data.state.card_colors.background.clone(),
    })
}

#[component]
fn AlarmColorsModal() -> impl IntoView {
    let store = expect_context::<Store>();
    let selected = RwSignal::new("odd".to_owned());
    let load_open = RwSignal::new(false);
    let hue = RwSignal::new(0.0f64);
    let saturation = RwSignal::new(0.0f64);
    let value = RwSignal::new(0.0f64);
    let hex_value = RwSignal::new(String::new());
    let dragging = RwSignal::new(false);
    let sv_ref = NodeRef::<leptos::html::Div>::new();
    let close = move || store.close_modal();

    let sync_from_store = Callback::new(move |_: ()| {
        let field = selected.get_untracked();
        let color = card_color(store, &field);
        let normalized = normalize_hex(&color).unwrap_or_else(|| "#000000".to_owned());
        let (h, s, v) = hex_to_hsv(&normalized);
        hue.set(h);
        saturation.set(s);
        value.set(v);
        hex_value.set(normalized);
    });

    Effect::new(move |_| {
        selected.get();
        sync_from_store.run(());
    });

    let apply_hsv = Callback::new(move |_: ()| {
        let hex = hsv_to_hex(
            hue.get_untracked(),
            saturation.get_untracked(),
            value.get_untracked(),
        );
        let field = selected.get_untracked();
        store.set_card_color_field(&field, hex.clone());
        hex_value.set(hex);
    });

    let update_sv = move |client_x: f64, client_y: f64| {
        if let Some(element) = sv_ref.get_untracked() {
            let rect = element.get_bounding_client_rect();
            let width = rect.width().max(1.0);
            let height = rect.height().max(1.0);
            let x = ((client_x - rect.left()) / width).clamp(0.0, 1.0);
            let y = ((client_y - rect.top()) / height).clamp(0.0, 1.0);
            saturation.set(x * 100.0);
            value.set((1.0 - y) * 100.0);
            apply_hsv.run(());
        }
    };

    let swatch = move |field: &'static str, label: &'static str| {
        let field_value = field.to_owned();
        view! {
            <button type="button"
                class=move || if selected.get() == field { "btn w-full ring-2 ring-primary" } else { "btn w-full" }
                style=move || {
                    let background = store.data.with(|data| match field {
                        "even" => data.state.card_colors.even.clone(),
                        "odd" => data.state.card_colors.odd.clone(),
                        "inactive" => data.state.card_colors.inactive.clone(),
                        _ => data.state.card_colors.background.clone(),
                    });
                    format!("background-color: {background}; color: {};", contrast_text(&background))
                }
                on:click=move |_| selected.set(field_value.clone())>
                {label}
            </button>
        }
    };

    view! {
        <div class="modal modal-open" role="dialog" aria-modal="true" style="z-index: 1010;">
            <div class="modal-box" style="max-width: min(560px, 92vw);">
                <button class="btn btn-sm btn-circle btn-ghost absolute right-2 top-2" aria-label="Close" title="Close" on:click=move |_| close()>
                    <LucideIcon icon=Icon::Close size=16 />
                </button>
                <h3 class="font-bold text-lg mb-4">"Set Alarm Colors"</h3>
                <div class="flex gap-4 flex-wrap">
                    <div class="flex flex-col gap-2" style="flex: 0 0 220px; max-width: 100%;">
                        <div class="color-sv"
                            node_ref=sv_ref
                            style=move || format!(
                                "background: linear-gradient(to top, #000, transparent), linear-gradient(to right, #fff, hsl({} 100% 50%));",
                                hue.get()
                            )
                            on:mousedown=move |ev: web_sys::MouseEvent| {
                                ev.prevent_default();
                                dragging.set(true);
                                update_sv(ev.client_x() as f64, ev.client_y() as f64);
                            }
                            on:mousemove=move |ev: web_sys::MouseEvent| {
                                if dragging.get_untracked() {
                                    update_sv(ev.client_x() as f64, ev.client_y() as f64);
                                }
                            }
                            on:mouseup=move |_| dragging.set(false)
                            on:mouseleave=move |_| dragging.set(false)>
                            <div class="color-sv-thumb"
                                style=move || format!(
                                    "left: {:.2}%; top: {:.2}%;",
                                    saturation.get(),
                                    100.0 - value.get()
                                )>
                            </div>
                        </div>
                        <input type="range" class="color-slider" min="0" max="360" step="1"
                            aria-label="Hue"
                            style="background: linear-gradient(to right, #ff0000, #ffff00, #00ff00, #00ffff, #0000ff, #ff00ff, #ff0000);"
                            prop:value=move || format!("{:.0}", hue.get())
                            on:input=move |ev| {
                                if let Ok(next) = input_value(&ev).parse::<f64>() {
                                    hue.set(next);
                                    apply_hsv.run(());
                                }
                            } />
                        <div class="form-control">
                            <label class="label"><span class="label-text">"Hex"</span></label>
                            <input class="input input-bordered w-full" type="text" placeholder="#ffff9d"
                                prop:value=move || hex_value.get()
                                on:input=move |ev| {
                                    let raw = input_value(&ev);
                                    hex_value.set(raw.clone());
                                    if let Some(normalized) = normalize_hex(&raw) {
                                        let (h, s, v) = hex_to_hsv(&normalized);
                                        hue.set(h);
                                        saturation.set(s);
                                        value.set(v);
                                        let field = selected.get_untracked();
                                        store.set_card_color_field(&field, normalized);
                                    }
                                } />
                        </div>
                        <div class="flex flex-col gap-2 items-center mt-2">
                            <button type="button" class="btn btn-sm"
                                on:click=move |_| store.open_modal(Modal::SaveColorScheme)>
                                "Save Theme"
                            </button>
                            <div class="w-full">
                                <button type="button" class="btn btn-primary w-full flex justify-between items-center"
                                    aria-expanded=move || load_open.get().to_string()
                                    on:click=move |_| load_open.update(|open| *open = !*open)>
                                    <span>"Load Theme"</span>
                                    <LucideIcon icon=Icon::ChevronDown size=14 />
                                </button>
                                {move || if load_open.get() {
                                    Some(view! {
                                        <ul class="menu p-1 shadow bg-base-100 rounded-box w-full mt-1"
                                            style="max-height: 220px; overflow-y: auto;">
                                            {store.data.with(|data| {
                                                let mut entries = Vec::new();
                                                if let Some(colors) = data.state.web_colors.get("Light") {
                                                    entries.push(("Light".to_owned(), colors.clone()));
                                                }
                                                if let Some(colors) = data.state.web_colors.get("Dark") {
                                                    entries.push(("Dark".to_owned(), colors.clone()));
                                                }
                                                for (name, colors) in &data.state.web_colors {
                                                    if name != "Light" && name != "Dark" {
                                                        entries.push((name.clone(), colors.clone()));
                                                    }
                                                }
                                                entries
                                            }).into_iter().map(|(name, colors)| {
                                                let name_load = name.clone();
                                                let name_delete = name.clone();
                                                let locked = name == "Light" || name == "Dark";
                                                let background = colors.background.clone();
                                                view! {
                                                    <li>
                                                        <div class="flex items-center gap-2 px-2 py-1">
                                                            <button type="button"
                                                                class="btn btn-sm flex-1 justify-start"
                                                                style=format!("background-color: {background}; color: {};", contrast_text(&background))
                                                                on:click=move |_| {
                                                                    store.load_color_scheme(&name_load);
                                                                    sync_from_store.run(());
                                                                    load_open.set(false);
                                                                }>
                                                                {name.clone()}
                                                            </button>
                                                            <button type="button" class="btn btn-xs btn-error" disabled=locked
                                                                title="Delete color scheme"
                                                                on:click=move |_| store.delete_color_scheme(name_delete.clone())>
                                                                <LucideIcon icon=Icon::Trash size=12 />
                                                            </button>
                                                        </div>
                                                    </li>
                                                }
                                            }).collect_view()}
                                        </ul>
                                    })
                                } else { None }}
                            </div>
                        </div>
                    </div>
                    <div class="flex flex-col gap-2" style="flex: 1 1 200px; min-width: 180px;">
                        {swatch("odd", "Odd")}
                        {swatch("even", "Even")}
                        {swatch("inactive", "Inactive")}
                        {swatch("background", "Background")}
                        <hr class="my-1" />
                        <button type="button" class="btn w-full"
                            on:click=move |_| {
                                store.set_default_card_colors();
                                sync_from_store.run(());
                            }>"Default"</button>
                    </div>
                </div>
            </div>
            <div class="modal-backdrop" on:click=move |_| close()></div>
        </div>
    }
}

#[component]
fn SaveColorSchemeModal() -> impl IntoView {
    let store = expect_context::<Store>();
    let scheme_name = RwSignal::new(String::new());
    let back_to_colors = move || {
        store.close_modal();
        store.open_modal(Modal::AlarmColors);
    };
    let save_valid = move || {
        let name = scheme_name.get();
        let trimmed = name.trim();
        !trimmed.is_empty()
            && trimmed != "Light"
            && trimmed != "Dark"
            && trimmed.chars().count() < 20
    };
    let name_exists = move || {
        let name = scheme_name.get();
        let trimmed = name.trim().to_owned();
        store
            .data
            .with(|data| data.state.web_colors.contains_key(&trimmed))
    };
    let name_info = move || {
        let name = scheme_name.get();
        let trimmed = name.trim();
        if trimmed.chars().count() >= 20 {
            "Name must be less than 20 characters".to_owned()
        } else if name_exists() {
            "This will overwrite the existing color scheme".to_owned()
        } else if trimmed == "Light" || trimmed == "Dark" {
            "This name is reserved".to_owned()
        } else {
            String::new()
        }
    };
    view! {
        <div class="modal modal-open" role="dialog" aria-modal="true" style="z-index: 1020;">
            <div class="modal-box max-w-sm">
                <button class="btn btn-sm btn-circle btn-ghost absolute right-2 top-2" aria-label="Close" title="Close" on:click=move |_| back_to_colors()>
                    <LucideIcon icon=Icon::Close size=16 />
                </button>
                <h3 class="font-bold text-lg mb-4">"Save Color Scheme"</h3>
                <div class="form-control">
                    <input class="input input-bordered w-full" type="text" placeholder="Scheme name"
                        prop:value=move || scheme_name.get()
                        on:input=move |ev| scheme_name.set(input_value(&ev)) />
                </div>
                {move || {
                    let info = name_info();
                    if info.is_empty() { None } else {
                        Some(view! { <p class="text-error text-sm mt-1">{info}</p> })
                    }
                }}
                <div class="modal-action">
                    <button class="btn btn-outline" on:click=move |_| back_to_colors()>"Cancel"</button>
                    <button class=move || if name_exists() { "btn btn-error" } else { "btn btn-success" }
                        disabled=move || !save_valid()
                        on:click=move |_| {
                            let name = scheme_name.get().trim().to_owned();
                            if save_valid() {
                                store.save_color_scheme(name);
                                back_to_colors();
                            }
                        }>
                        {move || if name_exists() { "Overwrite" } else { "Save" }}
                    </button>
                </div>
            </div>
            <div class="modal-backdrop" on:click=move |_| back_to_colors()></div>
        </div>
    }
}

#[component]
fn ChangeAlarmColorsModal() -> impl IntoView {
    let store = expect_context::<Store>();
    let selected_scheme = RwSignal::new(String::new());
    let cancel = move || {
        store.close_modal();
        store.open_modal(Modal::Settings);
    };
    let apply_and_close = move || {
        store.close_modal();
        store.open_modal(Modal::Settings);
    };
    view! {
        <div class="modal modal-open" role="dialog" aria-modal="true" style="z-index: 1020;">
            <div class="modal-box max-w-sm">
                <button class="btn btn-sm btn-circle btn-ghost absolute right-2 top-2" aria-label="Close" title="Close" on:click=move |_| cancel()>
                    <LucideIcon icon=Icon::Close size=16 />
                </button>
                <h3 class="font-bold text-lg mb-4">"Color Mode Change"</h3>
                <p>"Do you want to change the alarm colors?"</p>
                <div class="form-control mt-3">
                    <select class="select select-bordered w-full"
                        on:change=move |ev| selected_scheme.set(select_value(&ev))>
                        <option value="">"Load Theme"</option>
                        {move || {
                            store.data.with(|data| data.state.web_colors.keys().cloned().collect::<Vec<_>>())
                                .into_iter().map(|name| {
                                    let value = name.clone();
                                    view! { <option value=value>{name}</option> }
                                }).collect_view()
                        }}
                    </select>
                </div>
                <div class="modal-action flex gap-2">
                    <button class="btn btn-error" on:click=move |_| cancel()>"Cancel"</button>
                    <button class="btn btn-primary" on:click=move |_| {
                        let name = selected_scheme.get();
                        if !name.is_empty() {
                            store.load_color_scheme(&name);
                            apply_and_close();
                        }
                    }>"Load"</button>
                    <button class="btn btn-success" on:click=move |_| {
                        store.set_default_card_colors();
                        apply_and_close();
                    }>"Default"</button>
                </div>
            </div>
            <div class="modal-backdrop" on:click=move |_| cancel()></div>
        </div>
    }
}

#[component]
fn ClearSettingsModal() -> impl IntoView {
    let store = expect_context::<Store>();
    let close = move || store.close_modal();
    view! {
        <div class="modal modal-open" role="dialog" aria-modal="true" style="z-index: 1010;">
            <div class="modal-box max-w-sm">
                <button class="btn btn-sm btn-circle btn-ghost absolute right-2 top-2" aria-label="Close" title="Close" on:click=move |_| close()>
                    <LucideIcon icon=Icon::Close size=16 />
                </button>
                <h3 class="font-bold text-lg mb-4">"Clear settings and Log Out"</h3>
                <p>"Are you sure?"</p>
                <div class="modal-action">
                    <button class="btn" on:click=move |_| close()>"Cancel"</button>
                    <button class="btn btn-error" on:click=move |_| store.clear_settings_logout()>"OK"</button>
                </div>
            </div>
            <div class="modal-backdrop" on:click=move |_| close()></div>
        </div>
    }
}

#[component]
fn AboutModal() -> impl IntoView {
    let store = expect_context::<Store>();
    let close = move || store.close_modal();
    view! {
        <div class="modal modal-open" role="dialog" aria-modal="true" style="z-index: 1000;">
            <div class="modal-box">
                <button class="btn btn-sm btn-circle btn-ghost absolute right-2 top-2" aria-label="Close" title="Close" on:click=move |_| close()>
                    <LucideIcon icon=Icon::Close size=16 />
                </button>
                <h3 class="font-bold text-lg mb-4">"About Untamo"</h3>
                <div class="py-2">
                    <span>"This project aims to implement a cross device alarm clock with synchronization capabilities."</span>
                    <a class="btn btn-outline btn-sm mt-4 about-github-link"
                        href="https://github.com/jiiihpeeh/project-untamo"
                        target="_blank" rel="noopener noreferrer"
                        aria-label="Open GitHub repository" title="GitHub Repository">
                        <LucideIcon icon=Icon::Github size=16 />
                        <span>"GitHub Repository"</span>
                    </a>
                </div>
                <div class="modal-action">
                    <button class="btn btn-primary" on:click=move |_| close()>"OK"</button>
                </div>
            </div>
            <div class="modal-backdrop" on:click=move |_| close()></div>
        </div>
    }
}

#[component]
fn ServerLocationModal() -> impl IntoView {
    let store = expect_context::<Store>();
    let address = RwSignal::new(store.data.with(|data| data.state.address.clone()));
    let close = move || store.close_modal();
    view! {
        <div class="modal modal-open" role="dialog" aria-modal="true" style="z-index: 1000;">
            <div class="modal-box">
                <button class="btn btn-sm btn-circle btn-ghost absolute right-2 top-2" aria-label="Close" title="Close" on:click=move |_| close()>
                    <LucideIcon icon=Icon::Close size=16 />
                </button>
                <h3 class="font-bold text-lg mb-4">"Set Server Address"</h3>
                <div class="form-control">
                    <label class="label"><span class="label-text">"Address"</span></label>
                    <div class="flex items-center gap-2">
                        <input class="input input-bordered flex-1" type="text"
                            prop:value=move || address.get()
                            on:input=move |ev| address.set(input_value(&ev)) />
                        <button class="btn btn-neutral" on:click=move |_| {
                            let url = address.get();
                            spawn_local(async move {
                                match WebClient::ping(&url).await {
                                    Ok(_) => store.toast(ToastKind::Success, "Server Ping", "Server is online"),
                                    Err(_) => store.toast(ToastKind::Error, "Server Ping", "Server is not responding"),
                                }
                            });
                        }>"Test"</button>
                    </div>
                </div>
                <div class="modal-action">
                    <button class="btn btn-outline btn-sm" on:click=move |_| close()>"Cancel"</button>
                    <button class="btn btn-error btn-sm" on:click=move |_| {
                        if store.set_address(address.get()) {
                            close();
                        }
                    }>"Apply"</button>
                </div>
            </div>
            <div class="modal-backdrop" on:click=move |_| close()></div>
        </div>
    }
}

#[component]
fn ProfileModal() -> impl IntoView {
    let store = expect_context::<Store>();
    let initial = store.data.with(|data| data.state.user.clone());
    let initial_email = initial.email.clone();
    let screen_name = RwSignal::new(initial.screen_name.clone());
    let first_name = RwSignal::new(initial.first_name.clone());
    let last_name = RwSignal::new(initial.last_name.clone());
    let email = RwSignal::new(initial.email.clone());
    let password = RwSignal::new(String::new());
    let change_password = RwSignal::new(false);
    let new_password = RwSignal::new(String::new());
    let confirm_password = RwSignal::new(String::new());
    let close = move || store.close_modal();
    let can_save = move || {
        if !password.get().is_empty() && password.get().len() < 6 {
            return false;
        }
        let needs_current_password = email.get() != initial_email || change_password.get();
        if needs_current_password && password.get().is_empty() {
            return false;
        }
        !change_password.get()
            || (new_password.get().len() > 5
                && new_password.get() == confirm_password.get()
                && new_password.get() != password.get())
    };
    view! {
        <div class="modal modal-open" role="dialog" aria-modal="true" style="z-index: 1000;" id="edit_profile_modal">
            <div class="modal-box max-w-lg">
                <div class="flex items-center justify-between mb-4">
                    <h2 class="text-lg font-bold">"Edit profile"</h2>
                    <button class="btn btn-sm btn-circle btn-ghost" aria-label="Close" title="Close" on:click=move |_| close()>
                        <LucideIcon icon=Icon::Close size=16 />
                    </button>
                </div>
                <form id="edit-profile-form" on:submit=move |ev| ev.prevent_default()>
                    <div class="form-control">
                        <label class="label"><span class="label-text">"Profile name"</span></label>
                        <input class="input input-bordered w-full" id="edit-screenName" type="text"
                            prop:value=move || screen_name.get()
                            on:input=move |ev| screen_name.set(input_value(&ev)) />
                        <label class="label"><span class="label-text">"First Name"</span></label>
                        <input class="input input-bordered w-full" id="edit-firstName" type="text"
                            prop:value=move || first_name.get()
                            on:input=move |ev| first_name.set(input_value(&ev)) />
                        <label class="label"><span class="label-text">"Last Name"</span></label>
                        <input class="input input-bordered w-full" id="edit-lastName" type="text"
                            prop:value=move || last_name.get()
                            on:input=move |ev| last_name.set(input_value(&ev)) />
                        <label class="label"><span class="label-text">"E-mail"</span></label>
                        <input class="input input-bordered w-full" id="edit-user" type="email"
                            prop:value=move || email.get()
                            on:input=move |ev| email.set(input_value(&ev)) />
                        <label class="label"><span class="label-text">"Current Password"</span></label>
                        <input class="input input-bordered w-full" id="edit-currentPassword" type="password"
                            prop:value=move || password.get()
                            on:input=move |ev| password.set(input_value(&ev)) />
                        <label class="flex items-center gap-2 mt-3 cursor-pointer">
                            <input type="checkbox" class="checkbox"
                                prop:checked=move || change_password.get()
                                on:change=move |ev| change_password.set(input_checked(&ev)) />
                            <span>"Change Password"</span>
                        </label>
                        {move || if change_password.get() {
                            Some(view! {
                                <div class="flex flex-col gap-2 mt-2">
                                    <input class="input input-bordered w-full" id="edit-newPassword" type="password" placeholder="New Password"
                                        prop:value=move || new_password.get()
                                        on:input=move |ev| new_password.set(input_value(&ev)) />
                                    <input class="input input-bordered w-full" id="edit-confirmPassword" type="password" placeholder="Confirm new Password"
                                        prop:value=move || confirm_password.get()
                                        on:input=move |ev| confirm_password.set(input_value(&ev)) />
                                </div>
                            })
                        } else { None }}
                    </div>
                </form>
                <div class="flex justify-end gap-2 mt-6">
                    <button class="btn btn-outline" on:click=move |_| close()>"Cancel"</button>
                    <button class="btn btn-success" disabled=move || !can_save() on:click=move |_| {
                        let request = EditUserRequest {
                            email: email.get(),
                            first_name: first_name.get(),
                            last_name: last_name.get(),
                            screen_name: screen_name.get(),
                            password: password.get(),
                            change_password: change_password.get().then(|| new_password.get()),
                        };
                        store.edit_profile(request, change_password.get());
                        close();
                    }>"Save"</button>
                </div>
            </div>
            <div class="modal-backdrop" on:click=move |_| close()></div>
        </div>
    }
}

#[component]
fn AdminLoginModal() -> impl IntoView {
    let store = expect_context::<Store>();
    let password = RwSignal::new(String::new());
    let close = move || store.close_modal();
    view! {
        <div class="modal modal-open" role="dialog" aria-modal="true" style="z-index: 1000;">
            <div class="modal-box max-w-sm">
                <button class="btn btn-sm btn-circle btn-ghost absolute right-2 top-2" aria-label="Close" title="Close" on:click=move |_| close()>
                    <LucideIcon icon=Icon::Close size=16 />
                </button>
                <h3 class="font-semibold text-lg mb-4">"Request admin rights?"</h3>
                <div class="form-control">
                    <label class="label"><span class="label-text">"Password"</span></label>
                    <input class="input input-bordered w-full" type="password"
                        prop:value=move || password.get()
                        on:input=move |ev| password.set(input_value(&ev)) />
                </div>
                <div class="modal-action">
                    <button class="btn btn-outline btn-sm" on:click=move |_| close()>"Cancel"</button>
                    <button class="btn btn-error btn-sm" on:click=move |_| store.admin_login(password.get())>"Apply"</button>
                </div>
            </div>
            <div class="modal-backdrop" on:click=move |_| close()></div>
        </div>
    }
}

#[component]
fn AdminConfirmModal(action: AdminAction, user: AdminUser) -> impl IntoView {
    let store = expect_context::<Store>();
    let close = move || store.close_modal();
    let id = user.user.clone();
    let active = user.active;
    let admin = user.admin;
    let (title, text, button) = match action {
        AdminAction::Activity => (
            "Activity Status",
            "Activity status of the user will be changed. Current sessions will be erased if accepted and activity is turned OFF",
            "Change Activity Status",
        ),
        AdminAction::Admin => (
            "Admin Status",
            "Admin status of the user will be changed",
            "Change Admin Status",
        ),
        AdminAction::Delete => (
            "Delete?",
            "Delete user? User information will be erased.",
            "Delete user",
        ),
    };
    view! {
        <div class="modal modal-open" role="dialog" aria-modal="true" style="z-index: 1020;">
            <div class="modal-box max-w-sm">
                <h3 class="font-bold text-lg mb-4">{title}</h3>
                <p>{text}</p>
                <div class="modal-action">
                    <button class="btn" on:click=move |_| close()>"Cancel"</button>
                    <button class="btn btn-error" on:click=move |_| match action {
                        AdminAction::Activity => store.admin_update_user(id.clone(), !active, admin),
                        AdminAction::Admin => store.admin_update_user(id.clone(), active, !admin),
                        AdminAction::Delete => store.admin_delete_user(id.clone()),
                    }>{button}</button>
                </div>
            </div>
            <div class="modal-backdrop" on:click=move |_| close()></div>
        </div>
    }
}

#[component]
fn AdminPopModal() -> impl IntoView {
    let store = expect_context::<Store>();
    let close = move || store.close_modal();
    let remaining = move || {
        store.data.with(|data| {
            if data.admin_expire > 0 {
                format_countdown(data.admin_expire, data.now)
            } else {
                "—".to_owned()
            }
        })
    };
    view! {
        <div class="modal modal-open" role="dialog" aria-modal="true" style="z-index: 1000;">
            <div class="modal-box max-w-xs">
                <button class="btn btn-sm btn-circle btn-ghost absolute right-2 top-2" aria-label="Close" title="Close" on:click=move |_| close()>
                    <LucideIcon icon=Icon::Close size=16 />
                </button>
                <h3 class="font-bold text-lg mb-2 text-center">"Admin Info"</h3>
                <div class="text-center mb-4">
                    <div class="text-sm opacity-70">"Session time left"</div>
                    <div class="text-error font-bold text-lg">{remaining}</div>
                </div>
                <div class="flex justify-center">
                    <button class="btn btn-sm" on:click=move |_| store.admin_end_session()>"End Admin Session"</button>
                </div>
            </div>
            <div class="modal-backdrop" on:click=move |_| close()></div>
        </div>
    }
}

#[component]
fn UserMenuModal() -> impl IntoView {
    let store = expect_context::<Store>();
    let close = move || store.close_modal();
    let admin = move || store.data.with(|data| data.state.user.admin);
    let valid = move || {
        store
            .data
            .with(|data| data.session_status == SessionStatus::Valid)
    };
    view! {
        <div class="modal modal-open" role="dialog" aria-modal="true" style="z-index: 1000;">
            <div class="modal-box max-w-xs">
                <button class="btn btn-sm btn-circle btn-ghost absolute right-2 top-2" aria-label="Close" title="Close" on:click=move |_| close()>
                    <LucideIcon icon=Icon::Close size=16 />
                </button>
                <h3 class="font-bold text-lg mb-4">"User Actions"</h3>
                <div class="flex flex-col gap-2">
                    <button class="btn btn-block" disabled=move || !valid()
                        on:click=move |_| store.open_modal(Modal::Profile)>"Edit Profile"</button>
                    {move || if admin() {
                        Some(view! {
                            <button class="btn btn-block btn-error" disabled=move || !valid()
                                on:click=move |_| store.open_modal(Modal::AdminLogin)>
                                "Admin Log In"
                            </button>
                        })
                    } else { None }}
                    <button id="logout-button" class="btn btn-block btn-error btn-outline" on:click=move |_| store.logout()>
                        "Log Out"
                    </button>
                    <button class="btn btn-block" on:click=move |_| {
                        store.force_update();
                        close();
                    }>"Check & Refresh Session"</button>
                    <button class="btn btn-block" on:click=move |_| store.open_modal(Modal::About)>"About Untamo"</button>
                </div>
            </div>
            <div class="modal-backdrop" on:click=move |_| close()></div>
        </div>
    }
}

#[component]
fn ForgotPasswordModal() -> impl IntoView {
    let store = expect_context::<Store>();
    let email = RwSignal::new(String::new());
    let close = move || store.close_modal();
    view! {
        <div class="modal modal-open" role="dialog" aria-modal="true" style="z-index: 1000;">
            <div class="modal-box">
                <button class="btn btn-sm btn-circle btn-ghost absolute right-2 top-2" aria-label="Close" title="Close" on:click=move |_| close()>
                    <LucideIcon icon=Icon::Close size=16 />
                </button>
                <h3 class="font-bold text-lg mb-4">"Reset Password"</h3>
                <div class="py-2">
                    <span>"Enter your email address to reset your password."</span>
                    <div class="form-control mt-2">
                        <input class="input input-bordered w-full" type="text"
                            prop:value=move || email.get()
                            on:input=move |ev| email.set(input_value(&ev)) />
                    </div>
                </div>
                <div class="modal-action">
                    <button class="btn btn-primary" on:click=move |_| close()>"Cancel"</button>
                    <div class="flex-1"></div>
                    <button class="btn btn-success" on:click=move |_| {
                        let email = email.get();
                        close();
                        store.forgot_password(email);
                    }>"Reset"</button>
                </div>
            </div>
            <div class="modal-backdrop" on:click=move |_| close()></div>
        </div>
    }
}

#[component]
fn ResendActivationModal() -> impl IntoView {
    let store = expect_context::<Store>();
    let email = RwSignal::new(String::new());
    let close = move || store.close_modal();
    view! {
        <div class="modal modal-open" role="dialog" aria-modal="true" style="z-index: 1000;">
            <div class="modal-box">
                <button class="btn btn-sm btn-circle btn-ghost absolute right-2 top-2" aria-label="Close" title="Close" on:click=move |_| close()>
                    <LucideIcon icon=Icon::Close size=16 />
                </button>
                <h3 class="font-bold text-lg mb-4">"Resend Activation"</h3>
                <div class="py-2">
                    <span>"Enter your email address to send a new activation code."</span>
                    <div class="form-control mt-2">
                        <input class="input input-bordered w-full" type="text"
                            prop:value=move || email.get()
                            on:input=move |ev| email.set(input_value(&ev)) />
                    </div>
                </div>
                <div class="modal-action">
                    <button class="btn btn-primary" on:click=move |_| close()>"Cancel"</button>
                    <div class="flex-1"></div>
                    <button class="btn btn-success" on:click=move |_| {
                        let email = email.get();
                        close();
                        store.resend_activation(email);
                    }>"Send"</button>
                </div>
            </div>
            <div class="modal-backdrop" on:click=move |_| close()></div>
        </div>
    }
}

thread_local! {
    static QR_STREAM: RefCell<Option<MediaStream>> = const { RefCell::new(None) };
    static QR_INTERVAL: RefCell<Option<Interval>> = const { RefCell::new(None) };
}

fn stop_qr_stream() {
    QR_STREAM.with(|slot| {
        if let Some(stream) = slot.borrow_mut().take() {
            let tracks = stream.get_tracks();
            for index in 0..tracks.length() {
                if let Ok(track) = tracks.get(index).dyn_into::<MediaStreamTrack>() {
                    track.stop();
                }
            }
        }
    });
}

fn parse_qr_payload(raw: &str, default_server: String) -> (String, String) {
    let trimmed = raw.trim();
    if trimmed.starts_with('{') {
        match serde_json::from_str::<serde_json::Value>(trimmed) {
            Ok(value) => (
                value
                    .get("server")
                    .and_then(|value| value.as_str())
                    .unwrap_or_default()
                    .to_owned(),
                value
                    .get("token")
                    .and_then(|value| value.as_str())
                    .unwrap_or_default()
                    .to_owned(),
            ),
            Err(_) => (String::new(), String::new()),
        }
    } else {
        (default_server, trimmed.to_owned())
    }
}

const QR_LOGO_PNG: &[u8] = include_bytes!("../assets/icon-128.png");

fn render_qr_data_url(payload: &str) -> Option<String> {
    let code =
        qrcode::QrCode::with_error_correction_level(payload.as_bytes(), qrcode::EcLevel::Q).ok()?;
    let width = code.width();
    let colors = code.to_colors();
    let mut path = String::new();
    for (index, color) in colors.iter().enumerate() {
        if *color == qrcode::Color::Dark {
            let x = index % width;
            let y = index / width;
            path.push_str(&format!("M{x} {y}h1v1h-1z"));
        }
    }
    let margin = 2;
    let size = width + margin * 2;
    let size_f = size as f64;
    let logo_side = size_f * 0.17;
    let logo_pad = size_f * 0.03;
    let box_side = logo_side + logo_pad * 2.0;
    let box_pos = (size_f - box_side) / 2.0;
    let logo_pos = box_pos + logo_pad;
    let logo_radius = (logo_pad * 1.5).max(0.6);
    let logo_data = base64::engine::general_purpose::STANDARD.encode(QR_LOGO_PNG);
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {size} {size}\" shape-rendering=\"crispEdges\"><rect width=\"{size}\" height=\"{size}\" fill=\"#ffffff\"/><path transform=\"translate({margin} {margin})\" d=\"{path}\" fill=\"#000000\"/><rect x=\"{box_pos:.2}\" y=\"{box_pos:.2}\" width=\"{box_side:.2}\" height=\"{box_side:.2}\" rx=\"{logo_radius:.2}\" fill=\"#ffffff\"/><image x=\"{logo_pos:.2}\" y=\"{logo_pos:.2}\" width=\"{logo_side:.2}\" height=\"{logo_side:.2}\" preserveAspectRatio=\"xMidYMid meet\" href=\"data:image/png;base64,{logo_data}\"/></svg>"
    );
    Some(format!(
        "data:image/svg+xml;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(svg)
    ))
}

fn qr_camera_unsupported_message() -> &'static str {
    if cfg!(debug_assertions) {
        "This browser cannot scan QR codes. Enter the payload below."
    } else {
        "This browser cannot scan QR codes. Use a supported browser or sign in with email and password."
    }
}

#[component]
fn QrLoginModal() -> impl IntoView {
    let store = expect_context::<Store>();
    let payload = RwSignal::new(String::new());
    let camera_error = RwSignal::new(String::new());
    let scanning = RwSignal::new(false);

    let submit_qr = Callback::new(move |raw: String| {
        let default_server = store.data.with_untracked(|data| data.state.address.clone());
        let (server, token) = parse_qr_payload(&raw, default_server);
        if token.is_empty() {
            store.toast(ToastKind::Error, "QR Login", "Invalid QR code payload");
            return;
        }
        scanning.set(false);
        stop_qr_stream();
        store.close_modal();
        store.login_with_qr(server, token);
    });

    let close = move || {
        scanning.set(false);
        stop_qr_stream();
        store.close_modal();
    };
    on_cleanup(move || {
        scanning.set(false);
        stop_qr_stream();
    });

    let start_scan = move || {
        stop_qr_stream();
        scanning.set(true);
        camera_error.set(String::new());
        spawn_local(async move {
            let Some(win) = window() else {
                camera_error.set("Camera is not available.".to_owned());
                scanning.set(false);
                return;
            };
            let media_devices = match win.navigator().media_devices() {
                Ok(devices) => devices,
                Err(_) => {
                    camera_error.set("Camera is not available.".to_owned());
                    scanning.set(false);
                    return;
                }
            };
            let window_js: JsValue = win.clone().into();
            let detector = Reflect::get(&window_js, &JsValue::from_str("BarcodeDetector"))
                .ok()
                .and_then(|value| value.dyn_into::<Function>().ok())
                .and_then(|constructor| {
                    let options = js_sys::Object::new();
                    let formats = Array::of1(&JsValue::from_str("qr_code"));
                    let _ = Reflect::set(
                        options.as_ref(),
                        &JsValue::from_str("formats"),
                        formats.as_ref(),
                    );
                    Reflect::construct(&constructor, &Array::of1(options.as_ref())).ok()
                });
            let Some(detector) = detector else {
                camera_error.set(qr_camera_unsupported_message().to_owned());
                scanning.set(false);
                return;
            };
            let detect_fn = Reflect::get(&detector, &JsValue::from_str("detect"))
                .ok()
                .and_then(|value| value.dyn_into::<Function>().ok());
            let Some(detect_fn) = detect_fn else {
                camera_error.set(qr_camera_unsupported_message().to_owned());
                scanning.set(false);
                return;
            };
            let constraints = MediaStreamConstraints::new();
            constraints.set_video_bool(true);
            constraints.set_audio_bool(false);
            let promise = match media_devices.get_user_media_with_constraints(&constraints) {
                Ok(promise) => promise,
                Err(_) => {
                    camera_error.set("Camera is not available.".to_owned());
                    scanning.set(false);
                    return;
                }
            };
            let stream_js = match JsFuture::from(promise).await {
                Ok(value) => value,
                Err(_) => {
                    camera_error.set("Camera permission denied or unavailable.".to_owned());
                    scanning.set(false);
                    return;
                }
            };
            let stream: MediaStream = match stream_js.dyn_into() {
                Ok(stream) => stream,
                Err(_) => {
                    camera_error.set("Camera is not available.".to_owned());
                    scanning.set(false);
                    return;
                }
            };
            QR_STREAM.with(|slot| *slot.borrow_mut() = Some(stream.clone()));
            let video = window()
                .and_then(|w| w.document())
                .and_then(|d| d.get_element_by_id("qrScanReader"))
                .and_then(|element| element.dyn_into::<HtmlVideoElement>().ok());
            let Some(video) = video else {
                camera_error.set("Camera preview is unavailable.".to_owned());
                scanning.set(false);
                stop_qr_stream();
                return;
            };
            video.set_src_object(Some(&stream));
            let _ = video.play();

            while scanning.get_untracked() {
                let Some(video) = window()
                    .and_then(|w| w.document())
                    .and_then(|d| d.get_element_by_id("qrScanReader"))
                    .and_then(|element| element.dyn_into::<HtmlVideoElement>().ok())
                else {
                    break;
                };
                let Ok(result) = detect_fn.call1(&detector, video.as_ref()) else {
                    camera_error.set("QR scanning failed.".to_owned());
                    break;
                };
                let Ok(promise) = result.dyn_into::<js_sys::Promise>() else {
                    camera_error.set("QR scanning failed.".to_owned());
                    break;
                };
                if let Ok(value) = JsFuture::from(promise).await
                    && let Ok(array) = value.dyn_into::<Array>()
                    && array.length() > 0
                {
                    let first = array.get(0);
                    if let Ok(raw) = Reflect::get(&first, &JsValue::from_str("rawValue"))
                        && let Some(raw) = raw.as_string()
                    {
                        scanning.set(false);
                        stop_qr_stream();
                        submit_qr.run(raw);
                        break;
                    }
                }
                TimeoutFuture::new(250).await;
            }
            scanning.set(false);
            stop_qr_stream();
        });
    };

    view! {
        <div class="modal modal-open" role="dialog" aria-modal="true" style="z-index: 1000;">
            <div class="modal-box max-w-sm">
                <button class="btn btn-sm btn-circle btn-ghost absolute right-2 top-2" aria-label="Close" title="Close" on:click=move |_| close()>
                    <LucideIcon icon=Icon::Close size=16 />
                </button>
                <h3 class="font-bold text-lg mb-4">"Scan QR code"</h3>
                <div class="py-2">
                    <video id="qrScanReader" class="w-full" autoplay=true playsinline=true></video>
                </div>
                {move || {
                    let error = camera_error.get();
                    if error.is_empty() {
                        None
                    } else {
                        Some(view! { <p class="text-sm text-warning mb-2">{error}</p> })
                    }
                }}
                <div class="modal-action">
                    <button class="btn btn-primary" disabled=move || scanning.get() on:click=move |_| start_scan()>
                        {move || if scanning.get() { "Camera Active" } else { "Activate Camera" }}
                    </button>
                </div>
                {move || {
                    if cfg!(debug_assertions) {
                        Some(view! {
                            <>
                            <div class="divider my-2"></div>
                            <p class="text-sm opacity-70 mb-1">"Or enter the QR token / payload manually:"</p>
                            <input class="input input-bordered w-full" type="text"
                                prop:value=move || payload.get()
                                on:input=move |ev| payload.set(input_value(&ev)) />
                            </>
                        })
                    } else {
                        None
                    }
                }}
                <div class="modal-action">
                    <button class="btn btn-outline btn-sm" on:click=move |_| close()>"Cancel"</button>
                    {move || {
                        if cfg!(debug_assertions) {
                            Some(view! {
                                <button class="btn btn-success btn-sm" on:click=move |_| submit_qr.run(payload.get())>"Log In"</button>
                            })
                        } else {
                            None
                        }
                    }}
                </div>
            </div>
            <div class="modal-backdrop" on:click=move |_| close()></div>
        </div>
    }
}

#[component]
fn QrPairingModal() -> impl IntoView {
    let store = expect_context::<Store>();
    let payload = RwSignal::new(String::new());
    let qr_image = RwSignal::new(String::new());
    let close = move || store.close_modal();

    let refresh = Callback::new(move |_: ()| {
        let client = store.client();
        spawn_local(async move {
            if let Ok(response) = client.qr_token().await {
                let configured = store.data.with_untracked(|data| data.state.address.clone());
                let base = if response.server.trim().is_empty() {
                    configured
                } else {
                    response.server.trim().trim_end_matches('/').to_owned()
                };
                let value = format!(
                    "{{\"token\":\"{}\",\"server\":\"{}\"}}",
                    response.qr_token, base
                );
                if let Some(image) = render_qr_data_url(&value) {
                    qr_image.set(image);
                }
                payload.set(value);
            }
        });
    });

    Effect::new(move |_| {
        refresh.run(());
        QR_INTERVAL.with(|slot| {
            if let Some(interval) = slot.borrow_mut().take() {
                interval.cancel();
            }
            *slot.borrow_mut() = Some(Interval::new(15_000, move || {
                refresh.run(());
            }));
        });
    });
    on_cleanup(move || {
        QR_INTERVAL.with(|slot| {
            if let Some(interval) = slot.borrow_mut().take() {
                interval.cancel();
            }
        });
    });

    view! {
        <div class="modal modal-open" role="dialog" aria-modal="true" style="z-index: 1010;">
            <div class="modal-box max-w-sm">
                <button class="btn btn-sm btn-circle btn-ghost absolute right-2 top-2" aria-label="Close" title="Close" on:click=move |_| close()>
                    <LucideIcon icon=Icon::Close size=16 />
                </button>
                <h3 class="font-bold text-lg mb-4">"Scan QR code"</h3>
                <div class="flex justify-center pb-4">
                    {move || {
                        let image = qr_image.get();
                        if image.is_empty() {
                            None
                        } else {
                            Some(view! {
                                <img src=image alt="Pairing QR code" width="228" height="228"
                                    style="background: white; border-radius: 6px;" />
                            })
                        }
                    }}
                </div>
                <p class="text-sm opacity-70 mb-2">"Scan or copy this pairing payload:"</p>
                <textarea class="textarea textarea-bordered w-full" readonly rows="4"
                    prop:value=move || payload.get()></textarea>
                <div class="modal-action">
                    <button class="btn btn-sm" on:click=move |_| refresh.run(())>
                        <LucideIcon icon=Icon::RefreshCw size=14 />
                        "Refresh"
                    </button>
                </div>
            </div>
            <div class="modal-backdrop" on:click=move |_| close()></div>
        </div>
    }
}

#[component]
fn TaskModal() -> impl IntoView {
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
    let press_start = RwSignal::new(None::<f64>);
    let threshold = store.data.with_untracked(|data| data.state.snooze_press) as f64;

    let start_press = move |ev: web_sys::MouseEvent| {
        ev.prevent_default();
        press_start.set(Some(js_sys::Date::now()));
    };
    let stop_press = move |ev: web_sys::MouseEvent| {
        ev.prevent_default();
        if let Some(start) = press_start.get_untracked() {
            press_start.set(None);
            if js_sys::Date::now() - start >= threshold {
                store.snooze_alarm();
            }
        }
    };
    let start_touch = move |ev: web_sys::TouchEvent| {
        ev.prevent_default();
        press_start.set(Some(js_sys::Date::now()));
    };
    let stop_touch = move |ev: web_sys::TouchEvent| {
        ev.prevent_default();
        if let Some(start) = press_start.get_untracked() {
            press_start.set(None);
            if js_sys::Date::now() - start >= threshold {
                store.snooze_alarm();
            }
        }
    };

    view! {
        <div class="modal modal-open" role="dialog" aria-modal="true" style="z-index: 1020;">
            <div class="modal-box max-w-sm">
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
                    <button class="btn btn-primary"
                        on:mousedown=start_press
                        on:mouseup=stop_press
                        on:mouseleave=move |_| press_start.set(None)
                        on:touchstart=start_touch
                        on:touchend=stop_touch>
                        "Brain Freeze - Snooze"
                    </button>
                </div>
                <p class="text-xs opacity-60 text-center mt-2">"Press and hold the snooze button to snooze."</p>
            </div>
            <div class="modal-backdrop"></div>
        </div>
    }
}
