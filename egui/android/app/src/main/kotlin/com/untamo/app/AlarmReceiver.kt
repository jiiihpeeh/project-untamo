package com.untamo.app

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

class AlarmReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent?) {
        val safeIntent = intent ?: return
        if (safeIntent.action == AlarmScheduler.ACTION_FIRE) {
            AlarmScheduler.handleAlarmFired(context.applicationContext, safeIntent)
        }
    }
}
