package com.untamo.app

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import java.util.concurrent.atomic.AtomicInteger

/**
 * Generic app alerts (as opposed to ringing alarms, which live in
 * [AlarmScheduler]). Uses its own high-importance channel so Android users can
 * tune alert sound/vibration/lockscreen visibility separately from alarm
 * playback and ring notifications.
 */
object AppNotifications {
    const val EXTRA_ROUTE = "untamo_notification_route"
    const val EXTRA_REMINDER_ID = "untamo_notification_reminder_id"
    private const val CHANNEL_ID = "untamo_notifications"
    private const val CHANNEL_NAME = "App notifications"
    private const val BASE_NOTIFICATION_ID = 4300
    private val nextId = AtomicInteger(0)

    fun areEnabled(context: Context): Boolean {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            return false
        }
        val manager = context.getSystemService(NotificationManager::class.java) ?: return false
        if (!manager.areNotificationsEnabled()) return false
        createChannel(context)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val channel = manager.getNotificationChannel(CHANNEL_ID)
            if (channel != null && channel.importance == NotificationManager.IMPORTANCE_NONE) {
                return false
            }
        }
        return true
    }

    fun show(context: Context, title: String, body: String): Boolean =
        show(context, title, body, route = null, reminderId = null, category = null)

    fun showReminder(
        context: Context,
        title: String,
        body: String,
        route: String,
        reminderId: String,
    ): Boolean =
        show(
            context,
            title,
            body,
            route = route,
            reminderId = reminderId,
            category = NotificationCompat.CATEGORY_REMINDER,
        )

    private fun show(
        context: Context,
        title: String,
        body: String,
        route: String?,
        reminderId: String?,
        category: String?,
    ): Boolean {
        if (!areEnabled(context)) return false
        createChannel(context)
        val id = BASE_NOTIFICATION_ID + Math.floorMod(nextId.getAndIncrement(), 1000)
        val launchIntent = Intent(context, MainActivity::class.java).apply {
            addFlags(
                Intent.FLAG_ACTIVITY_NEW_TASK or
                    Intent.FLAG_ACTIVITY_SINGLE_TOP or
                    Intent.FLAG_ACTIVITY_CLEAR_TOP,
            )
            if (!route.isNullOrBlank()) {
                putExtra(EXTRA_ROUTE, route)
                if (!reminderId.isNullOrBlank()) {
                    putExtra(EXTRA_REMINDER_ID, reminderId)
                }
            }
        }
        val contentIntent = PendingIntent.getActivity(
            context,
            id,
            launchIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val builder = NotificationCompat.Builder(context, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_notification_alarm)
            .setContentTitle(title)
            .setContentText(body)
            .setStyle(NotificationCompat.BigTextStyle().bigText(body))
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
            .setAutoCancel(true)
            .setContentIntent(contentIntent)
        if (!category.isNullOrBlank()) {
            builder.setCategory(category)
        }
        val manager = context.getSystemService(NotificationManager::class.java)
        manager.notify(id, builder.build())
        return true
    }

    private fun createChannel(context: Context) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        val manager = context.getSystemService(NotificationManager::class.java)
        if (manager.getNotificationChannel(CHANNEL_ID) != null) return
        val channel = NotificationChannel(
            CHANNEL_ID,
            CHANNEL_NAME,
            NotificationManager.IMPORTANCE_HIGH,
        )
        channel.description = "Alerts and reminders from Untamo"
        channel.lockscreenVisibility = android.app.Notification.VISIBILITY_PUBLIC
        manager.createNotificationChannel(channel)
    }
}
