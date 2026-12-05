package com.meteocraft.app.bridge

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

@Serializable
data class AlertRuleDto(
    val key: String = "",
    val name: String = "",
    val rule: String = "",
    val enabled: Boolean = true,
)

@Serializable
data class InitResponse(
    val settings: String = "",
    val rules: List<AlertRuleDto> = emptyList(),
)

@Serializable
data class FiredAlertDto(
    val title: String = "",
    val body: String = "",
)

@Serializable
data class SkyDto(
    val description: String = "",
    val observed: String = "",
    val night: Boolean = false,
)

@Serializable
data class NowDto(
    val tempText: String = "—",
    val tempC: Float? = null,
    val tempRgb: List<Int> = listOf(77, 163, 255),
    val conditions: String = "",
    val feelsLike: String = "—",
    val dewPoint: String = "—",
    val todayMin: Float? = null,
    val todayAvg: Float? = null,
    val todayMax: Float? = null,
    val isArso: Boolean = false,
)

@Serializable
data class DaylightDto(
    val civilDawnMin: Int = 0,
    val sunriseMin: Int = 0,
    val solarNoonMin: Int = 720,
    val sunsetMin: Int = 1080,
    val civilDuskMin: Int = 1110,
    val nowMin: Int = 720,
    val sunrise: String = "—",
    val sunset: String = "—",
    val daylightDuration: String = "—",
    val statusText: String = "",
    val twilightSummary: String = "",
    val tooltip: String = "",
    val isDaylight: Boolean = true,
    val isTwilight: Boolean = false,
)

@Serializable
data class MoonDto(
    val angleDeg: Float = 0f,
    val name: String = "",
    val percent: Int = 0,
    val ageDays: Float = 0f,
)

@Serializable
data class SkyEventDto(
    val icon: String = "",
    val title: String = "",
    val whenText: String = "",
    val detail: String = "",
) {
    // Rust serializes field name "when" — handled via @SerialName below if needed
}

@Serializable
data class RawSkyEventDto(
    val icon: String = "",
    val title: String = "",
    val `when`: String = "",
    val detail: String = "",
)

@Serializable
data class AstronomyDto(
    val zodiacSymbol: String = "",
    val zodiacName: String = "",
    val daylight: DaylightDto = DaylightDto(),
    val moon: MoonDto = MoonDto(),
    val events: List<RawSkyEventDto> = emptyList(),
)

@Serializable
data class WindDto(
    val speedText: String = "—",
    val speedKmh: Float? = null,
    val gustKmh: Float? = null,
    val beaufort: String = "",
    val compassPoint: String = "—",
    val directionDeg: Float? = null,
    val directionName: String = "",
    val isArso: Boolean = false,
)

@Serializable
data class PressureDto(
    val value: String = "—",
    val detail: String = "",
    val trendSummary: String? = null,
    val trendDelta: Float? = null,
    val stationPressureHpa: Float? = null,
)

@Serializable
data class HumidityDto(
    val value: String = "—",
    val percent: Float? = null,
    val detail: String = "",
)

@Serializable
data class MetricDto(
    val title: String = "",
    val value: String = "—",
    val detail: String = "",
)

@Serializable
data class AirQualityDto(
    val label: String = "",
    val rgb: List<Int> = listOf(52, 211, 153),
    val fraction: Float = 0f,
    val shortDetail: String = "",
    val tooltip: String = "",
)

@Serializable
data class SurfaceTileDto(
    val value: String = "—",
    val detail: String = "",
    val rgb: List<Int> = listOf(77, 163, 255),
    val fraction: Float? = null,
)

@Serializable
data class WebcamDto(
    val direction: String = "",
    val url: String = "",
    val captured: String = "",
    val hint: String = "",
)

@Serializable
data class DailyRowDto(
    val label: String = "",
    val min: String = "—",
    val max: String = "—",
    val avg: String = "—",
)

@Serializable
data class RecordRowDto(
    val label: String = "",
    val minValue: String = "—",
    val minWhen: String = "",
    val maxValue: String = "—",
    val maxWhen: String = "",
)

@Serializable
data class DashboardSnapshot(
    val ok: Boolean = false,
    val error: String? = null,
    val mode: String = "offline",
    val statusLabel: String = "Offline",
    val subtitle: String = "",
    val banner: String? = null,
    val sky: SkyDto? = null,
    val now: NowDto? = null,
    val astronomy: AstronomyDto = AstronomyDto(),
    val wind: WindDto? = null,
    val pressure: PressureDto? = null,
    val humidity: HumidityDto? = null,
    val rain: MetricDto? = null,
    val snow: MetricDto? = null,
    val airQuality: AirQualityDto? = null,
    val visibility: SurfaceTileDto? = null,
    val ground: SurfaceTileDto? = null,
    val solar: SurfaceTileDto? = null,
    val webcams: List<WebcamDto> = emptyList(),
    val daily: List<DailyRowDto> = emptyList(),
    val recordsTitle: String = "All-time records",
    val records: List<RecordRowDto> = emptyList(),
    val firedAlerts: List<FiredAlertDto> = emptyList(),
    val updatedClock: String = "",
)

