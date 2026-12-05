package com.meteocraft.app.ui

import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.OpenInNew
import androidx.compose.material.icons.automirrored.rounded.ShowChart
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Notifications
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import com.meteocraft.app.bridge.AlertRuleDto
import com.meteocraft.app.bridge.AstronomyDto
import com.meteocraft.app.bridge.DashboardSnapshot
import com.meteocraft.app.bridge.NowDto
import com.meteocraft.app.bridge.WindDto
import kotlin.math.roundToInt

private const val GOOGLE_MAPS_KOSEZE = "https://www.google.com/maps/search/?api=1&query=46.0686,14.4773"
private const val ARSO_FORECAST_URL = "https://vreme.arso.gov.si/napoved/Ljubljana/graf"
private const val KOSEZE_STATION_URL = "https://vreme.zajcek.org/koseze/"

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DashboardScreen(viewModel: MeteoViewModel) {
    val state by viewModel.state.collectAsState()
    val context = LocalContext.current

    var showAlertsDialog by remember { mutableStateOf(false) }
    var showChartsSheet by remember { mutableStateOf(false) }
    var showRadarSheet by remember { mutableStateOf(false) }
    var showWebcamFullscreen by remember { mutableStateOf(false) }
    var showDailyExpanded by remember { mutableStateOf(false) }
    var showRecordsExpanded by remember { mutableStateOf(false) }

    fun openUrl(url: String) {
        runCatching {
            context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
        }
    }

    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(MeteoColors.Bg)
            .statusBarsPadding()
            .navigationBarsPadding(),
    ) {
        PullToRefreshBox(
            isRefreshing = state.isRefreshing,
            onRefresh = { viewModel.refreshAll() },
            modifier = Modifier.fillMaxSize(),
        ) {
            if (state.isInitialLoading && state.snapshot == null) {
                Box(modifier = Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    Column(
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        CircularProgressIndicator(color = MeteoColors.Accent)
                        Text(
                            text = "Loading Ljubljana · Koseze…",
                            color = MeteoColors.Muted,
                            fontSize = 13.sp,
                            fontWeight = FontWeight.SemiBold,
                        )
                    }
                }
            } else {
                val snap = state.snapshot ?: DashboardSnapshot()
                Column(
                    modifier = Modifier
                        .fillMaxSize()
                        .verticalScroll(rememberScrollState())
                        .padding(horizontal = 12.dp, vertical = 10.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    TopHeader(
                        snap = snap,
                        skyIcon = state.skyIcon,
                        activeAlertsCount = state.alertRules.count { it.enabled },
                        isRefreshing = state.isRefreshing,
                        onOpenAlerts = { showAlertsDialog = true },
                        onRefresh = { viewModel.refreshAll() },
                    )

                    if (!snap.banner.isNullOrBlank()) {
                        BannerCard(
                            text = snap.banner,
                            isError = snap.mode == "offline",
                        )
                    }

                    // 1. Hero NOW card
                    snap.now?.let { now ->
                        NowCard(now = now, skyDescription = snap.sky?.description)
                    }

                    // 2. Primary 2x2 tiles: Pressure, Humidity, Rain, Snow
                    PrimaryMetricsGrid(snap = snap)

                    // 3. Wind card with compass
                    snap.wind?.let { wind ->
                        WindCard(wind = wind)
                    }

                    // 4. Sun & Moon card (daylight bar, moon phase, zodiac, sky events)
                    AstronomyCard(astronomy = snap.astronomy)

                    // 5. ARSO Surface & Air Quality 2x2 grid
                    if (snap.airQuality != null || snap.visibility != null || snap.ground != null || snap.solar != null) {
                        SurfaceAndAirQualityGrid(snap = snap)
                    }

                    // 6. 24-Hour Charts launcher card
                    ChartsPreviewCard(
                        onOpen = {
                            viewModel.ensureHistoryLoaded()
                            showChartsSheet = true
                        },
                    )

                    // 7. Clouds & Radar preview card
                    RadarPreviewCard(
                        state = state,
                        onOpen = {
                            viewModel.ensureRadarLoaded()
                            showRadarSheet = true
                        },
                    )

                    // 8. Live 360° Sky Cam card
                    if (snap.webcams.isNotEmpty()) {
                        WebcamCard(
                            state = state,
                            onSelectDirection = { viewModel.selectWebcam(it) },
                            onToggleAutoPan = { viewModel.toggleWebcamAutoPan() },
                            onOpenFullscreen = { showWebcamFullscreen = true },
                        )
                    }

                    // 9. Koseze Map card
                    KosezeMapCard(
                        state = state,
                        onOpenMaps = { openUrl(GOOGLE_MAPS_KOSEZE) },
                    )

                    // 10. Today's Stats (expandable)
                    if (snap.daily.isNotEmpty()) {
                        DailyStatsCard(
                            snap = snap,
                            expanded = showDailyExpanded,
                            onToggle = { showDailyExpanded = !showDailyExpanded },
                        )
                    }

                    // 11. All-Time Records (expandable)
                    if (snap.records.isNotEmpty()) {
                        RecordsCard(
                            snap = snap,
                            expanded = showRecordsExpanded,
                            onToggle = { showRecordsExpanded = !showRecordsExpanded },
                        )
                    }

                    // 12. External quick links (ARSO Forecast & Station page)
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        ExternalLinkPill(
                            label = "ARSO Forecast Chart",
                            modifier = Modifier.weight(1f),
                            onClick = { openUrl(ARSO_FORECAST_URL) },
                        )
                        ExternalLinkPill(
                            label = "Koseze Station",
                            modifier = Modifier.weight(1f),
                            onClick = { openUrl(KOSEZE_STATION_URL) },
                        )
                    }

                    Text(
                        text = "Powered by shared Rust MeteoCraft engine · Updated ${snap.updatedClock}",
                        color = MeteoColors.Dim,
                        fontSize = 10.sp,
                        fontWeight = FontWeight.Medium,
                        modifier = Modifier
                            .align(Alignment.CenterHorizontally)
                            .padding(top = 2.dp, bottom = 10.dp),
                    )
                }
            }
        }
    }

    // Alerts Settings Dialog
    if (showAlertsDialog) {
        AlertsDialog(
            rules = state.alertRules,
            onToggle = { key, enabled -> viewModel.toggleAlertRule(key, enabled) },
            onDismiss = { showAlertsDialog = false },
        )
    }

    // 24-Hour Charts Modal Sheet
    if (showChartsSheet) {
        ModalBottomSheet(
            onDismissRequest = { showChartsSheet = false },
            sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
            containerColor = MeteoColors.Bg,
            contentColor = MeteoColors.Text,
        ) {
            ChartsSheetContent(
                state = state,
                onSwitchSource = { viewModel.switchHistorySource(it) },
                onReload = { viewModel.reloadHistory() },
                onClose = { showChartsSheet = false },
            )
        }
    }

    // Clouds & Radar Interactive Modal Sheet
    if (showRadarSheet) {
        ModalBottomSheet(
            onDismissRequest = {
                viewModel.stopRadarPlayback()
                showRadarSheet = false
            },
            sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
            containerColor = MeteoColors.Bg,
            contentColor = MeteoColors.Text,
        ) {
            RadarSheetContent(
                state = state,
                onSelectFrame = { viewModel.selectRadarFrame(it) },
                onToggleClouds = { viewModel.toggleRadarClouds(it) },
                onToggleRain = { viewModel.toggleRadarRain(it) },
                onTogglePlay = { viewModel.toggleRadarPlayback() },
                onRefresh = { viewModel.refreshRadar() },
                onClose = {
                    viewModel.stopRadarPlayback()
                    showRadarSheet = false
                },
            )
        }
    }

    // Full-screen Webcam Viewer
    if (showWebcamFullscreen) {
        WebcamFullscreenDialog(
            state = state,
            onSelectDirection = { viewModel.selectWebcam(it) },
            onToggleAutoPan = { viewModel.toggleWebcamAutoPan() },
            onDismiss = { showWebcamFullscreen = false },
        )
    }
}

