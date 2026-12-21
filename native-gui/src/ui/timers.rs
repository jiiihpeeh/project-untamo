use chrono::Local;
use eframe::egui::{self, Align2, Layout, RichText, Sense, Stroke, Ui, vec2};

use untamo_core::domain::{format_countdown, format_stopwatch, lap_split};
use untamo_core::models::{SessionStatus, Timer, TimerKind};

use crate::app::{AppEvent, UntamoApp};
use crate::ui::state::ToastKind;
use crate::ui::theme::{self, Palette};
use crate::ui::widgets::{self, ButtonSize, ButtonVariant};

enum TimerAction {
    Create(Timer),
    Update(Timer),
    Delete(String),
}

fn default_timer_title() -> String {
    format!("Timer {}", Local::now().format("%Y-%m-%d %H:%M"))
}

impl UntamoApp {
    pub(crate) fn spawn_create_timer(&mut self, timer: Timer) {
        let api = self.api.clone();
        let events = self.events.clone();
        self.runtime.spawn(async move {
            let result = api.create_timer(&timer).await;
            events.send(AppEvent::TimerCreated { timer, result });
        });
    }

    pub(crate) fn spawn_update_timer(&mut self, timer: Timer) {
        let api = self.api.clone();
        let events = self.events.clone();
        self.runtime.spawn(async move {
            let result = api.update_timer(&timer).await;
            events.send(AppEvent::TimerUpdated { timer, result });
        });
    }

    pub(crate) fn spawn_delete_timer(&mut self, id: String) {
        let api = self.api.clone();
        let events = self.events.clone();
        self.runtime.spawn(async move {
            let result = api.delete_timer(&id).await;
            events.send(AppEvent::TimerDeleted { id, result });
        });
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
        for timer in finished {
            self.spawn_update_timer(timer.clone());
            let title = if timer.title.trim().is_empty() {
                "Timer".to_owned()
            } else {
                timer.title.clone()
            };
            self.notify(ToastKind::Info, "Timer", format!("{title} finished"));
            if let Some(bytes) = self.audio_cache.get("rooster").cloned() {
                let volume = self.state.volume.clamp(0.0, 1.0);
                self.audio.play("rooster", bytes, volume, false);
                self.audio_playing = true;
                self.audio_track = "rooster".to_owned();
                self.audio_repeat = false;
            }
        }
    }

    pub(crate) fn page_stopwatch(&mut self, ui: &mut Ui, p: &Palette) {
        if self.session != SessionStatus::Valid {
            return;
        }
        let width = ui.available_width().min(720.0);
        let mut action: Option<TimerAction> = None;
        let mut load_timer: Option<Timer> = None;
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 0.0),
            Layout::top_down(egui::Align::Center),
            |ui| {
                ui.set_width(width);
                ui.add_space(8.0);
                widgets::heading(ui, p, "Stopwatch", 22.0);
                ui.add_space(8.0);

                let elapsed = self.stopwatch.elapsed_ms();
                let time_text = format_stopwatch(elapsed);
                let (rect, _) =
                    ui.allocate_exact_size(vec2(width.min(320.0), 190.0), Sense::hover());
                ui.painter().rect_filled(rect, 16.0, p.base_200);
                ui.painter().rect_stroke(
                    rect,
                    16.0,
                    Stroke::new(1.0, p.border()),
                    egui::StrokeKind::Inside,
                );
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    time_text,
                    theme::bold_font(44.0),
                    p.base_content,
                );
                ui.add_space(12.0);

