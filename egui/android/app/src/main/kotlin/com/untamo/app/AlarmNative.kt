package com.untamo.app

private object NativeLibraryLoader {
    init {
        System.loadLibrary("untamo_egui")
    }
}

private val nativeLibrary = NativeLibraryLoader

private external fun nativeComputeNextAlarm(stateJson: String): String

internal fun computeNextAlarmJson(stateJson: String): String {
    // Touch the loader so the cdylib is loaded even when this runs in a
    // BroadcastReceiver process that has not created MainActivity yet.
    nativeLibrary
    return nativeComputeNextAlarm(stateJson)
}
