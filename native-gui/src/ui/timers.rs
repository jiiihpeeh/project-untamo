use chrono::Local;
use eframe::egui::{
    self, Align2, Color32, Context, FontId, Layout, RichText, Sense, Stroke, Ui, vec2,
};

use untamo_core::domain::{format_countdown, format_stopwatch, lap_split};
use untamo_core::models::{Device, SessionStatus, Timer, TimerKind};

use crate::app::{AppEvent, UntamoApp};
use crate::platform::SaveExportOutcome;
use crate::ui::icons::{self, Icon};
use crate::ui::state::ToastKind;
use crate::ui::theme::{self, Palette};
use crate::ui::widgets::{self, ButtonSize, ButtonVariant};

enum TimerAction {
    Create(Timer),
    Update(Timer),
    Delete(String),
}

enum TimerPopupAction {
    Restart,
    Dismiss,
}

enum StopwatchExport {
    Csv,
    Xlsx,
}

fn default_timer_title() -> String {
    format!("Timer {}", Local::now().format("%Y-%m-%d %H:%M"))
}

fn icon_button_width(ui: &Ui, label: &str, size: ButtonSize) -> f32 {
    let width = ui
        .painter()
        .layout_no_wrap(
            label.to_owned(),
            theme::semibold_font(size.font_size()),
            Color32::WHITE,
        )
        .size()
        .x;
    let icon_size = (size.font_size() + 2.0).max(13.0);
    icon_size + 6.0 + width + size.pad_x() * 2.0 + 2.0
}

fn text_width(ui: &Ui, text: &str, font: FontId) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_owned(), font, Color32::WHITE)
        .size()
        .x
}

fn centered_row(ui: &mut Ui, total_width: f32, add: impl FnOnce(&mut Ui)) {
    let pad = ((ui.available_width() - total_width) / 2.0).max(0.0);
    ui.horizontal(|ui| {
        ui.add_space(pad);
        add(ui);
    });
}

impl UntamoApp {
    pub(crate) fn spawn_create_timer(&mut self, mut timer: Timer) {
        if self.session == SessionStatus::Guest {
            if timer.id.is_empty() {
                timer.id = format!("{}GUEST", untamo_core::state::generate_fingerprint());
            }
            if timer.devices.is_empty()
                && let Some(device_id) = self.state.current_device.clone()
            {
                timer.devices.push(device_id);
            }
            timer.updated = Local::now().timestamp_millis();
            self.state.timers.push(timer);
            self.save();
            self.notify(ToastKind::Success, "Timer", "Timer saved on this device");
            return;
        }
        let api = self.api.clone();
        let events = self.events.clone();
        let generation = self.auth_generation;
        self.runtime.spawn(async move {
            let result = api.create_timer(&timer).await;
            events.send(AppEvent::TimerCreated {
                generation,
                timer,
                result,
            });
        });
    }

    pub(crate) fn spawn_update_timer(&mut self, mut timer: Timer) {
        if self.session == SessionStatus::Guest {
            timer.updated = Local::now().timestamp_millis();
            if let Some(existing) = self
                .state
                .timers
                .iter_mut()
                .find(|item| item.id == timer.id)
            {
                *existing = timer;
            } else {
                self.state.timers.push(timer);
            }
            self.save();
            return;
        }
        let api = self.api.clone();
        let events = self.events.clone();
        let generation = self.auth_generation;
        self.runtime.spawn(async move {
            let result = api.update_timer(&timer).await;
            events.send(AppEvent::TimerUpdated {
                generation,
                timer,
                result,
            });
        });
    }

    pub(crate) fn spawn_delete_timer(&mut self, id: String) {
        if self.session == SessionStatus::Guest {
            self.state.timers.retain(|timer| timer.id != id);
            self.finished_timers.retain(|timer| timer.id != id);
            if self.finished_timers.is_empty() && self.ringing_alarm.is_none() {
                self.stop_audio();
            }
            self.save();
            self.notify(ToastKind::Success, "Timer", "Timer deleted");
            return;
        }
        let api = self.api.clone();
        let events = self.events.clone();
        let generation = self.auth_generation;
        self.runtime.spawn(async move {
            let result = api.delete_timer(&id).await;
            events.send(AppEvent::TimerDeleted {
                generation,
                id,
                result,
            });
        });
    }

    fn save_export_file(
        &mut self,
        filename: &str,
        filter_label: &str,
        extension: &str,
        mime_type: &str,
        bytes: &[u8],
    ) {
        match crate::platform::save_export_file(filename, filter_label, extension, mime_type, bytes)
        {
            Ok(outcome) => self.handle_save_export_result(outcome),
            Err(error) => self.notify(
                ToastKind::Error,
                "Stopwatch",
                format!("Export failed: {error}"),
            ),
        }
    }

