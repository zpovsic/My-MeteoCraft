package com.meteocraft.app.widget

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.os.Build
import android.util.SizeF
import android.view.View
import android.widget.RemoteViews
import com.meteocraft.app.MainActivity
import com.meteocraft.app.R
import com.meteocraft.app.bridge.DashboardSnapshot

object MeteoWidgetRenderer {
    private const val COLOR_GOOD = 0xFF34D399.toInt()
    private const val COLOR_WARN = 0xFFFB923C.toInt()
    private const val COLOR_BAD = 0xFFF87171.toInt()
    private const val COLOR_MUTED = 0xFF9AA5BA.toInt()
    private const val COLOR_DIM = 0xFF6B768C.toInt()

    fun updateFromApp(
        context: Context,
        snapshot: DashboardSnapshot,
        skyIcon: Bitmap?,
    ) {
        val (data, icon) = MeteoWidgetStore.saveFromSnapshot(context, snapshot, skyIcon)
        updateAllWidgets(context, data, icon, isRefreshing = false)
    }

    fun updateAllWidgets(
        context: Context,
        data: MeteoWidgetData? = null,
        skyIcon: Bitmap? = null,
        isRefreshing: Boolean = false,
    ) {
        val appCtx = context.applicationContext
        val manager = AppWidgetManager.getInstance(appCtx)
        val ids = manager.getAppWidgetIds(ComponentName(appCtx, MeteoWidgetProvider::class.java))
        if (ids.isEmpty()) return

        val (resolvedData, resolvedIcon) = if (data != null) {
            data to skyIcon
        } else {
            MeteoWidgetStore.load(appCtx)
        }
        updateWidgets(appCtx, manager, ids, resolvedData, resolvedIcon, isRefreshing)
    }

    fun updateWidgets(
        context: Context,
        appWidgetManager: AppWidgetManager,
        appWidgetIds: IntArray,
        data: MeteoWidgetData? = null,
        skyIcon: Bitmap? = null,
        isRefreshing: Boolean = false,
    ) {
        if (appWidgetIds.isEmpty()) return
        val appCtx = context.applicationContext
        val (resolvedData, resolvedIcon) = if (data != null) {
            data to skyIcon
        } else {
            MeteoWidgetStore.load(appCtx)
        }

        val openAppIntent = createOpenAppPendingIntent(appCtx)
        val refreshIntent = createRefreshPendingIntent(appCtx)

        for (widgetId in appWidgetIds) {
            val remoteViews = buildResponsiveViews(
                context = appCtx,
                appWidgetManager = appWidgetManager,
                appWidgetId = widgetId,
                data = resolvedData,
                skyIcon = resolvedIcon,
                openAppIntent = openAppIntent,
                refreshIntent = refreshIntent,
                isRefreshing = isRefreshing,
            )
            appWidgetManager.updateAppWidget(widgetId, remoteViews)
        }
    }

    private fun buildResponsiveViews(
        context: Context,
        appWidgetManager: AppWidgetManager,
        appWidgetId: Int,
        data: MeteoWidgetData,
        skyIcon: Bitmap?,
        openAppIntent: PendingIntent,
        refreshIntent: PendingIntent,
        isRefreshing: Boolean,
    ): RemoteViews {
        val compact = buildCompactViews(context, data, skyIcon, openAppIntent)
        val bar = buildBarViews(context, data, skyIcon, openAppIntent, refreshIntent, isRefreshing)
        val card = buildCardViews(context, data, skyIcon, openAppIntent, refreshIntent, isRefreshing)

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            return RemoteViews(
                mapOf(
                    SizeF(110f, 50f) to compact,
                    SizeF(210f, 50f) to bar,
                    SizeF(210f, 110f) to card,
                ),
            )
        }

