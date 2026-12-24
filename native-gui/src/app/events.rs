use std::sync::{Arc, RwLock};

use eframe::egui::Context;
use tokio::sync::mpsc;

use untamo_core::api::ActionEvent;
use untamo_core::models::*;

pub enum AppEvent {
    Login {
        generation: u64,
        result: Result<LoginResponse, untamo_core::ApiError>,
    },
    SessionChecked {
        generation: u64,
        result: Result<(), untamo_core::ApiError>,
    },
    Updated {
        generation: u64,
        result: Result<UpdateResponse, untamo_core::ApiError>,
    },
    WebColors(Result<UserColors, untamo_core::ApiError>),
    WebColorsSaved(Result<ApiMessage, untamo_core::ApiError>),
    RegisterCheck {
        seq: u64,
        result: Result<RegisterCheckResponse, untamo_core::ApiError>,
    },
    Registered(Result<ApiMessage, untamo_core::ApiError>),
    Captcha(Result<Vec<u8>, untamo_core::ApiError>),
    Activated(Result<ApiMessage, untamo_core::ApiError>),
    LoggedOut(Result<ApiMessage, untamo_core::ApiError>),
    DeviceCreated(Result<Device, untamo_core::ApiError>),
    DeviceUpdated(Result<Device, untamo_core::ApiError>),
    DeviceDeleted {
        id: String,
        result: Result<ApiMessage, untamo_core::ApiError>,
    },
    AlarmCreated {
        alarm: Alarm,
        result: Result<Alarm, untamo_core::ApiError>,
    },
    AlarmUpdated {
        alarm: Alarm,
        result: Result<Alarm, untamo_core::ApiError>,
        from_toggle: bool,
    },
    AlarmDeleted {
        id: String,
        result: Result<ApiMessage, untamo_core::ApiError>,
    },
    TimerCreated {
        timer: Timer,
        result: Result<Timer, untamo_core::ApiError>,
    },
    TimerUpdated {
        timer: Timer,
        result: Result<Timer, untamo_core::ApiError>,
    },
    TimerDeleted {
        id: String,
        result: Result<ApiMessage, untamo_core::ApiError>,
    },
    OfflineAlarmInserted {
        local_id: String,
        result: Result<Alarm, untamo_core::ApiError>,
    },
    OfflineAlarmEdited {
        alarm: Alarm,
        result: Result<Alarm, untamo_core::ApiError>,
    },
    Refresh {
        generation: u64,
        result: Result<RefreshTokenResponse, untamo_core::ApiError>,
    },
    Action(ActionEvent),
    Forgot(Result<ApiMessage, untamo_core::ApiError>),
    ResetPassword(Result<ApiMessage, untamo_core::ApiError>),
    Resend(Result<ApiMessage, untamo_core::ApiError>),
    Ping {
        address: String,
        result: Result<(), untamo_core::ApiError>,
    },
    EditProfile {
        request: EditUserRequest,
        result: Result<ApiMessage, untamo_core::ApiError>,
    },
    AudioList(Result<Vec<String>, untamo_core::ApiError>),
    AudioLoaded {
        name: String,
        result: Result<Vec<u8>, untamo_core::ApiError>,
    },
    AudioPlaying(bool),
    AlarmSynced {
        alarm: Alarm,
        result: Result<Alarm, untamo_core::ApiError>,
    },
    QrToken(Result<QrTokenResponse, untamo_core::ApiError>),
    QrLogin {
        generation: u64,
        server: Option<String>,
        result: Result<LoginResponse, untamo_core::ApiError>,
    },
    CameraPreview {
        generation: u64,
        width: usize,
        height: usize,
        rgba: Vec<u8>,
    },
    CameraZoomRange {
        generation: u64,
        max_zoom: f32,
    },
    CameraCode {
        generation: u64,
        code: String,
    },
    CameraStopped {
        generation: u64,
        error: Option<String>,
    },
    AdminLogin {
        request_id: u64,
        result: Result<AdminLoginResponse, untamo_core::ApiError>,
    },
    AdminUsers(Result<Vec<AdminUser>, untamo_core::ApiError>),
    AdminAction(Result<Vec<AdminUser>, untamo_core::ApiError>),
    OwnerLoaded(Result<OwnerConfig, untamo_core::ApiError>),
    OwnerSaved(Result<OwnerConfig, untamo_core::ApiError>),
    PushConfig(Result<PushConfig, untamo_core::ApiError>),
}

#[derive(Clone)]
pub struct EventSender {
    tx: mpsc::UnboundedSender<AppEvent>,
    ctx: Arc<RwLock<Context>>,
}

impl EventSender {
    pub(super) fn new(tx: mpsc::UnboundedSender<AppEvent>, ctx: Arc<RwLock<Context>>) -> Self {
        Self { tx, ctx }
    }

    pub fn send(&self, event: AppEvent) {
        let _ = self.tx.send(event);
        if let Ok(ctx) = self.ctx.read() {
            ctx.request_repaint();
        }
    }

    pub(crate) fn set_context(&self, ctx: Context) {
        if let Ok(mut slot) = self.ctx.write() {
            *slot = ctx;
        }
    }
}
