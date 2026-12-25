use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use web_sys::{HtmlAudioElement, WebSocket};

thread_local! {
    pub(super) static ACTION_SOCKET: RefCell<Option<WebSocket>> = const { RefCell::new(None) };
    pub(super) static ACTION_SOCKET_GENERATION: Cell<u64> = const { Cell::new(0) };
    pub(super) static SESSION_GENERATION: Cell<u64> = const { Cell::new(0) };
    pub(super) static AUDIO: RefCell<Option<HtmlAudioElement>> = const { RefCell::new(None) };
    pub(super) static REFRESHING: RefCell<bool> = const { RefCell::new(false) };
    pub(super) static ACTION_JSON_FALLBACK: RefCell<bool> = const { RefCell::new(false) };
    pub(super) static BACKGROUND_REFRESHING: Cell<bool> = const { Cell::new(false) };
    pub(super) static LAST_BACKGROUND_REFRESH_MS: Cell<i64> = const { Cell::new(0) };
    pub(super) static LAST_SESSION_RETRY_MS: Cell<i64> = const { Cell::new(0) };
    pub(super) static LAST_REFRESH_ATTEMPT_MS: Cell<i64> = const { Cell::new(0) };
    pub(super) static LAST_RUNG_DUE: RefCell<HashMap<String, i64>> = RefCell::new(HashMap::new());
}

/// Current session generation. Incremented whenever account state is cleared or
/// replaced so late async responses from a previous session can be ignored.
pub(super) fn session_generation() -> u64 {
    SESSION_GENERATION.with(|generation| generation.get())
}

pub(super) fn bump_session_generation() -> u64 {
    SESSION_GENERATION.with(|generation| {
        let next = generation.get().wrapping_add(1);
        generation.set(next);
        next
    })
}

pub(super) fn session_is_current(generation: u64) -> bool {
    SESSION_GENERATION.with(|current| current.get() == generation)
}
