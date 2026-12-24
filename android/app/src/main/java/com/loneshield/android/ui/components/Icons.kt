package com.loneshield.android.ui.components

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.path
import androidx.compose.ui.unit.dp

/**
 * Lightweight inline vector icons so we never ship `material-icons-extended` (~10 MB bloat).
 */
object LsIcons {
    val Shield: ImageVector by lazy {
        icon("Shield") {
            path(fill = SolidColor(Color.White)) {
                moveTo(12f, 2f)
                lineTo(4f, 5.4f)
                verticalLineTo(11.5f)
                curveTo(4f, 16.7f, 7.4f, 21.6f, 12f, 23f)
                curveTo(16.6f, 21.6f, 20f, 16.7f, 20f, 11.5f)
                verticalLineTo(5.4f)
                close()
            }
        }
    }

    val Power: ImageVector by lazy {
        icon("Power") {
            path(
                stroke = SolidColor(Color.White),
                strokeLineWidth = 2.2f,
                strokeLineCap = StrokeCap.Round,
            ) {
                moveTo(12f, 3f)
                lineTo(12f, 12f)
            }
            path(
                stroke = SolidColor(Color.White),
                strokeLineWidth = 2.2f,
                strokeLineCap = StrokeCap.Round,
            ) {
                moveTo(16.95f, 6.05f)
                arcTo(7f, 7f, 0f, true, true, 7.05f, 6.05f)
            }
        }
    }

    val Servers: ImageVector by lazy {
        icon("Servers") {
            path(
                stroke = SolidColor(Color.White),
                strokeLineWidth = 1.9f,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(4f, 5f); lineTo(20f, 5f); lineTo(20f, 10f); lineTo(4f, 10f); close()
                moveTo(4f, 14f); lineTo(20f, 14f); lineTo(20f, 19f); lineTo(4f, 19f); close()
            }
        }
    }

    val Rules: ImageVector by lazy {
        icon("Rules") {
            path(
                stroke = SolidColor(Color.White),
                strokeLineWidth = 1.9f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(6f, 4f); lineTo(6f, 20f)
                moveTo(6f, 12f); lineTo(14f, 12f); lineTo(18f, 8f)
                moveTo(14f, 12f); lineTo(18f, 16f)
            }
        }
    }

    val Tools: ImageVector by lazy {
        icon("Tools") {
            path(
                stroke = SolidColor(Color.White),
                strokeLineWidth = 1.9f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(4f, 7f); lineTo(20f, 7f)
                moveTo(4f, 12f); lineTo(20f, 12f)
                moveTo(4f, 17f); lineTo(20f, 17f)
                moveTo(9f, 5f); lineTo(9f, 9f)
                moveTo(15f, 10f); lineTo(15f, 14f)
                moveTo(11f, 15f); lineTo(11f, 19f)
            }
        }
    }

    val QrCode: ImageVector by lazy {
        icon("QrCode") {
            path(
                stroke = SolidColor(Color.White),
                strokeLineWidth = 1.9f,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(4f, 4f); lineTo(10f, 4f); lineTo(10f, 10f); lineTo(4f, 10f); close()
                moveTo(14f, 4f); lineTo(20f, 4f); lineTo(20f, 10f); lineTo(14f, 10f); close()
                moveTo(4f, 14f); lineTo(10f, 14f); lineTo(10f, 20f); lineTo(4f, 20f); close()
                moveTo(14f, 14f); lineTo(17f, 14f); lineTo(17f, 17f)
                moveTo(17f, 20f); lineTo(20f, 20f); lineTo(20f, 17f)
            }
        }
    }

    val Bolt: ImageVector by lazy {
        icon("Bolt") {
            path(fill = SolidColor(Color.White)) {
                moveTo(13f, 2f)
                lineTo(4f, 14f)
                lineTo(11f, 14f)
                lineTo(10f, 22f)
                lineTo(20f, 10f)
                lineTo(13f, 10f)
                close()
            }
        }
    }

    val Apps: ImageVector by lazy {
        icon("Apps") {
            path(fill = SolidColor(Color.White)) {
                moveTo(4f, 4f); lineTo(10f, 4f); lineTo(10f, 10f); lineTo(4f, 10f); close()
                moveTo(14f, 4f); lineTo(20f, 4f); lineTo(20f, 10f); lineTo(14f, 10f); close()
                moveTo(4f, 14f); lineTo(10f, 14f); lineTo(10f, 20f); lineTo(4f, 20f); close()
                moveTo(14f, 14f); lineTo(20f, 14f); lineTo(20f, 20f); lineTo(14f, 20f); close()
            }
        }
    }

