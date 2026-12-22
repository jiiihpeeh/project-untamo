use chrono::Local;
use eframe::egui::{self, Color32, Context, RichText, Sense, Stroke, Ui};

use untamo_core::domain::time_to_next_alarm;
use untamo_core::models::{Alarm, CloseTask};

use crate::app::UntamoApp;
use crate::ui::state::{Route, TaskCalc, TaskUi};
use crate::ui::theme::{self, Palette};
use crate::ui::widgets::{self, ButtonSize, ButtonVariant};

impl UntamoApp {
    pub(crate) fn stop_audio(&mut self) {
        self.audio.stop();
        crate::platform::android_clear_alarm_notification();
        self.audio_playing = false;
        self.audio_track.clear();
        self.audio_repeat = false;
    }

    pub(crate) fn play_alarm_tune(&mut self, tune: &str) {
        if let Some(bytes) = self.audio_cache.get(tune).cloned() {
            let volume = self.state.volume.clamp(0.0, 1.0);
            self.audio.play(tune, bytes, volume, true);
            self.audio_playing = true;
            self.audio_track = tune.to_owned();
            self.audio_repeat = true;
        } else {
            self.spawn_audio_fetch(tune.to_owned());
        }
    }

    pub(crate) fn toggle_preview_tune(&mut self, tune: &str) {
        if self.audio_playing && self.audio_track == tune && !self.audio_repeat {
            self.stop_audio();
            return;
        }
        if let Some(bytes) = self.audio_cache.get(tune).cloned() {
            let volume = self.state.volume.clamp(0.0, 1.0);
            self.audio.play(tune, bytes, volume, false);
            self.audio_playing = true;
            self.audio_track = tune.to_owned();
            self.audio_repeat = false;
        } else {
            self.spawn_audio_fetch(tune.to_owned());
        }
    }

    pub(crate) fn start_ringing(&mut self, ctx: &Context, alarm: Alarm) {
        crate::platform::android_show_alarm_over_lock_screen();
        let now = Local::now().timestamp_millis();
        self.scheduled_alarm = None;
        self.ringing_alarm = Some(alarm.id.clone());
        self.ring_started_at = Some(now);
        self.turn_off_toggle = false;
        self.play_press_start = None;
        self.task = TaskUi::default();
        self.redirect(Route::PlayAlarm);
        self.show_desktop_window(ctx);
        self.play_alarm_tune(&alarm.tune);
    }

    pub(crate) fn reset_snooze_for_alarm(&mut self, id: &str) {
        let Some(alarm) = self.state.alarms.iter_mut().find(|alarm| alarm.id == id) else {
            return;
        };
        alarm.snooze = vec![0];
        alarm.fingerprint = self.state.fingerprint.clone();
        alarm.modified = Local::now().timestamp_millis();
        let updated = alarm.clone();
        self.save();
        self.spawn_silent_alarm_update(updated);
    }

    pub(crate) fn snooze_current_alarm(&mut self, _ctx: &Context) {
        let Some(id) = self.ringing_alarm.clone() else {
            return;
        };
        let now = Local::now().timestamp_millis();
        if let Some(alarm) = self.state.alarms.iter_mut().find(|alarm| alarm.id == id) {
            alarm.snooze.retain(|snooze| *snooze > now - 60 * 60 * 1000);
            alarm.snooze.push(now);
            alarm.fingerprint = self.state.fingerprint.clone();
            alarm.modified = now;
            let updated = alarm.clone();
            self.save();
            self.spawn_silent_alarm_update(updated);
        }
        self.stop_audio();
        self.ringing_alarm = None;
        self.ring_started_at = None;
        self.turn_off_toggle = false;
        self.play_press_start = None;
        self.task = TaskUi::default();
        self.redirect(Route::Alarms);
    }

