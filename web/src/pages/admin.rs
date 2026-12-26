use std::future::Future;
use std::pin::Pin;

use leptos::prelude::*;
use leptos::wasm_split::SplitLoaderError;
use untamo_core::models::*;

use crate::icons::{Icon, LucideIcon};
use crate::modals::{AdminConfirmModal, AdminLoginModal, AdminPopModal};
use crate::state::{Modal, Route, Store};
use crate::ui::{input_checked, input_value};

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
fn AdminRouteArea() -> impl IntoView {
    let store = expect_context::<Store>();
    view! {
        {move || match store.modal.get() {
            Some(Modal::AdminLogin) => Some(view! { <AdminLoginModal /> }.into_any()),
            Some(Modal::AdminConfirm(action, user)) => Some(
                view! { <AdminConfirmModal action=action user=user /> }.into_any(),
            ),
            Some(Modal::AdminPop) => Some(view! { <AdminPopModal /> }.into_any()),
            _ => None,
        }}
        {move || match store.route.get() {
            Route::Owner => view! { <OwnerPage /> }.into_any(),
            _ => view! { <AdminPage /> }.into_any(),
        }}
    }
}

#[cfg_attr(not(test), leptos::wasm_split::wasm_split(admin_area, wasm_split_path = ::leptos::wasm_split, fallible))]
fn load_admin_area() -> Result<AnyView, SplitLoaderError> {
    Ok(view! { <AdminRouteArea /> }.into_any())
}

fn boxed_load_admin_area() -> Pin<Box<dyn Future<Output = Result<AnyView, SplitLoaderError>> + Send>>
{
    #[cfg(not(test))]
    {
        Box::pin(load_admin_area())
    }
    #[cfg(test)]
    {
        Box::pin(async { load_admin_area() })
    }
}

#[component]
pub fn LazyAdminArea() -> impl IntoView {
    view! { <super::LazyArea loader=boxed_load_admin_area loading="Loading admin…" /> }
}

#[component]
pub fn AdminPage() -> impl IntoView {
    let store = expect_context::<Store>();
    Effect::new(move |_| {
        let active = store.data.with_untracked(|data| {
            !data.admin_token.is_empty() && data.admin_expire > js_sys::Date::now() as i64
        });
        if !active {
            let login_open = store
                .modal
                .with_untracked(|modal| matches!(modal, Some(Modal::AdminLogin)));
            if !login_open {
                store.open_modal(Modal::AdminLogin);
            }
        } else {
            store.admin_refresh_users();
            store.admin_refresh_quotas();
        }
    });
    let is_owner = move || store.data.with(|data| data.state.user.owner);
    let max_alarms = RwSignal::new(
        store
            .data
            .with_untracked(|data| data.admin_quotas.max_alarms_per_user.to_string()),
    );
    let max_devices = RwSignal::new(
        store
            .data
            .with_untracked(|data| data.admin_quotas.max_devices_per_user.to_string()),
    );
    let max_timers = RwSignal::new(
        store
            .data
            .with_untracked(|data| data.admin_quotas.max_timers_per_user.to_string()),
    );
    Effect::new(move |_| {
        let quotas = store.data.with(|data| data.admin_quotas.clone());
        max_alarms.set(quotas.max_alarms_per_user.to_string());
        max_devices.set(quotas.max_devices_per_user.to_string());
        max_timers.set(quotas.max_timers_per_user.to_string());
    });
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
                <section class="admin-users-panel" aria-label="Quotas">
                    <div class="admin-list-toolbar">
                        <div class="admin-list-heading">
                            <LucideIcon icon=Icon::Server size=16 />
                            <span>"Per-User Quotas"</span>
                        </div>
                    </div>
                    <div class="p-4 flex flex-wrap items-end gap-4">
                        <label class="form-control">
                            <span class="label-text text-sm">"Max alarms"</span>
                            <input class="input input-bordered input-sm w-32" type="number" min="1" max="1000000"
                                prop:value=move || max_alarms.get()
                                on:input=move |ev| max_alarms.set(input_value(&ev)) />
                        </label>
                        <label class="form-control">
                            <span class="label-text text-sm">"Max devices"</span>
                            <input class="input input-bordered input-sm w-32" type="number" min="1" max="1000000"
                                prop:value=move || max_devices.get()
                                on:input=move |ev| max_devices.set(input_value(&ev)) />
                        </label>
                        <label class="form-control">
                            <span class="label-text text-sm">"Max timers"</span>
                            <input class="input input-bordered input-sm w-32" type="number" min="1" max="1000000"
                                prop:value=move || max_timers.get()
                                on:input=move |ev| max_timers.set(input_value(&ev)) />
                        </label>
                        <button class="btn btn-primary btn-sm" on:click=move |_| {
                            let parse = |value: String| value.trim().parse::<u32>().unwrap_or(0);
                            store.admin_save_quotas(QuotaSettings {
                                max_alarms_per_user: parse(max_alarms.get()),
                                max_devices_per_user: parse(max_devices.get()),
                                max_timers_per_user: parse(max_timers.get()),
                            });
                        }>"Save Quotas"</button>
                    </div>
                </section>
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
