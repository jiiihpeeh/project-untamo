use std::cell::RefCell;

use base64::Engine as _;
use chrono::Local;
use gloo_timers::callback::Timeout;
use leptos::prelude::*;
use untamo_core::models::*;
use wasm_bindgen_futures::spawn_local;

use crate::clock::{AnimatedClock, ClockSlot};
use crate::icons::{DeviceIcon, Icon, LucideIcon};
use crate::modals::TimerPickerModal;
use crate::state::{
    Modal, Route, Store, ToastKind, alarm_time_label, alarm_weekday_label, map_devices,
    sorted_visible_alarms,
};
use crate::ui::{input_checked, input_value};

thread_local! {
    static REGISTER_CHECK_TIMER: RefCell<Option<Timeout>> = const { RefCell::new(None) };
}

fn submit_button_class(light: bool) -> &'static str {
    if light {
        "btn btn-neutral"
    } else {
        "btn btn-primary"
    }
}

#[component]
pub fn LoginPage() -> impl IntoView {
    let store = expect_context::<Store>();
    let email = RwSignal::new(String::new());
    let password = RwSignal::new(String::new());
    let can_submit = move || {
        let email = email.get();
        email.contains('@') && email.len() > 3 && password.get().len() > 5
    };
    let light = move || store.data.with(|data| data.state.is_light);
    let login_style = move || {
        store.data.with(|data| {
            let reserved = data.state.mt + data.state.mb + data.state.height + 2;
            format!(
                "min-height: calc(100vh - {reserved}px); display: flex; flex-direction: column; align-items: center; justify-content: center; padding: 16px 0; box-sizing: border-box;"
            )
        })
    };

    view! {
        <div style=login_style>
            <form on:submit=move |ev| {
                ev.prevent_default();
                if can_submit() {
                    store.login(email.get(), password.get());
                }
            }>
                <div
                    class=move || if light() { "UserForm" } else { "UserFormDark" }
                    style="width: min(500px, 90vw); margin: 0 auto;"
                >
                    <div style="width: 95%; margin: 0 auto; padding-bottom: 16px;">
                        <div class="form-control">
                            <label class="label" for="email">
                                <span class="label-text">"Email"</span>
                            </label>
                            <input
                                class="input input-bordered w-full"
                                type="email"
                                id="email"
                                autocomplete="email"
                                prop:value=move || email.get()
                                on:input=move |ev| email.set(input_value(&ev))
                            />
                        </div>
                        <div class="form-control">
                            <label class="label" for="password">
                                <span class="label-text">"Password"</span>
                            </label>
                            <input
                                class="input input-bordered w-full"
                                type="password"
                                id="password"
                                autocomplete="current-password"
                                prop:value=move || password.get()
                                on:input=move |ev| password.set(input_value(&ev))
                            />
                        </div>
                        <div class="divider my-1"></div>
                        <button
                            type="submit"
                            id="submit"
                            class=move || format!("btn {}", submit_button_class(light()))
                            style="margin-top: 1%; margin-bottom: 1%;"
                            disabled=move || !can_submit()
                        >
                            "Log In"
                        </button>
                    </div>
                </div>
            </form>
            <div class="flex items-center justify-center">
                <div class="flex flex-col gap-3">
                    <div class="flex items-center gap-2" style="margin-top: 50px;">
                        <button
                            class=move || format!("btn btn-xs {}", submit_button_class(light()))
                            on:click=move |_| store.open_modal(Modal::ForgotPassword)
                        >
                            "Forgot Password?"
                        </button>
                        <div class="flex-1"></div>
                        <button
                            class="btn btn-xs btn-warning"
                            style="margin-left: 10px;"
                            on:click=move |_| store.navigate(Route::ResetPassword)
                        >
                            "Reset Password"
                        </button>
                    </div>
                    <button
                        class="btn btn-xs btn-success"
                        on:click=move |_| store.open_modal(Modal::ResendActivation)
                    >
                        "Didn't receive an activation email?"
                    </button>
                </div>
            </div>
            <div class="flex items-center justify-center" style="margin: 10px 0;">
                <button
                    class=move || format!("btn btn-lg btn-square {}", submit_button_class(light()))
                    aria-label="Scan QR code"
                    on:click=move |_| store.open_modal(Modal::QrLogin)
                >
                    <LucideIcon icon=Icon::QrCode size=32 />
                </button>
            </div>
        </div>
    }
}

