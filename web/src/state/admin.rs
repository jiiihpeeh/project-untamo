use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use untamo_core::models::*;

use crate::api::WebClient;

use super::runtime::{session_generation, session_is_current};
use super::types::{Route, Store, ToastKind};

impl Store {
    pub fn admin_end_session(&self) {
        self.data.update(|data| {
            data.admin_token.clear();
            data.admin_expire = 0;
            data.admin_users.clear();
            data.admin_quotas = QuotaSettings::default();
        });
        self.close_modal();
        if self.route.get_untracked() == Route::Admin {
            self.navigate(Route::Alarms);
        }
    }

    pub fn admin_login(&self, password: String) {
        let store = *self;
        let generation = session_generation();
        spawn_local(async move {
            match store.client().admin_login(&password).await {
                Ok(response) => {
                    if !session_is_current(generation) {
                        return;
                    }
                    let client = WebClient {
                        base: store.data.with_untracked(|data| data.state.address.clone()),
                        token: store.data.with_untracked(|data| data.state.token.clone()),
                        admin_token: response.admin_token.clone(),
                    };
                    store.data.update(|data| {
                        data.admin_token = response.admin_token.clone();
                        data.admin_expire = response.time;
                    });
                    match client.admin_users().await {
                        Ok(users) => {
                            if !session_is_current(generation) {
                                return;
                            }
                            store.data.update(|data| data.admin_users = users);
                            store.close_modal();
                            store.toast(ToastKind::Success, "Admin", "Admin rights granted");
                            store.navigate(Route::Admin);
                            store.admin_refresh_quotas();
                        }
                        Err(error) => {
                            if session_is_current(generation) {
                                store.toast(ToastKind::Error, "Admin", error.message);
                            }
                        }
                    }
                }
                Err(error) => {
                    if session_is_current(generation) {
                        store.toast(ToastKind::Error, "Admin", error.message);
                    }
                }
            }
        });
    }

    pub fn admin_refresh_users(&self) {
        let store = *self;
        let generation = session_generation();
        spawn_local(async move {
            match store.client().admin_users().await {
                Ok(users) if session_is_current(generation) => {
                    store.data.update(|data| data.admin_users = users);
                }
                Err(error) if session_is_current(generation) => {
                    store.toast(ToastKind::Error, "Admin", error.message);
                }
                _ => {}
            }
        });
    }

    pub fn admin_refresh_quotas(&self) {
        let store = *self;
        let generation = session_generation();
        spawn_local(async move {
            match store.client().admin_quotas().await {
                Ok(quotas) if session_is_current(generation) => {
                    store.data.update(|data| data.admin_quotas = quotas);
                }
                Err(error) if session_is_current(generation) => {
                    store.toast(ToastKind::Error, "Admin", error.message);
                }
                _ => {}
            }
        });
    }

    pub fn admin_save_quotas(&self, quotas: QuotaSettings) {
        let store = *self;
        let generation = session_generation();
        spawn_local(async move {
            match store.client().set_admin_quotas(&quotas).await {
                Ok(saved) => {
                    if !session_is_current(generation) {
                        return;
                    }
                    store.data.update(|data| data.admin_quotas = saved);
                    store.toast(ToastKind::Success, "Admin", "Quotas updated");
                }
                Err(error) => {
                    if session_is_current(generation) {
                        store.toast(ToastKind::Error, "Admin", error.message);
                    }
                }
            }
        });
    }

    pub fn admin_update_user(&self, id: String, active: bool, admin: bool) {
        let store = *self;
        let generation = session_generation();
        spawn_local(async move {
            match store.client().admin_update_user(&id, active, admin).await {
                Ok(users) => {
                    if !session_is_current(generation) {
                        return;
                    }
                    store.data.update(|data| data.admin_users = users);
                    store.close_modal();
                    store.toast(ToastKind::Success, "Admin", format!("Changed user: {id}"));
                }
                Err(error) => {
                    if session_is_current(generation) {
                        store.toast(ToastKind::Error, "Admin", error.message);
                    }
                }
            }
        });
    }

    pub fn admin_delete_user(&self, id: String) {
        let store = *self;
        let generation = session_generation();
        spawn_local(async move {
            match store.client().admin_delete_user(&id).await {
                Ok(users) => {
                    if !session_is_current(generation) {
                        return;
                    }
                    store.data.update(|data| data.admin_users = users);
                    store.close_modal();
                    store.toast(ToastKind::Success, "Admin", format!("Deleted user: {id}"));
                }
                Err(error) => {
                    if session_is_current(generation) {
                        store.toast(ToastKind::Error, "Admin", error.message);
                    }
                }
            }
        });
    }

    pub fn owner_refresh(&self) {
        let store = *self;
        let generation = session_generation();
        spawn_local(async move {
            match store.client().owner_settings().await {
                Ok(config) if session_is_current(generation) => {
                    store.data.update(|data| data.owner_config = Some(config));
                }
                Err(error) if session_is_current(generation) => {
                    store.toast(ToastKind::Error, "Owner", error.message);
                }
                _ => {}
            }
        });
    }

    pub fn owner_save(&self, mut config: OwnerConfig) {
        config.owner_id = config.owner_id.trim().to_owned();
        config.email = config.email.trim().to_owned();
        config.email_identity = config.email_identity.trim().to_owned();
        config.email_server = config.email_server.trim().to_owned();
        config.database_path = config.database_path.trim().to_owned();
        config.database_type = config.database_type.trim().to_owned();
        let store = *self;
        let generation = session_generation();
        spawn_local(async move {
            match store.client().set_owner_settings(&config).await {
                Ok(saved) => {
                    if !session_is_current(generation) {
                        return;
                    }
                    store.data.update(|data| data.owner_config = Some(saved));
                    store.toast(ToastKind::Success, "Owner", "Settings saved");
                }
                Err(error) => {
                    if session_is_current(generation) {
                        store.toast(ToastKind::Error, "Owner", error.message);
                    }
                }
            }
        });
    }
}
