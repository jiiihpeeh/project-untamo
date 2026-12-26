use std::future::Future;
use std::pin::Pin;

use leptos::prelude::*;
use leptos::tachys::reactive_graph::OwnedView;
use leptos::wasm_split::SplitLoaderError;

use crate::state::{Route, Store};

#[cfg(feature = "admin")]
mod admin;
mod alarms;
mod auth;
mod timers;

#[cfg(feature = "admin")]
pub use admin::LazyAdminArea;
pub use alarms::LazyAlarmsArea;
pub use auth::LazyAuthArea;
pub use timers::LazyTimersArea;

pub(super) type AreaLoader =
    fn() -> Pin<Box<dyn Future<Output = Result<AnyView, SplitLoaderError>> + Send>>;

#[component]
pub(super) fn LazyArea(loader: AreaLoader, loading: &'static str) -> impl IntoView {
    let attempt = RwSignal::new(0u32);
    let owner = Owner::current().expect("LazyArea requires a reactive owner");
    view! {
        <Suspense fallback=move || view! {
            <div class="p-8 text-center" role="status">{loading}</div>
        }>
            {move || {
                let _ = attempt.get();
                let owner = owner.clone();
                Suspend::new(async move {
                    match loader().await {
                        Ok(view) => OwnedView::new_with_owner(view, owner).into_any(),
                        Err(error) => {
                            web_sys::console::error_1(
                                &format!("failed to load page: {error}").into(),
                            );
                            OwnedView::new_with_owner(
                                view! {
                                    <div class="p-8 text-center" role="alert">
                                        <h1 class="text-xl font-bold mb-4">"Page failed to load"</h1>
                                        <button class="btn btn-primary" on:click=move |_| {
                                            attempt.update(|attempt| {
                                                *attempt = attempt.wrapping_add(1);
                                            });
                                        }>"Retry"</button>
                                    </div>
                                }
                                .into_any(),
                                owner,
                            )
                            .into_any()
                        }
                    }
                })
            }}
        </Suspense>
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
