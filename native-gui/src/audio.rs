#[cfg(not(target_os = "android"))]
mod native {
    use std::io::Cursor;
    use std::sync::mpsc::{self, RecvTimeoutError, Sender};
    use std::time::Duration;

    use rodio::source::Source;
    use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player};

    use crate::app::{AppEvent, EventSender};

    pub enum AudioCommand {
        Play {
            track: String,
            bytes: Vec<u8>,
            volume: f32,
            repeat: bool,
        },
        Stop,
        SetVolume(f32),
    }

    #[derive(Clone)]
    pub struct AudioHandle {
        tx: Sender<AudioCommand>,
    }

    impl AudioHandle {
        pub fn spawn(events: EventSender) -> Self {
            let (tx, rx) = mpsc::channel();
            let spawn_result = std::thread::Builder::new()
                .name("untamo-audio".to_owned())
                .spawn(move || audio_thread(rx, events));
            if let Err(err) = spawn_result {
                tracing::error!("failed to start audio thread: {err}");
            }
            Self { tx }
        }

        pub fn play(&self, track: &str, bytes: Vec<u8>, volume: f32, repeat: bool) {
            let _ = self.tx.send(AudioCommand::Play {
                track: track.to_owned(),
                bytes,
                volume: volume.clamp(0.0, 1.0),
                repeat,
            });
        }

        pub fn stop(&self) {
            let _ = self.tx.send(AudioCommand::Stop);
        }

        pub fn set_volume(&self, volume: f32) {
            let _ = self
                .tx
                .send(AudioCommand::SetVolume(volume.clamp(0.0, 1.0)));
        }
    }

    fn audio_thread(rx: mpsc::Receiver<AudioCommand>, events: EventSender) {
        let mut stream: Option<MixerDeviceSink> = None;
        let mut player: Option<Player> = None;

        loop {
            match rx.recv_timeout(Duration::from_millis(80)) {
                Ok(AudioCommand::Play {
                    track,
                    bytes,
                    volume,
                    repeat,
                }) => {
                    if stream.is_none() {
                        match DeviceSinkBuilder::open_default_sink() {
                            Ok(opened) => stream = Some(opened),
                            Err(err) => {
                                tracing::warn!("failed to open audio device: {err}");
                                let _ = track;
                                events.send(AppEvent::AudioPlaying(false));
                                continue;
                            }
                        }
                    }
                    if let Some(previous) = player.take() {
                        previous.stop();
                    }
                    let decoder = match Decoder::try_from(Cursor::new(bytes)) {
                        Ok(decoder) => decoder,
                        Err(err) => {
                            tracing::warn!("failed to decode audio track {track}: {err}");
                            events.send(AppEvent::AudioPlaying(false));
                            continue;
                        }
                    };
                    let Some(stream) = stream.as_ref() else {
                        events.send(AppEvent::AudioPlaying(false));
                        continue;
                    };
                    let next_player = Player::connect_new(stream.mixer());
                    if repeat {
                        next_player.append(decoder.repeat_infinite());
                    } else {
                        next_player.append(decoder);
                    }
                    next_player.set_volume(volume);
                    player = Some(next_player);
                    events.send(AppEvent::AudioPlaying(true));
                }
                Ok(AudioCommand::Stop) => {
                    if let Some(previous) = player.take() {
                        previous.stop();
                    }
                    events.send(AppEvent::AudioPlaying(false));
                }
                Ok(AudioCommand::SetVolume(volume)) => {
                    if let Some(active) = &player {
                        active.set_volume(volume);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    if let Some(active) = &player
                        && active.empty()
                    {
                        player = None;
                        events.send(AppEvent::AudioPlaying(false));
                    }
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
    }
}

#[allow(unsafe_code)]
#[cfg(target_os = "android")]
mod android {
    use std::sync::Mutex;

    use jni::JNIEnv;
    use jni::objects::JObject;
    use jni::sys::jboolean;

    use crate::app::{AppEvent, EventSender};
    use crate::platform;

    static AUDIO_EVENTS: Mutex<Option<EventSender>> = Mutex::new(None);

    #[derive(Clone)]
    pub struct AudioHandle;

    impl AudioHandle {
        pub fn spawn(events: EventSender) -> Self {
            if let Ok(mut slot) = AUDIO_EVENTS.lock() {
                *slot = Some(events);
            }
            Self
        }

        pub fn play(&self, track: &str, bytes: Vec<u8>, volume: f32, repeat: bool) {
            platform::android_audio_play(track, &bytes, volume.clamp(0.0, 1.0), repeat);
        }

        pub fn stop(&self) {
            platform::android_audio_stop();
        }

        pub fn set_volume(&self, volume: f32) {
            platform::android_audio_set_volume(volume.clamp(0.0, 1.0));
        }
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_untamo_app_AudioPlaybackService_nativeOnAudioPlaying(
        _env: JNIEnv,
        _this: JObject,
        playing: jboolean,
    ) {
        if let Ok(slot) = AUDIO_EVENTS.lock()
            && let Some(events) = slot.as_ref()
        {
            events.send(AppEvent::AudioPlaying(playing != 0));
        }
    }
}

#[cfg(not(target_os = "android"))]
pub use native::AudioHandle;

#[cfg(target_os = "android")]
pub use android::AudioHandle;
