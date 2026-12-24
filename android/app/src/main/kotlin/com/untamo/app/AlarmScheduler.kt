package com.untamo.app

import android.app.AlarmManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.media.AudioManager
import android.os.Build
import android.util.Log
import androidx.core.app.NotificationCompat
import org.json.JSONObject
import java.io.File
import java.util.concurrent.Executors

object AlarmScheduler {
    const val ACTION_FIRE = "com.untamo.app.action.FIRE_ALARM"
    const val ACTION_ALARM_ACTION = "com.untamo.app.action.ALARM_ACTION"
    const val EXTRA_ALARM_ID = "untamo_alarm_id"
    const val EXTRA_LABEL = "untamo_alarm_label"
    const val EXTRA_TUNE = "untamo_alarm_tune"
    const val EXTRA_VOLUME = "untamo_alarm_volume"
    const val EXTRA_DUE_AT = "untamo_alarm_due_at"
    const val EXTRA_ALARM_MODIFIED = "untamo_alarm_modified"
    const val EXTRA_ACTION = "untamo_alarm_action"
    const val ACTION_SNOOZE = "snooze"
    const val ACTION_STOP = "stop"

    private const val REQUEST_CODE = 9001
    private const val REQUEST_ALARM_SNOOZE = 9005
    private const val REQUEST_ALARM_STOP = 9006
    private const val RELIABILITY_TAG = "UntamoReliability"
    const val ALARM_CHANNEL_ID = "untamo_alarms"
    private const val ALARM_CHANNEL_NAME = "Alarms"
    private const val FIRING_NOTIFICATION_ID = 4202
    private const val PREFS = "untamo_alarm_scheduler"
    private const val KEY_SNAPSHOT = "next_alarm"
    private const val KEY_FIRING_ALARM_ID = "firing_alarm_id"
    private const val KEY_FIRING_DUE_AT = "firing_due_at"
    private const val KEY_FIRING_MODIFIED = "firing_modified"
    private const val KEY_DISMISSED_ALARM_ID = "dismissed_alarm_id"
    private const val KEY_DISMISSED_AT = "dismissed_at"
    private const val KEY_FIRED_OCCURRENCES = "fired_occurrences"
    private const val DISMISS_GUARD_MS = 30_000L

    private val actionExecutor = Executors.newSingleThreadExecutor()

    data class ScheduledAlarm(
        val id: String,
        val dueAt: Long,
        val label: String,
        val tune: String,
        val volume: Float,
        val closeTask: Boolean,
        val snoozePressMs: Long,
        val modified: Long,
    )

    fun firingAlarmId(context: Context): String? {
        val id = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .getString(KEY_FIRING_ALARM_ID, null)
        return id?.takeIf { it.isNotBlank() }
    }

    fun firingDueAt(context: Context): Long =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .getLong(KEY_FIRING_DUE_AT, 0L)

    fun isRecentlyDismissed(context: Context, alarmId: String): Boolean {
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val id = prefs.getString(KEY_DISMISSED_ALARM_ID, null) ?: return false
        val at = prefs.getLong(KEY_DISMISSED_AT, 0L)
        return id == alarmId && System.currentTimeMillis() - at in 0..DISMISS_GUARD_MS
    }

    /**
     * Handles a remote Snooze/Stop notification action. If the egui UI is
     * alive it owns the state mutation and server sync; otherwise the action
     * is applied headlessly to the persisted snapshot and synced.
     */
    fun handleAlarmAction(
        context: Context,
        action: String,
        alarmId: String,
        dueAt: Long,
        pendingResult: BroadcastReceiver.PendingResult? = null,
    ) {
        if (action != ACTION_SNOOZE && action != ACTION_STOP) {
            pendingResult?.finish()
            return
        }
        if (alarmId.isBlank()) {
            pendingResult?.finish()
            return
        }
        val appContext = context.applicationContext
        val prefs = appContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val firingModified = if (
            prefs.getString(KEY_FIRING_ALARM_ID, null) == alarmId &&
            prefs.getLong(KEY_FIRING_DUE_AT, 0L) == dueAt
        ) {
            prefs.getLong(KEY_FIRING_MODIFIED, -1L)
        } else {
            -1L
        }
        if (dueAt <= 0L
            || isRecentlyDismissed(appContext, alarmId)
            || !isAlarmOccurrenceCurrent(appContext, alarmId, dueAt, firingModified)
        ) {
            Log.i(
                RELIABILITY_TAG,
                "event=alarm_action platform=android outcome=rejected",
            )
            pendingResult?.finish()
            return
        }
        Log.i(
            RELIABILITY_TAG,
            "event=alarm_action platform=android action=$action source=notification",
        )
        appContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .edit()
            .putString(KEY_DISMISSED_ALARM_ID, alarmId)
            .putLong(KEY_DISMISSED_AT, System.currentTimeMillis())
            .apply()
        clearFiringNotification(appContext)
        MainActivity.clearAlarmLockScreenIfAny()
        try {
            AudioPlaybackService.stop(appContext)
        } catch (_: Throwable) {
        }
        val uiAlive = MainActivity.isInForeground() && notifyAlarmAction(action, alarmId)
        if (uiAlive) {
            pendingResult?.finish()
            return
        }
        val statePath = AppStateStore.statePath(appContext)
        actionExecutor.execute {
            try {
                val resultJson = applyAlarmActionNative(statePath, action, alarmId)
                val offline = try {
                    JSONObject(resultJson).optBoolean("offline", false)
                } catch (_: Throwable) {
                    false
                }
                sync(appContext)
                if (offline) {
                    BaselineSync.scheduleNow(appContext)
                }
            } catch (_: Throwable) {
            } finally {
                pendingResult?.finish()
            }
        }
    }

