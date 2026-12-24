package com.loneshield.android.model

import org.json.JSONArray
import org.json.JSONObject
import java.security.SecureRandom
import java.util.UUID

const val STATE_SCHEMA_VERSION = 1
const val AUTO_DNS = "auto"
const val FALLBACK_DIRECT_DNS = "217.218.155.155"
const val DEFAULT_PING_URL = "http://cp.cloudflare.com/generate_204"
const val DEFAULT_GEOIP_URL = "https://raw.githubusercontent.com/Chocolate4U/Iran-sing-box-rules/rule-set/geoip-ir.srs"
const val DEFAULT_GEOSITE_URL = "https://raw.githubusercontent.com/Chocolate4U/Iran-sing-box-rules/rule-set/geosite-ir.srs"

fun newId(): String = UUID.randomUUID().toString()
fun nowMs(): Long = System.currentTimeMillis()
fun nowSecs(): Long = nowMs() / 1000L

fun generateLanPassword(): String {
    val alphabet = "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghjkmnpqrstuvwxyz23456789"
    val rng = SecureRandom()
    return buildString(10) {
        repeat(10) { append(alphabet[rng.nextInt(alphabet.length)]) }
    }
}

enum class Language(val wire: String) {
    EN("en"),
    FA("fa");

    val isRtl: Boolean get() = this == FA
    fun toggle(): Language = if (this == EN) FA else EN

    companion object {
        fun fromWire(s: String?): Language = if (s.equals("fa", ignoreCase = true)) FA else EN
    }
}

enum class RoutingMode(val wire: String) {
    SMART("smart"),
    GLOBAL("global");

    companion object {
        fun fromWire(s: String?): RoutingMode = if (s.equals("global", ignoreCase = true)) GLOBAL else SMART
    }
}

enum class RulePriority(val wire: String) {
    AFTER_IRAN("after_iran"),
    BEFORE_IRAN("before_iran");

    companion object {
        fun fromWire(s: String?): RulePriority =
            if (s.equals("before_iran", ignoreCase = true)) BEFORE_IRAN else AFTER_IRAN
    }
}

enum class AppSplitMode(val wire: String) {
    ALL_APPS("all_apps"),
    ONLY_SELECTED("only_selected");

    companion object {
        fun fromWire(s: String?): AppSplitMode =
            if (s.equals("only_selected", ignoreCase = true)) ONLY_SELECTED else ALL_APPS
    }
}

enum class DnsProtocol(val wire: String) {
    UDP("udp"),
    TLS("tls"),
    HTTPS("https");

    companion object {
        fun fromWire(s: String?): DnsProtocol = when (s?.lowercase()) {
            "udp" -> UDP
            "https" -> HTTPS
            else -> TLS
        }
    }
}

enum class PingMode(val wire: String) {
    REAL_DELAY("real_delay"),
    TCP("tcp");

    companion object {
        fun fromWire(s: String?): PingMode = if (s.equals("tcp", ignoreCase = true)) TCP else REAL_DELAY
    }
}

enum class RuleKind(val wire: String) {
    DOMAIN("domain"),
    DOMAIN_SUFFIX("domain_suffix"),
    DOMAIN_KEYWORD("domain_keyword"),
    IP_CIDR("ip_cidr"),
    PROCESS_NAME("process_name");

    companion object {
        fun fromWire(s: String?): RuleKind = when (s?.lowercase()) {
            "domain" -> DOMAIN
            "domain_keyword" -> DOMAIN_KEYWORD
            "ip_cidr" -> IP_CIDR
            "process_name" -> PROCESS_NAME
            else -> DOMAIN_SUFFIX
        }
    }
}

enum class RuleAction(val wire: String) {
    DIRECT("direct"),
    PROXY("proxy"),
    BLOCK("block");

    companion object {
        fun fromWire(s: String?): RuleAction = when (s?.lowercase()) {
            "proxy" -> PROXY
            "block" -> BLOCK
            else -> DIRECT
        }
    }
}

data class RealityConfig(
    val publicKey: String,
    val shortId: String? = null,
)

