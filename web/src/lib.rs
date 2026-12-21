mod api;
mod emoji;
mod icons;
mod modals;
mod pages;
mod state;
mod ui;

use leptos::prelude::*;

use crate::modals::ModalHost;
use crate::pages::{
    ActivatePage, AdminPage, AlarmsPage, CluelessPage, LoginPage, OwnerPage, PlayAlarmPage,
    RegisterPage, ResetPasswordPage, WelcomePage,
};
use gloo_timers::callback::Timeout;

use crate::icons::{Icon, LucideIcon};
use crate::state::{Modal, Route, Store, ToastKind, format_countdown, init_browser_navigation};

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
                data.state.mt + data.state.mb + data.state.height
            )
        })
    };
    view! {
        <div class="App">
            <NavBar />
            <main id="App-Container" style=main_style>
                {move || match store.route.get() {
                    Route::Login => view! { <LoginPage /> }.into_any(),
                    Route::Register => view! { <RegisterPage /> }.into_any(),
                    Route::Activate => view! { <ActivatePage /> }.into_any(),
                    Route::ResetPassword => view! { <ResetPasswordPage /> }.into_any(),
                    Route::Welcome => view! { <WelcomePage /> }.into_any(),
                    Route::Alarms => view! { <AlarmsPage /> }.into_any(),
                    Route::Admin => view! { <AdminPage /> }.into_any(),
                    Route::Owner => view! { <OwnerPage /> }.into_any(),
                    Route::PlayAlarm => view! { <PlayAlarmPage /> }.into_any(),
                    Route::Clueless => view! { <CluelessPage /> }.into_any(),
                }}
            </main>
            <ModalHost />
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
    let admin_active = move || {
        store
            .data
            .with(|data| !data.admin_token.is_empty() && data.admin_expire > data.now)
    };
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
    let stop_logo_animation = move || {
        Timeout::new(2000, move || logo_animate.set(false)).forget();
    };

    view! {
        <header id="NavBar" class="navbar px-2" style=header_style on:mousedown=move |ev| ev.prevent_default()>
            <div class="navbar-start">
                <button class="btn btn-ghost gap-2 px-2"
                    style=move || format!("height: {}px; min-height: {}px;", nav_height(), nav_height())
                    on:click=move |_| {
                        logo_animate.set(true);
                        store.open_modal(Modal::Settings);
                    }
                    on:mouseover=move |_| logo_animate.set(true)
                    on:mouseleave=move |_| stop_logo_animation()
                    on:touchstart=move |_| {
                        logo_animate.set(true);
                        stop_logo_animation();
                    }>
                    <img src="/logo.svg" alt="Untamo"
                        class=move || if logo_animate.get() { "LogoClock" } else { "" }
                        style=move || format!("height: {}px; pointer-events: none; display: block;", nav_height() as f64 * 0.9) />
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
                                    let has_current = store
                                        .data
                                        .with_untracked(|data| data.state.current_device.is_some());
                                    store.navigate(if has_current { Route::Alarms } else { Route::Welcome });
                                }>
                                "Alarms"
                                {move || if nav_top() {
                                    view! { <LucideIcon icon=Icon::ChevronDown size=13 /> }.into_any()
                                } else {
                                    view! { <LucideIcon icon=Icon::ChevronUp size=13 /> }.into_any()
                                }}
                            </a>
                            <a href="#" class="btn btn-ghost btn-sm font-bold"
                                on:click=move |ev| { ev.prevent_default(); store.open_modal(Modal::DeviceMenu); }>
                                "Devices"
                            </a>
                            {move || if admin_active() {
                                Some(view! {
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
                                })
                            } else { None }}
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

#[component]
fn ToastHost() -> impl IntoView {
    let store = expect_context::<Store>();
    view! {
        <div class="toast toast-top toast-end z-[9999]">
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