    pub(crate) fn handle_save_export_result(&mut self, outcome: SaveExportOutcome) {
        match outcome {
            SaveExportOutcome::Saved(location) => self.notify(
                ToastKind::Success,
                "Stopwatch",
                format!("Exported to {location}"),
            ),
            SaveExportOutcome::Failed(error) => self.notify(
                ToastKind::Error,
                "Stopwatch",
                format!("Export failed: {error}"),
            ),
            SaveExportOutcome::Cancelled | SaveExportOutcome::Pending => {}
        }
    }

    pub(crate) fn timer_running(&self) -> bool {
        self.stopwatch.running
            || self
                .state
                .timers
                .iter()
                .any(|timer| timer.is_countdown() && timer.running)
    }

    pub(crate) fn tick_timers(&mut self) {
        let now = Local::now().timestamp_millis();
        let mut finished = Vec::new();
        for timer in &mut self.state.timers {
            if timer.is_countdown() && timer.running && timer.ends_at > 0 && timer.ends_at <= now {
                timer.running = false;
                timer.remaining_ms = 0;
                timer.ends_at = 0;
                timer.updated = now;
                finished.push(timer.clone());
            }
        }
        if finished.is_empty() {
            return;
        }
        self.save();
        let mut play_sound = false;
        for timer in finished {
            self.spawn_update_timer(timer.clone());
            if timer.applies_to(self.state.current_device.as_deref()) {
                let title = if timer.title.trim().is_empty() {
                    "Timer".to_owned()
                } else {
                    timer.title.clone()
                };
                self.notify(ToastKind::Info, "Timer", format!("{title} finished"));
                if !self.finished_timers.iter().any(|item| item.id == timer.id) {
                    let was_empty = self.finished_timers.is_empty();
                    self.finished_timers.push(timer.clone());
                    play_sound |= was_empty;
                }
            }
        }
        if play_sound
            && !self.audio_playing
            && let Some(bytes) = self.cached_audio("rooster")
        {
            let volume = self.state.volume.clamp(0.0, 1.0);
            self.audio.play("rooster", bytes, volume, false);
            self.audio_playing = true;
            self.audio_track = "rooster".to_owned();
            self.audio_repeat = false;
        }
    }

    pub(crate) fn dismiss_finished_timer(&mut self) {
        if !self.finished_timers.is_empty() {
            self.finished_timers.remove(0);
        }
        if self.finished_timers.is_empty() && self.ringing_alarm.is_none() {
            self.stop_audio();
        }
    }

    pub(crate) fn restart_finished_timer(&mut self) {
        let Some(timer) = self.finished_timers.first().cloned() else {
            return;
        };
        let now = Local::now().timestamp_millis();
        if let Some(existing) = self
            .state
            .timers
            .iter_mut()
            .find(|item| item.id == timer.id)
        {
            existing.reset_at(now);
            existing.resume_at(now);
            let updated = existing.clone();
            self.save();
            self.spawn_update_timer(updated);
        }
        if !self.finished_timers.is_empty() {
            self.finished_timers.remove(0);
        }
        if self.finished_timers.is_empty() && self.ringing_alarm.is_none() {
            self.stop_audio();
        }
    }