data class TlsConfig(
    val enabled: Boolean = false,
    val serverName: String? = null,
    val insecure: Boolean = false,
    val alpn: List<String> = emptyList(),
    val fingerprint: String? = null,
    val reality: RealityConfig? = null,
    val fragment: Boolean = false,
)

sealed class TransportConfig {
    data object Tcp : TransportConfig()
    data class Ws(
        val path: String = "/",
        val host: String? = null,
        val headers: Map<String, String> = emptyMap(),
        val maxEarlyData: Int? = null,
        val earlyDataHeaderName: String? = null,
    ) : TransportConfig()
    data class Grpc(val serviceName: String = "") : TransportConfig()
    data class HttpUpgrade(
        val path: String = "/",
        val host: String? = null,
        val headers: Map<String, String> = emptyMap(),
    ) : TransportConfig()
    data class Http(
        val host: List<String> = emptyList(),
        val path: String = "/",
        val method: String? = null,
    ) : TransportConfig()
    data class Xhttp(
        val path: String = "/",
        val host: String? = null,
        val mode: String? = null,
    ) : TransportConfig()

    fun label(): String = when (this) {
        Tcp -> "TCP"
        is Ws -> "WS"
        is Grpc -> "gRPC"
        is HttpUpgrade -> "HTTPUpgrade"
        is Http -> "HTTP"
        is Xhttp -> "XHTTP"
    }
}

sealed class ProtocolConfig {
    data class Vless(
        val uuid: String,
        val flow: String? = null,
        val packetEncoding: String? = null,
    ) : ProtocolConfig()
    data class Vmess(
        val uuid: String,
        val alterId: Int = 0,
        val security: String = "auto",
    ) : ProtocolConfig()
    data class Trojan(val password: String) : ProtocolConfig()
    data class Shadowsocks(
        val method: String,
        val password: String,
        val udpOverTcp: Boolean = false,
    ) : ProtocolConfig()
    data class Hysteria2(
        val password: String,
        val obfsType: String? = null,
        val obfsPassword: String? = null,
        val upMbps: Int? = null,
        val downMbps: Int? = null,
    ) : ProtocolConfig()
    data class Tuic(
        val uuid: String,
        val password: String,
        val congestionControl: String? = null,
        val udpRelayMode: String? = null,
    ) : ProtocolConfig()
    data class WireGuard(
        val privateKey: String,
        val peerPublicKey: String,
        val preSharedKey: String? = null,
        val localAddresses: List<String> = listOf("172.16.0.2/32"),
        val reserved: List<Int>? = null,
        val mtu: Int? = null,
    ) : ProtocolConfig()

    fun label(): String = when (this) {
        is Vless -> "VLESS"
        is Vmess -> "VMess"
        is Trojan -> "Trojan"
        is Shadowsocks -> "SS"
        is Hysteria2 -> "Hysteria2"
        is Tuic -> "TUIC"
        is WireGuard -> "WireGuard"
    }
}

data class ServerNode(
    val id: String = newId(),
    val name: String,
    val server: String,
    val port: Int,
    val protocol: ProtocolConfig,
    val transport: TransportConfig = TransportConfig.Tcp,
    val tls: TlsConfig = TlsConfig(),
    val subscriptionId: String? = null,
    val favorite: Boolean = false,
    val createdAt: Long = nowMs(),
) {
    fun addressDisplay(): String =
        if (server.contains(':') && !server.startsWith('[')) "[$server]:$port" else "$server:$port"

    fun identityKey(): String {
        val protoPart = when (protocol) {
            is ProtocolConfig.Vless -> "vless:${protocol.uuid}:${protocol.flow.orEmpty()}"
            is ProtocolConfig.Vmess -> "vmess:${protocol.uuid}:${protocol.security}"
            is ProtocolConfig.Trojan -> "trojan:${protocol.password}"
            is ProtocolConfig.Shadowsocks -> "ss:${protocol.method}:${protocol.password}"
            is ProtocolConfig.Hysteria2 -> "hy2:${protocol.password}:${protocol.obfsPassword.orEmpty()}"
            is ProtocolConfig.Tuic -> "tuic:${protocol.uuid}:${protocol.password}"
            is ProtocolConfig.WireGuard -> "wg:${protocol.peerPublicKey}:${protocol.localAddresses.joinToString(",")}"
        }
        val trPart = when (transport) {
            TransportConfig.Tcp -> "tcp"
            is TransportConfig.Ws -> "ws:${transport.path}:${transport.host.orEmpty()}"
            is TransportConfig.Grpc -> "grpc:${transport.serviceName}"
            is TransportConfig.HttpUpgrade -> "hu:${transport.path}:${transport.host.orEmpty()}"
            is TransportConfig.Http -> "http:${transport.path}"
            is TransportConfig.Xhttp -> "xhttp:${transport.path}"
        }
        return "${server.trim().lowercase()}:$port|$protoPart|$trPart|${tls.enabled}|${tls.serverName.orEmpty()}|${tls.reality?.publicKey.orEmpty()}"
    }
}