@Composable
private fun TopHeader(
    snap: DashboardSnapshot,
    skyIcon: android.graphics.Bitmap?,
    activeAlertsCount: Int,
    isRefreshing: Boolean,
    onOpenAlerts: () -> Unit,
    onRefresh: () -> Unit,
) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            modifier = Modifier.weight(1f),
        ) {
            if (skyIcon != null) {
                Image(
                    bitmap = skyIcon.asImageBitmap(),
                    contentDescription = snap.sky?.description ?: "Sky",
                    modifier = Modifier.size(40.dp),
                )
            }
            Column {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(7.dp),
                ) {
                    Text(
                        text = "MeteoCraft",
                        color = MeteoColors.Text,
                        fontSize = 18.sp,
                        fontWeight = FontWeight.Bold,
                    )
                    StatusBadge(mode = snap.mode, label = snap.statusLabel)
                }
                Text(
                    text = snap.subtitle.ifBlank { "Ljubljana · Koseze" },
                    color = MeteoColors.Muted,
                    fontSize = 11.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box {
                IconButton(onClick = onOpenAlerts, modifier = Modifier.size(36.dp)) {
                    Icon(
                        imageVector = Icons.Rounded.Notifications,
                        contentDescription = "Alerts",
                        tint = if (activeAlertsCount > 0) MeteoColors.Accent else MeteoColors.Muted,
                        modifier = Modifier.size(20.dp),
                    )
                }
                if (activeAlertsCount > 0) {
                    Box(
                        modifier = Modifier
                            .align(Alignment.TopEnd)
                            .padding(top = 6.dp, end = 6.dp)
                            .size(7.dp)
                            .clip(CircleShape)
                            .background(MeteoColors.Good),
                    )
                }
            }
            IconButton(onClick = onRefresh, modifier = Modifier.size(36.dp)) {
                if (isRefreshing) {
                    CircularProgressIndicator(
                        color = MeteoColors.Accent,
                        strokeWidth = 2.dp,
                        modifier = Modifier.size(16.dp),
                    )
                } else {
                    Icon(
                        imageVector = Icons.Rounded.Refresh,
                        contentDescription = "Refresh",
                        tint = MeteoColors.Muted,
                        modifier = Modifier.size(20.dp),
                    )
                }
            }
        }
    }
}

@Composable
private fun BannerCard(text: String, isError: Boolean) {
    val accent = if (isError) MeteoColors.Bad else MeteoColors.Warm
    MeteoCard(
        modifier = Modifier.fillMaxWidth(),
        padding = 10.dp,
        borderColor = accent.copy(alpha = 0.55f),
        containerColor = accent.copy(alpha = 0.12f),
    ) {
        Text(
            text = text,
            color = accent,
            fontSize = 12.sp,
            fontWeight = FontWeight.SemiBold,
        )
    }
}

@Composable
private fun NowCard(now: NowDto, skyDescription: String?) {
    val tempColor = MeteoColors.fromRgb(now.tempRgb, MeteoColors.Accent)
    MeteoCard(modifier = Modifier.fillMaxWidth(), padding = 14.dp) {
        SectionHeader(
            title = if (now.isArso) "Now · ARSO Ljubljana Bežigrad" else "Now · Ljubljana Koseze",
            trailing = {
                if (!skyDescription.isNullOrBlank()) {
                    Text(
                        text = skyDescription,
                        color = MeteoColors.Accent,
                        fontSize = 11.5.sp,
                        fontWeight = FontWeight.Bold,
                    )
                }
            },
        )
        Spacer(modifier = Modifier.height(6.dp))
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.Bottom,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = now.tempText,
                    color = tempColor,
                    fontSize = 44.sp,
                    fontWeight = FontWeight.Bold,
                    letterSpacing = (-1).sp,
                )
                if (now.conditions.isNotBlank()) {
                    Text(
                        text = now.conditions,
                        color = MeteoColors.Text,
                        fontSize = 13.sp,
                        fontWeight = FontWeight.SemiBold,
                    )
                }
            }
            Column(
                horizontalAlignment = Alignment.End,
                verticalArrangement = Arrangement.spacedBy(3.dp),
            ) {
                Text(
                    text = "Feels like  ${now.feelsLike}",
                    color = MeteoColors.Muted,
                    fontSize = 11.5.sp,
                    fontWeight = FontWeight.SemiBold,
                )
                Text(
                    text = "Dew point  ${now.dewPoint}",
                    color = MeteoColors.Muted,
                    fontSize = 11.5.sp,
                    fontWeight = FontWeight.SemiBold,
                )
            }
        }
        if (now.tempC != null && now.todayMin != null && now.todayMax != null) {
            Spacer(modifier = Modifier.height(10.dp))
            TemperatureRangeBar(
                current = now.tempC,
                min = now.todayMin,
                avg = now.todayAvg,
                max = now.todayMax,
                accent = tempColor,
            )
        }
    }
}

