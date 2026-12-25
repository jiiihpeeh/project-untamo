use super::UntamoApp;
use crate::app::AppEvent;

impl UntamoApp {
    pub(super) fn handle_settings_event(&mut self, event: AppEvent) {
        if let AppEvent::PushConfig { result, .. } = event {
            self.settings.push.config_loading = false;
            match result {
                Ok(config) => {
                    self.settings.push.config = Some(config);
                    self.settings.push.config_loaded = true;
                    self.settings.push.config_error = None;
                }
                Err(error) => {
                    self.settings.push.config_loaded = false;
                    self.settings.push.config_error = Some(error.message);
                }
            }
        }
    }
}
