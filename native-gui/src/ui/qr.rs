use chrono::Local;
use eframe::egui::{self, Align2, Context, RichText, TextureHandle, TextureOptions, Vec2};

use crate::app::{AppEvent, UntamoApp};
#[cfg(not(target_os = "android"))]
use crate::qr_camera::run_qr_camera;
use crate::qr_camera::{MAX_CAMERA_ZOOM, MIN_CAMERA_ZOOM};
use crate::ui::icons::{self, Icon};
use crate::ui::state::ToastKind;
use crate::ui::theme::{self, Palette};
use crate::ui::widgets::{self, ButtonSize, ButtonVariant};
use untamo_core::ApiClient;
use untamo_core::models::{QR_LOGIN_PAYLOAD_PREFIX, QrLoginPayload};

const QR_LOGO_PNG: &[u8] = include_bytes!("../../assets/icons/icon-128.png");

fn render_qr(payload: &str) -> Option<egui::ColorImage> {
    let code =
        qrcode::QrCode::with_error_correction_level(payload.as_bytes(), qrcode::EcLevel::Q).ok()?;
    let image = code
        .render::<image::Luma<u8>>()
        .quiet_zone(true)
        .min_dimensions(228, 228)
        .build();
    let (width, height) = (image.width() as usize, image.height() as usize);
    let mut rgba = Vec::with_capacity(width * height * 4);
    for luma in image.into_raw() {
        rgba.extend_from_slice(&[luma, luma, luma, 255]);
    }
    overlay_qr_logo(&mut rgba, width, height);
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [width, height],
        &rgba,
    ))
}

