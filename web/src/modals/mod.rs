use leptos::prelude::*;

use crate::state::{Modal, Store};

macro_rules! modal_shell {
    (z = $z:literal, close = $close:ident, { $($body:tt)* }) => {
        modal_shell!(@view $z, "modal-box", [], [], close = $close, close, { $($body)* })
    };
    (z = $z:literal, box_class = $box:literal, close = $close:ident, { $($body:tt)* }) => {
        modal_shell!(@view $z, $box, [], [], close = $close, close, { $($body)* })
    };
    (z = $z:literal, box_class = $box:literal, box_style = $style:literal, close = $close:ident, { $($body:tt)* }) => {
        modal_shell!(@view $z, $box, [style=$style], [], close = $close, close, { $($body)* })
    };
    (no_close; z = $z:literal, box_class = $box:literal, close = $close:ident, { $($body:tt)* }) => {
        modal_shell!(@view $z, $box, [], [], no_close, close = $close, { $($body)* })
    };
    (id = $id:expr, no_close; z = $z:literal, box_class = $box:literal, close = $close:ident, { $($body:tt)* }) => {
        modal_shell!(@view $z, $box, [], [id=$id], no_close, close = $close, { $($body)* })
    };
    (no_close, static_backdrop; z = $z:literal, box_class = $box:literal, { $($body:tt)* }) => {
        modal_shell!(@view $z, $box, [], [], no_close, static, { $($body)* })
    };
    (@view $z:literal, $box:literal, [$($box_extra:tt)*], [$($outer_extra:tt)*], close = $close:ident, close, { $($body:tt)* }) => {
        view! {
            <div class="modal modal-open" role="dialog" aria-modal="true" style=concat!("z-index: ", $z, ";") $($outer_extra)*>
                <div class=$box $($box_extra)*>
                    <button class="btn btn-sm btn-circle btn-ghost absolute right-2 top-2" aria-label="Close" title="Close" on:click=move |_| $close()>
                        <LucideIcon icon=Icon::Close size=16 />
                    </button>
                    $($body)*
                </div>
                <div class="modal-backdrop" on:click=move |_| $close()></div>
            </div>
        }
    };
    (@view $z:literal, $box:literal, [$($box_extra:tt)*], [$($outer_extra:tt)*], no_close, close = $close:ident, { $($body:tt)* }) => {
        view! {
            <div class="modal modal-open" role="dialog" aria-modal="true" style=concat!("z-index: ", $z, ";") $($outer_extra)*>
                <div class=$box $($box_extra)*>
                    $($body)*
                </div>
                <div class="modal-backdrop" on:click=move |_| $close()></div>
            </div>
        }
    };
    (@view $z:literal, $box:literal, [$($box_extra:tt)*], [$($outer_extra:tt)*], no_close, static, { $($body:tt)* }) => {
        view! {
            <div class="modal modal-open" role="dialog" aria-modal="true" style=concat!("z-index: ", $z, ";") $($outer_extra)*>
                <div class=$box $($box_extra)*>
                    $($body)*
                </div>
                <div class="modal-backdrop"></div>
            </div>
        }
    };
}
mod alarms;
mod colors;
mod common;
mod devices;
mod qr;
mod settings;
mod time;

use alarms::{AlarmModal, DeleteAlarmModal, TaskModal};
use colors::{AlarmColorsModal, ChangeAlarmColorsModal, SaveColorSchemeModal};
use devices::{AddDeviceModal, DeleteDeviceModal, DeviceMenuModal, EditDeviceModal};
use qr::{QrLoginModal, QrPairingModal};
use settings::{
    AboutModal, AdminConfirmModal, AdminLoginModal, AdminPopModal, ClearSettingsModal,
    ForgotPasswordModal, ProfileModal, ResendActivationModal, ServerLocationModal, SettingsModal,
    UserMenuModal,
};
pub use time::TimerPickerModal;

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
