use leptos::prelude::*;

use crate::state::{Route, Store};

mod admin;
mod alarms;
mod auth;
mod timers;

pub use admin::{AdminPage, OwnerPage};
pub use alarms::{AlarmsPage, PlayAlarmPage, WelcomePage};
pub use auth::{ActivatePage, LoginPage, RegisterPage, ResetPasswordPage};
pub use timers::{StopwatchPage, TimersPage};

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