data class Subscription(
    val id: String = newId(),
    val name: String,
    val url: String,
    val updatedAt: Long? = null,
    val upload: Long? = null,
    val download: Long? = null,
    val total: Long? = null,
    val expire: Long? = null,
    val infoNotices: List<String> = emptyList(),
) {
    fun usedBytes(): Long = (upload ?: 0L) + (download ?: 0L)

    fun isExpired(): Boolean {
        val exp = expire ?: return false
        if (exp <= 0L) return false
        val expSec = if (exp > 100_000_000_000L) exp / 1000L else exp
        return expSec < nowSecs()
    }

    fun remainingDays(): Long? {
        val exp = expire ?: return null
        if (exp <= 0L) return null
        val expSec = if (exp > 100_000_000_000L) exp / 1000L else exp
        return (expSec - nowSecs()) / 86_400L
    }
}

data class RoutingRule(
    val id: String = newId(),
    val kind: RuleKind,
    val value: String,
    val action: RuleAction,
    val enabled: Boolean = true,
)

data class AppSettings(
    val language: Language = Language.EN,
    val darkMode: Boolean = true,
    val routingMode: RoutingMode = RoutingMode.SMART,
    val rulePriority: RulePriority = RulePriority.AFTER_IRAN,
    val directDns: String = AUTO_DNS,
    val proxyDns: String = "1.1.1.1",
    val proxyDnsProtocol: DnsProtocol = DnsProtocol.TLS,
    val dnsPrivate: Boolean = true,
    val geoipUrl: String = DEFAULT_GEOIP_URL,
    val geositeUrl: String = DEFAULT_GEOSITE_URL,
    val autoUpdateDatasets: Boolean = true,
    val logLevel: String = "warn",
    val mtu: Int = 1400,
    val blockIpv6Leaks: Boolean = true,
    val tlsFragmentDefault: Boolean = false,
    val autoSelectFastest: Boolean = false,
    val autoRefreshOnStartup: Boolean = true,
    val autoConnectOnBoot: Boolean = false,
    val pingMode: PingMode = PingMode.REAL_DELAY,
    val pingTestUrl: String = DEFAULT_PING_URL,
    val enabledPacks: List<String> = listOf("iran_apps"),
    val appSplitMode: AppSplitMode = AppSplitMode.ALL_APPS,
    /** Package names selected for whitelist (ONLY_SELECTED) or excluded (ALL_APPS). */
    val splitTunnelApps: List<String> = emptyList(),
    /** Package names excluded from VPN when appSplitMode == ALL_APPS. */
    val excludedApps: List<String> = emptyList(),
    /** Optional LAN / Hotspot mixed HTTP+SOCKS5 proxy share on 0.0.0.0:<lanPort>. */
    val lanShare: Boolean = false,
    val lanPort: Int = 10809,
    val lanAuth: Boolean = true,
    val lanUser: String = "loneshield",
    val lanPassword: String = "",
)

data class PersistedState(
    val version: Int = STATE_SCHEMA_VERSION,
    val servers: List<ServerNode> = emptyList(),
    val subscriptions: List<Subscription> = emptyList(),
    val removedServerIds: List<String> = emptyList(),
    val rules: List<RoutingRule> = emptyList(),
    val settings: AppSettings = AppSettings(),
    val activeServerId: String? = null,
)

