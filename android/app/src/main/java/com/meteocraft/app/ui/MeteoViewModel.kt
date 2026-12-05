package com.meteocraft.app.ui

import android.app.Application
import android.content.Context
import android.graphics.Bitmap
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.meteocraft.app.bridge.AlertRuleDto
import com.meteocraft.app.bridge.DashboardSnapshot
import com.meteocraft.app.bridge.FiredAlertDto
import com.meteocraft.app.bridge.HistoryResponse
import com.meteocraft.app.bridge.MeteoBridge
import com.meteocraft.app.bridge.RadarResponse
import com.meteocraft.app.widget.MeteoWidgetRenderer
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

data class MeteoUiState(
    val snapshot: DashboardSnapshot? = null,
    val skyIcon: Bitmap? = null,
    val isInitialLoading: Boolean = true,
    val isRefreshing: Boolean = false,
    val alertRules: List<AlertRuleDto> = emptyList(),
    // 24-hour charts
    val history: HistoryResponse? = null,
    val historyLoading: Boolean = false,
    val historyForceArso: Boolean = false,
    // Clouds & Radar
    val radar: RadarResponse? = null,
    val radarLoading: Boolean = false,
    val radarFrameIndex: Int = 0,
    val radarShowClouds: Boolean = true,
    val radarShowRain: Boolean = true,
    val radarPlaying: Boolean = false,
    val radarCurrentBitmap: Bitmap? = null,
    // Koseze map
    val kosezeMap: Bitmap? = null,
    val mapLoading: Boolean = false,
    // Live 360° sky cam (-1 selects W toward Koseze & Rožnik on first load)
    val webcamIndex: Int = -1,
    val webcamAutoPan: Boolean = false,
    val webcamBitmap: Bitmap? = null,
    val webcamLoading: Boolean = false,
)

class MeteoViewModel(application: Application) : AndroidViewModel(application) {
    private val prefs = application.getSharedPreferences("meteocraft_prefs", Context.MODE_PRIVATE)

    private val _state = MutableStateFlow(MeteoUiState())
    val state: StateFlow<MeteoUiState> = _state.asStateFlow()

    private val _alerts = MutableSharedFlow<FiredAlertDto>(extraBufferCapacity = 16)
    val alerts: SharedFlow<FiredAlertDto> = _alerts.asSharedFlow()

    private val radarFrameCache = LinkedHashMap<String, Bitmap>()
    private val webcamCache = LinkedHashMap<String, Bitmap>()

    private var radarPlayJob: Job? = null
    private var webcamPanJob: Job? = null
    private var lastRadarFetchMs: Long = 0L

    init {
        viewModelScope.launch(Dispatchers.IO) {
            val savedAlerts = prefs.getString(KEY_ALERTS, null)
            val initResp = MeteoBridge.init(
                cacheDir = getApplication<Application>().cacheDir.absolutePath,
                savedAlertSettings = savedAlerts,
            )
            _state.update { it.copy(alertRules = initResp.rules) }
            refreshDashboardInternal(initial = true)
            // Kick off background loads for preview cards (Koseze map, radar, active webcam)
            launch { loadKosezeMapInternal() }
            launch { refreshRadarInternal(force = true) }
        }

        // Auto-refresh every 5 minutes (same cadence as desktop)
        viewModelScope.launch(Dispatchers.IO) {
            while (isActive) {
                delay(5 * 60 * 1000L)
                refreshDashboardInternal(initial = false)
                if (System.currentTimeMillis() - lastRadarFetchMs >= 10 * 60 * 1000L) {
                    refreshRadarInternal(force = false)
                }
            }
        }
    }

    fun refreshAll() {
        viewModelScope.launch(Dispatchers.IO) {
            refreshDashboardInternal(initial = false)
            refreshRadarInternal(force = false)
            if (_state.value.history != null) {
                loadHistoryInternal(_state.value.historyForceArso)
            }
            refreshActiveWebcamInternal(force = true)
        }
    }

