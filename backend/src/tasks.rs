use std::collections::HashSet;

use laravel::config::Config;
use laravel::prelude::*;
use laravel::task::Ticks;

use crate::models::{Alarm, Device, QueuedEmail, Session};
use crate::services::emailer;
use crate::services::push::{PushService, cleanup_orphan_subscriptions};
use crate::services::settings::Settings;
use crate::services::ws_hub::WsHub;
use crate::support::now_ms;

pub fn register(ticks: &mut Ticks, _config: &Config) {
    ticks
        .every(5.minutes(), send_unsent_emails)
        .name("send-unsent-emails")
        .immediately();
    ticks
        .every(30.minutes(), remove_old_sessions)
        .name("remove-old-sessions")
        .immediately();
    ticks
        .every(15.minutes(), remove_alarms_with_no_devices)
        .name("remove-alarms-with-no-devices")
        .immediately();
}

async fn send_unsent_emails(settings: Inject<Settings>) -> laravel::Result<()> {
    let emails = QueuedEmail::query().get().await?;
    for email in emails {
        let sent = emailer::send_email(&settings, &email.subject, &email.body, &email.user).await;
        if sent {
            QueuedEmail::query()
                .filter(QueuedEmail::id.eq(email.id))
                .delete()
                .await?;
        }
    }
    Ok(())
}

async fn remove_old_sessions(push: Inject<PushService>) -> laravel::Result<()> {
    let now = now_ms();
    Session::query().filter(Session::time.lt(now)).delete().await?;
    cleanup_orphan_subscriptions().await?;
    push.cleanup_bridge_registrations().await?;
    Ok(())
}

pub async fn remove_alarms_with_no_devices(ws_hub: Inject<WsHub>) -> laravel::Result<()> {
    cleanup_alarms_with_no_devices(&ws_hub).await
}

pub async fn cleanup_alarms_with_no_devices(ws_hub: &WsHub) -> laravel::Result<()> {
    let devices = Device::query().get().await?;
    let device_ids: HashSet<String> = devices.into_iter().map(|device| device.id).collect();
    let alarms = Alarm::query().get().await?;
    for alarm in alarms {
        let referenced: Vec<String> = serde_json::from_str(&alarm.devices).unwrap_or_default();
        if referenced.iter().all(|device_id| !device_ids.contains(device_id)) {
            Alarm::query()
                .filter(Alarm::id.eq(&alarm.id) & Alarm::user.eq(&alarm.user))
                .delete()
                .await?;
            ws_hub.broadcast_all(&alarm.user, "alarmDelete", &alarm.id);
        }
    }
    Ok(())
}
