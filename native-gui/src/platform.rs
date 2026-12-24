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
mod android;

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
