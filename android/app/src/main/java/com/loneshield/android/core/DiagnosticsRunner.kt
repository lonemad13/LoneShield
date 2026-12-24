package com.loneshield.android.core

import com.loneshield.android.BuildConfig
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.Inet4Address
import java.net.InetAddress
import java.net.URL

enum class CheckStatus { PASS, WARN, FAIL }

data class DiagnosticItem(
    val id: String,
    val titleEn: String,
    val titleFa: String,
    val status: CheckStatus,
    val detailEn: String,
    val detailFa: String,
    val latencyMs: Long? = null,
)

data class DiagnosticsReport(
    val publicIp: String?,
    val countryCode: String?,
    val items: List<DiagnosticItem>,
)

object DiagnosticsRunner {

    fun isDnsSinkholeIp(addr: InetAddress): Boolean {
        if (addr.isAnyLocalAddress || addr.isLoopbackAddress || addr.isLinkLocalAddress ||
            addr.isSiteLocalAddress || addr.isMulticastAddress
        ) return true
        if (addr is Inet4Address) {
            val b = addr.address
            val o0 = b[0].toInt() and 0xFF
            val o1 = b[1].toInt() and 0xFF
            // CGNAT 100.64.0.0/10 or Iranian DNS sinkhole 10.10.34.x (already caught by isSiteLocal)
            if (o0 == 100 && (o1 and 0xC0) == 64) return true
        }
        return false
    }

    suspend fun fetchPublicIp(): Pair<String, String?>? = withContext(Dispatchers.IO) {
        runCatching {
            val conn = (URL("https://api.country.is/").openConnection() as HttpURLConnection).apply {
                connectTimeout = 5000
                readTimeout = 5000
                setRequestProperty("User-Agent", "LoneShield/${BuildConfig.VERSION_NAME}")
            }
            try {
                if (conn.responseCode in 200..299) {
                    val obj = JSONObject(conn.inputStream.bufferedReader().readText())
                    val ip = obj.optString("ip", "").trim()
                    val cc = obj.optString("country", "").trim().takeIf { it.length == 2 }
                    if (ip.isNotEmpty()) return@withContext ip to cc
                }
            } finally {
                conn.disconnect()
            }
        }
        runCatching {
            val conn = (URL("https://api.ipify.org?format=json").openConnection() as HttpURLConnection).apply {
                connectTimeout = 5000
                readTimeout = 5000
            }
            try {
                if (conn.responseCode in 200..299) {
                    val ip = JSONObject(conn.inputStream.bufferedReader().readText()).optString("ip", "").trim()
                    if (ip.isNotEmpty()) return@withContext ip to null
                }
            } finally {
                conn.disconnect()
            }
        }
        null
    }

    suspend fun runAll(datasetsReady: Boolean, vpnConnected: Boolean): DiagnosticsReport = coroutineScope {
        val domesticDef = async(Dispatchers.IO) { checkHttp("domestic", "Iranian Internet", "اینترنت داخلی ایران", "https://www.aparat.com") }
        val intlDef = async(Dispatchers.IO) { checkHttp("international", "Global Internet", "اینترنت بین‌الملل", "https://www.gstatic.com/generate_204") }
        val dnsDef = async(Dispatchers.IO) { checkDns() }
        val ipDef = async(Dispatchers.IO) { fetchPublicIp() }

        val domestic = domesticDef.await()
        val intl = intlDef.await()
        val dns = dnsDef.await()
        val exitInfo = ipDef.await()
        val system = DiagnosticItem(
            id = "system",
            titleEn = "Core & Iran Datasets",
            titleFa = "هسته و دیتاست ایران",
            status = if (datasetsReady) CheckStatus.PASS else CheckStatus.WARN,
            detailEn = "libbox 1.14.8 · Datasets: ${if (datasetsReady) "Ready" else "Missing"} · VPN: ${if (vpnConnected) "Active" else "Idle"}",
            detailFa = "هسته 1.14.8 · دیتاست ایران: ${if (datasetsReady) "آماده" else "نیاز به بروزرسانی"} · تونل: ${if (vpnConnected) "فعال" else "خاموش"}",
        )
        DiagnosticsReport(
            publicIp = exitInfo?.first,
            countryCode = exitInfo?.second,
            items = listOf(domestic, intl, dns, system),
        )
    }

    private fun checkHttp(id: String, titleEn: String, titleFa: String, url: String): DiagnosticItem {
        val t0 = System.nanoTime()
        return try {
            val conn = (URL(url).openConnection() as HttpURLConnection).apply {
                connectTimeout = 6000
                readTimeout = 6000
                setRequestProperty("User-Agent", "LoneShield/${BuildConfig.VERSION_NAME}")
            }
            val code = try { conn.responseCode } finally { conn.disconnect() }
            val ms = ((System.nanoTime() - t0) / 1_000_000L).coerceAtLeast(1L)
            if (code in 200..399) {
                DiagnosticItem(id, titleEn, titleFa, CheckStatus.PASS, "HTTP $code · $ms ms", "پاسخ HTTP $code · $ms ms", ms)
            } else {
                DiagnosticItem(id, titleEn, titleFa, CheckStatus.WARN, "HTTP $code · $ms ms", "کد وضعیت HTTP $code · $ms ms", ms)
            }
        } catch (e: Exception) {
            DiagnosticItem(id, titleEn, titleFa, CheckStatus.FAIL, e.message?.take(80) ?: "Unreachable", "عدم دسترسی (${e.message?.take(60) ?: "خطا"})")
        }
    }

    private fun checkDns(): DiagnosticItem = try {
        val addrs = InetAddress.getAllByName("google.com")
        val poisoned = addrs.filter { isDnsSinkholeIp(it) }
        when {
            addrs.isEmpty() -> DiagnosticItem("dns", "DNS Integrity", "سلامت DNS", CheckStatus.FAIL, "No DNS response", "پاسخ DNS دریافت نشد")
            poisoned.isNotEmpty() -> DiagnosticItem(
                "dns", "DNS Integrity", "سلامت DNS", CheckStatus.FAIL,
                "DNS poisoning detected (${poisoned.joinToString { it.hostAddress ?: "" }})",
                "مسمومیت DNS شناسایی شد (${poisoned.joinToString { it.hostAddress ?: "" }})",
            )
            else -> DiagnosticItem(
                "dns", "DNS Integrity", "سلامت DNS", CheckStatus.PASS,
                "Clean (${addrs.first().hostAddress})",
                "سالم بدون مسمومیت (${addrs.first().hostAddress})",
            )
        }
    } catch (e: Exception) {
        DiagnosticItem("dns", "DNS Integrity", "سلامت DNS", CheckStatus.FAIL, "DNS lookup failed", "خطا در بررسی DNS")
    }
}
