use eframe::egui::Context;

use untamo_core::PersistedState;
use untamo_core::models::SessionStatus;

use crate::ui::state::Route;

use super::UntamoApp;

impl UntamoApp {
    pub(crate) fn navigate(&mut self, route: Route) {
        if route == self.route {
            return;
        }
        self.history.push(self.route);
        if self.history.len() > 64 {
            self.history.remove(0);
        }
        self.route = route;
        self.alarm_pop = false;
        self.admin.show_pop = false;
    }

    pub(crate) fn redirect(&mut self, route: Route) {
        self.route = route;
        self.alarm_pop = false;
        self.admin.show_pop = false;
    }

    pub(crate) fn go_back(&mut self) -> bool {
        if self.emoji.picker_open {
            self.emoji.picker_open = false;
            self.emoji.target = None;
            self.emoji.anchor = None;
            return true;
        }
        if self.qr.pair_open {
            self.qr.pair_open = false;
            self.qr.fetching = false;
            return true;
        }
        if self.qr.login_open {
            self.stop_qr_camera();
            self.qr.login_open = false;
            self.qr.login_error = None;
            return true;
        }
        if self.delete_alarm.open {
            self.delete_alarm.open = false;
            return true;
        }
        if self.alarm_editor.timepicker_open {
            self.alarm_editor.timepicker_open = false;
            return true;
        }
        if self.alarm_editor.open {
            self.alarm_editor.open = false;
            return true;
        }
        if self.delete_device.open {
            self.delete_device.open = false;
            return true;
        }
        if self.edit_device.open {
            self.edit_device.open = false;
            return true;
        }
        if self.add_device.open {
            self.add_device.open = false;
            return true;
        }
        if self.show_device_menu {
            self.show_device_menu = false;
            return true;
        }
        if self.alarm_pop {
            self.alarm_pop = false;
            return true;
        }
        if self.show_server {
            self.show_server = false;
            return true;
        }
        if self.show_forgot {
            self.show_forgot = false;
            return true;
        }
        if self.show_resend {
            self.show_resend = false;
            return true;
        }
        if self.settings.show {
            self.settings.show = false;
            return true;
        }
        if self.colors.open {
            self.colors.open = false;
            return true;
        }
        if self.profile.open {
            self.profile.open = false;
            return true;
        }
        if self.user_menu.show {
            self.user_menu.show = false;
            return true;
        }
        if let Some(previous) = self.history.pop() {
            self.route = previous;
            return true;
        }
        false
    }

    pub(crate) fn handle_notification_route(&mut self) {
        if let Some((route_name, _reminder_id)) = crate::platform::take_notification_route()
            && let Some(route) = notification_route_from_name(&route_name)
        {
            self.pending_notification_route = Some(route);
        }
        let Some(route) = self.pending_notification_route else {
            return;
        };
        if self.state.token.is_empty() && !self.state.guest {
            self.pending_notification_route = None;
            return;
        }
        if matches!(self.session, SessionStatus::Valid | SessionStatus::Guest) {
            self.pending_notification_route = None;
            self.navigate(route);
        }
    }

    pub(crate) fn handle_launch_ring_alarm(&mut self, ctx: &Context) {
        let Some(alarm_id) = self.launch_ring_alarm.take() else {
            return;
        };
        let current_device = self.state.current_device.clone();
        let Some(alarm) = self
            .state
            .alarms
            .iter()
            .find(|alarm| {
                alarm.id == alarm_id
                    && alarm.active
                    && current_device
                        .as_ref()
                        .is_some_and(|device| alarm.devices.contains(device))
            })
            .cloned()
        else {
            return;
        };
        self.start_ringing(ctx, alarm);
    }

    pub(crate) fn any_modal_open(&self) -> bool {
        self.settings.show
            || self.colors.open
            || self.profile.open
            || self.user_menu.show
            || self.user_menu.show_about
            || self.user_menu.show_logout
            || self.user_menu.show_clear_settings
            || self.user_menu.show_guest_login_confirm
            || self.user_menu.show_change_colors
            || self.user_menu.show_admin_login
            || self.show_server
            || self.show_forgot
            || self.show_resend
            || self.show_device_menu
            || self.add_device.open
            || self.edit_device.open
            || self.delete_device.open
            || self.alarm_editor.open
            || self.delete_alarm.open
            || self.qr.pair_open
            || self.qr.login_open
            || self.emoji.picker_open
            || self.task.show
    }
}

pub(crate) fn cached_session_route(state: &PersistedState) -> Route {
    if state.current_device.is_some() {
        Route::Alarms
    } else {
        Route::Welcome
    }
}

pub(crate) fn notification_route_from_name(name: &str) -> Option<Route> {
    match name.trim().to_ascii_lowercase().as_str() {
        "alarms" => Some(Route::Alarms),
        "timers" => Some(Route::Timers),
        "stopwatch" => Some(Route::Stopwatch),
        _ => None,
    }
}
