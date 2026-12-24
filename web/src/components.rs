use leptos::prelude::*;

use crate::icons::DeviceIcon;
use crate::state::Store;

#[component]
pub fn DeviceSelectionTable(
    selected: Signal<Vec<String>>,
    on_toggle: Callback<String>,
) -> impl IntoView {
    let store = expect_context::<Store>();
    view! {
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
                            let selected = selected.get();
                            devices
                                .into_iter()
                                .map(|device| {
                                    let id = device.id.clone();
                                    let checked = selected.contains(&device.id);
                                    let device_type = device.device_type;
                                    view! {
                                        <tr>
                                            <td>
                                                <label class="flex items-center gap-2 cursor-pointer">
                                                    <input
                                                        type="checkbox"
                                                        class="checkbox checkbox-sm"
                                                        prop:checked=checked
                                                        on:change=move |_| on_toggle.run(id.clone())
                                                    />
                                                    <span class="flex items-center gap-1">
                                                        {device.device_name.clone()}
                                                        <DeviceIcon device=device_type size=15 />
                                                    </span>
                                                </label>
                                            </td>
                                            <td>{device_type.as_str()}</td>
                                        </tr>
                                    }
                                })
                                .collect_view()
                        }}
                    </tbody>
                </table>
            </div>
        </div>
    }
}

#[component]
pub fn HoldToSnoozeButton(
    #[prop(optional, into)] id: Option<String>,
    #[prop(into)] class: String,
    #[prop(optional, into)] title: Option<String>,
    #[prop(optional, into)] style: Option<String>,
    children: Children,
) -> impl IntoView {
    let store = expect_context::<Store>();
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
        <button
            id=id
            class=class
            title=title
            style=style
            on:mousedown=start_press
            on:mouseup=stop_press
            on:mouseleave=move |_| press_start.set(None)
            on:touchstart=start_touch
            on:touchend=stop_touch
        >
            {children()}
        </button>
    }
}