/**
 * Schema-compatible JSON codec matching LoneShield desktop's `PersistedState` camelCase JSON
 * so `.lsbackup` files move cleanly between Windows, Linux, and Android!
 */
object StateCodec {
    fun encode(state: PersistedState): JSONObject = JSONObject().apply {
        put("version", state.version)
        put("servers", JSONArray().apply { state.servers.forEach { put(encodeServer(it)) } })
        put("subscriptions", JSONArray().apply { state.subscriptions.forEach { put(encodeSub(it)) } })
        put("removedServerIds", JSONArray(state.removedServerIds))
        put("rules", JSONArray().apply { state.rules.forEach { put(encodeRule(it)) } })
        put("settings", encodeSettings(state.settings))
        if (state.activeServerId != null) put("activeServerId", state.activeServerId) else put("activeServerId", JSONObject.NULL)
        put("trafficHistory", JSONArray())
    }

    fun decode(root: JSONObject): PersistedState {
        val servers = mutableListOf<ServerNode>()
        root.optJSONArray("servers")?.let { arr ->
            for (i in 0 until arr.length()) {
                arr.optJSONObject(i)?.let { runCatching { decodeServer(it) }.getOrNull() }?.let { servers.add(it) }
            }
        }
        val subs = mutableListOf<Subscription>()
        root.optJSONArray("subscriptions")?.let { arr ->
            for (i in 0 until arr.length()) {
                arr.optJSONObject(i)?.let { runCatching { decodeSub(it) }.getOrNull() }?.let { subs.add(it) }
            }
        }
        val removed = jsonStringList(root.optJSONArray("removedServerIds"))
        val rules = mutableListOf<RoutingRule>()
        root.optJSONArray("rules")?.let { arr ->
            for (i in 0 until arr.length()) {
                arr.optJSONObject(i)?.let { runCatching { decodeRule(it) }.getOrNull() }?.let { rules.add(it) }
            }
        }
        val settings = root.optJSONObject("settings")?.let { decodeSettings(it) } ?: AppSettings()
        val rawActive = root.optString("activeServerId", "").takeIf { it.isNotBlank() && it != "null" }
        val activeId = rawActive?.takeIf { id -> servers.any { it.id == id } } ?: servers.firstOrNull()?.id
        return PersistedState(
            version = root.optInt("version", STATE_SCHEMA_VERSION),
            servers = servers,
            subscriptions = subs,
            removedServerIds = removed,
            rules = rules,
            settings = settings,
            activeServerId = activeId,
        )
    }

    private fun encodeServer(s: ServerNode): JSONObject = JSONObject().apply {
        put("id", s.id)
        put("name", s.name)
        put("server", s.server)
        put("port", s.port)
        put("protocol", encodeProtocol(s.protocol))
        put("transport", encodeTransport(s.transport))
        put("tls", encodeTls(s.tls))
        if (s.subscriptionId != null) put("subscriptionId", s.subscriptionId)
        put("favorite", s.favorite)
        put("createdAt", s.createdAt)
    }

    private fun decodeServer(o: JSONObject): ServerNode {
        val port = o.optInt("port", 443).coerceIn(1, 65535)
        return ServerNode(
            id = o.optString("id", "").ifBlank { newId() },
            name = o.optString("name", "Server").trim().ifEmpty { "Server" },
            server = o.getString("server").trim(),
            port = port,
            protocol = decodeProtocol(o.getJSONObject("protocol")),
            transport = o.optJSONObject("transport")?.let { decodeTransport(it) } ?: TransportConfig.Tcp,
            tls = o.optJSONObject("tls")?.let { decodeTls(it) } ?: TlsConfig(),
            subscriptionId = o.optString("subscriptionId", "").takeIf { it.isNotBlank() && it != "null" },
            favorite = o.optBoolean("favorite", false),
            createdAt = o.optLong("createdAt", nowMs()),
        )
    }

