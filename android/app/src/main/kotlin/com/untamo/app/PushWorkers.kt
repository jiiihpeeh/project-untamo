package com.untamo.app

import android.content.Context
import android.util.Log
import androidx.work.ListenableWorker.Result
import androidx.work.Worker
import androidx.work.WorkerParameters
import com.google.android.gms.tasks.Tasks
import com.google.firebase.messaging.FirebaseMessaging
import com.google.firebase.messaging.FirebaseMessagingService
import com.google.firebase.messaging.RemoteMessage
import org.json.JSONObject
import java.util.concurrent.TimeUnit

internal object PushWorkers {
    const val KEY_TOKEN = "token"
    private const val TAG = "UntamoPush"
    private const val MAX_BRIDGE_ATTEMPTS = 5

    @Suppress("DEPRECATION")
    fun fetchFcmToken(context: Context): String? {
        return try {
            Tasks.await(FirebaseMessaging.getInstance().getToken(), 20, TimeUnit.SECONDS)
        } catch (error: Throwable) {
            Log.w(TAG, "Could not obtain FCM token", error)
            null
        }
    }

    fun handleBridgeResult(
        context: Context,
        resultJson: String,
        runAttemptCount: Int,
        preferredToken: String? = null,
    ): Result {
        val result = try {
            JSONObject(resultJson)
        } catch (_: Throwable) {
            return Result.retry()
        }
        return when (result.optString("status")) {
            "ok" -> Result.success()
            "reregister" -> reregister(context, runAttemptCount, preferredToken)
            else -> {
                val retryable = result.optBoolean("retryable", true)
                val message = result.optString("message").ifEmpty { "Push bridge request failed" }
                if (retryable && runAttemptCount < MAX_BRIDGE_ATTEMPTS) {
                    Result.retry()
                } else {
                    PushManager.setLastError(context, message)
                    Result.failure()
                }
            }
        }
    }

    private fun reregister(
        context: Context,
        runAttemptCount: Int,
        preferredToken: String?,
    ): Result {
        val token = preferredToken?.takeIf { it.isNotBlank() }
            ?: fetchFcmToken(context)
        if (token.isNullOrBlank()) {
            return if (runAttemptCount < MAX_BRIDGE_ATTEMPTS) {
                Result.retry()
            } else {
                PushManager.setLastError(context, "FCM token unavailable")
                Result.failure()
            }
        }
        val (ok, message) = PushManager.registerWithToken(context, token)
        return if (ok) {
            Result.success()
        } else if (runAttemptCount < MAX_BRIDGE_ATTEMPTS) {
            Result.retry()
        } else {
            PushManager.setLastError(context, message)
            Result.failure()
        }
    }

}

class PushSyncWorker(
    context: Context,
    params: WorkerParameters,
) : Worker(context, params) {
    override fun doWork(): Result {
        val resultJson = try {
            syncFromPushNative(AppStateStore.statePath(applicationContext))
        } catch (error: Throwable) {
            Log.w("UntamoPush", "Headless sync failed", error)
            return Result.retry()
        }
        val result = try {
            JSONObject(resultJson)
        } catch (_: Throwable) {
            return Result.retry()
        }
        return when (result.optString("status")) {
            "updated" -> {
                PushManager.setLastSynced(applicationContext, System.currentTimeMillis())
                AlarmScheduler.sync(applicationContext)
                ReminderScheduler.sync(applicationContext)
                Result.success()
            }
            "unauthorized" -> {
                PushManager.handleSessionExpired(applicationContext)
                AlarmScheduler.sync(applicationContext)
                ReminderScheduler.sync(applicationContext)
                Result.success()
            }
            else -> {
                val retryable = result.optBoolean("retryable", true)
                if (retryable && runAttemptCount < 5) Result.retry() else Result.failure()
            }
        }
    }
}

class PushKeepaliveWorker(
    context: Context,
    params: WorkerParameters,
) : Worker(context, params) {
    override fun doWork(): Result {
        val app = applicationContext
        if (!PushManager.isEnabled(app)) return Result.success()
        val registration = PushManager.getRegistration(app) ?: return Result.success()
        val resultJson = try {
            keepaliveNative(
                registration.endpointBase,
                registration.appId,
                registration.uaid,
                registration.secret,
            )
        } catch (error: Throwable) {
            Log.w("UntamoPush", "Push keepalive failed", error)
            return Result.retry()
        }
        return PushWorkers.handleBridgeResult(app, resultJson, runAttemptCount)
    }
}

class PushTokenWorker(
    context: Context,
    params: WorkerParameters,
) : Worker(context, params) {
    override fun doWork(): Result {
        val app = applicationContext
        if (!PushManager.isEnabled(app)) return Result.success()
        val registration = PushManager.getRegistration(app) ?: return Result.success()
        val token = inputData.getString(PushWorkers.KEY_TOKEN).orEmpty()
        if (token.isBlank()) {
            PushManager.setLastError(app, "FCM token unavailable")
            return Result.failure()
        }
        val resultJson = try {
            updateTokenNative(
                registration.endpointBase,
                registration.appId,
                registration.uaid,
                registration.secret,
                token,
            )
        } catch (error: Throwable) {
            Log.w("UntamoPush", "Push token update failed", error)
            return Result.retry()
        }
        val result = try {
            JSONObject(resultJson)
        } catch (_: Throwable) {
            return Result.retry()
        }
        return when (result.optString("status")) {
            "ok" -> {
                PushManager.updateStoredFcmToken(app, token)
                Result.success()
            }
            else -> PushWorkers.handleBridgeResult(app, resultJson, runAttemptCount, token)
        }
    }
}

class PushCleanupWorker(
    context: Context,
    params: WorkerParameters,
) : Worker(context, params) {
    override fun doWork(): Result {
        val app = applicationContext
        val pending = PushManager.getPendingCleanup(app) ?: return Result.success()
        val current = PushManager.getRegistration(app)
        val deleteBackend = !PushManager.isEnabled(app) && current == null
        val resultJson = try {
            unregisterPushNative(
                AppStateStore.statePath(app),
                pending.endpointBase,
                pending.appId,
                pending.uaid,
                pending.secret,
                deleteBackend,
            )
        } catch (error: Throwable) {
            Log.w("UntamoPush", "Push cleanup failed", error)
            return Result.retry()
        }
        val result = try {
            JSONObject(resultJson)
        } catch (_: Throwable) {
            return Result.retry()
        }
        return when (result.optString("status")) {
            "ok" -> {
                PushManager.clearPendingCleanup(app, pending)
                Result.success()
            }
            "retry" -> {
                if (runAttemptCount < 20) Result.retry() else Result.failure()
            }
            else -> {
                PushManager.clearPendingCleanup(app, pending)
                Result.success()
            }
        }
    }
}

class PushFirebaseMessagingService : FirebaseMessagingService() {
    @Suppress("DEPRECATION", "OVERRIDE_DEPRECATION")
    override fun onNewToken(token: String) {
        PushManager.onTokenRefresh(applicationContext, token)
    }

    override fun onMessageReceived(message: RemoteMessage) {
        val app = applicationContext
        if (!PushManager.isEnabled(app)) return
        val registration = PushManager.getRegistration(app) ?: return
        if (message.notification != null) return
        val data = message.data
        val chid = data["chid"].orEmpty()
        if (!chid.equals(registration.channelId, ignoreCase = true)) return
        if (!data["body"].isNullOrEmpty()) return
        PushScheduler.scheduleSync(app)
    }
}
