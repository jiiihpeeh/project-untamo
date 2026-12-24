package com.untamo.app

import android.app.AlarmManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Build
import org.json.JSONObject
import java.util.concurrent.Executors

/**
 * Dedicated non-alarm reminder scheduler for running countdown timers. It is
 * separate from [AlarmScheduler] so timer completion posts a reminder
 * notification with a Timers deep link instead of ringing/full-screening like
 * an alarm.
 */
object ReminderScheduler {
    const val ACTION_FIRE_REMINDER = "com.untamo.app.action.FIRE_REMINDER"
    const val EXTRA_REMINDER_ID = "untamo_reminder_id"
    const val EXTRA_REMINDER_TITLE = "untamo_reminder_title"
    const val EXTRA_REMINDER_DUE_AT = "untamo_reminder_due_at"

    private const val REQUEST_CODE = 9010
    private const val PREFS = "untamo_reminder_scheduler"
    private const val KEY_SNAPSHOT = "next_reminder"
    private val reminderExecutor = Executors.newSingleThreadExecutor()

    data class ScheduledReminder(
        val id: String,
        val title: String,
        val dueAt: Long,
    )

    private data class DueReminder(
        val id: String,
        val title: String,
    )

    private fun takeDueReminders(context: Context): List<DueReminder> {
        val raw = try {
            takeDueRemindersNative(AppStateStore.statePath(context))
        } catch (_: Throwable) {
            return emptyList()
        }
        return try {
            val array = JSONObject(raw).optJSONArray("reminders") ?: return emptyList()
            (0 until array.length()).mapNotNull { index ->
                val item = array.optJSONObject(index) ?: return@mapNotNull null
                val id = item.optString("id")
                if (id.isBlank()) {
                    null
                } else {
                    DueReminder(
                        id = id,
                        title = item.optString("title").ifBlank { "Timer" },
                    )
                }
            }
        } catch (_: Throwable) {
            emptyList()
        }
    }

    private fun baseFireIntent(context: Context): Intent =
        Intent(context, ReminderReceiver::class.java).setAction(ACTION_FIRE_REMINDER)

    private fun parseSnapshot(json: String): ScheduledReminder? {
        if (json.isBlank()) return null
        return try {
            val obj = JSONObject(json)
            val id = obj.optString("id")
            if (id.isBlank()) {
                null
            } else {
                ScheduledReminder(
                    id = id,
                    title = obj.optString("title").ifBlank { "Timer" },
                    dueAt = obj.optLong("dueAt"),
                )
            }
        } catch (_: Throwable) {
            null
        }
    }

    private fun computeNext(context: Context): ScheduledReminder? {
        val file = AppStateStore.stateFile(context)
        if (!file.exists()) return null
        val stateJson = try {
            file.readText()
        } catch (_: Throwable) {
            return null
        }
        val nextJson = try {
            computeNextReminderJson(stateJson)
        } catch (_: Throwable) {
            ""
        }
        return parseSnapshot(nextJson)
    }

    /**
     * Recomputes the earliest live countdown timer for the current device from
     * the persisted snapshot and registers it with AlarmManager.
     */
    @Synchronized
    fun sync(context: Context) {
        val appContext = context.applicationContext
        if (!MainActivity.isInForeground()) {
            val due = takeDueReminders(appContext)
            for (reminder in due) {
                AppNotifications.showReminder(
                    appContext,
                    "Timer",
                    "${reminder.title} finished",
                    route = "timers",
                    reminderId = reminder.id,
                )
            }
            if (due.isNotEmpty()) {
                BaselineSync.scheduleNow(appContext)
            }
        }
        val next = computeNext(appContext)
        val prefs = appContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        prefs.edit().putString(KEY_SNAPSHOT, if (next == null) "" else JSONObject().apply {
            put("id", next.id)
            put("title", next.title)
            put("dueAt", next.dueAt)
        }.toString()).apply()

        val manager = appContext.getSystemService(Context.ALARM_SERVICE) as AlarmManager
        val existing = PendingIntent.getBroadcast(
            appContext,
            REQUEST_CODE,
            baseFireIntent(appContext),
            PendingIntent.FLAG_NO_CREATE or PendingIntent.FLAG_IMMUTABLE,
        )
        if (existing != null) {
            manager.cancel(existing)
            existing.cancel()
        }
        if (next == null) return
        val fireIntent = baseFireIntent(appContext).apply {
            putExtra(EXTRA_REMINDER_ID, next.id)
            putExtra(EXTRA_REMINDER_TITLE, next.title)
            putExtra(EXTRA_REMINDER_DUE_AT, next.dueAt)
        }
        val pendingIntent = PendingIntent.getBroadcast(
            appContext,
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

    fun handleReminderFiredAsync(
        context: Context,
        intent: Intent,
        pendingResult: BroadcastReceiver.PendingResult?,
    ) {
        reminderExecutor.execute {
            try {
                handleReminderFired(context, intent)
            } catch (_: Throwable) {
            } finally {
                pendingResult?.finish()
            }
        }
    }

    fun handleReminderFired(context: Context, intent: Intent) {
        val appContext = context.applicationContext
        val reminderId = intent.getStringExtra(EXTRA_REMINDER_ID) ?: return
        if (reminderId.isBlank()) return
        val timerTitle = intent.getStringExtra(EXTRA_REMINDER_TITLE).orEmpty().ifBlank { "Timer" }

        // Reschedule for any following timer first.
        sync(appContext)
        if (MainActivity.isInForeground()) {
            // The foreground Rust loop owns timer completion, sound, popup, and
            // notification so a native reminder would duplicate it.
            return
        }

        val stateFile = AppStateStore.stateFile(appContext)
        val stateJson = try {
            if (stateFile.isFile) stateFile.readText() else ""
        } catch (_: Throwable) {
            ""
        }
        if (stateJson.isEmpty() || !isReminderDue(stateJson, reminderId)) {
            return
        }

        val resultJson = try {
            completeTimerReminderNative(AppStateStore.statePath(appContext), reminderId)
        } catch (_: Throwable) {
            ""
        }
        val result = try {
            JSONObject(resultJson)
        } catch (_: Throwable) {
            JSONObject()
        }
        if (result.optString("status") != "completed") {
            return
        }
        AppNotifications.showReminder(
            appContext,
            "Timer",
            "$timerTitle finished",
            route = "timers",
            reminderId = reminderId,
        )
        if (result.optBoolean("offline", false)) {
            BaselineSync.scheduleNow(appContext)
        }
        AlarmScheduler.sync(appContext)
        sync(appContext)
    }
}

class ReminderReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent?) {
        val safeIntent = intent ?: return
        if (safeIntent.action == ReminderScheduler.ACTION_FIRE_REMINDER) {
            ReminderScheduler.handleReminderFiredAsync(
                context.applicationContext,
                safeIntent,
                goAsync(),
            )
        }
    }
}