    private fun encodeProtocol(p: ProtocolConfig): JSONObject = JSONObject().apply {
        when (p) {
            is ProtocolConfig.Vless -> {
                put("type", "vless")
                put("uuid", p.uuid)
                if (!p.flow.isNullOrBlank()) put("flow", p.flow)
                if (!p.packetEncoding.isNullOrBlank()) put("packetEncoding", p.packetEncoding)
            }
            is ProtocolConfig.Vmess -> {
                put("type", "vmess")
                put("uuid", p.uuid)
                put("alterId", p.alterId)
                put("security", p.security)
            }
            is ProtocolConfig.Trojan -> {
                put("type", "trojan")
                put("password", p.password)
            }
            is ProtocolConfig.Shadowsocks -> {
                put("type", "shadowsocks")
                put("method", p.method)
                put("password", p.password)
                put("udpOverTcp", p.udpOverTcp)
            }
            is ProtocolConfig.Hysteria2 -> {
                put("type", "hysteria2")
                put("password", p.password)
                if (!p.obfsType.isNullOrBlank()) put("obfsType", p.obfsType)
                if (!p.obfsPassword.isNullOrBlank()) put("obfsPassword", p.obfsPassword)
                if (p.upMbps != null) put("upMbps", p.upMbps)
                if (p.downMbps != null) put("downMbps", p.downMbps)
            }
            is ProtocolConfig.Tuic -> {
                put("type", "tuic")
                put("uuid", p.uuid)
                put("password", p.password)
                if (!p.congestionControl.isNullOrBlank()) put("congestionControl", p.congestionControl)
                if (!p.udpRelayMode.isNullOrBlank()) put("udpRelayMode", p.udpRelayMode)
            }
            is ProtocolConfig.WireGuard -> {
                put("type", "wireguard")
                put("privateKey", p.privateKey)
                put("peerPublicKey", p.peerPublicKey)
                if (!p.preSharedKey.isNullOrBlank()) put("preSharedKey", p.preSharedKey)
                put("localAddresses", JSONArray(p.localAddresses))
                if (p.reserved != null) put("reserved", JSONArray(p.reserved))
                if (p.mtu != null) put("mtu", p.mtu)
            }
        }
    }

    private fun decodeProtocol(o: JSONObject): ProtocolConfig = when (o.getString("type").lowercase()) {
        "vless" -> ProtocolConfig.Vless(
            uuid = o.getString("uuid"),
            flow = o.optNonBlank("flow"),
            packetEncoding = o.optNonBlank("packetEncoding") ?: o.optNonBlank("packet_encoding"),
        )
        "vmess" -> ProtocolConfig.Vmess(
            uuid = o.getString("uuid"),
            alterId = o.optInt("alterId", o.optInt("alter_id", 0)),
            security = o.optNonBlank("security") ?: "auto",
        )
        "trojan" -> ProtocolConfig.Trojan(password = o.getString("password"))
        "shadowsocks" -> ProtocolConfig.Shadowsocks(
            method = o.getString("method"),
            password = o.getString("password"),
            udpOverTcp = o.optBoolean("udpOverTcp", o.optBoolean("udp_over_tcp", false)),
        )
        "hysteria2" -> ProtocolConfig.Hysteria2(
            password = o.getString("password"),
            obfsType = o.optNonBlank("obfsType") ?: o.optNonBlank("obfs_type"),
            obfsPassword = o.optNonBlank("obfsPassword") ?: o.optNonBlank("obfs_password"),
            upMbps = o.optNullableInt("upMbps", "up_mbps"),
            downMbps = o.optNullableInt("downMbps", "down_mbps"),
        )
        "tuic" -> ProtocolConfig.Tuic(
            uuid = o.getString("uuid"),
            password = o.optString("password", ""),
            congestionControl = o.optNonBlank("congestionControl") ?: o.optNonBlank("congestion_control"),
            udpRelayMode = o.optNonBlank("udpRelayMode") ?: o.optNonBlank("udp_relay_mode"),
        )
        "wireguard" -> ProtocolConfig.WireGuard(
            privateKey = o.optNonBlank("privateKey") ?: o.getString("private_key"),
            peerPublicKey = o.optNonBlank("peerPublicKey") ?: o.getString("peer_public_key"),
            preSharedKey = o.optNonBlank("preSharedKey") ?: o.optNonBlank("pre_shared_key"),
            localAddresses = jsonStringList(o.optJSONArray("localAddresses") ?: o.optJSONArray("local_addresses"))
                .ifEmpty { listOf("172.16.0.2/32") },
            reserved = o.optJSONArray("reserved")?.let { a -> (0 until a.length()).map { a.getInt(it) } },
            mtu = o.optNullableInt("mtu", "mtu"),
        )
        else -> throw IllegalArgumentException("Unsupported protocol: ${o.optString("type")}")
    }