    private suspend fun refreshDashboardInternal(initial: Boolean) {
        _state.update {
            if (initial) it.copy(isInitialLoading = true) else it.copy(isRefreshing = true)
        }
        val snap = MeteoBridge.fetchDashboard()
        val icon = MeteoBridge.renderSkyIcon(128)
        val useArsoDefault = snap.mode == "arso_fallback"

        val webcams = snap.webcams
        val currentIdx = _state.value.webcamIndex
        val safeIdx = when {
            webcams.isEmpty() -> 0
            currentIdx in webcams.indices -> currentIdx
            else -> webcams.indexOfFirst { it.direction == "W" }.takeIf { it >= 0 } ?: 0
        }

        _state.update {
            it.copy(
                snapshot = snap,
                skyIcon = icon ?: it.skyIcon,
                isInitialLoading = false,
                isRefreshing = false,
                historyForceArso = useArsoDefault,
                webcamIndex = safeIdx,
            )
        }

        MeteoWidgetRenderer.updateFromApp(
            context = getApplication(),
            snapshot = snap,
            skyIcon = icon ?: _state.value.skyIcon,
        )

        for (alert in snap.firedAlerts) {
            _alerts.tryEmit(alert)
        }

        if (webcams.isNotEmpty()) {
            loadWebcamByIndex(safeIdx, force = false)
        }
    }

    private fun loadKosezeMapInternal() {
        if (_state.value.kosezeMap != null || _state.value.mapLoading) return
        _state.update { it.copy(mapLoading = true) }
        val bmp = MeteoBridge.fetchKosezeMap()
        _state.update { it.copy(kosezeMap = bmp, mapLoading = false) }
    }

    fun ensureHistoryLoaded() {
        if (_state.value.history != null || _state.value.historyLoading) return
        viewModelScope.launch(Dispatchers.IO) {
            loadHistoryInternal(_state.value.historyForceArso)
        }
    }

    fun switchHistorySource(useArso: Boolean) {
        _state.update { it.copy(historyForceArso = useArso) }
        viewModelScope.launch(Dispatchers.IO) {
            loadHistoryInternal(useArso)
        }
    }

    fun reloadHistory() {
        viewModelScope.launch(Dispatchers.IO) {
            loadHistoryInternal(_state.value.historyForceArso)
        }
    }

    private fun loadHistoryInternal(useArso: Boolean) {
        _state.update { it.copy(historyLoading = true) }
        val resp = MeteoBridge.fetchHistory(useArso)
        _state.update { it.copy(history = resp, historyLoading = false) }
    }

    fun ensureRadarLoaded() {
        if (_state.value.radar != null || _state.value.radarLoading) return
        viewModelScope.launch(Dispatchers.IO) {
            refreshRadarInternal(force = true)
        }
    }

    fun refreshRadar() {
        viewModelScope.launch(Dispatchers.IO) {
            refreshRadarInternal(force = true)
        }
    }

    private fun refreshRadarInternal(force: Boolean) {
        if (!force && System.currentTimeMillis() - lastRadarFetchMs < 10 * 60 * 1000L && _state.value.radar != null) {
            return
        }
        _state.update { it.copy(radarLoading = true) }
        val resp = MeteoBridge.fetchRadar()
        lastRadarFetchMs = System.currentTimeMillis()
        synchronized(radarFrameCache) { radarFrameCache.clear() }

        val latestIdx = (resp.frames.size - 1).coerceAtLeast(0)
        val showClouds = _state.value.radarShowClouds
        val showRain = _state.value.radarShowRain
        val frameBmp = if (resp.ok && resp.frames.isNotEmpty()) {
            renderAndCacheRadarFrame(latestIdx, showClouds, showRain)
        } else {
            null
        }

        _state.update {
            it.copy(
                radar = resp,
                radarLoading = false,
                radarFrameIndex = latestIdx,
                radarCurrentBitmap = frameBmp ?: it.radarCurrentBitmap,
            )
        }

        for (alert in resp.firedAlerts) {
            _alerts.tryEmit(alert)
        }
    }

    private fun renderAndCacheRadarFrame(
        index: Int,
        showClouds: Boolean,
        showRadar: Boolean,
    ): Bitmap? {
        val key = "$index:$showClouds:$showRadar"
        synchronized(radarFrameCache) {
            radarFrameCache[key]?.let { return it }
        }
        val bmp = MeteoBridge.renderRadarFrame(index, showClouds, showRadar) ?: return null
        synchronized(radarFrameCache) {
            if (radarFrameCache.size > 24) {
                val firstKey = radarFrameCache.keys.firstOrNull()
                if (firstKey != null) radarFrameCache.remove(firstKey)
            }
            radarFrameCache[key] = bmp
        }
        return bmp
    }

