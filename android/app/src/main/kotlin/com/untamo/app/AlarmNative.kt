package com.untamo.app

private object NativeLibraryLoader {
    init {
        System.loadLibrary("untamo_egui")
    }
}

private val nativeLibrary = NativeLibraryLoader

private external fun nativeComputeNextAlarm(stateJson: String): String
private external fun nativeOnAlarmAction(action: String, alarmId: String): Boolean
private external fun nativeApplyAlarmAction(
    statePath: String,
    action: String,
    alarmId: String,
): String

internal fun computeNextAlarmJson(stateJson: String): String {
    // Touch the loader so the cdylib is loaded even when this runs in a
    // BroadcastReceiver process that has not created MainActivity yet.
    nativeLibrary
    return nativeComputeNextAlarm(stateJson)
}

/**
 * Forwards a notification Snooze/Stop action to a running egui UI.
 * Returns true when the UI is attached and will handle state updates itself;
 * false means the caller should apply the action headlessly.
 */
internal fun notifyAlarmAction(action: String, alarmId: String): Boolean {
    nativeLibrary
    return try {
        nativeOnAlarmAction(action, alarmId)
    } catch (_: Throwable) {
        false
    }
}

/** Applies a Snooze/Stop action to the persisted snapshot and syncs it. */
internal fun applyAlarmActionNative(
    statePath: String,
    action: String,
    alarmId: String,
): String {
    nativeLibrary
    return nativeApplyAlarmAction(statePath, action, alarmId)
}
