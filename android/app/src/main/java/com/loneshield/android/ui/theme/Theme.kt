package com.loneshield.android.ui.theme

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.sp
import com.loneshield.android.R

@Immutable
data class LoneShieldPalette(
    val isDark: Boolean,
    val bg: Color,
    val surface: Color,
    val surfaceElevated: Color,
    val border: Color,
    val borderStrong: Color,
    val text: Color,
    val textMuted: Color,
    val primary: Color,
    val primaryBright: Color,
    val primarySubtle: Color,
    val success: Color,
    val warning: Color,
    val danger: Color,
    val info: Color,
)

val DarkPalette = LoneShieldPalette(
    isDark = true,
    bg = Color(0xFF05050A),
    surface = Color(0xFF13131C),
    surfaceElevated = Color(0xFF1C1C29),
    border = Color(0xFF28263A),
    borderStrong = Color(0xFF3E3A5C),
    text = Color(0xFFF4F3FA),
    textMuted = Color(0xFF9895B0),
    primary = Color(0xFF8B5CF6),
    primaryBright = Color(0xFF7DD3FC),
    primarySubtle = Color(0x2B38BDF8),
    success = Color(0xFF10B981),
    warning = Color(0xFFF59E0B),
    danger = Color(0xFFEF4444),
    info = Color(0xFF38BDF8),
)

val LightPalette = LoneShieldPalette(
    isDark = false,
    bg = Color(0xFFF4F4F9),
    surface = Color(0xFFFFFFFF),
    surfaceElevated = Color(0xFFECEBF5),
    border = Color(0xFFDFDDF0),
    borderStrong = Color(0xFFC5C0E2),
    text = Color(0xFF141224),
    textMuted = Color(0xFF64607E),
    primary = Color(0xFF7C3AED),
    primaryBright = Color(0xFF0284C7),
    primarySubtle = Color(0x1F0284C7),
    success = Color(0xFF059669),
    warning = Color(0xFFD97706),
    danger = Color(0xFFDC2626),
    info = Color(0xFF0284C7),
)

val LocalLoneShieldPalette = staticCompositionLocalOf { DarkPalette }

/** Load variable font ONCE (instead of 4 duplicate instances) to slash Compose glyph-atlas RAM! */
val VazirmatnFamily = FontFamily(
    Font(R.font.vazirmatn),
)

private val LoneShieldTypography = Typography(
    headlineMedium = TextStyle(fontFamily = VazirmatnFamily, fontWeight = FontWeight.Bold, fontSize = 22.sp, lineHeight = 28.sp),
    titleLarge = TextStyle(fontFamily = VazirmatnFamily, fontWeight = FontWeight.Bold, fontSize = 18.sp, lineHeight = 24.sp),
    titleMedium = TextStyle(fontFamily = VazirmatnFamily, fontWeight = FontWeight.SemiBold, fontSize = 15.sp, lineHeight = 20.sp),
    bodyLarge = TextStyle(fontFamily = VazirmatnFamily, fontWeight = FontWeight.Normal, fontSize = 14.sp, lineHeight = 20.sp),
    bodyMedium = TextStyle(fontFamily = VazirmatnFamily, fontWeight = FontWeight.Normal, fontSize = 13.sp, lineHeight = 18.sp),
    bodySmall = TextStyle(fontFamily = VazirmatnFamily, fontWeight = FontWeight.Normal, fontSize = 11.5.sp, lineHeight = 16.sp),
    labelLarge = TextStyle(fontFamily = VazirmatnFamily, fontWeight = FontWeight.SemiBold, fontSize = 13.sp, lineHeight = 18.sp),
    labelMedium = TextStyle(fontFamily = VazirmatnFamily, fontWeight = FontWeight.Medium, fontSize = 11.5.sp, lineHeight = 15.sp),
    labelSmall = TextStyle(fontFamily = VazirmatnFamily, fontWeight = FontWeight.Medium, fontSize = 10.5.sp, lineHeight = 14.sp),
)

@Composable
fun LoneShieldTheme(
    darkMode: Boolean,
    isRtl: Boolean,
    content: @Composable () -> Unit,
) {
    val palette = if (darkMode) DarkPalette else LightPalette
    val colorScheme = if (darkMode) {
        darkColorScheme(
            primary = palette.primary,
            onPrimary = Color.White,
            secondary = palette.primaryBright,
            background = palette.bg,
            onBackground = palette.text,
            surface = palette.surface,
            onSurface = palette.text,
            surfaceVariant = palette.surfaceElevated,
            onSurfaceVariant = palette.textMuted,
            outline = palette.border,
            error = palette.danger,
        )
    } else {
        lightColorScheme(
            primary = palette.primary,
            onPrimary = Color.White,
            secondary = palette.primaryBright,
            background = palette.bg,
            onBackground = palette.text,
            surface = palette.surface,
            onSurface = palette.text,
            surfaceVariant = palette.surfaceElevated,
            onSurfaceVariant = palette.textMuted,
            outline = palette.border,
            error = palette.danger,
        )
    }

    val layoutDir = if (isRtl) LayoutDirection.Rtl else LayoutDirection.Ltr
    CompositionLocalProvider(
        LocalLoneShieldPalette provides palette,
        LocalLayoutDirection provides layoutDir,
    ) {
        MaterialTheme(
            colorScheme = colorScheme,
            typography = LoneShieldTypography,
            content = content,
        )
    }
}
