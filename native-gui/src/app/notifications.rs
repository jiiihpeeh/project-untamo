use chrono::Local;

use untamo_core::models::NotificationType;

use crate::ui::state::{Toast, ToastKind};

use super::UntamoApp;

impl UntamoApp {
    pub(crate) fn notify(
        &mut self,
        kind: ToastKind,
        title: impl Into<String>,
        description: impl Into<String>,
    ) {
        if self.state.notification_type == NotificationType::None {
            return;
        }
        let title = title.into();
        let description = description.into();

        let show_os = matches!(
            self.state.notification_type,
            NotificationType::Desktop | NotificationType::Both
        );
        let show_toast = matches!(
            self.state.notification_type,
            NotificationType::Toast | NotificationType::Both
        );
        let os_shown = show_os && crate::platform::desktop_notify(&title, &description);
        if show_toast || (show_os && !os_shown) {
            self.push_toast(kind, title, description);
        }
    }

    pub(crate) fn push_toast(&mut self, kind: ToastKind, title: String, description: String) {
        let id = self.next_toast_id;
        self.next_toast_id += 1;
        self.toasts.push(Toast {
            id,
            kind,
            title,
            description,
            expires_at: Local::now().timestamp_millis() + 4000,
        });
    }
}
