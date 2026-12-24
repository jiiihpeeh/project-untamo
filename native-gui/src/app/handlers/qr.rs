use super::UntamoApp;
use crate::app::AppEvent;
use crate::ui::state::*;
use chrono::Local;
use eframe::egui::Context;
use untamo_core::models::*;

impl UntamoApp {
    pub(super) fn handle_qr_event(&mut self, ctx: &Context, event: AppEvent) {
        match event {
            AppEvent::QrToken(result) => {
                self.qr.fetching = false;
                match result {
                    Ok(response) => {
                        self.qr.token = response.qr_token;
                        self.qr.pair_server = response.server;
                        self.qr.last_fetch_ms = Local::now().timestamp_millis();
                        self.qr.texture = None;
                    }
                    Err(_) => {
                        if self.qr.pair_open && self.session == SessionStatus::Valid {
                            self.notify(ToastKind::Error, "QR", "Failed to fetch QR code");
                        }
                    }
                }
            }
            AppEvent::QrLogin {
                generation,
                server,
                result,
            } => {
                if generation != self.auth_generation {
                    return;
                }
                match result {
                    Ok(response) => {
                        if let Some(server) = server
                            && let Err(error) = self.set_server_address(server)
                        {
                            self.notify(ToastKind::Error, "Log In", error);
                            return;
                        }
                        self.apply_login_response(response);
                    }
                    Err(_) => {
                        self.notify(ToastKind::Error, "Log In", "Log In Failed");
                    }
                }
            }
            AppEvent::CameraPreview {
                generation,
                width,
                height,
                rgba,
            } => {
                if self.qr.login_open && generation == self.qr.camera_generation {
                    let image = egui::ColorImage::from_rgba_unmultiplied([width, height], &rgba);
                    match &mut self.qr.camera_texture {
                        Some(texture) if texture.resolution() == [width, height] => {
                            texture.set(image, egui::TextureOptions::LINEAR);
                        }
                        _ => {
                            self.qr.camera_texture = Some(ctx.load_texture(
                                "qr-camera-preview",
                                image,
                                egui::TextureOptions::LINEAR,
                            ));
                        }
                    }
                    self.qr.camera_starting = false;
                    self.qr.camera_active = true;
                    self.qr.camera_error = None;
                }
            }
            AppEvent::CameraZoomRange {
                generation,
                max_zoom,
            } => {
                if self.qr.login_open && generation == self.qr.camera_generation {
                    self.qr.camera_zoom_max = max_zoom.clamp(
                        crate::qr_camera::MIN_CAMERA_ZOOM,
                        crate::qr_camera::MAX_CAMERA_ZOOM,
                    );
                    if self.qr.camera_zoom > self.qr.camera_zoom_max {
                        self.qr.camera_zoom = self.qr.camera_zoom_max;
                        if let Some(tx) = &self.qr.camera_zoom_tx {
                            let _ = tx.send(self.qr.camera_zoom);
                        }
                    }
                }
            }
            AppEvent::CameraCode { generation, code } => {
                if self.qr.login_open && generation == self.qr.camera_generation {
                    self.stop_qr_camera();
                    if let Err(error) = self.submit_qr_login(&code) {
                        self.qr.login_error = Some(error);
                    }
                }
            }
            AppEvent::CameraStopped { generation, error }
                if generation == self.qr.camera_generation =>
            {
                self.qr.camera_starting = false;
                self.qr.camera_active = false;
                self.qr.camera_stop = None;
                self.qr.camera_texture = None;
                if let Some(error) = error
                    && self.qr.login_open
                {
                    self.qr.camera_error = Some(error.clone());
                    self.notify(ToastKind::Error, "QR Scanner", error);
                }
            }
            _ => {}
        }
    }
}
