use leptos::prelude::*;

use crate::icons::{Icon, LucideIcon};

#[component]
pub(super) fn WheelMenu(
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
