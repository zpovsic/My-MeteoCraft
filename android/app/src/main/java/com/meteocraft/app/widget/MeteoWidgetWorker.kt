package com.meteocraft.app.widget

import android.content.Context
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import com.meteocraft.app.bridge.MeteoBridge
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.util.concurrent.TimeUnit

class MeteoWidgetWorker(
    appContext: Context,
    params: WorkerParameters,
) : CoroutineWorker(appContext, params) {

    override suspend fun doWork(): Result = withContext(Dispatchers.IO) {
        val ok = refreshNow(applicationContext)
        if (ok) Result.success() else Result.retry()
    }

    companion object {
        private const val UNIQUE_PERIODIC_WORK = "meteocraft_widget_periodic_refresh"
        private const val UNIQUE_IMMEDIATE_WORK = "meteocraft_widget_immediate_refresh"
        private const val SKY_ICON_SIZE_PX = 144

        fun refreshNow(context: Context): Boolean {
            return runCatching {
                val appCtx = context.applicationContext
                MeteoBridge.ensureInitialized(appCtx)
                val snapshot = MeteoBridge.fetchDashboard()
                val icon = MeteoBridge.renderSkyIcon(SKY_ICON_SIZE_PX)
                val (data, savedIcon) = MeteoWidgetStore.saveFromSnapshot(appCtx, snapshot, icon)
                MeteoWidgetRenderer.updateAllWidgets(appCtx, data, savedIcon, isRefreshing = false)
                snapshot.ok
            }.getOrElse {
                MeteoWidgetRenderer.updateAllWidgets(context.applicationContext, isRefreshing = false)
                false
            }
        }

        fun schedulePeriodic(context: Context) {
            val constraints = Constraints.Builder()
                .setRequiredNetworkType(NetworkType.CONNECTED)
                .build()
            val request = PeriodicWorkRequestBuilder<MeteoWidgetWorker>(15, TimeUnit.MINUTES)
                .setConstraints(constraints)
                .build()
            WorkManager.getInstance(context.applicationContext).enqueueUniquePeriodicWork(
                UNIQUE_PERIODIC_WORK,
                ExistingPeriodicWorkPolicy.KEEP,
                request,
            )
        }

        fun enqueueImmediate(context: Context) {
            val request = OneTimeWorkRequestBuilder<MeteoWidgetWorker>().build()
            WorkManager.getInstance(context.applicationContext).enqueueUniqueWork(
                UNIQUE_IMMEDIATE_WORK,
                ExistingWorkPolicy.REPLACE,
                request,
            )
        }

        fun cancelPeriodic(context: Context) {
            WorkManager.getInstance(context.applicationContext).cancelUniqueWork(UNIQUE_PERIODIC_WORK)
        }
    }
}