#[component]
pub fn RegisterPage() -> impl IntoView {
    let store = expect_context::<Store>();
    let first_name = RwSignal::new(String::new());
    let last_name = RwSignal::new(String::new());
    let email = RwSignal::new(String::new());
    let password = RwSignal::new(String::new());
    let confirm = RwSignal::new(String::new());
    let question = RwSignal::new(String::new());
    let form_pass = RwSignal::new(None::<bool>);
    let light = move || store.data.with(|data| data.state.is_light);
    let match_ok = move || password.get().len() > 5 && password.get() == confirm.get();
    let register_style = move || {
        store.data.with(|data| {
            let reserved = data.state.mt + data.state.mb + data.state.height + 2;
            format!(
                "min-height: calc(100vh - {reserved}px); display: flex; flex-direction: column; align-items: center; justify-content: center; padding: 16px 0; box-sizing: border-box;"
            )
        })
    };

    Effect::new(move |_| {
        let email_value = email.get();
        let password_value = password.get();
        let first_value = first_name.get();
        let last_value = last_name.get();
        let question_value = question.get();
        REGISTER_CHECK_TIMER.with(|slot| {
            if let Some(timer) = slot.borrow_mut().take() {
                timer.cancel();
            }
        });
        form_pass.set(None);
        if password_value.len() > 4 && email_value.len() > 3 {
            let timer = Timeout::new(250, move || {
                spawn_local(async move {
                    let request = RegisterRequest {
                        email: email_value,
                        password: password_value,
                        first_name: first_value,
                        last_name: last_value,
                        question: question_value,
                    };
                    match store.check_password(&request).await {
                        Ok(pass) => form_pass.set(Some(pass)),
                        Err(_) => form_pass.set(None),
                    }
                });
            });
            REGISTER_CHECK_TIMER.with(|slot| *slot.borrow_mut() = Some(timer));
        }
    });

    on_cleanup(move || {
        REGISTER_CHECK_TIMER.with(|slot| {
            if let Some(timer) = slot.borrow_mut().take() {
                timer.cancel();
            }
        });
    });

    let submit = Callback::new(move |_: ()| {
        if !match_ok() {
            return;
        }
        let request = RegisterRequest {
            email: email.get(),
            password: password.get(),
            first_name: first_name.get(),
            last_name: last_name.get(),
            question: question.get(),
        };
        if form_pass.get_untracked() == Some(true) {
            store.register(request);
            return;
        }
        spawn_local(async move {
            match store.check_password(&request).await {
                Ok(true) => store.register(request),
                Ok(false) => store.toast(ToastKind::Error, "Registration", "Password is too weak"),
                Err(error) => store.toast(ToastKind::Error, "Registration", error.message),
            }
        });
    });

    view! {
        <div style=register_style>
        <form
            class=move || if light() { "UserForm" } else { "UserFormDark" }
            style="width: min(500px, 90vw); margin: 0 auto;"
            on:submit=move |ev| {
                ev.prevent_default();
                if match_ok() && form_pass.get_untracked() != Some(false) {
                    submit.run(());
                }
            }
        >
            <div style="width: 95%; margin: 0 auto; padding: 16px 0;">
                <div class="form-control">
                    <label class="label" for="firstName"><span class="label-text">"First name (Optional)"</span></label>
                    <input class="input input-bordered w-full" id="firstName" type="text" autocomplete="given-name"
                        prop:value=move || first_name.get()
                        on:input=move |ev| first_name.set(input_value(&ev)) />
                </div>
                <div class="form-control">
                    <label class="label" for="lastName"><span class="label-text">"Last name (Optional)"</span></label>
                    <input class="input input-bordered w-full" id="lastName" type="text" autocomplete="family-name"
                        prop:value=move || last_name.get()
                        on:input=move |ev| last_name.set(input_value(&ev)) />
                </div>
                <div class="form-control">
                    <label class="label" for="registerEmail"><span class="label-text">"Email (Required)"</span></label>
                    <input class="input input-bordered w-full" id="registerEmail" type="email" autocomplete="email"
                        prop:value=move || email.get()
                        on:input=move |ev| email.set(input_value(&ev)) />
                </div>
                <div class="form-control">
                    <label class="label" for="registerPassword"><span class="label-text">"Password"</span></label>
                    <div class="input-group">
                        <input class="input input-bordered flex-1" id="registerPassword" type="password" autocomplete="new-password"
                            prop:value=move || password.get()
                            on:input=move |ev| password.set(input_value(&ev)) />
                        <span class="input-addon">
                            {move || if password.get().len() > 5 && form_pass.get() == Some(true) {
                                view! { <span class="text-success"><LucideIcon icon=Icon::CheckCircle size=16 /></span> }.into_any()
                            } else {
                                view! { <span class="text-warning"><LucideIcon icon=Icon::AlertTriangle size=16 /></span> }.into_any()
                            }}
                        </span>
                    </div>
                </div>
                <div class="form-control">
                    <label class="label" for="confirmPassword"><span class="label-text">"Confirm Password"</span></label>
                    <div class="input-group">
                        <input class="input input-bordered flex-1" id="confirmPassword" type="password" autocomplete="new-password"
                            prop:value=move || confirm.get()
                            on:input=move |ev| confirm.set(input_value(&ev)) />
                        <span class="input-addon">
                            {move || if match_ok() {
                                view! { <span class="text-success"><LucideIcon icon=Icon::CheckCircle size=16 /></span> }.into_any()
                            } else {
                                view! { <span class="text-error"><LucideIcon icon=Icon::Ban size=16 /></span> }.into_any()
                            }}
                        </span>
                    </div>
                </div>
                <div style="display:none;">
                    <label for="question">"What is 2+7?"</label>
                    <input id="question" type="text"
                        prop:value=move || question.get()
                        on:input=move |ev| question.set(input_value(&ev)) />
                </div>
                <div class="flex items-center gap-2 mt-2">
                    <button
                        type="submit"
                        class="btn btn-primary"
                        disabled=move || !match_ok() || form_pass.get() == Some(false)
                    >
                        "Register"
                    </button>
                    <button
                        type="button"
                        class="btn btn-ghost"
                        on:click=move |_| store.navigate(Route::Login)
                    >
                        "Back to Log In"
                    </button>
                </div>
            </div>
        </form>
        </div>
    }
}