fn overlay_qr_logo(rgba: &mut [u8], width: usize, height: usize) {
    let Ok(logo) = image::load_from_memory_with_format(QR_LOGO_PNG, image::ImageFormat::Png) else {
        return;
    };
    let logo = logo.into_rgba8();
    let short_side = width.min(height) as f32;
    let logo_side = (short_side * 0.17).round().max(24.0) as u32;
    let pad = (short_side * 0.03).round().max(3.0) as u32;
    let box_side = logo_side + pad * 2;
    if box_side as usize >= width || box_side as usize >= height {
        return;
    }
    let logo = image::imageops::resize(
        &logo,
        logo_side,
        logo_side,
        image::imageops::FilterType::Lanczos3,
    );
    let box_left = (width as u32 - box_side) / 2;
    let box_top = (height as u32 - box_side) / 2;
    fill_rounded_rect(
        rgba,
        width,
        height,
        box_left,
        box_top,
        box_side,
        box_side,
        (pad as f32 * 1.5).max(3.0),
        [255, 255, 255],
    );
    let logo_left = box_left + pad;
    let logo_top = box_top + pad;
    for y in 0..logo_side {
        for x in 0..logo_side {
            let pixel = logo.get_pixel(x, y);
            let alpha = pixel[3] as f32 / 255.0;
            if alpha <= 0.0 {
                continue;
            }
            let index = ((logo_top + y) as usize * width + (logo_left + x) as usize) * 4;
            let gray = ((u32::from(pixel[0]) * 299
                + u32::from(pixel[1]) * 587
                + u32::from(pixel[2]) * 114)
                / 1000) as f32;
            for channel in 0..3 {
                let base = rgba[index + channel] as f32;
                rgba[index + channel] = (gray * alpha + base * (1.0 - alpha)).round() as u8;
            }
            rgba[index + 3] = 255;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn fill_rounded_rect(
    rgba: &mut [u8],
    width: usize,
    height: usize,
    left: u32,
    top: u32,
    rect_width: u32,
    rect_height: u32,
    radius: f32,
    color: [u8; 3],
) {
    let radius = radius
        .min(rect_width as f32 / 2.0)
        .min(rect_height as f32 / 2.0);
    let right = left + rect_width;
    let bottom = top + rect_height;
    for y in top..bottom.min(height as u32) {
        for x in left..right.min(width as u32) {
            let dx = if (x as f32) < left as f32 + radius {
                left as f32 + radius - x as f32
            } else if (x as f32) >= right as f32 - radius {
                x as f32 - (right as f32 - radius - 1.0)
            } else {
                0.0
            };
            let dy = if (y as f32) < top as f32 + radius {
                top as f32 + radius - y as f32
            } else if (y as f32) >= bottom as f32 - radius {
                y as f32 - (bottom as f32 - radius - 1.0)
            } else {
                0.0
            };
            if dx * dx + dy * dy <= radius * radius + 0.5 {
                let index = (y as usize * width + x as usize) * 4;
                rgba[index] = color[0];
                rgba[index + 1] = color[1];
                rgba[index + 2] = color[2];
                rgba[index + 3] = 255;
            }
        }
    }
}

impl UntamoApp {
    pub(crate) fn open_qr_pairing(&mut self) {
        self.qr.pair_open = true;
        self.qr.token.clear();
        self.qr.pair_server.clear();
        self.qr.fetching = false;
        self.qr.last_fetch_ms = 0;
        self.qr.texture = None;
    }

    pub(crate) fn open_qr_login(&mut self) {
        self.stop_qr_camera();
        self.qr.login_open = true;
        self.qr.login_input.clear();
        self.qr.login_error = None;
        self.qr.camera_error = None;
        self.qr.camera_zoom = MIN_CAMERA_ZOOM;
        self.qr.camera_zoom_max = MAX_CAMERA_ZOOM;
        self.qr.camera_zoom_tx = None;
        self.qr.camera_touches.clear();
        self.qr.camera_pinch_distance = None;
    }

    pub(crate) fn stop_qr_camera(&mut self) {
        if let Some(stop) = self.qr.camera_stop.take() {
            let _ = stop.send(true);
        }
        self.qr.camera_generation = self.qr.camera_generation.wrapping_add(1);
        self.qr.camera_starting = false;
        self.qr.camera_waiting_permission = false;
        self.qr.camera_active = false;
        self.qr.camera_texture = None;
        self.qr.camera_zoom_tx = None;
        self.qr.camera_touches.clear();
        self.qr.camera_pinch_distance = None;
        crate::platform::android_qr_scan_stop();
        crate::platform::reset_android_qr_state();
        crate::platform::clear_camera_permission_result();
    }

    pub(crate) fn start_qr_camera(&mut self) {
        self.stop_qr_camera();
        self.qr.camera_generation = self.qr.camera_generation.wrapping_add(1);
        self.qr.camera_starting = true;
        self.qr.camera_waiting_permission = false;
        self.qr.camera_active = false;
        self.qr.camera_error = None;
        self.qr.camera_texture = None;
        #[cfg(target_os = "android")]
        {
            self.qr.camera_zoom_max = MAX_CAMERA_ZOOM;
            self.qr.camera_zoom = MIN_CAMERA_ZOOM;
            crate::platform::android_qr_scan_start();
        }
        #[cfg(not(target_os = "android"))]
        {
            let generation = self.qr.camera_generation;
            let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);
            let max_zoom = if self.qr.camera_zoom_max >= MIN_CAMERA_ZOOM {
                self.qr
                    .camera_zoom_max
                    .clamp(MIN_CAMERA_ZOOM, MAX_CAMERA_ZOOM)
            } else {
                MAX_CAMERA_ZOOM
            };
            let zoom = self.qr.camera_zoom.clamp(MIN_CAMERA_ZOOM, max_zoom);
            self.qr.camera_zoom = zoom;
            let (zoom_tx, zoom_rx) = tokio::sync::watch::channel(zoom);
            self.qr.camera_stop = Some(stop_tx);
            self.qr.camera_zoom_tx = Some(zoom_tx);
            let events = self.events.clone();
            self.runtime
                .spawn(run_qr_camera(generation, stop_rx, zoom_rx, events));
        }
    }

    pub(crate) fn set_qr_camera_zoom(&mut self, zoom: f32) {
        let max_zoom = if self.qr.camera_zoom_max >= MIN_CAMERA_ZOOM {
            self.qr
                .camera_zoom_max
                .clamp(MIN_CAMERA_ZOOM, MAX_CAMERA_ZOOM)
        } else {
            MAX_CAMERA_ZOOM
        };
        let next = zoom.clamp(MIN_CAMERA_ZOOM, max_zoom);
        if (next - self.qr.camera_zoom).abs() > 0.001 {
            self.qr.camera_zoom = next;
            if let Some(tx) = &self.qr.camera_zoom_tx {
                let _ = tx.send(next);
            }
            crate::platform::android_qr_set_zoom(next);
        }
    }

    fn activate_qr_camera(&mut self) {
        if crate::platform::camera_permission_required() {
            self.stop_qr_camera();
            self.qr.camera_starting = true;
            self.qr.camera_waiting_permission = true;
            self.qr.camera_error = None;
            crate::platform::request_camera_permission();
        } else {
            self.start_qr_camera();
        }
    }

    pub(crate) fn submit_qr_login(&mut self, input: &str) -> Result<(), String> {
        let (token, server) = parse_qr_login(input.trim())?;
        let base = server.clone().unwrap_or_else(|| self.api.base().to_owned());
        self.stop_qr_camera();
        self.qr.login_open = false;
        self.qr.login_error = None;
        let generation = self.bump_auth_generation();
        let api = ApiClient::new(base);
        let events = self.events.clone();
        self.runtime.spawn(async move {
            let result = api.qr_login(&token).await;
            events.send(AppEvent::QrLogin {
                generation,
                server,
                result,
            });
        });
        Ok(())
    }

    pub(crate) fn apply_login_response(&mut self, response: untamo_core::models::LoginResponse) {
        self.stop_qr_camera();
        self.discard_guest_workspace_for_login();
        self.bump_auth_generation();
        self.clear_client_auth();
        self.state.clear_session();
        self.last_rung_alarms.clear();
        self.finished_timers.clear();
        self.ringing_alarm = None;
        self.stop_audio();
        self.session_offline = false;
        let active = response.active;
        self.state.token = response.token.clone();
        self.state.ws_token = response.ws_token.clone();
        self.state.ws_pair = response.ws_pair.clone();
        self.state.expire = response.time;
        let now = Local::now().timestamp_millis();
        self.state.token_time = now;
        self.state.signed_in = now;
        self.state.user = response.user_info();
        self.api.set_token(self.state.token.clone());
        self.save();
        self.notify(ToastKind::Success, "Logged In", "Successfully logged in");
        self.qr.login_open = false;
        self.qr.login_error = None;
        self.qr.camera_error = None;
        if !active {
            self.session = untamo_core::models::SessionStatus::Activate;
            self.activate = Default::default();
            self.redirect(crate::ui::state::Route::Activate);
            self.spawn_captcha();
        } else {
            self.session = untamo_core::models::SessionStatus::Valid;
            crate::platform::android_ensure_baseline_sync();
            self.redirect(crate::ui::state::Route::Welcome);
            self.start_ws();
            self.spawn_update();
            self.spawn_web_colors();
            self.spawn_audio_list();
        }
    }

    pub(crate) fn show_qr_pairing_modal(&mut self, ctx: &Context, p: &Palette) {
        if !self.qr.pair_open {
            return;
        }
        let now = Local::now().timestamp_millis();
        if !self.qr.fetching && (self.qr.token.is_empty() || now - self.qr.last_fetch_ms >= 15000) {
            self.qr.fetching = true;
            self.qr.last_fetch_ms = now;
            let api = self.api.clone();
            let events = self.events.clone();
            self.runtime.spawn(async move {
                let result = api.qr_token().await;
                events.send(AppEvent::QrToken(result));
            });
        }

        let outcome = widgets::modal(ctx, p, "qr-pairing", "Scan QR code", 320.0, 360.0, |ui| {
            ui.vertical_centered(|ui| {
                if self.qr.token.is_empty() {
                    ui.add_space(80.0);
                    ui.add(egui::Spinner::new().size(28.0).color(p.primary));
                    ui.label(
                        RichText::new("Loading QR code…")
                            .font(theme::regular_font(13.0))
                            .color(p.muted_text()),
                    );
                } else {
                    let server = if self.qr.pair_server.trim().is_empty() {
                        self.state.address.as_str()
                    } else {
                        self.qr.pair_server.trim()
                    };
                    let payload = QrLoginPayload {
                        token: self.qr.token.clone(),
                        server: server.to_owned(),
                    }
                    .encode()
                    .unwrap_or_default();
                    let needs_texture = self
                        .qr
                        .texture
                        .as_ref()
                        .is_none_or(|(key, _)| key != &payload);
                    if needs_texture && let Some(image) = render_qr(&payload) {
                        let handle: TextureHandle =
                            ctx.load_texture("qr-pairing", image, TextureOptions::NEAREST);
                        self.qr.texture = Some((payload, handle));
                    }
                    if let Some((_, texture)) = &self.qr.texture {
                        ui.add(
                            egui::Image::from_texture(egui::load::SizedTexture::new(
                                texture.id(),
                                egui::vec2(228.0, 228.0),
                            ))
                            .fit_to_exact_size(egui::vec2(228.0, 228.0)),
                        );
                    }
                }
            });
        });
        if outcome.close {
            self.qr.pair_open = false;
            self.qr.fetching = false;
            self.qr.texture = None;
            self.qr.token.clear();
            self.qr.pair_server.clear();
        }
    }

    pub(crate) fn show_qr_login_modal(&mut self, ctx: &Context, p: &Palette) {
        if !self.qr.login_open {
            return;
        }
        let screen = ctx.content_rect();
        let narrow = screen.width() < 600.0 || crate::platform::push_supported();
        let modal_width = if narrow { 520.0 } else { 460.0 };
        let modal_height = if narrow {
            (screen.height() - 96.0).max(520.0)
        } else {
            620.0
        };
        let preview_max_height = (screen.height() * 0.52).clamp(220.0, 480.0);
        let outcome = widgets::modal_roomy(
            ctx,
            p,
            "qr-login",
            "Scan QR code",
            modal_width,
            modal_height,
            |ui| {
                let mut close = false;
                let mut preview_rect = None;
                ui.vertical_centered(|ui| {
                    let preview_width = ui.available_width().clamp(220.0, 420.0);
                    if let Some(texture) = self.qr.camera_texture.clone() {
                        let [texture_width, texture_height] = texture.resolution();
                        let max_height = preview_max_height;
                        let size = if texture_width > 0 && texture_height > 0 {
                            let width = texture_width as f32;
                            let height = texture_height as f32;
                            let scale = (preview_width / width).min(max_height / height);
                            egui::vec2(width * scale, height * scale)
                        } else {
                            egui::vec2(preview_width, preview_width * 0.75)
                        };
                        let response = ui.add(
                            egui::Image::from_texture(egui::load::SizedTexture::new(
                                texture.id(),
                                size,
                            ))
                            .fit_to_exact_size(size),
                        );
                        preview_rect = Some(response.rect);
                    } else {
                        let (rect, _) = ui.allocate_exact_size(
                            egui::vec2(preview_width, preview_width * 0.75),
                            egui::Sense::hover(),
                        );
                        preview_rect = Some(rect);
                        let painter = ui.painter();
                        painter.rect_filled(rect, egui::CornerRadius::same(8), p.base_200);
                        let icon_rect = egui::Rect::from_center_size(
                            rect.center() - egui::vec2(0.0, 18.0),
                            Vec2::splat(38.0),
                        );
                        icons::paint(painter, ui.ctx(), icon_rect, Icon::QrCode, p.muted_text());
                        let message = if self.qr.camera_waiting_permission {
                            "Waiting for camera permission…"
                        } else if self.qr.camera_starting {
                            "Starting camera…"
                        } else if self.qr.camera_error.is_some() {
                            "Camera unavailable"
                        } else {
                            "Camera off"
                        };
                        painter.text(
                            rect.center() + egui::vec2(0.0, 28.0),
                            Align2::CENTER_CENTER,
                            message,
                            theme::regular_font(14.0),
                            p.muted_text(),
                        );
                    }
                });
                if let Some(rect) = preview_rect {
                    let ppp = ctx.pixels_per_point();
                    crate::platform::android_qr_set_preview_rect(
                        rect.left() * ppp,
                        rect.top() * ppp,
                        rect.width() * ppp,
                        rect.height() * ppp,
                    );
                }
                // Android uses a native CameraX PreviewView overlay with its
                // own ScaleGestureDetector, so egui only handles desktop pinch
                // gestures on the rendered preview texture.
                if self.qr.camera_texture.is_some() {
                    let touch_events = ui.input(|input| {
                        input
                            .events
                            .iter()
                            .filter_map(|event| match event {
                                egui::Event::Touch { id, phase, pos, .. } => {
                                    Some((id.0, *phase, *pos))
                                }
                                _ => None,
                            })
                            .collect::<Vec<_>>()
                    });
                    for (id, phase, pos) in touch_events {
                        match phase {
                            egui::TouchPhase::Start => {
                                if let Some((_, existing)) = self
                                    .qr
                                    .camera_touches
                                    .iter_mut()
                                    .find(|(touch_id, _)| *touch_id == id)
                                {
                                    *existing = pos;
                                } else {
                                    self.qr.camera_touches.push((id, pos));
                                }
                            }
                            egui::TouchPhase::Move => {
                                if let Some((_, existing)) = self
                                    .qr
                                    .camera_touches
                                    .iter_mut()
                                    .find(|(touch_id, _)| *touch_id == id)
                                {
                                    *existing = pos;
                                }
                            }
                            egui::TouchPhase::End | egui::TouchPhase::Cancel => {
                                self.qr
                                    .camera_touches
                                    .retain(|(touch_id, _)| *touch_id != id);
                            }
                        }
                    }
                    let mut touch_zoom_delta = 1.0_f32;
                    if self.qr.camera_touches.len() >= 2 {
                        let count = self.qr.camera_touches.len() as f32;
                        let center = egui::pos2(
                            self.qr
                                .camera_touches
                                .iter()
                                .map(|(_, pos)| pos.x)
                                .sum::<f32>()
                                / count,
                            self.qr
                                .camera_touches
                                .iter()
                                .map(|(_, pos)| pos.y)
                                .sum::<f32>()
                                / count,
                        );
                        let distance = self
                            .qr
                            .camera_touches
                            .iter()
                            .map(|(_, pos)| pos.distance(center))
                            .sum::<f32>()
                            / count;
                        if let Some(previous) = self.qr.camera_pinch_distance.replace(distance)
                            && previous > 1.0
                            && distance > 1.0
                        {
                            touch_zoom_delta = distance / previous;
                        }
                    } else {
                        self.qr.camera_pinch_distance = None;
                    }
                    if (touch_zoom_delta - 1.0).abs() > 0.0005 {
                        let next = self.qr.camera_zoom * touch_zoom_delta;
                        self.set_qr_camera_zoom(next);
                    } else if let Some(rect) = preview_rect {
                        let scroll_zoom = ui.input(|input| {
                            if input.modifiers.ctrl
                                && input
                                    .pointer
                                    .hover_pos()
                                    .is_some_and(|pos| rect.contains(pos))
                            {
                                input.zoom_delta()
                            } else {
                                1.0
                            }
                        });
                        if (scroll_zoom - 1.0).abs() > 0.001 {
                            let next = self.qr.camera_zoom * scroll_zoom;
                            self.set_qr_camera_zoom(next);
                        }
                    }
                }
                if self.qr.camera_active {
                    ui.add_space(4.0);
                    let max_zoom = if self.qr.camera_zoom_max >= MIN_CAMERA_ZOOM {
                        self.qr
                            .camera_zoom_max
                            .clamp(MIN_CAMERA_ZOOM, MAX_CAMERA_ZOOM)
                    } else {
                        MAX_CAMERA_ZOOM
                    };
                    let zoom = self.qr.camera_zoom;
                    let mut requested_zoom = None;
                    ui.vertical_centered(|ui| {
                        ui.allocate_ui_with_layout(
                            egui::vec2(220.0_f32.min(ui.available_width()), 38.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                let can_zoom_out = zoom > MIN_CAMERA_ZOOM + 0.001;
                                if ui
                                    .add_enabled_ui(can_zoom_out, |ui| {
                                        widgets::button(
                                            ui,
                                            p,
                                            "−",
                                            ButtonVariant::Outline,
                                            ButtonSize::Sm,
                                        )
                                    })
                                    .inner
                                    .clicked()
                                {
                                    requested_zoom = Some(zoom - 0.25);
                                }
                                ui.label(
                                    RichText::new(format!("{zoom:.1}×"))
                                        .font(theme::semibold_font(15.0))
                                        .color(p.base_content),
                                );
                                let can_zoom_in = zoom < max_zoom - 0.001;
                                if ui
                                    .add_enabled_ui(can_zoom_in, |ui| {
                                        widgets::button(
                                            ui,
                                            p,
                                            "+",
                                            ButtonVariant::Outline,
                                            ButtonSize::Sm,
                                        )
                                    })
                                    .inner
                                    .clicked()
                                {
                                    requested_zoom = Some(zoom + 0.25);
                                }
                                if can_zoom_out
                                    && widgets::button(
                                        ui,
                                        p,
                                        "Reset",
                                        ButtonVariant::Outline,
                                        ButtonSize::Sm,
                                    )
                                    .clicked()
                                {
                                    requested_zoom = Some(MIN_CAMERA_ZOOM);
                                }
                            },
                        );
                    });
                    if let Some(zoom) = requested_zoom {
                        self.set_qr_camera_zoom(zoom);
                    }
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new("Point the camera at the QR code. Pinch or use +/- to zoom.")
                            .font(theme::regular_font(13.0))
                            .color(p.muted_text()),
                    );
                }
                if let Some(error) = &self.qr.camera_error {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(error)
                            .font(theme::regular_font(13.0))
                            .color(p.error),
                    );
                }
                ui.add_space(8.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), 40.0),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        if self.qr.camera_active || self.qr.camera_starting {
                            if widgets::button(
                                ui,
                                p,
                                "Stop Camera",
                                ButtonVariant::Outline,
                                ButtonSize::Md,
                            )
                            .clicked()
                            {
                                self.stop_qr_camera();
                            }
                        } else if widgets::button(
                            ui,
                            p,
                            "Activate Camera",
                            ButtonVariant::Primary,
                            ButtonSize::Md,
                        )
                        .clicked()
                        {
                            self.activate_qr_camera();
                        }
                    },
                );
                if cfg!(debug_assertions) {
                    ui.add_space(10.0);
                    widgets::divider(ui, p);
                    ui.add_space(4.0);
                    widgets::field_label(ui, p, "Or enter QR token / payload");
                    widgets::text_input(
                        ui,
                        p,
                        &mut self.qr.login_input,
                        "",
                        false,
                        380.0,
                        "QR token or payload",
                    );
                }
                if let Some(error) = &self.qr.login_error {
                    ui.label(
                        RichText::new(error)
                            .font(theme::regular_font(13.0))
                            .color(p.error),
                    );
                }
                ui.add_space(6.0);
                widgets::modal_actions(ui, |ui| {
                    if cfg!(debug_assertions) {
                        let can_submit = !self.qr.login_input.trim().is_empty();
                        let submit = ui.add_enabled_ui(can_submit, |ui| {
                            widgets::button(ui, p, "Log In", ButtonVariant::Primary, ButtonSize::Md)
                        });
                        if submit.inner.clicked() {
                            let input = self.qr.login_input.trim().to_owned();
                            match self.submit_qr_login(&input) {
                                Ok(()) => close = true,
                                Err(err) => self.qr.login_error = Some(err),
                            }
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
            self.stop_qr_camera();
            self.qr.login_open = false;
            self.qr.login_error = None;
        }
    }
}

pub(crate) fn validate_server_address(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("Server address is empty".to_owned());
    }
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return Err("Server address must start with http:// or https://".to_owned());
    }
    if trimmed.chars().any(|character| {
        character.is_whitespace()
            || character.is_control()
            || matches!(character, '"' | '\'' | '\\')
    }) {
        return Err("Server address contains invalid characters".to_owned());
    }
    let Some((_, rest)) = trimmed.split_once("://") else {
        return Err("Invalid server address".to_owned());
    };
    let host = rest.split('/').next().unwrap_or_default();
    if host.is_empty() || host.starts_with(':') {
        return Err("Server address has no host".to_owned());
    }
    Ok(trimmed.to_owned())
}

