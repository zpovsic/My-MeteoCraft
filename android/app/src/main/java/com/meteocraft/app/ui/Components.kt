package com.meteocraft.app.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.meteocraft.app.bridge.DaylightDto
import com.meteocraft.app.bridge.PointDto
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.cos
import kotlin.math.floor
import kotlin.math.ln
import kotlin.math.pow
import kotlin.math.roundToInt
import kotlin.math.sin

@Composable
fun MeteoCard(
    modifier: Modifier = Modifier,
    padding: Dp = 12.dp,
    borderColor: Color = MeteoColors.CardStroke,
    containerColor: Color = MeteoColors.Card,
    content: @Composable ColumnScope.() -> Unit,
) {
    Surface(
        modifier = modifier,
        shape = RoundedCornerShape(12.dp),
        color = containerColor,
        border = BorderStroke(1.dp, borderColor),
    ) {
        Column(
            modifier = Modifier.padding(padding),
            content = content,
        )
    }
}

@Composable
fun SectionHeader(
    title: String,
    modifier: Modifier = Modifier,
    trailing: (@Composable () -> Unit)? = null,
) {
    Row(
        modifier = modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Text(
            text = title.uppercase(),
            color = MeteoColors.Muted,
            fontSize = 10.5.sp,
            fontWeight = FontWeight.Bold,
            letterSpacing = 0.8.sp,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        if (trailing != null) {
            trailing()
        }
    }
}

@Composable
fun StatusBadge(
    mode: String,
    label: String,
    modifier: Modifier = Modifier,
) {
    val color = when (mode) {
        "live" -> MeteoColors.Good
        "arso_fallback", "stale" -> MeteoColors.Warm
        else -> MeteoColors.Bad
    }
    Row(
        modifier = modifier
            .clip(RoundedCornerShape(999.dp))
            .background(color.copy(alpha = 0.14f))
            .border(1.dp, color.copy(alpha = 0.45f), RoundedCornerShape(999.dp))
            .padding(horizontal = 8.dp, vertical = 3.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(5.dp),
    ) {
        Box(
            modifier = Modifier
                .size(6.dp)
                .clip(CircleShape)
                .background(color),
        )
        Text(
            text = label,
            color = color,
            fontSize = 10.5.sp,
            fontWeight = FontWeight.Bold,
            maxLines = 1,
        )
    }
}

@Composable
fun MeteoProgressBar(
    fraction: Float,
    color: Color,
    modifier: Modifier = Modifier,
    height: Dp = 5.dp,
) {
    val clamped = fraction.coerceIn(0f, 1f)
    Box(
        modifier = modifier
            .fillMaxWidth()
            .height(height)
            .clip(RoundedCornerShape(999.dp))
            .background(MeteoColors.Subtle),
    ) {
        Box(
            modifier = Modifier
                .fillMaxWidth(clamped)
                .height(height)
                .clip(RoundedCornerShape(999.dp))
                .background(color),
        )
    }
}

@Composable
fun TemperatureRangeBar(
    current: Float,
    min: Float,
    avg: Float?,
    max: Float,
    accent: Color,
    modifier: Modifier = Modifier,
) {
    val span = (max - min).coerceAtLeast(0.1f)
    val currentFrac = ((current - min) / span).coerceIn(0f, 1f)
    val avgFrac = avg?.let { ((it - min) / span).coerceIn(0f, 1f) }

    Column(modifier = modifier.fillMaxWidth()) {
        Canvas(
            modifier = Modifier
                .fillMaxWidth()
                .height(14.dp),
        ) {
            val cy = size.height / 2f
            val barH = 5.dp.toPx()
            val radius = barH / 2f
            drawRoundRect(
                color = MeteoColors.Subtle,
                topLeft = Offset(0f, cy - barH / 2f),
                size = Size(size.width, barH),
                cornerRadius = CornerRadius(radius, radius),
            )
            drawRoundRect(
                brush = Brush.horizontalGradient(
                    colors = listOf(
                        MeteoColors.Accent.copy(alpha = 0.65f),
                        accent,
                    ),
                ),
                topLeft = Offset(0f, cy - barH / 2f),
                size = Size(size.width * currentFrac.coerceAtLeast(0.04f), barH),
                cornerRadius = CornerRadius(radius, radius),
            )
            if (avgFrac != null) {
                val ax = size.width * avgFrac
                drawLine(
                    color = MeteoColors.Muted.copy(alpha = 0.8f),
                    start = Offset(ax, cy - 5.dp.toPx()),
                    end = Offset(ax, cy + 5.dp.toPx()),
                    strokeWidth = 1.5.dp.toPx(),
                    cap = StrokeCap.Round,
                )
            }
            val cx = (size.width * currentFrac).coerceIn(5.dp.toPx(), size.width - 5.dp.toPx())
            drawCircle(
                color = accent.copy(alpha = 0.28f),
                radius = 6.dp.toPx(),
                center = Offset(cx, cy),
            )
            drawCircle(
                color = accent,
                radius = 3.8.dp.toPx(),
                center = Offset(cx, cy),
            )
            drawCircle(
                color = MeteoColors.Bg,
                radius = 1.5.dp.toPx(),
                center = Offset(cx, cy),
            )
        }
        Spacer(modifier = Modifier.height(2.dp))
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text(
                text = "Min %.1f °C".format(min),
                color = MeteoColors.Muted,
                fontSize = 10.5.sp,
                fontWeight = FontWeight.SemiBold,
            )
            if (avg != null) {
                Text(
                    text = "Avg %.1f °C".format(avg),
                    color = MeteoColors.Dim,
                    fontSize = 10.5.sp,
                    fontWeight = FontWeight.SemiBold,
                )
            }
            Text(
                text = "Max %.1f °C".format(max),
                color = MeteoColors.Muted,
                fontSize = 10.5.sp,
                fontWeight = FontWeight.SemiBold,
            )
        }
    }
}

@Composable
fun WindCompass(
    directionDeg: Float?,
    compassPoint: String,
    speedKmh: Float?,
    modifier: Modifier = Modifier,
) {
    Box(
        modifier = modifier.size(92.dp),
        contentAlignment = Alignment.Center,
    ) {
        Canvas(modifier = Modifier.size(92.dp)) {
            val center = Offset(size.width / 2f, size.height / 2f)
            val outerR = size.minDimension / 2f - 4.dp.toPx()

            drawCircle(
                color = MeteoColors.Subtle,
                radius = outerR,
                center = center,
            )
            drawCircle(
                color = MeteoColors.CardStroke,
                radius = outerR,
                center = center,
                style = Stroke(width = 1.5.dp.toPx()),
            )

            // 16 compass ticks
            for (i in 0 until 16) {
                val angle = (i * 22.5 - 90.0) * PI / 180.0
                val major = i % 4 == 0
                val tickLen = if (major) 7.dp.toPx() else 3.5.dp.toPx()
                val start = Offset(
                    center.x + (outerR - tickLen) * cos(angle).toFloat(),
                    center.y + (outerR - tickLen) * sin(angle).toFloat(),
                )
                val end = Offset(
                    center.x + outerR * cos(angle).toFloat(),
                    center.y + outerR * sin(angle).toFloat(),
                )
                drawLine(
                    color = if (major) MeteoColors.Muted else MeteoColors.CardStroke,
                    start = start,
                    end = end,
                    strokeWidth = if (major) 1.5.dp.toPx() else 1.dp.toPx(),
                )
            }

            // Wind arrow pointing from source direction into center
            if (directionDeg != null) {
                val rad = (directionDeg - 90f) * (PI.toFloat() / 180f)
                val tipR = outerR - 4.dp.toPx()
                val arrowBaseR = outerR - 16.dp.toPx()
                val tip = Offset(
                    center.x + tipR * cos(rad),
                    center.y + tipR * sin(rad),
                )
                val left = Offset(
                    center.x + arrowBaseR * cos(rad - 0.18f),
                    center.y + arrowBaseR * sin(rad - 0.18f),
                )
                val right = Offset(
                    center.x + arrowBaseR * cos(rad + 0.18f),
                    center.y + arrowBaseR * sin(rad + 0.18f),
                )
                val path = Path().apply {
                    moveTo(tip.x, tip.y)
                    lineTo(left.x, left.y)
                    lineTo(right.x, right.y)
                    close()
                }
                drawPath(path = path, color = MeteoColors.Accent)
            }
        }
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            Text(
                text = compassPoint,
                color = MeteoColors.Text,
                fontSize = 15.sp,
                fontWeight = FontWeight.Bold,
            )
            if (speedKmh != null) {
                Text(
                    text = "%.0f km/h".format(speedKmh),
                    color = MeteoColors.Accent,
                    fontSize = 10.sp,
                    fontWeight = FontWeight.Bold,
                )
            }
        }
    }
}

