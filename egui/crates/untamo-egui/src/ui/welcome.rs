use eframe::egui::{self, Layout, RichText, Ui};
use untamo_core::models::{Device, DeviceType};

use crate::app::{AppEvent, UntamoApp};
use crate::ui::icons::{self, Icon};
use crate::ui::state::{DeviceEditorUi, EmojiTarget, Route, ToastKind};
use crate::ui::theme::{self, Palette};
use crate::ui::widgets::{self, ButtonSize, ButtonVariant};

impl UntamoApp {
    pub(crate) fn page_welcome(&mut self, ui: &mut Ui, p: &Palette) {
        if self.session != untamo_core::models::SessionStatus::Valid {
            return;
        }
        let content_width = ui.available_width();
        ui.allocate_ui_with_layout(
            egui::vec2(content_width, 0.0),
            Layout::top_down(egui::Align::Center),
            |ui| {
                ui.set_width(content_width);
                ui.add_space(8.0);
                if !self.state.user.screen_name.is_empty() {
                    ui.label(
                        RichText::new(format!("Welcome, {}!", self.state.user.screen_name))
                            .font(theme::bold_font(20.0))
                            .color(p.base_content),
                    );
                }
                widgets::divider(ui, p);

                let mut clock24 = self.state.clock24;
                ui.label(
                    RichText::new("Time Format")
                        .font(theme::bold_font(16.0))
                        .color(p.base_content),
                );
                ui.allocate_ui_with_layout(
                    egui::vec2(140.0, 28.0),
                    Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        if widgets::radio_option(ui, p, "24 h", clock24, true) {
                            clock24 = true;
                        }
                        if widgets::radio_option(ui, p, "12 h", !clock24, true) {
                            clock24 = false;
                        }
                    },
                );
                if clock24 != self.state.clock24 {
                    self.state.clock24 = clock24;
                    self.save();
                }
                widgets::divider(ui, p);

                if self.state.devices.is_empty() {
                    ui.add_space(10.0);
                    let resp = ui.add_enabled_ui(true, |ui| {
                        ui.allocate_ui_with_layout(
                            egui::vec2(260.0, 0.0),
                            Layout::top_down(egui::Align::Center),
                            |ui| {
                                widgets::button_full(
                                    ui,
                                    p,
                                    "Add a device",
                                    ButtonVariant::Success,
                                    ButtonSize::Md,
                                    260.0,
                                )
                            },
                        )
                        .inner
                    });
                    if resp.inner.clicked() {
                        self.add_device = DeviceEditorUi {
                            open: true,
                            editing_id: None,
                            name: String::new(),
                            device_type: DeviceType::Browser,
                        };
                    }
                } else {
                    ui.add_space(16.0);
                    ui.label(
                        RichText::new("Select a Device")
                            .font(theme::regular_font(14.0))
                            .color(p.muted_text()),
                    );
                    let selected_id = self.state.current_device.clone().unwrap_or_default();
                    let selected_name = self
                        .state
                        .devices
                        .iter()
                        .find(|d| d.id == selected_id)
                        .map(|d| d.device_name.clone())
                        .unwrap_or_else(|| "Select a Device".to_owned());
                    let mut changed_to: Option<String> = None;
                    egui::ComboBox::from_id_salt("welcome_device_picker")
                        .selected_text(
                            RichText::new(selected_name)
                                .font(theme::regular_font(16.0))
                                .color(p.base_content),
                        )
                        .width(320.0)
                        .show_ui(ui, |ui| {
                            for device in &self.state.devices {
                                let selected = self.state.current_device.as_deref()
                                    == Some(device.id.as_str());
                                let clicked = ui
                                    .horizontal(|ui| {
                                        icons::icon(
                                            ui,
                                            Icon::for_device(device.device_type),
                                            p.base_content,
                                            16.0,
                                        );
                                        ui.selectable_label(selected, &device.device_name).clicked()
                                    })
                                    .inner;
                                if clicked {
                                    changed_to = Some(device.id.clone());
                                }
                            }
                        });
                    if let Some(id) = changed_to {
                        self.state.current_device = Some(id);
                        self.save();
                        self.redirect(Route::Alarms);
                    }
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("or")
                            .font(theme::regular_font(14.0))
                            .color(p.muted_text()),
                    );
                    ui.add_space(8.0);
                    let resp = ui.add_enabled_ui(true, |ui| {
                        ui.allocate_ui_with_layout(
                            egui::vec2(260.0, 0.0),
                            Layout::top_down(egui::Align::Center),
                            |ui| {
                                widgets::button_full(
                                    ui,
                                    p,
                                    "Add a device",
                                    ButtonVariant::Success,
                                    ButtonSize::Md,
                                    260.0,
                                )
                            },
                        )
                        .inner
                    });
                    if resp.inner.clicked() {
                        self.add_device = DeviceEditorUi {
                            open: true,
                            editing_id: None,
                            name: String::new(),
                            device_type: DeviceType::Browser,
                        };
                    }
                }
            },
        );
    }

    pub(crate) fn show_device_menu_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.show_device_menu {
            return;
        }
        let outcome = widgets::modal(ctx, p, "device-menu", 512.0, 560.0, |ui| {
            let mut close = widgets::modal_header(ui, p, "Device Options", 18.0);
            ui.add_space(6.0);
            let col_w = [190.0, 55.0, 45.0, 55.0, 65.0];
            ui.horizontal(|ui| {
                for (title, width) in [
                    ("Device", col_w[0]),
                    ("Show", col_w[1]),
                    ("Opt", col_w[2]),
                    ("Edit", col_w[3]),
                    ("Delete", col_w[4]),
                ] {
                    ui.allocate_ui_with_layout(
                        egui::vec2(width, 22.0),
                        Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.label(
                                RichText::new(title)
                                    .font(theme::semibold_font(13.0))
                                    .color(p.muted_text()),
                            );
                        },
                    );
                }
            });
            widgets::divider(ui, p);

            let mut action: Option<DeviceMenuAction> = None;
            for device in self.state.devices.clone() {
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(col_w[0], 30.0),
                        Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            icons::icon(
                                ui,
                                Icon::for_device(device.device_type),
                                p.base_content,
                                16.0,
                            );
                            ui.label(
                                RichText::new(&device.device_name)
                                    .font(theme::regular_font(14.0))
                                    .color(p.base_content),
                            );
                        },
                    );
                    ui.allocate_ui_with_layout(
                        egui::vec2(col_w[1], 30.0),
                        Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            let mut viewable = self.state.viewable_devices.contains(&device.id);
                            if widgets::checkbox(ui, p, &mut viewable, true).changed() {
                                action = Some(DeviceMenuAction::ToggleViewable(
                                    device.id.clone(),
                                    viewable,
                                ));
                            }
                        },
                    );
                    ui.allocate_ui_with_layout(
                        egui::vec2(col_w[2], 30.0),
                        Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            let selected =
                                self.state.current_device.as_deref() == Some(device.id.as_str());
                            if widgets::radio(ui, p, selected, true).clicked() && !selected {
                                action = Some(DeviceMenuAction::Select(device.id.clone()));
                            }
                        },
                    );
                    ui.allocate_ui_with_layout(
                        egui::vec2(col_w[3], 30.0),
                        Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            if widgets::icon_button(
                                ui,
                                p,
                                Icon::Pencil,
                                ButtonVariant::Ghost,
                                ButtonSize::Xs,
                            )
                            .clicked()
                            {
                                action = Some(DeviceMenuAction::Edit(device.clone()));
                            }
                        },
                    );
                    ui.allocate_ui_with_layout(
                        egui::vec2(col_w[4], 30.0),
                        Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            if widgets::icon_button(
                                ui,
                                p,
                                Icon::Trash2,
                                ButtonVariant::Error,
                                ButtonSize::Xs,
                            )
                            .clicked()
                            {
                                action = Some(DeviceMenuAction::Delete(device.clone()));
                            }
                        },
                    );
                });
            }
            if let Some(action) = action {
                match action {
                    DeviceMenuAction::ToggleViewable(id, viewable) => {
                        if viewable {
                            if !self.state.viewable_devices.contains(&id) {
                                self.state.viewable_devices.push(id);
                            }
                        } else {
                            self.state.viewable_devices.retain(|v| v != &id);
                        }
                        self.save();
                    }
                    DeviceMenuAction::Select(id) => {
                        self.state.current_device = Some(id);
                        self.save();
                    }
                    DeviceMenuAction::Edit(device) => {
                        self.edit_device = DeviceEditorUi {
                            open: true,
                            editing_id: Some(device.id.clone()),
                            name: device.device_name.clone(),
                            device_type: device.device_type,
                        };
                        self.show_device_menu = false;
                    }
                    DeviceMenuAction::Delete(device) => {
                        self.delete_device.open = true;
                        self.delete_device.id = Some(device.id);
                        self.show_device_menu = false;
                    }
                }
            }

            ui.add_space(12.0);
            if widgets::button_full(
                ui,
                p,
                "Pair a device (QR code)",
                ButtonVariant::Default,
                ButtonSize::Md,
                512.0,
            )
            .clicked()
            {
                self.open_qr_pairing();
                close = true;
            }
            if widgets::button_full(
                ui,
                p,
                "Add a device",
                ButtonVariant::Default,
                ButtonSize::Md,
                512.0,
            )
            .clicked()
            {
                self.add_device = DeviceEditorUi {
                    open: true,
                    editing_id: None,
                    name: String::new(),
                    device_type: DeviceType::Browser,
                };
                close = true;
            }
            close
        });
        if outcome.close || outcome.inner {
            self.show_device_menu = false;
        }
    }

    pub(crate) fn show_add_device_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.add_device.open {
            return;
        }
        let outcome = widgets::modal(ctx, p, "add-device", 384.0, 300.0, |ui| {
            let mut close = widgets::modal_header(ui, p, "Insert Device Name", 18.0);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                widgets::text_input(
                    ui,
                    p,
                    &mut self.add_device.name,
                    "Device name",
                    false,
                    310.0,
                );
                if widgets::icon_button(ui, p, Icon::Smile, ButtonVariant::Default, ButtonSize::Md)
                    .clicked()
                {
                    let target = if self.add_device.open {
                        EmojiTarget::DeviceAddName
                    } else {
                        EmojiTarget::DeviceEditName
                    };
                    self.open_emoji_picker(target);
                }
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                widgets::label(ui, p, "Device type:");
                let current = self.add_device.device_type;
                let options = DeviceType::ALL;
                widgets::dropdown(
                    ui,
                    p,
                    "add_device_type",
                    &mut self.add_device.device_type,
                    &options,
                    |t| t.to_string(),
                    160.0,
                );
                if self.add_device.device_type != current {
                    // dropdown already mutated
                }
            });
            ui.add_space(24.0);
            widgets::modal_actions(ui, |ui| {
                if widgets::button(ui, p, "Add", ButtonVariant::Primary, ButtonSize::Md).clicked() {
                    let name = self.add_device.name.trim().to_owned();
                    let taken = self.state.devices.iter().any(|d| d.device_name == name);
                    if name.is_empty() || taken {
                        self.notify(ToastKind::Error, "Device", "Name taken or too short");
                    } else {
                        let device_type = self.add_device.device_type;
                        let api = self.api.clone();
                        let events = self.events.clone();
                        self.runtime.spawn(async move {
                            let result = api.create_device(&name, device_type).await;
                            events.send(AppEvent::DeviceCreated(result));
                        });
                    }
                }
                if widgets::button(ui, p, "Cancel", ButtonVariant::Outline, ButtonSize::Md)
                    .clicked()
                {
                    close = true;
                }
            });
            close
        });
        if outcome.close || outcome.inner {
            self.add_device = DeviceEditorUi::default();
        }
    }

    pub(crate) fn show_edit_device_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.edit_device.open {
            return;
        }
        let original = self
            .edit_device
            .editing_id
            .as_ref()
            .and_then(|id| self.state.devices.iter().find(|d| &d.id == id).cloned());
        let outcome = widgets::modal(ctx, p, "edit-device", 384.0, 300.0, |ui| {
            let mut close = widgets::modal_header(ui, p, "Edit Device", 18.0);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                widgets::text_input(
                    ui,
                    p,
                    &mut self.edit_device.name,
                    "Device name",
                    false,
                    310.0,
                );
                if widgets::icon_button(ui, p, Icon::Smile, ButtonVariant::Default, ButtonSize::Md)
                    .clicked()
                {
                    let target = if self.add_device.open {
                        EmojiTarget::DeviceAddName
                    } else {
                        EmojiTarget::DeviceEditName
                    };
                    self.open_emoji_picker(target);
                }
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                widgets::label(ui, p, "Device type:");
                let options = DeviceType::ALL;
                widgets::dropdown(
                    ui,
                    p,
                    "edit_device_type",
                    &mut self.edit_device.device_type,
                    &options,
                    |t| t.to_string(),
                    160.0,
                );
            });
            ui.add_space(24.0);
            let changed = original.as_ref().is_some_and(|device| {
                device.device_name != self.edit_device.name
                    || device.device_type != self.edit_device.device_type
            });
            widgets::modal_actions(ui, |ui| {
                let edit = ui.add_enabled_ui(changed, |ui| {
                    widgets::button(ui, p, "Edit", ButtonVariant::Primary, ButtonSize::Md)
                });
                if edit.inner.clicked() {
                    let name = self.edit_device.name.trim().to_owned();
                    let device_type = self.edit_device.device_type;
                    let id = self.edit_device.editing_id.clone().unwrap_or_default();
                    if name.is_empty() {
                        self.notify(ToastKind::Error, "Device", "Name too short");
                    } else if self
                        .state
                        .devices
                        .iter()
                        .any(|d| d.id != id && d.device_name == name)
                    {
                        self.notify(ToastKind::Error, "Device", "Name taken");
                    } else {
                        let api = self.api.clone();
                        let events = self.events.clone();
                        let device = Device {
                            id,
                            device_name: name,
                            device_type,
                        };
                        self.runtime.spawn(async move {
                            let result = api.update_device(&device).await;
                            events.send(AppEvent::DeviceUpdated(result));
                        });
                    }
                }
                if widgets::button(ui, p, "Cancel", ButtonVariant::Outline, ButtonSize::Md)
                    .clicked()
                {
                    close = true;
                }
            });
            close
        });
        if outcome.close || outcome.inner {
            self.edit_device = DeviceEditorUi::default();
        }
    }

    pub(crate) fn show_delete_device_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.delete_device.open {
            return;
        }
        let target = self
            .delete_device
            .id
            .as_ref()
            .and_then(|id| self.state.devices.iter().find(|d| &d.id == id).cloned());
        let name = target
            .as_ref()
            .map(|d| d.device_name.as_str())
            .unwrap_or("");
        let outcome = widgets::modal(ctx, p, "delete-device", 384.0, 220.0, |ui| {
            let mut close = false;
            widgets::heading(ui, p, format!("Delete device {name}?"), 18.0);
            ui.label(
                RichText::new("Are you sure?")
                    .font(theme::regular_font(15.0))
                    .color(p.base_content),
            );
            ui.add_space(24.0);
            widgets::modal_actions(ui, |ui| {
                if widgets::button(ui, p, "Delete", ButtonVariant::Error, ButtonSize::Md).clicked()
                {
                    if let Some(id) = self.delete_device.id.clone() {
                        let api = self.api.clone();
                        let events = self.events.clone();
                        self.delete_device.open = false;
                        self.runtime.spawn(async move {
                            let result = api.delete_device(&id).await;
                            events.send(AppEvent::DeviceDeleted { id, result });
                        });
                    }
                    close = true;
                }
                if widgets::button(ui, p, "Cancel", ButtonVariant::Default, ButtonSize::Md)
                    .clicked()
                {
                    close = true;
                }
            });
            close
        });
        if outcome.close || outcome.inner {
            self.delete_device.open = false;
        }
    }
}

enum DeviceMenuAction {
    ToggleViewable(String, bool),
    Select(String),
    Edit(Device),
    Delete(Device),
}