    private fun encodeTransport(t: TransportConfig): JSONObject = JSONObject().apply {
        when (t) {
            TransportConfig.Tcp -> put("type", "tcp")
            is TransportConfig.Ws -> {
                put("type", "ws")
                put("path", t.path)
                if (!t.host.isNullOrBlank()) put("host", t.host)
                if (t.headers.isNotEmpty()) put("headers", JSONObject(t.headers))
                if (t.maxEarlyData != null) put("maxEarlyData", t.maxEarlyData)
                if (!t.earlyDataHeaderName.isNullOrBlank()) put("earlyDataHeaderName", t.earlyDataHeaderName)
            }
            is TransportConfig.Grpc -> {
                put("type", "grpc")
                put("serviceName", t.serviceName)
            }
            is TransportConfig.HttpUpgrade -> {
                put("type", "http_upgrade")
                put("path", t.path)
                if (!t.host.isNullOrBlank()) put("host", t.host)
                if (t.headers.isNotEmpty()) put("headers", JSONObject(t.headers))
            }
            is TransportConfig.Http -> {
                put("type", "http")
                put("host", JSONArray(t.host))
                put("path", t.path)
                if (!t.method.isNullOrBlank()) put("method", t.method)
            }
            is TransportConfig.Xhttp -> {
                put("type", "xhttp")
                put("path", t.path)
                if (!t.host.isNullOrBlank()) put("host", t.host)
                if (!t.mode.isNullOrBlank()) put("mode", t.mode)
            }
        }
    }

    private fun decodeTransport(o: JSONObject): TransportConfig = when (o.optString("type", "tcp").lowercase()) {
        "ws" -> TransportConfig.Ws(
            path = o.optString("path", "/").ifBlank { "/" },
            host = o.optNonBlank("host"),
            headers = jsonStringMap(o.optJSONObject("headers")),
            maxEarlyData = o.optNullableInt("maxEarlyData", "max_early_data"),
            earlyDataHeaderName = o.optNonBlank("earlyDataHeaderName") ?: o.optNonBlank("early_data_header_name"),
        )
        "grpc" -> TransportConfig.Grpc(
            serviceName = o.optNonBlank("serviceName") ?: o.optString("service_name", ""),
        )
        "http_upgrade", "httpupgrade" -> TransportConfig.HttpUpgrade(
            path = o.optString("path", "/").ifBlank { "/" },
            host = o.optNonBlank("host"),
            headers = jsonStringMap(o.optJSONObject("headers")),
        )
        "http" -> TransportConfig.Http(
            host = jsonStringList(o.optJSONArray("host")),
            path = o.optString("path", "/").ifBlank { "/" },
            method = o.optNonBlank("method"),
        )
        "xhttp" -> TransportConfig.Xhttp(
            path = o.optString("path", "/").ifBlank { "/" },
            host = o.optNonBlank("host"),
            mode = o.optNonBlank("mode"),
        )
        else -> TransportConfig.Tcp
    }

    private fun encodeTls(t: TlsConfig): JSONObject = JSONObject().apply {
        put("enabled", t.enabled)
        if (!t.serverName.isNullOrBlank()) put("serverName", t.serverName)
        put("insecure", t.insecure)
        if (t.alpn.isNotEmpty()) put("alpn", JSONArray(t.alpn))
        if (!t.fingerprint.isNullOrBlank()) put("fingerprint", t.fingerprint)
        t.reality?.let { r ->
            put("reality", JSONObject().apply {
                put("publicKey", r.publicKey)
                if (!r.shortId.isNullOrBlank()) put("shortId", r.shortId)
            })
        }
        put("fragment", t.fragment)
    }