    private fun baseFireIntent(context: Context): Intent =
        Intent(context, AlarmReceiver::class.java).setAction(ACTION_FIRE)

    private fun parseSnapshot(json: String): ScheduledAlarm? {
        if (json.isBlank()) return null
        return try {
            val obj = JSONObject(json)
            ScheduledAlarm(
                id = obj.optString("id"),
                dueAt = obj.optLong("dueAt"),
                label = obj.optString("label"),
                tune = obj.optString("tune", "rooster"),
                volume = obj.optDouble("volume", 0.9).toFloat(),
                closeTask = obj.optBoolean("closeTask", false),
                snoozePressMs = obj.optLong("snoozePressMs", 200),
                modified = obj.optLong("modified", -1L),
            )
        } catch (_: Throwable) {
            null
        }
    }

    private fun stateJson(context: Context): String? {
        val file = AppStateStore.stateFile(context)
        if (!file.exists()) return null
        return try {
            file.readText()
        } catch (_: Throwable) {
            null
        }
    }

    private fun pendingSnapshotMatches(
        context: Context,
        alarmId: String,
        dueAt: Long,
        modified: Long,
    ): Boolean {
        val raw = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .getString(KEY_SNAPSHOT, null) ?: return false
        return try {
            val snapshot = JSONObject(raw)
            snapshot.optString("id") == alarmId &&
                snapshot.optLong("dueAt") == dueAt &&
                (modified < 0L || snapshot.optLong("modified", -1L) == modified)
        } catch (_: Throwable) {
            false
        }
    }

    internal fun isAlarmOccurrenceCurrent(context: Context, alarmId: String, dueAt: Long): Boolean =
        isAlarmOccurrenceCurrent(context, alarmId, dueAt, -1L)

    private fun isAlarmOccurrenceCurrent(
        context: Context,
        alarmId: String,
        dueAt: Long,
        modified: Long,
    ): Boolean {
        if (alarmId.isBlank() || dueAt <= 0L) return false
        val stateJson = stateJson(context.applicationContext) ?: return false
        return if (modified >= 0L) {
            isAlarmCurrentWithSnapshot(stateJson, alarmId, dueAt, modified)
        } else {
            isAlarmCurrent(stateJson, alarmId, dueAt)
        }
    }

    private fun computeNext(context: Context, catchUp: Boolean): ScheduledAlarm? {
        val stateJson = stateJson(context) ?: return null
        val nextJson = try {
            val firedJson = if (catchUp) firedOccurrences(context).toString() else ""
            computeNextAlarmJson(stateJson, catchUp, firedJson)
        } catch (error: Throwable) {
            Log.w(
                RELIABILITY_TAG,
                "event=alarm_scheduling_failure platform=android stage=compute_next error=${error.javaClass.simpleName}",
            )
            ""
        }
        return parseSnapshot(nextJson)
    }

    private fun firedOccurrences(context: Context): JSONObject {
        val raw = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .getString(KEY_FIRED_OCCURRENCES, null) ?: return JSONObject()
        return try {
            JSONObject(raw)
        } catch (_: Throwable) {
            JSONObject()
        }
    }

    private fun recordFired(context: Context, alarmId: String, dueAt: Long) {
        val fired = firedOccurrences(context)
        fired.put(alarmId, dueAt)
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .edit()
            .putString(KEY_FIRED_OCCURRENCES, fired.toString())
            .apply()
    }

