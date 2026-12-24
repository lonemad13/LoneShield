package com.loneshield.android.ui.i18n

import androidx.compose.runtime.Composable
import androidx.compose.runtime.staticCompositionLocalOf
import com.loneshield.android.model.Language

val LocalLanguage = staticCompositionLocalOf { Language.EN }

@Composable
fun tr(en: String, fa: String): String =
    if (LocalLanguage.current == Language.FA) fa else en

fun tr(lang: Language, en: String, fa: String): String =
    if (lang == Language.FA) fa else en

fun formatBytes(bytes: Long): String {
    if (bytes < 0) return "0 B"
    return when {
        bytes < 1024 -> "$bytes B"
        bytes < 1024L * 1024 -> String.format(java.util.Locale.US, "%.1f KB", bytes / 1024.0)
        bytes < 1024L * 1024 * 1024 -> String.format(java.util.Locale.US, "%.1f MB", bytes / (1024.0 * 1024.0))
        else -> String.format(java.util.Locale.US, "%.2f GB", bytes / (1024.0 * 1024.0 * 1024.0))
    }
}

fun formatSpeed(bps: Long): String = "${formatBytes(bps)}/s"

fun formatDuration(ms: Long): String {
    val totalSec = (ms / 1000L).coerceAtLeast(0L)
    val h = totalSec / 3600
    val m = (totalSec % 3600) / 60
    val s = totalSec % 60
    return if (h > 0) String.format(java.util.Locale.US, "%02d:%02d:%02d", h, m, s)
    else String.format(java.util.Locale.US, "%02d:%02d", m, s)
}
