package com.untamo.app

private object PushNativeLibraryLoader {
    init {
        System.loadLibrary("untamo_egui")
    }
}

private val pushNativeLibrary = PushNativeLibraryLoader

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
    pushNativeLibrary
    return nativeRegisterPush(statePath, fcmToken)
}

internal fun updateTokenNative(
    endpointBase: String,
    appId: String,
    uaid: String,
    secret: String,
    fcmToken: String,
): String {
    pushNativeLibrary
    return nativeUpdateToken(endpointBase, appId, uaid, secret, fcmToken)
}

internal fun keepaliveNative(
    endpointBase: String,
    appId: String,
    uaid: String,
    secret: String,
): String {
    pushNativeLibrary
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
    pushNativeLibrary
    return nativeUnregisterPush(statePath, endpointBase, appId, uaid, secret, deleteBackend)
}

internal fun syncFromPushNative(statePath: String): String {
    pushNativeLibrary
    return nativeSyncFromPush(statePath)
}

internal fun syncBaselineNative(statePath: String): String {
    pushNativeLibrary
    return nativeSyncBaseline(statePath)
}

internal fun emitPushStatusNative(statusJson: String) {
    pushNativeLibrary
    try {
        nativeOnPushStatus(statusJson)
    } catch (_: Throwable) {
    }
}