#[component]
pub fn ActivatePage() -> impl IntoView {
    let store = expect_context::<Store>();
    let verification = RwSignal::new(String::new());
    let captcha_input = RwSignal::new(String::new());
    let captcha_image = RwSignal::new(String::new());
    let captcha_refresh = RwSignal::new(0u32);

    Effect::new(move |_| {
        let _ = captcha_refresh.get();
        let client = store.client();
        spawn_local(async move {
            if let Ok(bytes) = client.activation_captcha().await {
                let image = format!(
                    "data:image/png;base64,{}",
                    base64::engine::general_purpose::STANDARD.encode(bytes)
                );
                captcha_image.set(image);
                captcha_input.set(String::new());
            }
        });
    });

    view! {
        <div class="flex flex-col items-center gap-4 p-5">
            <h1 class="text-2xl font-bold">"Activate"</h1>
            <form class="flex flex-col gap-3 w-full max-w-sm" on:submit=move |ev| ev.prevent_default()>
                <div class="form-control">
                    <label class="label"><span class="label-text">"Enter Activation Code"</span></label>
                    <input class="input input-bordered w-full" type="text"
                        prop:value=move || verification.get()
                        on:input=move |ev| verification.set(input_value(&ev)) />
                </div>
                <div class="form-control">
                    <label class="label"><span class="label-text">"Enter Captcha"</span></label>
                    {move || {
                        let image = captcha_image.get();
                        if image.is_empty() {
                            None
                        } else {
                            Some(view! { <img src=image alt="Captcha" style="max-width: 100%;" /> })
                        }
                    }}
                    <div class="flex items-center gap-2">
                        <input class="input input-bordered w-full" type="text" autocomplete="off"
                            placeholder="Type the digits shown above"
                            prop:value=move || captcha_input.get()
                            on:input=move |ev| captcha_input.set(input_value(&ev)) />
                        <button type="button" class="btn btn-ghost btn-sm"
                            on:click=move |_| captcha_refresh.update(|count| *count += 1)>
                            "New code"
                        </button>
                    </div>
                </div>
                <button
                    type="button"
                    class="btn btn-primary"
                    on:click=move |_| {
                        store.activate(verification.get(), captcha_input.get(), true);
                    }
                >
                    "Activate"
                </button>
            </form>
        </div>
    }
}

