package com.untamo.app

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

class AlarmReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent?) {
        val safeIntent = intent ?: return
        when (safeIntent.action) {
            AlarmScheduler.ACTION_FIRE ->
                AlarmScheduler.handleAlarmFired(context.applicationContext, safeIntent)
            AlarmScheduler.ACTION_ALARM_ACTION -> {
                val action = safeIntent.getStringExtra(AlarmScheduler.EXTRA_ACTION) ?: return
                val alarmId = safeIntent.getStringExtra(AlarmScheduler.EXTRA_ALARM_ID).orEmpty()
                val dueAt = safeIntent.getLongExtra(AlarmScheduler.EXTRA_DUE_AT, 0L)
                AlarmScheduler.handleAlarmAction(
                    context.applicationContext,
                    action,
                    alarmId,
                    dueAt,
                    goAsync(),
                )
            }
        }
    }
}
