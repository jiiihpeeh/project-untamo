package com.untamo.app

private external fun nativeRegisterPush(statePath: String, fcmToken: String): String
private external fun nativeUpdateToken(
    endpointBase: String,
    appId: String,
    uaid: String,
    secret: String,
    fcmToken: String,
): String
private external fun nativeKeepalive(
    endpointBase: String,
    appId: String,
    uaid: String,
    secret: String,
): String
private external fun nativeUnregisterPush(
    statePath: String,
    endpointBase: String,
    appId: String,
    uaid: String,
    secret: String,
    deleteBackend: Boolean,
): String
private external fun nativeSyncFromPush(statePath: String): String
private external fun nativeSyncBaseline(statePath: String): String
private external fun nativeOnPushStatus(statusJson: String)

internal fun registerPushNative(statePath: String, fcmToken: String): String {
    NativeLibrary.ensureLoaded()
    return nativeRegisterPush(statePath, fcmToken)
}

internal fun updateTokenNative(
    endpointBase: String,
    appId: String,
    uaid: String,
    secret: String,
    fcmToken: String,
): String {
    NativeLibrary.ensureLoaded()
    return nativeUpdateToken(endpointBase, appId, uaid, secret, fcmToken)
}

internal fun keepaliveNative(
    endpointBase: String,
    appId: String,
    uaid: String,
    secret: String,
): String {
    NativeLibrary.ensureLoaded()
    return nativeKeepalive(endpointBase, appId, uaid, secret)
}

internal fun unregisterPushNative(
    statePath: String,
    endpointBase: String,
    appId: String,
    uaid: String,
    secret: String,
    deleteBackend: Boolean,
): String {
    NativeLibrary.ensureLoaded()
    return nativeUnregisterPush(statePath, endpointBase, appId, uaid, secret, deleteBackend)
}

internal fun syncFromPushNative(statePath: String): String {
    NativeLibrary.ensureLoaded()
    return nativeSyncFromPush(statePath)
}

internal fun syncBaselineNative(statePath: String): String {
    NativeLibrary.ensureLoaded()
    return nativeSyncBaseline(statePath)
}

internal fun emitPushStatusNative(statusJson: String) {
    NativeLibrary.ensureLoaded()
    try {
        nativeOnPushStatus(statusJson)
    } catch (_: Throwable) {
    }
}