#[component]
pub fn ResetPasswordPage() -> impl IntoView {
    let store = expect_context::<Store>();
    let email = RwSignal::new(String::new());
    let password = RwSignal::new(String::new());
    let confirm = RwSignal::new(String::new());
    let token = RwSignal::new(String::new());
    let light = move || store.data.with(|data| data.state.is_light);
    let can_submit = move || {
        email.get().contains('@')
            && password.get().len() > 5
            && password.get() == confirm.get()
            && token.get().len() > 5
    };
    let page_style = move || {
        store.data.with(|data| {
            let reserved = data.state.mt + data.state.mb + data.state.height + 2;
            format!(
                "min-height: calc(100vh - {reserved}px); display: flex; flex-direction: column; align-items: center; justify-content: center; padding: 16px 0; box-sizing: border-box;"
            )
        })
    };

    view! {
        <div style=page_style>
            <form on:submit=move |ev| {
                ev.prevent_default();
                if can_submit() {
                    store.reset_password(ResetPasswordRequest {
                        email: email.get(),
                        password: password.get(),
                        confirm_password: confirm.get(),
                        password_reset_token: token.get(),
                    });
                }
            }>
                <div
                    class=move || if light() { "UserForm" } else { "UserFormDark" }
                    style="width: min(500px, 90vw); margin: 0 auto;"
                >
                    <div style="width: 95%; margin: 0 auto; padding: 16px 0;">
                        <div class="form-control">
                            <label class="label" for="resetEmail"><span class="label-text">"Email"</span></label>
                            <input class="input input-bordered w-full" id="resetEmail" type="email" autocomplete="email"
                                prop:value=move || email.get()
                                on:input=move |ev| email.set(input_value(&ev)) />
                        </div>
                        <div class="form-control">
                            <label class="label" for="resetPassword"><span class="label-text">"Password"</span></label>
                            <input class="input input-bordered w-full" id="resetPassword" type="password" autocomplete="new-password"
                                prop:value=move || password.get()
                                on:input=move |ev| password.set(input_value(&ev)) />
                        </div>
                        <div class="divider my-1"></div>
                        <div class="form-control">
                            <label class="label" for="resetConfirm"><span class="label-text">"Confirm Password"</span></label>
                            <input class="input input-bordered w-full" id="resetConfirm" type="password" autocomplete="new-password"
                                prop:value=move || confirm.get()
                                on:input=move |ev| confirm.set(input_value(&ev)) />
                        </div>
                        <div class="form-control">
                            <label class="label" for="resetToken"><span class="label-text">"Password Reset Token"</span></label>
                            <input class="input input-bordered w-full" id="resetToken" type="password"
                                prop:value=move || token.get()
                                on:input=move |ev| token.set(input_value(&ev)) />
                        </div>
                        <div class="divider my-1"></div>
                        <div class="flex items-center gap-2 mt-2">
                            <button
                                type="button"
                                class=move || format!("btn {}", submit_button_class(light()))
                                disabled=move || !can_submit()
                                on:click=move |_| {
                                    if can_submit() {
                                        store.reset_password(ResetPasswordRequest {
                                            email: email.get(),
                                            password: password.get(),
                                            confirm_password: confirm.get(),
                                            password_reset_token: token.get(),
                                        });
                                    }
                                }
                            >
                                "Reset Password"
                            </button>
                            <button
                                type="button"
                                class=move || format!("btn {}", submit_button_class(light()))
                                on:click=move |_| store.navigate(Route::Login)
                            >
                                "Back to LogIn"
                            </button>
                        </div>
                    </div>
                </div>
            </form>
        </div>
    }
}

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
                                                    <button class="btn btn-xs btn-error" on:click=move |_| store.delete_timer(id_delete.clone())>
                                                        <LucideIcon icon=Icon::Trash size=12 />
                                                        "Delete"
                                                    </button>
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
                        <div class="label"><span class="label-text">"Devices"</span></div>
                        <div class="overflow-x-auto">
                            <table class="table table-sm">
                                <thead>
                                    <tr><th>"Device"</th><th>"Type"</th></tr>
                                </thead>
                                <tbody>
                                    {move || {
                                        let devices = store.data.with(|data| data.state.devices.clone());
                                        let selected = store.data.with(|data| data.timer_editor.devices.clone());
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
                                                                        data.timer_editor.devices_initialized = true;
                                                                        if let Some(index) = data.timer_editor.devices.iter().position(|item| item == &id) {
                                                                            data.timer_editor.devices.remove(index);
                                                                        } else {
                                                                            data.timer_editor.devices.push(id.clone());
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
                                                    <button class="btn btn-xs btn-error" on:click=move |_| store.delete_timer(id_delete.clone())>
                                                        <LucideIcon icon=Icon::Trash size=12 />
                                                        "Delete"
                                                    </button>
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
pub fn PlayAlarmPage() -> impl IntoView {
    let store = expect_context::<Store>();
    // Memoize the ringing alarm so the one-second `data.now` tick does not
    // recreate the AnimatedClock child (which would reset its seek timer).
    let ringing = Memo::new(move |_| store.data.with(|data| data.ringing_alarm.clone()));
    let turn_off = RwSignal::new(false);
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
                        <button
                            id="Snooze-Button"
                            class="btn btn-circle p-2"
                            title="Press and hold to snooze"
                            style="width: 220px; height: 220px; min-height: 220px; border-radius: 50%; background: radial-gradient(circle, rgba(145,201,179,1) 0%, rgba(9,9,121,1) 0%, rgba(108,27,160,0.79) 0%, rgba(136,32,171,1) 30%, rgba(16,23,135,1) 73%, rgba(50,96,210,1) 99%);"
                            on:mousedown=start_press
                            on:mouseup=stop_press
                            on:mouseleave=move |_| press_start.set(None)
                            on:touchstart=start_touch
                            on:touchend=stop_touch
                        >
                            <span style="width: 60%; aspect-ratio: 222.62 / 303.61; pointer-events: none;">
                                <AnimatedClock variant=ClockSlot::Alarm mode=Signal::derive(|| "ring") alarm_time=alarm.time />
                            </span>
                        </button>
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

fn initials_from_email(email: &str) -> String {
    let local = email.split('@').next().unwrap_or(email).trim();
    let initials = local
        .split(|c: char| !c.is_alphanumeric())
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.chars().next())
        .take(2)
        .collect::<String>();
    if initials.is_empty() {
        local.chars().take(2).collect::<String>().to_uppercase()
    } else {
        initials.to_uppercase()
    }
}

#[component]
pub fn AdminPage() -> impl IntoView {
    let store = expect_context::<Store>();
    Effect::new(move |_| {
        let active = store.data.with_untracked(|data| {
            !data.admin_token.is_empty() && data.admin_expire > js_sys::Date::now() as i64
        });
        if !active {
            store.navigate(Route::Alarms);
        } else {
            store.admin_refresh_users();
        }
    });
    let is_owner = move || store.data.with(|data| data.state.user.owner);
    view! {
        <div class="admin-page">
            <div class="admin-shell">
                <header class="admin-header">
                    <div class="admin-heading">
                        <p class="admin-eyebrow">"Administration"</p>
                        <h1 class="admin-title">"User Management"</h1>
                        <p class="admin-subtitle">
                            "Manage account access and administrator permissions."
                        </p>
                    </div>
                    <div class="admin-header-actions">
                        <button class="btn btn-primary btn-sm admin-toolbar-btn"
                            on:click=move |_| store.admin_refresh_users()>
                            <LucideIcon icon=Icon::RefreshCw size=15 />
                            <span>"Update User List"</span>
                        </button>
                        <button class="btn btn-outline btn-sm admin-toolbar-btn"
                            disabled=move || !is_owner()
                            on:click=move |_| store.navigate(Route::Owner)>
                            <LucideIcon icon=Icon::Server size=15 />
                            <span>"Server Configuration (Owner Only)"</span>
                        </button>
                    </div>
                </header>
                <section class="admin-users-panel" aria-label="Users">
                    {move || {
                        let users = store.data.with(|data| data.admin_users.clone());
                        let current_email = store.data.with(|data| data.state.user.email.clone());
                        let total_users = users.len();
                        let active_users = users.iter().filter(|user| user.active).count();
                        let admin_users = users.iter().filter(|user| user.admin).count();
                        let user_rows = users.into_iter().map(|user| {
                            let user_activity = user.clone();
                            let user_admin = user.clone();
                            let user_delete = user.clone();
                            let is_current = user.email == current_email;
                            let disabled = user.owner || is_current;
                            let lock_title = if user.owner {
                                "Owner accounts cannot be modified"
                            } else if is_current {
                                "You cannot modify your own account"
                            } else {
                                ""
                            };
                            let toggle_class = if disabled {
                                "admin-toggle-control admin-toggle-control-disabled"
                            } else {
                                "admin-toggle-control"
                            };
                            let delete_title = if disabled { lock_title } else { "Delete user" };
                            let avatar = initials_from_email(&user.email);
                            let email = user.email.clone();
                            let user_id = user.user.clone();
                            let active_aria = format!("Active status for {email}");
                            let admin_aria = format!("Admin status for {email}");
                            let delete_aria = format!("Delete {email}");
                            view! {
                                <article class="admin-user-card">
                                    <div class="admin-user-main">
                                        <div class="admin-user-avatar" aria-hidden="true">{avatar}</div>
                                        <div class="admin-user-info">
                                            <div class="admin-user-title-row">
                                                <span class="admin-user-email">{email}</span>
                                                <span class="admin-badges">
                                                    {user.owner.then(|| view! {
                                                        <span class="admin-badge admin-badge-owner">"Owner"</span>
                                                    })}
                                                    {user.admin.then(|| view! {
                                                        <span class="admin-badge admin-badge-admin">"Admin"</span>
                                                    })}
                                                    {is_current.then(|| view! {
                                                        <span class="admin-badge admin-badge-you">"You"</span>
                                                    })}
                                                </span>
                                            </div>
                                            <div class="admin-user-meta">
                                                <span class="admin-id-label">"ID"</span>
                                                <code class="admin-user-id">{user_id}</code>
                                            </div>
                                        </div>
                                    </div>
                                    <div class="admin-user-actions">
                                        <label class=toggle_class title=lock_title>
                                            <span class="admin-toggle-label">"Active"</span>
                                            <input type="checkbox" class="toggle toggle-sm"
                                                prop:checked=user.active
                                                disabled=disabled
                                                aria-label=active_aria
                                                on:change=move |_| store.open_modal(Modal::AdminConfirm(
                                                    crate::state::AdminAction::Activity,
                                                    user_activity.clone()
                                                )) />
                                        </label>
                                        <label class=toggle_class title=lock_title>
                                            <span class="admin-toggle-label">"Admin"</span>
                                            <input type="checkbox" class="toggle toggle-sm"
                                                prop:checked=user.admin
                                                disabled=disabled
                                                aria-label=admin_aria
                                                on:change=move |_| store.open_modal(Modal::AdminConfirm(
                                                    crate::state::AdminAction::Admin,
                                                    user_admin.clone()
                                                )) />
                                        </label>
                                        <button type="button" class="admin-delete-btn"
                                            disabled=disabled
                                            title=delete_title
                                            aria-label=delete_aria
                                            on:click=move |_| store.open_modal(Modal::AdminConfirm(
                                                crate::state::AdminAction::Delete,
                                                user_delete.clone()
                                            ))>
                                            <LucideIcon icon=Icon::Trash size=15 />
                                            <span>"Delete"</span>
                                        </button>
                                    </div>
                                </article>
                            }
                        }).collect_view();
                        view! {
                            <div class="admin-list-toolbar">
                                <div class="admin-list-heading">
                                    <LucideIcon icon=Icon::Users size=16 />
                                    <span>"Users"</span>
                                    <span class="admin-count-badge">{total_users}</span>
                                </div>
                                <div class="admin-list-stats">
                                    <span class="admin-stat">
                                        <span class="admin-stat-dot admin-stat-dot-active"></span>
                                        <strong>{active_users}</strong>" active"
                                    </span>
                                    <span class="admin-stat">
                                        <span class="admin-stat-dot admin-stat-dot-admin"></span>
                                        <strong>{admin_users}</strong>" admin"
                                    </span>
                                </div>
                            </div>
                            {if total_users == 0 {
                                view! {
                                    <div class="admin-empty">
                                        <div class="admin-empty-icon">
                                            <LucideIcon icon=Icon::Users size=22 />
                                        </div>
                                        <p class="admin-empty-title">"No users to show"</p>
                                        <p class="admin-empty-text">"Use Update User List to load accounts."</p>
                                    </div>
                                }.into_any()
                            } else {
                                view! {
                                    <div class="admin-user-list">{user_rows}</div>
                                }.into_any()
                            }}
                        }
                    }}
                </section>
            </div>
        </div>
    }
}

const YEAR_MS: i64 = 31_536_000_000;
const MONTH_MS: i64 = 2_592_000_000;
const DAY_MS: i64 = 86_400_000;
const HOUR_MS: i64 = 3_600_000;
const MINUTE_MS: i64 = 60_000;

fn timing_to_ms(years: i64, months: i64, days: i64, hours: i64, minutes: i64) -> i64 {
    years * YEAR_MS + months * MONTH_MS + days * DAY_MS + hours * HOUR_MS + minutes * MINUTE_MS
}

#[component]
fn TimingField(
    label: &'static str,
    value: RwSignal<i64>,
    min: i64,
    max: i64,
    on_change: Callback<()>,
) -> impl IntoView {
    view! {
        <div class="flex flex-col items-center gap-1">
            <span class="text-xs">{label}</span>
            <div class="flex items-center gap-0.5">
                <button type="button" class="btn btn-xs btn-square"
                    on:click=move |_| {
                        value.update(|current| *current = (*current - 1).max(min));
                        on_change.run(());
                    }>"-"</button>
                <input class="input input-bordered input-xs w-14 text-center" type="number"
                    min=min max=max
                    prop:value=move || value.get().to_string()
                    on:input=move |ev| {
                        let parsed = input_value(&ev).parse::<i64>().unwrap_or(min);
                        value.set(parsed.clamp(min, max));
                        on_change.run(());
                    } />
                <button type="button" class="btn btn-xs btn-square"
                    on:click=move |_| {
                        value.update(|current| *current = (*current + 1).min(max));
                        on_change.run(());
                    }>"+"</button>
            </div>
        </div>
    }
}

#[component]
pub fn OwnerPage() -> impl IntoView {
    let store = expect_context::<Store>();
    let initialized = RwSignal::new(false);
    let years = RwSignal::new(0i64);
    let months = RwSignal::new(0i64);
    let days = RwSignal::new(0i64);
    let hours = RwSignal::new(0i64);
    let minutes = RwSignal::new(0i64);
    let show_owner_id = RwSignal::new(false);
    let show_password_email = RwSignal::new(false);

    Effect::new(move |_| {
        if initialized.get_untracked() {
            return;
        }
        let ms = store.data.with(|data| {
            data.owner_config
                .as_ref()
                .map(|config| config.session_length)
        });
        if let Some(ms) = ms {
            let ms = ms.max(0);
            years.set(ms / YEAR_MS);
            months.set((ms % YEAR_MS) / MONTH_MS);
            days.set(((ms % YEAR_MS) % MONTH_MS) / DAY_MS);
            hours.set((((ms % YEAR_MS) % MONTH_MS) % DAY_MS) / HOUR_MS);
            minutes.set(((((ms % YEAR_MS) % MONTH_MS) % DAY_MS) % HOUR_MS) / MINUTE_MS);
            initialized.set(true);
        }
    });

    Effect::new(move |_| {
        let is_owner = store.data.with_untracked(|data| data.state.user.owner);
        if !is_owner {
            store.navigate(Route::Admin);
        } else {
            store.owner_refresh();
        }
    });

    let sync_timing = Callback::new(move |_: ()| {
        let ms = timing_to_ms(
            years.get(),
            months.get(),
            days.get(),
            hours.get(),
            minutes.get(),
        );
        store.data.update(|data| {
            if let Some(config) = data.owner_config.as_mut() {
                config.session_length = ms;
            }
        });
    });

    let field = move |update: fn(&mut OwnerConfig, String)| {
        move |ev| {
            let value = input_value(&ev);
            store.data.update(|data| {
                if let Some(config) = data.owner_config.as_mut() {
                    update(config, value);
                }
            });
        }
    };

    view! {
        <div class="p-4 flex flex-col gap-4 max-w-2xl mx-auto">
            {move || {
                let Some(config) = store.data.with(|data| data.owner_config.clone()) else {
                    return view! {
                        <div class="flex justify-center py-8">
                            <div class="loading loading-spinner"></div>
                        </div>
                    }.into_any();
                };
                let password_type = if show_owner_id.get() { "text" } else { "password" };
                let db_is_remote = config.database_type == "turso-remote";
                let db_type_label = if db_is_remote { "Turso (networked)" } else { "Turso (local)" };
                let db_location_label = if db_is_remote { "Database URL" } else { "Database Path" };
                let email_password_type = if show_password_email.get() { "text" } else { "password" };
                view! {
                    <div class="flex items-center gap-3 flex-wrap">
                        <h1 class="text-2xl font-bold">"Server Configuration"</h1>
                        <span class="admin-badge admin-badge-admin">{db_type_label}</span>
                    </div>
                    <div class="card bg-base-200 p-4 flex flex-col gap-3">
                        <div class="flex items-center gap-2">
                            <h2 class="text-lg font-semibold">"Turso Database"</h2>
                        </div>
                        <div class="form-control">
                            <label class="label"><span class="label-text font-medium">"Database Type"</span></label>
                            <input class="input input-bordered w-full" type="text" disabled=true
                                prop:value=config.database_type.clone() />
                        </div>
                        <div class="form-control">
                            <label class="label"><span class="label-text font-medium">{db_location_label}</span></label>
                            <input class="input input-bordered w-full" type="text" disabled=true
                                prop:value=config.database_path.clone() />
                        </div>
                        {if db_is_remote {
                            view! {
                                <div class="flex items-center justify-between gap-2">
                                    <span class="label-text font-medium">"Auth Token"</span>
                                    <span class="text-sm opacity-70">
                                        {if config.database_auth_configured { "Configured" } else { "Not configured" }}
                                    </span>
                                </div>
                            }.into_any()
                        } else {
                            view! {
                                <p class="text-sm opacity-60">
                                    "Embedded Turso database stored locally. No auth token is required."
                                </p>
                            }.into_any()
                        }}
                        <p class="text-sm opacity-60">
                            "Database mode is set by the server environment (TURSO_DATABASE_URL / TURSO_AUTH_TOKEN)."
                        </p>
                    </div>
                    <div class="card bg-base-200 p-4 flex flex-col gap-3">
                        <div class="form-control">
                            <label class="label"><span class="label-text font-medium">"Owner ID"</span></label>
                            <div class="flex gap-2">
                                <input class="input input-bordered w-full" type=password_type
                                    prop:value=config.owner_id.clone()
                                    on:input=field(|c, v| c.owner_id = v) />
                                <button class="btn btn-sm" on:click=move |_| show_owner_id.update(|v| *v = !*v)>
                                    {move || if show_owner_id.get() { "Hide" } else { "Show" }}
                                </button>
                            </div>
                        </div>
                    </div>
                    <div class="card bg-base-200 p-4 flex flex-col gap-3">
                        <div class="form-control">
                            <label class="label"><span class="label-text font-medium">"Email Address"</span></label>
                            <input class="input input-bordered w-full" type="text"
                                prop:value=config.email.clone()
                                on:input=field(|c, v| c.email = v) />
                        </div>
                        <div class="form-control">
                            <label class="label"><span class="label-text font-medium">"Identity"</span></label>
                            <input class="input input-bordered w-full" type="text"
                                prop:value=config.email_identity.clone()
                                on:input=field(|c, v| c.email_identity = v) />
                        </div>
                        <div class="flex gap-4 flex-wrap">
                            <div class="form-control flex-1">
                                <label class="label"><span class="label-text font-medium">"Server"</span></label>
                                <input class="input input-bordered w-full" type="text"
                                    prop:value=config.email_server.clone()
                                    on:input=field(|c, v| c.email_server = v) />
                            </div>
                            <div class="form-control w-32">
                                <label class="label"><span class="label-text font-medium">"Port"</span></label>
                                <input class="input input-bordered w-full" type="number" min="0" max="9000"
                                    prop:value=config.email_port.to_string()
                                    on:input=move |ev| {
                                        let value = input_value(&ev).parse::<u16>().unwrap_or(0);
                                        store.data.update(|data| {
                                            if let Some(config) = data.owner_config.as_mut() {
                                                config.email_port = value;
                                            }
                                        });
                                    } />
                            </div>
                        </div>
                        <div class="form-control">
                            <label class="label"><span class="label-text font-medium">"Email Password"</span></label>
                            <div class="flex gap-2">
                                <input class="input input-bordered w-full" type=email_password_type
                                    prop:value=config.password.clone()
                                    on:input=field(|c, v| c.password = v) />
                                <button class="btn btn-sm" on:click=move |_| show_password_email.update(|v| *v = !*v)>
                                    {move || if show_password_email.get() { "Hide" } else { "Show" }}
                                </button>
                            </div>
                        </div>
                        <div class="flex gap-6 flex-wrap mt-2">
                            <label class="flex flex-col items-center gap-1 cursor-pointer">
                                <span class="text-sm">"PlainAuth"</span>
                                <input type="checkbox" class="toggle" prop:checked=config.email_plain_auth
                                    on:change=move |ev| {
                                        let checked = input_checked(&ev);
                                        store.data.update(|data| {
                                            if let Some(config) = data.owner_config.as_mut() {
                                                config.email_plain_auth = checked;
                                            }
                                        });
                                    } />
                            </label>
                            <label class="flex flex-col items-center gap-1 cursor-pointer">
                                <span class="text-sm">"Activate Automatically"</span>
                                <input type="checkbox" class="toggle" prop:checked=config.activate_auto
                                    on:change=move |ev| {
                                        let checked = input_checked(&ev);
                                        store.data.update(|data| {
                                            if let Some(config) = data.owner_config.as_mut() {
                                                config.activate_auto = checked;
                                            }
                                        });
                                    } />
                            </label>
                            <label class="flex flex-col items-center gap-1 cursor-pointer">
                                <span class="text-sm">"Email Activation"</span>
                                <input type="checkbox" class="toggle" prop:checked=config.activate_email
                                    disabled=config.activate_auto
                                    on:change=move |ev| {
                                        let checked = input_checked(&ev);
                                        store.data.update(|data| {
                                            if let Some(config) = data.owner_config.as_mut() {
                                                config.activate_email = checked;
                                            }
                                        });
                                    } />
                            </label>
                        </div>
                        <p class="text-sm opacity-60">"SMTP configuration"</p>
                    </div>
                    <div class="card bg-base-200 p-4">
                        <label class="label"><span class="label-text font-medium">"Session Length"</span></label>
                        <div class="flex gap-3 flex-wrap mt-2">
                            <TimingField label="Years" value=years min=0 max=100 on_change=sync_timing />
                            <TimingField label="Months" value=months min=0 max=11 on_change=sync_timing />
                            <TimingField label="Days" value=days min=0 max=30 on_change=sync_timing />
                            <TimingField label="Hours" value=hours min=0 max=23 on_change=sync_timing />
                            <TimingField label="Minutes" value=minutes min=0 max=59 on_change=sync_timing />
                        </div>
                    </div>
                    <div class="flex gap-3">
                        <button class="btn btn-primary" on:click=move |_| {
                            let config = store.data.with(|data| data.owner_config.clone());
                            if let Some(config) = config {
                                store.owner_save(config);
                                store.navigate(Route::Admin);
                            }
                        }>"Apply"</button>
                        <button class="btn btn-outline" on:click=move |_| store.navigate(Route::Admin)>"Cancel"</button>
                    </div>
                }.into_any()
            }}
        </div>
    }
}

#[component]
pub fn CluelessPage() -> impl IntoView {
    let store = expect_context::<Store>();
    view! {
        <div class="p-8 text-center">
            <h1 class="text-2xl font-bold mb-4">"Clueless"</h1>
            <button class="btn btn-primary" on:click=move |_| store.navigate(Route::Login)>"Back to Log In"</button>
        </div>
    }
}
