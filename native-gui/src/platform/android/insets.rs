use std::sync::atomic::{AtomicU32, Ordering};

use super::super::SystemInsets;

static TOP: AtomicU32 = AtomicU32::new(0);
static BOTTOM: AtomicU32 = AtomicU32::new(0);
static LEFT: AtomicU32 = AtomicU32::new(0);
static RIGHT: AtomicU32 = AtomicU32::new(0);
static IME: AtomicU32 = AtomicU32::new(0);

fn store(slot: &AtomicU32, value: f32) {
    slot.store(value.max(0.0).to_bits(), Ordering::Relaxed);
}

fn load(slot: &AtomicU32) -> f32 {
    f32::from_bits(slot.load(Ordering::Relaxed))
}

/// Called from MainActivity's WindowInsets listener with values in dp.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_untamo_app_MainActivity_nativeSetInsets(
    _env: *mut core::ffi::c_void,
    _this: *mut core::ffi::c_void,
    top: f32,
    bottom: f32,
    left: f32,
    right: f32,
    ime: f32,
) {
    store(&TOP, top);
    store(&BOTTOM, bottom);
    store(&LEFT, left);
    store(&RIGHT, right);
    store(&IME, ime);
}

pub(crate) fn system_insets() -> SystemInsets {
    SystemInsets {
        top: load(&TOP),
        bottom: load(&BOTTOM),
        left: load(&LEFT),
        right: load(&RIGHT),
        ime: load(&IME),
    }
}