@Composable
private fun PrimaryMetricsGrid(snap: DashboardSnapshot) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(IntrinsicSize.Min),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            // Air Pressure tile with 3-hour trend
            val p = snap.pressure
            MeteoCard(modifier = Modifier.weight(1f).fillMaxHeight()) {
                SectionHeader(title = "Air pressure")
                Spacer(modifier = Modifier.height(6.dp))
                Text(
                    text = p?.value ?: "—",
                    color = MeteoColors.Text,
                    fontSize = 19.sp,
                    fontWeight = FontWeight.Bold,
                )
                val pTrend = p?.trendSummary
                if (!pTrend.isNullOrBlank()) {
                    val delta = p.trendDelta ?: 0f
                    val trendColor = when {
                        delta <= -1.5f -> MeteoColors.Bad
                        delta >= 1.5f -> MeteoColors.Good
                        else -> MeteoColors.Accent
                    }
                    Spacer(modifier = Modifier.height(3.dp))
                    Text(
                        text = pTrend,
                        color = trendColor,
                        fontSize = 11.sp,
                        fontWeight = FontWeight.Bold,
                    )
                }
                val pDetail = p?.detail
                if (!pDetail.isNullOrBlank()) {
                    Spacer(modifier = Modifier.height(2.dp))
                    Text(
                        text = pDetail,
                        color = MeteoColors.Muted,
                        fontSize = 10.5.sp,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }

            // Humidity tile
            val h = snap.humidity
            MeteoCard(modifier = Modifier.weight(1f).fillMaxHeight()) {
                SectionHeader(title = "Humidity")
                Spacer(modifier = Modifier.height(6.dp))
                Text(
                    text = h?.value ?: "—",
                    color = MeteoColors.Humid,
                    fontSize = 19.sp,
                    fontWeight = FontWeight.Bold,
                )
                h?.percent?.let { pct ->
                    Spacer(modifier = Modifier.height(6.dp))
                    MeteoProgressBar(fraction = pct / 100f, color = MeteoColors.Humid)
                }
                val hDetail = h?.detail
                if (!hDetail.isNullOrBlank()) {
                    Spacer(modifier = Modifier.height(4.dp))
                    Text(
                        text = hDetail,
                        color = MeteoColors.Muted,
                        fontSize = 10.5.sp,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }

        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(IntrinsicSize.Min),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            val rain = snap.rain
            MeteoCard(modifier = Modifier.weight(1f).fillMaxHeight()) {
                SectionHeader(title = rain?.title?.ifBlank { "Rain today" } ?: "Rain today")
                Spacer(modifier = Modifier.height(6.dp))
                Text(
                    text = rain?.value ?: "—",
                    color = MeteoColors.Rain,
                    fontSize = 19.sp,
                    fontWeight = FontWeight.Bold,
                )
                val rainDetail = rain?.detail
                if (!rainDetail.isNullOrBlank()) {
                    Spacer(modifier = Modifier.height(3.dp))
                    Text(
                        text = rainDetail,
                        color = MeteoColors.Muted,
                        fontSize = 10.5.sp,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }

            val snow = snap.snow
            MeteoCard(modifier = Modifier.weight(1f).fillMaxHeight()) {
                SectionHeader(title = snow?.title?.ifBlank { "Snow" } ?: "Snow")
                Spacer(modifier = Modifier.height(6.dp))
                Text(
                    text = snow?.value ?: "—",
                    color = MeteoColors.Text,
                    fontSize = 19.sp,
                    fontWeight = FontWeight.Bold,
                )
                val snowDetail = snow?.detail
                if (!snowDetail.isNullOrBlank()) {
                    Spacer(modifier = Modifier.height(3.dp))
                    Text(
                        text = snowDetail,
                        color = MeteoColors.Muted,
                        fontSize = 10.5.sp,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
    }
}

@Composable
private fun WindCard(wind: WindDto) {
    MeteoCard(modifier = Modifier.fillMaxWidth()) {
        SectionHeader(
            title = if (wind.isArso) "Wind · ARSO" else "Wind",
            trailing = {
                if (wind.beaufort.isNotBlank()) {
                    Text(
                        text = wind.beaufort,
                        color = MeteoColors.Accent,
                        fontSize = 11.sp,
                        fontWeight = FontWeight.Bold,
                    )
                }
            },
        )
        Spacer(modifier = Modifier.height(8.dp))
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            WindCompass(
                directionDeg = wind.directionDeg,
                compassPoint = wind.compassPoint,
                speedKmh = wind.speedKmh,
            )
            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Text(
                    text = wind.speedText,
                    color = MeteoColors.Text,
                    fontSize = 22.sp,
                    fontWeight = FontWeight.Bold,
                )
                if (wind.gustKmh != null && wind.gustKmh > 0f) {
                    Text(
                        text = "Gusts up to %.1f km/h".format(wind.gustKmh),
                        color = MeteoColors.Warm,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.SemiBold,
                    )
                }
                if (wind.directionName.isNotBlank()) {
                    val degSuffix = wind.directionDeg?.let { " (${it.roundToInt()}°)" } ?: ""
                    Text(
                        text = "From ${wind.directionName}$degSuffix",
                        color = MeteoColors.Muted,
                        fontSize = 11.5.sp,
                    )
                }
            }
        }
    }
}

@Composable
private fun AstronomyCard(astronomy: AstronomyDto) {
    val d = astronomy.daylight
    val m = astronomy.moon
    MeteoCard(modifier = Modifier.fillMaxWidth()) {
        SectionHeader(
            title = "Sun & Moon",
            trailing = {
                if (astronomy.zodiacName.isNotBlank()) {
                    Box(
                        modifier = Modifier
                            .clip(RoundedCornerShape(999.dp))
                            .background(MeteoColors.Purple.copy(alpha = 0.14f))
                            .border(1.dp, MeteoColors.Purple.copy(alpha = 0.4f), RoundedCornerShape(999.dp))
                            .padding(horizontal = 8.dp, vertical = 2.dp),
                    ) {
                        Text(
                            text = "${astronomy.zodiacSymbol} ${astronomy.zodiacName}",
                            color = MeteoColors.Purple,
                            fontSize = 10.5.sp,
                            fontWeight = FontWeight.Bold,
                        )
                    }
                }
            },
        )

        Spacer(modifier = Modifier.height(8.dp))

        // Sunrise / Daylight / Sunset summary row
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column {
                Text("Sunrise", color = MeteoColors.Dim, fontSize = 10.sp)
                Text(d.sunrise, color = MeteoColors.Solar, fontSize = 14.sp, fontWeight = FontWeight.Bold)
            }
            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                Text("Daylight", color = MeteoColors.Dim, fontSize = 10.sp)
                Text(d.daylightDuration, color = MeteoColors.Text, fontSize = 13.sp, fontWeight = FontWeight.Bold)
            }
            Column(horizontalAlignment = Alignment.End) {
                Text("Sunset", color = MeteoColors.Dim, fontSize = 10.sp)
                Text(d.sunset, color = MeteoColors.Warm, fontSize = 14.sp, fontWeight = FontWeight.Bold)
            }
        }

        Spacer(modifier = Modifier.height(8.dp))
        DaylightTimelineBar(daylight = d)

        if (d.statusText.isNotBlank()) {
            Spacer(modifier = Modifier.height(4.dp))
            Text(
                text = d.statusText,
                color = if (d.isDaylight) MeteoColors.Solar else MeteoColors.Accent,
                fontSize = 11.5.sp,
                fontWeight = FontWeight.Bold,
            )
        }
        if (d.twilightSummary.isNotBlank()) {
            Text(
                text = d.twilightSummary,
                color = MeteoColors.Muted,
                fontSize = 10.5.sp,
            )
        }

        HorizontalDivider(
            modifier = Modifier.padding(vertical = 10.dp),
            color = MeteoColors.CardStroke,
        )

        // Moon phase row
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            MoonPhaseDisc(angleDeg = m.angleDeg)
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = m.name,
                    color = MeteoColors.Text,
                    fontSize = 13.5.sp,
                    fontWeight = FontWeight.Bold,
                )
                Text(
                    text = "${m.percent}%% illuminated · Day %.1f of lunar cycle".format(m.ageDays),
                    color = MeteoColors.Muted,
                    fontSize = 11.sp,
                )
            }
        }

        // Upcoming sky events
        if (astronomy.events.isNotEmpty()) {
            HorizontalDivider(
                modifier = Modifier.padding(vertical = 10.dp),
                color = MeteoColors.CardStroke,
            )
            Text(
                text = "UPCOMING SKY EVENTS",
                color = MeteoColors.Dim,
                fontSize = 9.5.sp,
                fontWeight = FontWeight.Bold,
                letterSpacing = 0.7.sp,
            )
            Spacer(modifier = Modifier.height(6.dp))
            Column(verticalArrangement = Arrangement.spacedBy(5.dp)) {
                for (ev in astronomy.events.take(4)) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Row(
                            modifier = Modifier.weight(1f),
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text(text = ev.icon, fontSize = 12.sp)
                            Column {
                                Text(
                                    text = ev.title,
                                    color = MeteoColors.Text,
                                    fontSize = 11.5.sp,
                                    fontWeight = FontWeight.SemiBold,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                if (ev.detail.isNotBlank()) {
                                    Text(
                                        text = ev.detail,
                                        color = MeteoColors.Dim,
                                        fontSize = 10.sp,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                            }
                        }
                        Text(
                            text = ev.`when`,
                            color = MeteoColors.Accent,
                            fontSize = 11.sp,
                            fontWeight = FontWeight.Bold,
                            modifier = Modifier.padding(start = 8.dp),
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun SurfaceAndAirQualityGrid(snap: DashboardSnapshot) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(IntrinsicSize.Min),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            // Air Quality (EAQI)
            val aq = snap.airQuality
            MeteoCard(modifier = Modifier.weight(1f).fillMaxHeight()) {
                SectionHeader(title = "Air quality")
                Spacer(modifier = Modifier.height(6.dp))
                if (aq != null) {
                    val col = MeteoColors.fromRgb(aq.rgb, MeteoColors.Good)
                    Text(
                        text = aq.label,
                        color = col,
                        fontSize = 18.sp,
                        fontWeight = FontWeight.Bold,
                    )
                    Spacer(modifier = Modifier.height(5.dp))
                    MeteoProgressBar(fraction = aq.fraction, color = col)
                    Spacer(modifier = Modifier.height(4.dp))
                    Text(
                        text = aq.shortDetail,
                        color = MeteoColors.Muted,
                        fontSize = 10.5.sp,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                } else {
                    Text("—", color = MeteoColors.Muted, fontSize = 18.sp, fontWeight = FontWeight.Bold)
                }
            }

            // Visibility
            val vis = snap.visibility
            MeteoCard(modifier = Modifier.weight(1f).fillMaxHeight()) {
                SectionHeader(title = "Visibility")
                Spacer(modifier = Modifier.height(6.dp))
                if (vis != null) {
                    val col = MeteoColors.fromRgb(vis.rgb, MeteoColors.Accent)
                    Text(
                        text = vis.value,
                        color = col,
                        fontSize = 18.sp,
                        fontWeight = FontWeight.Bold,
                    )
                    vis.fraction?.let { frac ->
                        Spacer(modifier = Modifier.height(5.dp))
                        MeteoProgressBar(fraction = frac, color = col)
                    }
                    Spacer(modifier = Modifier.height(4.dp))
                    Text(
                        text = vis.detail,
                        color = MeteoColors.Muted,
                        fontSize = 10.5.sp,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                } else {
                    Text("—", color = MeteoColors.Muted, fontSize = 18.sp, fontWeight = FontWeight.Bold)
                }
            }
        }

        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(IntrinsicSize.Min),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            // Ground & Soil Temp
            val ground = snap.ground
            MeteoCard(modifier = Modifier.weight(1f).fillMaxHeight()) {
                SectionHeader(title = "Ground (5 cm)")
                Spacer(modifier = Modifier.height(6.dp))
                if (ground != null) {
                    val col = MeteoColors.fromRgb(ground.rgb, MeteoColors.Accent)
                    Text(
                        text = ground.value,
                        color = col,
                        fontSize = 18.sp,
                        fontWeight = FontWeight.Bold,
                    )
                    Spacer(modifier = Modifier.height(3.dp))
                    Text(
                        text = ground.detail,
                        color = MeteoColors.Muted,
                        fontSize = 10.5.sp,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                } else {
                    Text("—", color = MeteoColors.Muted, fontSize = 18.sp, fontWeight = FontWeight.Bold)
                }
            }

            // Solar Radiation
            val solar = snap.solar
            MeteoCard(modifier = Modifier.weight(1f).fillMaxHeight()) {
                SectionHeader(title = "Solar")
                Spacer(modifier = Modifier.height(6.dp))
                if (solar != null) {
                    val col = MeteoColors.fromRgb(solar.rgb, MeteoColors.Solar)
                    Text(
                        text = solar.value,
                        color = col,
                        fontSize = 18.sp,
                        fontWeight = FontWeight.Bold,
                    )
                    solar.fraction?.let { frac ->
                        Spacer(modifier = Modifier.height(5.dp))
                        MeteoProgressBar(fraction = frac, color = col)
                    }
                    Spacer(modifier = Modifier.height(4.dp))
                    Text(
                        text = solar.detail,
                        color = MeteoColors.Muted,
                        fontSize = 10.5.sp,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                } else {
                    Text("—", color = MeteoColors.Muted, fontSize = 18.sp, fontWeight = FontWeight.Bold)
                }
            }
        }
    }
}

@Composable
private fun ChartsPreviewCard(onOpen: () -> Unit) {
    MeteoCard(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = onOpen),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Box(
                    modifier = Modifier
                        .size(34.dp)
                        .clip(RoundedCornerShape(9.dp))
                        .background(MeteoColors.Accent.copy(alpha = 0.14f)),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(
                        imageVector = Icons.AutoMirrored.Rounded.ShowChart,
                        contentDescription = null,
                        tint = MeteoColors.Accent,
                        modifier = Modifier.size(20.dp),
                    )
                }
                Column {
                    Text(
                        text = "Last 24 hours charts",
                        color = MeteoColors.Text,
                        fontSize = 13.5.sp,
                        fontWeight = FontWeight.Bold,
                    )
                    Text(
                        text = "Temperature & feels-like · Air pressure · Humidity",
                        color = MeteoColors.Muted,
                        fontSize = 11.sp,
                    )
                }
            }
            Text(
                text = "Open ›",
                color = MeteoColors.Accent,
                fontSize = 12.sp,
                fontWeight = FontWeight.Bold,
            )
        }
    }
}

@Composable
private fun RadarPreviewCard(
    state: MeteoUiState,
    onOpen: () -> Unit,
) {
    MeteoCard(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = onOpen),
    ) {
        SectionHeader(
            title = "Clouds & Radar",
            trailing = {
                Text(
                    text = "1h loop ›",
                    color = MeteoColors.Accent,
                    fontSize = 11.5.sp,
                    fontWeight = FontWeight.Bold,
                )
            },
        )
        Spacer(modifier = Modifier.height(8.dp))
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .aspectRatio(16f / 10f)
                .clip(RoundedCornerShape(9.dp))
                .background(MeteoColors.Subtle),
            contentAlignment = Alignment.Center,
        ) {
            val bmp = state.radarCurrentBitmap
            if (bmp != null) {
                Image(
                    bitmap = bmp.asImageBitmap(),
                    contentDescription = "Clouds and radar map",
                    contentScale = ContentScale.Crop,
                    modifier = Modifier.fillMaxSize(),
                )
            } else if (state.radarLoading) {
                CircularProgressIndicator(
                    color = MeteoColors.Accent,
                    strokeWidth = 2.dp,
                    modifier = Modifier.size(22.dp),
                )
            } else {
                Text(
                    text = state.radar?.error ?: "Tap to load EUMETSAT clouds & RainViewer radar",
                    color = MeteoColors.Muted,
                    fontSize = 11.5.sp,
                )
            }
        }
        val nearest = state.radar?.nearestSummary
        if (!nearest.isNullOrBlank()) {
            Spacer(modifier = Modifier.height(6.dp))
            Text(
                text = nearest,
                color = MeteoColors.Muted,
                fontSize = 11.5.sp,
                fontWeight = FontWeight.SemiBold,
            )
        }
    }
}

@Composable
private fun WebcamCard(
    state: MeteoUiState,
    onSelectDirection: (Int) -> Unit,
    onToggleAutoPan: () -> Unit,
    onOpenFullscreen: () -> Unit,
) {
    val webcams = state.snapshot?.webcams.orEmpty()
    val active = webcams.getOrNull(state.webcamIndex) ?: return

    MeteoCard(modifier = Modifier.fillMaxWidth()) {
        SectionHeader(
            title = "Live 360° Sky Cam · Bežigrad",
            trailing = {
                Text(
                    text = if (state.webcamAutoPan) "Auto-pan ON" else "Auto-pan",
                    color = if (state.webcamAutoPan) MeteoColors.Good else MeteoColors.Muted,
                    fontSize = 11.sp,
                    fontWeight = FontWeight.Bold,
                    modifier = Modifier
                        .clip(RoundedCornerShape(6.dp))
                        .background(
                            if (state.webcamAutoPan) MeteoColors.Good.copy(alpha = 0.14f)
                            else MeteoColors.Subtle,
                        )
                        .clickable(onClick = onToggleAutoPan)
                        .padding(horizontal = 8.dp, vertical = 3.dp),
                )
            },
        )
        Spacer(modifier = Modifier.height(8.dp))

        // Direction selector pills
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(5.dp),
        ) {
            webcams.forEachIndexed { idx, cam ->
                val selected = idx == state.webcamIndex
                Box(
                    modifier = Modifier
                        .clip(RoundedCornerShape(7.dp))
                        .background(if (selected) MeteoColors.Accent else MeteoColors.Subtle)
                        .border(
                            1.dp,
                            if (selected) MeteoColors.Accent else MeteoColors.CardStroke,
                            RoundedCornerShape(7.dp),
                        )
                        .clickable { onSelectDirection(idx) }
                        .padding(horizontal = 10.dp, vertical = 4.dp),
                ) {
                    Text(
                        text = cam.direction,
                        color = if (selected) MeteoColors.Bg else MeteoColors.Text,
                        fontSize = 11.sp,
                        fontWeight = FontWeight.Bold,
                    )
                }
            }
        }

        Spacer(modifier = Modifier.height(8.dp))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .aspectRatio(16f / 9f)
                .clip(RoundedCornerShape(9.dp))
                .background(MeteoColors.Subtle)
                .clickable(onClick = onOpenFullscreen),
            contentAlignment = Alignment.Center,
        ) {
            val bmp = state.webcamBitmap
            if (bmp != null) {
                Image(
                    bitmap = bmp.asImageBitmap(),
                    contentDescription = "ARSO webcam ${active.direction}",
                    contentScale = ContentScale.Crop,
                    modifier = Modifier.fillMaxSize(),
                )
            }
            if (state.webcamLoading) {
                CircularProgressIndicator(
                    color = MeteoColors.Accent,
                    strokeWidth = 2.dp,
                    modifier = Modifier.size(22.dp),
                )
            }
        }

        Spacer(modifier = Modifier.height(5.dp))
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text(
                text = "${active.direction} · ${active.hint}",
                color = MeteoColors.Muted,
                fontSize = 11.sp,
                fontWeight = FontWeight.SemiBold,
            )
            if (active.captured.isNotBlank()) {
                Text(
                    text = active.captured,
                    color = MeteoColors.Dim,
                    fontSize = 10.5.sp,
                )
            }
        }
    }
}

