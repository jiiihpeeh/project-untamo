use eframe::egui::{self, Color32, Layout, RichText, Ui};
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
                let group_width = ui.available_width().min(320.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(group_width, 30.0),
                    Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_width(group_width);
                        if let Some(next) = widgets::radio_group(
                            ui,
                            p,
                            &[(true, "24 h"), (false, "12 h")],
                            clock24,
                            true,
                        ) {
                            clock24 = next;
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
                    let combo = egui::ComboBox::from_id_salt("welcome_device_picker")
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
                    combo.response.accessible_name("Select a Device");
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
        let outcome = widgets::modal(
            ctx,
            p,
            "device-menu",
            "Device Options",
            512.0,
            560.0,
            |ui| {
                let mut close = false;

                // Reference DaisyUI `table table-sm` inside `overflow-x-auto`:
                // 100% width, 8px vertical / 12px horizontal cell padding, header
                // at 14px semibold 60% text colour, body text-sm for the device
                // name, centered Show/Opt/Edit/Delete columns, and subtle 5%
                // base-content row separators.
                let table_width = ui.available_width();
                let compact = table_width < 340.0;
                let row_action_width = if compact {
                    44.0
                } else if table_width < 440.0 {
                    48.0
                } else {
                    64.0
                };
                let device_col_width = (table_width - row_action_width * 4.0).max(100.0);
                let columns = [
                    device_col_width,
                    row_action_width,
                    row_action_width,
                    row_action_width,
                    row_action_width,
                ];
                let separator = Color32::from_rgba_unmultiplied(
                    p.base_content.r(),
                    p.base_content.g(),
                    p.base_content.b(),
                    13,
                );
                let table_label_font = theme::semibold_font(if compact { 12.0 } else { 14.0 });
                let row_font = theme::regular_font(14.0);

                let header_height = 36.0;
                ui.allocate_ui_with_layout(
                    egui::vec2(table_width, header_height),
                    Layout::left_to_right(egui::Align::Min),
                    |ui| {
                        ui.set_width(table_width);
                        ui.set_height(header_height);
                        ui.spacing_mut().item_spacing.x = 0.0;
                        let headings = ["Device", "Show", "Opt", "Edit", "Delete"];
                        for (index, title) in headings.iter().enumerate() {
                            let width = columns[index];
                            ui.allocate_ui_with_layout(
                                egui::vec2(width, header_height),
                                Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.set_width(width);
                                    ui.set_height(header_height);
                                    if index == 0 {
                                        ui.add_space(12.0);
                                    } else {
                                        let text_width = ui
                                            .painter()
                                            .layout_no_wrap(
                                                (*title).to_owned(),
                                                table_label_font.clone(),
                                                p.base_content,
                                            )
                                            .size()
                                            .x;
                                        ui.add_space(((width - text_width) / 2.0).max(0.0));
                                    }
                                    ui.label(
                                        RichText::new(*title)
                                            .font(table_label_font.clone())
                                            .color(p.muted_text()),
                                    );
                                },
                            );
                        }
                    },
                );
                let (header_line, _) =
                    ui.allocate_exact_size(egui::vec2(table_width, 1.0), egui::Sense::hover());
                ui.painter().rect_filled(header_line, 0.0, separator);

                let mut action: Option<DeviceMenuAction> = None;
                let devices = self.state.devices.clone();
                let device_count = devices.len();
                let name_width = (columns[0] - 12.0 - 16.0 - 4.0 - 6.0).max(40.0);
                for (row_index, device) in devices.iter().enumerate() {
                    let text_height = ui
                        .painter()
                        .layout(
                            device.device_name.clone(),
                            row_font.clone(),
                            p.base_content,
                            name_width,
                        )
                        .size()
                        .y;
                    let row_height = (text_height + 22.0).max(40.0);
                    ui.allocate_ui_with_layout(
                        egui::vec2(table_width, row_height),
                        Layout::left_to_right(egui::Align::Min),
                        |ui| {
                            ui.set_width(table_width);
                            ui.set_height(row_height);
                            ui.spacing_mut().item_spacing.x = 0.0;
                            // Device name + type icon, wrapping within the column.
                            ui.allocate_ui_with_layout(
                                egui::vec2(columns[0], row_height),
                                Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.set_width(columns[0]);
                                    ui.set_height(row_height);
                                    ui.add_space(12.0);
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(name_width, row_height),
                                        Layout::left_to_right(egui::Align::Center),
                                        |ui| {
                                            ui.set_width(name_width);
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(&device.device_name)
                                                        .font(row_font.clone())
                                                        .color(p.base_content),
                                                )
                                                .wrap(),
                                            );
                                        },
                                    );
                                    ui.add_space(4.0);
                                    icons::icon(
                                        ui,
                                        Icon::for_device(device.device_type),
                                        p.base_content,
                                        16.0,
                                    );
                                },
                            );
                            // Show (viewable) checkbox.
                            ui.allocate_ui_with_layout(
                                egui::vec2(columns[1], row_height),
                                Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.set_width(columns[1]);
                                    ui.set_height(row_height);
                                    ui.add_space(((columns[1] - 20.0) / 2.0).max(0.0));
                                    let mut viewable =
                                        self.state.viewable_devices.contains(&device.id);
                                    if widgets::checkbox(
                                        ui,
                                        p,
                                        &mut viewable,
                                        true,
                                        &format!("Show {}", device.device_name),
                                    )
                                    .changed()
                                    {
                                        action = Some(DeviceMenuAction::ToggleViewable(
                                            device.id.clone(),
                                            viewable,
                                        ));
                                    }
                                },
                            );
                            // Opt (current device) radio.
                            ui.allocate_ui_with_layout(
                                egui::vec2(columns[2], row_height),
                                Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.set_width(columns[2]);
                                    ui.set_height(row_height);
                                    ui.add_space(((columns[2] - 20.0) / 2.0).max(0.0));
                                    let selected = self.state.current_device.as_deref()
                                        == Some(device.id.as_str());
                                    if widgets::radio(
                                        ui,
                                        p,
                                        selected,
                                        true,
                                        &format!("Use {}", device.device_name),
                                    )
                                    .clicked()
                                        && !selected
                                    {
                                        action = Some(DeviceMenuAction::Select(device.id.clone()));
                                    }
                                },
                            );
                            // Edit: btn btn-xs btn-ghost with 13px icon.
                            ui.allocate_ui_with_layout(
                                egui::vec2(columns[3], row_height),
                                Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.set_width(columns[3]);
                                    ui.set_height(row_height);
                                    let button_width = 13.0 + ButtonSize::Xs.pad_x() * 2.0 + 2.0;
                                    ui.add_space(((columns[3] - button_width) / 2.0).max(0.0));
                                    let response = widgets::icon_button_natural(
                                        ui,
                                        p,
                                        Icon::Pencil,
                                        ButtonVariant::Ghost,
                                        ButtonSize::Xs,
                                        13.0,
                                    );
                                    if response.clicked() {
                                        action = Some(DeviceMenuAction::Edit(device.clone()));
                                    }
                                    response.on_hover_text("Edit device");
                                },
                            );
                            // Delete: btn btn-xs btn-ghost text-error with 13px icon.
                            ui.allocate_ui_with_layout(
                                egui::vec2(columns[4], row_height),
                                Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.set_width(columns[4]);
                                    ui.set_height(row_height);
                                    let button_width = 13.0 + ButtonSize::Xs.pad_x() * 2.0 + 2.0;
                                    ui.add_space(((columns[4] - button_width) / 2.0).max(0.0));
                                    let response = widgets::icon_button_natural_with_color(
                                        ui,
                                        p,
                                        Icon::Trash2,
                                        ButtonVariant::Ghost,
                                        ButtonSize::Xs,
                                        13.0,
                                        p.error,
                                    );
                                    if response.clicked() {
                                        action = Some(DeviceMenuAction::Delete(device.clone()));
                                    }
                                    response.on_hover_text("Delete device");
                                },
                            );
                        },
                    );
                    if row_index + 1 < device_count {
                        let (line, _) = ui.allocate_exact_size(
                            egui::vec2(table_width, 1.0),
                            egui::Sense::hover(),
                        );
                        ui.painter().rect_filled(line, 0.0, separator);
                    }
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

                ui.add_space(16.0);
                let button_width = ui.available_width();
                if widgets::button_full(
                    ui,
                    p,
                    "Pair a device (QR code)",
                    ButtonVariant::Default,
                    ButtonSize::Md,
                    button_width,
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
                    button_width,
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
            },
        );
        if outcome.close || outcome.inner {
            self.show_device_menu = false;
        }
    }

    pub(crate) fn show_add_device_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.add_device.open {
            return;
        }
        let outcome = widgets::modal(
            ctx,
            p,
            "add-device",
            "Insert Device Name",
            384.0,
            300.0,
            |ui| {
                let mut close = false;
                ui.horizontal(|ui| {
                    let input_width = (ui.available_width() - 48.0).clamp(120.0, 310.0);
                    let (_, input_rect) = widgets::text_input_with_rect(
                        ui,
                        p,
                        &mut self.add_device.name,
                        "Device name",
                        false,
                        input_width,
                        "Device name",
                    );
                    if self.emoji.picker_open
                        && self.emoji.target == Some(EmojiTarget::DeviceAddName)
                    {
                        self.emoji.anchor = Some(input_rect);
                    }
                    if widgets::icon_button(
                        ui,
                        p,
                        Icon::Smile,
                        ButtonVariant::Default,
                        ButtonSize::Md,
                    )
                    .clicked()
                    {
                        let target = if self.add_device.open {
                            EmojiTarget::DeviceAddName
                        } else {
                            EmojiTarget::DeviceEditName
                        };
                        self.toggle_emoji_picker(target, input_rect);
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
                        "Device type",
                    );
                    if self.add_device.device_type != current {
                        // dropdown already mutated
                    }
                });
                ui.add_space(24.0);
                widgets::modal_actions(ui, |ui| {
                    if widgets::button(ui, p, "Add", ButtonVariant::Primary, ButtonSize::Md)
                        .clicked()
                    {
                        let name = self.add_device.name.trim().to_owned();
                        let taken = self.state.devices.iter().any(|d| d.device_name == name);
                        if name.is_empty() || taken {
                            self.notify(ToastKind::Error, "Device", "Name taken or too short");
                        } else {
                            let device_type = self.add_device.device_type;
                            let api = self.api.clone();
                            let events = self.events.clone();
                            let generation = self.auth_generation;
                            self.runtime.spawn(async move {
                                let result = api.create_device(&name, device_type).await;
                                events.send(AppEvent::DeviceCreated { generation, result });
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
            },
        );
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
        let outcome = widgets::modal(ctx, p, "edit-device", "Edit Device", 384.0, 300.0, |ui| {
            let mut close = false;
            ui.horizontal(|ui| {
                let input_width = (ui.available_width() - 48.0).clamp(120.0, 310.0);
                let (_, input_rect) = widgets::text_input_with_rect(
                    ui,
                    p,
                    &mut self.edit_device.name,
                    "Device name",
                    false,
                    input_width,
                    "Device name",
                );
                if self.emoji.picker_open && self.emoji.target == Some(EmojiTarget::DeviceEditName)
                {
                    self.emoji.anchor = Some(input_rect);
                }
                if widgets::icon_button(ui, p, Icon::Smile, ButtonVariant::Default, ButtonSize::Md)
                    .clicked()
                {
                    let target = if self.add_device.open {
                        EmojiTarget::DeviceAddName
                    } else {
                        EmojiTarget::DeviceEditName
                    };
                    self.toggle_emoji_picker(target, input_rect);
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
                    "Device type",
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
                        let generation = self.auth_generation;
                        self.runtime.spawn(async move {
                            let result = api.update_device(&device).await;
                            events.send(AppEvent::DeviceUpdated { generation, result });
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
        let outcome = widgets::modal(
            ctx,
            p,
            "delete-device",
            "Delete device",
            384.0,
            220.0,
            |ui| {
                let mut close = false;
                ui.label(
                    RichText::new(format!("Delete device {name}?"))
                        .font(theme::regular_font(15.0))
                        .color(p.base_content),
                );
                ui.label(
                    RichText::new("Are you sure?")
                        .font(theme::regular_font(15.0))
                        .color(p.base_content),
                );
                ui.add_space(24.0);
                widgets::modal_actions(ui, |ui| {
                    if widgets::button(ui, p, "Delete", ButtonVariant::Error, ButtonSize::Md)
                        .clicked()
                    {
                        if let Some(id) = self.delete_device.id.clone() {
                            let api = self.api.clone();
                            let events = self.events.clone();
                            let generation = self.auth_generation;
                            self.delete_device.open = false;
                            self.runtime.spawn(async move {
                                let result = api.delete_device(&id).await;
                                events.send(AppEvent::DeviceDeleted {
                                    generation,
                                    id,
                                    result,
                                });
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
            },
        );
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
