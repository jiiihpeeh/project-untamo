use std::sync::Mutex;
use std::sync::atomic::{AtomicPtr, Ordering};

use jni::objects::{JClass, JString, JValue};

static ANDROID_VM: AtomicPtr<core::ffi::c_void> = AtomicPtr::new(std::ptr::null_mut());
static STATE_SECRET_CLASS: Mutex<Option<jni::objects::GlobalRef>> = Mutex::new(None);

pub(crate) fn init_state_crypto(vm_ptr: *mut jni::sys::JavaVM) {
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