    val Sun: ImageVector by lazy {
        icon("Sun") {
            path(
                stroke = SolidColor(Color.White),
                strokeLineWidth = 1.9f,
                strokeLineCap = StrokeCap.Round,
            ) {
                moveTo(12f, 2f); lineTo(12f, 5f)
                moveTo(12f, 19f); lineTo(12f, 22f)
                moveTo(4.93f, 4.93f); lineTo(7.05f, 7.05f)
                moveTo(16.95f, 16.95f); lineTo(19.07f, 19.07f)
                moveTo(2f, 12f); lineTo(5f, 12f)
                moveTo(19f, 12f); lineTo(22f, 12f)
                moveTo(4.93f, 19.07f); lineTo(7.05f, 16.95f)
                moveTo(16.95f, 7.05f); lineTo(19.07f, 4.93f)
            }
            path(
                stroke = SolidColor(Color.White),
                strokeLineWidth = 1.9f,
            ) {
                moveTo(16f, 12f)
                arcTo(4f, 4f, 0f, true, true, 8f, 12f)
                arcTo(4f, 4f, 0f, true, true, 16f, 12f)
            }
        }
    }

    val Moon: ImageVector by lazy {
        icon("Moon") {
            path(fill = SolidColor(Color.White)) {
                moveTo(20.5f, 14.5f)
                arcTo(8.5f, 8.5f, 0f, true, true, 9.5f, 3.5f)
                arcTo(6.8f, 6.8f, 0f, false, false, 20.5f, 14.5f)
                close()
            }
        }
    }

    val Paste: ImageVector by lazy {
        icon("Paste") {
            path(
                stroke = SolidColor(Color.White),
                strokeLineWidth = 1.9f,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(9f, 3f); lineTo(15f, 3f); lineTo(15f, 6f); lineTo(9f, 6f); close()
                moveTo(6f, 5f); lineTo(18f, 5f); lineTo(18f, 20f); lineTo(6f, 20f); close()
            }
        }
    }

    val Home: ImageVector by lazy {
        icon("Home") {
            path(fill = SolidColor(Color.White)) {
                moveTo(12f, 3.2f)
                lineTo(3.5f, 10.6f)
                lineTo(5f, 12.1f)
                lineTo(6.2f, 11.1f)
                verticalLineTo(20f)
                horizontalLineTo(10.2f)
                verticalLineTo(14.8f)
                horizontalLineTo(13.8f)
                verticalLineTo(20f)
                horizontalLineTo(17.8f)
                verticalLineTo(11.1f)
                lineTo(19f, 12.1f)
                lineTo(20.5f, 10.6f)
                close()
            }
        }
    }

    val MenuList: ImageVector by lazy {
        icon("MenuList") {
            path(
                stroke = SolidColor(Color.White),
                strokeLineWidth = 2.1f,
                strokeLineCap = StrokeCap.Round,
            ) {
                moveTo(4f, 6.5f); lineTo(5.2f, 6.5f)
                moveTo(8.5f, 6.5f); lineTo(20f, 6.5f)
                moveTo(4f, 12f); lineTo(5.2f, 12f)
                moveTo(8.5f, 12f); lineTo(20f, 12f)
                moveTo(4f, 17.5f); lineTo(5.2f, 17.5f)
                moveTo(8.5f, 17.5f); lineTo(20f, 17.5f)
            }
        }
    }

    val Plus: ImageVector by lazy {
        icon("Plus") {
            path(
                stroke = SolidColor(Color.White),
                strokeLineWidth = 2.2f,
                strokeLineCap = StrokeCap.Round,
            ) {
                moveTo(12f, 5f); lineTo(12f, 19f)
                moveTo(5f, 12f); lineTo(19f, 12f)
            }
        }
    }

    val SettingsGear: ImageVector by lazy {
        icon("SettingsGear") {
            path(
                stroke = SolidColor(Color.White),
                strokeLineWidth = 1.9f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(15f, 12f)
                arcTo(3f, 3f, 0f, true, true, 9f, 12f)
                arcTo(3f, 3f, 0f, true, true, 15f, 12f)
                moveTo(12f, 2.5f); lineTo(12f, 5f)
                moveTo(12f, 19f); lineTo(12f, 21.5f)
                moveTo(2.5f, 12f); lineTo(5f, 12f)
                moveTo(19f, 12f); lineTo(21.5f, 12f)
                moveTo(5.3f, 5.3f); lineTo(7.1f, 7.1f)
                moveTo(16.9f, 16.9f); lineTo(18.7f, 18.7f)
                moveTo(18.7f, 5.3f); lineTo(16.9f, 7.1f)
                moveTo(7.1f, 16.9f); lineTo(5.3f, 18.7f)
            }
        }
    }

