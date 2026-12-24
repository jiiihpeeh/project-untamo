use chrono::Local;
#[cfg(not(test))]
use chrono::Timelike;
use eframe::egui::{self, Align2, Color32, Layout, Ui};
use untamo_core::models::SessionStatus;

use crate::app::UntamoApp;
use crate::ui::shell::animations_enabled;
use crate::ui::state::Route;
use crate::ui::theme::{self, Palette};
use crate::ui::widgets;

impl UntamoApp {
    pub(crate) fn draw_navbar(&mut self, ui: &mut Ui, p: &Palette) {
        let height = self.state.height.max(32) as f32;
        let rect = ui.max_rect();
        paint_navbar_gradient(ui.painter(), rect);
        self.alarm_link_rect = None;

        let insets = crate::platform::system_insets();
        let nav_top_pad = if self.state.nav_bar_top {
            insets.top.max(0.0)
        } else {
            0.0
        };
        let nav_bottom_pad = if self.state.nav_bar_top {
            0.0
        } else {
            insets.bottom.max(insets.ime).max(0.0)
        };
        let content_rect = egui::Rect::from_min_max(
            egui::pos2(
                rect.left() + 8.0 + insets.left.max(0.0),
                rect.top() + nav_top_pad,
            ),
            egui::pos2(
                rect.right() - 8.0 - insets.right.max(0.0),
                rect.bottom() - nav_bottom_pad,
            ),
        );
        let viewport = ui.ctx().viewport_rect();
        let is_mobile = crate::platform::push_supported() || viewport.width() < 600.0;
        let show_brand = !is_mobile || viewport.width() > viewport.height();
        let now_time = ui.input(|input| input.time) as f32;

        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(content_rect)
                .layout(Layout::left_to_right(egui::Align::Center)),
            |ui| {
                // Brand button (narrow clock logo + optional "Untamo" label).
                let logo_height = height * 0.9;
                // The logo SVG's viewBox is 222.62 x 303.61; keep its natural
                // aspect ratio instead of stretching it into a square.
                let logo_width = logo_height * (222.62 / 303.61);
                let brand_galley = ui.painter().layout_no_wrap(
                    "Untamo".to_owned(),
                    theme::bold_font(16.0),
                    p.base_content,
                );
                let brand_gap = 8.0;
                let brand_pad_x = 8.0;
                let brand_border = 1.0;
                let brand_content_w = logo_width
                    + if show_brand {
                        brand_gap + brand_galley.size().x
                    } else {
                        0.0
                    };
                let brand_width = brand_content_w + (brand_pad_x + brand_border) * 2.0;
                let (brand_rect, brand_resp) = ui.allocate_exact_size(
                    egui::vec2(brand_width, content_rect.height()),
                    egui::Sense::click(),
                );
                brand_resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), "Open settings")
                });
                let motion = animations_enabled();
                if brand_resp.hovered() && motion {
                    if self.logo_anim_start.is_none()
                        || self.logo_anim_until.is_none_or(|until| now_time >= until)
                    {
                        self.logo_anim_start = Some(now_time);
                    }
                    self.logo_anim_until = Some(now_time + 2.0);
                }
                let animate = motion
                    && self.logo_anim_start.is_some()
                    && self.logo_anim_until.is_some_and(|until| now_time < until);
                let elapsed = if animate {
                    now_time - self.logo_anim_start.unwrap_or(now_time)
                } else {
                    0.0
                };
                let logo_center = egui::pos2(
                    brand_rect.left() + brand_border + brand_pad_x + logo_width / 2.0,
                    brand_rect.center().y,
                );
                let logo_rect =
                    egui::Rect::from_center_size(logo_center, egui::vec2(logo_width, logo_height));
                if ui.is_rect_visible(logo_rect) {
                    crate::ui::alarm_clock::paint(
                        ui.ctx(),
                        ui.painter(),
                        logo_rect,
                        crate::ui::alarm_clock::ClockSlot::Header,
                        if animate {
                            crate::ui::alarm_clock::ClockMode::Hello
                        } else {
                            crate::ui::alarm_clock::ClockMode::Idle
                        },
                        elapsed,
                        Some(toolbar_clock_time()),
                        None,
                        None,
                    );
                }
                if show_brand {
                    let text_x =
                        brand_rect.left() + brand_border + brand_pad_x + logo_width + brand_gap;
                    let text_pos =
                        egui::pos2(text_x, brand_rect.center().y - brand_galley.size().y / 2.0);
                    ui.painter().galley(text_pos, brand_galley, p.base_content);
                }
                if brand_resp.clicked() {
                    self.settings.show = !self.settings.show;
                    if motion {
                        self.logo_anim_start = Some(now_time);
                        self.logo_anim_until = Some(now_time + 2.0);
                    }
                }
                if brand_resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }

                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let pointing_icon = if self.state.nav_bar_top {
                        crate::ui::icons::Icon::ChevronDown
                    } else {
                        crate::ui::icons::Icon::ChevronUp
                    };

                    // Avatar sits at the far right (with an extra 4px left
                    // margin, matching `ml-1` on the reference avatar).
                    if self.session == SessionStatus::Valid
                        || self.session == SessionStatus::Activate
                    {
                        let initials = self.state.user.initials();
                        let avatar_size = if height < 30.0 {
                            18.0
                        } else if height < 35.0 {
                            24.0
                        } else if height < 51.0 {
                            32.0
                        } else if height < 68.0 {
                            40.0
                        } else {
                            48.0
                        };
                        let (avatar_rect, avatar_resp) = ui.allocate_exact_size(
                            egui::vec2(avatar_size, avatar_size),
                            egui::Sense::click(),
                        );
                        avatar_resp.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::Role::Button,
                                ui.is_enabled(),
                                "User menu",
                            )
                        });
                        ui.painter().circle_filled(
                            avatar_rect.center(),
                            avatar_size / 2.0,
                            p.primary,
                        );
                        ui.painter().text(
                            avatar_rect.center(),
                            Align2::CENTER_CENTER,
                            initials,
                            theme::bold_font(avatar_size * 0.4),
                            p.primary_content,
                        );
                        if avatar_resp.clicked() {
                            self.user_menu.show = !self.user_menu.show;
                        }
                        if avatar_resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        ui.add_space(4.0);
                    } else if self.session == SessionStatus::Guest {
                        let avatar_size = if height < 30.0 {
                            18.0
                        } else if height < 35.0 {
                            24.0
                        } else if height < 51.0 {
                            32.0
                        } else if height < 68.0 {
                            40.0
                        } else {
                            48.0
                        };
                        let (avatar_rect, avatar_resp) = ui.allocate_exact_size(
                            egui::vec2(avatar_size, avatar_size),
                            egui::Sense::click(),
                        );
                        avatar_resp.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::Role::Button,
                                ui.is_enabled(),
                                "Guest menu",
                            )
                        });
                        let painter = ui.painter();
                        painter.circle_filled(avatar_rect.center(), avatar_size / 2.0, p.base_300);
                        painter.circle_stroke(
                            avatar_rect.center(),
                            avatar_size / 2.0 - 0.5,
                            egui::Stroke::new(1.5, p.muted_text()),
                        );
                        let icon_rect = egui::Rect::from_center_size(
                            avatar_rect.center(),
                            egui::Vec2::splat(avatar_size * 0.58),
                        );
                        crate::ui::icons::paint(
                            ui.painter(),
                            ui.ctx(),
                            icon_rect,
                            crate::ui::icons::Icon::Smile,
                            p.base_content,
                        );
                        if avatar_resp.clicked() {
                            self.user_menu.show = !self.user_menu.show;
                        }
                        if avatar_resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        ui.add_space(4.0);
                    }

                    if self.session == SessionStatus::Valid
                        && self.admin.time > Local::now().timestamp_millis()
                    {
                        let remaining =
                            (self.admin.time - Local::now().timestamp_millis()).max(0) / 1000;
                        let label = format!("Admin ({:02}:{:02})", remaining / 60, remaining % 60);
                        let resp =
                            widgets::nav_link(ui, p, &label, p.error, &[(pointing_icon, 2.0)]);
                        if resp.clicked() {
                            if self.route == Route::Admin {
                                self.admin.show_pop = !self.admin.show_pop;
                            } else {
                                self.navigate(Route::Admin);
                            }
                        }
                    }

                    match self.session {
                        SessionStatus::Valid => {
                            if widgets::nav_link(ui, p, "Devices", p.base_content, &[]).clicked() {
                                self.show_device_menu = !self.show_device_menu;
                            }
                            if widgets::nav_link(ui, p, "Timers", p.base_content, &[]).clicked() {
                                self.navigate(Route::Timers);
                            }
                            if widgets::nav_link(ui, p, "Stopwatch", p.base_content, &[]).clicked()
                            {
                                self.navigate(Route::Stopwatch);
                            }
                            let mut trailing = Vec::new();
                            if self.audio_playing {
                                trailing.push((crate::ui::icons::Icon::Play, 4.0));
                            }
                            if self.route == Route::Alarms {
                                trailing.push((pointing_icon, 2.0));
                            }
                            let alarm_link =
                                widgets::nav_link(ui, p, "Alarms", p.base_content, &trailing);
                            self.alarm_link_rect = Some(alarm_link.rect);
                            if alarm_link.clicked() {
                                if self.route == Route::Alarms {
                                    self.alarm_pop = !self.alarm_pop;
                                } else {
                                    self.navigate(Route::Alarms);
                                }
                            }
                        }
                        SessionStatus::Guest => {
                            if widgets::nav_link(ui, p, "Timers", p.base_content, &[]).clicked() {
                                self.navigate(Route::Timers);
                            }
                            if widgets::nav_link(ui, p, "Stopwatch", p.base_content, &[]).clicked()
                            {
                                self.navigate(Route::Stopwatch);
                            }
                            let mut trailing = Vec::new();
                            if self.audio_playing {
                                trailing.push((crate::ui::icons::Icon::Play, 4.0));
                            }
                            if self.route == Route::Alarms {
                                trailing.push((pointing_icon, 2.0));
                            }
                            let alarm_link =
                                widgets::nav_link(ui, p, "Alarms", p.base_content, &trailing);
                            self.alarm_link_rect = Some(alarm_link.rect);
                            if alarm_link.clicked() {
                                if self.route == Route::Alarms {
                                    self.alarm_pop = !self.alarm_pop;
                                } else {
                                    self.navigate(Route::Alarms);
                                }
                            }
                        }
                        SessionStatus::Activate => {}
                        _ => {
                            if widgets::nav_link(ui, p, "About", p.base_content, &[]).clicked() {
                                self.user_menu.show_about = true;
                            }
                            let server_label = if crate::platform::push_supported() {
                                "Server"
                            } else {
                                "Server Location"
                            };
                            if widgets::nav_link(ui, p, server_label, p.base_content, &[]).clicked()
                            {
                                self.server.address = self.state.address.clone();
                                self.show_server = true;
                            }
                            if self.route == Route::Login {
                                if widgets::nav_link(ui, p, "Register", p.base_content, &[])
                                    .clicked()
                                {
                                    self.redirect(Route::Register);
                                }
                            } else if widgets::nav_link(ui, p, "LogIn", p.base_content, &[])
                                .clicked()
                            {
                                self.redirect(Route::Login);
                            }
                        }
                    }
                });
            },
        );
    }
}

