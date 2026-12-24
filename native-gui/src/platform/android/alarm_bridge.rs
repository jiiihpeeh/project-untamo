use jni::JNIEnv;
use jni::objects::{JClass, JString};
use jni::sys::{jboolean, jint, jlong, jstring};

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
