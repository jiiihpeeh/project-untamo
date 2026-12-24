use std::collections::HashMap;

use chrono::{DateTime, Local};
use eframe::egui::{self, Color32, Context, RichText, Sense, Ui};

use untamo_core::domain::{
    ALARM_CATCH_UP_MS, next_alarm_due_ms, next_alarm_timestamp_at, random_ring_start_angles,
};
use untamo_core::models::{Alarm, CloseTask};

use crate::app::UntamoApp;
use crate::ui::state::{Route, TaskCalc, TaskUi};
use crate::ui::theme::{self, Palette};
use crate::ui::widgets::{self, ButtonSize, ButtonVariant};

fn next_scheduled_ui_alarm(
    alarms: &[Alarm],
    current_device: &str,
    now: DateTime<Local>,
    last_rung: &HashMap<String, i64>,
) -> Option<(String, i64)> {
    let mut earliest: Option<(String, i64)> = None;
    for alarm in alarms {
        if !alarm.active || !alarm.devices.iter().any(|device| device == current_device) {
            continue;
        }
        let due = next_alarm_due_ms(alarm, now, ALARM_CATCH_UP_MS)
            .filter(|due| last_rung.get(&alarm.id) != Some(due))
            .or_else(|| next_alarm_timestamp_at(alarm, now));
        let Some(due) = due else {
            continue;
        };
        if earliest
            .as_ref()
            .is_none_or(|(_, current_due)| due < *current_due)
        {
            earliest = Some((alarm.id.clone(), due));
        }
    }
    earliest
}

impl UntamoApp {
    pub(crate) fn stop_audio(&mut self) {
        self.audio.stop();
        crate::platform::android_clear_alarm_notification();
        self.audio_playing = false;
        self.audio_track.clear();
        self.audio_repeat = false;
    }

    pub(crate) fn play_alarm_tune(&mut self, tune: &str) {
        if let Some(bytes) = self.cached_audio(tune) {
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
        if let Some(bytes) = self.cached_audio(tune) {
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
        let local_now = Local::now();
        let now = local_now.timestamp_millis();
        let due = next_alarm_due_ms(&alarm, local_now, ALARM_CATCH_UP_MS).unwrap_or(now);
        self.last_rung_alarms.insert(alarm.id.clone(), due);
        tracing::info!(
            target: "untamo_reliability",
            event = "alarm_fired",
            platform = "desktop",
            wake_source = "watcher",
            lateness_ms = now.saturating_sub(due),
            "alarm ringing"
        );
        self.scheduled_alarm = None;
        self.ringing_alarm = Some(alarm.id.clone());
        self.ring_started_at = Some(now);
        self.ring_start_angles = Some(random_ring_start_angles(
            crate::ui::alarm_clock::local_hand_angles(),
        ));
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
        self.ring_start_angles = None;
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
        self.ring_start_angles = None;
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
        self.ring_start_angles = None;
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
            self.ring_start_angles = None;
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

        if (self.state.token.is_empty() && !self.state.guest)
            || self.state.current_device.is_none()
        {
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
                        && alarm.modified < due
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
        self.scheduled_alarm = next_scheduled_ui_alarm(
            &self.state.alarms,
            &current_device,
            local_now,
            &self.last_rung_alarms,
        );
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
            1.0 - 0.10 * (0.5 - 0.5 * (time * std::f32::consts::TAU).cos())
        } else {
            1.0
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
                // Cartoon SVG clock, fitted inside the button's circular face.
                let clock_side = clock_size * 0.80;
                let clock_rect = egui::Rect::from_center_size(
                    center,
                    egui::vec2(clock_side, clock_side),
                );
                let ring_elapsed = self
                    .ring_started_at
                    .map(|start| (now - start).max(0) as f32 / 1000.0)
                    .unwrap_or(time);
                let wall_angles = if cfg!(test) {
                    None
                } else {
                    Some(crate::ui::alarm_clock::local_hand_angles())
                };
                crate::ui::alarm_clock::paint(
                    &ctx,
                    ui.painter(),
                    clock_rect,
                    crate::ui::alarm_clock::ClockSlot::Ringing,
                    if animate {
                        crate::ui::alarm_clock::ClockMode::Ring
                    } else {
                        crate::ui::alarm_clock::ClockMode::Idle
                    },
                    ring_elapsed,
                    Some((alarm.time[0], alarm.time[1])),
                    wall_angles,
                    self.ring_start_angles,
                );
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

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use untamo_core::models::AlarmCases;

    use super::*;

    #[test]
    fn watcher_selects_recent_missed_alarm_until_rung_is_tracked() {
        let now = Local
            .with_ymd_and_hms(2026, 7, 15, 8, 0, 30)
            .single()
            .expect("local test time");
        let target = Local
            .with_ymd_and_hms(2026, 7, 15, 8, 0, 0)
            .single()
            .expect("local target")
            .timestamp_millis();
        let alarm = Alarm {
            id: "daily".to_owned(),
            occurrence: AlarmCases::Daily,
            time: [8, 0],
            devices: vec!["dev-1".to_owned()],
            snooze: vec![0],
            active: true,
            ..Default::default()
        };
        let mut rung = HashMap::new();
        let selected =
            next_scheduled_ui_alarm(std::slice::from_ref(&alarm), "dev-1", now, &rung)
                .expect("due catch-up alarm");
        assert_eq!(selected, ("daily".to_owned(), target));

        rung.insert("daily".to_owned(), target);
        let next = next_scheduled_ui_alarm(std::slice::from_ref(&alarm), "dev-1", now, &rung)
            .expect("next future alarm");
        assert_eq!(next.0, "daily");
        assert!(next.1 > target + 60_000);
    }

    #[test]
    fn watcher_skips_occurrence_superseded_by_edit() {
        let now = Local
            .with_ymd_and_hms(2026, 7, 15, 8, 0, 30)
            .single()
            .expect("local test time");
        let alarm = Alarm {
            id: "daily".to_owned(),
            occurrence: AlarmCases::Daily,
            time: [8, 0],
            devices: vec!["dev-1".to_owned()],
            snooze: vec![0],
            active: true,
            modified: now.timestamp_millis() - 10_000,
            ..Default::default()
        };
        let selected = next_scheduled_ui_alarm(&[alarm], "dev-1", now, &HashMap::new())
            .expect("next future alarm");
        assert!(selected.1 > now.timestamp_millis() + 60_000);
    }
}