    pub(crate) fn handle_android_alarm_action(
        &mut self,
        ctx: &Context,
        action: crate::platform::AndroidAlarmAction,
    ) {
        use crate::platform::AndroidAlarmActionKind;
        let id = action.alarm_id;
        let ringing = self.ringing_alarm.as_deref() == Some(id.as_str());
        match action.kind {
            AndroidAlarmActionKind::Snooze => {
                if ringing && self.route == Route::PlayAlarm {
                    self.snooze_current_alarm(ctx);
                    return;
                }
                let now = Local::now().timestamp_millis();
                let updated = if let Some(alarm) =
                    self.state.alarms.iter_mut().find(|alarm| alarm.id == id)
                {
                    alarm.snooze.retain(|snooze| *snooze > now - 60 * 60 * 1000);
                    alarm.snooze.push(now);
                    alarm.fingerprint = self.state.fingerprint.clone();
                    alarm.modified = now;
                    Some(alarm.clone())
                } else {
                    None
                };
                self.finish_notification_alarm_action(updated);
            }
            AndroidAlarmActionKind::Stop => {
                if ringing && self.route == Route::PlayAlarm {
                    self.finish_turn_off(ctx);
                    return;
                }
                let now = Local::now().timestamp_millis();
                let updated = if let Some(alarm) =
                    self.state.alarms.iter_mut().find(|alarm| alarm.id == id)
                {
                    alarm.snooze = vec![0];
                    alarm.fingerprint = self.state.fingerprint.clone();
                    alarm.modified = now;
                    Some(alarm.clone())
                } else {
                    None
                };
                self.finish_notification_alarm_action(updated);
            }
        }
    }

    fn finish_notification_alarm_action(&mut self, updated: Option<Alarm>) {
        self.stop_audio();
        self.ringing_alarm = None;
        self.ring_started_at = None;
        self.turn_off_toggle = false;
        self.play_press_start = None;
        self.task = TaskUi::default();
        if self.route == Route::PlayAlarm {
            self.redirect(Route::Alarms);
        }
        if let Some(alarm) = updated {
            self.save();
            self.spawn_silent_alarm_update(alarm);
        }
    }

    pub(crate) fn finish_turn_off(&mut self, _ctx: &Context) {
        crate::platform::android_haptic_feedback();
        if let Some(id) = self.ringing_alarm.clone() {
            self.reset_snooze_for_alarm(&id);
        }
        self.stop_audio();
        self.ringing_alarm = None;
        self.ring_started_at = None;
        self.turn_off_toggle = false;
        self.play_press_start = None;
        self.task = TaskUi::default();
        self.redirect(Route::Alarms);
    }

    fn turn_off_requested(&mut self, ctx: &Context) {
        let Some(alarm) = self
            .ringing_alarm
            .as_ref()
            .and_then(|id| self.state.alarms.iter().find(|alarm| &alarm.id == id))
            .cloned()
        else {
            return;
        };
        let must_solve = self.state.close_task == CloseTask::Force
            || (self.state.close_task == CloseTask::Obey && alarm.close_task);
        if must_solve {
            self.task = TaskUi {
                show: true,
                calc: Some(TaskCalc::generate()),
                input: String::new(),
                status: None,
                solved_until: None,
                press_start: None,
            };
        } else {
            self.finish_turn_off(ctx);
        }
    }

    pub(crate) fn tick_alarm_watcher(&mut self, ctx: &Context) {
        let local_now = Local::now();
        let now = local_now.timestamp_millis();
        let utc_offset = local_now.offset().local_minus_utc();
        let previous_tick = self.last_tick_ms;
        let jumped_backward = previous_tick > 0 && now + 6000 < previous_tick;
        let offset_changed = self
            .last_utc_offset
            .is_some_and(|previous| previous != utc_offset);
        self.last_tick_ms = now;
        self.last_utc_offset = Some(utc_offset);

        // Leaving PlayAlarm by any route should stop ringing and clear task state.
        if self.route != Route::PlayAlarm && self.ringing_alarm.is_some() {
            self.stop_audio();
            self.ringing_alarm = None;
            self.ring_started_at = None;
            self.turn_off_toggle = false;
            self.play_press_start = None;
            self.task = TaskUi::default();
        }

        if self.task.show
            && let Some(solved_until) = self.task.solved_until
            && now >= solved_until
        {
            self.task = TaskUi::default();
            self.finish_turn_off(ctx);
            return;
        }

        if self.route == Route::PlayAlarm && self.ringing_alarm.is_some() {
            if let Some(started) = self.ring_started_at
                && now - started >= 5 * 60 * 1000
                && !self.task.show
            {
                self.snooze_current_alarm(ctx);
            }
            return;
        }

        if self.state.token.is_empty() || self.state.current_device.is_none() {
            self.scheduled_alarm = None;
            return;
        }

        // A backwards clock jump or timezone/DST change invalidates the
        // absolute due timestamp; recompute the next local-time occurrence.
        // Forward jumps (suspend/resume) keep the pending due so an alarm that
        // elapsed while asleep still rings on resume.
        if jumped_backward || offset_changed {
            self.scheduled_alarm = None;
        }

        if let Some((id, due)) = self.scheduled_alarm.clone() {
            let current_device = self.state.current_device.clone();
            let valid_alarm = self
                .state
                .alarms
                .iter()
                .find(|alarm| {
                    alarm.id == id
                        && alarm.active
                        && current_device
                            .as_ref()
                            .is_some_and(|device| alarm.devices.contains(device))
                })
                .cloned();
            match valid_alarm {
                None => self.scheduled_alarm = None,
                Some(alarm) => {
                    if now >= due {
                        self.scheduled_alarm = None;
                        self.start_ringing(ctx, alarm);
                        return;
                    }
                }
            }
        }

        let Some(current_device) = self.state.current_device.clone() else {
            self.scheduled_alarm = None;
            return;
        };
        let mut earliest: Option<(String, i64)> = None;
        for alarm in &self.state.alarms {
            if !alarm.active || !alarm.devices.contains(&current_device) {
                continue;
            }
            let remaining = time_to_next_alarm(alarm);
            if remaining <= 0 {
                continue;
            }
            let due = now + remaining;
            if earliest
                .as_ref()
                .is_none_or(|(_, current_due)| due < *current_due)
            {
                earliest = Some((alarm.id.clone(), due));
            }
        }
        self.scheduled_alarm = earliest;
    }

