package com.untamo.app

import android.content.Context
import android.util.Log
import androidx.work.BackoffPolicy
import androidx.work.Constraints
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequest
import androidx.work.PeriodicWorkRequest
import androidx.work.WorkManager
import androidx.work.Worker
import androidx.work.WorkerParameters
import org.json.JSONObject
import java.util.concurrent.TimeUnit

/**
 * Always-available baseline background sync. Periodically refreshes the
 * persisted alarm/device snapshot from the server and flushes queued offline
 * alarm edits/inserts when connectivity is available, independent of the
 * opt-in push sync.
 */
object BaselineSync {
    private const val PREFS = "untamo_baseline_sync"
    private const val WORK_PERIODIC = "untamo-baseline-sync"
    private const val WORK_ONCE = "untamo-baseline-sync-once"
    private const val KEY_LAST_SYNCED_AT = "last_synced_at"
    private const val KEY_LAST_STATUS = "last_status"
    private const val KEY_LAST_MESSAGE = "last_message"
    private const val KEY_LAST_PENDING = "last_pending"
    private const val SYNC_INTERVAL_MINUTES = 15L

    private fun prefs(context: Context) =
        context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    private fun networkConstraints(): Constraints =
        Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build()

    private fun hasSession(context: Context): Boolean = try {
        val file = AppStateStore.stateFile(context)
        file.isFile && JSONObject(file.readText()).optString("token").isNotEmpty()
    } catch (_: Throwable) {
        false
    }

    fun ensureScheduled(context: Context) {
        if (!hasSession(context)) {
            cancel(context)
            return
        }
        val request = PeriodicWorkRequest.Builder(
            BaselineSyncWorker::class.java,
            SYNC_INTERVAL_MINUTES,
            TimeUnit.MINUTES,
        )
            .setConstraints(networkConstraints())
            .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 30, TimeUnit.SECONDS)
            .build()
        WorkManager.getInstance(context.applicationContext)
            .enqueueUniquePeriodicWork(
                WORK_PERIODIC,
                ExistingPeriodicWorkPolicy.UPDATE,
                request,
            )
    }

    fun scheduleNow(context: Context) {
        if (!hasSession(context)) return
        val request = OneTimeWorkRequest.Builder(BaselineSyncWorker::class.java)
            .setConstraints(networkConstraints())
            .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 30, TimeUnit.SECONDS)
            .build()
        WorkManager.getInstance(context.applicationContext)
            .enqueueUniqueWork(WORK_ONCE, ExistingWorkPolicy.KEEP, request)
    }

    fun cancel(context: Context) {
        val manager = WorkManager.getInstance(context.applicationContext)
        manager.cancelUniqueWork(WORK_PERIODIC)
        manager.cancelUniqueWork(WORK_ONCE)
    }

    internal fun recordResult(
        context: Context,
        status: String,
        message: String,
        pending: Int,
    ) {
        val prefs = prefs(context)
        val now = System.currentTimeMillis()
        val previousSync = prefs.getLong(KEY_LAST_SYNCED_AT, 0L)
        val lastSyncAgeMs = if (previousSync > 0) (now - previousSync).coerceAtLeast(0L) else -1L
        val editor = prefs.edit()
            .putString(KEY_LAST_STATUS, status)
            .putString(KEY_LAST_MESSAGE, message)
            .putInt(KEY_LAST_PENDING, pending)
        if (status == "ok") {
            editor.putLong(KEY_LAST_SYNCED_AT, now)
        }
        editor.apply()
        Log.i(
            "UntamoReliability",
            "event=sync_result platform=android trigger=workmanager status=$status pending=$pending last_sync_age_ms=$lastSyncAgeMs",
        )
    }

    fun statusJson(context: Context): String {
        val prefs = prefs(context)
        return JSONObject().apply {
            put("lastSyncedAt", prefs.getLong(KEY_LAST_SYNCED_AT, 0L))
            put("status", prefs.getString(KEY_LAST_STATUS, "").orEmpty())
            put("message", prefs.getString(KEY_LAST_MESSAGE, "").orEmpty())
            put("pending", prefs.getInt(KEY_LAST_PENDING, 0))
        }.toString()
    }
}

class BaselineSyncWorker(
    context: Context,
    params: WorkerParameters,
) : Worker(context, params) {
    override fun doWork(): Result {
        val app = applicationContext
        val resultJson = try {
            syncBaselineNative(AppStateStore.statePath(app))
        } catch (error: Throwable) {
            Log.w("UntamoSync", "Baseline sync failed", error)
            return Result.retry()
        }
        val result = try {
            JSONObject(resultJson)
        } catch (_: Throwable) {
            return Result.retry()
        }
        return when (result.optString("status")) {
            "updated" -> {
                val pending = result.optInt("pending", 0)
                BaselineSync.recordResult(app, "ok", "", pending)
                AlarmScheduler.sync(app)
                ReminderScheduler.sync(app)
                if (pending > 0 && runAttemptCount < 5) Result.retry() else Result.success()
            }
            "unauthorized" -> {
                BaselineSync.recordResult(app, "unauthorized", "Session expired", 0)
                PushManager.handleSessionExpired(app)
                AlarmScheduler.sync(app)
                ReminderScheduler.sync(app)
                Result.success()
            }
            "no_session" -> {
                BaselineSync.recordResult(app, "no_session", "", 0)
                BaselineSync.cancel(app)
                ReminderScheduler.sync(app)
                Result.success()
            }
            else -> {
                val retryable = result.optBoolean("retryable", true)
                val message = result.optString("message").ifEmpty { "Background sync failed" }
                BaselineSync.recordResult(app, "error", message, 0)
                AlarmScheduler.sync(app)
                ReminderScheduler.sync(app)
                if (retryable && runAttemptCount < 5) Result.retry() else Result.failure()
            }
        }
    }
}
