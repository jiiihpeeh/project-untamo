package com.untamo.app

import android.app.AlarmManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.media.AudioManager
import android.os.Build
import androidx.core.app.NotificationCompat
import org.json.JSONObject
import java.io.File

object AlarmScheduler {
    const val ACTION_FIRE = "com.untamo.app.action.FIRE_ALARM"
    const val EXTRA_ALARM_ID = "untamo_alarm_id"
    const val EXTRA_LABEL = "untamo_alarm_label"
    const val EXTRA_TUNE = "untamo_alarm_tune"
    const val EXTRA_VOLUME = "untamo_alarm_volume"
    const val EXTRA_DUE_AT = "untamo_alarm_due_at"

    private const val REQUEST_CODE = 9001
    private const val ALARM_CHANNEL_ID = "untamo_alarms"
    private const val ALARM_CHANNEL_NAME = "Alarms"
    private const val FIRING_NOTIFICATION_ID = 4202
    private const val PREFS = "untamo_alarm_scheduler"
    private const val KEY_SNAPSHOT = "next_alarm"

    data class ScheduledAlarm(
        val id: String,
        val dueAt: Long,
        val label: String,
        val tune: String,
        val volume: Float,
        val closeTask: Boolean,
        val snoozePressMs: Long,
    )

    private fun stateFile(context: Context): File =
        File(File(context.filesDir, "untamo-egui"), "state.json")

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
            )
        } catch (_: Throwable) {
            null
        }
    }

    private fun computeNext(context: Context): ScheduledAlarm? {
        val file = stateFile(context)
        if (!file.exists()) return null
        val stateJson = try {
            file.readText()
        } catch (_: Throwable) {
            return null
        }
        val nextJson = try {
            computeNextAlarmJson(stateJson)
        } catch (_: Throwable) {
            ""
        }
        return parseSnapshot(nextJson)
    }

    /**
     * Recomputes the earliest active alarm for the current device from the
     * persisted state snapshot and registers it with AlarmManager.
     */
    fun sync(context: Context) {
        val next = computeNext(context)
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        prefs.edit().putString(KEY_SNAPSHOT, if (next == null) "" else JSONObject().apply {
            put("id", next.id)
            put("dueAt", next.dueAt)
            put("label", next.label)
            put("tune", next.tune)
            put("volume", next.volume.toDouble())
            put("closeTask", next.closeTask)
            put("snoozePressMs", next.snoozePressMs)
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
        } catch (_: SecurityException) {
            manager.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, next.dueAt, pendingIntent)
        }
    }

    fun handleAlarmFired(context: Context, intent: Intent) {
        val alarmId = intent.getStringExtra(EXTRA_ALARM_ID) ?: return
        val label = intent.getStringExtra(EXTRA_LABEL).orEmpty().ifEmpty { "Alarm" }
        val tune = intent.getStringExtra(EXTRA_TUNE).orEmpty().ifEmpty { "rooster" }
        val volume = intent.getFloatExtra(EXTRA_VOLUME, 0.9f).coerceIn(0f, 1f)
        // Schedule the next occurrence immediately (weekly/daily/etc.).
        sync(context)

        val bytes = readCachedTune(context, tune)
        if (bytes != null) {
            try {
                AudioPlaybackService.start(context, tune, bytes, volume, true)
            } catch (_: Throwable) {
            }
        }
        val launchIntent = Intent(context, MainActivity::class.java).apply {
            addFlags(
                Intent.FLAG_ACTIVITY_NEW_TASK or
                    Intent.FLAG_ACTIVITY_SINGLE_TOP or
                    Intent.FLAG_ACTIVITY_CLEAR_TOP,
            )
            putExtra(EXTRA_ALARM_ID, alarmId)
            putExtra(EXTRA_LABEL, label)
            putExtra(EXTRA_TUNE, tune)
            putExtra(EXTRA_VOLUME, volume)
        }
        postAlarmNotification(context, launchIntent, alarmId, label)
        try {
            context.startActivity(launchIntent)
        } catch (_: Throwable) {
        }
    }

    private fun readCachedTune(context: Context, tune: String): ByteArray? {
        val safeName = tune.replace('/', '_').replace("..", "")
        val dir = File(File(context.filesDir, "untamo-egui"), "audio")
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

    private fun createAlarmChannel(context: Context) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        val manager = context.getSystemService(NotificationManager::class.java)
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

    private fun postAlarmNotification(
        context: Context,
        launchIntent: Intent,
        alarmId: String,
        label: String,
    ) {
        createAlarmChannel(context)
        val fullScreenIntent = PendingIntent.getActivity(
            context,
            alarmId.hashCode(),
            launchIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val builder = NotificationCompat.Builder(context, ALARM_CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_notification_alarm)
            .setContentTitle("Untamo alarm")
            .setContentText(label)
            .setCategory(NotificationCompat.CATEGORY_ALARM)
            .setPriority(NotificationCompat.PRIORITY_MAX)
            .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
            .setOngoing(true)
            .setAutoCancel(false)
            .setFullScreenIntent(fullScreenIntent, true)
            .setContentIntent(fullScreenIntent)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            builder.setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
        }
        val manager = context.getSystemService(NotificationManager::class.java)
        manager.notify(FIRING_NOTIFICATION_ID, builder.build())
    }

    fun clearFiringNotification(context: Context) {
        val manager = context.getSystemService(NotificationManager::class.java)
        manager.cancel(FIRING_NOTIFICATION_ID)
    }
}