    pub(crate) fn show_timer_finished_pop(&mut self, ctx: &Context, p: &Palette) {
        let Some(timer) = self.finished_timers.first().cloned() else {
            return;
        };
        let title = if timer.title.trim().is_empty() {
            "Timer".to_owned()
        } else {
            timer.title.clone()
        };
        let mut action: Option<TimerPopupAction> = None;
        let outcome = widgets::modal(
            ctx,
            p,
            "timer-finished-pop",
            "Timer finished",
            340.0,
            310.0,
            |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(2.0);
                    let (rect, _) = ui.allocate_exact_size(vec2(76.0, 76.0), Sense::hover());
                    ui.painter().circle_filled(rect.center(), 38.0, p.primary);
                    let icon_rect = egui::Rect::from_center_size(rect.center(), vec2(38.0, 38.0));
                    icons::paint(
                        ui.painter(),
                        ui.ctx(),
                        icon_rect,
                        Icon::Timer,
                        p.primary_content,
                    );
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new(title)
                            .font(theme::bold_font(20.0))
                            .color(p.base_content),
                    );
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(format!(
                            "Time is up · {}",
                            format_countdown(timer.duration_ms)
                        ))
                        .font(theme::regular_font(13.0))
                        .color(p.muted_text()),
                    );
                    ui.add_space(16.0);
                });
                let restart_width = icon_button_width(ui, "Restart", ButtonSize::Sm);
                let dismiss_width = icon_button_width(ui, "Dismiss", ButtonSize::Sm);
                centered_row(ui, restart_width + dismiss_width + 8.0, |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if widgets::button_with_icon(
                        ui,
                        p,
                        Icon::RotateCcw,
                        "Restart",
                        ButtonVariant::Default,
                        ButtonSize::Sm,
                        None,
                    )
                    .clicked()
                    {
                        action = Some(TimerPopupAction::Restart);
                    }
                    if widgets::button_with_icon(
                        ui,
                        p,
                        Icon::Check,
                        "Dismiss",
                        ButtonVariant::Primary,
                        ButtonSize::Sm,
                        None,
                    )
                    .clicked()
                    {
                        action = Some(TimerPopupAction::Dismiss);
                    }
                });
            },
        );
        if outcome.close || matches!(action, Some(TimerPopupAction::Dismiss)) {
            self.dismiss_finished_timer();
        } else if matches!(action, Some(TimerPopupAction::Restart)) {
            self.restart_finished_timer();
        }
    }

    pub(crate) fn page_stopwatch(&mut self, ui: &mut Ui, p: &Palette) {
        if !matches!(self.session, SessionStatus::Valid | SessionStatus::Guest) {
            return;
        }
        let width = ui.available_width().min(720.0);
        let mut action: Option<TimerAction> = None;
        let mut load_timer: Option<Timer> = None;
        let mut export: Option<StopwatchExport> = None;
        let mut share: Option<StopwatchExport> = None;
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 0.0),
            Layout::top_down(egui::Align::Center),
            |ui| {
                ui.set_width(width);
                ui.add_space(8.0);
                widgets::heading(ui, p, "Stopwatch", 22.0);
                ui.add_space(8.0);

                let elapsed = self.stopwatch.elapsed_ms();
                let running = self.stopwatch.running;
                let has_progress = elapsed > 0 || !self.stopwatch.laps.is_empty();
                widgets::card(ui, p, width, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.vertical_centered(|ui| {
                        let time_text = format_stopwatch(elapsed);
                        let face_size = ui.available_width().min(260.0);
                        let (rect, _) =
                            ui.allocate_exact_size(vec2(face_size, face_size), Sense::hover());
                        ui.painter()
                            .circle_filled(rect.center(), face_size / 2.0, p.base_100);
                        ui.painter().circle_stroke(
                            rect.center(),
                            (face_size / 2.0 - 1.0).max(1.0),
                            Stroke::new(2.0, p.base_300),
                        );
                        ui.painter().text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            time_text,
                            theme::bold_font(if face_size < 240.0 { 34.0 } else { 40.0 }),
                            p.base_content,
                        );
                    });
                    ui.add_space(12.0);

                    let start_label = if has_progress { "Resume" } else { "Start" };
                    let spacing = 8.0;
                    let total: f32 = if running {
                        icon_button_width(ui, "Lap", ButtonSize::Md)
                            + icon_button_width(ui, "Stop", ButtonSize::Md)
                            + spacing
                    } else {
                        let start_width = icon_button_width(ui, start_label, ButtonSize::Md);
                        if has_progress {
                            start_width + spacing + icon_button_width(ui, "Reset", ButtonSize::Md)
                        } else {
                            start_width
                        }
                    };
                    centered_row(ui, total, |ui| {
                        ui.spacing_mut().item_spacing.x = spacing;
                        if running {
                            if widgets::button_with_icon(
                                ui,
                                p,
                                Icon::Flag,
                                "Lap",
                                ButtonVariant::Default,
                                ButtonSize::Md,
                                None,
                            )
                            .clicked()
                            {
                                self.stopwatch.lap();
                            }
                            if widgets::button_with_icon(
                                ui,
                                p,
                                Icon::Square,
                                "Stop",
                                ButtonVariant::Error,
                                ButtonSize::Md,
                                None,
                            )
                            .clicked()
                            {
                                self.stopwatch.stop();
                            }
                        } else {
                            if widgets::button_with_icon(
                                ui,
                                p,
                                Icon::Play,
                                start_label,
                                ButtonVariant::Success,
                                ButtonSize::Md,
                                None,
                            )
                            .clicked()
                            {
                                self.stopwatch.start();
                            }
                            if has_progress
                                && widgets::button_with_icon(
                                    ui,
                                    p,
                                    Icon::RotateCcw,
                                    "Reset",
                                    ButtonVariant::Outline,
                                    ButtonSize::Md,
                                    None,
                                )
                                .clicked()
                            {
                                self.stopwatch.reset();
                            }
                        }
                    });
                    ui.add_space(12.0);

                    let save_width = icon_button_width(ui, "Save", ButtonSize::Md);
                    let spacing = 8.0;
                    let input_width = (ui.available_width() - save_width - spacing).max(100.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = spacing;
                        widgets::text_input(
                            ui,
                            p,
                            &mut self.stopwatch.title,
                            "Session title",
                            false,
                            input_width,
                            "Session title",
                        );
                        let can_save = !self.stopwatch.running && elapsed > 0;
                        if ui
                            .add_enabled_ui(can_save, |ui| {
                                widgets::button_with_icon(
                                    ui,
                                    p,
                                    Icon::Save,
                                    "Save",
                                    ButtonVariant::Primary,
                                    ButtonSize::Md,
                                    None,
                                )
                            })
                            .inner
                            .clicked()
                        {
                            let title = if self.stopwatch.title.trim().is_empty() {
                                default_timer_title()
                            } else {
                                self.stopwatch.title.trim().to_owned()
                            };
                            let mut timer = Timer::new_stopwatch(
                                title,
                                self.stopwatch.laps.clone(),
                                Local::now().timestamp_millis(),
                            );
                            if timer.laps.is_empty() {
                                timer.laps.push(elapsed);
                            }
                            action = Some(TimerAction::Create(timer));
                            self.stopwatch.reset();
                        }
                    });
                });

                ui.add_space(12.0);
                widgets::card(ui, p, width, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
                        icons::icon(ui, Icon::Flag, p.base_content, 16.0);
                        ui.label(
                            RichText::new("Current Laps")
                                .font(theme::semibold_font(16.0))
                                .color(p.base_content),
                        );
                    });
                    ui.add_space(4.0);
                    if self.stopwatch.laps.is_empty() {
                        widgets::hint(ui, p, "Tap Lap while running to record split times.");
                    } else {
                        let laps = self.stopwatch.laps.clone();
                        for (index, lap) in laps.iter().enumerate().rev() {
                            let split = lap_split(&laps, index);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("Lap {}", index + 1))
                                        .font(theme::semibold_font(14.0))
                                        .color(p.base_content),
                                );
                                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "{}  +{}",
                                            format_stopwatch(*lap),
                                            format_stopwatch(split)
                                        ))
                                        .font(theme::regular_font(14.0))
                                        .color(p.muted_text()),
                                    );
                                });
                            });
                            if index > 0 {
                                ui.add_space(4.0);
                            }
                        }
                    }
                });

                ui.add_space(12.0);
                let saved: Vec<Timer> = self
                    .state
                    .timers
                    .iter()
                    .filter(|timer| timer.kind == TimerKind::Stopwatch)
                    .cloned()
                    .collect();
                widgets::card(ui, p, width, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
                        icons::icon(ui, Icon::FolderOpen, p.base_content, 16.0);
                        ui.label(
                            RichText::new("Saved Stopwatch Sessions")
                                .font(theme::semibold_font(16.0))
                                .color(p.base_content),
                        );
                    });
                    ui.add_space(4.0);
                    let can_export = !saved.is_empty();
                    ui.add_enabled_ui(can_export, |ui| {
                        if widgets::button_with_icon(
                            ui,
                            p,
                            Icon::Share,
                            "Share / Export",
                            ButtonVariant::Outline,
                            ButtonSize::Xs,
                            None,
                        )
                        .clicked()
                        {
                            self.stopwatch.export_modal_open = true;
                        }
                    });
                    ui.add_space(4.0);
                    if saved.is_empty() {
                        widgets::hint(ui, p, "No saved stopwatch sessions yet.");
                    } else {
                        for timer in saved {
                            let total = timer.laps.last().copied().unwrap_or(0);
                            let load_width = icon_button_width(ui, "Load", ButtonSize::Xs);
                            let delete_width = icon_button_width(ui, "Delete", ButtonSize::Xs);
                            let buttons_width = load_width + delete_width + 6.0;
                            let info_width = (ui.available_width() - buttons_width - 8.0).max(80.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.vertical(|ui| {
                                    ui.set_width(info_width);
                                    ui.label(
                                        RichText::new(if timer.title.trim().is_empty() {
                                            "Timer"
                                        } else {
                                            timer.title.as_str()
                                        })
                                        .font(theme::semibold_font(14.0))
                                        .color(p.base_content),
                                    );
                                    widgets::small(
                                        ui,
                                        p,
                                        format!(
                                            "{} laps · {}",
                                            timer.laps.len(),
                                            format_stopwatch(total)
                                        ),
                                    );
                                });
                                if widgets::button_with_icon(
                                    ui,
                                    p,
                                    Icon::FolderOpen,
                                    "Load",
                                    ButtonVariant::Outline,
                                    ButtonSize::Xs,
                                    None,
                                )
                                .clicked()
                                {
                                    load_timer = Some(timer.clone());
                                }
                                if widgets::button_with_icon(
                                    ui,
                                    p,
                                    Icon::Trash2,
                                    "Delete",
                                    ButtonVariant::Error,
                                    ButtonSize::Xs,
                                    None,
                                )
                                .clicked()
                                {
                                    action = Some(TimerAction::Delete(timer.id.clone()));
                                }
                            });
                            ui.add_space(6.0);
                        }
                    }
                });
            },
        );
        if let Some(timer) = load_timer {
            self.stopwatch.load(&timer);
        }
        if self.stopwatch.export_modal_open {
            let sharing = crate::platform::sharing_supported();
            let saved_count = self
                .state
                .timers
                .iter()
                .filter(|timer| timer.kind == TimerKind::Stopwatch)
                .count();
            let outcome = widgets::modal(
                &ui.ctx().clone(),
                p,
                "stopwatch-export-modal",
                "Share / Export",
                360.0,
                420.0,
                |ui| {
                    let mut close = false;
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "{saved_count} saved stopwatch session{}",
                                if saved_count == 1 { "" } else { "s" }
                            ))
                            .font(theme::regular_font(13.0))
                            .color(p.muted_text()),
                        );
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new("Save to file")
                                .font(theme::semibold_font(13.0))
                                .color(p.base_content),
                        );
                        ui.add_space(4.0);
                        if widgets::button_with_icon(
                            ui,
                            p,
                            Icon::FileText,
                            "Export CSV",
                            ButtonVariant::Outline,
                            ButtonSize::Sm,
                            None,
                        )
                        .clicked()
                        {
                            export = Some(StopwatchExport::Csv);
                            close = true;
                        }
                        if widgets::button_with_icon(
                            ui,
                            p,
                            Icon::FileSpreadsheet,
                            "Export XLSX",
                            ButtonVariant::Outline,
                            ButtonSize::Sm,
                            None,
                        )
                        .clicked()
                        {
                            export = Some(StopwatchExport::Xlsx);
                            close = true;
                        }
                        if sharing {
                            ui.add_space(10.0);
                            ui.label(
                                RichText::new("Share with another app")
                                    .font(theme::semibold_font(13.0))
                                    .color(p.base_content),
                            );
                            ui.add_space(4.0);
                            if widgets::button_with_icon(
                                ui,
                                p,
                                Icon::FileText,
                                "Share CSV",
                                ButtonVariant::Outline,
                                ButtonSize::Sm,
                                None,
                            )
                            .clicked()
                            {
                                share = Some(StopwatchExport::Csv);
                                close = true;
                            }
                            if widgets::button_with_icon(
                                ui,
                                p,
                                Icon::FileSpreadsheet,
                                "Share XLSX",
                                ButtonVariant::Outline,
                                ButtonSize::Sm,
                                None,
                            )
                            .clicked()
                            {
                                share = Some(StopwatchExport::Xlsx);
                                close = true;
                            }
                        }
                    });
                    ui.add_space(10.0);
                    widgets::modal_actions(ui, |ui| {
                        if widgets::button(ui, p, "Close", ButtonVariant::Ghost, ButtonSize::Md)
                            .clicked()
                        {
                            close = true;
                        }
                    });
                    close
                },
            );
            if outcome.close || outcome.inner || export.is_some() || share.is_some() {
                self.stopwatch.export_modal_open = false;
            }
        }
        if let Some(export) = export {
            let timers: Vec<Timer> = self
                .state
                .timers
                .iter()
                .filter(|timer| timer.kind == TimerKind::Stopwatch)
                .cloned()
                .collect();
            match export {
                StopwatchExport::Csv => {
                    let csv = untamo_core::domain::stopwatch_csv(&timers);
                    self.save_export_file(
                        "untamo-stopwatch.csv",
                        "CSV",
                        "csv",
                        "text/csv",
                        csv.as_bytes(),
                    );
                }
                StopwatchExport::Xlsx => {
                    let bytes = untamo_core::domain::stopwatch_xlsx(&timers);
                    self.save_export_file(
                        "untamo-stopwatch.xlsx",
                        "Excel Workbook",
                        "xlsx",
                        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                        &bytes,
                    );
                }
            }
        }
        if let Some(share) = share {
            let timers: Vec<Timer> = self
                .state
                .timers
                .iter()
                .filter(|timer| timer.kind == TimerKind::Stopwatch)
                .cloned()
                .collect();
            let result = match share {
                StopwatchExport::Csv => {
                    let csv = untamo_core::domain::stopwatch_csv(&timers);
                    crate::platform::share_export_file(
                        "untamo-stopwatch.csv",
                        "text/csv",
                        csv.as_bytes(),
                    )
                }
                StopwatchExport::Xlsx => {
                    let bytes = untamo_core::domain::stopwatch_xlsx(&timers);
                    crate::platform::share_export_file(
                        "untamo-stopwatch.xlsx",
                        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                        &bytes,
                    )
                }
            };
            if let Err(error) = result {
                self.notify(
                    ToastKind::Error,
                    "Stopwatch",
                    format!("Share failed: {error}"),
                );
            }
        }
        if let Some(action) = action {
            match action {
                TimerAction::Create(timer) => self.spawn_create_timer(timer),
                TimerAction::Update(timer) => self.spawn_update_timer(timer),
                TimerAction::Delete(id) => self.spawn_delete_timer(id),
            }
        }
    }

    pub(crate) fn page_timers(&mut self, ui: &mut Ui, p: &Palette) {
        if !matches!(self.session, SessionStatus::Valid | SessionStatus::Guest) {
            return;
        }
        let width = ui.available_width().min(720.0);
        let now = Local::now().timestamp_millis();
        self.timer_editor
            .init_devices(self.state.current_device.as_deref());
        let mut action: Option<TimerAction> = None;
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 0.0),
            Layout::top_down(egui::Align::Center),
            |ui| {
                ui.set_width(width);
                ui.add_space(8.0);
                widgets::heading(ui, p, "Timers", 22.0);
                ui.add_space(8.0);
                widgets::card(ui, p, width, |ui| {
                    ui.horizontal(|ui| {
                        icons::icon(ui, Icon::Timer, p.base_content, 16.0);
                        ui.label(
                            RichText::new("New Countdown Timer")
                                .font(theme::semibold_font(16.0))
                                .color(p.base_content),
                        );
                    });
                    ui.add_space(6.0);
                    let input_width = ui.available_width();
                    widgets::text_input(
                        ui,
                        p,
                        &mut self.timer_editor.title,
                        "Timer title (optional)",
                        false,
                        input_width,
                        "Timer title",
                    );
                    ui.add_space(8.0);
                    let spin_width = 46.0;
                    let colon_width = text_width(ui, ":", theme::bold_font(22.0));
                    let spacing = 6.0;
                    let total = spin_width * 3.0 + colon_width * 2.0 + spacing * 4.0;
                    let mut open_picker = None;
                    centered_row(ui, total, |ui| {
                        ui.spacing_mut().item_spacing.x = spacing;
                        let (hours_clicked, number_center_y) = spinbox(
                            ui,
                            p,
                            "Hours",
                            &mut self.timer_editor.hours,
                            u64::MAX,
                            false,
                        );
                        if hours_clicked {
                            open_picker = Some(0);
                        }
                        timer_colon(ui, p, colon_width, TIMER_SPINBOX_HEIGHT, number_center_y);
                        let (minutes_clicked, _) =
                            spinbox(ui, p, "Minutes", &mut self.timer_editor.minutes, 59, true);
                        if minutes_clicked {
                            open_picker = Some(1);
                        }
                        timer_colon(ui, p, colon_width, TIMER_SPINBOX_HEIGHT, number_center_y);
                        let (seconds_clicked, _) =
                            spinbox(ui, p, "Seconds", &mut self.timer_editor.seconds, 59, true);
                        if seconds_clicked {
                            open_picker = Some(2);
                        }
                    });
                    if let Some(focus) = open_picker {
                        self.open_timer_picker(focus);
                    }
                    ui.add_space(8.0);
                    widgets::label_bold(ui, p, "Devices");
                    let mut devices_to_toggle: Option<String> = None;
                    for device in &self.state.devices {
                        let mut checked = self.timer_editor.devices.contains(&device.id);
                        let device_label =
                            format!("{} ({})", device.device_name, device.device_type);
                        ui.horizontal(|ui| {
                            if widgets::checkbox(ui, p, &mut checked, true, &device_label).changed()
                            {
                                devices_to_toggle = Some(device.id.clone());
                            }
                            ui.label(
                                RichText::new(&device_label)
                                    .font(theme::regular_font(14.0))
                                    .color(p.base_content),
                            );
                        });
                    }
                    if let Some(id) = devices_to_toggle {
                        self.timer_editor.devices_initialized = true;
                        if let Some(pos) = self.timer_editor.devices.iter().position(|d| d == &id) {
                            self.timer_editor.devices.remove(pos);
                        } else {
                            self.timer_editor.devices.push(id);
                        }
                    }
                    if self.timer_editor.devices.is_empty() {
                        widgets::hint(ui, p, "Select at least one device for this timer.");
                    }
                    ui.add_space(8.0);
                    let duration_ms = self.timer_editor.duration_ms();
                    let can_start = duration_ms > 0 && !self.timer_editor.devices.is_empty();
                    ui.vertical_centered(|ui| {
                        if ui
                            .add_enabled_ui(can_start, |ui| {
                                widgets::button_with_icon(
                                    ui,
                                    p,
                                    Icon::Play,
                                    "Start Timer",
                                    ButtonVariant::Success,
                                    ButtonSize::Md,
                                    None,
                                )
                            })
                            .inner
                            .clicked()
                        {
                            let title = if self.timer_editor.title.trim().is_empty() {
                                default_timer_title()
                            } else {
                                self.timer_editor.title.trim().to_owned()
                            };
                            let mut timer = Timer::new_countdown(
                                title,
                                duration_ms,
                                true,
                                Local::now().timestamp_millis(),
                            );
                            timer.devices = self.timer_editor.devices.clone();
                            action = Some(TimerAction::Create(timer));
                            self.timer_editor.title.clear();
                        }
                    });
                });
                ui.add_space(12.0);
                let countdowns: Vec<Timer> = self
                    .state
                    .timers
                    .iter()
                    .filter(|timer| timer.is_countdown())
                    .cloned()
                    .collect();
                if countdowns.is_empty() {
                    widgets::hint(ui, p, "No countdown timers yet. Create one above.");
                }
                for timer in countdowns {
                    let remaining = timer.remaining_at(now);
                    let finished = !timer.running && remaining == 0 && timer.duration_ms > 0;
                    let device_names = timer_device_names(&timer, &self.state.devices);
                    widgets::card(ui, p, width, |ui| {
                        let narrow = ui.available_width() < 460.0;
                        if narrow {
                            timer_info(ui, p, &timer, remaining, finished, &device_names);
                            ui.add_space(8.0);
                            timer_action_buttons(ui, p, &timer, remaining, now, &mut action);
                        } else {
                            let mut labels: Vec<&str> = vec!["Delete", "Reset"];
                            if timer.running {
                                labels.push("Pause");
                            } else if remaining > 0 {
                                labels.push("Resume");
                            }
                            let actions_width = labels
                                .iter()
                                .map(|label| icon_button_width(ui, label, ButtonSize::Xs))
                                .sum::<f32>()
                                + 6.0 * labels.len().saturating_sub(1) as f32;
                            let info_width =
                                (ui.available_width() - actions_width - 12.0).max(120.0);
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.set_width(info_width);
                                    timer_info(ui, p, &timer, remaining, finished, &device_names);
                                });
                                timer_action_buttons(ui, p, &timer, remaining, now, &mut action);
                            });
                        }
                        ui.add_space(8.0);
                        let bar_width = ui.available_width();
                        let (rect, _) =
                            ui.allocate_exact_size(vec2(bar_width, 8.0), Sense::hover());
                        ui.painter().rect_filled(rect, 4.0, p.base_300);
                        let fraction = if timer.duration_ms > 0 {
                            (remaining as f32 / timer.duration_ms as f32).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        if fraction > 0.0 {
                            ui.painter().rect_filled(
                                egui::Rect::from_min_size(
                                    rect.min,
                                    vec2(rect.width() * fraction, rect.height()),
                                ),
                                4.0,
                                p.primary,
                            );
                        }
                    });
                    ui.add_space(8.0);
                }
            },
        );
        if let Some(action) = action {
            match action {
                TimerAction::Create(timer) => self.spawn_create_timer(timer),
                TimerAction::Update(timer) => self.spawn_update_timer(timer),
                TimerAction::Delete(id) => self.spawn_delete_timer(id),
            }
        }
    }
}

