use super::UntamoApp;
use crate::app::AppEvent;
use crate::ui::state::*;
use untamo_core::PersistedState;

impl UntamoApp {
    pub(super) fn handle_devices_event(&mut self, event: AppEvent) {
        match event {
            AppEvent::DeviceCreated { result, .. } => match result {
                Ok(device) => {
                    let id = device.id.clone();
                    if self.state.devices.is_empty() && self.state.current_device.is_none() {
                        self.state.current_device = Some(id.clone());
                    }
                    self.state.devices = PersistedState::unique_devices(
                        self.state
                            .devices
                            .iter()
                            .cloned()
                            .chain(std::iter::once(device))
                            .collect(),
                    );
                    if !self.state.viewable_devices.contains(&id) {
                        self.state.viewable_devices.push(id);
                    }
                    self.add_device = DeviceEditorUi::default();
                    self.save();
                    self.notify(ToastKind::Success, "Device", "A new device was added");
                }
                Err(_) => self.notify(ToastKind::Error, "Device", "Failed to add a device"),
            },
            AppEvent::DeviceUpdated { result, .. } => match result {
                Ok(device) => {
                    self.state.devices = PersistedState::unique_devices(
                        self.state
                            .devices
                            .iter()
                            .cloned()
                            .chain(std::iter::once(device))
                            .collect(),
                    );
                    self.edit_device = DeviceEditorUi::default();
                    self.save();
                    self.notify(ToastKind::Success, "Device", "A device was updated");
                }
                Err(_) => self.notify(ToastKind::Error, "Device", "Failed to update a device"),
            },
            AppEvent::DeviceDeleted { id, result, .. } => match result {
                Ok(_) => {
                    self.state.devices.retain(|device| device.id != id);
                    self.state
                        .viewable_devices
                        .retain(|viewable| viewable != &id);
                    if self.state.current_device.as_deref() == Some(id.as_str()) {
                        self.state.current_device = None;
                        if self.route == Route::Alarms {
                            self.redirect(Route::Welcome);
                        }
                    }
                    self.delete_device = DeleteDeviceUi::default();
                    self.save();
                }
                Err(_) => self.notify(ToastKind::Error, "Device", "Can not delete device"),
            },
            _ => {}
        }
    }
}