/// Paints the navbar's radial blue wash. The CSS reference is
/// `radial-gradient(circle, rgba(52,124,228,0.57) 50%, rgba(157,182,225,0) 100%)`
/// (interpolated premultiplied, so the un-premultiplied color stays constant
/// while alpha fades to zero at the farthest corner).
pub(super) fn paint_navbar_gradient(painter: &egui::Painter, rect: egui::Rect) {
    use egui::epaint::Mesh;
    let w = rect.width();
    let h = rect.height();
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let center = rect.center();
    let radius = ((w * 0.5).powi(2) + (h * 0.5).powi(2)).sqrt().max(1.0);
    let color_at = |pos: egui::Pos2| -> Color32 {
        let dist = pos.distance(center) / radius;
        let mut alpha = 0.570_448_3_f32;
        if dist > 0.5 {
            alpha *= ((1.0 - dist) / 0.5).clamp(0.0, 1.0);
        }
        Color32::from_rgba_unmultiplied(52, 124, 228, (alpha * 255.0).round() as u8)
    };
    let cols = ((w / 10.0).ceil() as usize).clamp(16, 128);
    let rows = 4usize;
    let mut mesh = Mesh::default();
    for row in 0..=rows {
        let y = rect.top() + h * row as f32 / rows as f32;
        for col in 0..=cols {
            let x = rect.left() + w * col as f32 / cols as f32;
            let pos = egui::pos2(x, y);
            mesh.colored_vertex(pos, color_at(pos));
        }
    }
    let stride = (cols + 1) as u32;
    for row in 0..rows as u32 {
        for col in 0..cols as u32 {
            let tl = row * stride + col;
            let tr = tl + 1;
            let bl = tl + stride;
            let br = bl + 1;
            mesh.add_triangle(tl, bl, tr);
            mesh.add_triangle(tr, bl, br);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Local wall-clock hour/minute shown by the toolbar logo's hands.
/// Unit tests pin 12:00 so snapshot goldens stay time-independent.
pub(super) fn toolbar_clock_time() -> (u8, u8) {
    #[cfg(test)]
    {
        (12, 0)
    }
    #[cfg(not(test))]
    {
        let now = Local::now();
        (now.hour() as u8, now.minute() as u8)
    }
}