fn timer_info(
    ui: &mut Ui,
    p: &Palette,
    timer: &Timer,
    remaining: u64,
    finished: bool,
    device_names: &str,
) {
    ui.label(
        RichText::new(if timer.title.trim().is_empty() {
            "Timer"
        } else {
            timer.title.as_str()
        })
        .font(theme::semibold_font(15.0))
        .color(p.base_content),
    );
    widgets::small(ui, p, format!("Devices: {device_names}"));
    ui.label(
        RichText::new(if finished {
            "Finished".to_owned()
        } else if timer.running {
            format!("{} remaining", format_countdown(remaining))
        } else {
            format!("Paused · {}", format_countdown(remaining))
        })
        .font(theme::bold_font(26.0))
        .color(if finished { p.error } else { p.base_content }),
    );
}

fn timer_action_buttons(
    ui: &mut Ui,
    p: &Palette,
    timer: &Timer,
    remaining: u64,
    now: i64,
    action: &mut Option<TimerAction>,
) {
    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if widgets::button_with_icon(
            ui,
            p,
            Icon::Trash2,
            "Delete",
            ButtonVariant::Error,
            ButtonSize::Xs,
            None,
        )
        .clicked()
        {
            *action = Some(TimerAction::Delete(timer.id.clone()));
        }
        if widgets::button_with_icon(
            ui,
            p,
            Icon::RotateCcw,
            "Reset",
            ButtonVariant::Outline,
            ButtonSize::Xs,
            None,
        )
        .clicked()
        {
            let mut next = timer.clone();
            next.reset_at(now);
            *action = Some(TimerAction::Update(next));
        }
        if timer.running {
            if widgets::button_with_icon(
                ui,
                p,
                Icon::Pause,
                "Pause",
                ButtonVariant::Outline,
                ButtonSize::Xs,
                None,
            )
            .clicked()
            {
                let mut next = timer.clone();
                next.pause_at(now);
                *action = Some(TimerAction::Update(next));
            }
        } else if remaining > 0
            && widgets::button_with_icon(
                ui,
                p,
                Icon::Play,
                "Resume",
                ButtonVariant::Success,
                ButtonSize::Xs,
                None,
            )
            .clicked()
        {
            let mut next = timer.clone();
            next.resume_at(now);
            *action = Some(TimerAction::Update(next));
        }
    });
}