        val options = appWidgetManager.getAppWidgetOptions(appWidgetId)
        val minWidth = options.getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH, 220)
        val minHeight = options.getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_HEIGHT, 60)
        return when {
            minWidth < 210 -> compact
            minHeight >= 110 -> card
            else -> bar
        }
    }

    private fun buildCompactViews(
        context: Context,
        data: MeteoWidgetData,
        skyIcon: Bitmap?,
        openAppIntent: PendingIntent,
    ): RemoteViews {
        return RemoteViews(context.packageName, R.layout.widget_meteo_compact).apply {
            setOnClickPendingIntent(R.id.widget_root, openAppIntent)
            bindSkyIcon(this, skyIcon)
            setTextViewText(R.id.widget_temp, data.tempText)
            setTextColor(R.id.widget_temp, data.tempColor)
            val subtitle = when {
                data.mode == "arso_fallback" && data.hasData -> "${data.weatherText} · ARSO"
                data.mode == "stale" && data.hasData -> "${data.weatherText} · Stale"
                else -> data.weatherText
            }
            setTextViewText(R.id.widget_weather, subtitle)
        }
    }

    private fun buildBarViews(
        context: Context,
        data: MeteoWidgetData,
        skyIcon: Bitmap?,
        openAppIntent: PendingIntent,
        refreshIntent: PendingIntent,
        isRefreshing: Boolean,
    ): RemoteViews {
        return RemoteViews(context.packageName, R.layout.widget_meteo_bar).apply {
            setOnClickPendingIntent(R.id.widget_root, openAppIntent)
            setOnClickPendingIntent(R.id.widget_refresh_btn, refreshIntent)
            bindSkyIcon(this, skyIcon)
            setTextViewText(R.id.widget_temp, data.tempText)
            setTextColor(R.id.widget_temp, data.tempColor)
            setTextViewText(R.id.widget_weather, data.weatherText)

            val metaText = if (isRefreshing) {
                "Updating…"
            } else {
                buildList {
                    add(data.shortLocation)
                    if (data.mode != "live" && data.statusLabel.isNotBlank()) {
                        add(data.statusLabel)
                    }
                    if (data.updatedClock.isNotBlank()) {
                        add(data.updatedClock)
                    }
                }.joinToString(" · ")
            }
            setTextViewText(R.id.widget_meta, metaText)
            setTextColor(
                R.id.widget_meta,
                when {
                    isRefreshing -> MeteoWidgetData.DEFAULT_ACCENT_COLOR
                    data.mode == "arso_fallback" || data.mode == "stale" -> COLOR_WARN
                    data.mode == "offline" -> COLOR_BAD
                    else -> COLOR_MUTED
                },
            )
        }
    }

    private fun buildCardViews(
        context: Context,
        data: MeteoWidgetData,
        skyIcon: Bitmap?,
        openAppIntent: PendingIntent,
        refreshIntent: PendingIntent,
        isRefreshing: Boolean,
    ): RemoteViews {
        return RemoteViews(context.packageName, R.layout.widget_meteo_card).apply {
            setOnClickPendingIntent(R.id.widget_root, openAppIntent)
            setOnClickPendingIntent(R.id.widget_refresh_btn, refreshIntent)
            bindSkyIcon(this, skyIcon)

            setTextViewText(R.id.widget_location, data.locationText)

            val (badgeBg, badgeColor) = when (data.mode) {
                "live" -> R.drawable.widget_badge_live to COLOR_GOOD
                "arso_fallback", "stale" -> R.drawable.widget_badge_warn to COLOR_WARN
                else -> R.drawable.widget_badge_error to COLOR_BAD
            }
            setInt(R.id.widget_status_badge, "setBackgroundResource", badgeBg)
            setTextColor(R.id.widget_status_badge, badgeColor)
            setTextViewText(
                R.id.widget_status_badge,
                if (isRefreshing) "Updating" else data.statusLabel.ifBlank { "Live" },
            )

            val clockText = if (isRefreshing) "…" else data.updatedClock
            if (clockText.isBlank()) {
                setViewVisibility(R.id.widget_updated, View.GONE)
            } else {
                setViewVisibility(R.id.widget_updated, View.VISIBLE)
                setTextViewText(R.id.widget_updated, clockText)
            }

            setTextViewText(R.id.widget_temp, data.tempText)
            setTextColor(R.id.widget_temp, data.tempColor)
            setTextViewText(R.id.widget_weather, data.weatherText)

            if (data.conditionsDetail.isBlank()) {
                setViewVisibility(R.id.widget_detail, View.GONE)
            } else {
                setViewVisibility(R.id.widget_detail, View.VISIBLE)
                setTextViewText(R.id.widget_detail, data.conditionsDetail)
            }

            val footerParts = buildList {
                if (data.feelsLike != "—") add("Feels ${data.feelsLike}")
                if (data.windText != "—") add("Wind ${data.windText}")
                if (data.humidityText != "—") add("Hum ${data.humidityText}")
            }
            if (footerParts.isEmpty()) {
                setTextViewText(R.id.widget_footer, "Tap to open MeteoCraft dashboard")
                setTextColor(R.id.widget_footer, COLOR_DIM)
            } else {
                setTextViewText(R.id.widget_footer, footerParts.joinToString("  ·  "))
                setTextColor(R.id.widget_footer, COLOR_MUTED)
            }
        }
    }

    private fun bindSkyIcon(views: RemoteViews, skyIcon: Bitmap?) {
        if (skyIcon != null) {
            views.setImageViewBitmap(R.id.widget_sky_icon, skyIcon)
        } else {
            views.setImageViewResource(R.id.widget_sky_icon, R.drawable.ic_launcher_foreground)
        }
    }

    private fun createOpenAppPendingIntent(context: Context): PendingIntent {
        val intent = Intent(context, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_NEW_TASK or
                Intent.FLAG_ACTIVITY_CLEAR_TOP or
                Intent.FLAG_ACTIVITY_SINGLE_TOP
        }
        return PendingIntent.getActivity(
            context,
            REQ_OPEN_APP,
            intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
    }

    private fun createRefreshPendingIntent(context: Context): PendingIntent {
        val intent = Intent(context, MeteoWidgetProvider::class.java).apply {
            action = MeteoWidgetProvider.ACTION_REFRESH
        }
        return PendingIntent.getBroadcast(
            context,
            REQ_REFRESH,
            intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
    }

    private const val REQ_OPEN_APP = 1001
    private const val REQ_REFRESH = 1002
}
