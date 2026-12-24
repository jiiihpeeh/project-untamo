package com.untamo.app

import android.content.Context
import android.content.SharedPreferences
import android.util.Log
import com.google.android.gms.common.ConnectionResult
import com.google.android.gms.common.GoogleApiAvailability
import com.google.firebase.FirebaseApp
import com.google.firebase.messaging.FirebaseMessaging
import org.json.JSONObject
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

object PushManager {
    private const val TAG = "UntamoPush"
    private const val PREFS = "untamo_push"
    private const val KEY_ENABLED = "enabled"
    private const val KEY_REGISTRATION = "registration"
    private const val KEY_PENDING_CLEANUP = "pending_cleanup"
    private const val KEY_LAST_ERROR = "last_error"
    private const val KEY_LAST_SYNCED_AT = "last_synced_at"

    private val lock = Any()
    private val enabling = AtomicBoolean(false)
    private var enablingGeneration = 0L
    private val executor = Executors.newSingleThreadExecutor { runnable ->
        Thread(runnable, "untamo-push").apply { isDaemon = true }
    }

    private fun prefs(context: Context): SharedPreferences =
        context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    fun isAvailable(context: Context): Boolean {
        return try {
            val result = GoogleApiAvailability.getInstance()
                .isGooglePlayServicesAvailable(context.applicationContext)
            result == ConnectionResult.SUCCESS && FirebaseApp.getApps(context.applicationContext).isNotEmpty()
        } catch (_: Throwable) {
            false
        }
    }

    private fun readRegistration(prefs: SharedPreferences): PushRegistration? {
        val encrypted = prefs.getString(KEY_REGISTRATION, null) ?: return null
        val plain = PushSecretBox.decrypt(encrypted) ?: return null
        return try {
            PushRegistration.fromJson(JSONObject(plain))
        } catch (_: Throwable) {
            null
        }
    }

    fun getRegistration(context: Context): PushRegistration? =
        synchronized(lock) { readRegistration(prefs(context)) }

    private fun writeRegistration(prefs: SharedPreferences, registration: PushRegistration) {
        prefs.edit()
            .putString(KEY_REGISTRATION, PushSecretBox.encrypt(registration.toJson().toString()))
            .apply()
    }

    private fun readPendingCleanup(prefs: SharedPreferences): PushRegistration? {
        val encrypted = prefs.getString(KEY_PENDING_CLEANUP, null) ?: return null
        val plain = PushSecretBox.decrypt(encrypted) ?: return null
        return try {
            PushRegistration.fromJson(JSONObject(plain))
        } catch (_: Throwable) {
            null
        }
    }

    fun getPendingCleanup(context: Context): PushRegistration? =
        synchronized(lock) { readPendingCleanup(prefs(context)) }

    fun clearPendingCleanup(context: Context, expected: PushRegistration? = null) {
        synchronized(lock) {
            val prefs = prefs(context)
            if (expected != null && readPendingCleanup(prefs) != expected) {
                return
            }
            prefs.edit().remove(KEY_PENDING_CLEANUP).apply()
        }
    }

    fun isEnabled(context: Context): Boolean {
        return synchronized(lock) {
            val prefs = prefs(context)
            prefs.getBoolean(KEY_ENABLED, false) && readRegistration(prefs) != null
        }
    }

    fun statusJson(context: Context): String {
        val app = context.applicationContext
        val prefs = prefs(app)
        val available = isAvailable(app)
        val registration = synchronized(lock) { readRegistration(prefs) }
        val enabledFlag = prefs.getBoolean(KEY_ENABLED, false)
        val enabled = enabledFlag && registration != null
        val error = prefs.getString(KEY_LAST_ERROR, "").orEmpty()
        val cleanupPending = synchronized(lock) { readPendingCleanup(prefs) != null } ||
            prefs.getString(KEY_PENDING_CLEANUP, null) != null
        val state = when {
            !available -> "unavailable"
            enabling.get() -> "enabling"
            error.isNotEmpty() || (enabledFlag && registration == null) -> "error"
            !enabled -> "off"
            else -> "on"
        }
        val message = when {
            state == "unavailable" ->
                "Google Play services or Firebase is not configured for this build."
            state == "error" && error.isEmpty() ->
                "Push registration is missing. Retry to reconnect."
            else -> error
        }
        return JSONObject().apply {
            put("available", available)
            put("enabled", enabled)
            put("state", state)
            put("message", message)
            put("lastSyncedAt", prefs.getLong(KEY_LAST_SYNCED_AT, 0L))
            put("cleanupPending", cleanupPending)
        }.toString()
    }

