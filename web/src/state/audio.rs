use js_sys::Uint8Array;
use leptos::prelude::*;
use untamo_core::models::AudioFormat;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::HtmlAudioElement;

use crate::api::WebClient;

use super::runtime::{AUDIO, session_generation, session_is_current};
use super::storage::storage;
use super::types::Store;

fn audio_cache_key(name: &str, format: AudioFormat) -> String {
    format!("untamo-audio:{name}.{}", format.extension())
}

fn audio_db_key(name: &str, format: AudioFormat) -> String {
    format!("{name}.{}", format.extension())
}

fn legacy_audio_cache_key(name: &str) -> String {
    format!("untamo-audio:{name}")
}

#[derive(Clone, Debug)]
pub(super) struct AudioClip {
    pub format: AudioFormat,
    pub bytes: Vec<u8>,
}

fn audio_format_supported(format: AudioFormat) -> bool {
    let Ok(audio) = HtmlAudioElement::new() else {
        return false;
    };
    !audio.can_play_type(format.web_can_play_type()).is_empty()
}

fn preferred_audio_formats() -> Vec<AudioFormat> {
    let supported: Vec<AudioFormat> = AudioFormat::ALL
        .into_iter()
        .filter(|format| audio_format_supported(*format))
        .collect();
    if supported.is_empty() {
        vec![AudioFormat::Wav]
    } else {
        supported
    }
}

const AUDIO_DB_OPEN: &str = "const db = await new Promise((resolve, reject) => { const req = indexedDB.open('untamo-audio', 1); req.onupgradeneeded = () => { const db = req.result; if (!db.objectStoreNames.contains('tracks')) db.createObjectStore('tracks'); }; req.onsuccess = () => resolve(req.result); req.onerror = () => reject(req.error); });";

async fn audio_db_get(name: &str) -> Result<JsValue, JsValue> {
    let function = js_sys::Function::new_with_args(
        "name",
        &format!(
            "return (async () => {{ {AUDIO_DB_OPEN} const result = await new Promise((resolve, reject) => {{ const tx = db.transaction('tracks', 'readonly'); const req = tx.objectStore('tracks').get(name); req.onsuccess = () => resolve(req.result ? new Uint8Array(req.result) : null); req.onerror = () => reject(req.error); }}); db.close(); return result; }})()"
        ),
    );
    let promise: js_sys::Promise = function
        .call1(&JsValue::UNDEFINED, &JsValue::from_str(name))?
        .dyn_into()?;
    JsFuture::from(promise).await
}

async fn audio_db_put(name: &str, bytes: &[u8]) -> Result<(), JsValue> {
    let function = js_sys::Function::new_with_args(
        "name, bytes",
        &format!(
            "return (async () => {{ {AUDIO_DB_OPEN} await new Promise((resolve, reject) => {{ const tx = db.transaction('tracks', 'readwrite'); const req = tx.objectStore('tracks').put(bytes, name); req.onsuccess = () => resolve(); req.onerror = () => reject(req.error); }}); db.close(); }})()"
        ),
    );
    let array = Uint8Array::from(bytes);
    let promise: js_sys::Promise = function
        .call2(&JsValue::UNDEFINED, &JsValue::from_str(name), &array.into())?
        .dyn_into()?;
    JsFuture::from(promise).await?;
    Ok(())
}

pub(super) async fn audio_db_clear() -> Result<(), JsValue> {
    let function = js_sys::Function::new_with_args(
        "",
        "return (async () => { for (let i = localStorage.length - 1; i >= 0; i--) { const key = localStorage.key(i); if (key && key.startsWith('untamo-audio:')) localStorage.removeItem(key); } await new Promise((resolve) => { const req = indexedDB.deleteDatabase('untamo-audio'); req.onsuccess = req.onerror = req.onblocked = () => resolve(); }); })()",
    );
    let promise: js_sys::Promise = function.call0(&JsValue::UNDEFINED)?.dyn_into()?;
    JsFuture::from(promise).await?;
    Ok(())
}

pub(super) async fn cached_audio_bytes(name: &str, format: AudioFormat) -> Option<Vec<u8>> {
    let key = audio_db_key(name, format);
    if let Ok(value) = audio_db_get(&key).await
        && !value.is_null()
        && !value.is_undefined()
        && let Ok(array) = value.dyn_into::<Uint8Array>()
    {
        return Some(array.to_vec());
    }
    if format == AudioFormat::Wav
        && let Ok(value) = audio_db_get(name).await
        && !value.is_null()
        && !value.is_undefined()
        && let Ok(array) = value.dyn_into::<Uint8Array>()
    {
        return Some(array.to_vec());
    }
    use base64::Engine as _;
    let storage = storage()?;
    let raw = storage
        .get_item(&audio_cache_key(name, format))
        .ok()
        .flatten();
    let raw = raw.or_else(|| {
        (format == AudioFormat::Wav)
            .then(|| {
                storage
                    .get_item(&legacy_audio_cache_key(name))
                    .ok()
                    .flatten()
            })
            .flatten()
    })?;
    base64::engine::general_purpose::STANDARD.decode(raw).ok()
}

