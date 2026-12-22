package com.untamo.app

import android.Manifest
import android.app.AlarmManager
import android.app.NotificationManager
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.os.PowerManager
import org.json.JSONObject

internal object PermissionStatus {
    fun notificationPermissionGranted(context: Context): Boolean =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU ||
            context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) ==
            PackageManager.PERMISSION_GRANTED

    private fun notificationsAllowed(context: Context): Boolean {
        val manager = context.getSystemService(NotificationManager::class.java)
        return manager?.areNotificationsEnabled() ?: notificationPermissionGranted(context)
    }

    private fun fullScreenAllowed(context: Context): Boolean =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            context.getSystemService(NotificationManager::class.java)?.canUseFullScreenIntent() ?: false
        } else {
            true
        }

    private fun exactAlarmAllowed(context: Context): Boolean =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            context.getSystemService(AlarmManager::class.java)?.canScheduleExactAlarms() ?: false
        } else {
            true
        }

    fun batteryOptimizationIgnored(context: Context): Boolean =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
            context.getSystemService(PowerManager::class.java)
                ?.isIgnoringBatteryOptimizations(context.packageName) == true
        } else {
            true
        }

    fun buildJson(context: Context): String {
        val app = context.applicationContext
        return JSONObject().apply {
            put("notificationsAllowed", notificationsAllowed(app))
            put("fullScreenAllowed", fullScreenAllowed(app))
            put("exactAlarmAllowed", exactAlarmAllowed(app))
            put("alarmChannelAllowed", AlarmScheduler.alarmChannelAllowed(app))
            put("batteryUnrestricted", batteryOptimizationIgnored(app))
        }.toString()
    }
}
