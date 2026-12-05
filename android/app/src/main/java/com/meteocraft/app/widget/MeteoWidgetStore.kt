package com.meteocraft.app.widget

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Color
import com.meteocraft.app.bridge.DashboardSnapshot
import java.io.File
import java.io.FileOutputStream

data class MeteoWidgetData(
    val hasData: Boolean = false,
    val tempText: String = "—",
    val tempColor: Int = DEFAULT_ACCENT_COLOR,
    val weatherText: String = "Tap to load",
    val conditionsDetail: String = "",
    val feelsLike: String = "—",
    val windText: String = "—",
    val humidityText: String = "—",
    val locationText: String = "Ljubljana · Koseze",
    val shortLocation: String = "Koseze",
    val mode: String = "offline",
    val statusLabel: String = "Loading",
    val updatedClock: String = "",
) {
    companion object {
        const val DEFAULT_ACCENT_COLOR: Int = 0xFF4DA3FF.toInt()
    }
}

object MeteoWidgetStore {
    private const val PREFS_NAME = "meteocraft_widget_prefs"
    private const val ICON_FILE_NAME = "widget_sky_icon.png"

    private const val KEY_HAS_DATA = "has_data"
    private const val KEY_TEMP_TEXT = "temp_text"
    private const val KEY_TEMP_COLOR = "temp_color"
    private const val KEY_WEATHER_TEXT = "weather_text"
    private const val KEY_CONDITIONS_DETAIL = "conditions_detail"
    private const val KEY_FEELS_LIKE = "feels_like"
    private const val KEY_WIND_TEXT = "wind_text"
    private const val KEY_HUMIDITY_TEXT = "humidity_text"
    private const val KEY_LOCATION_TEXT = "location_text"
    private const val KEY_SHORT_LOCATION = "short_location"
    private const val KEY_MODE = "mode"
    private const val KEY_STATUS_LABEL = "status_label"
    private const val KEY_UPDATED_CLOCK = "updated_clock"

    fun saveFromSnapshot(
        context: Context,
        snapshot: DashboardSnapshot,
        skyIcon: Bitmap?,
    ): Pair<MeteoWidgetData, Bitmap?> {
        val appCtx = context.applicationContext
        val previous = loadData(appCtx)
        val now = snapshot.now

        val data = if (now != null) {
            val rgb = now.tempRgb
            val tempColor = if (rgb.size >= 3) {
                Color.rgb(
                    rgb[0].coerceIn(0, 255),
                    rgb[1].coerceIn(0, 255),
                    rgb[2].coerceIn(0, 255),
                )
            } else {
                MeteoWidgetData.DEFAULT_ACCENT_COLOR
            }

            val skyDesc = snapshot.sky?.description?.trim().orEmpty()
            val cond = now.conditions.trim()
            val weatherText = when {
                skyDesc.isNotEmpty() -> skyDesc
                cond.isNotEmpty() -> cond
                else -> "Ljubljana"
            }
            val detail = when {
                cond.isNotEmpty() && !cond.equals(weatherText, ignoreCase = true) -> cond
                now.feelsLike.isNotBlank() && now.feelsLike != "—" -> "Feels like ${now.feelsLike}"
                else -> ""
            }

            MeteoWidgetData(
                hasData = true,
                tempText = now.tempText.ifBlank { "—" },
                tempColor = tempColor,
                weatherText = weatherText,
                conditionsDetail = detail,
                feelsLike = now.feelsLike.ifBlank { "—" },
                windText = snapshot.wind?.speedText?.ifBlank { "—" } ?: "—",
                humidityText = snapshot.humidity?.value?.ifBlank { "—" } ?: "—",
                locationText = if (now.isArso) "Ljubljana · ARSO Bežigrad" else "Ljubljana · Koseze",
                shortLocation = if (now.isArso) "ARSO" else "Koseze",
                mode = snapshot.mode,
                statusLabel = snapshot.statusLabel.ifBlank { "Live" },
                updatedClock = snapshot.updatedClock,
            )
        } else if (previous.hasData) {
            // Keep last known weather values if offline during a background refresh.
            previous.copy(
                mode = snapshot.mode.ifBlank { "offline" },
                statusLabel = snapshot.statusLabel.ifBlank { "Offline" },
            )
        } else {
            MeteoWidgetData(
                hasData = false,
                tempText = "—",
                tempColor = MeteoWidgetData.DEFAULT_ACCENT_COLOR,
                weatherText = "Offline · tap to open",
                conditionsDetail = "",
                mode = "offline",
                statusLabel = "Offline",
                updatedClock = snapshot.updatedClock,
            )
        }

        val prefs = appCtx.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        prefs.edit()
            .putBoolean(KEY_HAS_DATA, data.hasData)
            .putString(KEY_TEMP_TEXT, data.tempText)
            .putInt(KEY_TEMP_COLOR, data.tempColor)
            .putString(KEY_WEATHER_TEXT, data.weatherText)
            .putString(KEY_CONDITIONS_DETAIL, data.conditionsDetail)
            .putString(KEY_FEELS_LIKE, data.feelsLike)
            .putString(KEY_WIND_TEXT, data.windText)
            .putString(KEY_HUMIDITY_TEXT, data.humidityText)
            .putString(KEY_LOCATION_TEXT, data.locationText)
            .putString(KEY_SHORT_LOCATION, data.shortLocation)
            .putString(KEY_MODE, data.mode)
            .putString(KEY_STATUS_LABEL, data.statusLabel)
            .putString(KEY_UPDATED_CLOCK, data.updatedClock)
            .apply()

        val iconToUse = if (skyIcon != null) {
            saveIcon(appCtx, skyIcon)
            skyIcon
        } else {
            loadIcon(appCtx)
        }
        return data to iconToUse
    }

