use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;

use base64::Engine as _;
use gloo_timers::callback::Timeout;
use leptos::prelude::*;
use leptos::wasm_split::SplitLoaderError;
use untamo_core::models::*;
use wasm_bindgen_futures::spawn_local;

use crate::icons::{Icon, LucideIcon};
use crate::state::{Modal, Route, Store, ToastKind};
use crate::ui::input_value;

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
fn AuthRouteArea() -> impl IntoView {
    let store = expect_context::<Store>();
    move || match store.route.get() {
        Route::Register => view! { <RegisterPage /> }.into_any(),
        Route::Activate => view! { <ActivatePage /> }.into_any(),
        Route::ResetPassword => view! { <ResetPasswordPage /> }.into_any(),
        _ => view! { <LoginPage /> }.into_any(),
    }
}

#[cfg_attr(not(test), leptos::wasm_split::wasm_split(auth_area, wasm_split_path = ::leptos::wasm_split, fallible))]
fn load_auth_area() -> Result<AnyView, SplitLoaderError> {
    Ok(view! { <AuthRouteArea /> }.into_any())
}

fn boxed_load_auth_area() -> Pin<Box<dyn Future<Output = Result<AnyView, SplitLoaderError>> + Send>>
{
    #[cfg(not(test))]
    {
        Box::pin(load_auth_area())
    }
    #[cfg(test)]
    {
        Box::pin(async { load_auth_area() })
    }
}

#[component]
pub fn LazyAuthArea() -> impl IntoView {
    view! { <super::LazyArea loader=boxed_load_auth_area loading="Loading…" /> }
}
