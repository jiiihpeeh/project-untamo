use eframe::egui::Context;

use crate::app::AppEvent;

use super::UntamoApp;

mod admin;
mod alarms;
mod audio;
mod auth;
mod devices;
mod qr;
mod settings;
mod sync;
mod timers;

impl UntamoApp {
    pub(crate) fn handle_event(&mut self, ctx: &Context, event: AppEvent) {
        if let Some(generation) = event.generation()
            && generation != self.auth_generation
        {
            return;
        }
        match &event {
            AppEvent::Login { .. }
            | AppEvent::SessionChecked { .. }
            | AppEvent::RegisterCheck { .. }
            | AppEvent::Registered { .. }
            | AppEvent::Captcha { .. }
            | AppEvent::Activated { .. }
            | AppEvent::LoggedOut { .. }
            | AppEvent::Refresh { .. }
            | AppEvent::Forgot { .. }
            | AppEvent::ResetPassword { .. }
            | AppEvent::Resend { .. }
            | AppEvent::Ping { .. }
            | AppEvent::EditProfile { .. } => self.handle_auth_event(event),
            AppEvent::Updated { .. }
            | AppEvent::WebColors { .. }
            | AppEvent::WebColorsSaved { .. }
            | AppEvent::Action { .. } => self.handle_sync_event(event),
            AppEvent::DeviceCreated { .. }
            | AppEvent::DeviceUpdated { .. }
            | AppEvent::DeviceDeleted { .. } => self.handle_devices_event(event),
            AppEvent::AlarmCreated { .. }
            | AppEvent::AlarmUpdated { .. }
            | AppEvent::OfflineAlarmInserted { .. }
            | AppEvent::OfflineAlarmEdited { .. }
            | AppEvent::AlarmDeleted { .. }
            | AppEvent::AlarmSynced { .. } => self.handle_alarms_event(event),
            AppEvent::TimerCreated { .. }
            | AppEvent::TimerUpdated { .. }
            | AppEvent::TimerDeleted { .. } => self.handle_timers_event(event),
            AppEvent::AudioList { .. }
            | AppEvent::AudioLoaded { .. }
            | AppEvent::AudioPlaying { .. } => self.handle_audio_event(event),
            AppEvent::QrToken { .. }
            | AppEvent::QrLogin { .. }
            | AppEvent::CameraPreview { .. }
            | AppEvent::CameraZoomRange { .. }
            | AppEvent::CameraCode { .. }
            | AppEvent::CameraStopped { .. } => self.handle_qr_event(ctx, event),
            AppEvent::AdminLogin { .. }
            | AppEvent::AdminUsers { .. }
            | AppEvent::AdminAction { .. }
            | AppEvent::AdminQuotas { .. }
            | AppEvent::AdminQuotasSaved { .. }
            | AppEvent::OwnerLoaded { .. }
            | AppEvent::OwnerSaved { .. } => self.handle_admin_event(event),
            AppEvent::PushConfig { .. } => self.handle_settings_event(event),
        }
    }
}