@Serializable
data class PointDto(
    val minutes: Double = 0.0,
    val value: Float = 0f,
)

@Serializable
data class HistoryResponse(
    val ok: Boolean = false,
    val error: String? = null,
    val source: String = "",
    val temperature: List<PointDto> = emptyList(),
    val windChill: List<PointDto> = emptyList(),
    val heatIndex: List<PointDto> = emptyList(),
    val pressure: List<PointDto> = emptyList(),
    val humidity: List<PointDto> = emptyList(),
)

@Serializable
data class RadarFrameDto(
    val index: Int = 0,
    val label: String = "",
    val radarTime: Long = 0L,
    val cloudsTime: Long = 0L,
    val hasRadar: Boolean = false,
    val hasClouds: Boolean = false,
)

@Serializable
data class RadarResponse(
    val ok: Boolean = false,
    val error: String? = null,
    val frames: List<RadarFrameDto> = emptyList(),
    val kosezeX: Float = 0.5f,
    val kosezeY: Float = 0.5f,
    val nearestSummary: String = "",
    val firedAlerts: List<FiredAlertDto> = emptyList(),
)

object MeteoBridge {
    private val json = Json {
        ignoreUnknownKeys = true
        isLenient = true
        coerceInputValues = true
    }

    init {
        System.loadLibrary("meteocraft_android")
    }

    private external fun nativeInit(cacheDir: String, alertSettings: String): String
    private external fun nativeFetchDashboard(): String
    private external fun nativeRenderSkyIconPng(sizePx: Int): ByteArray
    private external fun nativeFetchHistoryJson(useArso: Boolean): String
    private external fun nativeFetchRadarJson(): String
    private external fun nativeRenderRadarFramePng(
        frameIndex: Int,
        showClouds: Boolean,
        showRadar: Boolean,
    ): ByteArray

    private external fun nativeFetchKosezeMapPng(): ByteArray
    private external fun nativeFetchWebcamBytes(url: String): ByteArray
    private external fun nativeSetAlertEnabled(key: String, enabled: Boolean): String

    private val initLock = Any()
    @Volatile
    private var initialized = false

    fun ensureInitialized(context: Context) {
        if (initialized) return
        synchronized(initLock) {
            if (initialized) return
            val appCtx = context.applicationContext
            val prefs = appCtx.getSharedPreferences("meteocraft_prefs", Context.MODE_PRIVATE)
            val savedAlerts = prefs.getString("alert_settings", null)
            init(
                cacheDir = appCtx.cacheDir.absolutePath,
                savedAlertSettings = savedAlerts,
            )
        }
    }

    fun init(cacheDir: String, savedAlertSettings: String?): InitResponse {
        val arg = savedAlertSettings ?: "__default__"
        val raw = nativeInit(cacheDir, arg)
        initialized = true
        return runCatching { json.decodeFromString<InitResponse>(raw) }
            .getOrDefault(InitResponse())
    }

    fun fetchDashboard(): DashboardSnapshot {
        val raw = nativeFetchDashboard()
        return runCatching { json.decodeFromString<DashboardSnapshot>(raw) }
            .getOrElse {
                DashboardSnapshot(
                    ok = false,
                    error = "Failed to decode engine response: ${it.message}",
                )
            }
    }

    fun renderSkyIcon(sizePx: Int = 96): Bitmap? {
        val bytes = nativeRenderSkyIconPng(sizePx)
        if (bytes.isEmpty()) return null
        return BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
    }

    fun fetchHistory(useArso: Boolean): HistoryResponse {
        val raw = nativeFetchHistoryJson(useArso)
        return runCatching { json.decodeFromString<HistoryResponse>(raw) }
            .getOrElse { HistoryResponse(ok = false, error = it.message) }
    }

    fun fetchRadar(): RadarResponse {
        val raw = nativeFetchRadarJson()
        return runCatching { json.decodeFromString<RadarResponse>(raw) }
            .getOrElse { RadarResponse(ok = false, error = it.message) }
    }

    fun renderRadarFrame(
        frameIndex: Int,
        showClouds: Boolean,
        showRadar: Boolean,
    ): Bitmap? {
        val bytes = nativeRenderRadarFramePng(frameIndex, showClouds, showRadar)
        if (bytes.isEmpty()) return null
        return BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
    }

    fun fetchKosezeMap(): Bitmap? {
        val bytes = nativeFetchKosezeMapPng()
        if (bytes.isEmpty()) return null
        return BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
    }

    fun fetchWebcam(url: String): Bitmap? {
        val bytes = nativeFetchWebcamBytes(url)
        if (bytes.isEmpty()) return null
        return BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
    }

    fun setAlertEnabled(key: String, enabled: Boolean): String {
        return nativeSetAlertEnabled(key, enabled)
    }
}