    fun emitStatus(context: Context) {
        emitPushStatusNative(statusJson(context))
    }

    fun start(context: Context) {
        val app = context.applicationContext
        val prefs = prefs(app)
        synchronized(lock) {
            if (prefs.getBoolean(KEY_ENABLED, false) && readRegistration(prefs) != null) {
                PushScheduler.scheduleKeepalive(app)
            }
            if (readPendingCleanup(prefs) != null) {
                PushScheduler.scheduleCleanup(app)
            }
        }
        emitStatus(app)
    }

    fun enable(context: Context) {
        val app = context.applicationContext
        if (!isAvailable(app)) {
            prefs(app).edit()
                .putBoolean(KEY_ENABLED, false)
                .putString(
                    KEY_LAST_ERROR,
                    "Google Play services or Firebase is not configured for this build.",
                )
                .apply()
            emitStatus(app)
            return
        }
        if (!enabling.compareAndSet(false, true)) return
        val generation = synchronized(lock) {
            enablingGeneration += 1
            prefs(app).edit().putString(KEY_LAST_ERROR, "").apply()
            enablingGeneration
        }
        emitStatus(app)
        try {
            @Suppress("DEPRECATION")
            val tokenTask = FirebaseMessaging.getInstance().getToken()
            tokenTask.addOnCompleteListener { task ->
                if (synchronized(lock) { generation != enablingGeneration }) {
                    return@addOnCompleteListener
                }
                if (!task.isSuccessful) {
                    val detail = task.exception?.message ?: "FCM token unavailable"
                    failEnable(app, generation, "FCM token unavailable: $detail")
                    return@addOnCompleteListener
                }
                val token = task.result
                if (token.isNullOrBlank()) {
                    failEnable(app, generation, "FCM token unavailable")
                    return@addOnCompleteListener
                }
                executor.execute {
                    val result = try {
                        registerPushNative(AppStateStore.statePath(app), token)
                    } catch (error: Throwable) {
                        Log.w(TAG, "Push registration failed", error)
                        JSONObject().apply {
                            put("status", "error")
                            put("message", error.message ?: "Push registration failed")
                        }.toString()
                    }
                    completeEnable(app, generation, token, result)
                }
            }
        } catch (error: Throwable) {
            failEnable(app, generation, "FCM unavailable: ${error.message ?: error.javaClass.simpleName}")
        }
    }

    private fun failEnable(context: Context, generation: Long, message: String) {
        synchronized(lock) {
            enabling.set(false)
            if (generation != enablingGeneration) return
            prefs(context).edit()
                .putBoolean(KEY_ENABLED, false)
                .putString(KEY_LAST_ERROR, message)
                .apply()
        }
        emitStatus(context)
    }

    private fun completeEnable(
        context: Context,
        generation: Long,
        token: String,
        resultJson: String,
    ) {
        val result = try {
            JSONObject(resultJson)
        } catch (_: Throwable) {
            JSONObject().put("status", "error").put("message", "Invalid push response")
        }
        var success = false
        var message = result.optString("message").ifEmpty { "Could not enable background sync" }
        synchronized(lock) {
            enabling.set(false)
            if (generation != enablingGeneration) return
            if (result.optString("status") == "ok") {
                val registration = registrationFromResult(result, token)
                if (registration != null) {
                    val prefs = prefs(context)
                    writeRegistration(prefs, registration)
                    prefs.edit()
                        .putBoolean(KEY_ENABLED, true)
                        .putString(KEY_LAST_ERROR, "")
                        .apply()
                    success = true
                } else {
                    message = "Push registration response was incomplete"
                    prefs(context).edit()
                        .putBoolean(KEY_ENABLED, false)
                        .putString(KEY_LAST_ERROR, message)
                        .apply()
                }
            } else {
                prefs(context).edit()
                    .putBoolean(KEY_ENABLED, false)
                    .putString(KEY_LAST_ERROR, message)
                    .apply()
            }
        }
        if (success) {
            PushScheduler.scheduleKeepalive(context)
            if (getPendingCleanup(context) != null) {
                PushScheduler.scheduleCleanup(context)
            }
        }
        emitStatus(context)
    }

