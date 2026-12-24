use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use eframe::egui::{self, Context, Id, Response};
use jni::JNIEnv;
use jni::objects::{JObject, JString, JValue};
use jni::sys::{jboolean, jint, jobject};

use super::insets::system_insets;
use super::{ANDROID_APP, request_repaint};

#[derive(Clone, Debug)]
pub(super) struct ImeState {
    pub text: String,
    pub selection_start: usize,
    pub selection_end: usize,
    pub dismiss: bool,
}

#[derive(Clone, Debug)]
struct ImeSync {
    id: u64,
    text: String,
    selection_start: usize,
    selection_end: usize,
    password: bool,
}

static IME_PENDING: Mutex<Option<ImeState>> = Mutex::new(None);
static IME_ACTIVE_ID: AtomicU64 = AtomicU64::new(0);
static IME_LAST_SYNC: Mutex<Option<ImeSync>> = Mutex::new(None);

static LAST_IME_HEIGHT: AtomicU32 = AtomicU32::new(0);

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_untamo_app_MainActivity_nativeOnImeState(
    mut env: JNIEnv,
    _this: JObject,
    text: JString,
    selection_start: jint,
    selection_end: jint,
    _composing_start: jint,
    _composing_end: jint,
    dismiss: jboolean,
) {
    let text: String = match env.get_string(&text) {
        Ok(value) => value.into(),
        Err(_) => return,
    };
    let state = ImeState {
        text,
        selection_start: selection_start.max(0) as usize,
        selection_end: selection_end.max(0) as usize,
        dismiss: dismiss != 0,
    };
    if let Ok(mut pending) = IME_PENDING.lock() {
        *pending = Some(state);
    }
    request_repaint();
}

fn utf16_to_char_index(text: &str, utf16_index: usize) -> usize {
    let mut units = 0usize;
    for (char_index, ch) in text.chars().enumerate() {
        if units >= utf16_index {
            return char_index;
        }
        units += ch.len_utf16();
    }
    text.chars().count()
}

fn char_to_utf16_index(text: &str, char_index: usize) -> usize {
    text.chars()
        .take(char_index)
        .map(char::len_utf16)
        .sum::<usize>()
}

fn sync_ime_state(text: &str, selection_start: usize, selection_end: usize, password: bool) {
    let app = ANDROID_APP
        .lock()
        .ok()
        .and_then(|slot| slot.as_ref().cloned());
    let Some(app) = app else {
        return;
    };
    let text = text.to_owned();
    let callback_app = app.clone();
    app.run_on_java_main_thread(Box::new(move || {
        let vm =
            unsafe { jni::JavaVM::from_raw(callback_app.vm_as_ptr().cast::<jni::sys::JavaVM>()) };
        let Ok(vm) = vm else {
            return;
        };
        let mut env = match vm.attach_current_thread() {
            Ok(env) => env,
            Err(err) => {
                tracing::warn!("attach_current_thread failed: {err:?}");
                return;
            }
        };
        let result = (|| -> jni::errors::Result<()> {
            let activity_ptr = callback_app.activity_as_ptr() as jobject;
            let activity = unsafe { JObject::from_raw(activity_ptr) };
            let jtext = env.new_string(&text)?;
            env.call_method(
                &activity,
                "setImeState",
                "(Ljava/lang/String;IIZ)V",
                &[
                    JValue::Object(&jtext),
                    JValue::Int(selection_start as jint),
                    JValue::Int(selection_end as jint),
                    JValue::Bool(u8::from(password)),
                ],
            )?;
            Ok(())
        })();
        if let Err(err) = result {
            tracing::warn!("setImeState failed: {err:?}");
        }
    }));
}

pub(crate) fn ime_widget(
    ctx: &Context,
    id: Id,
    response: &Response,
    value: &mut String,
    password: bool,
) {
    let id_value = id.value();
    let ime_height = system_insets().ime;
    let previous_ime_height =
        f32::from_bits(LAST_IME_HEIGHT.swap(ime_height.max(0.0).to_bits(), Ordering::Relaxed));
    if response.gained_focus() || (response.has_focus() && ime_height > previous_ime_height + 1.0) {
        response.scroll_to_me(Some(egui::Align::Center));
    }
    if response.gained_focus() {
        IME_ACTIVE_ID.store(id_value, Ordering::Relaxed);
        if let Ok(mut pending) = IME_PENDING.lock() {
            *pending = None;
        }
        if let Ok(mut sync) = IME_LAST_SYNC.lock() {
            *sync = None;
        }
    }
    if response.has_focus() {
        if IME_ACTIVE_ID.load(Ordering::Relaxed) != id_value {
            IME_ACTIVE_ID.store(id_value, Ordering::Relaxed);
            if let Ok(mut pending) = IME_PENDING.lock() {
                *pending = None;
            }
            if let Ok(mut sync) = IME_LAST_SYNC.lock() {
                *sync = None;
            }
        }

        let pending = IME_PENDING.lock().ok().and_then(|mut slot| slot.take());
        if let Some(state) = pending {
            let text = state.text;
            let selection_start = utf16_to_char_index(&text, state.selection_start);
            let selection_end = utf16_to_char_index(&text, state.selection_end);
            *value = text.clone();
            if let Some(mut edit_state) = egui::TextEdit::load_state(ctx, id) {
                edit_state
                    .cursor
                    .set_char_range(Some(egui::text::CCursorRange::two(
                        egui::text::CCursor::new(selection_start),
                        egui::text::CCursor::new(selection_end),
                    )));
                egui::TextEdit::store_state(ctx, id, edit_state);
            }
            if let Ok(mut sync) = IME_LAST_SYNC.lock() {
                *sync = Some(ImeSync {
                    id: id_value,
                    text: value.clone(),
                    selection_start: state.selection_start,
                    selection_end: state.selection_end,
                    password,
                });
            }
            if state.dismiss {
                if password {
                    ctx.memory_mut(|memory| memory.surrender_focus(id));
                } else {
                    ctx.memory_mut(|memory| memory.move_focus(egui::FocusDirection::Next));
                }
            }
            ctx.request_repaint();
            return;
        }

        let cursor =
            egui::TextEdit::load_state(ctx, id).and_then(|state| state.cursor.char_range());
        let (primary, secondary) = cursor
            .map(|range| (range.primary.index.0, range.secondary.index.0))
            .unwrap_or_else(|| {
                let end = value.chars().count();
                (end, end)
            });
        let selection_start = char_to_utf16_index(value, secondary);
        let selection_end = char_to_utf16_index(value, primary);
        let needs_sync = match IME_LAST_SYNC.lock().ok().and_then(|slot| slot.clone()) {
            Some(sync) => {
                sync.id != id_value
                    || sync.text != *value
                    || sync.selection_start != selection_start
                    || sync.selection_end != selection_end
                    || sync.password != password
            }
            None => true,
        };
        if needs_sync {
            if let Ok(mut sync) = IME_LAST_SYNC.lock() {
                *sync = Some(ImeSync {
                    id: id_value,
                    text: value.clone(),
                    selection_start,
                    selection_end,
                    password,
                });
            }
            sync_ime_state(value, selection_start, selection_end, password);
        }
    } else if response.lost_focus() && IME_ACTIVE_ID.load(Ordering::Relaxed) == id_value {
        IME_ACTIVE_ID.store(0, Ordering::Relaxed);
        if let Ok(mut sync) = IME_LAST_SYNC.lock() {
            *sync = None;
        }
    }
}
