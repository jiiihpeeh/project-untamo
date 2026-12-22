pub mod alarm_bridge;
pub mod app;
pub mod audio;
pub mod platform;
pub mod push_bridge;
pub mod qr_camera;
pub mod qr_engine;
pub mod ui;

#[cfg(test)]
mod kittest_tests;

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub fn android_main(app: winit::platform::android::activity::AndroidApp) {
    app::run_android(app);
}