fn spin_step(value: &mut u64, max: u64, increment: bool, circular: bool) {
    if max == 0 {
        *value = 0;
    } else if increment {
        *value = if *value >= max {
            if circular { 0 } else { max }
        } else {
            *value + 1
        };
    } else {
        *value = if *value == 0 {
            if circular { max } else { 0 }
        } else {
            *value - 1
        };
    }
}

const TIMER_SPINBOX_WIDTH: f32 = 46.0;
const TIMER_SPINBOX_HEIGHT: f32 = 116.0;

fn timer_colon(ui: &mut Ui, p: &Palette, width: f32, height: f32, number_center_y: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    ui.painter().text(
        egui::pos2(rect.center().x, number_center_y),
        Align2::CENTER_CENTER,
        ":",
        theme::bold_font(22.0),
        p.muted_text(),
    );
}

fn spinbox(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    value: &mut u64,
    max: u64,
    circular: bool,
) -> (bool, f32) {
    let mut open_picker = false;
    let mut number_center_y = 0.0;
    ui.allocate_ui_with_layout(
        vec2(TIMER_SPINBOX_WIDTH, TIMER_SPINBOX_HEIGHT),
        Layout::top_down(egui::Align::Center),
        |ui| {
            ui.set_width(TIMER_SPINBOX_WIDTH);
            if widgets::icon_button(ui, p, Icon::Plus, ButtonVariant::Outline, ButtonSize::Xs)
                .clicked()
            {
                spin_step(value, max, true, circular);
            }
            ui.add_space(2.0);
            let number = ui.add(
                egui::Label::new(
                    RichText::new(format!("{:02}", *value))
                        .font(theme::semibold_font(22.0))
                        .color(p.base_content),
                )
                .sense(Sense::click()),
            );
            number.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::Button,
                    ui.is_enabled(),
                    format!("Set {label}"),
                )
            });
            number_center_y = number.rect.center().y;
            if number
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                open_picker = true;
            }
            ui.add_space(2.0);
            if widgets::icon_button(ui, p, Icon::Minus, ButtonVariant::Outline, ButtonSize::Xs)
                .clicked()
            {
                spin_step(value, max, false, circular);
            }
            ui.add_space(2.0);
            ui.label(
                RichText::new(label)
                    .font(theme::regular_font(11.0))
                    .color(p.muted_text()),
            );
        },
    );
    (open_picker, number_center_y)
}