    private fun registrationFromResult(obj: JSONObject, token: String): PushRegistration? {
        val registration = obj.optJSONObject("registration") ?: return null
        val endpointBase = obj.optString("endpointBase")
        val appId = obj.optString("appId")
        val combined = JSONObject(registration.toString()).apply {
            put("endpointBase", endpointBase)
            put("appId", appId)
            put("fcmToken", token)
        }
        return PushRegistration.fromJson(combined)
    }

    internal fun registerWithToken(context: Context, token: String): Pair<Boolean, String> {
        val app = context.applicationContext
        val generation = synchronized(lock) {
            val prefs = prefs(app)
            if (!enabling.get() && !prefs.getBoolean(KEY_ENABLED, false)) {
                return Pair(false, "Background sync is disabled")
            }
            enablingGeneration
        }
        val resultJson = try {
            registerPushNative(AppStateStore.statePath(app), token)
        } catch (error: Throwable) {
            return Pair(false, error.message ?: "Push registration failed")
        }
        val result = try {
            JSONObject(resultJson)
        } catch (_: Throwable) {
            return Pair(false, "Invalid push response")
        }
        val message = result.optString("message").ifEmpty { "Could not enable background sync" }
        if (result.optString("status") != "ok") return Pair(false, message)
        val registration = registrationFromResult(result, token)
            ?: return Pair(false, "Push registration response was incomplete")
        val committed = synchronized(lock) {
            val prefs = prefs(app)
            if (generation != enablingGeneration ||
                (!enabling.get() && !prefs.getBoolean(KEY_ENABLED, false))
            ) {
                return Pair(false, "Background sync was disabled while registering")
            }
            writeRegistration(prefs, registration)
            prefs.edit()
                .putBoolean(KEY_ENABLED, true)
                .putString(KEY_LAST_ERROR, "")
                .apply()
            true
        }
        if (!committed) return Pair(false, "Background sync was disabled while registering")
        PushScheduler.scheduleKeepalive(app)
        emitStatus(app)
        return Pair(true, "")
    }

    internal fun updateStoredFcmToken(context: Context, token: String) {
        synchronized(lock) {
            val prefs = prefs(context)
            val registration = readRegistration(prefs) ?: return
            writeRegistration(prefs, registration.copy(fcmToken = token))
        }
    }

    fun setLastError(context: Context, message: String) {
        prefs(context).edit().putString(KEY_LAST_ERROR, message).apply()
        emitStatus(context)
    }

    fun setLastSynced(context: Context, timestampMs: Long) {
        prefs(context).edit().putLong(KEY_LAST_SYNCED_AT, timestampMs).apply()
    }

    fun disable(context: Context) {
        val app = context.applicationContext
        val cleanupPayload: String? = synchronized(lock) {
            enablingGeneration += 1
            enabling.set(false)
            val prefs = prefs(app)
            val registration = readRegistration(prefs)
            val payload = registration?.let {
                prefs.edit()
                    .putString(KEY_PENDING_CLEANUP, PushSecretBox.encrypt(it.toJson().toString()))
                    .apply()
                it.toJson().toString()
            }
            prefs.edit()
                .putBoolean(KEY_ENABLED, false)
                .remove(KEY_REGISTRATION)
                .putString(KEY_LAST_ERROR, "")
                .apply()
            payload
        }
        PushScheduler.cancelAll(app)
        if (cleanupPayload != null) {
            PushScheduler.scheduleCleanup(app)
        }
        emitStatus(app)
    }

    fun onTokenRefresh(context: Context, token: String) {
        val app = context.applicationContext
        val prefs = prefs(app)
        val registration = synchronized(lock) {
            if (!prefs.getBoolean(KEY_ENABLED, false)) return
            readRegistration(prefs) ?: return
        }
        if (registration.fcmToken == token) return
        PushScheduler.scheduleTokenRefresh(app, token)
    }

    fun handleSessionExpired(context: Context) {
        disable(context)
    }
}
