use chrono::Local;
use eframe::egui::{self, Align2, Context, RichText, TextureHandle, TextureOptions, Vec2};
use serde::Deserialize;

use crate::app::{AppEvent, UntamoApp};
use crate::qr_camera::run_qr_camera;
use crate::ui::icons::{self, Icon};
use crate::ui::state::ToastKind;
use crate::ui::theme::{self, Palette};
use crate::ui::widgets::{self, ButtonSize, ButtonVariant};

#[derive(Clone, Debug, Deserialize)]
struct QrLoginPayload {
    token: String,
    #[serde(default)]
    server: String,
}

fn render_qr(payload: &str) -> Option<egui::ColorImage> {
    let code = qrcode::QrCode::new(payload.as_bytes()).ok()?;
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
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [width, height],
        &rgba,
    ))
}

impl UntamoApp {
    pub(crate) fn open_qr_pairing(&mut self) {
        self.qr.pair_open = true;
        self.qr.token.clear();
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
    }

    pub(crate) fn start_qr_camera(&mut self) {
        self.stop_qr_camera();
        self.qr.camera_generation = self.qr.camera_generation.wrapping_add(1);
        let generation = self.qr.camera_generation;
        let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);
        self.qr.camera_stop = Some(stop_tx);
        self.qr.camera_starting = true;
        self.qr.camera_waiting_permission = false;
        self.qr.camera_active = false;
        self.qr.camera_error = None;
        self.qr.camera_texture = None;
        let events = self.events.clone();
        self.runtime
            .spawn(run_qr_camera(generation, stop_rx, events));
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
        if let Some(server) = server {
            self.state.set_address(server.clone());
            self.api.set_base(server);
            self.save();
        }
        self.stop_qr_camera();
        self.qr.login_open = false;
        self.qr.login_error = None;
        let api = self.api.clone();
        let events = self.events.clone();
        self.runtime.spawn(async move {
            let result = api.qr_login(&token).await;
            events.send(AppEvent::QrLogin(result));
        });
        Ok(())
    }

    pub(crate) fn apply_login_response(&mut self, response: untamo_core::models::LoginResponse) {
        self.stop_qr_camera();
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

        let outcome = widgets::modal(ctx, p, "qr-pairing", 320.0, 360.0, |ui| {
            let close = widgets::modal_header(ui, p, "Scan QR code", 18.0);
            ui.add_space(4.0);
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
                    let payload = serde_json::json!({
                        "token": self.qr.token,
                        "server": self.state.address,
                    })
                    .to_string();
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
            close
        });
        if outcome.close || outcome.inner {
            self.qr.pair_open = false;
            self.qr.fetching = false;
        }
    }

    pub(crate) fn show_qr_login_modal(&mut self, ctx: &Context, p: &Palette) {
        if !self.qr.login_open {
            return;
        }
        let outcome = widgets::modal(ctx, p, "qr-login", 384.0, 560.0, |ui| {
            let mut close = widgets::modal_header(ui, p, "Scan QR code", 18.0);
            ui.add_space(4.0);
            ui.vertical_centered(|ui| {
                let preview_width = ui.available_width().clamp(220.0, 360.0);
                if let Some(texture) = self.qr.camera_texture.clone() {
                    let [texture_width, texture_height] = texture.resolution();
                    let aspect = if texture_width > 0 {
                        texture_height as f32 / texture_width as f32
                    } else {
                        0.75
                    };
                    let size =
                        egui::vec2(preview_width, (preview_width * aspect).clamp(140.0, 270.0));
                    ui.add(
                        egui::Image::from_texture(egui::load::SizedTexture::new(
                            texture.id(),
                            size,
                        ))
                        .fit_to_exact_size(size),
                    );
                } else {
                    let (rect, _) = ui.allocate_exact_size(
                        egui::vec2(preview_width, preview_width * 0.75),
                        egui::Sense::hover(),
                    );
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
            if self.qr.camera_active {
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Point the camera at the QR code.")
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
            ui.add_space(10.0);
            widgets::divider(ui, p);
            ui.add_space(4.0);
            widgets::field_label(ui, p, "Or enter QR token / JSON payload");
            widgets::text_input(ui, p, &mut self.qr.login_input, "", false, 380.0);
            if let Some(error) = &self.qr.login_error {
                ui.label(
                    RichText::new(error)
                        .font(theme::regular_font(13.0))
                        .color(p.error),
                );
            }
            ui.add_space(6.0);
            let can_submit = !self.qr.login_input.trim().is_empty();
            widgets::modal_actions(ui, |ui| {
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
                if widgets::button(ui, p, "Cancel", ButtonVariant::Outline, ButtonSize::Md)
                    .clicked()
                {
                    close = true;
                }
            });
            close
        });
        if outcome.close || outcome.inner {
            self.stop_qr_camera();
            self.qr.login_open = false;
            self.qr.login_error = None;
        }
    }
}

fn parse_qr_login(input: &str) -> Result<(String, Option<String>), String> {
    if input.is_empty() {
        return Err("Enter a QR token or payload".to_owned());
    }
    if input.starts_with('{') {
        let payload: QrLoginPayload =
            serde_json::from_str(input).map_err(|_| "Invalid QR code payload".to_owned())?;
        if payload.token.trim().is_empty() {
            return Err("QR code payload has no login token".to_owned());
        }
        let server = if payload.server.trim().is_empty() {
            None
        } else {
            Some(payload.server.trim().trim_end_matches('/').to_owned())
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
        let (token, server) =
            parse_qr_login(r#"{"token":"qrx","server":"https://untamo.example/"}"#).unwrap();
        assert_eq!(token, "qrx");
        assert_eq!(server.as_deref(), Some("https://untamo.example"));
        assert!(parse_qr_login("{not-json").is_err());
        assert!(parse_qr_login(r#"{"token":""}"#).is_err());
    }

    #[test]
    fn qr_render_produces_square_image() {
        let image = render_qr(r#"{"token":"qr-token","server":"http://localhost:3001"}"#).unwrap();
        let size = image.resolution();
        assert_eq!(size[0], size[1]);
        assert!(size[0] >= 228);
    }
}