    pub(crate) fn page_play_alarm(&mut self, ui: &mut Ui, p: &Palette) {
        let Some(alarm) = self
            .ringing_alarm
            .as_ref()
            .and_then(|id| self.state.alarms.iter().find(|alarm| &alarm.id == id))
            .cloned()
        else {
            self.redirect(Route::Alarms);
            return;
        };
        let ctx = ui.ctx().clone();
        let now = Local::now().timestamp_millis();
        let time = ui.input(|input| input.time) as f32;
        let screen = ctx.content_rect();
        let min_dim = screen.width().min(screen.height());

        let animate = crate::app::animations_enabled();
        let clock_scale = if animate {
            1.0 - 0.15 * (0.5 - 0.5 * (time * std::f32::consts::TAU).cos())
        } else {
            1.0
        };
        let clock_rotation = if animate {
            -25.0_f32.to_radians() * (time * std::f32::consts::TAU).sin()
        } else {
            0.0
        };

        ui.vertical_centered(|ui| {
            ui.add_space(18.0);
            let pulse = if animate {
                1.0 - 0.08 * (0.5 - 0.5 * (time * std::f32::consts::TAU / 6.0).cos())
            } else {
                1.0
            };
            let label = format!("{} ({}:{})", alarm.label, alarm.time[0], alarm.time[1]);
            ui.label(
                RichText::new(label)
                    .font(theme::bold_font(42.0 * pulse))
                    .color(p.error)
                    .strong(),
            );
            ui.add_space(10.0);
            ui.label(
                RichText::new("Snooze the Alarm by clicking the clock below")
                    .font(theme::regular_font(18.0))
                    .color(p.base_content),
            );
            ui.add_space(16.0);

            let clock_size = (min_dim * 0.35).clamp(170.0, 300.0);
            let (rect, response) =
                ui.allocate_exact_size(egui::vec2(clock_size, clock_size), Sense::click_and_drag());
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), "Snooze alarm")
            });
            if ui.is_rect_visible(rect) {
                let center = rect.center();
                let outer = clock_size / 2.0 * clock_scale;
                let colors = [
                    Color32::from_rgb(50, 96, 210),
                    Color32::from_rgb(16, 23, 135),
                    Color32::from_rgb(136, 32, 171),
                    Color32::from_rgb(108, 27, 160),
                    Color32::from_rgb(9, 9, 121),
                    Color32::from_rgb(145, 201, 179),
                ];
                for ring in (0..24).rev() {
                    let t = ring as f32 / 23.0;
                    let color_idx = t * (colors.len() - 1) as f32;
                    let low = color_idx.floor() as usize;
                    let high = (low + 1).min(colors.len() - 1);
                    let frac = color_idx - low as f32;
                    let mix = |a: Color32, b: Color32| {
                        Color32::from_rgb(
                            (a.r() as f32 + (b.r() as f32 - a.r() as f32) * frac) as u8,
                            (a.g() as f32 + (b.g() as f32 - a.g() as f32) * frac) as u8,
                            (a.b() as f32 + (b.b() as f32 - a.b() as f32) * frac) as u8,
                        )
                    };
                    let color = mix(colors[low], colors[high]);
                    ui.painter()
                        .circle_filled(center, outer * (1.0 - t * 0.94), color);
                }
                // Analog clock face
                let face_radius = outer * 0.58;
                ui.painter().circle_stroke(
                    center,
                    face_radius,
                    Stroke::new(2.0, Color32::from_white_alpha(210)),
                );
                for tick in 0..12 {
                    let angle = tick as f32 / 12.0 * std::f32::consts::TAU + clock_rotation;
                    let dir = egui::vec2(angle.sin(), -angle.cos());
                    ui.painter().line_segment(
                        [
                            center + dir * face_radius * 0.88,
                            center + dir * face_radius,
                        ],
                        Stroke::new(1.5, Color32::from_white_alpha(190)),
                    );
                }
                let hour_angle = ((alarm.time[0] as f32 % 12.0) + alarm.time[1] as f32 / 60.0)
                    / 12.0
                    * std::f32::consts::TAU
                    + clock_rotation;
                let minute_angle =
                    (alarm.time[1] as f32 / 60.0) * std::f32::consts::TAU + clock_rotation;
                let hour_dir = egui::vec2(hour_angle.sin(), -hour_angle.cos());
                let minute_dir = egui::vec2(minute_angle.sin(), -minute_angle.cos());
                ui.painter().line_segment(
                    [center, center + hour_dir * face_radius * 0.48],
                    Stroke::new(5.0, Color32::WHITE),
                );
                ui.painter().line_segment(
                    [center, center + minute_dir * face_radius * 0.72],
                    Stroke::new(3.0, Color32::WHITE),
                );
                ui.painter()
                    .circle_filled(center, 5.0, Color32::from_rgb(145, 201, 179));
            }

            if response.is_pointer_button_down_on() {
                if self.play_press_start.is_none() {
                    self.play_press_start = Some(now);
                }
            } else if let Some(started) = self.play_press_start.take()
                && now - started >= self.state.snooze_press
            {
                crate::platform::android_haptic_feedback();
                self.snooze_current_alarm(&ctx);
                return;
            }

            ui.add_space(18.0);
            ui.label(
                RichText::new("Turn alarm OFF")
                    .font(theme::semibold_font(16.0))
                    .color(p.base_content),
            );
            let mut off = self.turn_off_toggle;
            if widgets::toggle(ui, p, &mut off, true, "Turn alarm OFF").changed() {
                self.turn_off_toggle = off;
                if off {
                    self.turn_off_requested(&ctx);
                }
            }
        });

        if self.task.show {
            self.show_task_modal(&ctx, p);
        }
    }

    fn show_task_modal(&mut self, ctx: &Context, p: &Palette) {
        let Some(calc) = self.task.calc.clone() else {
            return;
        };
        let now = Local::now().timestamp_millis();
        let _ = widgets::modal_forced(ctx, p, "task-modal", "Solve this", 384.0, 400.0, |ui| {
            ui.add_space(6.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new(calc.expression())
                        .font(theme::bold_font(30.0))
                        .color(p.base_content),
                );
                ui.add_space(10.0);
                let locked = self.task.solved_until.is_some();
                let before = self.task.input.clone();
                ui.add_enabled_ui(!locked, |ui| {
                    widgets::text_input(ui, p, &mut self.task.input, "", false, 150.0, "Answer");
                });
                if before != self.task.input && !locked {
                    let trimmed = self.task.input.trim();
                    if trimmed.is_empty() {
                        self.task.status = None;
                    } else if trimmed.parse::<i32>().ok() == Some(calc.result) {
                        crate::platform::android_haptic_feedback();
                        self.task.status = Some(true);
                        self.task.solved_until = Some(now + 400);
                    } else {
                        self.task.status = Some(false);
                    }
                }
                if let Some(ok) = self.task.status {
                    ui.label(
                        RichText::new(if ok { "Correct" } else { "Wrong" })
                            .font(theme::semibold_font(15.0))
                            .color(if ok { p.success } else { p.error }),
                    );
                } else {
                    ui.add_space(18.0);
                }
                ui.add_space(10.0);
                let response = ui.add_enabled_ui(!locked, |ui| {
                    widgets::button(
                        ui,
                        p,
                        "Brain Freeze - Snooze",
                        ButtonVariant::Primary,
                        ButtonSize::Md,
                    )
                });
                if !locked {
                    if response.inner.is_pointer_button_down_on() {
                        if self.task.press_start.is_none() {
                            self.task.press_start = Some(now);
                        }
                    } else if let Some(started) = self.task.press_start.take()
                        && now - started >= self.state.snooze_press
                    {
                        crate::platform::android_haptic_feedback();
                        self.snooze_current_alarm(ctx);
                    }
                }
            });
        });
    }
}