@Composable
fun MoonPhaseDisc(
    angleDeg: Float,
    modifier: Modifier = Modifier,
) {
    Canvas(modifier = modifier.size(44.dp)) {
        val center = Offset(size.width / 2f, size.height / 2f)
        val radius = size.minDimension / 2f - 2.dp.toPx()
        val phase = ((angleDeg % 360f) + 360f) % 360f

        // Dark lunar disc (earthshine)
        drawCircle(
            color = Color(0xFF1E293B),
            radius = radius,
            center = center,
        )

        // Illuminated slice by scanning horizontal rows
        val waxing = phase <= 180f
        val k = cos(phase * PI.toFloat() / 180f) // +1 at new, 0 at quarter, -1 at full
        val litColor = Color(0xFFFDE68A)
        val steps = 36
        for (i in 0 until steps) {
            val yNorm = -1f + 2f * (i + 0.5f) / steps
            val xEdge = kotlin.math.sqrt((1f - yNorm * yNorm).coerceAtLeast(0f))
            val term = xEdge * k
            val (x0, x1) = if (waxing) {
                term to xEdge
            } else {
                -xEdge to -term
            }
            if (x1 > x0) {
                val yPx = center.y + yNorm * radius
                drawLine(
                    color = litColor,
                    start = Offset(center.x + x0 * radius, yPx),
                    end = Offset(center.x + x1 * radius, yPx),
                    strokeWidth = (2f * radius / steps) + 1.2f,
                )
            }
        }

        drawCircle(
            color = Color(0x66FDE68A),
            radius = radius,
            center = center,
            style = Stroke(width = 1.2.dp.toPx()),
        )
    }
}

