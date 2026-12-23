//! Standalone test window that only shows the cartoon alarm clock rig.
//!
//! Launch with `untamo --clock-test` (or `cargo run -- --clock-test` from
//! `native-gui/`). Keys `1`/`2`/`3` select Idle/Ring/Hello, `T` opens the
//! Set Time picker, and clicking the clock replays the one-shot Hello
//! animation.

use std::time::Duration;

use eframe::egui::{self, Color32, CursorIcon, Key, RichText, Sense};
use untamo_core::domain::random_ring_start_angles;

use crate::ui::alarm_clock::{self, ClockMode, ClockSlot};
use crate::ui::theme::Palette;
use crate::ui::time_picker::set_time_modal;

const BACKGROUND: Color32 = Color32::from_rgb(16, 19, 26);
const TEXT: Color32 = Color32::from_rgb(232, 237, 245);
const MUTED: Color32 = Color32::from_rgb(174, 187, 211);

pub fn run() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Untamo - alarm clock animation test")
            .with_app_id("untamo-clock-test")
            .with_inner_size([560.0, 720.0])
            .with_min_inner_size([420.0, 500.0]),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native(
        "Untamo clock test",
        options,
        Box::new(|cc| {
            crate::ui::theme::install_fonts(&cc.egui_ctx);
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            Ok(Box::new(ClockTestApp::new()))
        }),
    )
}

struct ClockTestApp {
    mode: ClockMode,
    started_at: f64,
    alarm_time: [u8; 2],
    ring_start: (f32, f32),
    time_modal_open: bool,
    picker_hours: f32,
    picker_minutes: f32,
}

impl ClockTestApp {
    fn new() -> Self {
        Self {
            mode: ClockMode::Ring,
            started_at: 0.0,
            alarm_time: [12, 0],
            ring_start: random_ring_start_angles(alarm_clock::local_hand_angles()),
            time_modal_open: false,
            picker_hours: 12.0,
            picker_minutes: 0.0,
        }
    }

    fn open_time_picker(&mut self) {
        self.picker_hours = self.alarm_time[0] as f32;
        self.picker_minutes = self.alarm_time[1] as f32;
        self.time_modal_open = true;
    }

    fn set_mode(&mut self, mode: ClockMode, now: f64) {
        if mode == ClockMode::Ring {
            self.ring_start = random_ring_start_angles(alarm_clock::local_hand_angles());
        }
        self.mode = mode;
        self.started_at = now;
    }

    fn elapsed(&self, now: f64) -> f32 {
        match self.mode {
            ClockMode::Idle => 0.0,
            _ => (now - self.started_at).max(0.0) as f32,
        }
    }
}

impl eframe::App for ClockTestApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|input| input.time);
        if self.mode == ClockMode::Hello
            && now - self.started_at >= alarm_clock::HELLO_PERIOD as f64
        {
            self.set_mode(ClockMode::Idle, now);
        }

        let mut requested = None;
        let mut open_time_picker = false;
        if !self.time_modal_open {
            ctx.input(|input| {
                if input.key_pressed(Key::Num1) {
                    requested = Some(ClockMode::Idle);
                } else if input.key_pressed(Key::Num2) {
                    requested = Some(ClockMode::Ring);
                } else if input.key_pressed(Key::Num3) {
                    requested = Some(ClockMode::Hello);
                } else if input.key_pressed(Key::T) {
                    open_time_picker = true;
                }
            });
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(BACKGROUND))
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new("Alarm clock animation test")
                            .size(20.0)
                            .strong()
                            .color(TEXT),
                    );
                    ui.add_space(6.0);

                    const MODE_BUTTON_SIZE: egui::Vec2 = egui::vec2(84.0, 24.0);
                    const TIME_BUTTON_SIZE: egui::Vec2 = egui::vec2(112.0, 24.0);
                    let row_size = egui::vec2(
                        MODE_BUTTON_SIZE.x * 3.0 + TIME_BUTTON_SIZE.x + 8.0 * 3.0,
                        MODE_BUTTON_SIZE.y,
                    );
                    ui.allocate_ui_with_layout(
                        row_size,
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            for (mode, label) in [
                                (ClockMode::Idle, "Idle (1)"),
                                (ClockMode::Ring, "Ring (2)"),
                                (ClockMode::Hello, "Hello (3)"),
                            ] {
                                let button =
                                    egui::Button::new(label).selected(self.mode == mode);
                                if ui.add_sized(MODE_BUTTON_SIZE, button).clicked() {
                                    requested = Some(mode);
                                }
                            }
                            if ui
                                .add_sized(TIME_BUTTON_SIZE, egui::Button::new("Set Time… (T)"))
                                .clicked()
                            {
                                open_time_picker = true;
                            }
                        },
                    );
                    ui.add_space(8.0);

                    let side = (ui.available_width().min(ui.available_height() - 40.0))
                        .clamp(160.0, 520.0);
                    let (rect, response) =
                        ui.allocate_exact_size(egui::vec2(side, side), Sense::click());
                    if response.clicked() {
                        requested = Some(ClockMode::Hello);
                    }
                    if response.hovered() {
                        ctx.set_cursor_icon(CursorIcon::PointingHand);
                    }
                    if ui.is_rect_visible(rect) {
                        alarm_clock::paint(
                            &ctx,
                            ui.painter(),
                            rect,
                            ClockSlot::Ringing,
                            self.mode,
                            self.elapsed(now),
                            Some((self.alarm_time[0], self.alarm_time[1])),
                            Some(alarm_clock::local_hand_angles()),
                            Some(self.ring_start),
                        );
                    }

                    ui.add_space(8.0);
                    let mode_text = match self.mode {
                        ClockMode::Idle => "Idle - rest pose",
                        ClockMode::Ring => "Ring - 0.9 s loop, random start",
                        ClockMode::Hello => "Hello - 2 s one-shot",
                    };
                    let motion_note = if crate::app::animations_enabled() {
                        ""
                    } else {
                        " - reduced motion enabled"
                    };
                    let hands = if self.mode == ClockMode::Ring {
                        "hands settle over 15 s".to_owned()
                    } else {
                        format!("hands {:02}:{:02}", self.alarm_time[0], self.alarm_time[1])
                    };
                    ui.label(
                        RichText::new(format!("{mode_text}{motion_note} - {hands}"))
                            .color(TEXT),
                    );
                    ui.label(
                        RichText::new(
                            "Keys: 1 Idle / 2 Ring / 3 Hello / T Set Time - click the clock to replay Hello",
                        )
                        .size(12.0)
                        .color(MUTED),
                    );
                });
            });

        if let Some(mode) = requested {
            self.set_mode(mode, now);
        }
        if open_time_picker {
            self.open_time_picker();
        }
        if self.time_modal_open {
            let palette = Palette::new(false);
            if let Some(accepted) = set_time_modal(
                &ctx,
                &palette,
                true,
                &mut self.picker_hours,
                &mut self.picker_minutes,
            ) {
                if accepted {
                    let hour = (self.picker_hours.floor() as i64).clamp(0, 23) as u8;
                    let minute = (self.picker_minutes.floor() as i64).clamp(0, 59) as u8;
                    self.alarm_time = [hour, minute];
                }
                self.time_modal_open = false;
            }
            ctx.request_repaint_after(Duration::from_millis(33));
        }
        if self.mode != ClockMode::Idle {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }
}