    /**
     * Recomputes the earliest active alarm for the current device from the
     * persisted state snapshot and registers it with AlarmManager.
     */
    fun sync(context: Context, catchUp: Boolean = true) {
        val next = computeNext(context, catchUp)
        if (next == null) {
            Log.i(
                RELIABILITY_TAG,
                "event=alarm_scheduled platform=android source=${if (catchUp) "catch_up" else "schedule"} next=none",
            )
        } else {
            Log.i(
                RELIABILITY_TAG,
                "event=alarm_scheduled platform=android source=${if (catchUp) "catch_up" else "schedule"} due_at_ms=${next.dueAt}",
            )
        }
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        prefs.edit().putString(KEY_SNAPSHOT, if (next == null) "" else JSONObject().apply {
            put("id", next.id)
            put("dueAt", next.dueAt)
            put("label", next.label)
            put("tune", next.tune)
            put("volume", next.volume.toDouble())
            put("closeTask", next.closeTask)
            put("snoozePressMs", next.snoozePressMs)
            put("modified", next.modified)
        }.toString()).apply()

        val manager = context.getSystemService(Context.ALARM_SERVICE) as AlarmManager
        val existing = PendingIntent.getBroadcast(
            context,
            REQUEST_CODE,
            baseFireIntent(context),
            PendingIntent.FLAG_NO_CREATE or PendingIntent.FLAG_IMMUTABLE,
        )
        if (existing != null) {
            manager.cancel(existing)
            existing.cancel()
        }
        if (next == null) return
        val fireIntent = baseFireIntent(context).apply {
            putExtra(EXTRA_ALARM_ID, next.id)
            putExtra(EXTRA_LABEL, next.label)
            putExtra(EXTRA_TUNE, next.tune)
            putExtra(EXTRA_VOLUME, next.volume)
            putExtra(EXTRA_DUE_AT, next.dueAt)
            putExtra(EXTRA_ALARM_MODIFIED, next.modified)
        }
        val pendingIntent = PendingIntent.getBroadcast(
            context,
            REQUEST_CODE,
            fireIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val canExact = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            manager.canScheduleExactAlarms()
        } else {
            true
        }
        try {
            if (canExact) {
                manager.setExactAndAllowWhileIdle(
                    AlarmManager.RTC_WAKEUP,
                    next.dueAt,
                    pendingIntent,
                )
            } else {
                manager.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, next.dueAt, pendingIntent)
            }
        } catch (error: SecurityException) {
            Log.w(
                RELIABILITY_TAG,
                "event=alarm_rescheduled platform=android reason=exact_alarm_permission outcome=fallback_allow_while_idle",
            )
            try {
                manager.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, next.dueAt, pendingIntent)
            } catch (fallbackError: Throwable) {
                Log.w(
                    RELIABILITY_TAG,
                    "event=alarm_scheduling_failure platform=android stage=set_alarm error=${fallbackError.javaClass.simpleName}",
                )
            }
        } catch (error: Throwable) {
            Log.w(
                RELIABILITY_TAG,
                "event=alarm_scheduling_failure platform=android stage=set_alarm error=${error.javaClass.simpleName}",
            )
        }
    }

    fun handleAlarmFired(context: Context, intent: Intent) {
        val alarmId = intent.getStringExtra(EXTRA_ALARM_ID) ?: return
        val dueAt = intent.getLongExtra(EXTRA_DUE_AT, 0L)
        val scheduledModified = intent.getLongExtra(EXTRA_ALARM_MODIFIED, -1L)
        if (dueAt <= 0L
            || !pendingSnapshotMatches(context, alarmId, dueAt, scheduledModified)
            || !isAlarmOccurrenceCurrent(context, alarmId, dueAt, scheduledModified)
        ) {
            Log.i(
                RELIABILITY_TAG,
                "event=alarm_missed platform=android reason=stale_or_invalid",
            )
            return
        }
        val label = intent.getStringExtra(EXTRA_LABEL).orEmpty().ifEmpty { "Alarm" }
        val tune = intent.getStringExtra(EXTRA_TUNE).orEmpty().ifEmpty { "rooster" }
        val volume = intent.getFloatExtra(EXTRA_VOLUME, 0.9f).coerceIn(0f, 1f)
        val latenessMs = (System.currentTimeMillis() - dueAt).coerceAtLeast(0L)
        Log.i(
            RELIABILITY_TAG,
            "event=alarm_fired platform=android wake_source=alarmmanager lateness_ms=$latenessMs",
        )
        recordFired(context, alarmId, dueAt)
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .edit()
            .putString(KEY_FIRING_ALARM_ID, alarmId)
            .putLong(KEY_FIRING_DUE_AT, dueAt)
            .putLong(KEY_FIRING_MODIFIED, scheduledModified)
            .apply()
        // Schedule the next occurrence immediately. Catch-up scheduling skips
        // the just-fired (id, dueAt) pair while preserving any other alarm that
        // is also due at the same time.
        sync(context, catchUp = true)

        val bytes = readCachedTune(context, tune)
        if (bytes != null) {
            try {
                AudioPlaybackService.start(context, tune, bytes, volume, true)
            } catch (error: Throwable) {
                Log.w(
                    RELIABILITY_TAG,
                    "event=alarm_playback_failure platform=android stage=audio_start error=${error.javaClass.simpleName}",
                )
            }
        }
        val launchIntent = Intent(context, MainActivity::class.java).apply {
            addFlags(
                Intent.FLAG_ACTIVITY_NEW_TASK or
                    Intent.FLAG_ACTIVITY_SINGLE_TOP or
                    Intent.FLAG_ACTIVITY_CLEAR_TOP,
            )
            putExtra(EXTRA_ALARM_ID, alarmId)
            putExtra(EXTRA_DUE_AT, dueAt)
            putExtra(EXTRA_LABEL, label)
            putExtra(EXTRA_TUNE, tune)
            putExtra(EXTRA_VOLUME, volume)
        }
        postAlarmNotification(context, launchIntent, alarmId, dueAt, label)
        try {
            context.startActivity(launchIntent)
        } catch (error: Throwable) {
            Log.w(
                RELIABILITY_TAG,
                "event=alarm_failure platform=android stage=activity_launch error=${error.javaClass.simpleName}",
            )
        }
    }

    private fun readCachedTune(context: Context, tune: String): ByteArray? {
        val safeName = tune.replace('/', '_').replace("..", "")
        val dir = AppStateStore.audioDir(context)
        for (ext in listOf("opus", "wav", "flac")) {
            val file = File(dir, "$safeName.$ext")
            if (file.exists()) {
                try {
                    return file.readBytes()
                } catch (_: Throwable) {
                }
            }
        }
        return null
    }

    fun ensureAlarmChannel(context: Context) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        val manager = context.getSystemService(NotificationManager::class.java) ?: return
        if (manager.getNotificationChannel(ALARM_CHANNEL_ID) != null) return
        val channel = NotificationChannel(
            ALARM_CHANNEL_ID,
            ALARM_CHANNEL_NAME,
            NotificationManager.IMPORTANCE_HIGH,
        )
        channel.description = "Alarm ringing notifications"
        channel.setSound(null, null)
        channel.enableVibration(false)
        channel.lockscreenVisibility = Notification.VISIBILITY_PUBLIC
        manager.createNotificationChannel(channel)
    }

    /**
     * Validates that the alarm notification channel is still allowed at high
     * importance (required for heads-up/full-screen alarm alerts). Missing
     * channels on fresh installs are treated as allowed and created on demand.
     */
    fun alarmChannelAllowed(context: Context): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return true
        val manager = context.getSystemService(NotificationManager::class.java) ?: return false
        val channel = manager.getNotificationChannel(ALARM_CHANNEL_ID) ?: return true
        return channel.importance >= NotificationManager.IMPORTANCE_HIGH
    }

    private fun postAlarmNotification(
        context: Context,
        launchIntent: Intent,
        alarmId: String,
        dueAt: Long,
        label: String,
    ) {
        ensureAlarmChannel(context)
        val fullScreenIntent = PendingIntent.getActivity(
            context,
            alarmId.hashCode(),
            launchIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val snoozePendingIntent = AlarmNotifications.actionPendingIntent(
            context,
            ACTION_SNOOZE,
            alarmId,
            dueAt,
            REQUEST_ALARM_SNOOZE,
        )
        val stopPendingIntent = AlarmNotifications.actionPendingIntent(
            context,
            ACTION_STOP,
            alarmId,
            dueAt,
            REQUEST_ALARM_STOP,
        )
        val builder = AlarmNotifications.baseBuilder(
            context,
            ALARM_CHANNEL_ID,
            "Untamo alarm",
            label,
        )
            .setFullScreenIntent(fullScreenIntent, true)
            .setContentIntent(fullScreenIntent)
            .addAction(0, "Snooze", snoozePendingIntent)
            .addAction(0, "Stop", stopPendingIntent)
        AlarmNotifications.applyForegroundBehavior(builder)
        val manager = context.getSystemService(NotificationManager::class.java)
        manager.notify(FIRING_NOTIFICATION_ID, builder.build())
    }

    fun clearFiringNotification(context: Context) {
        val manager = context.getSystemService(NotificationManager::class.java)
        manager.cancel(FIRING_NOTIFICATION_ID)
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .edit()
            .remove(KEY_FIRING_ALARM_ID)
            .remove(KEY_FIRING_DUE_AT)
            .remove(KEY_FIRING_MODIFIED)
            .apply()
    }
}