    val Refresh: ImageVector by lazy {
        icon("Refresh") {
            path(
                stroke = SolidColor(Color.White),
                strokeLineWidth = 2.0f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(20f, 12f)
                arcTo(8f, 8f, 0f, false, true, 6.4f, 17.6f)
                moveTo(4f, 12f)
                arcTo(8f, 8f, 0f, false, true, 17.6f, 6.4f)
                moveTo(18f, 3.8f); lineTo(18f, 7.2f); lineTo(14.6f, 7.2f)
                moveTo(6f, 20.2f); lineTo(6f, 16.8f); lineTo(9.4f, 16.8f)
            }
        }
    }

    val ChevronRight: ImageVector by lazy {
        icon("ChevronRight") {
            path(
                stroke = SolidColor(Color.White),
                strokeLineWidth = 2.1f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(9f, 6f); lineTo(15f, 12f); lineTo(9f, 18f)
            }
        }
    }

    val ChevronDown: ImageVector by lazy {
        icon("ChevronDown") {
            path(
                stroke = SolidColor(Color.White),
                strokeLineWidth = 2.1f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(6f, 9f); lineTo(12f, 15f); lineTo(18f, 9f)
            }
        }
    }

    val Speedometer: ImageVector by lazy {
        icon("Speedometer") {
            path(
                stroke = SolidColor(Color.White),
                strokeLineWidth = 1.9f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(4.6f, 16.5f)
                arcTo(8.5f, 8.5f, 0f, true, true, 19.4f, 16.5f)
                moveTo(12f, 13.5f); lineTo(16.2f, 9.3f)
            }
        }
    }

    val MoreDots: ImageVector by lazy {
        icon("MoreDots") {
            path(
                stroke = SolidColor(Color.White),
                strokeLineWidth = 1.6f,
            ) {
                moveTo(21f, 12f)
                arcTo(9f, 9f, 0f, true, true, 3f, 12f)
                arcTo(9f, 9f, 0f, true, true, 21f, 12f)
            }
            path(fill = SolidColor(Color.White)) {
                moveTo(8.2f, 12f); arcTo(1.1f, 1.1f, 0f, true, true, 6f, 12f); arcTo(1.1f, 1.1f, 0f, true, true, 8.2f, 12f)
                moveTo(13.1f, 12f); arcTo(1.1f, 1.1f, 0f, true, true, 10.9f, 12f); arcTo(1.1f, 1.1f, 0f, true, true, 13.1f, 12f)
                moveTo(18f, 12f); arcTo(1.1f, 1.1f, 0f, true, true, 15.8f, 12f); arcTo(1.1f, 1.1f, 0f, true, true, 18f, 12f)
            }
        }
    }

    val Edit: ImageVector by lazy {
        icon("Edit") {
            path(
                stroke = SolidColor(Color.White),
                strokeLineWidth = 2.0f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(16.5f, 4.5f)
                lineTo(19.5f, 7.5f)
                lineTo(8.5f, 18.5f)
                lineTo(4.5f, 19.5f)
                lineTo(5.5f, 15.5f)
                close()
            }
        }
    }

    val ShareForward: ImageVector by lazy {
        icon("ShareForward") {
            path(
                stroke = SolidColor(Color.White),
                strokeLineWidth = 2.0f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(14f, 6f); lineTo(19f, 11f); lineTo(14f, 16f)
                moveTo(19f, 11f); lineTo(11f, 11f)
                curveTo(7.5f, 11f, 5.5f, 13.2f, 5.5f, 17.5f)
            }
        }
    }

    val Lock: ImageVector by lazy {
        icon("Lock") {
            path(
                stroke = SolidColor(Color.White),
                strokeLineWidth = 1.9f,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(6f, 11f); lineTo(18f, 11f); lineTo(18f, 20f); lineTo(6f, 20f); close()
                moveTo(8.5f, 11f); verticalLineTo(7.5f)
                arcTo(3.5f, 3.5f, 0f, true, true, 15.5f, 7.5f)
                verticalLineTo(11f)
            }
        }
    }

    private fun icon(name: String, block: ImageVector.Builder.() -> Unit): ImageVector =
        ImageVector.Builder(
            name = name,
            defaultWidth = 24.dp,
            defaultHeight = 24.dp,
            viewportWidth = 24f,
            viewportHeight = 24f,
        ).apply(block).build()
}