@Composable
private fun KosezeMapCard(
    state: MeteoUiState,
    onOpenMaps: () -> Unit,
) {
    MeteoCard(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = onOpenMaps),
    ) {
        SectionHeader(
            title = "Koseze Station Map",
            trailing = {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(3.dp),
                ) {
                    Text(
                        text = "Google Maps",
                        color = MeteoColors.Accent,
                        fontSize = 11.sp,
                        fontWeight = FontWeight.Bold,
                    )
                    Icon(
                        imageVector = Icons.AutoMirrored.Rounded.OpenInNew,
                        contentDescription = null,
                        tint = MeteoColors.Accent,
                        modifier = Modifier.size(13.dp),
                    )
                }
            },
        )
        Spacer(modifier = Modifier.height(8.dp))
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(140.dp)
                .clip(RoundedCornerShape(9.dp))
                .background(MeteoColors.Subtle),
            contentAlignment = Alignment.Center,
        ) {
            val bmp = state.kosezeMap
            if (bmp != null) {
                Image(
                    bitmap = bmp.asImageBitmap(),
                    contentDescription = "Koseze station map",
                    contentScale = ContentScale.Crop,
                    modifier = Modifier.fillMaxSize(),
                )
            } else if (state.mapLoading) {
                CircularProgressIndicator(
                    color = MeteoColors.Accent,
                    strokeWidth = 2.dp,
                    modifier = Modifier.size(20.dp),
                )
            } else {
                Text(
                    text = "46.0686° N, 14.4773° E · Tap to open in Google Maps",
                    color = MeteoColors.Muted,
                    fontSize = 11.5.sp,
                )
            }
        }
    }
}

