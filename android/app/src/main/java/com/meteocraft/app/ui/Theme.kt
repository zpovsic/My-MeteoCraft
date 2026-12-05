package com.meteocraft.app.ui

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp

/** Exact MeteoCraft desktop dark palette so Android & Windows look unmistakably unified. */
object MeteoColors {
    val Bg = Color(0xFF0D121D)
    val Card = Color(0xFF161D2C)
    val CardRaised = Color(0xFF1C2538)
    val CardStroke = Color(0xFF263044)
    val Subtle = Color(0xFF111724)

    val Text = Color(0xFFF3F6FC)
    val Muted = Color(0xFF9AA5BA)
    val Dim = Color(0xFF6B768C)

    val Accent = Color(0xFF4DA3FF)
    val Good = Color(0xFF34D399)
    val Warm = Color(0xFFFB923C)
    val Bad = Color(0xFFF87171)
    val Humid = Color(0xFF2DD4BF)
    val Purple = Color(0xFFA78BFA)
    val Solar = Color(0xFFFBBF24)
    val Rain = Color(0xFF38BDF8)

    fun fromRgb(rgb: List<Int>, fallback: Color = Accent): Color {
        if (rgb.size < 3) return fallback
        return Color(
            red = rgb[0].coerceIn(0, 255),
            green = rgb[1].coerceIn(0, 255),
            blue = rgb[2].coerceIn(0, 255),
        )
    }
}

private val MeteoDarkScheme = darkColorScheme(
    primary = MeteoColors.Accent,
    onPrimary = MeteoColors.Bg,
    secondary = MeteoColors.Humid,
    onSecondary = MeteoColors.Bg,
    tertiary = MeteoColors.Warm,
    background = MeteoColors.Bg,
    onBackground = MeteoColors.Text,
    surface = MeteoColors.Card,
    onSurface = MeteoColors.Text,
    surfaceVariant = MeteoColors.Subtle,
    onSurfaceVariant = MeteoColors.Muted,
    outline = MeteoColors.CardStroke,
    error = MeteoColors.Bad,
    onError = MeteoColors.Bg,
)

private val MeteoTypography = Typography(
    displayLarge = TextStyle(
        fontWeight = FontWeight.Bold,
        fontSize = 46.sp,
        lineHeight = 50.sp,
        letterSpacing = (-1.0).sp,
    ),
    headlineSmall = TextStyle(
        fontWeight = FontWeight.Bold,
        fontSize = 18.sp,
        lineHeight = 22.sp,
    ),
    titleMedium = TextStyle(
        fontWeight = FontWeight.Bold,
        fontSize = 14.sp,
        lineHeight = 18.sp,
    ),
    titleSmall = TextStyle(
        fontWeight = FontWeight.Bold,
        fontSize = 12.sp,
        lineHeight = 16.sp,
        letterSpacing = 0.6.sp,
    ),
    bodyMedium = TextStyle(
        fontWeight = FontWeight.SemiBold,
        fontSize = 13.sp,
        lineHeight = 18.sp,
    ),
    bodySmall = TextStyle(
        fontWeight = FontWeight.Medium,
        fontSize = 11.5.sp,
        lineHeight = 15.sp,
    ),
    labelMedium = TextStyle(
        fontWeight = FontWeight.Bold,
        fontSize = 11.sp,
        lineHeight = 14.sp,
    ),
    labelSmall = TextStyle(
        fontWeight = FontWeight.SemiBold,
        fontSize = 10.sp,
        lineHeight = 13.sp,
    ),
)

@Composable
fun MeteoCraftTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = MeteoDarkScheme,
        typography = MeteoTypography,
        content = content,
    )
}