@Composable
fun DaylightTimelineBar(
    daylight: DaylightDto,
    modifier: Modifier = Modifier,
) {
    val totalMin = 1440f
    val dawnF = (daylight.civilDawnMin / totalMin).coerceIn(0f, 1f)
    val riseF = (daylight.sunriseMin / totalMin).coerceIn(0f, 1f)
    val noonF = (daylight.solarNoonMin / totalMin).coerceIn(0f, 1f)
    val setF = (daylight.sunsetMin / totalMin).coerceIn(0f, 1f)
    val duskF = (daylight.civilDuskMin / totalMin).coerceIn(0f, 1f)
    val nowF = (daylight.nowMin / totalMin).coerceIn(0f, 1f)

    Column(modifier = modifier.fillMaxWidth()) {
        Canvas(
            modifier = Modifier
                .fillMaxWidth()
                .height(18.dp),
        ) {
            val barTop = 4.dp.toPx()
            val barH = 10.dp.toPx()
            val r = barH / 2f
            val w = size.width

            // Full 24h night background
            drawRoundRect(
                color = Color(0xFF10182B),
                topLeft = Offset(0f, barTop),
                size = Size(w, barH),
                cornerRadius = CornerRadius(r, r),
            )

            // Civil dawn → civil dusk twilight envelope (indigo-purple)
            if (duskF > dawnF) {
                drawRoundRect(
                    color = Color(0xFF3F4886),
                    topLeft = Offset(w * dawnF, barTop),
                    size = Size(w * (duskF - dawnF), barH),
                    cornerRadius = CornerRadius(r, r),
                )
            }

            // Sunrise → sunset daylight ribbon (amber sunrise -> sky blue midday -> amber sunset)
            if (setF > riseF) {
                val left = w * riseF
                val spanW = w * (setF - riseF)
                drawRoundRect(
                    brush = Brush.horizontalGradient(
                        0.0f to Color(0xFFFB923C),
                        0.15f to Color(0xFFFBBF24),
                        0.50f to Color(0xFF60A5FA),
                        0.85f to Color(0xFFFBBF24),
                        1.0f to Color(0xFFFB923C),
                        startX = left,
                        endX = left + spanW,
                    ),
                    topLeft = Offset(left, barTop),
                    size = Size(spanW, barH),
                    cornerRadius = CornerRadius(r, r),
                )
            }

            // Solar noon marker tick
            val nx = w * noonF
            drawLine(
                color = Color(0xCCFFFFFF),
                start = Offset(nx, barTop + 1.5.dp.toPx()),
                end = Offset(nx, barTop + barH - 1.5.dp.toPx()),
                strokeWidth = 1.2.dp.toPx(),
                cap = StrokeCap.Round,
            )

            // Subtle outline
            drawRoundRect(
                color = MeteoColors.CardStroke,
                topLeft = Offset(0f, barTop),
                size = Size(w, barH),
                cornerRadius = CornerRadius(r, r),
                style = Stroke(width = 1.dp.toPx()),
            )

            // Live current-time sun/moon dot
            val dotX = (w * nowF).coerceIn(6.dp.toPx(), w - 6.dp.toPx())
            val dotY = barTop + barH / 2f
            val dotColor = when {
                daylight.isDaylight -> Color(0xFFFDE047)
                daylight.isTwilight -> Color(0xFFFB923C)
                else -> Color(0xFF93C5FD)
            }
            drawCircle(
                color = dotColor.copy(alpha = 0.35f),
                radius = 7.dp.toPx(),
                center = Offset(dotX, dotY),
            )
            drawCircle(
                color = dotColor,
                radius = 4.2.dp.toPx(),
                center = Offset(dotX, dotY),
            )
            drawCircle(
                color = MeteoColors.Bg,
                radius = 1.6.dp.toPx(),
                center = Offset(dotX, dotY),
            )
        }
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            listOf("00", "06", "12", "18", "24").forEach { tick ->
                Text(
                    text = tick,
                    color = MeteoColors.Dim,
                    fontSize = 9.5.sp,
                    fontWeight = FontWeight.SemiBold,
                )
            }
        }
    }
}