@Composable
private fun DailyStatsCard(
    snap: DashboardSnapshot,
    expanded: Boolean,
    onToggle: () -> Unit,
) {
    MeteoCard(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = onToggle),
    ) {
        SectionHeader(
            title = "Today's stats",
            trailing = {
                Text(
                    text = if (expanded) "Hide" else "Show (${snap.daily.size})",
                    color = MeteoColors.Accent,
                    fontSize = 11.sp,
                    fontWeight = FontWeight.Bold,
                )
            },
        )
        if (expanded) {
            Spacer(modifier = Modifier.height(8.dp))
            Row(modifier = Modifier.fillMaxWidth()) {
                Text("Metric", color = MeteoColors.Dim, fontSize = 10.sp, modifier = Modifier.weight(1.4f))
                Text("Min", color = MeteoColors.Dim, fontSize = 10.sp, modifier = Modifier.weight(1f))
                Text("Max", color = MeteoColors.Dim, fontSize = 10.sp, modifier = Modifier.weight(1f))
                Text("Avg", color = MeteoColors.Dim, fontSize = 10.sp, modifier = Modifier.weight(1f))
            }
            HorizontalDivider(modifier = Modifier.padding(vertical = 5.dp), color = MeteoColors.CardStroke)
            Column(verticalArrangement = Arrangement.spacedBy(5.dp)) {
                for (row in snap.daily) {
                    Row(modifier = Modifier.fillMaxWidth()) {
                        Text(
                            text = row.label,
                            color = MeteoColors.Text,
                            fontSize = 11.sp,
                            fontWeight = FontWeight.SemiBold,
                            modifier = Modifier.weight(1.4f),
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Text(row.min, color = MeteoColors.Accent, fontSize = 11.sp, modifier = Modifier.weight(1f))
                        Text(row.max, color = MeteoColors.Warm, fontSize = 11.sp, modifier = Modifier.weight(1f))
                        Text(row.avg, color = MeteoColors.Muted, fontSize = 11.sp, modifier = Modifier.weight(1f))
                    }
                }
            }
        }
    }
}

