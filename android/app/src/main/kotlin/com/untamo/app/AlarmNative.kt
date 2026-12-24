package com.untamo.app

private const val ALARM_QUERY_NEXT = 0
private const val ALARM_QUERY_NEXT_WITH_CATCH_UP = 1
private const val ALARM_QUERY_IS_CURRENT = 2

private external fun nativeComputeNextAlarm(
    stateJson: String,
    mode: Int,
    alarmId: String,
    dueAt: Long,
): String
private external fun nativeComputeNextAlarmWithFired(
    stateJson: String,
    firedJson: String,
): String
private external fun nativeIsAlarmCurrent(stateJson: String, alarmId: String, dueAt: Long): Boolean
private external fun nativeIsAlarmCurrentWithSnapshot(
    stateJson: String,
    alarmId: String,
    dueAt: Long,
    scheduledModified: Long,
): Boolean
private external fun nativeComputeNextReminder(stateJson: String): String
private external fun nativeReminderDue(stateJson: String, timerId: String): Boolean
private external fun nativeOnAlarmAction(action: String, alarmId: String): Boolean
private external fun nativeApplyAlarmAction(
    statePath: String,
    action: String,
    alarmId: String,
): String
private external fun nativeCompleteTimerReminder(statePath: String, timerId: String): String
private external fun nativeTakeDueReminders(statePath: String): String

internal fun computeNextAlarmJson(
    stateJson: String,
    catchUp: Boolean = false,
    firedJson: String = "",
): String {
    // Ensure the cdylib is loaded even when this runs in a BroadcastReceiver
    // process that has not created MainActivity yet.
    NativeLibrary.ensureLoaded()
    if (catchUp && firedJson.isNotBlank()) {
        return nativeComputeNextAlarmWithFired(stateJson, firedJson)
    }
    val mode = if (catchUp) ALARM_QUERY_NEXT_WITH_CATCH_UP else ALARM_QUERY_NEXT
    return nativeComputeNextAlarm(stateJson, mode, "", 0L)
}

internal fun computeNextReminderJson(stateJson: String): String {
    NativeLibrary.ensureLoaded()
    return nativeComputeNextReminder(stateJson)
}

internal fun isReminderDue(stateJson: String, timerId: String): Boolean {
    NativeLibrary.ensureLoaded()
    return try {
        nativeReminderDue(stateJson, timerId)
    } catch (_: Throwable) {
        false
    }
}

internal fun isAlarmCurrent(stateJson: String, alarmId: String, dueAt: Long): Boolean {
    NativeLibrary.ensureLoaded()
    return try {
        nativeComputeNextAlarm(stateJson, ALARM_QUERY_IS_CURRENT, alarmId, dueAt) == "1"
    } catch (_: Throwable) {
        false
    }
}

internal fun isAlarmCurrentWithSnapshot(
    stateJson: String,
    alarmId: String,
    dueAt: Long,
    scheduledModified: Long,
): Boolean {
    NativeLibrary.ensureLoaded()
    return try {
        nativeIsAlarmCurrentWithSnapshot(stateJson, alarmId, dueAt, scheduledModified)
    } catch (_: Throwable) {
        false
    }
}

/**
 * Forwards a notification Snooze/Stop action to a running egui UI.
 * Returns true when the UI is attached and will handle state updates itself;
 * false means the caller should apply the action headlessly.
 */
internal fun notifyAlarmAction(action: String, alarmId: String): Boolean {
    NativeLibrary.ensureLoaded()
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
    NativeLibrary.ensureLoaded()
    return nativeApplyAlarmAction(statePath, action, alarmId)
}

/** Marks a due countdown timer finished in the persisted snapshot and syncs it. */
internal fun completeTimerReminderNative(statePath: String, timerId: String): String {
    NativeLibrary.ensureLoaded()
    return nativeCompleteTimerReminder(statePath, timerId)
}

internal fun takeDueRemindersNative(statePath: String): String {
    NativeLibrary.ensureLoaded()
    return nativeTakeDueReminders(statePath)
}
