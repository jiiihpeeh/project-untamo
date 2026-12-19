use std::collections::HashMap;

use eframe::egui::{self, Context, RichText, ScrollArea};
use serde::Deserialize;

use crate::app::{AppEvent, UntamoApp};
use crate::ui::state::EmojiTarget;
use crate::ui::theme::{self, Palette};
use crate::ui::widgets::{self, ButtonSize, ButtonVariant};
use untamo_core::domain::capitalize;

#[derive(Clone, Debug, Default, Deserialize)]
pub struct EmojiData {
    #[serde(default)]
    pub categories: Vec<EmojiCategory>,
    #[serde(default)]
    pub emojis: HashMap<String, EmojiEntry>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct EmojiCategory {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub emojis: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct EmojiEntry {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub skins: Vec<EmojiSkin>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct EmojiSkin {
    #[serde(default)]
    pub native: String,
}

impl EmojiData {
    pub fn native(&self, id: &str) -> Option<&str> {
        let entry = self.emojis.get(id)?;
        entry
            .skins
            .first()
            .map(|skin| skin.native.as_str())
            .filter(|native| !native.is_empty())
    }

    pub fn search(&self, category: usize, query: &str) -> Vec<(String, String)> {
        let query = query.trim().to_lowercase();
        let mut ids: Vec<&String> = if query.is_empty() {
            self.categories
                .get(category)
                .map(|cat| cat.emojis.iter().collect())
                .unwrap_or_else(|| self.emojis.keys().collect())
        } else {
            self.emojis
                .iter()
                .filter(|(id, entry)| {
                    id.to_lowercase().contains(&query)
                        || entry.name.to_lowercase().contains(&query)
                        || entry
                            .keywords
                            .iter()
                            .any(|keyword| keyword.to_lowercase().contains(&query))
                })
                .map(|(id, _)| id)
                .collect()
        };
        ids.sort();
        ids.into_iter()
            .filter_map(|id| {
                self.native(id)
                    .map(|native| (id.clone(), native.to_owned()))
            })
            .collect()
    }
}

impl UntamoApp {
    pub(crate) fn open_emoji_picker(&mut self, target: EmojiTarget) {
        self.emoji.target = Some(target);
        self.emoji.picker_open = true;
        self.emoji.error = None;
        if self.emoji.data.is_none() && !self.emoji.loading {
            self.emoji.loading = true;
            let api = self.api.clone();
            let events = self.events.clone();
            self.runtime.spawn(async move {
                let result = api.emoji_data().await;
                events.send(AppEvent::EmojiData(result));
            });
        }
    }

    fn append_emoji(&mut self, native: &str) {
        match self.emoji.target {
            Some(EmojiTarget::AlarmLabel) if self.alarm_editor.open => {
                self.alarm_editor.alarm.label.push_str(native);
            }
            Some(EmojiTarget::DeviceAddName) if self.add_device.open => {
                self.add_device.name.push_str(native);
            }
            Some(EmojiTarget::DeviceEditName) if self.edit_device.open => {
                self.edit_device.name.push_str(native);
            }
            _ => {}
        }
    }

    pub(crate) fn show_emoji_picker_modal(&mut self, ctx: &Context, p: &Palette) {
        if !self.emoji.picker_open {
            return;
        }
        let outcome = widgets::modal(ctx, p, "emoji-picker", 390.0, 470.0, |ui| {
            let close = widgets::modal_header(ui, p, "Emoji", 18.0);
            let Some(data) = self.emoji.data.clone() else {
                ui.add_space(18.0);
                if let Some(error) = &self.emoji.error {
                    ui.label(
                        RichText::new(format!("Emoji data failed to load: {error}"))
                            .font(theme::regular_font(14.0))
                            .color(p.error),
                    );
                    if widgets::button(ui, p, "Retry", ButtonVariant::Primary, ButtonSize::Sm)
                        .clicked()
                    {
                        self.emoji.loading = true;
                        self.emoji.error = None;
                        let api = self.api.clone();
                        let events = self.events.clone();
                        self.runtime.spawn(async move {
                            let result = api.emoji_data().await;
                            events.send(AppEvent::EmojiData(result));
                        });
                    }
                } else {
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(18.0).color(p.primary));
                        ui.label(
                            RichText::new("Loading emoji…")
                                .font(theme::regular_font(14.0))
                                .color(p.muted_text()),
                        );
                    });
                }
                return close;
            };

            widgets::text_input(ui, p, &mut self.emoji.search, "Search emoji", false, 350.0);
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                for (index, category) in data.categories.iter().enumerate() {
                    let selected =
                        self.emoji.category == index && self.emoji.search.trim().is_empty();
                    let variant = if selected {
                        ButtonVariant::Primary
                    } else {
                        ButtonVariant::Ghost
                    };
                    let label = capitalize(&category.id.replace('_', " "));
                    if widgets::button(ui, p, label, variant, ButtonSize::Xs).clicked() {
                        self.emoji.category = index;
                        self.emoji.search.clear();
                    }
                }
            });
            ui.separator();
            let results = data.search(self.emoji.category, &self.emoji.search);
            ScrollArea::vertical()
                .id_salt("emoji-scroll")
                .max_height(280.0)
                .min_scrolled_height(280.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    if results.is_empty() {
                        ui.label(
                            RichText::new("No emojis found")
                                .font(theme::regular_font(14.0))
                                .color(p.muted_text()),
                        );
                    } else {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(2.0, 2.0);
                            let mut picked: Option<String> = None;
                            for (id, native) in &results {
                                let button = egui::Button::new(
                                    RichText::new(native)
                                        .font(egui::FontId::proportional(24.0))
                                        .color(p.base_content),
                                )
                                .frame(false)
                                .min_size(egui::vec2(34.0, 34.0));
                                let response = ui.add(button);
                                if response.clicked() {
                                    picked = Some(native.clone());
                                }
                                if response.hovered() {
                                    let name = data
                                        .emojis
                                        .get(id)
                                        .map(|entry| entry.name.clone())
                                        .unwrap_or_default();
                                    response.on_hover_text(name);
                                }
                            }
                            if let Some(native) = picked {
                                self.append_emoji(&native);
                            }
                        });
                    }
                });
            close
        });
        if outcome.close || outcome.inner {
            self.emoji.picker_open = false;
            self.emoji.target = None;
        }
    }
}