@Composable
private fun RecordsCard(
    snap: DashboardSnapshot,
    expanded: Boolean,
    onToggle: () -> Unit,
) {
    MeteoCard(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = onToggle),
    ) {
        SectionHeader(
            title = snap.recordsTitle.ifBlank { "All-time records" },
            trailing = {
                Text(
                    text = if (expanded) "Hide" else "Show (${snap.records.size})",
                    color = MeteoColors.Accent,
                    fontSize = 11.sp,
                    fontWeight = FontWeight.Bold,
                )
            },
        )
        if (expanded) {
            Spacer(modifier = Modifier.height(8.dp))
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                for (row in snap.records) {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(8.dp))
                            .background(MeteoColors.Subtle)
                            .padding(8.dp),
                    ) {
                        Text(
                            text = row.label,
                            color = MeteoColors.Text,
                            fontSize = 11.5.sp,
                            fontWeight = FontWeight.Bold,
                        )
                        Spacer(modifier = Modifier.height(3.dp))
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            Column(modifier = Modifier.weight(1f)) {
                                Text("Low: ${row.minValue}", color = MeteoColors.Accent, fontSize = 11.sp, fontWeight = FontWeight.SemiBold)
                                if (row.minWhen.isNotBlank()) {
                                    Text(row.minWhen, color = MeteoColors.Dim, fontSize = 9.5.sp)
                                }
                            }
                            Column(modifier = Modifier.weight(1f)) {
                                Text("High: ${row.maxValue}", color = MeteoColors.Warm, fontSize = 11.sp, fontWeight = FontWeight.SemiBold)
                                if (row.maxWhen.isNotBlank()) {
                                    Text(row.maxWhen, color = MeteoColors.Dim, fontSize = 9.5.sp)
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun ExternalLinkPill(
    label: String,
    modifier: Modifier = Modifier,
    onClick: () -> Unit,
) {
    Row(
        modifier = modifier
            .clip(RoundedCornerShape(10.dp))
            .background(MeteoColors.Card)
            .border(1.dp, MeteoColors.CardStroke, RoundedCornerShape(10.dp))
            .clickable(onClick = onClick)
            .padding(horizontal = 12.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.Center,
    ) {
        Text(
            text = label,
            color = MeteoColors.Accent,
            fontSize = 11.5.sp,
            fontWeight = FontWeight.Bold,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        Spacer(modifier = Modifier.width(5.dp))
        Icon(
            imageVector = Icons.AutoMirrored.Rounded.OpenInNew,
            contentDescription = null,
            tint = MeteoColors.Accent,
            modifier = Modifier.size(13.dp),
        )
    }
}

@Composable
private fun AlertsDialog(
    rules: List<AlertRuleDto>,
    onToggle: (String, Boolean) -> Unit,
    onDismiss: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = MeteoColors.Card,
        titleContentColor = MeteoColors.Text,
        textContentColor = MeteoColors.Text,
        title = {
            Text(
                text = "Weather Alerts",
                fontWeight = FontWeight.Bold,
                fontSize = 17.sp,
            )
        },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text(
                    text = "Evaluated by the shared Rust alert engine on each refresh.",
                    color = MeteoColors.Muted,
                    fontSize = 11.5.sp,
                )
                for (rule in rules) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Column(modifier = Modifier.weight(1f).padding(end = 8.dp)) {
                            Text(
                                text = rule.name,
                                color = MeteoColors.Text,
                                fontSize = 13.sp,
                                fontWeight = FontWeight.Bold,
                            )
                            Text(
                                text = rule.rule,
                                color = MeteoColors.Muted,
                                fontSize = 11.sp,
                            )
                        }
                        Switch(
                            checked = rule.enabled,
                            onCheckedChange = { onToggle(rule.key, it) },
                            colors = SwitchDefaults.colors(
                                checkedThumbColor = MeteoColors.Bg,
                                checkedTrackColor = MeteoColors.Accent,
                                uncheckedThumbColor = MeteoColors.Muted,
                                uncheckedTrackColor = MeteoColors.Subtle,
                            ),
                        )
                    }
                }
            }
        },
        confirmButton = {
            TextButton(onClick = onDismiss) {
                Text("Done", color = MeteoColors.Accent, fontWeight = FontWeight.Bold)
            }
        },
    )
}

@Composable
private fun ChartsSheetContent(
    state: MeteoUiState,
    onSwitchSource: (Boolean) -> Unit,
    onReload: () -> Unit,
    onClose: () -> Unit,
) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 14.dp, vertical = 6.dp)
            .navigationBarsPadding(),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Column {
                Text(
                    text = "Last 24 Hours",
                    color = MeteoColors.Text,
                    fontSize = 18.sp,
                    fontWeight = FontWeight.Bold,
                )
                Text(
                    text = state.history?.source?.ifBlank { "Touch & drag any chart to inspect values" }
                        ?: "Touch & drag any chart to inspect values",
                    color = MeteoColors.Muted,
                    fontSize = 11.5.sp,
                )
            }
            Row {
                IconButton(onClick = onReload) {
                    Icon(Icons.Rounded.Refresh, contentDescription = "Reload", tint = MeteoColors.Muted)
                }
                IconButton(onClick = onClose) {
                    Icon(Icons.Rounded.Close, contentDescription = "Close", tint = MeteoColors.Muted)
                }
            }
        }

        // Source toggle chips: Koseze (RRDtool digitized) vs ARSO Bežigrad
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            FilterChip(
                selected = !state.historyForceArso,
                onClick = { onSwitchSource(false) },
                label = { Text("Koseze (RRDtool)", fontSize = 11.5.sp, fontWeight = FontWeight.Bold) },
                colors = FilterChipDefaults.filterChipColors(
                    selectedContainerColor = MeteoColors.Accent.copy(alpha = 0.2f),
                    selectedLabelColor = MeteoColors.Accent,
                    labelColor = MeteoColors.Muted,
                ),
            )
            FilterChip(
                selected = state.historyForceArso,
                onClick = { onSwitchSource(true) },
                label = { Text("ARSO Bežigrad", fontSize = 11.5.sp, fontWeight = FontWeight.Bold) },
                colors = FilterChipDefaults.filterChipColors(
                    selectedContainerColor = MeteoColors.Warm.copy(alpha = 0.2f),
                    selectedLabelColor = MeteoColors.Warm,
                    labelColor = MeteoColors.Muted,
                ),
            )
        }

        if (state.historyLoading && state.history == null) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(220.dp),
                contentAlignment = Alignment.Center,
            ) {
                CircularProgressIndicator(color = MeteoColors.Accent)
            }
        } else {
            val h = state.history
            if (h == null || !h.ok) {
                BannerCard(text = h?.error ?: "Could not load 24-hour history", isError = true)
            } else {
                // Omitting dew point per user preference: keep Temperature (+ Wind Chill / Heat Index), Pressure, Humidity
                WeatherChartCard(
                    title = "Temperature",
                    unit = "°C",
                    seriesList = listOfNotNull(
                        ChartSeries("Temp", h.temperature, MeteoColors.Warm, fillArea = true),
                        h.windChill.takeIf { it.isNotEmpty() }?.let {
                            ChartSeries("Wind chill", it, MeteoColors.Accent)
                        },
                        h.heatIndex.takeIf { it.isNotEmpty() }?.let {
                            ChartSeries("Heat index", it, MeteoColors.Bad)
                        },
                    ),
                    minSpan = 3f,
                )
                WeatherChartCard(
                    title = "Air pressure",
                    unit = "hPa",
                    seriesList = listOf(
                        ChartSeries("Pressure", h.pressure, MeteoColors.Purple, fillArea = true),
                    ),
                    minSpan = 4f,
                )
                WeatherChartCard(
                    title = "Humidity",
                    unit = "%",
                    seriesList = listOf(
                        ChartSeries("Humidity", h.humidity, MeteoColors.Humid, fillArea = true),
                    ),
                    minSpan = 10f,
                )
            }
        }
        Spacer(modifier = Modifier.height(12.dp))
    }
}