fn timer_device_names(timer: &Timer, devices: &[Device]) -> String {
    if timer.devices.is_empty() {
        return "All devices".to_owned();
    }
    let names: Vec<String> = devices
        .iter()
        .filter(|device| timer.devices.contains(&device.id))
        .map(|device| device.device_name.clone())
        .collect();
    if names.is_empty() {
        "Unknown device".to_owned()
    } else {
        names.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::spin_step;

    #[test]
    fn spinbox_wraps_circularly() {
        let mut value = 0;
        spin_step(&mut value, 59, false, true);
        assert_eq!(value, 59);
        spin_step(&mut value, 59, true, true);
        assert_eq!(value, 0);

        let mut value = 59;
        spin_step(&mut value, 59, true, true);
        assert_eq!(value, 0);
        spin_step(&mut value, 99, false, true);
        assert_eq!(value, 99);

        let mut value = 58;
        spin_step(&mut value, 59, true, true);
        assert_eq!(value, 59);
        spin_step(&mut value, 59, false, true);
        assert_eq!(value, 58);
    }

    #[test]
    fn spinbox_clamps_hours_without_wrapping() {
        let mut hours = 0;
        spin_step(&mut hours, 99, false, false);
        assert_eq!(hours, 0);
        spin_step(&mut hours, 99, true, false);
        assert_eq!(hours, 1);

        let mut hours = 99;
        spin_step(&mut hours, 99, true, false);
        assert_eq!(hours, 99);
        spin_step(&mut hours, 99, false, false);
        assert_eq!(hours, 98);

        let mut hours = u64::MAX;
        spin_step(&mut hours, u64::MAX, true, false);
        assert_eq!(hours, u64::MAX);
        spin_step(&mut hours, u64::MAX, false, false);
        assert_eq!(hours, u64::MAX - 1);
    }
}