fn parse_qr_login(input: &str) -> Result<(String, Option<String>), String> {
    if input.is_empty() {
        return Err("Enter a QR token or payload".to_owned());
    }
    let payload = if input.starts_with(QR_LOGIN_PAYLOAD_PREFIX) {
        match QrLoginPayload::decode(input) {
            Some(payload) => Some(payload),
            None if input
                .chars()
                .all(|character| character.is_ascii_alphanumeric()) =>
            {
                return Ok((input.to_owned(), None));
            }
            None => return Err("Invalid QR code payload".to_owned()),
        }
    } else if let Some(json) = input.strip_prefix('j').filter(|rest| rest.starts_with('{')) {
        Some(
            serde_json::from_str::<QrLoginPayload>(json)
                .map_err(|_| "Invalid QR code payload".to_owned())?,
        )
    } else if input.starts_with('{') {
        Some(
            serde_json::from_str::<QrLoginPayload>(input)
                .map_err(|_| "Invalid QR code payload".to_owned())?,
        )
    } else {
        None
    };
    if let Some(payload) = payload {
        if payload.token.trim().is_empty() {
            return Err("QR code payload has no login token".to_owned());
        }
        let server = if payload.server.trim().is_empty() {
            None
        } else {
            Some(validate_server_address(&payload.server)?)
        };
        Ok((payload.token, server))
    } else {
        Ok((input.to_owned(), None))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qr_login_parser_accepts_token_or_payload() {
        assert_eq!(parse_qr_login("abc").unwrap(), ("abc".to_owned(), None));
        let encoded = QrLoginPayload {
            token: "qrx".to_owned(),
            server: "https://untamo.example/".to_owned(),
        }
        .encode()
        .unwrap();
        let (token, server) = parse_qr_login(&encoded).unwrap();
        assert_eq!(token, "qrx");
        assert_eq!(server.as_deref(), Some("https://untamo.example"));
        let prefixed_json = format!(
            "j{}",
            r#"{"token":"qrx","server":"https://untamo.example/"}"#
        );
        let (token, server) = parse_qr_login(&prefixed_json).unwrap();
        assert_eq!(token, "qrx");
        assert_eq!(server.as_deref(), Some("https://untamo.example"));
        let (token, server) =
            parse_qr_login(r#"{"token":"qrx","server":"https://untamo.example/"}"#).unwrap();
        assert_eq!(token, "qrx");
        assert_eq!(server.as_deref(), Some("https://untamo.example"));
        assert_eq!(parse_qr_login("cabc").unwrap(), ("cabc".to_owned(), None));
        assert!(parse_qr_login("cnot-cbor!").is_err());
        assert!(parse_qr_login("{not-json").is_err());
        assert!(parse_qr_login(r#"{"token":""}"#).is_err());
    }

    #[test]
    fn qr_login_parser_rejects_invalid_servers() {
        assert!(parse_qr_login(r#"j{"token":"qrx","server":"javascript:alert(1)"}"#).is_err());
        assert!(parse_qr_login(r#"{"token":"qrx","server":"http://"}"#).is_err());
        assert!(
            parse_qr_login(
                r#"{"token":"qrx","server":"https://exa
mple.com"}"#
            )
            .is_err()
        );
        assert_eq!(
            parse_qr_login(r#"{"token":"qrx","server":""}"#).unwrap(),
            ("qrx".to_owned(), None)
        );
    }

    #[test]
    fn qr_render_produces_square_image() {
        let payload = QrLoginPayload {
            token: "qr-token".to_owned(),
            server: "http://localhost:3001".to_owned(),
        }
        .encode()
        .unwrap();
        let image = render_qr(&payload).unwrap();
        let size = image.resolution();
        assert_eq!(size[0], size[1]);
        assert!(size[0] >= 228);
    }

    #[test]
    fn logo_qr_decodes_rotated() {
        let payload =
            r#"{"token":"MzlTvCd3NXArcpEX0kStspKLu3YJLoWA","server":"http://192.168.1.100:3001"}"#;
        let image = render_qr(payload).unwrap();
        let [width, height] = image.resolution();
        let raw = image.as_raw();
        let mut luma = Vec::with_capacity(width * height);
        for pixel in raw.as_chunks::<4>().0 {
            luma.push(
                ((77 * u32::from(pixel[0]) + 150 * u32::from(pixel[1]) + 29 * u32::from(pixel[2]))
                    >> 8) as u8,
            );
        }
        for rotation in [0u16, 90, 180, 270] {
            let (out_w, out_h) = if rotation == 180 || rotation == 0 {
                (width, height)
            } else {
                (height, width)
            };
            let mut data = vec![0u8; out_w * out_h];
            for y in 0..height {
                for x in 0..width {
                    let (dx, dy) = match rotation {
                        90 => (height - 1 - y, x),
                        180 => (width - 1 - x, height - 1 - y),
                        270 => (y, width - 1 - x),
                        _ => (x, y),
                    };
                    data[dy * out_w + dx] = luma[y * width + x];
                }
            }
            let frame = crate::qr_camera::LumaFrame {
                width: out_w,
                height: out_h,
                data,
            };
            assert_eq!(
                crate::qr_camera::decode_qr_luma(&frame).as_deref(),
                Some(payload),
                "rotation {rotation}"
            );
        }
    }

    #[test]
    fn qr_render_with_logo_remains_scannable() {
        let payload = r#"{"token":"qr-token","server":"http://localhost:3001"}"#;
        let image = render_qr(payload).unwrap();
        let [width, height] = image.resolution();
        let raw = image.as_raw();
        let mut prepared = rqrr::PreparedImage::prepare_from_greyscale(width, height, |x, y| {
            let index = (y * width + x) * 4;
            let r = raw[index] as u32;
            let g = raw[index + 1] as u32;
            let b = raw[index + 2] as u32;
            ((77 * r + 150 * g + 29 * b) >> 8) as u8
        });
        let grids = prepared.detect_grids();
        assert!(!grids.is_empty(), "QR with center logo did not decode");
        let decoded = grids
            .iter()
            .find_map(|grid| grid.decode().ok())
            .map(|(_, content)| content);
        assert_eq!(decoded.as_deref(), Some(payload));
    }
}