@Composable
private fun RadarSheetContent(
    state: MeteoUiState,
    onSelectFrame: (Int) -> Unit,
    onToggleClouds: (Boolean) -> Unit,
    onToggleRain: (Boolean) -> Unit,
    onTogglePlay: () -> Unit,
    onRefresh: () -> Unit,
    onClose: () -> Unit,
) {
    val radar = state.radar
    val frames = radar?.frames.orEmpty()
    val currentFrame = frames.getOrNull(state.radarFrameIndex)

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 14.dp, vertical = 6.dp)
            .navigationBarsPadding(),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Column {
                Text(
                    text = "Clouds & Radar",
                    color = MeteoColors.Text,
                    fontSize = 18.sp,
                    fontWeight = FontWeight.Bold,
                )
                Text(
                    text = "EUMETSAT Meteosat · RainViewer · Slovenia",
                    color = MeteoColors.Muted,
                    fontSize = 11.5.sp,
                )
            }
            Row {
                IconButton(onClick = onRefresh) {
                    Icon(Icons.Rounded.Refresh, contentDescription = "Refresh radar", tint = MeteoColors.Muted)
                }
                IconButton(onClick = onClose) {
                    Icon(Icons.Rounded.Close, contentDescription = "Close", tint = MeteoColors.Muted)
                }
            }
        }

        // Layer toggles
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            FilterChip(
                selected = state.radarShowClouds,
                onClick = { onToggleClouds(!state.radarShowClouds) },
                label = { Text("Clouds", fontSize = 11.5.sp, fontWeight = FontWeight.Bold) },
                colors = FilterChipDefaults.filterChipColors(
                    selectedContainerColor = MeteoColors.Accent.copy(alpha = 0.2f),
                    selectedLabelColor = MeteoColors.Accent,
                    labelColor = MeteoColors.Muted,
                ),
            )
            FilterChip(
                selected = state.radarShowRain,
                onClick = { onToggleRain(!state.radarShowRain) },
                label = { Text("Rain radar", fontSize = 11.5.sp, fontWeight = FontWeight.Bold) },
                colors = FilterChipDefaults.filterChipColors(
                    selectedContainerColor = MeteoColors.Good.copy(alpha = 0.2f),
                    selectedLabelColor = MeteoColors.Good,
                    labelColor = MeteoColors.Muted,
                ),
            )
        }

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .aspectRatio(4f / 3f)
                .clip(RoundedCornerShape(12.dp))
                .background(MeteoColors.Subtle)
                .border(1.dp, MeteoColors.CardStroke, RoundedCornerShape(12.dp)),
            contentAlignment = Alignment.Center,
        ) {
            val bmp = state.radarCurrentBitmap
            if (bmp != null) {
                Image(
                    bitmap = bmp.asImageBitmap(),
                    contentDescription = "Radar frame",
                    contentScale = ContentScale.Crop,
                    modifier = Modifier.fillMaxSize(),
                )
            }
            if (state.radarLoading) {
                CircularProgressIndicator(color = MeteoColors.Accent)
            }
            if (currentFrame != null) {
                Box(
                    modifier = Modifier
                        .align(Alignment.TopStart)
                        .padding(10.dp)
                        .clip(RoundedCornerShape(8.dp))
                        .background(MeteoColors.Bg.copy(alpha = 0.78f))
                        .padding(horizontal = 8.dp, vertical = 4.dp),
                ) {
                    Text(
                        text = currentFrame.label,
                        color = MeteoColors.Text,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.Bold,
                    )
                }
            }
        }

        if (frames.size > 1) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                IconButton(
                    onClick = onTogglePlay,
                    modifier = Modifier
                        .size(38.dp)
                        .clip(CircleShape)
                        .background(MeteoColors.Accent.copy(alpha = 0.16f)),
                ) {
                    Icon(
                        imageVector = if (state.radarPlaying) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                        contentDescription = if (state.radarPlaying) "Pause" else "Play",
                        tint = MeteoColors.Accent,
                    )
                }
                Slider(
                    value = state.radarFrameIndex.toFloat(),
                    onValueChange = { onSelectFrame(it.roundToInt()) },
                    valueRange = 0f..(frames.lastIndex.toFloat()),
                    steps = (frames.size - 2).coerceAtLeast(0),
                    modifier = Modifier.weight(1f),
                    colors = SliderDefaults.colors(
                        thumbColor = MeteoColors.Accent,
                        activeTrackColor = MeteoColors.Accent,
                        inactiveTrackColor = MeteoColors.CardStroke,
                    ),
                )
            }
        }

        val radarSummary = radar?.nearestSummary
        if (!radarSummary.isNullOrBlank()) {
            MeteoCard(modifier = Modifier.fillMaxWidth(), padding = 10.dp) {
                Text(
                    text = radarSummary,
                    color = MeteoColors.Text,
                    fontSize = 12.sp,
                    fontWeight = FontWeight.SemiBold,
                )
            }
        }

        val radarError = radar?.error
        if (!radarError.isNullOrBlank()) {
            BannerCard(text = radarError, isError = true)
        }
        Spacer(modifier = Modifier.height(12.dp))
    }
}