    fun selectRadarFrame(index: Int) {
        val frames = _state.value.radar?.frames ?: return
        if (index !in frames.indices) return
        _state.update { it.copy(radarFrameIndex = index) }
        viewModelScope.launch(Dispatchers.IO) {
            val s = _state.value
            val bmp = renderAndCacheRadarFrame(index, s.radarShowClouds, s.radarShowRain)
            if (bmp != null && _state.value.radarFrameIndex == index) {
                _state.update { it.copy(radarCurrentBitmap = bmp) }
            }
        }
    }

    fun toggleRadarClouds(enabled: Boolean) {
        _state.update { it.copy(radarShowClouds = enabled) }
        selectRadarFrame(_state.value.radarFrameIndex)
    }

    fun toggleRadarRain(enabled: Boolean) {
        _state.update { it.copy(radarShowRain = enabled) }
        selectRadarFrame(_state.value.radarFrameIndex)
    }

    fun toggleRadarPlayback() {
        val nowPlaying = !_state.value.radarPlaying
        _state.update { it.copy(radarPlaying = nowPlaying) }
        radarPlayJob?.cancel()
        if (!nowPlaying) return

        radarPlayJob = viewModelScope.launch(Dispatchers.IO) {
            while (isActive && _state.value.radarPlaying) {
                val frames = _state.value.radar?.frames.orEmpty()
                if (frames.size <= 1) {
                    _state.update { it.copy(radarPlaying = false) }
                    break
                }
                val current = _state.value.radarFrameIndex
                val holdMs = if (current == frames.lastIndex) 1600L else 750L
                delay(holdMs)
                if (!_state.value.radarPlaying) break
                val next = (current + 1) % frames.size
                val s = _state.value
                val bmp = renderAndCacheRadarFrame(next, s.radarShowClouds, s.radarShowRain)
                _state.update {
                    it.copy(
                        radarFrameIndex = next,
                        radarCurrentBitmap = bmp ?: it.radarCurrentBitmap,
                    )
                }
            }
        }
    }

    fun stopRadarPlayback() {
        radarPlayJob?.cancel()
        _state.update { it.copy(radarPlaying = false) }
    }

    fun selectWebcam(index: Int) {
        val webcams = _state.value.snapshot?.webcams.orEmpty()
        if (index !in webcams.indices) return
        _state.update { it.copy(webcamIndex = index) }
        viewModelScope.launch(Dispatchers.IO) {
            loadWebcamByIndex(index, force = false)
        }
    }

    fun toggleWebcamAutoPan() {
        val enabled = !_state.value.webcamAutoPan
        _state.update { it.copy(webcamAutoPan = enabled) }
        webcamPanJob?.cancel()
        if (!enabled) return
        webcamPanJob = viewModelScope.launch(Dispatchers.IO) {
            while (isActive && _state.value.webcamAutoPan) {
                delay(3000L)
                val webcams = _state.value.snapshot?.webcams.orEmpty()
                if (webcams.size <= 1) break
                val next = (_state.value.webcamIndex + 1) % webcams.size
                _state.update { it.copy(webcamIndex = next) }
                loadWebcamByIndex(next, force = false)
            }
        }
    }

    private fun refreshActiveWebcamInternal(force: Boolean) {
        val idx = _state.value.webcamIndex
        loadWebcamByIndex(idx, force = force)
    }

    private fun loadWebcamByIndex(index: Int, force: Boolean) {
        val webcams = _state.value.snapshot?.webcams.orEmpty()
        val cam = webcams.getOrNull(index) ?: return
        if (!force) {
            synchronized(webcamCache) {
                webcamCache[cam.url]?.let { cached ->
                    _state.update { it.copy(webcamBitmap = cached, webcamLoading = false) }
                    return
                }
            }
        }
        _state.update { it.copy(webcamLoading = true) }
        val bmp = MeteoBridge.fetchWebcam(cam.url)
        if (bmp != null) {
            synchronized(webcamCache) {
                webcamCache[cam.url] = bmp
            }
        }
        if (_state.value.webcamIndex == index) {
            _state.update { it.copy(webcamBitmap = bmp ?: it.webcamBitmap, webcamLoading = false) }
        }
    }

    fun toggleAlertRule(key: String, enabled: Boolean) {
        viewModelScope.launch(Dispatchers.IO) {
            val serialized = MeteoBridge.setAlertEnabled(key, enabled)
            prefs.edit().putString(KEY_ALERTS, serialized).apply()
            _state.update { current ->
                current.copy(
                    alertRules = current.alertRules.map { rule ->
                        if (rule.key == key) rule.copy(enabled = enabled) else rule
                    },
                )
            }
        }
    }

    companion object {
        private const val KEY_ALERTS = "alert_settings"
    }
}