    private fun decodeTls(o: JSONObject): TlsConfig {
        val reality = o.optJSONObject("reality")?.let { r ->
            val pk = r.optNonBlank("publicKey") ?: r.optNonBlank("public_key")
            if (pk != null) RealityConfig(pk, r.optNonBlank("shortId") ?: r.optNonBlank("short_id")) else null
        }
        return TlsConfig(
            enabled = o.optBoolean("enabled", false),
            serverName = o.optNonBlank("serverName") ?: o.optNonBlank("server_name"),
            insecure = o.optBoolean("insecure", false),
            alpn = jsonStringList(o.optJSONArray("alpn")),
            fingerprint = o.optNonBlank("fingerprint"),
            reality = reality,
            fragment = o.optBoolean("fragment", false),
        )
    }

    private fun encodeSub(s: Subscription): JSONObject = JSONObject().apply {
        put("id", s.id)
        put("name", s.name)
        put("url", s.url)
        s.updatedAt?.let { put("updatedAt", it) }
        s.upload?.let { put("upload", it) }
        s.download?.let { put("download", it) }
        s.total?.let { put("total", it) }
        s.expire?.let { put("expire", it) }
        put("infoNotices", JSONArray(s.infoNotices))
    }

    private fun decodeSub(o: JSONObject): Subscription = Subscription(
        id = o.optString("id", "").ifBlank { newId() },
        name = o.optString("name", "Subscription").ifBlank { "Subscription" },
        url = o.getString("url").trim(),
        updatedAt = o.optNullableLong("updatedAt"),
        upload = o.optNullableLong("upload"),
        download = o.optNullableLong("download"),
        total = o.optNullableLong("total"),
        expire = o.optNullableLong("expire"),
        infoNotices = jsonStringList(o.optJSONArray("infoNotices")),
    )

    private fun encodeRule(r: RoutingRule): JSONObject = JSONObject().apply {
        put("id", r.id)
        put("kind", r.kind.wire)
        put("value", r.value)
        put("action", r.action.wire)
        put("enabled", r.enabled)
    }

    private fun decodeRule(o: JSONObject): RoutingRule = RoutingRule(
        id = o.optString("id", "").ifBlank { newId() },
        kind = RuleKind.fromWire(o.optString("kind")),
        value = o.getString("value").trim().lowercase(),
        action = RuleAction.fromWire(o.optString("action")),
        enabled = o.optBoolean("enabled", true),
    )

    private fun encodeSettings(s: AppSettings): JSONObject = JSONObject().apply {
        put("language", s.language.wire)
        put("darkMode", s.darkMode)
        put("routingMode", s.routingMode.wire)
        put("rulePriority", s.rulePriority.wire)
        put("directDns", s.directDns)
        put("proxyDns", s.proxyDns)
        put("proxyDnsProtocol", s.proxyDnsProtocol.wire)
        put("dnsPrivate", s.dnsPrivate)
        put("geoipUrl", s.geoipUrl)
        put("geositeUrl", s.geositeUrl)
        put("autoUpdateDatasets", s.autoUpdateDatasets)
        put("logLevel", s.logLevel)
        put("mtu", s.mtu)
        put("blockIpv6Leaks", s.blockIpv6Leaks)
        put("tlsFragmentDefault", s.tlsFragmentDefault)
        put("autoSelectFastest", s.autoSelectFastest)
        put("autoRefreshOnStartup", s.autoRefreshOnStartup)
        put("autoConnectOnBoot", s.autoConnectOnBoot)
        put("pingMode", s.pingMode.wire)
        put("pingTestUrl", s.pingTestUrl)
        put("enabledPacks", JSONArray(s.enabledPacks))
        put("appSplitMode", s.appSplitMode.wire)
        put("splitTunnelApps", JSONArray(s.splitTunnelApps))
        put("excludedApps", JSONArray(s.excludedApps))
        put("lanShare", s.lanShare)
        put("lanPort", s.lanPort)
        put("lanAuth", s.lanAuth)
        put("lanUser", s.lanUser)
        put("lanPassword", s.lanPassword)
    }

