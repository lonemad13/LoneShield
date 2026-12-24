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
    bg = Color(0xFF090714),
    surface = Color(0xFF120F24),
    surfaceElevated = Color(0xFF1B1632),
    border = Color(0xFF282247),
    borderStrong = Color(0xFF3E356B),
    text = Color(0xFFF3F1FF),
    textMuted = Color(0xFF9F98C4),
    primary = Color(0xFF8B5CF6),
    primaryBright = Color(0xFFA78BFA),
    primarySubtle = Color(0x268B5CF6),
    success = Color(0xFF10B981),
    warning = Color(0xFFF59E0B),
    danger = Color(0xFFEF4444),
    info = Color(0xFF38BDF8),
)

val LightPalette = LoneShieldPalette(
    isDark = false,
    bg = Color(0xFFF6F4FC),
    surface = Color(0xFFFFFFFF),
    surfaceElevated = Color(0xFFF0ECF9),
    border = Color(0xFFE3DCF5),
    borderStrong = Color(0xFFCBBEEB),
    text = Color(0xFF18122B),
    textMuted = Color(0xFF635A85),
    primary = Color(0xFF7C3AED),
    primaryBright = Color(0xFF8B5CF6),
    primarySubtle = Color(0x1A7C3AED),
    success = Color(0xFF059669),
    warning = Color(0xFFD97706),
    danger = Color(0xFFDC2626),
    info = Color(0xFF0284C7),
)

val LocalLoneShieldPalette = staticCompositionLocalOf { DarkPalette }

val VazirmatnFamily = FontFamily(
    Font(R.font.vazirmatn, FontWeight.Normal),
    Font(R.font.vazirmatn, FontWeight.Medium),
    Font(R.font.vazirmatn, FontWeight.SemiBold),
    Font(R.font.vazirmatn, FontWeight.Bold),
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
