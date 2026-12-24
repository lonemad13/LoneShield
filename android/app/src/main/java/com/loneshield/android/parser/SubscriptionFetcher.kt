package com.loneshield.android.parser

import com.loneshield.android.BuildConfig
import com.loneshield.android.model.ServerNode
import com.loneshield.android.model.Subscription
import com.loneshield.android.model.nowMs
import java.net.HttpURLConnection
import java.net.InetAddress
import java.net.URL

data class FetchedSubscription(
    val title: String?,
    val upload: Long?,
    val download: Long?,
    val total: Long?,
    val expire: Long?,
    val servers: List<ServerNode>,
    val notices: List<String>,
)

object SubscriptionFetcher {
    private const val MAX_BYTES = 5 * 1024 * 1024

    fun isUnsafeHost(host: String): Boolean {
        val h = host.trim().trim('[', ']').trimEnd('.').lowercase()
        if (h.isEmpty() || h == "localhost" || h.endsWith(".localhost") || h.endsWith(".local")) return true
        val addr = runCatching {
            if (h.matches(Regex("^[0-9.]+$")) || h.contains(':')) InetAddress.getByName(h) else null
        }.getOrNull() ?: return false
        return addr.isLoopbackAddress || addr.isAnyLocalAddress || addr.isLinkLocalAddress ||
            addr.isSiteLocalAddress || addr.isMulticastAddress
    }

    fun fetch(urlStr: String, subscriptionId: String): FetchedSubscription {
        var current = urlStr.trim()
        require(current.startsWith("https://", true) || current.startsWith("http://", true)) {
            "Subscription URL must start with http:// or https://"
        }
        var hops = 0
        var conn: HttpURLConnection
        while (true) {
            val u = URL(current)
            require(!isUnsafeHost(u.host)) { "Refusing fetch from private/local network address" }
            conn = (u.openConnection() as HttpURLConnection).apply {
                instanceFollowRedirects = false
                connectTimeout = 12_000
                readTimeout = 15_000
                setRequestProperty("User-Agent", "LoneShield/${BuildConfig.VERSION_NAME} (Android)")
            }
            val code = conn.responseCode
            if (code in 301..308 && hops < 5) {
                val loc = conn.getHeaderField("Location") ?: throw IllegalStateException("Empty redirect")
                val nextUrl = URL(u, loc)
                if (u.protocol.equals("https", true) && !nextUrl.protocol.equals("https", true)) {
                    throw SecurityException("Refusing HTTPS-to-HTTP redirect downgrade")
                }
                conn.disconnect()
                current = nextUrl.toString()
                hops++
                continue
            }
            if (code !in 200..299) {
                conn.disconnect()
                throw IllegalStateException("Subscription returned HTTP $code")
            }
            break
        }
        return try {
            val userInfo = conn.getHeaderField("Subscription-Userinfo")
                ?: conn.getHeaderField("subscription-userinfo")
            val rawTitle = conn.getHeaderField("Profile-Title")
                ?: conn.getHeaderField("profile-title")
            val title = decodeTitleHeader(rawTitle)
            val bytes = conn.inputStream.use { inp ->
                val buf = ByteArray(16384)
                val out = java.io.ByteArrayOutputStream()
                var totalRead = 0
                while (true) {
                    val n = inp.read(buf)
                    if (n <= 0) break
                    totalRead += n
                    if (totalRead > MAX_BYTES) throw IllegalStateException("Subscription exceeds 5 MB")
                    out.write(buf, 0, n)
                }
                out.toByteArray()
            }
            val parsed = ImportParser.parseText(String(bytes, Charsets.UTF_8), subscriptionId)
            val uiMap = parseUserInfo(userInfo)
            FetchedSubscription(
                title = title,
                upload = uiMap["upload"],
                download = uiMap["download"],
                total = uiMap["total"],
                expire = uiMap["expire"],
                servers = parsed.servers,
                notices = parsed.notices,
            )
        } finally {
            conn.disconnect()
        }
    }

    fun mergeServers(
        existing: List<ServerNode>,
        sub: Subscription,
        fetched: FetchedSubscription,
    ): Pair<List<ServerNode>, Subscription> {
        val oldForSub = existing.filter { it.subscriptionId == sub.id }.associateBy { it.identityKey() }
        val others = existing.filter { it.subscriptionId != sub.id }
        val seen = HashSet<String>()
        val mergedSub = mutableListOf<ServerNode>()
        for (node in fetched.servers) {
            val key = node.identityKey()
            if (!seen.add(key)) continue
            val prev = oldForSub[key]
            mergedSub.add(
                if (prev != null) {
                    node.copy(id = prev.id, favorite = prev.favorite, createdAt = prev.createdAt)
                } else node,
            )
        }
        val updatedSub = sub.copy(
            name = fetched.title?.takeIf { it.isNotBlank() } ?: sub.name,
            updatedAt = nowMs(),
            upload = fetched.upload ?: sub.upload,
            download = fetched.download ?: sub.download,
            total = fetched.total ?: sub.total,
            expire = fetched.expire ?: sub.expire,
            infoNotices = fetched.notices,
        )
        return (others + mergedSub) to updatedSub
    }

    private fun decodeTitleHeader(raw: String?): String? {
        val s = raw?.trim() ?: return null
        if (s.isEmpty()) return null
        if (s.startsWith("base64:", ignoreCase = true)) {
            return UriParser.decodeBase64Flexible(s.substring(7))?.trim()?.takeIf { it.isNotEmpty() }
        }
        return UriParser.urlDecode(s).trim().takeIf { it.isNotEmpty() }
    }

    private fun parseUserInfo(header: String?): Map<String, Long> {
        val out = HashMap<String, Long>()
        if (header.isNullOrBlank()) return out
        for (part in header.split(';')) {
            val kv = part.trim().split('=', limit = 2)
            if (kv.size == 2) {
                kv[1].trim().toLongOrNull()?.let { out[kv[0].trim().lowercase()] = it }
            }
        }
        return out
    }
}
