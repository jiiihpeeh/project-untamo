use super::UntamoApp;
use crate::app::AppEvent;
use crate::ui::state::*;
use untamo_core::models::*;

impl UntamoApp {
    pub(super) fn handle_audio_event(&mut self, event: AppEvent) {
        match event {
            AppEvent::AudioList { result, .. } => {
                if let Ok(tracks) = result
                    && !tracks.is_empty()
                {
                    self.tracks = tracks;
                }
            }
            AppEvent::AudioLoaded { name, result, .. } => match result {
                Ok(bytes) => {
                    self.cache_audio(&name, &bytes);
                    if self.route == Route::PlayAlarm && !self.audio_playing {
                        let should_play = self
                            .ringing_alarm
                            .as_ref()
                            .and_then(|id| self.state.alarms.iter().find(|a| &a.id == id))
                            .is_some_and(|alarm| alarm.tune == name);
                        if should_play {
                            self.play_alarm_tune(&name);
                        }
                    }
                }
                Err(_) => {
                    if self.session == SessionStatus::Valid {
                        self.notify(
                            ToastKind::Error,
                            "Audio File",
                            format!("Couldn't download a file {name}"),
                        );
                    }
                }
            },
            AppEvent::AudioPlaying(playing) => {
                self.audio_playing = playing;
                if !playing {
                    self.audio_repeat = false;
                }
            }
            _ => {}
        }
    }
}