                ui.vertical_centered(|ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if self.stopwatch.running {
                            if widgets::button(ui, p, "Lap", ButtonVariant::Default, ButtonSize::Md)
                                .clicked()
                            {
                                self.stopwatch.lap();
                            }
                            if widgets::button(ui, p, "Stop", ButtonVariant::Error, ButtonSize::Md)
                                .clicked()
                            {
                                self.stopwatch.stop();
                            }
                        } else {
                            let label = if elapsed > 0 || !self.stopwatch.laps.is_empty() {
                                "Resume"
                            } else {
                                "Start"
                            };
                            if widgets::button(ui, p, label, ButtonVariant::Success, ButtonSize::Md)
                                .clicked()
                            {
                                self.stopwatch.start();
                            }
                            if (elapsed > 0 || !self.stopwatch.laps.is_empty())
                                && widgets::button(
                                    ui,
                                    p,
                                    "Reset",
                                    ButtonVariant::Default,
                                    ButtonSize::Md,
                                )
                                .clicked()
                            {
                                self.stopwatch.reset();
                            }
                        }
                    });
                });
                ui.add_space(12.0);

                ui.horizontal(|ui| {
                    let input_width = (width - 110.0).max(140.0);
                    widgets::text_input(
                        ui,
                        p,
                        &mut self.stopwatch.title,
                        &default_timer_title(),
                        false,
                        input_width,
                    );
                    let can_save = !self.stopwatch.running && elapsed > 0;
                    if ui
                        .add_enabled_ui(can_save, |ui| {
                            widgets::button(ui, p, "Save", ButtonVariant::Primary, ButtonSize::Md)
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
                ui.add_space(8.0);
                widgets::divider(ui, p);
                ui.add_space(8.0);

                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("Current Laps")
                            .font(theme::semibold_font(16.0))
                            .color(p.base_content),
                    );
                });
                if self.stopwatch.laps.is_empty() {
                    widgets::hint(ui, p, "Tap Lap while running to record split times.");
                } else {
                    let laps = self.stopwatch.laps.clone();
                    for (index, lap) in laps.iter().enumerate().rev() {
                        let split = lap_split(&laps, index);
                        widgets::card(ui, p, width, |ui| {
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
                        });
                        ui.add_space(4.0);
                    }
                }
                ui.add_space(8.0);
                widgets::divider(ui, p);
                ui.add_space(8.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("Saved Stopwatch Sessions")
                            .font(theme::semibold_font(16.0))
                            .color(p.base_content),
                    );
                });
                let saved: Vec<Timer> = self
                    .state
                    .timers
                    .iter()
                    .filter(|timer| timer.kind == TimerKind::Stopwatch)
                    .cloned()
                    .collect();
                if saved.is_empty() {
                    widgets::hint(ui, p, "No saved stopwatch sessions yet.");
                } else {
                    for timer in saved {
                        let total = timer.laps.last().copied().unwrap_or(0);
                        widgets::card(ui, p, width, |ui| {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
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
                                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                                    if widgets::button(
                                        ui,
                                        p,
                                        "Delete",
                                        ButtonVariant::Error,
                                        ButtonSize::Xs,
                                    )
                                    .clicked()
                                    {
                                        action = Some(TimerAction::Delete(timer.id.clone()));
                                    }
                                    if widgets::button(
                                        ui,
                                        p,
                                        "Load",
                                        ButtonVariant::Default,
                                        ButtonSize::Xs,
                                    )
                                    .clicked()
                                    {
                                        load_timer = Some(timer.clone());
                                    }
                                });
                            });
                        });
                        ui.add_space(4.0);
                    }
                }
            },
        );
        if let Some(timer) = load_timer {
            self.stopwatch.load(&timer);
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
        if self.session != SessionStatus::Valid {
            return;
        }
        let width = ui.available_width().min(720.0);
        let now = Local::now().timestamp_millis();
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
                    ui.label(
                        RichText::new("New Countdown Timer")
                            .font(theme::semibold_font(16.0))
                            .color(p.base_content),
                    );
                    ui.add_space(6.0);
                    widgets::text_input(
                        ui,
                        p,
                        &mut self.timer_editor.title,
                        "Timer title (optional)",
                        false,
                        (width - 40.0).max(140.0),
                    );
                    ui.add_space(8.0);
                    ui.vertical_centered(|ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            spinbox(ui, p, "Hours", &mut self.timer_editor.hours, 99);
                            ui.label(
                                RichText::new(":")
                                    .font(theme::bold_font(22.0))
                                    .color(p.muted_text()),
                            );
                            spinbox(ui, p, "Minutes", &mut self.timer_editor.minutes, 59);
                            ui.label(
                                RichText::new(":")
                                    .font(theme::bold_font(22.0))
                                    .color(p.muted_text()),
                            );
                            spinbox(ui, p, "Seconds", &mut self.timer_editor.seconds, 59);
                        });
                    });
                    ui.add_space(8.0);
                    let duration_ms = self.timer_editor.duration_ms();
                    ui.vertical_centered(|ui| {
                        if ui
                            .add_enabled_ui(duration_ms > 0, |ui| {
                                widgets::button(
                                    ui,
                                    p,
                                    "Start Timer",
                                    ButtonVariant::Success,
                                    ButtonSize::Md,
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
                            let timer = Timer::new_countdown(
                                title,
                                duration_ms,
                                true,
                                Local::now().timestamp_millis(),
                            );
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
                    widgets::card(ui, p, width, |ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(if timer.title.trim().is_empty() {
                                        "Timer"
                                    } else {
                                        timer.title.as_str()
                                    })
                                    .font(theme::semibold_font(15.0))
                                    .color(p.base_content),
                                );
                                ui.label(
                                    RichText::new(if finished {
                                        "Finished".to_owned()
                                    } else if timer.running {
                                        format!("{} remaining", format_countdown(remaining))
                                    } else {
                                        format!("Paused · {}", format_countdown(remaining))
                                    })
                                    .font(theme::bold_font(26.0))
                                    .color(if finished {
                                        p.error
                                    } else {
                                        p.base_content
                                    }),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                                if widgets::button(
                                    ui,
                                    p,
                                    "Delete",
                                    ButtonVariant::Error,
                                    ButtonSize::Xs,
                                )
                                .clicked()
                                {
                                    action = Some(TimerAction::Delete(timer.id.clone()));
                                }
                                if widgets::button(
                                    ui,
                                    p,
                                    "Reset",
                                    ButtonVariant::Default,
                                    ButtonSize::Xs,
                                )
                                .clicked()
                                {
                                    let mut next = timer.clone();
                                    next.reset_at(now);
                                    action = Some(TimerAction::Update(next));
                                }
                                if timer.running {
                                    if widgets::button(
                                        ui,
                                        p,
                                        "Pause",
                                        ButtonVariant::Default,
                                        ButtonSize::Xs,
                                    )
                                    .clicked()
                                    {
                                        let mut next = timer.clone();
                                        next.pause_at(now);
                                        action = Some(TimerAction::Update(next));
                                    }
                                } else if remaining > 0
                                    && widgets::button(
                                        ui,
                                        p,
                                        "Resume",
                                        ButtonVariant::Success,
                                        ButtonSize::Xs,
                                    )
                                    .clicked()
                                {
                                    let mut next = timer.clone();
                                    next.resume_at(now);
                                    action = Some(TimerAction::Update(next));
                                }
                            });
                        });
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
                    ui.add_space(6.0);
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

fn spinbox(ui: &mut Ui, p: &Palette, label: &str, value: &mut u64, max: u64) {
    ui.vertical_centered(|ui| {
        if widgets::button(ui, p, "+", ButtonVariant::Default, ButtonSize::Xs).clicked() {
            *value = (*value + 1).min(max);
        }
        ui.label(
            RichText::new(format!("{:02}", *value))
                .font(theme::semibold_font(22.0))
                .color(p.base_content),
        );
        if widgets::button(ui, p, "-", ButtonVariant::Default, ButtonSize::Xs).clicked() {
            *value = value.saturating_sub(1);
        }
        ui.label(
            RichText::new(label)
                .font(theme::regular_font(11.0))
                .color(p.muted_text()),
        );
    });
}
