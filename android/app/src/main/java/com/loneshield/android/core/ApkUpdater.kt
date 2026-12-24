package com.loneshield.android.core

import android.content.Context
import android.content.Intent
import android.os.Build
import androidx.core.content.FileProvider
import com.loneshield.android.BuildConfig
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.File
import java.io.FileOutputStream
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest

data class UpdateInfo(
    val currentVersion: String,
    val latestVersion: String,
    val updateAvailable: Boolean,
    val releaseUrl: String,
    val apkUrl: String?,
    val sha256Url: String?,
    val notes: String,
)

/**
 * GitHub Releases APK update checker & SHA-256 verified downloader for LoneShield Android.
 * Strictly validates GitHub HTTPS hosts and verifies SHA-256 before handing off to Android installer.
 */
object ApkUpdater {
    private const val RELEASE_API = "https://api.github.com/repos/lonemad13/LoneShield/releases/latest"

    fun isNewerVersion(latest: String, current: String): Boolean {
        val a = latest.trim().removePrefix("v").substringBefore('-').split('.').map { it.toIntOrNull() ?: 0 }
        val b = current.trim().removePrefix("v").substringBefore('-').split('.').map { it.toIntOrNull() ?: 0 }
        val maxLen = maxOf(a.size, b.size)
        for (i in 0 until maxLen) {
            val av = a.getOrElse(i) { 0 }
            val bv = b.getOrElse(i) { 0 }
            if (av != bv) return av > bv
        }
        return false
    }

    suspend fun checkLatest(): UpdateInfo = withContext(Dispatchers.IO) {
        val current = BuildConfig.VERSION_NAME
        val conn = (URL(RELEASE_API).openConnection() as HttpURLConnection).apply {
            connectTimeout = 10_000
            readTimeout = 12_000
            setRequestProperty("User-Agent", "LoneShield/$current (Android)")
            setRequestProperty("Accept", "application/vnd.github+json")
        }
        val body = try {
            if (conn.responseCode !in 200..299) throw IllegalStateException("GitHub API HTTP ${conn.responseCode}")
            conn.inputStream.bufferedReader().readText()
        } finally {
            conn.disconnect()
        }
        val rel = JSONObject(body)
        val latest = rel.optString("tag_name", current).trim().removePrefix("v").removePrefix("V")
        val assets = rel.optJSONArray("assets")
        val supportedAbis = Build.SUPPORTED_ABIS.toList()
        val preferArm64 = supportedAbis.any { it == "arm64-v8a" }
        val preferArmv7 = !preferArm64 && supportedAbis.any { it == "armeabi-v7a" }

        var chosenName: String? = null
        var chosenUrl: String? = null
        val shaMap = HashMap<String, String>()
        if (assets != null) {
            val apkCandidates = LinkedHashMap<String, String>()
            for (i in 0 until assets.length()) {
                val a = assets.optJSONObject(i) ?: continue
                val name = a.optString("name", "")
                val dl = a.optString("browser_download_url", "")
                if (name.endsWith(".apk.sha256")) shaMap[name] = dl
                else if (name.endsWith(".apk")) apkCandidates[name] = dl
            }
            val matchKey = when {
                preferArm64 -> apkCandidates.keys.find { it.endsWith("android-arm64-v8a.apk") }
                preferArmv7 -> apkCandidates.keys.find { it.endsWith("android-armeabi-v7a.apk") }
                else -> null
            } ?: apkCandidates.keys.find { it.endsWith("android-universal.apk") }
                ?: apkCandidates.keys.firstOrNull()
            if (matchKey != null) {
                chosenName = matchKey
                chosenUrl = apkCandidates[matchKey]
            }
        }
        val shaUrl = chosenName?.let { shaMap["$it.sha256"] }
        UpdateInfo(
            currentVersion = current,
            latestVersion = latest,
            updateAvailable = isNewerVersion(latest, current),
            releaseUrl = rel.optString("html_url", "https://github.com/lonemad13/LoneShield/releases"),
            apkUrl = chosenUrl,
            sha256Url = shaUrl,
            notes = rel.optString("body", ""),
        )
    }