    fun load(context: Context): Pair<MeteoWidgetData, Bitmap?> {
        val appCtx = context.applicationContext
        return loadData(appCtx) to loadIcon(appCtx)
    }

    private fun loadData(context: Context): MeteoWidgetData {
        val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val hasData = prefs.getBoolean(KEY_HAS_DATA, false)
        if (!hasData) return MeteoWidgetData()
        return MeteoWidgetData(
            hasData = true,
            tempText = prefs.getString(KEY_TEMP_TEXT, "—") ?: "—",
            tempColor = prefs.getInt(KEY_TEMP_COLOR, MeteoWidgetData.DEFAULT_ACCENT_COLOR),
            weatherText = prefs.getString(KEY_WEATHER_TEXT, "—") ?: "—",
            conditionsDetail = prefs.getString(KEY_CONDITIONS_DETAIL, "") ?: "",
            feelsLike = prefs.getString(KEY_FEELS_LIKE, "—") ?: "—",
            windText = prefs.getString(KEY_WIND_TEXT, "—") ?: "—",
            humidityText = prefs.getString(KEY_HUMIDITY_TEXT, "—") ?: "—",
            locationText = prefs.getString(KEY_LOCATION_TEXT, "Ljubljana · Koseze") ?: "Ljubljana · Koseze",
            shortLocation = prefs.getString(KEY_SHORT_LOCATION, "Koseze") ?: "Koseze",
            mode = prefs.getString(KEY_MODE, "live") ?: "live",
            statusLabel = prefs.getString(KEY_STATUS_LABEL, "Live") ?: "Live",
            updatedClock = prefs.getString(KEY_UPDATED_CLOCK, "") ?: "",
        )
    }

    private fun saveIcon(context: Context, bitmap: Bitmap) {
        val target = File(context.cacheDir, ICON_FILE_NAME)
        val tmp = File(context.cacheDir, "$ICON_FILE_NAME.tmp")
        runCatching {
            FileOutputStream(tmp).use { out ->
                bitmap.compress(Bitmap.CompressFormat.PNG, 100, out)
            }
            if (!tmp.renameTo(target)) {
                tmp.copyTo(target, overwrite = true)
                tmp.delete()
            }
        }
    }

    private fun loadIcon(context: Context): Bitmap? {
        val file = File(context.cacheDir, ICON_FILE_NAME)
        if (!file.exists()) return null
        return runCatching { BitmapFactory.decodeFile(file.absolutePath) }.getOrNull()
    }
}
