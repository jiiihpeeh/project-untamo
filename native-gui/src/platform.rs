#![allow(unsafe_code)]
// JNI bridge required by the Android host; keep unsafe confined to this file.

#[derive(Clone, Copy, Debug, Default)]
pub struct SystemInsets {
    pub top: f32,
    pub bottom: f32,
    pub left: f32,
    pub right: f32,
    pub ime: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AndroidAlarmActionKind {
    Snooze,
    Stop,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AndroidAlarmAction {
    pub kind: AndroidAlarmActionKind,
    pub alarm_id: String,
}

#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AndroidPermissionStatus {
    pub notifications_allowed: bool,
    pub full_screen_allowed: bool,
    pub exact_alarm_allowed: bool,
    pub alarm_channel_allowed: bool,
    pub battery_unrestricted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveExportOutcome {
    Saved(String),
    Cancelled,
    Failed(String),
    Pending,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayAction {
    Toggle,
    Show,
    Quit,
}

#[cfg(not(target_os = "android"))]
mod desktop;

#[cfg(target_os = "android")]
mod android {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, AtomicU32, AtomicU64, Ordering};

    use eframe::egui::{self, Context, Id, Response};
    use jni::JNIEnv;
    use jni::objects::{JClass, JObject, JString, JValue};
    use jni::sys::{jboolean, jfloat, jint, jlong, jobject, jstring};

    use super::SystemInsets;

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

    static ANDROID_APP: Mutex<Option<winit::platform::android::activity::AndroidApp>> =
        Mutex::new(None);
    static EGUI_CONTEXT: Mutex<Option<egui::Context>> = Mutex::new(None);
    static IME_PENDING: Mutex<Option<ImeState>> = Mutex::new(None);
    static IME_ACTIVE_ID: AtomicU64 = AtomicU64::new(0);
    static IME_LAST_SYNC: Mutex<Option<ImeSync>> = Mutex::new(None);
    static BACK_REQUESTED: AtomicBool = AtomicBool::new(false);
    static CAMERA_PERMISSION_RESULT: AtomicI32 = AtomicI32::new(0);
    static LAUNCH_ALARM_ID: Mutex<Option<String>> = Mutex::new(None);
    static ALARM_ACTION: Mutex<Option<super::AndroidAlarmAction>> = Mutex::new(None);
    static NOTIFICATION_ROUTE: Mutex<Option<(String, String)>> = Mutex::new(None);
    static PERMISSION_STATUS: Mutex<Option<String>> = Mutex::new(None);
    static EXPORT_SAVE_RESULTS: Mutex<Vec<super::SaveExportOutcome>> = Mutex::new(Vec::new());

    #[derive(Default)]
    struct QrScanState {
        code: Option<String>,
        error: Option<String>,
        started: Option<f32>,
        zoom: Option<(f32, f32)>,
    }

    static QR_SCAN_STATE: Mutex<QrScanState> = Mutex::new(QrScanState {
        code: None,
        error: None,
        started: None,
        zoom: None,
    });
    static QR_PREVIEW_RECT: Mutex<Option<(f32, f32, f32, f32)>> = Mutex::new(None);
    static LAST_IME_HEIGHT: AtomicU32 = AtomicU32::new(0);
    static ANDROID_VM: AtomicPtr<core::ffi::c_void> = AtomicPtr::new(std::ptr::null_mut());
    static STATE_SECRET_CLASS: Mutex<Option<jni::objects::GlobalRef>> = Mutex::new(None);

    pub(super) fn init_state_crypto(vm_ptr: *mut jni::sys::JavaVM) {
        if vm_ptr.is_null() {
            return;
        }
        ANDROID_VM.store(vm_ptr.cast(), Ordering::Release);
        let Ok(vm) = (unsafe { jni::JavaVM::from_raw(vm_ptr) }) else {
            return;
        };
        let Ok(mut env) = vm.get_env() else {
            return;
        };
        let Ok(class) = env.find_class("com/untamo/app/StateSecretBox") else {
            return;
        };
        let Ok(global) = env.new_global_ref(class) else {
            return;
        };
        if let Ok(mut slot) = STATE_SECRET_CLASS.lock() {
            *slot = Some(global);
        }
        untamo_core::state::storage::set_android_secret_codec(
            encrypt_state_secret,
            decrypt_state_secret,
        );
    }

    fn call_state_secret(method: &str, value: &str) -> Option<String> {
        let vm_ptr = ANDROID_VM.load(Ordering::Acquire);
        if vm_ptr.is_null() {
            return None;
        }
        let vm = unsafe { jni::JavaVM::from_raw(vm_ptr.cast()) }.ok()?;
        let mut env = vm.attach_current_thread().ok()?;
        let class_ref = STATE_SECRET_CLASS
            .lock()
            .ok()
            .and_then(|slot| slot.clone())?;
        let class = unsafe { JClass::from_raw(class_ref.as_obj().as_raw()) };
        let input = env.new_string(value).ok()?;
        let result = env
            .call_static_method(
                class,
                method,
                "(Ljava/lang/String;)Ljava/lang/String;",
                &[JValue::Object(&input)],
            )
            .ok()?;
        let obj = result.l().ok()?;
        if obj.is_null() {
            return None;
        }
        let jstr = JString::from(obj);
        env.get_string(&jstr).ok().map(Into::into)
    }

    fn encrypt_state_secret(value: &str) -> Option<String> {
        call_state_secret("encrypt", value)
    }

    fn decrypt_state_secret(value: &str) -> Option<String> {
        call_state_secret("decrypt", value)
    }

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

    pub(super) fn system_insets() -> SystemInsets {
        SystemInsets {
            top: load(&TOP),
            bottom: load(&BOTTOM),
            left: load(&LEFT),
            right: load(&RIGHT),
            ime: load(&IME),
        }
    }

    pub(super) fn init(app: winit::platform::android::activity::AndroidApp, ctx: egui::Context) {
        if let Ok(mut slot) = ANDROID_APP.lock() {
            *slot = Some(app);
        }
        if let Ok(mut slot) = EGUI_CONTEXT.lock() {
            *slot = Some(ctx);
        }
    }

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

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_untamo_app_MainActivity_nativeRequestBack(
        _env: JNIEnv,
        _this: JObject,
    ) {
        BACK_REQUESTED.store(true, Ordering::Relaxed);
        request_repaint();
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_untamo_app_MainActivity_nativeOnCameraPermission(
        _env: JNIEnv,
        _this: JObject,
        granted: jboolean,
    ) {
        CAMERA_PERMISSION_RESULT.store(if granted != 0 { 1 } else { 2 }, Ordering::Relaxed);
        request_repaint();
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_untamo_app_MainActivity_nativeOnAlarmLaunch(
        mut env: JNIEnv,
        _this: JObject,
        alarm_id: JString,
    ) {
        if let Ok(value) = env.get_string(&alarm_id)
            && let Ok(mut slot) = LAUNCH_ALARM_ID.lock()
        {
            *slot = Some(value.into());
        }
        request_repaint();
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_untamo_app_AlarmNativeKt_nativeOnAlarmAction(
        mut env: JNIEnv,
        _class: JClass,
        action: JString,
        alarm_id: JString,
    ) -> jboolean {
        let Ok(action) = env.get_string(&action) else {
            return 0;
        };
        let Ok(alarm_id) = env.get_string(&alarm_id) else {
            return 0;
        };
        let action: String = action.into();
        let alarm_id: String = alarm_id.into();
        let kind = match action.as_str() {
            "snooze" => super::AndroidAlarmActionKind::Snooze,
            "stop" => super::AndroidAlarmActionKind::Stop,
            _ => return 0,
        };
        if let Ok(mut launch) = LAUNCH_ALARM_ID.lock()
            && launch.as_deref() == Some(alarm_id.as_str())
        {
            *launch = None;
        }
        let ui_alive = EGUI_CONTEXT.lock().ok().is_some_and(|slot| slot.is_some());
        if !ui_alive {
            return 0;
        }
        if let Ok(mut slot) = ALARM_ACTION.lock() {
            *slot = Some(super::AndroidAlarmAction {
                kind,
                alarm_id: alarm_id.clone(),
            });
        }
        request_repaint();
        1
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_untamo_app_MainActivity_nativeOnPermissionStatus(
        mut env: JNIEnv,
        _this: JObject,
        status: JString,
    ) {
        if let Ok(value) = env.get_string(&status)
            && let Ok(mut slot) = PERMISSION_STATUS.lock()
        {
            *slot = Some(value.into());
        }
        request_repaint();
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_untamo_app_MainActivity_nativeOnExportSaveResult(
        mut env: JNIEnv,
        _this: JObject,
        result: JString,
        location: JString,
    ) {
        let result: String = env
            .get_string(&result)
            .map(|value| value.into())
            .unwrap_or_default();
        let location: String = env
            .get_string(&location)
            .map(|value| value.into())
            .unwrap_or_default();
        let outcome = match result.as_str() {
            "saved" => super::SaveExportOutcome::Saved(location),
            "cancelled" => super::SaveExportOutcome::Cancelled,
            _ => super::SaveExportOutcome::Failed(if location.is_empty() {
                "Export failed".to_owned()
            } else {
                location
            }),
        };
        if let Ok(mut queue) = EXPORT_SAVE_RESULTS.lock() {
            queue.push(outcome);
        }
        request_repaint();
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_untamo_app_MainActivity_nativeOnQrScanned(
        mut env: JNIEnv,
        _this: JObject,
        code: JString,
    ) {
        if let Ok(value) = env.get_string(&code)
            && let Ok(mut state) = QR_SCAN_STATE.lock()
        {
            state.code = Some(value.into());
        }
        request_repaint();
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_untamo_app_MainActivity_nativeOnQrScanStarted(
        _env: JNIEnv,
        _this: JObject,
        max_zoom: jfloat,
    ) {
        if let Ok(mut state) = QR_SCAN_STATE.lock() {
            state.started = Some(max_zoom);
        }
        request_repaint();
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_untamo_app_MainActivity_nativeOnQrZoomChanged(
        _env: JNIEnv,
        _this: JObject,
        zoom: jfloat,
        max_zoom: jfloat,
    ) {
        if let Ok(mut state) = QR_SCAN_STATE.lock() {
            state.zoom = Some((zoom, max_zoom));
        }
        request_repaint();
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_untamo_app_MainActivity_nativeOnQrScanFailed(
        mut env: JNIEnv,
        _this: JObject,
        message: JString,
    ) {
        let message: String = env
            .get_string(&message)
            .map(|value| value.into())
            .unwrap_or_default();
        tracing::warn!("Android QR scanner failed: {message}");
        if let Ok(mut state) = QR_SCAN_STATE.lock() {
            state.error = Some(if message.is_empty() {
                "Could not start the camera.".to_owned()
            } else {
                message
            });
        }
        request_repaint();
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_untamo_app_MainActivity_nativeOnNotificationRoute(
        mut env: JNIEnv,
        _this: JObject,
        route: JString,
        reminder_id: JString,
    ) {
        let route: String = env
            .get_string(&route)
            .map(|value| value.into())
            .unwrap_or_default();
        if route.trim().is_empty() {
            return;
        }
        let reminder_id: String = env
            .get_string(&reminder_id)
            .map(|value| value.into())
            .unwrap_or_default();
        if let Ok(mut slot) = NOTIFICATION_ROUTE.lock() {
            *slot = Some((route, reminder_id));
        }
        request_repaint();
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_untamo_app_AlarmNativeKt_nativeComputeNextReminder(
        mut env: JNIEnv,
        _class: JClass,
        state_json: JString,
    ) -> jstring {
        let Ok(state_json) = env.get_string(&state_json) else {
            return std::ptr::null_mut();
        };
        let state_json: String = state_json.into();
        let result = crate::alarm_bridge::next_reminder_json(
            &state_json,
            chrono::Local::now().timestamp_millis(),
        );
        match env.new_string(result) {
            Ok(value) => value.into_raw(),
            Err(_) => std::ptr::null_mut(),
        }
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_untamo_app_AlarmNativeKt_nativeReminderDue(
        mut env: JNIEnv,
        _class: JClass,
        state_json: JString,
        timer_id: JString,
    ) -> jboolean {
        let Ok(state_json) = env.get_string(&state_json) else {
            return 0;
        };
        let Ok(timer_id) = env.get_string(&timer_id) else {
            return 0;
        };
        let state_json: String = state_json.into();
        let timer_id: String = timer_id.into();
        let due = crate::alarm_bridge::reminder_due(
            &state_json,
            &timer_id,
            chrono::Local::now().timestamp_millis(),
        );
        if due { 1 } else { 0 }
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_untamo_app_AlarmNativeKt_nativeComputeNextAlarm(
        mut env: JNIEnv,
        _class: JClass,
        state_json: JString,
        mode: jint,
        alarm_id: JString,
        due_at: jlong,
    ) -> jstring {
        let Ok(state_json) = env.get_string(&state_json) else {
            return std::ptr::null_mut();
        };
        let Ok(alarm_id) = env.get_string(&alarm_id) else {
            return std::ptr::null_mut();
        };
        let state_json: String = state_json.into();
        let alarm_id: String = alarm_id.into();
        let result = match mode {
            0 => crate::alarm_bridge::next_alarm_json(&state_json, chrono::Local::now()),
            1 => crate::alarm_bridge::next_alarm_catch_up_json(&state_json, chrono::Local::now()),
            2 => {
                if crate::alarm_bridge::alarm_is_current(&state_json, &alarm_id, due_at) {
                    "1".to_owned()
                } else {
                    "0".to_owned()
                }
            }
            _ => String::new(),
        };
        match env.new_string(result) {
            Ok(value) => value.into_raw(),
            Err(_) => std::ptr::null_mut(),
        }
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_untamo_app_AlarmNativeKt_nativeComputeNextAlarmWithFired(
        mut env: JNIEnv,
        _class: JClass,
        state_json: JString,
        fired_json: JString,
    ) -> jstring {
        let Ok(state_json) = env.get_string(&state_json) else {
            return std::ptr::null_mut();
        };
        let Ok(fired_json) = env.get_string(&fired_json) else {
            return std::ptr::null_mut();
        };
        let state_json: String = state_json.into();
        let fired_json: String = fired_json.into();
        let result = crate::alarm_bridge::next_alarm_catch_up_json_with_fired(
            &state_json,
            chrono::Local::now(),
            &fired_json,
        );
        match env.new_string(result) {
            Ok(value) => value.into_raw(),
            Err(_) => std::ptr::null_mut(),
        }
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_untamo_app_AlarmNativeKt_nativeIsAlarmCurrentWithSnapshot(
        mut env: JNIEnv,
        _class: JClass,
        state_json: JString,
        alarm_id: JString,
        due_at: jlong,
        scheduled_modified: jlong,
    ) -> jboolean {
        let Ok(state_json) = env.get_string(&state_json) else {
            return 0;
        };
        let Ok(alarm_id) = env.get_string(&alarm_id) else {
            return 0;
        };
        let state_json: String = state_json.into();
        let alarm_id: String = alarm_id.into();
        if crate::alarm_bridge::alarm_is_current_with_snapshot(
            &state_json,
            &alarm_id,
            due_at,
            scheduled_modified,
        ) {
            1
        } else {
            0
        }
    }

    fn request_repaint() {
        if let Ok(ctx) = EGUI_CONTEXT.lock()
            && let Some(ctx) = ctx.as_ref()
        {
            ctx.request_repaint();
        }
    }

    fn call_activity_no_args(method: &'static str) {
        let app = ANDROID_APP
            .lock()
            .ok()
            .and_then(|slot| slot.as_ref().cloned());
        let Some(app) = app else {
            return;
        };
        let callback_app = app.clone();
        app.run_on_java_main_thread(Box::new(move || {
            let vm = unsafe {
                jni::JavaVM::from_raw(callback_app.vm_as_ptr().cast::<jni::sys::JavaVM>())
            };
            let Ok(vm) = vm else {
                return;
            };
            let Ok(mut env) = vm.attach_current_thread() else {
                return;
            };
            let activity_ptr = callback_app.activity_as_ptr() as jobject;
            let activity = unsafe { JObject::from_raw(activity_ptr) };
            if let Err(err) = env.call_method(&activity, method, "()V", &[]) {
                tracing::warn!("{method} failed: {err:?}");
            }
        }));
    }

    pub(super) fn haptic_feedback() {
        call_activity_no_args("hapticFeedback");
    }

    pub(super) fn save_export_file(
        filename: &str,
        mime_type: &str,
        bytes: &[u8],
    ) -> Result<super::SaveExportOutcome, String> {
        let app = ANDROID_APP
            .lock()
            .ok()
            .and_then(|slot| slot.as_ref().cloned())
            .ok_or_else(|| "Android app is not ready".to_owned())?;
        let filename = filename.to_owned();
        let mime_type = mime_type.to_owned();
        let bytes = bytes.to_vec();
        let (tx, rx) = std::sync::mpsc::channel();
        let callback_app = app.clone();
        app.run_on_java_main_thread(Box::new(move || {
            let result = (|| -> jni::errors::Result<()> {
                let vm = unsafe {
                    jni::JavaVM::from_raw(callback_app.vm_as_ptr().cast::<jni::sys::JavaVM>())
                }?;
                let mut env = vm.attach_current_thread()?;
                let activity_ptr = callback_app.activity_as_ptr() as jobject;
                let activity = unsafe { JObject::from_raw(activity_ptr) };
                let jfilename = env.new_string(&filename)?;
                let jmime = env.new_string(&mime_type)?;
                let jbytes = env.byte_array_from_slice(&bytes)?;
                env.call_method(
                    &activity,
                    "saveExportFile",
                    "(Ljava/lang/String;Ljava/lang/String;[B)V",
                    &[
                        JValue::Object(&jfilename),
                        JValue::Object(&jmime),
                        JValue::Object(&jbytes),
                    ],
                )?;
                Ok(())
            })();
            let _ = tx.send(result.map_err(|err| err.to_string()));
        }));
        match rx.recv_timeout(std::time::Duration::from_secs(2)) {
            Ok(Ok(())) => Ok(super::SaveExportOutcome::Pending),
            Ok(Err(error)) => Err(format!("Could not open save dialog: {error}")),
            Err(_) => Err("Could not open save dialog".to_owned()),
        }
    }

    pub(super) fn share_export_file(
        filename: &str,
        mime_type: &str,
        bytes: &[u8],
    ) -> Result<(), String> {
        let app = ANDROID_APP
            .lock()
            .ok()
            .and_then(|slot| slot.as_ref().cloned())
            .ok_or_else(|| "Android app is not ready".to_owned())?;
        let filename = filename.to_owned();
        let mime_type = mime_type.to_owned();
        let bytes = bytes.to_vec();
        let (tx, rx) = std::sync::mpsc::channel();
        let callback_app = app.clone();
        app.run_on_java_main_thread(Box::new(move || {
            let result = (|| -> jni::errors::Result<()> {
                let vm = unsafe {
                    jni::JavaVM::from_raw(callback_app.vm_as_ptr().cast::<jni::sys::JavaVM>())
                }?;
                let mut env = vm.attach_current_thread()?;
                let activity_ptr = callback_app.activity_as_ptr() as jobject;
                let activity = unsafe { JObject::from_raw(activity_ptr) };
                let jfilename = env.new_string(&filename)?;
                let jmime = env.new_string(&mime_type)?;
                let jbytes = env.byte_array_from_slice(&bytes)?;
                env.call_method(
                    &activity,
                    "shareExportFile",
                    "(Ljava/lang/String;Ljava/lang/String;[B)V",
                    &[
                        JValue::Object(&jfilename),
                        JValue::Object(&jmime),
                        JValue::Object(&jbytes),
                    ],
                )?;
                Ok(())
            })();
            let _ = tx.send(result.map_err(|err| err.to_string()));
        }));
        match rx.recv_timeout(std::time::Duration::from_secs(2)) {
            Ok(Ok(())) => Ok(()),
            Ok(Err(error)) => Err(format!("Could not open share sheet: {error}")),
            Err(_) => Err("Could not open share sheet".to_owned()),
        }
    }

    pub(super) fn take_export_save_result() -> Option<super::SaveExportOutcome> {
        EXPORT_SAVE_RESULTS.lock().ok().and_then(|mut queue| {
            if queue.is_empty() {
                None
            } else {
                Some(queue.remove(0))
            }
        })
    }

    pub(super) fn start_qr_scan() {
        reset_qr_scan_state();
        call_activity_no_args("startQrScan");
    }

    pub(super) fn stop_qr_scan() {
        call_activity_no_args("stopQrScan");
    }

    pub(super) fn reset_qr_scan_state() {
        if let Ok(mut state) = QR_SCAN_STATE.lock() {
            *state = QrScanState::default();
        }
    }

    pub(super) fn set_qr_scan_zoom(zoom: f32) {
        let app = ANDROID_APP
            .lock()
            .ok()
            .and_then(|slot| slot.as_ref().cloned());
        let Some(app) = app else {
            return;
        };
        let callback_app = app.clone();
        app.run_on_java_main_thread(Box::new(move || {
            let result = (|| -> jni::errors::Result<()> {
                let vm = unsafe {
                    jni::JavaVM::from_raw(callback_app.vm_as_ptr().cast::<jni::sys::JavaVM>())
                }?;
                let mut env = vm.attach_current_thread()?;
                let activity_ptr = callback_app.activity_as_ptr() as jobject;
                let activity = unsafe { JObject::from_raw(activity_ptr) };
                env.call_method(&activity, "setQrZoom", "(F)V", &[JValue::Float(zoom)])?;
                Ok(())
            })();
            if let Err(err) = result {
                tracing::warn!("setQrZoom failed: {err:?}");
            }
        }));
    }

    pub(super) fn set_qr_preview_rect(x: f32, y: f32, width: f32, height: f32) {
        let changed = match QR_PREVIEW_RECT.lock() {
            Ok(mut last) => {
                let changed = match *last {
                    Some((lx, ly, lw, lh)) => {
                        (lx - x).abs() > 0.5
                            || (ly - y).abs() > 0.5
                            || (lw - width).abs() > 0.5
                            || (lh - height).abs() > 0.5
                    }
                    None => true,
                };
                if changed {
                    *last = Some((x, y, width, height));
                }
                changed
            }
            Err(_) => false,
        };
        if !changed {
            return;
        }
        let app = ANDROID_APP
            .lock()
            .ok()
            .and_then(|slot| slot.as_ref().cloned());
        let Some(app) = app else {
            return;
        };
        let callback_app = app.clone();
        app.run_on_java_main_thread(Box::new(move || {
            let result = (|| -> jni::errors::Result<()> {
                let vm = unsafe {
                    jni::JavaVM::from_raw(callback_app.vm_as_ptr().cast::<jni::sys::JavaVM>())
                }?;
                let mut env = vm.attach_current_thread()?;
                let activity_ptr = callback_app.activity_as_ptr() as jobject;
                let activity = unsafe { JObject::from_raw(activity_ptr) };
                env.call_method(
                    &activity,
                    "setQrPreviewRect",
                    "(FFFF)V",
                    &[
                        JValue::Float(x),
                        JValue::Float(y),
                        JValue::Float(width),
                        JValue::Float(height),
                    ],
                )?;
                Ok(())
            })();
            if let Err(err) = result {
                tracing::warn!("setQrPreviewRect failed: {err:?}");
            }
        }));
    }

    pub(super) fn take_qr_code() -> Option<String> {
        QR_SCAN_STATE
            .lock()
            .ok()
            .and_then(|mut state| state.code.take())
    }

    pub(super) fn take_qr_started() -> Option<f32> {
        QR_SCAN_STATE
            .lock()
            .ok()
            .and_then(|mut state| state.started.take())
    }

    pub(super) fn take_qr_error() -> Option<String> {
        QR_SCAN_STATE
            .lock()
            .ok()
            .and_then(|mut state| state.error.take())
    }

    pub(super) fn take_qr_zoom() -> Option<(f32, f32)> {
        QR_SCAN_STATE
            .lock()
            .ok()
            .and_then(|mut state| state.zoom.take())
    }

    pub(super) fn request_camera_permission() {
        call_activity_no_args("requestCameraPermission");
    }

    pub(super) fn take_camera_permission_result() -> Option<bool> {
        let value = CAMERA_PERMISSION_RESULT.swap(0, Ordering::Relaxed);
        match value {
            1 => Some(true),
            2 => Some(false),
            _ => None,
        }
    }

    pub(super) fn clear_camera_permission_result() {
        CAMERA_PERMISSION_RESULT.store(0, Ordering::Relaxed);
    }

    pub(super) fn take_back_request() -> bool {
        BACK_REQUESTED.swap(false, Ordering::Relaxed)
    }

    pub(super) fn take_launch_alarm() -> Option<String> {
        LAUNCH_ALARM_ID.lock().ok().and_then(|mut slot| slot.take())
    }

    pub(super) fn take_notification_route() -> Option<(String, String)> {
        NOTIFICATION_ROUTE
            .lock()
            .ok()
            .and_then(|mut slot| slot.take())
    }

    pub(super) fn take_alarm_action() -> Option<super::AndroidAlarmAction> {
        ALARM_ACTION.lock().ok().and_then(|mut slot| slot.take())
    }

    pub(super) fn permission_status_json() -> Option<String> {
        PERMISSION_STATUS.lock().ok().and_then(|slot| slot.clone())
    }

    pub(super) fn show_alarm_over_lock_screen() {
        call_activity_no_args("showAlarmOverLockScreen");
    }

    pub(super) fn request_permission_status() {
        call_activity_no_args("requestPermissionStatus");
    }

    pub(super) fn open_full_screen_intent_settings() {
        call_activity_no_args("openFullScreenIntentSettings");
    }

    pub(super) fn open_exact_alarm_settings() {
        call_activity_no_args("openExactAlarmSettings");
    }

    pub(super) fn open_battery_optimization_settings() {
        call_activity_no_args("openBatteryOptimizationSettings");
    }

    pub(super) fn open_alarm_channel_settings() {
        call_activity_no_args("openAlarmChannelSettings");
    }

    pub(super) fn ensure_baseline_sync() {
        call_activity_no_args("ensureBaselineSync");
    }

    pub(super) fn cancel_baseline_sync() {
        call_activity_no_args("cancelBaselineSync");
    }

    pub(super) fn schedule_baseline_sync_now() {
        call_activity_no_args("scheduleBaselineSyncNow");
    }

    pub(super) fn reschedule_alarm() {
        call_activity_no_args("rescheduleAlarm");
    }

    pub(super) fn clear_alarm_notification() {
        call_activity_no_args("clearAlarmNotification");
    }

    pub(super) fn request_push_enable() {
        call_activity_no_args("requestPushEnable");
    }

    pub(super) fn request_push_disable() {
        call_activity_no_args("requestPushDisable");
    }

    pub(super) fn request_push_status() {
        call_activity_no_args("requestPushStatus");
    }

    pub(super) fn show_notification(title: &str, body: &str) -> bool {
        let app = ANDROID_APP
            .lock()
            .ok()
            .and_then(|slot| slot.as_ref().cloned());
        let Some(app) = app else {
            return false;
        };
        let title = title.to_owned();
        let body = body.to_owned();
        let (tx, rx) = std::sync::mpsc::channel();
        let callback_app = app.clone();
        app.run_on_java_main_thread(Box::new(move || {
            let mut shown = false;
            let vm = unsafe {
                jni::JavaVM::from_raw(callback_app.vm_as_ptr().cast::<jni::sys::JavaVM>())
            };
            if let Ok(vm) = vm
                && let Ok(mut env) = vm.attach_current_thread()
            {
                let result = env.with_local_frame(8, |env| -> jni::errors::Result<bool> {
                    let activity_ptr = callback_app.activity_as_ptr() as jobject;
                    let activity = unsafe { JObject::from_raw(activity_ptr) };
                    let jtitle = env.new_string(&title)?;
                    let jbody = env.new_string(&body)?;
                    let value = env.call_method(
                        &activity,
                        "showAppNotification",
                        "(Ljava/lang/String;Ljava/lang/String;)Z",
                        &[JValue::Object(&jtitle), JValue::Object(&jbody)],
                    )?;
                    Ok(value.z().unwrap_or(false))
                });
                match result {
                    Ok(value) => shown = value,
                    Err(err) => tracing::warn!("showAppNotification failed: {err:?}"),
                }
            }
            let _ = tx.send(shown);
        }));
        rx.recv_timeout(std::time::Duration::from_millis(750))
            .unwrap_or(false)
    }

    pub(super) fn request_notification_permission() {
        call_activity_no_args("requestNotificationPermission");
    }

    fn call_activity_bytes_audio(
        method: &'static str,
        track: &str,
        bytes: &[u8],
        volume: f32,
        repeat: bool,
    ) {
        let app = ANDROID_APP
            .lock()
            .ok()
            .and_then(|slot| slot.as_ref().cloned());
        let Some(app) = app else {
            return;
        };
        let track = track.to_owned();
        let bytes = bytes.to_vec();
        let callback_app = app.clone();
        app.run_on_java_main_thread(Box::new(move || {
            let vm = unsafe {
                jni::JavaVM::from_raw(callback_app.vm_as_ptr().cast::<jni::sys::JavaVM>())
            };
            let Ok(vm) = vm else {
                return;
            };
            let Ok(mut env) = vm.attach_current_thread() else {
                return;
            };
            let result = env.with_local_frame(16, |env| -> jni::errors::Result<()> {
                let activity_ptr = callback_app.activity_as_ptr() as jobject;
                let activity = unsafe { JObject::from_raw(activity_ptr) };
                let jtrack = env.new_string(&track)?;
                let jbytes = env.byte_array_from_slice(&bytes)?;
                env.call_method(
                    &activity,
                    method,
                    "(Ljava/lang/String;[BFZ)V",
                    &[
                        JValue::Object(&jtrack),
                        JValue::Object(&jbytes),
                        JValue::Float(volume),
                        JValue::Bool(u8::from(repeat)),
                    ],
                )?;
                Ok(())
            });
            if let Err(err) = result {
                tracing::warn!("{method} failed: {err:?}");
            }
        }));
    }

    pub(super) fn audio_play(track: &str, bytes: &[u8], volume: f32, repeat: bool) {
        call_activity_bytes_audio("playAudio", track, bytes, volume, repeat);
    }

    pub(super) fn audio_stop() {
        call_activity_float_method("stopAudio", None);
    }

    pub(super) fn audio_set_volume(volume: f32) {
        call_activity_float_method("setAudioVolume", Some(volume));
    }

    fn call_activity_float_method(method: &'static str, value: Option<f32>) {
        let app = ANDROID_APP
            .lock()
            .ok()
            .and_then(|slot| slot.as_ref().cloned());
        let Some(app) = app else {
            return;
        };
        let callback_app = app.clone();
        app.run_on_java_main_thread(Box::new(move || {
            let vm = unsafe {
                jni::JavaVM::from_raw(callback_app.vm_as_ptr().cast::<jni::sys::JavaVM>())
            };
            let Ok(vm) = vm else {
                return;
            };
            let Ok(mut env) = vm.attach_current_thread() else {
                return;
            };
            let result = env.with_local_frame(8, |env| -> jni::errors::Result<()> {
                let activity_ptr = callback_app.activity_as_ptr() as jobject;
                let activity = unsafe { JObject::from_raw(activity_ptr) };
                if let Some(value) = value {
                    env.call_method(&activity, method, "(F)V", &[JValue::Float(value)])?;
                } else {
                    env.call_method(&activity, method, "()V", &[])?;
                }
                Ok(())
            });
            if let Err(err) = result {
                tracing::warn!("{method} failed: {err:?}");
            }
        }));
    }

    pub(super) fn move_task_to_back() {
        let app = ANDROID_APP
            .lock()
            .ok()
            .and_then(|slot| slot.as_ref().cloned());
        let Some(app) = app else {
            return;
        };
        let callback_app = app.clone();
        app.run_on_java_main_thread(Box::new(move || {
            let vm = unsafe {
                jni::JavaVM::from_raw(callback_app.vm_as_ptr().cast::<jni::sys::JavaVM>())
            };
            let Ok(vm) = vm else {
                return;
            };
            let Ok(mut env) = vm.attach_current_thread() else {
                return;
            };
            let activity_ptr = callback_app.activity_as_ptr() as jobject;
            let activity = unsafe { JObject::from_raw(activity_ptr) };
            if let Err(err) =
                env.call_method(&activity, "moveTaskToBack", "(Z)Z", &[JValue::Bool(1)])
            {
                tracing::warn!("moveTaskToBack failed: {err:?}");
            }
        }));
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
            let vm = unsafe {
                jni::JavaVM::from_raw(callback_app.vm_as_ptr().cast::<jni::sys::JavaVM>())
            };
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

    pub(super) fn clipboard_get_text() -> Option<String> {
        let app = ANDROID_APP
            .lock()
            .ok()
            .and_then(|slot| slot.as_ref().cloned())?;
        let (tx, rx) = std::sync::mpsc::channel();
        let callback_app = app.clone();
        app.run_on_java_main_thread(Box::new(move || {
            let result = (|| -> Option<String> {
                let vm = unsafe {
                    jni::JavaVM::from_raw(callback_app.vm_as_ptr().cast::<jni::sys::JavaVM>())
                }
                .ok()?;
                let mut env = vm.attach_current_thread().ok()?;
                let activity_ptr = callback_app.activity_as_ptr() as jobject;
                let activity = unsafe { JObject::from_raw(activity_ptr) };
                let value = env
                    .call_method(&activity, "getClipboardText", "()Ljava/lang/String;", &[])
                    .ok()?;
                let obj = value.l().ok()?;
                let jstr = JString::from(obj);
                let text: String = env.get_string(&jstr).ok()?.into();
                if text.is_empty() { None } else { Some(text) }
            })();
            let _ = tx.send(result);
        }));
        rx.recv_timeout(std::time::Duration::from_millis(750))
            .ok()
            .flatten()
    }

    pub(super) fn clipboard_set_text(text: &str) {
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
            let vm = unsafe {
                jni::JavaVM::from_raw(callback_app.vm_as_ptr().cast::<jni::sys::JavaVM>())
            };
            let Ok(vm) = vm else {
                return;
            };
            let Ok(mut env) = vm.attach_current_thread() else {
                return;
            };
            let result = (|| -> jni::errors::Result<()> {
                let activity_ptr = callback_app.activity_as_ptr() as jobject;
                let activity = unsafe { JObject::from_raw(activity_ptr) };
                let jtext = env.new_string(&text)?;
                env.call_method(
                    &activity,
                    "setClipboardText",
                    "(Ljava/lang/String;)V",
                    &[JValue::Object(&jtext)],
                )?;
                Ok(())
            })();
            if let Err(err) = result {
                tracing::warn!("setClipboardText failed: {err:?}");
            }
        }));
    }

    pub(super) fn ime_widget(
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
        if response.gained_focus()
            || (response.has_focus() && ime_height > previous_ime_height + 1.0)
        {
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
}

pub fn system_insets() -> SystemInsets {
    #[cfg(target_os = "android")]
    {
        android::system_insets()
    }
    #[cfg(not(target_os = "android"))]
    {
        SystemInsets::default()
    }
}

#[cfg(target_os = "android")]
pub fn init_android_state_crypto(vm: *mut jni::sys::JavaVM) {
    android::init_state_crypto(vm);
}

#[cfg(target_os = "android")]
pub fn init_android(
    app: winit::platform::android::activity::AndroidApp,
    ctx: eframe::egui::Context,
) {
    android::init(app, ctx);
}

pub fn ime_widget(
    _ctx: &eframe::egui::Context,
    _id: eframe::egui::Id,
    _response: &eframe::egui::Response,
    _value: &mut String,
    _password: bool,
) {
    #[cfg(target_os = "android")]
    {
        android::ime_widget(_ctx, _id, _response, _value, _password);
    }
}

/// Read text from the platform clipboard for the text-field context menu.
pub fn clipboard_text() -> Option<String> {
    #[cfg(target_os = "android")]
    {
        android::clipboard_get_text()
    }
    #[cfg(not(target_os = "android"))]
    {
        let mut clipboard = arboard::Clipboard::new().ok()?;
        clipboard
            .get_text()
            .ok()
            .map(|text| text.replace("\r\n", "\n"))
            .filter(|text| !text.is_empty())
    }
}

/// Copy text to the platform clipboard. On desktop this uses egui's normal
/// OutputCommand path; on Android egui-winit has no OS clipboard backend, so
/// call the Activity's ClipboardManager directly.
pub fn copy_text(ctx: &eframe::egui::Context, text: String) {
    #[cfg(target_os = "android")]
    {
        let _ = ctx;
        android::clipboard_set_text(&text);
    }
    #[cfg(not(target_os = "android"))]
    {
        ctx.copy_text(text);
    }
}

pub fn camera_permission_required() -> bool {
    cfg!(target_os = "android")
}

pub fn request_camera_permission() {
    #[cfg(target_os = "android")]
    android::request_camera_permission();
}

pub fn take_camera_permission_result() -> Option<bool> {
    #[cfg(target_os = "android")]
    {
        android::take_camera_permission_result()
    }
    #[cfg(not(target_os = "android"))]
    {
        None
    }
}

pub fn clear_camera_permission_result() {
    #[cfg(target_os = "android")]
    android::clear_camera_permission_result();
}

pub fn take_back_request() -> bool {
    #[cfg(target_os = "android")]
    {
        android::take_back_request()
    }
    #[cfg(not(target_os = "android"))]
    {
        false
    }
}

pub fn move_task_to_back() {
    #[cfg(target_os = "android")]
    android::move_task_to_back();
}

pub fn android_haptic_feedback() {
    #[cfg(target_os = "android")]
    android::haptic_feedback();
}

pub fn android_audio_play(track: &str, bytes: &[u8], volume: f32, repeat: bool) {
    #[cfg(target_os = "android")]
    android::audio_play(track, bytes, volume, repeat);
    #[cfg(not(target_os = "android"))]
    let _ = (track, bytes, volume, repeat);
}

pub fn android_audio_stop() {
    #[cfg(target_os = "android")]
    android::audio_stop();
}

pub fn android_audio_set_volume(volume: f32) {
    #[cfg(target_os = "android")]
    android::audio_set_volume(volume);
    #[cfg(not(target_os = "android"))]
    let _ = volume;
}

pub fn take_launch_alarm() -> Option<String> {
    #[cfg(target_os = "android")]
    {
        android::take_launch_alarm()
    }
    #[cfg(not(target_os = "android"))]
    {
        None
    }
}

pub fn take_notification_route() -> Option<(String, String)> {
    #[cfg(target_os = "android")]
    {
        android::take_notification_route()
    }
    #[cfg(not(target_os = "android"))]
    {
        None
    }
}

pub fn android_reschedule_alarm() {
    #[cfg(target_os = "android")]
    android::reschedule_alarm();
}

pub fn android_clear_alarm_notification() {
    #[cfg(target_os = "android")]
    android::clear_alarm_notification();
}

pub fn take_android_alarm_action() -> Option<AndroidAlarmAction> {
    #[cfg(target_os = "android")]
    {
        android::take_alarm_action()
    }
    #[cfg(not(target_os = "android"))]
    {
        None
    }
}

pub fn android_permission_status() -> Option<AndroidPermissionStatus> {
    #[cfg(target_os = "android")]
    {
        android::permission_status_json()
            .and_then(|json| serde_json::from_str::<AndroidPermissionStatus>(&json).ok())
    }
    #[cfg(not(target_os = "android"))]
    {
        None
    }
}

pub fn android_request_permission_status() {
    #[cfg(target_os = "android")]
    android::request_permission_status();
}

pub fn android_show_alarm_over_lock_screen() {
    #[cfg(target_os = "android")]
    android::show_alarm_over_lock_screen();
}

pub fn android_open_full_screen_intent_settings() {
    #[cfg(target_os = "android")]
    android::open_full_screen_intent_settings();
}

pub fn android_open_exact_alarm_settings() {
    #[cfg(target_os = "android")]
    android::open_exact_alarm_settings();
}

pub fn android_open_battery_optimization_settings() {
    #[cfg(target_os = "android")]
    android::open_battery_optimization_settings();
}

pub fn android_open_alarm_channel_settings() {
    #[cfg(target_os = "android")]
    android::open_alarm_channel_settings();
}

pub fn android_ensure_baseline_sync() {
    #[cfg(target_os = "android")]
    android::ensure_baseline_sync();
}

pub fn android_cancel_baseline_sync() {
    #[cfg(target_os = "android")]
    android::cancel_baseline_sync();
}

pub fn android_schedule_baseline_sync_now() {
    #[cfg(target_os = "android")]
    android::schedule_baseline_sync_now();
}

pub fn push_supported() -> bool {
    cfg!(target_os = "android")
}

pub fn android_request_push_enable() {
    #[cfg(target_os = "android")]
    android::request_push_enable();
}

pub fn android_request_push_disable() {
    #[cfg(target_os = "android")]
    android::request_push_disable();
}

pub fn android_request_push_status() {
    #[cfg(target_os = "android")]
    android::request_push_status();
}

pub fn request_notification_permission() {
    #[cfg(target_os = "android")]
    android::request_notification_permission();
}

pub fn init_desktop_tray(ctx: &eframe::egui::Context, runtime: &tokio::runtime::Runtime) {
    #[cfg(not(target_os = "android"))]
    {
        desktop::set_context(Some(ctx.clone()));
        desktop::init(runtime);
    }
    #[cfg(target_os = "android")]
    let _ = (ctx, runtime);
}

pub fn set_desktop_tray_context(ctx: Option<eframe::egui::Context>) {
    #[cfg(not(target_os = "android"))]
    desktop::set_context(ctx);
    #[cfg(target_os = "android")]
    let _ = ctx;
}

#[cfg(target_os = "linux")]
pub fn apply_desktop_window_icon(window: &winit::window::Window) -> Result<(), String> {
    desktop::set_wayland_toplevel_icon(window)
}

/// Install/update the `.desktop` entry and hicolor icons before a Wayland
/// toplevel is created so the taskbar resolves the current bundled icon.
pub fn ensure_desktop_integration() {
    #[cfg(target_os = "linux")]
    desktop::ensure_desktop_integration();
}

/// Install/refresh the login autostart entry for the background alarm watcher.
pub fn ensure_desktop_autostart() {
    #[cfg(target_os = "linux")]
    desktop::ensure_autostart();
}

pub fn desktop_window_recreate_required() -> bool {
    cfg!(target_os = "linux")
}

pub fn desktop_app_icon() -> Option<eframe::egui::IconData> {
    #[cfg(not(target_os = "android"))]
    {
        desktop::app_icon()
    }
    #[cfg(target_os = "android")]
    {
        None
    }
}

pub fn desktop_tray_available() -> bool {
    #[cfg(not(target_os = "android"))]
    {
        desktop::available()
    }
    #[cfg(target_os = "android")]
    {
        false
    }
}

pub fn desktop_window_hide_supported() -> bool {
    !cfg!(target_os = "android")
}

pub fn take_desktop_tray_actions() -> Vec<TrayAction> {
    #[cfg(not(target_os = "android"))]
    {
        desktop::take_actions()
    }
    #[cfg(target_os = "android")]
    {
        Vec::new()
    }
}

pub fn show_desktop_window(ctx: &eframe::egui::Context) {
    #[cfg(not(target_os = "android"))]
    desktop::show_window(ctx);
    #[cfg(target_os = "android")]
    let _ = ctx;
}

pub fn hide_desktop_window(ctx: &eframe::egui::Context) {
    #[cfg(not(target_os = "android"))]
    desktop::hide_window(ctx);
    #[cfg(target_os = "android")]
    let _ = ctx;
}

#[cfg(not(target_os = "android"))]
pub fn desktop_notify(title: &str, body: &str) -> bool {
    let mut notification = notify_rust::Notification::new();
    notification.summary(title).body(body).appname("Untamo");
    match notification.show() {
        Ok(_) => true,
        Err(error) => {
            tracing::debug!("desktop notification failed: {error}");
            false
        }
    }
}

#[cfg(target_os = "android")]
pub fn desktop_notify(title: &str, body: &str) -> bool {
    android::show_notification(title, body)
}

#[cfg(not(target_os = "android"))]
pub fn save_export_file(
    filename: &str,
    filter_label: &str,
    extension: &str,
    _mime_type: &str,
    bytes: &[u8],
) -> Result<SaveExportOutcome, String> {
    let mut dialog = rfd::FileDialog::new()
        .set_title("Save Stopwatch Export")
        .add_filter(filter_label, &[extension])
        .set_file_name(filename);
    if let Some(dir) = dirs::download_dir().or_else(dirs::document_dir) {
        dialog = dialog.set_directory(dir);
    }
    let Some(mut path) = dialog.save_file() else {
        return Ok(SaveExportOutcome::Cancelled);
    };
    if path.extension().is_none() {
        path.set_extension(extension);
    }
    std::fs::write(&path, bytes).map_err(|err| err.to_string())?;
    Ok(SaveExportOutcome::Saved(path.display().to_string()))
}

#[cfg(target_os = "android")]
pub fn save_export_file(
    filename: &str,
    _filter_label: &str,
    _extension: &str,
    mime_type: &str,
    bytes: &[u8],
) -> Result<SaveExportOutcome, String> {
    android::save_export_file(filename, mime_type, bytes)
}

pub fn sharing_supported() -> bool {
    cfg!(target_os = "android")
}

#[cfg(target_os = "android")]
pub fn share_export_file(filename: &str, mime_type: &str, bytes: &[u8]) -> Result<(), String> {
    android::share_export_file(filename, mime_type, bytes)
}

#[cfg(not(target_os = "android"))]
pub fn share_export_file(filename: &str, mime_type: &str, bytes: &[u8]) -> Result<(), String> {
    let _ = (filename, mime_type, bytes);
    Err("Sharing is only available on Android".to_owned())
}

pub fn take_save_export_result() -> Option<SaveExportOutcome> {
    #[cfg(target_os = "android")]
    {
        android::take_export_save_result()
    }
    #[cfg(not(target_os = "android"))]
    {
        None
    }
}

pub fn android_qr_scan_start() {
    #[cfg(target_os = "android")]
    android::start_qr_scan();
}

pub fn android_qr_scan_stop() {
    #[cfg(target_os = "android")]
    android::stop_qr_scan();
}

pub fn reset_android_qr_state() {
    #[cfg(target_os = "android")]
    android::reset_qr_scan_state();
}

pub fn android_qr_set_zoom(zoom: f32) {
    #[cfg(target_os = "android")]
    android::set_qr_scan_zoom(zoom);
    #[cfg(not(target_os = "android"))]
    let _ = zoom;
}

pub fn android_qr_set_preview_rect(x: f32, y: f32, width: f32, height: f32) {
    #[cfg(target_os = "android")]
    android::set_qr_preview_rect(x, y, width, height);
    #[cfg(not(target_os = "android"))]
    let _ = (x, y, width, height);
}

pub fn take_android_qr_code() -> Option<String> {
    #[cfg(target_os = "android")]
    {
        android::take_qr_code()
    }
    #[cfg(not(target_os = "android"))]
    {
        None
    }
}

pub fn take_android_qr_started() -> Option<f32> {
    #[cfg(target_os = "android")]
    {
        android::take_qr_started()
    }
    #[cfg(not(target_os = "android"))]
    {
        None
    }
}

pub fn take_android_qr_error() -> Option<String> {
    #[cfg(target_os = "android")]
    {
        android::take_qr_error()
    }
    #[cfg(not(target_os = "android"))]
    {
        None
    }
}

pub fn take_android_qr_zoom() -> Option<(f32, f32)> {
    #[cfg(target_os = "android")]
    {
        android::take_qr_zoom()
    }
    #[cfg(not(target_os = "android"))]
    {
        None
    }
}
