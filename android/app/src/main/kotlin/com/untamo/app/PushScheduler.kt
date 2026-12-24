package com.untamo.app

import android.content.Context
import androidx.work.BackoffPolicy
import androidx.work.Constraints
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequest
import androidx.work.PeriodicWorkRequest
import androidx.work.WorkManager
import androidx.work.workDataOf
import java.util.concurrent.TimeUnit

internal object PushScheduler {
    private const val WORK_KEEPALIVE = "untamo-push-keepalive"
    private const val WORK_SYNC = "untamo-push-sync"
    private const val WORK_TOKEN_REFRESH = "untamo-push-token-refresh"
    private const val WORK_CLEANUP = "untamo-push-cleanup"

    private fun networkConstraints(): Constraints =
        Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build()

    fun scheduleSync(context: Context) {
        val request = OneTimeWorkRequest.Builder(PushSyncWorker::class.java)
            .setConstraints(networkConstraints())
            .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 30, TimeUnit.SECONDS)
            .build()
        WorkManager.getInstance(context.applicationContext)
            .enqueueUniqueWork(WORK_SYNC, ExistingWorkPolicy.APPEND_OR_REPLACE, request)
    }

    fun scheduleKeepalive(context: Context) {
        val request = PeriodicWorkRequest.Builder(PushKeepaliveWorker::class.java, 24, TimeUnit.HOURS)
            .setConstraints(networkConstraints())
            .build()
        WorkManager.getInstance(context.applicationContext)
            .enqueueUniquePeriodicWork(
                WORK_KEEPALIVE,
                ExistingPeriodicWorkPolicy.UPDATE,
                request,
            )
    }

    fun scheduleCleanup(context: Context) {
        val request = OneTimeWorkRequest.Builder(PushCleanupWorker::class.java)
            .setConstraints(networkConstraints())
            .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 30, TimeUnit.SECONDS)
            .build()
        WorkManager.getInstance(context.applicationContext)
            .enqueueUniqueWork(WORK_CLEANUP, ExistingWorkPolicy.REPLACE, request)
    }

    fun scheduleTokenRefresh(context: Context, token: String) {
        val request = OneTimeWorkRequest.Builder(PushTokenWorker::class.java)
            .setConstraints(networkConstraints())
            .setInputData(workDataOf(PushWorkers.KEY_TOKEN to token))
            .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 30, TimeUnit.SECONDS)
            .build()
        WorkManager.getInstance(context.applicationContext)
            .enqueueUniqueWork(WORK_TOKEN_REFRESH, ExistingWorkPolicy.REPLACE, request)
    }

    fun cancelAll(context: Context) {
        val workManager = WorkManager.getInstance(context.applicationContext)
        workManager.cancelUniqueWork(WORK_KEEPALIVE)
        workManager.cancelUniqueWork(WORK_TOKEN_REFRESH)
        workManager.cancelUniqueWork(WORK_SYNC)
    }
}
