package com.loneshield.android.parser

import com.loneshield.android.model.ProtocolConfig
import com.loneshield.android.model.RealityConfig
import com.loneshield.android.model.ServerNode
import com.loneshield.android.model.TlsConfig
import com.loneshield.android.model.TransportConfig
import org.json.JSONArray
import org.json.JSONObject
import org.yaml.snakeyaml.LoaderOptions
import org.yaml.snakeyaml.Yaml
import org.yaml.snakeyaml.constructor.SafeConstructor

data class ParsedImport(
    val servers: List<ServerNode>,
    val notices: List<String>,
)

/**
 * Unified multi-format importer: plain/Base64 URI lists, Clash/Mihomo YAML (`SafeConstructor`),
 * and V2Ray/Xray JSON, preserving subscription version/quota placeholder notices!
 */
object ImportParser {

    fun parseText(text: String, subscriptionId: String? = null): ParsedImport {
        val trimmed = text.trim()
        if (trimmed.isEmpty()) return ParsedImport(emptyList(), emptyList())

        // 1. Try JSON (V2Ray / Xray / sing-box outbound array or object)
        if (trimmed.startsWith("{") || trimmed.startsWith("[")) {
            val jsonRes = parseV2RayJson(trimmed, subscriptionId)
            if (jsonRes.servers.isNotEmpty() || jsonRes.notices.isNotEmpty()) return jsonRes
        }

        // 2. Try Clash / Mihomo YAML if `proxies:` key is present
        if (trimmed.contains("proxies:")) {
            val yamlRes = parseClashYaml(trimmed, subscriptionId)
            if (yamlRes.servers.isNotEmpty() || yamlRes.notices.isNotEmpty()) return yamlRes
        }

        // 3. Try direct URI lines first
        val direct = parseUriLines(trimmed, subscriptionId)
        if (direct.servers.isNotEmpty() || direct.notices.isNotEmpty()) return direct

        // 4. Try Base64-encoded URI list
        val decoded = UriParser.decodeBase64Flexible(trimmed)
        if (decoded != null) {
            val fromB64 = parseUriLines(decoded, subscriptionId)
            if (fromB64.servers.isNotEmpty() || fromB64.notices.isNotEmpty()) return fromB64
            if (decoded.contains("proxies:")) return parseClashYaml(decoded, subscriptionId)
        }

        return ParsedImport(emptyList(), emptyList())
    }

    private fun parseUriLines(text: String, subId: String?): ParsedImport {
        val servers = mutableListOf<ServerNode>()
        val notices = LinkedHashSet<String>()
        for (rawLine in text.lineSequence()) {
            val line = rawLine.trim()
            if (line.isEmpty() || line.startsWith("#")) continue
            val notice = UriParser.extractPlaceholderNotice(line)
            if (notice != null) {
                notices.add(notice)
                continue
            }
            UriParser.parseUri(line, subId)?.let { servers.add(it) }
        }
        return ParsedImport(servers, notices.toList())
    }

