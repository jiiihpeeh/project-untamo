use std::time::Duration;

use chrono::Local;
use eframe::egui::{self, Color32, Context, Margin, RichText, ScrollArea, Ui};
use untamo_core::models::SessionStatus;

use crate::app::UntamoApp;
use crate::ui::state::Route;
use crate::ui::theme::{self, Palette};

impl UntamoApp {
    fn draw_page(&mut self, ui: &mut Ui, p: &Palette) {
        match self.route {
            Route::Login => self.page_login(ui, p),
            Route::Register => self.page_register(ui, p),
            Route::Welcome => self.page_welcome(ui, p),
            Route::Alarms => self.page_alarms(ui, p),
            Route::Stopwatch => self.page_stopwatch(ui, p),
            Route::Timers => self.page_timers(ui, p),
            Route::Activate => self.page_activate(ui, p),
            Route::ResetPassword => self.page_reset_password(ui, p),
            Route::Clueless => {
                ui.label(
                    RichText::new("We have no idea how you ended up here. Just click any of the links above.. or not.")
                        .font(theme::regular_font(16.0))
                        .color(p.base_content),
                );
            }
            Route::Admin => self.page_admin(ui, p),
            Route::Owner => self.page_owner(ui, p),
            Route::PlayAlarm => self.page_play_alarm(ui, p),
        }
    }

    fn draw_overlays(&mut self, ctx: &Context, p: &Palette) {
        self.show_alarm_pop(ctx, p);
        self.show_timer_finished_pop(ctx, p);
        self.show_admin_pop(ctx, p);
        self.show_settings_modal(ctx, p);
        self.show_color_modal(ctx, p);
        self.show_user_menu_modal(ctx, p);
        self.show_guest_login_confirm_modal(ctx, p);
        self.show_profile_modal(ctx, p);
        self.show_server_modal(ctx, p);
        self.show_about_modal(ctx, p);
        self.show_logout_modal(ctx, p);
        self.show_clear_settings_modal(ctx, p);
        self.show_change_colors_modal(ctx, p);
        self.show_admin_login_modal(ctx, p);
        self.show_device_menu_modal(ctx, p);
        self.show_add_device_modal(ctx, p);
        self.show_edit_device_modal(ctx, p);
        self.show_delete_device_modal(ctx, p);
        self.show_qr_pairing_modal(ctx, p);
        self.show_qr_login_modal(ctx, p);
        self.show_timer_picker_modal(ctx, p);
        self.show_emoji_picker_modal(ctx, p);
    }
    pub(crate) fn draw(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let p = self.palette(&ctx);

        // Backspace/Escape navigation when no modal handles it
        if ctx.input(|i| i.key_pressed(egui::Key::Escape))
            && !self.any_modal_open()
            && !self.go_back()
            && self.route == Route::Login
        {
            // nothing
        }

        // Background
        let screen = ui.max_rect();
        ui.painter().rect_filled(screen, 0.0, p.base_100);

        let insets = crate::platform::system_insets();
        let inset = |value: f32| value.max(0.0).round().clamp(0.0, 120.0) as i8;
        let safe_top = insets.top.max(0.0);
        let safe_bottom = insets.bottom.max(insets.ime).max(0.0);
        let safe_left = insets.left.max(0.0);
        let safe_right = insets.right.max(0.0);
        let nav_height = self.state.height.max(32) as f32;
        let nav_frame = egui::Frame::new().fill(Color32::TRANSPARENT);
        if self.state.nav_bar_top {
            egui::Panel::top("navbar")
                .exact_size(nav_height + safe_top)
                .frame(nav_frame)
                .show(ui, |ui| self.draw_navbar(ui, &p));
        } else {
            egui::Panel::bottom("navbar")
                .exact_size(nav_height + safe_bottom)
                .frame(nav_frame)
                .show(ui, |ui| self.draw_navbar(ui, &p));
        }

        let content_margin = if self.state.nav_bar_top {
            Margin {
                left: inset(16.0 + safe_left),
                right: inset(16.0 + safe_right),
                top: inset(16.0),
                bottom: inset(16.0 + safe_bottom),
            }
        } else {
            Margin {
                left: inset(16.0 + safe_left),
                right: inset(16.0 + safe_right),
                top: inset(16.0 + safe_top),
                bottom: inset(16.0),
            }
        };
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(p.base_100)
                    .inner_margin(content_margin),
            )
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .id_salt("page_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        self.draw_page(ui, &p);
                    });
            });

        // Navigation redirects
        if !matches!(
            self.session,
            SessionStatus::Valid | SessionStatus::Activate | SessionStatus::Guest
        ) && self.route == Route::Alarms
        {
            self.redirect(Route::Login);
        }

        self.draw_overlays(&ctx, &p);
        self.draw_toasts(&ctx, &p);

        let anim_time = ui.input(|input| input.time) as f32;
        if self.logo_anim_until.is_some_and(|until| anim_time < until) {
            ctx.request_repaint_after(Duration::from_millis(16));
        } else if self.logo_anim_until.is_some() {
            self.logo_anim_until = None;
            self.logo_anim_start = None;
        }
        if self.route == Route::PlayAlarm
            || self.task.show
            || self.any_modal_open()
            || self.timer_running()
        {
            ctx.request_repaint_after(Duration::from_millis(33));
        } else if !self.toasts.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(100));
        } else if matches!(
            self.session,
            SessionStatus::Valid | SessionStatus::Activate | SessionStatus::Guest
        ) {
            let now_ms = Local::now().timestamp_millis();
            let until_minute = (60_000 - now_ms.rem_euclid(60_000)).max(25) as u64;
            let mut repaint_ms = 1000.min(until_minute);
            if let Some((_, due)) = self.scheduled_alarm {
                let remaining = (due - now_ms).max(0) as u64;
                repaint_ms = repaint_ms.min(remaining.max(25));
            }
            ctx.request_repaint_after(Duration::from_millis(repaint_ms));
        } else {
            // Keep the toolbar clock hands in sync with local time even on
            // signed-out screens (login/register/activation).
            let now_ms = Local::now().timestamp_millis();
            let until_minute = (60_000 - now_ms.rem_euclid(60_000)).max(25) as u64;
            ctx.request_repaint_after(Duration::from_millis(until_minute));
        }
    }
}

pub(crate) fn animations_enabled() -> bool {
    !matches!(
        std::env::var("UNTAMO_REDUCED_MOTION").as_deref(),
        Ok("1" | "true" | "TRUE" | "yes" | "on")
    )
}
