pub mod alarm_bridge;
pub mod app;
pub mod audio;
#[cfg(not(target_os = "android"))]
pub mod clock_preview;
pub mod platform;
pub mod push_bridge;
pub mod qr_camera;
pub mod qr_engine;
pub mod scheduler;
pub mod ui;

#[cfg(test)]
mod kittest_tests;

#[cfg(target_os = "android")]
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn JNI_OnLoad(
    vm: *mut jni::sys::JavaVM,
    _reserved: *mut core::ffi::c_void,
) -> jni::sys::jint {
    platform::init_android_state_crypto(vm);
    jni::sys::JNI_VERSION_1_6
}

#[cfg(target_os = "android")]
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub fn android_main(app: winit::platform::android::activity::AndroidApp) {
    app::run_android(app);
}
