use leptos::prelude::*;
use untamo_core::models::*;
use wasm_bindgen_futures::spawn_local;
use web_sys::window;

use crate::api::WebClient;
use crate::icons::{Icon, LucideIcon};
use crate::state::{AdminAction, Modal, Store, ToastKind, WebPushState, format_countdown};
use crate::ui::{input_checked, input_value};

use super::alarms::PressSnoozeSlider;
use super::common::WheelMenu;

#[component]
pub(super) fn SettingsModal() -> impl IntoView {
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
    modal_shell!(
        z = "1000",
        box_class = "modal-box max-w-lg overflow-y-auto",
        close = close,
        {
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
        }
    );
}

#[component]
pub(super) fn ClearSettingsModal() -> impl IntoView {
    let store = expect_context::<Store>();
    let close = move || store.close_modal();
    modal_shell!(
        z = "1010",
        box_class = "modal-box max-w-sm",
        close = close,
        {
            <h3 class="font-bold text-lg mb-4">"Clear settings and Log Out"</h3>
            <p>"Are you sure?"</p>
            <div class="modal-action">
                <button class="btn" on:click=move |_| close()>"Cancel"</button>
                <button class="btn btn-error" on:click=move |_| store.clear_settings_logout()>"OK"</button>
            </div>
        }
    );
}

#[component]
pub(super) fn AboutModal() -> impl IntoView {
    let store = expect_context::<Store>();
    let close = move || store.close_modal();
    modal_shell!(z = "1000", close = close, {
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
    });
}

#[component]
pub(super) fn ServerLocationModal() -> impl IntoView {
    let store = expect_context::<Store>();
    let address = RwSignal::new(store.data.with(|data| data.state.address.clone()));
    let close = move || store.close_modal();
    modal_shell!(
        z = "1000",
        box_class = "modal-box",
        close = close,
        {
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
        }
    );
}

#[component]
pub(super) fn ProfileModal() -> impl IntoView {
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
    modal_shell!(
        id = "edit_profile_modal",
        no_close;
        z = "1000",
        box_class = "modal-box max-w-lg",
        close = close,
        {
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
        }
    );
}

#[component]
pub(super) fn AdminLoginModal() -> impl IntoView {
    let store = expect_context::<Store>();
    let password = RwSignal::new(String::new());
    let close = move || store.close_modal();
    modal_shell!(
        z = "1000",
        box_class = "modal-box max-w-sm",
        close = close,
        {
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
        }
    );
}

#[component]
pub(super) fn AdminConfirmModal(action: AdminAction, user: AdminUser) -> impl IntoView {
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
    modal_shell!(
        no_close;
        z = "1020",
        box_class = "modal-box max-w-sm",
        close = close,
        {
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
        }
    );
}

#[component]
pub(super) fn AdminPopModal() -> impl IntoView {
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
    modal_shell!(
        z = "1000",
        box_class = "modal-box max-w-xs",
        close = close,
        {
            <h3 class="font-bold text-lg mb-2 text-center">"Admin Info"</h3>
            <div class="text-center mb-4">
                <div class="text-sm opacity-70">"Session time left"</div>
                <div class="text-error font-bold text-lg">{remaining}</div>
            </div>
            <div class="flex justify-center">
                <button class="btn btn-sm" on:click=move |_| store.admin_end_session()>"End Admin Session"</button>
            </div>
        }
    );
}

#[component]
pub(super) fn UserMenuModal() -> impl IntoView {
    let store = expect_context::<Store>();
    let close = move || store.close_modal();
    let admin = move || store.data.with(|data| data.state.user.admin);
    let valid = move || {
        store
            .data
            .with(|data| data.session_status == SessionStatus::Valid)
    };
    modal_shell!(
        z = "1000",
        box_class = "modal-box max-w-xs",
        close = close,
        {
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
        }
    );
}

#[component]
fn EmailActionModal(
    title: &'static str,
    description: &'static str,
    submit_label: &'static str,
    on_submit: Callback<String>,
) -> impl IntoView {
    let store = expect_context::<Store>();
    let email = RwSignal::new(String::new());
    let close = move || store.close_modal();
    modal_shell!(
        z = "1000",
        box_class = "modal-box",
        close = close,
        {
            <h3 class="font-bold text-lg mb-4">{title}</h3>
            <div class="py-2">
                <span>{description}</span>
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
                    on_submit.run(email);
                }>{submit_label}</button>
            </div>
        }
    );
}

#[component]
pub(super) fn ForgotPasswordModal() -> impl IntoView {
    let store = expect_context::<Store>();
    let on_submit = Callback::new(move |email: String| store.forgot_password(email));
    view! {
        <EmailActionModal
            title="Reset Password"
            description="Enter your email address to reset your password."
            submit_label="Reset"
            on_submit=on_submit
        />
    }
}

#[component]
pub(super) fn ResendActivationModal() -> impl IntoView {
    let store = expect_context::<Store>();
    let on_submit = Callback::new(move |email: String| store.resend_activation(email));
    view! {
        <EmailActionModal
            title="Resend Activation"
            description="Enter your email address to send a new activation code."
            submit_label="Send"
            on_submit=on_submit
        />
    }
}
