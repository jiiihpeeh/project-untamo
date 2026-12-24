use leptos::prelude::*;
use untamo_core::models::*;

use crate::emoji::EmojiPicker;
use crate::icons::{DeviceIcon, Icon, LucideIcon};
use crate::state::{Modal, Store};
use crate::ui::input_value;

use super::common::WheelMenu;

#[component]
fn DeviceEditorFields(name: RwSignal<String>, device_type: RwSignal<DeviceType>) -> impl IntoView {
    let show_emoji = RwSignal::new(false);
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
    }
}

#[component]
pub(super) fn AddDeviceModal() -> impl IntoView {
    let store = expect_context::<Store>();
    let name = RwSignal::new(String::new());
    let device_type = RwSignal::new(DeviceType::Browser);
    let close = move || store.close_modal();
    modal_shell!(
        z = "1010",
        box_class = "modal-box max-w-sm",
        close = close,
        {
            <h3 class="font-bold text-lg mb-4">"Insert Device Name"</h3>
            <DeviceEditorFields name=name device_type=device_type />
            <div class="modal-action">
                <button class="btn btn-outline" on:click=move |_| close()>"Cancel"</button>
                <button class="btn btn-primary" on:click=move |_| {
                    store.add_device(name.get(), device_type.get());
                }>"Add"</button>
            </div>
        }
    );
}

#[component]
pub(super) fn EditDeviceModal(device: Device) -> impl IntoView {
    let store = expect_context::<Store>();
    let name = RwSignal::new(device.device_name.clone());
    let device_type = RwSignal::new(device.device_type);
    let id = device.id.clone();
    let initial = device.clone();
    let close = move || store.close_modal();
    let changed =
        move || name.get() != initial.device_name || device_type.get() != initial.device_type;
    modal_shell!(
        z = "1010",
        box_class = "modal-box max-w-sm",
        close = close,
        {
            <h3 class="font-bold text-lg mb-4">"Edit Device"</h3>
            <DeviceEditorFields name=name device_type=device_type />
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
        }
    );
}

#[component]
pub(super) fn DeleteDeviceModal(device: Device) -> impl IntoView {
    let store = expect_context::<Store>();
    let id = device.id.clone();
    let name = device.device_name.clone();
    let close = move || store.close_modal();
    modal_shell!(
        id = "DeviceDeletePopUp",
        no_close;
        z = "1010",
        box_class = "modal-box max-w-sm",
        close = close,
        {
            <h3 class="font-bold text-lg mb-4">
                "Delete device " <strong>{name}</strong> "?"
            </h3>
            <p>"Are you sure?"</p>
            <div class="modal-action">
                <button class="btn" on:click=move |_| close()>"Cancel"</button>
                <button class="btn btn-error" on:click=move |_| store.delete_device(id.clone())>"Delete"</button>
            </div>
        }
    );
}

#[component]
pub(super) fn DeviceMenuModal() -> impl IntoView {
    let store = expect_context::<Store>();
    let close = move || store.close_modal();
    modal_shell!(
        z = "1000",
        box_class = "modal-box",
        close = close,
        {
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
        }
    );
}
