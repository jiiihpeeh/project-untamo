use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use untamo_core::models::*;

use super::runtime::{session_generation, session_is_current};
use super::storage::{persist, resolve_light};
use super::types::{Modal, Route, Store, ToastKind};

impl Store {
    pub fn set_clock24(&self, value: bool) {
        self.data.update(|data| data.state.clock24 = value);
        persist(*self);
    }

    pub fn set_color_mode(&self, mode: ColorMode) {
        let previous = self.data.with_untracked(|data| data.state.color_mode);
        self.data.update(|data| {
            data.state.color_mode = mode;
            data.state.is_light = resolve_light(&mode);
        });
        persist(*self);
        if previous != mode {
            self.open_modal(Modal::ChangeAlarmColors);
        }
    }

    pub fn set_nav_bar_top(&self, top: bool) {
        self.data.update(|data| {
            data.state.nav_bar_top = top;
            if top {
                data.state.mt = data.state.height;
                data.state.mb = 0;
            } else {
                data.state.mt = 0;
                data.state.mb = data.state.height;
            }
        });
        persist(*self);
    }

    pub fn set_panel_size(&self, size: i64) {
        let size = size.clamp(25, 80);
        self.data.update(|data| {
            data.state.height = size;
            if data.state.mt > 0 {
                data.state.mt = size;
            }
            if data.state.mb > 0 {
                data.state.mb = size;
            }
        });
        persist(*self);
    }

    pub fn set_card_colors(&self, colors: CardColors) {
        self.data.update(|data| data.state.card_colors = colors);
        persist(*self);
    }

    pub fn set_card_color_field(&self, field: &str, value: String) {
        self.data.update(|data| match field {
            "even" => data.state.card_colors.even = value,
            "odd" => data.state.card_colors.odd = value,
            "inactive" => data.state.card_colors.inactive = value,
            _ => data.state.card_colors.background = value,
        });
        persist(*self);
    }

    pub fn set_default_card_colors(&self) {
        let is_light = self.data.with_untracked(|data| data.state.is_light);
        let colors = if is_light {
            default_card_light()
        } else {
            default_card_dark()
        };
        self.set_card_colors(colors);
    }

    pub fn load_color_scheme(&self, name: &str) {
        let colors = self
            .data
            .with_untracked(|data| data.state.web_colors.get(name).cloned());
        if let Some(colors) = colors {
            self.set_card_colors(colors);
        }
    }

    pub fn delete_color_scheme(&self, name: String) {
        if name == "Light" || name == "Dark" {
            return;
        }
        self.data.update(|data| {
            data.state.web_colors.remove(&name);
        });
        persist(*self);
        let all = self
            .data
            .with_untracked(|data| data.state.web_colors.clone());
        let store = *self;
        let generation = session_generation();
        spawn_local(async move {
            match store.client().set_web_colors(&all).await {
                Ok(_) if session_is_current(generation) => {
                    store.toast(ToastKind::Success, "Web Colors", "Color scheme deleted")
                }
                Err(_) if session_is_current(generation) => {
                    store.toast(ToastKind::Error, "Web Colors", "Failed to save web colors")
                }
                _ => {}
            }
        });
    }

    pub fn save_color_scheme(&self, name: String) {
        let colors = self
            .data
            .with_untracked(|data| data.state.card_colors.clone());
        self.data.update(|data| {
            data.state.web_colors.insert(name, colors);
        });
        let all = self
            .data
            .with_untracked(|data| data.state.web_colors.clone());
        let store = *self;
        let generation = session_generation();
        spawn_local(async move {
            match store.client().set_web_colors(&all).await {
                Ok(_) if session_is_current(generation) => {
                    store.toast(ToastKind::Success, "Web Colors", "Web colors saved")
                }
                Err(_) if session_is_current(generation) => {
                    store.toast(ToastKind::Error, "Web Colors", "Failed to save web colors")
                }
                _ => {}
            }
        });
    }

    pub fn set_volume(&self, value: f64) {
        self.data.update(|data| data.state.volume = value);
        persist(*self);
    }

    pub fn set_snooze_press(&self, value: i64) {
        self.data.update(|data| data.state.snooze_press = value);
        persist(*self);
    }

    pub fn set_close_task(&self, value: CloseTask) {
        self.data.update(|data| data.state.close_task = value);
        persist(*self);
    }

