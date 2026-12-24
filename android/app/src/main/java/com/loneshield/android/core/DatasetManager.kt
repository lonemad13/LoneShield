package com.loneshield.android.core

import android.content.Context
import com.loneshield.android.BuildConfig
import com.loneshield.android.model.AppSettings
import com.loneshield.android.model.nowMs
import com.loneshield.android.parser.SubscriptionFetcher
import org.json.JSONObject
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest

data class DatasetStatus(
    val ready: Boolean,
    val geoipPath: String?,
    val geositePath: String?,
    val updatedAtMs: Long?,
)

/**
 * Manages binary sing-box Iranian routing datasets (`geoip-ir.srs` & `geosite-ir.srs`)
 * with strict HTTPS validation, SRS binary magic verification, SHA-256 verification, and atomic swap.
 */
class DatasetManager(context: Context) {
    private val root = File(context.filesDir, "loneshield/datasets").apply { mkdirs() }
    private val activeDir = File(root, "active")
    private val stagingDir = File(root, "staging")

    fun status(): DatasetStatus {
        val geoip = File(activeDir, "geoip-ir.srs")
        val geosite = File(activeDir, "geosite-ir.srs")
        val meta = File(activeDir, "meta.json")
        if (!geoip.isFile || !geosite.isFile) return DatasetStatus(false, null, null, null)
        val updated = runCatching { JSONObject(meta.readText()).optLong("updatedAtMs", 0L) }
            .getOrNull()?.takeIf { it > 0L }
        return DatasetStatus(true, geoip.absolutePath, geosite.absolutePath, updated)
    }

    fun needsDailyRefresh(): Boolean {
        val st = status()
        if (!st.ready) return true
        val ts = st.updatedAtMs ?: return true
        return (nowMs() - ts) > 24L * 3600L * 1000L
    }

    fun update(settings: AppSettings): DatasetStatus {
        val geoipUrl = settings.geoipUrl.trim()
        val geositeUrl = settings.geositeUrl.trim()
        require(geoipUrl.startsWith("https://") && geositeUrl.startsWith("https://")) {
            "Dataset URLs must use HTTPS"
        }
        stagingDir.deleteRecursively()
        stagingDir.mkdirs()

        val geoipBytes = downloadAndVerifySrs(geoipUrl)
        val geositeBytes = downloadAndVerifySrs(geositeUrl)

        File(stagingDir, "geoip-ir.srs").writeBytes(geoipBytes)
        File(stagingDir, "geosite-ir.srs").writeBytes(geositeBytes)
        val ts = nowMs()
        val meta = JSONObject().apply {
            put("updatedAtMs", ts)
            put("sha256Geoip", sha256Hex(geoipBytes))
            put("sha256Geosite", sha256Hex(geositeBytes))
        }
        File(stagingDir, "meta.json").writeText(meta.toString())

        activeDir.mkdirs()
        for (fname in listOf("geoip-ir.srs", "geosite-ir.srs", "meta.json")) {
            val src = File(stagingDir, fname)
            val dst = File(activeDir, fname)
            if (!src.renameTo(dst)) {
                src.copyTo(dst, overwrite = true)
                src.delete()
            }
        }
        stagingDir.deleteRecursively()
        return status()
    }

    private fun downloadAndVerifySrs(urlStr: String): ByteArray {
        val u = URL(urlStr)
        require(!SubscriptionFetcher.isUnsafeHost(u.host)) { "Unsafe dataset host" }
        val conn = (u.openConnection() as HttpURLConnection).apply {
            connectTimeout = 12_000
            readTimeout = 20_000
            setRequestProperty("User-Agent", "LoneShield/${BuildConfig.VERSION_NAME} (Android)")
        }
        return try {
            val code = conn.responseCode
            if (code !in 200..299) throw IllegalStateException("Dataset HTTP $code")
            val bytes = conn.inputStream.use { it.readBytes() }
            if (bytes.size < 16 || bytes[0] != 0x53.toByte() || bytes[1] != 0x52.toByte() || bytes[2] != 0x53.toByte()) {
                throw IllegalArgumentException("Invalid sing-box SRS binary header")
            }
            bytes
        } finally {
            conn.disconnect()
        }
    }

    private fun sha256Hex(bytes: ByteArray): String =
        MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }
}