pub(super) async fn cache_audio_bytes(name: &str, format: AudioFormat, bytes: &[u8]) {
    if audio_db_put(&audio_db_key(name, format), bytes)
        .await
        .is_ok()
    {
        return;
    }
    use base64::Engine as _;
    if let Some(storage) = storage() {
        let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
        let _ = storage.set_item(&audio_cache_key(name, format), &encoded);
    }
}

pub(super) async fn load_audio_clip(client: &WebClient, name: &str) -> Option<AudioClip> {
    let formats = preferred_audio_formats();
    for format in &formats {
        if let Some(bytes) = cached_audio_bytes(name, *format).await
            && !bytes.is_empty()
        {
            return Some(AudioClip {
                format: *format,
                bytes,
            });
        }
    }
    for format in &formats {
        if let Ok(bytes) = client.audio_file_format(name, *format).await
            && !bytes.is_empty()
        {
            cache_audio_bytes(name, *format, &bytes).await;
            return Some(AudioClip {
                format: *format,
                bytes,
            });
        }
    }
    if !formats.contains(&AudioFormat::Wav)
        && let Some(bytes) = cached_audio_bytes(name, AudioFormat::Wav).await
        && !bytes.is_empty()
    {
        return Some(AudioClip {
            format: AudioFormat::Wav,
            bytes,
        });
    }
    None
}

pub(super) fn play_audio(clip: &AudioClip, volume: f64) {
    use base64::Engine as _;
    stop_audio();
    let Ok(audio) = HtmlAudioElement::new() else {
        return;
    };
    let src = format!(
        "data:{};base64,{}",
        clip.format.playback_mime_type(),
        base64::engine::general_purpose::STANDARD.encode(&clip.bytes)
    );
    audio.set_src(&src);
    audio.set_loop(true);
    audio.set_volume(volume.clamp(0.0, 1.0));
    let _ = audio.play();
    AUDIO.with(|slot| *slot.borrow_mut() = Some(audio));
}

pub(super) fn stop_audio() {
    AUDIO.with(|slot| {
        if let Some(audio) = slot.borrow_mut().take() {
            let _ = audio.pause();
            audio.set_src("");
        }
    });
}

impl Store {
    pub(super) fn prefetch_alarm_audio(&self) {
        let tunes: Vec<String> = self.data.with_untracked(|data| {
            data.state
                .alarms
                .iter()
                .filter(|alarm| alarm.active)
                .map(|alarm| alarm.tune.clone())
                .collect()
        });
        if tunes.is_empty() || self.data.with_untracked(|data| data.state.token.is_empty()) {
            return;
        }
        let store = *self;
        let generation = session_generation();
        spawn_local(async move {
            let client = store.client();
            let mut seen = std::collections::HashSet::new();
            for tune in tunes {
                if !session_is_current(generation) {
                    return;
                }
                if tune.is_empty() || !seen.insert(tune.clone()) {
                    continue;
                }
                let _ = load_audio_clip(&client, &tune).await;
            }
        });
    }

    pub fn stop_ringing(&self) {
        stop_audio();
        self.data.update(|data| data.ringing_alarm = None);
    }

    pub fn preview_tune(&self, name: String) {
        let store = *self;
        let generation = session_generation();
        spawn_local(async move {
            let clip = store.audio_clip(&name).await;
            if !session_is_current(generation) {
                return;
            }
            if let Some(clip) = clip {
                let volume = store.data.with_untracked(|data| data.state.volume);
                play_audio(&clip, volume);
            }
        });
    }

    pub fn stop_audio(&self) {
        stop_audio();
    }

    async fn audio_clip(&self, name: &str) -> Option<AudioClip> {
        let client = self.client();
        load_audio_clip(&client, name).await
    }

    pub fn refresh_audio_tracks(&self) {
        let store = *self;
        let generation = session_generation();
        spawn_local(async move {
            if let Ok(tracks) = store.client().audio_list().await
                && session_is_current(generation)
            {
                store.data.update(|data| data.audio_tracks = tracks);
            }
        });
    }
}
