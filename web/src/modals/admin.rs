use leptos::prelude::*;
use untamo_core::models::*;

use crate::icons::{Icon, LucideIcon};
use crate::state::{AdminAction, Store, format_countdown};
use crate::ui::input_value;

#[component]
pub(crate) fn AdminLoginModal() -> impl IntoView {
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
    )
}

#[component]
pub(crate) fn AdminConfirmModal(action: AdminAction, user: AdminUser) -> impl IntoView {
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
    )
}

#[component]
pub(crate) fn AdminPopModal() -> impl IntoView {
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
    )
}
