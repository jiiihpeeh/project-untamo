use super::UntamoApp;
use crate::app::AppEvent;
use crate::ui::state::*;

impl UntamoApp {
    pub(super) fn handle_timers_event(&mut self, event: AppEvent) {
        match event {
            AppEvent::TimerCreated { timer, result, .. } => match result {
                Ok(saved) => {
                    if let Some(existing) = self
                        .state
                        .timers
                        .iter_mut()
                        .find(|item| item.id == saved.id)
                    {
                        *existing = saved;
                    } else {
                        self.state.timers.push(saved);
                    }
                    self.save();
                    self.notify(ToastKind::Success, "Timer", "Timer saved");
                }
                Err(_) => {
                    self.notify(
                        ToastKind::Error,
                        "Timer",
                        format!("Could not save timer {}", timer.title),
                    );
                }
            },
            AppEvent::TimerUpdated { timer, result, .. } => match result {
                Ok(saved) => {
                    if let Some(existing) = self
                        .state
                        .timers
                        .iter_mut()
                        .find(|item| item.id == saved.id)
                    {
                        *existing = saved;
                    } else {
                        self.state.timers.push(saved);
                    }
                    self.save();
                }
                Err(_) => {
                    self.notify(
                        ToastKind::Error,
                        "Timer",
                        format!("Could not update timer {}", timer.title),
                    );
                }
            },
            AppEvent::TimerDeleted { id, result, .. } => match result {
                Ok(_) => {
                    self.state.timers.retain(|timer| timer.id != id);
                    self.finished_timers.retain(|timer| timer.id != id);
                    if self.finished_timers.is_empty() && self.ringing_alarm.is_none() {
                        self.stop_audio();
                    }
                    self.save();
                    self.notify(ToastKind::Success, "Timer", "Timer deleted");
                }
                Err(_) => self.notify(ToastKind::Error, "Timer", "Could not delete timer"),
            },
            _ => {}
        }
    }
}