    @Suppress("UNCHECKED_CAST")
    private fun parseClashYaml(text: String, subId: String?): ParsedImport {
        val servers = mutableListOf<ServerNode>()
        val notices = LinkedHashSet<String>()
        val loaderOpts = LoaderOptions().apply {
            codePointLimit = 5 * 1024 * 1024
            maxAliasesForCollections = 50
        }
        val root = runCatching { Yaml(SafeConstructor(loaderOpts)).load<Any>(text) as? Map<String, Any?> }
            .getOrNull() ?: return ParsedImport(emptyList(), emptyList())
        val proxies = root["proxies"] as? List<*> ?: return ParsedImport(emptyList(), emptyList())

        for (item in proxies) {
            val m = item as? Map<String, Any?> ?: continue
            val type = m["type"]?.toString()?.lowercase() ?: continue
            val name = m["name"]?.toString()?.trim().orEmpty().ifEmpty { "Proxy" }
            val server = m["server"]?.toString()?.trim().orEmpty()
            val port = m["port"]?.toString()?.toIntOrNull() ?: 443
            if (UriParser.isPlaceholderNode(server, port)) {
                if (name.isNotBlank()) notices.add(name)
                continue
            }
            val tlsEnabled = m["tls"] == true || type in setOf("trojan", "hysteria2", "tuic")
            val sni = (m["servername"] ?: m["sni"])?.toString()?.takeIf { it.isNotBlank() }
            val insecure = m["skip-cert-verify"] == true
            val fp = m["client-fingerprint"]?.toString()?.takeIf { it.isNotBlank() }
            val realityMap = m["reality-opts"] as? Map<String, Any?>
            val reality = realityMap?.get("public-key")?.toString()?.takeIf { it.isNotBlank() }?.let {
                RealityConfig(it, realityMap["short-id"]?.toString()?.takeIf { s -> s.isNotBlank() })
            }
            val alpn = (m["alpn"] as? List<*>)?.mapNotNull { it?.toString()?.trim()?.takeIf(String::isNotEmpty) } ?: emptyList()
            val tls = TlsConfig(enabled = tlsEnabled || reality != null, serverName = sni, insecure = insecure, alpn = alpn, fingerprint = fp, reality = reality)
            val net = m["network"]?.toString()?.lowercase() ?: "tcp"
            val transport = when (net) {
                "ws" -> {
                    val wsOpts = m["ws-opts"] as? Map<String, Any?>
                    val hdrs = (wsOpts?.get("headers") as? Map<*, *>)?.entries
                        ?.associate { it.key.toString() to it.value.toString() } ?: emptyMap()
                    TransportConfig.Ws(
                        path = wsOpts?.get("path")?.toString()?.ifBlank { "/" } ?: "/",
                        host = hdrs["Host"] ?: hdrs["host"],
                        headers = hdrs,
                    )
                }
                "grpc" -> {
                    val gOpts = m["grpc-opts"] as? Map<String, Any?>
                    TransportConfig.Grpc(gOpts?.get("grpc-service-name")?.toString().orEmpty())
                }
                "httpupgrade" -> {
                    val wsOpts = m["ws-opts"] as? Map<String, Any?>
                    val hdrs = (wsOpts?.get("headers") as? Map<*, *>)?.entries
                        ?.associate { it.key.toString() to it.value.toString() } ?: emptyMap()
                    TransportConfig.HttpUpgrade(
                        path = wsOpts?.get("path")?.toString()?.ifBlank { "/" } ?: "/",
                        host = hdrs["Host"] ?: hdrs["host"],
                    )
                }
                else -> TransportConfig.Tcp
            }
            val proto: ProtocolConfig = when (type) {
                "vless" -> ProtocolConfig.Vless(
                    uuid = m["uuid"]?.toString().orEmpty(),
                    flow = m["flow"]?.toString()?.takeIf { it.isNotBlank() },
                )
                "vmess" -> ProtocolConfig.Vmess(
                    uuid = m["uuid"]?.toString().orEmpty(),
                    alterId = m["alterId"]?.toString()?.toIntOrNull() ?: 0,
                    security = m["cipher"]?.toString()?.ifBlank { "auto" } ?: "auto",
                )
                "trojan" -> ProtocolConfig.Trojan(password = m["password"]?.toString().orEmpty())
                "ss" -> ProtocolConfig.Shadowsocks(
                    method = m["cipher"]?.toString().orEmpty(),
                    password = m["password"]?.toString().orEmpty(),
                    udpOverTcp = m["udp-over-tcp"] == true,
                )
                "hysteria2" -> ProtocolConfig.Hysteria2(
                    password = m["password"]?.toString().orEmpty(),
                    obfsType = m["obfs"]?.toString()?.takeIf { it.isNotBlank() },
                    obfsPassword = m["obfs-password"]?.toString()?.takeIf { it.isNotBlank() },
                )
                "tuic" -> ProtocolConfig.Tuic(
                    uuid = m["uuid"]?.toString().orEmpty(),
                    password = m["password"]?.toString().orEmpty(),
                    congestionControl = m["congestion-controller"]?.toString(),
                    udpRelayMode = m["udp-relay-mode"]?.toString(),
                )
                "wireguard" -> ProtocolConfig.WireGuard(
                    privateKey = m["private-key"]?.toString().orEmpty(),
                    peerPublicKey = m["public-key"]?.toString().orEmpty(),
                    localAddresses = listOfNotNull(m["ip"]?.toString()?.let { if (it.contains('/')) it else "$it/32" })
                        .ifEmpty { listOf("172.16.0.2/32") },
                    mtu = m["mtu"]?.toString()?.toIntOrNull(),
                )
                else -> continue
            }
            servers.add(
                ServerNode(
                    name = name,
                    server = server,
                    port = port,
                    protocol = proto,
                    transport = transport,
                    tls = tls,
                    subscriptionId = subId,
                ),
            )
        }
        return ParsedImport(servers, notices.toList())
    }

