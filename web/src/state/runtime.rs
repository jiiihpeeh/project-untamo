use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use web_sys::{HtmlAudioElement, WebSocket};

thread_local! {
    pub(super) static ACTION_SOCKET: RefCell<Option<WebSocket>> = const { RefCell::new(None) };
    pub(super) static ACTION_SOCKET_GENERATION: Cell<u64> = const { Cell::new(0) };
    pub(super) static AUDIO: RefCell<Option<HtmlAudioElement>> = const { RefCell::new(None) };
    pub(super) static REFRESHING: RefCell<bool> = const { RefCell::new(false) };
    pub(super) static ACTION_JSON_FALLBACK: RefCell<bool> = const { RefCell::new(false) };
    pub(super) static BACKGROUND_REFRESHING: Cell<bool> = const { Cell::new(false) };
    pub(super) static LAST_BACKGROUND_REFRESH_MS: Cell<i64> = const { Cell::new(0) };
    pub(super) static LAST_SESSION_RETRY_MS: Cell<i64> = const { Cell::new(0) };
    pub(super) static LAST_REFRESH_ATTEMPT_MS: Cell<i64> = const { Cell::new(0) };
    pub(super) static LAST_RUNG_DUE: RefCell<HashMap<String, i64>> = RefCell::new(HashMap::new());
}