@Composable
private fun WebcamFullscreenDialog(
    state: MeteoUiState,
    onSelectDirection: (Int) -> Unit,
    onToggleAutoPan: () -> Unit,
    onDismiss: () -> Unit,
) {
    val webcams = state.snapshot?.webcams.orEmpty()
    val active = webcams.getOrNull(state.webcamIndex) ?: return

    Dialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(usePlatformDefaultWidth = false),
    ) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .background(MeteoColors.Bg)
                .statusBarsPadding()
                .navigationBarsPadding()
                .padding(14.dp),
            verticalArrangement = Arrangement.SpaceBetween,
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Column {
                    Text(
                        text = "ARSO 360° Sky Cam · ${active.direction}",
                        color = MeteoColors.Text,
                        fontSize = 16.sp,
                        fontWeight = FontWeight.Bold,
                    )
                    Text(
                        text = "${active.hint}  ${active.captured}",
                        color = MeteoColors.Muted,
                        fontSize = 11.5.sp,
                    )
                }
                IconButton(onClick = onDismiss) {
                    Icon(Icons.Rounded.Close, contentDescription = "Close", tint = MeteoColors.Text)
                }
            }

            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .weight(1f)
                    .padding(vertical = 10.dp)
                    .clip(RoundedCornerShape(12.dp))
                    .background(MeteoColors.Subtle),
                contentAlignment = Alignment.Center,
            ) {
                val bmp = state.webcamBitmap
                if (bmp != null) {
                    Image(
                        bitmap = bmp.asImageBitmap(),
                        contentDescription = "Full sky cam",
                        contentScale = ContentScale.Fit,
                        modifier = Modifier.fillMaxSize(),
                    )
                }
                if (state.webcamLoading) {
                    CircularProgressIndicator(color = MeteoColors.Accent)
                }
            }

            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                webcams.forEachIndexed { idx, cam ->
                    val selected = idx == state.webcamIndex
                    Box(
                        modifier = Modifier
                            .clip(RoundedCornerShape(8.dp))
                            .background(if (selected) MeteoColors.Accent else MeteoColors.Card)
                            .border(
                                1.dp,
                                if (selected) MeteoColors.Accent else MeteoColors.CardStroke,
                                RoundedCornerShape(8.dp),
                            )
                            .clickable { onSelectDirection(idx) }
                            .padding(horizontal = 12.dp, vertical = 7.dp),
                    ) {
                        Text(
                            text = cam.direction,
                            color = if (selected) MeteoColors.Bg else MeteoColors.Text,
                            fontSize = 12.sp,
                            fontWeight = FontWeight.Bold,
                        )
                    }
                }
                Spacer(modifier = Modifier.width(6.dp))
                Box(
                    modifier = Modifier
                        .clip(RoundedCornerShape(8.dp))
                        .background(
                            if (state.webcamAutoPan) MeteoColors.Good.copy(alpha = 0.2f) else MeteoColors.Card,
                        )
                        .clickable(onClick = onToggleAutoPan)
                        .padding(horizontal = 12.dp, vertical = 7.dp),
                ) {
                    Text(
                        text = if (state.webcamAutoPan) "Auto-pan ON" else "Auto-pan",
                        color = if (state.webcamAutoPan) MeteoColors.Good else MeteoColors.Muted,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.Bold,
                    )
                }
            }
        }
    }
}