    suspend fun downloadAndVerifyApk(
        context: Context,
        apkUrl: String,
        sha256Url: String,
        onProgress: (Float) -> Unit,
    ): File = withContext(Dispatchers.IO) {
        validateGithubUrl(apkUrl)
        validateGithubUrl(sha256Url)

        val expectedSha = fetchTextGithub(sha256Url).trim().split(Regex("\\s+")).firstOrNull()?.lowercase()
            ?: throw IllegalStateException("Missing SHA-256 digest")
        require(expectedSha.length == 64 && expectedSha.all { it in '0'..'9' || it in 'a'..'f' }) {
            "Invalid SHA-256 format"
        }

        val updatesDir = File(context.cacheDir, "updates").apply { mkdirs() }
        val outFile = File(updatesDir, "LoneShield-update.apk")
        val tmpFile = File(updatesDir, "LoneShield-update.apk.tmp")

        val conn = openGithubFollowingRedirects(apkUrl)
        try {
            val total = conn.contentLengthLong.coerceAtLeast(1L)
            val digest = MessageDigest.getInstance("SHA-256")
            var downloaded = 0L
            conn.inputStream.use { inp ->
                FileOutputStream(tmpFile).use { fos ->
                    val buf = ByteArray(16384)
                    while (true) {
                        val n = inp.read(buf)
                        if (n <= 0) break
                        fos.write(buf, 0, n)
                        digest.update(buf, 0, n)
                        downloaded += n
                        onProgress((downloaded.toFloat() / total.toFloat()).coerceIn(0f, 1f))
                    }
                }
            }
            val actual = digest.digest().joinToString("") { "%02x".format(it) }
            if (actual != expectedSha) {
                tmpFile.delete()
                throw SecurityException("APK SHA-256 verification failed!")
            }
            if (outFile.exists()) outFile.delete()
            tmpFile.renameTo(outFile)
            outFile
        } finally {
            conn.disconnect()
        }
    }

    fun buildInstallIntent(context: Context, apkFile: File): Intent {
        val uri = FileProvider.getUriForFile(context, "${context.packageName}.fileprovider", apkFile)
        return Intent(Intent.ACTION_VIEW).apply {
            setDataAndType(uri, "application/vnd.android.package-archive")
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
    }

    private fun validateGithubUrl(urlStr: String) {
        val u = URL(urlStr)
        require(u.protocol.equals("https", true)) { "Update URL must be HTTPS" }
        val h = u.host.lowercase()
        val ok = h == "github.com" || h.endsWith(".githubusercontent.com")
        require(ok) { "Untrusted update host: $h" }
    }

    private fun openGithubFollowingRedirects(startUrl: String): HttpURLConnection {
        var cur = startUrl
        repeat(5) {
            validateGithubUrl(cur)
            val conn = (URL(cur).openConnection() as HttpURLConnection).apply {
                instanceFollowRedirects = false
                connectTimeout = 15_000
                readTimeout = 30_000
                setRequestProperty("User-Agent", "LoneShield/${BuildConfig.VERSION_NAME}")
            }
            val code = conn.responseCode
            if (code in 301..308) {
                val loc = conn.getHeaderField("Location") ?: throw IllegalStateException("Empty redirect")
                conn.disconnect()
                cur = URL(URL(cur), loc).toString()
            } else if (code in 200..299) {
                return conn
            } else {
                conn.disconnect()
                throw IllegalStateException("Download HTTP $code")
            }
        }
        throw IllegalStateException("Too many redirects")
    }

    private fun fetchTextGithub(url: String): String {
        val conn = openGithubFollowingRedirects(url)
        return try { conn.inputStream.bufferedReader().readText() } finally { conn.disconnect() }
    }
}