    pub fn set_notification_type(&self, value: NotificationType) {
        self.data
            .update(|data| data.state.notification_type = value);
        persist(*self);
    }

    pub fn set_current_device(&self, id: String) {
        self.data.update(|data| {
            data.state.current_device = Some(id);
            let current = data.state.current_device.clone();
            data.timer_editor.init_devices(current.as_deref());
        });
        persist(*self);
        if self.route.get_untracked() != Route::Alarms {
            self.navigate(Route::Alarms);
        }
    }

    pub fn toggle_viewable_device(&self, id: &str) {
        self.data.update(|data| {
            if let Some(index) = data
                .state
                .viewable_devices
                .iter()
                .position(|item| item == id)
            {
                data.state.viewable_devices.remove(index);
            } else {
                data.state.viewable_devices.push(id.to_owned());
            }
        });
        persist(*self);
    }

    pub fn add_device(&self, name: String, device_type: DeviceType) {
        let name = name.trim().to_owned();
        let store = *self;
        let generation = session_generation();
        spawn_local(async move {
            if !session_is_current(generation) {
                return;
            }
            let duplicate = store.data.with_untracked(|data| {
                data.state
                    .devices
                    .iter()
                    .any(|device| device.device_name == name)
            });
            if name.is_empty() || duplicate {
                store.toast(ToastKind::Error, "Device", "Name taken or too short");
                return;
            }
            match store.client().create_device(&name, device_type).await {
                Ok(device) => {
                    if !session_is_current(generation) {
                        return;
                    }
                    store.data.update(|data| {
                        if data.state.devices.is_empty() {
                            data.state.current_device = Some(device.id.clone());
                        }
                        let current = data.state.current_device.clone();
                        data.timer_editor.init_devices(current.as_deref());
                        data.state.devices.push(device.clone());
                        if !data.state.viewable_devices.contains(&device.id) {
                            data.state.viewable_devices.push(device.id.clone());
                        }
                    });
                    persist(store);
                    store.toast(ToastKind::Success, "Device", "A new device was added");
                    store.close_modal();
                    let has_current = store
                        .data
                        .with_untracked(|data| data.state.current_device.is_some());
                    if has_current && store.route.get_untracked() != Route::Alarms {
                        store.navigate(Route::Alarms);
                    }
                }
                Err(_) => {
                    if session_is_current(generation) {
                        store.toast(ToastKind::Error, "Device", "Failed to add a device");
                    }
                }
            }
        });
    }

    pub fn edit_device(&self, mut device: Device) {
        device.device_name = device.device_name.trim().to_owned();
        let store = *self;
        let generation = session_generation();
        spawn_local(async move {
            if !session_is_current(generation) {
                return;
            }
            if device.device_name.is_empty() {
                store.toast(ToastKind::Error, "Device", "Name too short");
                return;
            }
            match store.client().update_device(&device).await {
                Ok(updated) => {
                    if !session_is_current(generation) {
                        return;
                    }
                    store.data.update(|data| {
                        if let Some(existing) = data
                            .state
                            .devices
                            .iter_mut()
                            .find(|item| item.id == updated.id)
                        {
                            *existing = updated.clone();
                        }
                    });
                    persist(store);
                    store.toast(ToastKind::Success, "Device", "A device was updated");
                    store.close_modal();
                }
                Err(_) => {
                    if session_is_current(generation) {
                        store.toast(ToastKind::Error, "Device", "Failed to update a device");
                    }
                }
            }
        });
    }

    pub fn delete_device(&self, id: String) {
        let store = *self;
        let generation = session_generation();
        spawn_local(async move {
            if !session_is_current(generation) {
                return;
            }
            match store.client().delete_device(&id).await {
                Ok(_) => {
                    if !session_is_current(generation) {
                        return;
                    }
                    store.data.update(|data| {
                        data.state.devices.retain(|device| device.id != id);
                        data.state.viewable_devices.retain(|item| item != &id);
                        if data.state.current_device.as_deref() == Some(id.as_str()) {
                            data.state.current_device = None;
                        }
                    });
                    persist(store);
                    store.close_modal();
                    if store
                        .data
                        .with_untracked(|data| data.state.current_device.is_none())
                    {
                        store.navigate(Route::Welcome);
                    }
                }
                Err(_) => {
                    if session_is_current(generation) {
                        store.toast(ToastKind::Error, "Device", "Can not delete device");
                    }
                }
            }
        });
    }
}