    private fun decodeSettings(o: JSONObject): AppSettings {
        val rawPacks = o.optJSONArray("enabledPacks")
        val packs = if (rawPacks != null) jsonStringList(rawPacks) else listOf("iran_apps")
        // Filter out Windows .exe names if restored from a Windows .lsbackup!
        val splitApps = jsonStringList(o.optJSONArray("splitTunnelApps"))
            .filter { !it.endsWith(".exe", ignoreCase = true) && it.contains('.') }
        val excludedApps = jsonStringList(o.optJSONArray("excludedApps"))
            .filter { !it.endsWith(".exe", ignoreCase = true) && it.contains('.') }
        return AppSettings(
            language = Language.fromWire(o.optString("language", "en")),
            darkMode = o.optBoolean("darkMode", true),
            routingMode = RoutingMode.fromWire(o.optString("routingMode", "smart")),
            rulePriority = RulePriority.fromWire(o.optString("rulePriority", "after_iran")),
            directDns = o.optNonBlank("directDns") ?: AUTO_DNS,
            proxyDns = o.optNonBlank("proxyDns") ?: "1.1.1.1",
            proxyDnsProtocol = DnsProtocol.fromWire(o.optString("proxyDnsProtocol", "tls")),
            dnsPrivate = o.optBoolean("dnsPrivate", true),
            geoipUrl = o.optNonBlank("geoipUrl") ?: DEFAULT_GEOIP_URL,
            geositeUrl = o.optNonBlank("geositeUrl") ?: DEFAULT_GEOSITE_URL,
            autoUpdateDatasets = o.optBoolean("autoUpdateDatasets", true),
            logLevel = o.optNonBlank("logLevel") ?: "warn",
            mtu = o.optInt("mtu", 1400).coerceIn(1280, 1500),
            blockIpv6Leaks = o.optBoolean("blockIpv6Leaks", true),
            tlsFragmentDefault = o.optBoolean("tlsFragmentDefault", false),
            autoSelectFastest = o.optBoolean("autoSelectFastest", false),
            autoRefreshOnStartup = o.optBoolean("autoRefreshOnStartup", true),
            autoConnectOnBoot = o.optBoolean("autoConnectOnBoot", false),
            pingMode = PingMode.fromWire(o.optString("pingMode", "real_delay")),
            pingTestUrl = o.optNonBlank("pingTestUrl") ?: DEFAULT_PING_URL,
            enabledPacks = packs,
            appSplitMode = AppSplitMode.fromWire(o.optString("appSplitMode", "all_apps")),
            splitTunnelApps = splitApps,
            excludedApps = excludedApps,
            lanShare = o.optBoolean("lanShare", false),
            lanPort = o.optInt("lanPort", 10809).coerceIn(1024, 65535),
            lanAuth = o.optBoolean("lanAuth", true),
            lanUser = o.optNonBlank("lanUser") ?: "loneshield",
            lanPassword = o.optString("lanPassword", ""),
        )
    }

    private fun JSONObject.optNonBlank(key: String): String? {
        if (!has(key) || isNull(key)) return null
        return optString(key, "").trim().takeIf { it.isNotEmpty() && it != "null" }
    }

    private fun JSONObject.optNullableInt(k1: String, k2: String): Int? = when {
        has(k1) && !isNull(k1) -> optInt(k1)
        has(k2) && !isNull(k2) -> optInt(k2)
        else -> null
    }

    private fun JSONObject.optNullableLong(key: String): Long? =
        if (has(key) && !isNull(key)) optLong(key) else null

    private fun jsonStringList(arr: JSONArray?): List<String> {
        if (arr == null) return emptyList()
        val out = ArrayList<String>(arr.length())
        for (i in 0 until arr.length()) {
            val s = arr.optString(i, "").trim()
            if (s.isNotEmpty()) out.add(s)
        }
        return out
    }

    private fun jsonStringMap(obj: JSONObject?): Map<String, String> {
        if (obj == null) return emptyMap()
        val out = LinkedHashMap<String, String>()
        val keys = obj.keys()
        while (keys.hasNext()) {
            val k = keys.next()
            out[k] = obj.optString(k, "")
        }
        return out
    }
}
