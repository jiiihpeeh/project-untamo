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
    WebColors {
        generation: u64,
        result: Result<UserColors, untamo_core::ApiError>,
    },
    WebColorsSaved {
        generation: u64,
        result: Result<ApiMessage, untamo_core::ApiError>,
    },
    RegisterCheck {
        seq: u64,
        result: Result<RegisterCheckResponse, untamo_core::ApiError>,
    },
    Registered(Result<ApiMessage, untamo_core::ApiError>),
    Captcha(Result<Vec<u8>, untamo_core::ApiError>),
    Activated {
        generation: u64,
        result: Result<ApiMessage, untamo_core::ApiError>,
    },
    LoggedOut {
        generation: u64,
        result: Result<ApiMessage, untamo_core::ApiError>,
    },
    DeviceCreated {
        generation: u64,
        result: Result<Device, untamo_core::ApiError>,
    },
    DeviceUpdated {
        generation: u64,
        result: Result<Device, untamo_core::ApiError>,
    },
    DeviceDeleted {
        generation: u64,
        id: String,
        result: Result<ApiMessage, untamo_core::ApiError>,
    },
    AlarmCreated {
        generation: u64,
        alarm: Alarm,
        result: Result<Alarm, untamo_core::ApiError>,
    },
    AlarmUpdated {
        generation: u64,
        alarm: Alarm,
        result: Result<Alarm, untamo_core::ApiError>,
        from_toggle: bool,
    },
    AlarmDeleted {
        generation: u64,
        id: String,
        result: Result<ApiMessage, untamo_core::ApiError>,
    },
    TimerCreated {
        generation: u64,
        timer: Timer,
        result: Result<Timer, untamo_core::ApiError>,
    },
    TimerUpdated {
        generation: u64,
        timer: Timer,
        result: Result<Timer, untamo_core::ApiError>,
    },
    TimerDeleted {
        generation: u64,
        id: String,
        result: Result<ApiMessage, untamo_core::ApiError>,
    },
    OfflineAlarmInserted {
        generation: u64,
        local_id: String,
        result: Result<Alarm, untamo_core::ApiError>,
    },
    OfflineAlarmEdited {
        generation: u64,
        alarm: Alarm,
        result: Result<Alarm, untamo_core::ApiError>,
    },
    Refresh {
        generation: u64,
        result: Result<RefreshTokenResponse, untamo_core::ApiError>,
    },
    Action {
        generation: u64,
        action: ActionEvent,
    },
    Forgot(Result<ApiMessage, untamo_core::ApiError>),
    ResetPassword(Result<ApiMessage, untamo_core::ApiError>),
    Resend(Result<ApiMessage, untamo_core::ApiError>),
    Ping {
        address: String,
        result: Result<(), untamo_core::ApiError>,
    },
    EditProfile {
        generation: u64,
        request: EditUserRequest,
        result: Result<ApiMessage, untamo_core::ApiError>,
    },
    AudioList {
        generation: u64,
        result: Result<Vec<String>, untamo_core::ApiError>,
    },
    AudioLoaded {
        generation: u64,
        name: String,
        result: Result<Vec<u8>, untamo_core::ApiError>,
    },
    AudioPlaying(bool),
    AlarmSynced {
        generation: u64,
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
        generation: u64,
        request_id: u64,
        result: Result<AdminLoginResponse, untamo_core::ApiError>,
    },
    AdminUsers {
        generation: u64,
        result: Result<Vec<AdminUser>, untamo_core::ApiError>,
    },
    AdminAction {
        generation: u64,
        result: Result<Vec<AdminUser>, untamo_core::ApiError>,
    },
    AdminQuotas {
        generation: u64,
        result: Result<QuotaSettings, untamo_core::ApiError>,
    },
    AdminQuotasSaved {
        generation: u64,
        result: Result<QuotaSettings, untamo_core::ApiError>,
    },
    OwnerLoaded {
        generation: u64,
        result: Result<OwnerConfig, untamo_core::ApiError>,
    },
    OwnerSaved {
        generation: u64,
        result: Result<OwnerConfig, untamo_core::ApiError>,
    },
    PushConfig {
        generation: u64,
        result: Result<PushConfig, untamo_core::ApiError>,
    },
}

impl AppEvent {
    pub(crate) fn generation(&self) -> Option<u64> {
        match self {
            Self::Login { generation, .. }
            | Self::SessionChecked { generation, .. }
            | Self::Updated { generation, .. }
            | Self::WebColors { generation, .. }
            | Self::WebColorsSaved { generation, .. }
            | Self::Activated { generation, .. }
            | Self::LoggedOut { generation, .. }
            | Self::DeviceCreated { generation, .. }
            | Self::DeviceUpdated { generation, .. }
            | Self::DeviceDeleted { generation, .. }
            | Self::AlarmCreated { generation, .. }
            | Self::AlarmUpdated { generation, .. }
            | Self::AlarmDeleted { generation, .. }
            | Self::TimerCreated { generation, .. }
            | Self::TimerUpdated { generation, .. }
            | Self::TimerDeleted { generation, .. }
            | Self::OfflineAlarmInserted { generation, .. }
            | Self::OfflineAlarmEdited { generation, .. }
            | Self::Refresh { generation, .. }
            | Self::Action { generation, .. }
            | Self::EditProfile { generation, .. }
            | Self::AudioList { generation, .. }
            | Self::AudioLoaded { generation, .. }
            | Self::AlarmSynced { generation, .. }
            | Self::QrLogin { generation, .. }
            | Self::AdminLogin { generation, .. }
            | Self::AdminUsers { generation, .. }
            | Self::AdminAction { generation, .. }
            | Self::AdminQuotas { generation, .. }
            | Self::AdminQuotasSaved { generation, .. }
            | Self::OwnerLoaded { generation, .. }
            | Self::OwnerSaved { generation, .. }
            | Self::PushConfig { generation, .. } => Some(*generation),
            Self::RegisterCheck { .. }
            | Self::Registered(..)
            | Self::Captcha(..)
            | Self::Forgot(..)
            | Self::ResetPassword(..)
            | Self::Resend(..)
            | Self::Ping { .. }
            | Self::AudioPlaying(..)
            | Self::QrToken(..)
            | Self::CameraPreview { .. }
            | Self::CameraZoomRange { .. }
            | Self::CameraCode { .. }
            | Self::CameraStopped { .. } => None,
        }
    }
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
