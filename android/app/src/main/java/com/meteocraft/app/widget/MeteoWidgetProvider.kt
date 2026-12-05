package com.meteocraft.app.widget

import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.Context
import android.content.Intent
import android.os.Bundle
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import kotlin.time.Duration.Companion.milliseconds

class MeteoWidgetProvider : AppWidgetProvider() {

    override fun onEnabled(context: Context) {
        super.onEnabled(context)
        MeteoWidgetWorker.schedulePeriodic(context)
    }

    override fun onDisabled(context: Context) {
        super.onDisabled(context)
        MeteoWidgetWorker.cancelPeriodic(context)
    }

    override fun onUpdate(
        context: Context,
        appWidgetManager: AppWidgetManager,
        appWidgetIds: IntArray,
    ) {
        super.onUpdate(context, appWidgetManager, appWidgetIds)
        // Render cached state immediately so the widget is never blank.
        MeteoWidgetRenderer.updateWidgets(context, appWidgetManager, appWidgetIds)
        MeteoWidgetWorker.schedulePeriodic(context)
        triggerAsyncRefresh(context, showUpdatingIndicator = false)
    }

    override fun onAppWidgetOptionsChanged(
        context: Context,
        appWidgetManager: AppWidgetManager,
        appWidgetId: Int,
        newOptions: Bundle,
    ) {
        super.onAppWidgetOptionsChanged(context, appWidgetManager, appWidgetId, newOptions)
        MeteoWidgetRenderer.updateWidgets(context, appWidgetManager, intArrayOf(appWidgetId))
    }

    override fun onReceive(context: Context, intent: Intent) {
        super.onReceive(context, intent)
        if (intent.action == ACTION_REFRESH) {
            triggerAsyncRefresh(context, showUpdatingIndicator = true)
        }
    }

    private fun triggerAsyncRefresh(context: Context, showUpdatingIndicator: Boolean) {
        val appCtx = context.applicationContext
        if (showUpdatingIndicator) {
            MeteoWidgetRenderer.updateAllWidgets(appCtx, isRefreshing = true)
        }
        val pendingResult = goAsync()
        scope.launch {
            try {
                val finishedInTime = withTimeoutOrNull(8_500.milliseconds) {
                    MeteoWidgetWorker.refreshNow(appCtx)
                    true
                }
                if (finishedInTime == null) {
                    // Hand off to WorkManager if network is slow so the broadcast doesn't time out.
                    MeteoWidgetWorker.enqueueImmediate(appCtx)
                }
            } finally {
                pendingResult.finish()
            }
        }
    }

    companion object {
        const val ACTION_REFRESH = "com.meteocraft.app.widget.ACTION_REFRESH"
        private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    }
}
