use leptos::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::window;

use untamo_core::models::ColorMode;

use super::types::{Store, StoredEnvelope, WebState};

pub(super) fn storage() -> Option<web_sys::Storage> {
    window()?.local_storage().ok().flatten()
}

pub(super) fn load_state() -> WebState {
    let Some(storage) = storage() else {
        return WebState::default();
    };
    let mut state = storage
        .get_item("store")
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<StoredEnvelope>(&raw).ok())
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
        if let Ok(raw) = serde_json::to_string(&envelope) {
            let _ = storage.set_item("store", &raw);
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
