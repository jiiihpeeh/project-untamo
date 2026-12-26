use base64::Engine as _;
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::window;

use untamo_core::models::ColorMode;

use super::types::{Store, StoredEnvelope, WebState};

const STORE_KEY: &str = "store";

pub(super) fn storage() -> Option<web_sys::Storage> {
    window()?.local_storage().ok().flatten()
}

pub(super) fn encode_envelope(envelope: &StoredEnvelope) -> Result<String, String> {
    let mut bytes = Vec::new();
    ciborium::into_writer(envelope, &mut bytes).map_err(|err| err.to_string())?;
    Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
}

pub(super) fn decode_envelope(raw: &str) -> Option<StoredEnvelope> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(raw).ok()?;
    ciborium::from_reader(bytes.as_slice()).ok()
}

pub(super) fn load_state() -> WebState {
    let Some(storage) = storage() else {
        return WebState::default();
    };
    let mut state = storage
        .get_item(STORE_KEY)
        .ok()
        .flatten()
        .and_then(|raw| decode_envelope(&raw))
        .map(|envelope| envelope.state)
        .unwrap_or_default();
    if let Ok(Some(theme)) = storage.get_item("ui-theme")
        && let Some(mode) = match theme.as_str() {
            "light" => Some(ColorMode::Light),
            "dark" => Some(ColorMode::Dark),
            "system" => Some(ColorMode::System),
            _ => None,
        }
    {
        state.color_mode = mode;
    }
    state.is_light = resolve_light(&state.color_mode);
    state
}

pub(super) fn resolve_light(mode: &ColorMode) -> bool {
    match mode {
        ColorMode::Light => true,
        ColorMode::Dark => false,
        ColorMode::System => window()
            .and_then(|w| w.match_media("(prefers-color-scheme: dark)").ok())
            .flatten()
            .map(|mq| !mq.matches())
            .unwrap_or(true),
    }
}

pub(super) fn apply_theme(state: &WebState) {
    let Some(document) = window().and_then(|w| w.document()) else {
        return;
    };
    let dark = !resolve_light(&state.color_mode);
    if let Some(root) = document.document_element() {
        let _ = root.class_list().toggle_with_force("dark", dark);
        let _ = root.set_attribute("data-theme", if dark { "dark" } else { "light" });
        if let Ok(root) = root.dyn_into::<web_sys::HtmlElement>() {
            let _ = root
                .style()
                .set_property("background-color", &state.card_colors.background);
            let _ = root
                .style()
                .set_property("--root-bg", &state.card_colors.background);
        }
    }
    if let Some(body) = document.body() {
        let _ = body.class_list().toggle_with_force("dark", dark);
        let _ = body
            .style()
            .set_property("background-color", &state.card_colors.background);
    }
}

pub(super) fn persist(store: Store) {
    let state = store.data.with_untracked(|data| data.state.clone());
    if let Some(storage) = storage() {
        let envelope = StoredEnvelope {
            state: state.clone(),
            version: 0,
        };
        if let Ok(raw) = encode_envelope(&envelope) {
            let _ = storage.set_item(STORE_KEY, &raw);
        }
        let theme = match state.color_mode {
            ColorMode::Light => "light",
            ColorMode::Dark => "dark",
            ColorMode::System => "system",
        };
        let _ = storage.set_item("ui-theme", theme);
    }
    apply_theme(&state);
}