data class ChartSeries(
    val label: String,
    val points: List<PointDto>,
    val color: Color,
    val fillArea: Boolean = false,
)

@Composable
fun WeatherChartCard(
    title: String,
    unit: String,
    seriesList: List<ChartSeries>,
    modifier: Modifier = Modifier,
    minSpan: Float = 2f,
) {
    val allPoints = remember(seriesList) { seriesList.flatMap { it.points } }
    if (allPoints.isEmpty()) {
        MeteoCard(modifier = modifier.fillMaxWidth()) {
            SectionHeader(title = title)
            Spacer(modifier = Modifier.height(8.dp))
            Text("No readings available for the past 24 hours.", color = MeteoColors.Muted, fontSize = 12.sp)
        }
        return
    }

    val xMin = allPoints.minOf { it.minutes }
    val xMax = allPoints.maxOf { it.minutes }.coerceAtLeast(xMin + 60.0)
    val rawYMin = allPoints.minOf { it.value }
    val rawYMax = allPoints.maxOf { it.value }
    val (yMin, yMax, yStep) = remember(rawYMin, rawYMax, minSpan) {
        niceAxisBounds(rawYMin, rawYMax, minSpan)
    }

    var scrubbedMin by remember { mutableStateOf<Double?>(null) }

    val primary = seriesList.first()
    val latest = primary.points.lastOrNull()
    val activeMin = scrubbedMin ?: latest?.minutes

    MeteoCard(modifier = modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = title.uppercase(),
                color = MeteoColors.Muted,
                fontSize = 10.5.sp,
                fontWeight = FontWeight.Bold,
                letterSpacing = 0.8.sp,
            )
            if (activeMin != null) {
                val timeLabel = formatMinutesClock(activeMin)
                val primaryVal = nearestValue(primary.points, activeMin)
                Text(
                    text = if (primaryVal != null) {
                        "$timeLabel  ·  %.1f %s".format(primaryVal, unit)
                    } else {
                        timeLabel
                    },
                    color = primary.color,
                    fontSize = 11.5.sp,
                    fontWeight = FontWeight.Bold,
                )
            }
        }

        // Legend row for multi-series charts (e.g. Temperature + Wind chill + Heat index)
        if (seriesList.size > 1) {
            Spacer(modifier = Modifier.height(4.dp))
            Row(
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                for (s in seriesList) {
                    if (s.points.isEmpty()) continue
                    val valueStr = activeMin?.let { nearestValue(s.points, it) }
                        ?.let { " %.1f".format(it) } ?: ""
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        Box(
                            modifier = Modifier
                                .size(7.dp)
                                .clip(CircleShape)
                                .background(s.color),
                        )
                        Text(
                            text = "${s.label}$valueStr",
                            color = MeteoColors.Muted,
                            fontSize = 10.5.sp,
                            fontWeight = FontWeight.SemiBold,
                        )
                    }
                }
            }
        }

        Spacer(modifier = Modifier.height(8.dp))

        Box(modifier = Modifier.fillMaxWidth()) {
            // Y-axis numeric labels on the left + Canvas plot on the right
            Row(modifier = Modifier.fillMaxWidth()) {
                val yTicks = remember(yMin, yMax, yStep) {
                    buildList {
                        var v = yMax
                        while (v >= yMin - 0.001f) {
                            add(v)
                            v -= yStep
                        }
                    }
                }
                Column(
                    modifier = Modifier
                        .width(42.dp)
                        .height(148.dp),
                    verticalArrangement = Arrangement.SpaceBetween,
                    horizontalAlignment = Alignment.End,
                ) {
                    for (tick in yTicks) {
                        Text(
                            text = if (yStep >= 1f) "%.0f".format(tick) else "%.1f".format(tick),
                            color = MeteoColors.Dim,
                            fontSize = 9.5.sp,
                            fontWeight = FontWeight.SemiBold,
                            modifier = Modifier.padding(end = 6.dp),
                        )
                    }
                }

                Column(modifier = Modifier.weight(1f)) {
                    Canvas(
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(148.dp)
                            .pointerInput(xMin, xMax) {
                                detectTapGestures { offset ->
                                    val frac = (offset.x / size.width.coerceAtLeast(1)).coerceIn(0f, 1f)
                                    scrubbedMin = xMin + frac * (xMax - xMin)
                                }
                            }
                            .pointerInput(xMin, xMax) {
                                detectHorizontalDragGestures(
                                    onDragEnd = { scrubbedMin = null },
                                    onDragCancel = { scrubbedMin = null },
                                ) { change, _ ->
                                    val frac = (change.position.x / size.width.coerceAtLeast(1)).coerceIn(0f, 1f)
                                    scrubbedMin = xMin + frac * (xMax - xMin)
                                }
                            },
                    ) {
                        val w = size.width
                        val h = size.height
                        val padV = 6.dp.toPx()
                        val plotH = (h - padV * 2f).coerceAtLeast(1f)

                        fun toX(min: Double): Float = (((min - xMin) / (xMax - xMin)).toFloat() * w)
                        fun toY(v: Float): Float = padV + (1f - ((v - yMin) / (yMax - yMin))) * plotH

                        // Horizontal gridlines
                        var gv = yMin
                        while (gv <= yMax + 0.001f) {
                            val gy = toY(gv)
                            drawLine(
                                color = MeteoColors.CardStroke.copy(alpha = 0.65f),
                                start = Offset(0f, gy),
                                end = Offset(w, gy),
                                strokeWidth = 1.dp.toPx(),
                            )
                            gv += yStep
                        }

                        // Vertical 6-hour gridlines
                        val firstTick = ceil(xMin / 360.0) * 360.0
                        var t = firstTick
                        while (t <= xMax) {
                            val gx = toX(t)
                            drawLine(
                                color = MeteoColors.CardStroke.copy(alpha = 0.45f),
                                start = Offset(gx, padV),
                                end = Offset(gx, h - padV),
                                strokeWidth = 1.dp.toPx(),
                            )
                            t += 360.0
                        }

                        // Draw each series (gap-aware when consecutive points > 45 min apart)
                        for (s in seriesList) {
                            if (s.points.size < 2) continue
                            var segmentStart = 0
                            while (segmentStart < s.points.size) {
                                var segmentEnd = segmentStart + 1
                                while (segmentEnd < s.points.size &&
                                    s.points[segmentEnd].minutes - s.points[segmentEnd - 1].minutes <= 45.0
                                ) {
                                    segmentEnd++
                                }
                                if (segmentEnd - segmentStart >= 2) {
                                    val linePath = Path()
                                    val fillPath = Path()
                                    for (i in segmentStart until segmentEnd) {
                                        val px = toX(s.points[i].minutes)
                                        val py = toY(s.points[i].value)
                                        if (i == segmentStart) {
                                            linePath.moveTo(px, py)
                                            fillPath.moveTo(px, h - padV)
                                            fillPath.lineTo(px, py)
                                        } else {
                                            linePath.lineTo(px, py)
                                            fillPath.lineTo(px, py)
                                        }
                                    }
                                    if (s.fillArea) {
                                        val lastX = toX(s.points[segmentEnd - 1].minutes)
                                        fillPath.lineTo(lastX, h - padV)
                                        fillPath.close()
                                        drawPath(
                                            path = fillPath,
                                            brush = Brush.verticalGradient(
                                                colors = listOf(
                                                    s.color.copy(alpha = 0.24f),
                                                    s.color.copy(alpha = 0.02f),
                                                ),
                                                startY = padV,
                                                endY = h - padV,
                                            ),
                                        )
                                    }
                                    drawPath(
                                        path = linePath,
                                        color = s.color,
                                        style = Stroke(
                                            width = 2.dp.toPx(),
                                            cap = StrokeCap.Round,
                                            join = StrokeJoin.Round,
                                        ),
                                    )
                                }
                                segmentStart = segmentEnd
                            }
                        }

                        // Crosshair when scrubbing
                        val scrub = scrubbedMin
                        if (scrub != null) {
                            val cx = toX(scrub).coerceIn(0f, w)
                            drawLine(
                                color = MeteoColors.Text.copy(alpha = 0.55f),
                                start = Offset(cx, padV),
                                end = Offset(cx, h - padV),
                                strokeWidth = 1.dp.toPx(),
                            )
                            for (s in seriesList) {
                                val v = nearestValue(s.points, scrub) ?: continue
                                val cy = toY(v)
                                drawCircle(
                                    color = s.color,
                                    radius = 4.dp.toPx(),
                                    center = Offset(cx, cy),
                                )
                                drawCircle(
                                    color = MeteoColors.Bg,
                                    radius = 1.8.dp.toPx(),
                                    center = Offset(cx, cy),
                                )
                            }
                        }
                    }

                    // X-axis clock ticks
                    Spacer(modifier = Modifier.height(4.dp))
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        val labels = listOf(
                            xMin,
                            xMin + (xMax - xMin) * 0.25,
                            xMin + (xMax - xMin) * 0.50,
                            xMin + (xMax - xMin) * 0.75,
                            xMax,
                        )
                        labels.forEach { m ->
                            Text(
                                text = formatMinutesClock(m),
                                color = MeteoColors.Dim,
                                fontSize = 9.5.sp,
                                fontWeight = FontWeight.SemiBold,
                            )
                        }
                    }
                }
            }
        }
    }
}