    private fun parseV2RayJson(text: String, subId: String?): ParsedImport {
        val servers = mutableListOf<ServerNode>()
        val notices = LinkedHashSet<String>()
        val configs = mutableListOf<JSONObject>()
        runCatching {
            if (text.startsWith("[")) {
                val arr = JSONArray(text)
                for (i in 0 until arr.length()) arr.optJSONObject(i)?.let { configs.add(it) }
            } else {
                configs.add(JSONObject(text))
            }
        }
        for (cfg in configs) {
            val remarks = cfg.optString("remarks", "").trim()
            val outbounds = cfg.optJSONArray("outbounds") ?: continue
            for (i in 0 until outbounds.length()) {
                val ob = outbounds.optJSONObject(i) ?: continue
                val protocol = ob.optString("protocol", "").lowercase()
                if (protocol !in setOf("vless", "vmess", "trojan", "shadowsocks")) continue
                val settings = ob.optJSONObject("settings") ?: continue
                val stream = ob.optJSONObject("streamSettings")
                val name = remarks.ifBlank { ob.optString("tag", "Server") }
                val (host, port, protoCfg) = when (protocol) {
                    "vless", "vmess" -> {
                        val vnext = settings.optJSONArray("vnext")?.optJSONObject(0) ?: continue
                        val user = vnext.optJSONArray("users")?.optJSONObject(0) ?: continue
                        val h = vnext.optString("address", "").trim()
                        val p = vnext.optInt("port", 443)
                        val pc = if (protocol == "vless") {
                            ProtocolConfig.Vless(user.optString("id"), user.optString("flow").takeIf { it.isNotBlank() })
                        } else {
                            ProtocolConfig.Vmess(user.optString("id"), user.optInt("alterId", 0), user.optString("security", "auto"))
                        }
                        Triple(h, p, pc)
                    }
                    "trojan", "shadowsocks" -> {
                        val srv = settings.optJSONArray("servers")?.optJSONObject(0) ?: continue
                        val h = srv.optString("address", "").trim()
                        val p = srv.optInt("port", 443)
                        val pc = if (protocol == "trojan") {
                            ProtocolConfig.Trojan(srv.optString("password"))
                        } else {
                            ProtocolConfig.Shadowsocks(srv.optString("method"), srv.optString("password"))
                        }
                        Triple(h, p, pc)
                    }
                    else -> continue
                }
                if (UriParser.isPlaceholderNode(host, port)) {
                    if (name.isNotBlank()) notices.add(name)
                    continue
                }
                val sec = stream?.optString("security", "none")?.lowercase() ?: "none"
                val tlsObj = stream?.optJSONObject("tlsSettings")
                val realObj = stream?.optJSONObject("realitySettings")
                val reality = if (sec == "reality" && realObj != null) {
                    val pbk = realObj.optString("publicKey", "")
                    if (pbk.isNotBlank()) RealityConfig(pbk, realObj.optString("shortId").takeIf { it.isNotBlank() }) else null
                } else null
                val tls = TlsConfig(
                    enabled = sec == "tls" || sec == "reality",
                    serverName = (realObj?.optString("serverName") ?: tlsObj?.optString("serverName"))?.takeIf { it.isNotBlank() },
                    insecure = tlsObj?.optBoolean("allowInsecure", false) == true,
                    fingerprint = (realObj?.optString("fingerprint") ?: tlsObj?.optString("fingerprint"))?.takeIf { it.isNotBlank() },
                    reality = reality,
                )
                val net = stream?.optString("network", "tcp")?.lowercase() ?: "tcp"
                val transport = when (net) {
                    "ws" -> {
                        val ws = stream?.optJSONObject("wsSettings")
                        val hostHdr = ws?.optJSONObject("headers")?.optString("Host")?.takeIf { it.isNotBlank() }
                        TransportConfig.Ws(ws?.optString("path", "/") ?: "/", hostHdr)
                    }
                    "grpc" -> TransportConfig.Grpc(stream?.optJSONObject("grpcSettings")?.optString("serviceName", "") ?: "")
                    "httpupgrade" -> {
                        val hu = stream?.optJSONObject("httpupgradeSettings")
                        TransportConfig.HttpUpgrade(hu?.optString("path", "/") ?: "/", hu?.optString("host")?.takeIf { it.isNotBlank() })
                    }
                    else -> TransportConfig.Tcp
                }
                servers.add(ServerNode(name = name, server = host, port = port, protocol = protoCfg, transport = transport, tls = tls, subscriptionId = subId))
            }
        }
        return ParsedImport(servers, notices.toList())
    }
}
