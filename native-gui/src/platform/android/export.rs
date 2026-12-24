use std::sync::Mutex;

use jni::JNIEnv;
use jni::objects::{JObject, JString, JValue};
use jni::sys::jobject;

use super::super::SaveExportOutcome;
use super::{ANDROID_APP, request_repaint};

static EXPORT_SAVE_RESULTS: Mutex<Vec<SaveExportOutcome>> = Mutex::new(Vec::new());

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
        "saved" => SaveExportOutcome::Saved(location),
        "cancelled" => SaveExportOutcome::Cancelled,
        _ => SaveExportOutcome::Failed(if location.is_empty() {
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

pub(crate) fn save_export_file(
    filename: &str,
    mime_type: &str,
    bytes: &[u8],
) -> Result<SaveExportOutcome, String> {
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
        Ok(Ok(())) => Ok(SaveExportOutcome::Pending),
        Ok(Err(error)) => Err(format!("Could not open save dialog: {error}")),
        Err(_) => Err("Could not open save dialog".to_owned()),
    }
}

pub(crate) fn share_export_file(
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

pub(crate) fn take_export_save_result() -> Option<SaveExportOutcome> {
    EXPORT_SAVE_RESULTS.lock().ok().and_then(|mut queue| {
        if queue.is_empty() {
            None
        } else {
            Some(queue.remove(0))
        }
    })
}