private fun niceAxisBounds(rawMin: Float, rawMax: Float, minSpan: Float): Triple<Float, Float, Float> {
    val span = (rawMax - rawMin).coerceAtLeast(minSpan)
    val roughStep = span / 4f
    val mag = 10f.pow(floor(ln(roughStep.toDouble()) / ln(10.0)).toFloat())
    val norm = roughStep / mag
    val step = when {
        norm <= 1.2f -> 1f * mag
        norm <= 2.5f -> 2f * mag
        norm <= 6f -> 5f * mag
        else -> 10f * mag
    }.coerceAtLeast(0.5f)
    val lo = floor(rawMin / step) * step
    val hi = ceil(rawMax / step) * step
    val adjustedHi = if (hi - lo < step * 2f) lo + step * 2f else hi
    return Triple(lo, adjustedHi, step)
}

private fun nearestValue(points: List<PointDto>, targetMin: Double): Float? {
    var best: PointDto? = null
    var bestDist = Double.MAX_VALUE
    for (p in points) {
        val d = abs(p.minutes - targetMin)
        if (d < bestDist) {
            bestDist = d
            best = p
        }
    }
    return if (bestDist <= 45.0) best?.value else null
}

private fun formatMinutesClock(minutes: Double): String {
    val total = ((minutes.roundToInt() % 1440) + 1440) % 1440
    val h = total / 60
    val m = total % 60
    return "%02d:%02d".format(h, m)
}
