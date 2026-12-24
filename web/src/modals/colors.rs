use crate::icons::{Icon, LucideIcon};
use crate::state::{Modal, Store};
use crate::ui::{input_value, select_value};
use leptos::prelude::*;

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
pub(super) fn AlarmColorsModal() -> impl IntoView {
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

    modal_shell!(
        z = "1010",
        box_class = "modal-box",
        box_style = "max-width: min(560px, 92vw);",
        close = close,
        {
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
        }
    );
}

#[component]
pub(super) fn SaveColorSchemeModal() -> impl IntoView {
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
    modal_shell!(
        z = "1020",
        box_class = "modal-box max-w-sm",
        close = back_to_colors,
        {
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
        }
    );
}

#[component]
pub(super) fn ChangeAlarmColorsModal() -> impl IntoView {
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
    modal_shell!(
        z = "1020",
        box_class = "modal-box max-w-sm",
        close = cancel,
        {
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
        }
    );
}
