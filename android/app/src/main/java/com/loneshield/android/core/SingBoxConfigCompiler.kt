package com.loneshield.android.core

import com.loneshield.android.model.AUTO_DNS
import com.loneshield.android.model.AppSettings
import com.loneshield.android.model.DnsProtocol
import com.loneshield.android.model.FALLBACK_DIRECT_DNS
import com.loneshield.android.model.ProtocolConfig
import com.loneshield.android.model.RoutingMode
import com.loneshield.android.model.RoutingRule
import com.loneshield.android.model.RuleAction
import com.loneshield.android.model.RuleKind
import com.loneshield.android.model.RulePriority
import com.loneshield.android.model.ServerNode
import com.loneshield.android.model.TransportConfig
import org.json.JSONArray
import org.json.JSONObject

/**
 * Pure sing-box 1.14.8 JSON config compiler optimized specifically for low-RAM Android `libbox`.
 * - Uses `gvisor` TUN stack + `cache_file` + zero `find_process` overhead (Android split
 *   tunneling is enforced natively at kernel VpnService level via `addAllowedApplication` /
 *   `addDisallowedApplication`!).
 * - Supports all 7 protocols, Smart Iran Routing (`geoip-ir.srs` & `geosite-ir.srs`), all 5 packs,
 *   anti-DNS-poisoning split DNS, IPv6 leak blocking, `urltest` auto-fastest, internal `probe-in`
 *   for exact Real Delay measurement, and optional Hotspot/LAN proxy sharing.
 */
object SingBoxConfigCompiler {
    const val OUTBOUND_DIRECT = "direct"
    const val OUTBOUND_PROXY = "proxy"
    const val INBOUND_PROBE = "probe-in"
    const val PROBE_AUTH_USER = "probe"
    private const val DNS_DIRECT = "dns-direct"
    private const val DNS_PROXY = "dns-proxy"
    private const val MAX_URLTEST_NODES = 32

    data class CompileInput(
        val node: ServerNode?,
        val allNodes: List<ServerNode>,
        val settings: AppSettings,
        val rules: List<RoutingRule>,
        val geoipPath: String?,
        val geositePath: String?,
        val directDns: String,
        val probePort: Int,
        val probeSecret: String,
        val includePackages: List<String> = emptyList(),
        val excludePackages: List<String> = emptyList(),
    )

    fun validateNode(node: ServerNode): String? {
        if (node.server.isBlank() || node.port !in 1..65535) return "Invalid server host or port"
        if (node.transport is TransportConfig.Xhttp) {
            return "XHTTP transport is not supported by sing-box 1.14"
        }
        when (val p = node.protocol) {
            is ProtocolConfig.Vless -> if (p.uuid.isBlank()) return "VLESS UUID missing"
            is ProtocolConfig.Vmess -> if (p.uuid.isBlank()) return "VMess UUID missing"
            is ProtocolConfig.Trojan -> if (p.password.isBlank()) return "Trojan password missing"
            is ProtocolConfig.Shadowsocks -> if (p.method.isBlank() || p.password.isBlank()) return "Shadowsocks credentials missing"
            is ProtocolConfig.Hysteria2 -> if (p.password.isBlank()) return "Hysteria2 password missing"
            is ProtocolConfig.Tuic -> if (p.uuid.isBlank()) return "TUIC UUID missing"
            is ProtocolConfig.WireGuard -> if (p.privateKey.isBlank() || p.peerPublicKey.isBlank()) return "WireGuard keys missing"
        }
        return null
    }

    fun compile(input: CompileInput): JSONObject {
        val settings = input.settings
        val validNodes = input.allNodes.filter { validateNode(it) == null }
        val autoUrltest = settings.autoSelectFastest && validNodes.size >= 2

        val outbounds = JSONArray()
        val endpoints = JSONArray()
        outbounds.put(JSONObject().put("type", "direct").put("tag", OUTBOUND_DIRECT))

        val usedNodes = mutableListOf<ServerNode>()
        if (autoUrltest) {
            val tags = JSONArray()
            for ((idx, n) in validNodes.take(MAX_URLTEST_NODES).withIndex()) {
                val tag = "srv-$idx"
                emitNode(n, tag, settings.tlsFragmentDefault, outbounds, endpoints)
                tags.put(tag)
                usedNodes.add(n)
            }
            outbounds.put(JSONObject().apply {
                put("type", "urltest")
                put("tag", OUTBOUND_PROXY)
                put("outbounds", tags)
                put("url", settings.pingTestUrl.ifBlank { "http://cp.cloudflare.com/generate_204" })
                put("interval", "3m")
                put("tolerance", 60)
            })
        } else {
            val single = input.node ?: validNodes.firstOrNull()
                ?: throw IllegalArgumentException("No valid server selected")
            validateNode(single)?.let { throw IllegalArgumentException(it) }
            emitNode(single, OUTBOUND_PROXY, settings.tlsFragmentDefault, outbounds, endpoints)
            usedNodes.add(single)
        }

        // Inbounds: Android TUN + internal probe-in + optional Hotspot LAN mixed-in
        val inbounds = JSONArray()
        val tunAddr = JSONArray().put("172.19.0.1/30")
        if (settings.blockIpv6Leaks) tunAddr.put("fdfe:dcba:9876::1/126")
        inbounds.put(JSONObject().apply {
            put("type", "tun")
            put("tag", "tun-in")
            put("address", tunAddr)
            put("mtu", settings.mtu.coerceIn(1280, 1500))
            put("auto_route", true)
            put("strict_route", true)
            put("stack", "gvisor")
            if (input.includePackages.isNotEmpty()) {
                put("include_package", JSONArray(input.includePackages))
            } else if (input.excludePackages.isNotEmpty()) {
                put("exclude_package", JSONArray(input.excludePackages))
            }
        })
        inbounds.put(JSONObject().apply {
            put("type", "mixed")
            put("tag", INBOUND_PROBE)
            put("listen", "127.0.0.1")
            put("listen_port", input.probePort)
            put("users", JSONArray().put(JSONObject().put("username", PROBE_AUTH_USER).put("password", input.probeSecret)))
        })
        if (settings.lanShare) {
            inbounds.put(JSONObject().apply {
                put("type", "mixed")
                put("tag", "lan-in")
                put("listen", "0.0.0.0")
                put("listen_port", settings.lanPort.coerceIn(1024, 65535))
                if (settings.lanAuth && settings.lanPassword.isNotBlank()) {
                    put("users", JSONArray().put(JSONObject().put("username", settings.lanUser.ifBlank { "loneshield" }).put("password", settings.lanPassword)))
                }
            })
        }

        // Expand built-in packs + user custom rules
        val effectiveRules = mutableListOf<RoutingRule>()
        effectiveRules.addAll(input.rules.filter { it.enabled && it.kind != RuleKind.PROCESS_NAME })
        if (settings.routingMode == RoutingMode.SMART) {
            for (packId in settings.enabledPacks) {
                val pack = RulePacks.byId(packId) ?: continue
                for (suf in pack.suffixes) {
                    effectiveRules.add(RoutingRule(kind = RuleKind.DOMAIN_SUFFIX, value = suf, action = pack.action, enabled = true))
                }
            }
        }

        val dnsStrategy = if (settings.blockIpv6Leaks) "ipv4_only" else "prefer_ipv4"
        val directDnsIp = input.directDns.trim().takeIf { it.isNotEmpty() && !it.equals(AUTO_DNS, true) }
            ?: FALLBACK_DIRECT_DNS

        val dnsServers = JSONArray().apply {
            // Proxy DNS (anti-poisoning DoT / DoH / UDP detoured through proxy)
            put(buildProxyDnsServer(settings.proxyDns, settings.proxyDnsProtocol))
            // Direct DNS (platform local or configured ISP IP)
            if (settings.directDns.equals(AUTO_DNS, true)) {
                put(JSONObject().put("tag", DNS_DIRECT).put("type", "local"))
            } else {
                put(JSONObject().put("tag", DNS_DIRECT).put("type", "udp").put("server", directDnsIp))
            }
        }

        val dnsRules = JSONArray()
        // Bootstrap relay hostnames via direct DNS so proxy can dial cleanly
        val relayDomains = usedNodes.map { it.server.trim().lowercase() }
            .filter { it.isNotEmpty() && !isIpLiteral(it) }.distinct()
        if (relayDomains.isNotEmpty()) {
            dnsRules.put(JSONObject().put("domain", JSONArray(relayDomains)).put("action", "route").put("server", DNS_DIRECT))
        }
        // Probe inbound always resolves through proxy DNS
        dnsRules.put(JSONObject().put("inbound", JSONArray().put(INBOUND_PROBE)).put("action", "route").put("server", DNS_PROXY))

        val ruleSets = JSONArray()
        val hasDatasets = !input.geoipPath.isNullOrBlank() && !input.geositePath.isNullOrBlank()
        if (settings.routingMode == RoutingMode.SMART) {
            if (hasDatasets) {
                ruleSets.put(JSONObject().apply {
                    put("tag", "geosite-ir")
                    put("type", "local")
                    put("format", "binary")
                    put("path", input.geositePath)
                })
                ruleSets.put(JSONObject().apply {
                    put("tag", "geoip-ir")
                    put("type", "local")
                    put("format", "binary")
                    put("path", input.geoipPath)
                })
            }
            val directSuffixes = effectiveRules.filter { it.action == RuleAction.DIRECT && it.kind == RuleKind.DOMAIN_SUFFIX }.map { it.value }.distinct()
            val directDomains = effectiveRules.filter { it.action == RuleAction.DIRECT && it.kind == RuleKind.DOMAIN }.map { it.value }.distinct()
            if (directDomains.isNotEmpty()) {
                dnsRules.put(JSONObject().put("domain", JSONArray(directDomains)).put("action", "route").put("server", DNS_DIRECT))
            }
            val allIrSuffixes = (listOf("ir") + directSuffixes).distinct()
            dnsRules.put(JSONObject().put("domain_suffix", JSONArray(allIrSuffixes)).put("action", "route").put("server", DNS_DIRECT))
            if (hasDatasets) {
                dnsRules.put(JSONObject().put("rule_set", JSONArray().put("geosite-ir")).put("action", "route").put("server", DNS_DIRECT))
            }
        }

        // Route rules
        val routeRules = JSONArray()
        routeRules.put(JSONObject().put("action", "sniff"))
        routeRules.put(JSONObject().put("protocol", "dns").put("action", "hijack-dns"))
        routeRules.put(JSONObject().put("inbound", JSONArray().put(INBOUND_PROBE)).put("outbound", OUTBOUND_PROXY))
        routeRules.put(JSONObject().put("ip_is_private", true).put("outbound", OUTBOUND_DIRECT))

        // Block rules ALWAYS come first (even before Iran!)
        emitGroupedRules(effectiveRules.filter { it.action == RuleAction.BLOCK }, routeRules)

        if (settings.blockIpv6Leaks) {
            routeRules.put(JSONObject().put("ip_version", 6).put("action", "reject"))
        }

        if (settings.routingMode == RoutingMode.SMART) {
            val irRules = mutableListOf<JSONObject>()
            irRules.add(JSONObject().put("domain_suffix", JSONArray().put("ir")).put("outbound", OUTBOUND_DIRECT))
            if (hasDatasets) {
                irRules.add(JSONObject().put("rule_set", JSONArray().put("geosite-ir")).put("outbound", OUTBOUND_DIRECT))
                if (settings.lanShare) {
                    irRules.add(JSONObject().put("inbound", JSONArray().put("lan-in")).put("action", "resolve").put("strategy", dnsStrategy))
                }
                irRules.add(JSONObject().put("rule_set", JSONArray().put("geoip-ir")).put("outbound", OUTBOUND_DIRECT))
            }
            val nonBlock = effectiveRules.filter { it.action != RuleAction.BLOCK }
            if (settings.rulePriority == RulePriority.BEFORE_IRAN) {
                emitGroupedRules(nonBlock, routeRules)
                irRules.forEach { routeRules.put(it) }
            } else {
                irRules.forEach { routeRules.put(it) }
                emitGroupedRules(nonBlock, routeRules)
            }
        } else {
            // Global mode still honors explicit user Direct/Proxy custom rules
            emitGroupedRules(input.rules.filter { it.enabled && it.action != RuleAction.BLOCK && it.kind != RuleKind.PROCESS_NAME }, routeRules)
        }

        val routeObj = JSONObject().apply {
            put("auto_detect_interface", true)
            put("default_domain_resolver", DNS_DIRECT)
            put("rules", routeRules)
            put("final", OUTBOUND_PROXY)
            if (ruleSets.length() > 0) put("rule_set", ruleSets)
        }

        val root = JSONObject().apply {
            put("log", JSONObject().put("level", settings.logLevel).put("timestamp", true))
            put("dns", JSONObject().apply {
                put("servers", dnsServers)
                put("rules", dnsRules)
                put("final", if (settings.dnsPrivate) DNS_PROXY else DNS_DIRECT)
                put("strategy", dnsStrategy)
                put("independent_cache", true)
            })
            put("inbounds", inbounds)
            put("outbounds", outbounds)
            put("route", routeObj)
            put("experimental", JSONObject().apply {
                put("cache_file", JSONObject().put("enabled", true))
            })
        }
        if (endpoints.length() > 0) root.put("endpoints", endpoints)
        return root
    }

    private fun buildProxyDnsServer(raw: String, proto: DnsProtocol): JSONObject {
        val cleaned = raw.trim().removePrefix("https://").removePrefix("tls://").substringBefore('/').ifEmpty { "1.1.1.1" }
        return JSONObject().apply {
            put("tag", DNS_PROXY)
            put("detour", OUTBOUND_PROXY)
            when (proto) {
                DnsProtocol.UDP -> {
                    put("type", "udp")
                    put("server", cleaned)
                }
                DnsProtocol.TLS -> {
                    put("type", "tls")
                    put("server", cleaned)
                    put("server_port", 853)
                }
                DnsProtocol.HTTPS -> {
                    put("type", "https")
                    put("server", cleaned)
                    put("server_port", 443)
                    put("path", "/dns-query")
                }
            }
        }
    }

    private fun emitGroupedRules(rules: List<RoutingRule>, dest: JSONArray) {
        for (action in listOf(RuleAction.BLOCK, RuleAction.DIRECT, RuleAction.PROXY)) {
            val subset = rules.filter { it.action == action }
            if (subset.isEmpty()) continue
            val domains = subset.filter { it.kind == RuleKind.DOMAIN }.map { it.value }.distinct()
            val suffixes = subset.filter { it.kind == RuleKind.DOMAIN_SUFFIX }.map { it.value }.distinct()
            val keywords = subset.filter { it.kind == RuleKind.DOMAIN_KEYWORD }.map { it.value }.distinct()
            val cidrs = subset.filter { it.kind == RuleKind.IP_CIDR }.map { it.value }.distinct()
            fun putAction(obj: JSONObject) {
                if (action == RuleAction.BLOCK) obj.put("action", "reject")
                else obj.put("outbound", if (action == RuleAction.DIRECT) OUTBOUND_DIRECT else OUTBOUND_PROXY)
            }
            if (domains.isNotEmpty() || suffixes.isNotEmpty() || keywords.isNotEmpty()) {
                val o = JSONObject()
                if (domains.isNotEmpty()) o.put("domain", JSONArray(domains))
                if (suffixes.isNotEmpty()) o.put("domain_suffix", JSONArray(suffixes))
                if (keywords.isNotEmpty()) o.put("domain_keyword", JSONArray(keywords))
                putAction(o)
                dest.put(o)
            }
            if (cidrs.isNotEmpty()) {
                val o = JSONObject().put("ip_cidr", JSONArray(cidrs))
                putAction(o)
                dest.put(o)
            }
        }
    }

    private fun emitNode(
        node: ServerNode,
        tag: String,
        tlsFragmentDefault: Boolean,
        outbounds: JSONArray,
        endpoints: JSONArray,
    ) {
        val p = node.protocol
        if (p is ProtocolConfig.WireGuard) {
            endpoints.put(JSONObject().apply {
                put("type", "wireguard")
                put("tag", tag)
                put("address", JSONArray(p.localAddresses))
                put("private_key", p.privateKey)
                p.mtu?.let { put("mtu", it.coerceIn(1280, 1500)) }
                put("peers", JSONArray().put(JSONObject().apply {
                    put("address", node.server)
                    put("port", node.port)
                    put("public_key", p.peerPublicKey)
                    p.preSharedKey?.takeIf { it.isNotBlank() }?.let { put("pre_shared_key", it) }
                    put("allowed_ips", JSONArray().put("0.0.0.0/0").put("::/0"))
                    p.reserved?.let { put("reserved", JSONArray(it)) }
                }))
            })
            return
        }

        val ob = JSONObject().apply {
            put("tag", tag)
            put("server", node.server)
            put("server_port", node.port)
            when (p) {
                is ProtocolConfig.Vless -> {
                    put("type", "vless")
                    put("uuid", p.uuid)
                    val flow = p.flow?.removeSuffix("-udp443")?.takeIf {
                        it.isNotBlank() && node.transport is TransportConfig.Tcp && node.tls.enabled
                    }
                    if (flow != null) put("flow", flow)
                    p.packetEncoding?.takeIf { it.isNotBlank() }?.let { put("packet_encoding", it) }
                }
                is ProtocolConfig.Vmess -> {
                    put("type", "vmess")
                    put("uuid", p.uuid)
                    put("alter_id", p.alterId)
                    put("security", p.security.ifBlank { "auto" })
                }
                is ProtocolConfig.Trojan -> {
                    put("type", "trojan")
                    put("password", p.password)
                }
                is ProtocolConfig.Shadowsocks -> {
                    put("type", "shadowsocks")
                    put("method", p.method)
                    put("password", p.password)
                    if (p.udpOverTcp) put("udp_over_tcp", true)
                }
                is ProtocolConfig.Hysteria2 -> {
                    put("type", "hysteria2")
                    put("password", p.password)
                    if (!p.obfsType.isNullOrBlank() && !p.obfsPassword.isNullOrBlank()) {
                        put("obfs", JSONObject().put("type", p.obfsType).put("password", p.obfsPassword))
                    }
                    p.upMbps?.let { put("up_mbps", it) }
                    p.downMbps?.let { put("down_mbps", it) }
                }
                is ProtocolConfig.Tuic -> {
                    put("type", "tuic")
                    put("uuid", p.uuid)
                    put("password", p.password)
                    put("congestion_control", p.congestionControl ?: "bbr")
                    put("udp_relay_mode", p.udpRelayMode ?: "native")
                }
                is ProtocolConfig.WireGuard -> {}
            }
        }

        val isQuic = p is ProtocolConfig.Hysteria2 || p is ProtocolConfig.Tuic
        if (!isQuic) {
            when (val t = node.transport) {
                TransportConfig.Tcp -> {}
                is TransportConfig.Ws -> ob.put("transport", JSONObject().apply {
                    put("type", "ws")
                    put("path", t.path.ifBlank { "/" })
                    val hdrs = JSONObject()
                    t.headers.forEach { (k, v) -> hdrs.put(k, v) }
                    if (!t.host.isNullOrBlank() && !hdrs.has("Host")) hdrs.put("Host", t.host)
                    if (hdrs.length() > 0) put("headers", hdrs)
                    t.maxEarlyData?.let { put("max_early_data", it) }
                    t.earlyDataHeaderName?.let { put("early_data_header_name", it) }
                })
                is TransportConfig.Grpc -> ob.put("transport", JSONObject().apply {
                    put("type", "grpc")
                    put("service_name", t.serviceName)
                })
                is TransportConfig.HttpUpgrade -> ob.put("transport", JSONObject().apply {
                    put("type", "httpupgrade")
                    put("path", t.path.ifBlank { "/" })
                    t.host?.takeIf { it.isNotBlank() }?.let { put("host", it) }
                })
                is TransportConfig.Http -> ob.put("transport", JSONObject().apply {
                    put("type", "http")
                    put("path", t.path.ifBlank { "/" })
                    if (t.host.isNotEmpty()) put("host", JSONArray(t.host))
                })
                is TransportConfig.Xhttp -> {}
            }
        }

        if (node.tls.enabled || isQuic) {
            val tlsObj = JSONObject().apply {
                put("enabled", true)
                node.tls.serverName?.takeIf { it.isNotBlank() }?.let { put("server_name", it) }
                if (node.tls.insecure) put("insecure", true)
                if (node.tls.alpn.isNotEmpty()) put("alpn", JSONArray(node.tls.alpn))
                if (!isQuic) {
                    val fp = node.tls.fingerprint?.takeIf { it.isNotBlank() }
                        ?: if (node.tls.reality != null) "chrome" else null
                    if (fp != null) put("utls", JSONObject().put("enabled", true).put("fingerprint", fp))
                    node.tls.reality?.let { r ->
                        put("reality", JSONObject().apply {
                            put("enabled", true)
                            put("public_key", r.publicKey)
                            r.shortId?.takeIf { it.isNotBlank() }?.let { put("short_id", it) }
                        })
                    }
                    if (node.tls.fragment || (tlsFragmentDefault && node.tls.reality == null)) {
                        put("fragment", true)
                    }
                }
            }
            ob.put("tls", tlsObj)
        }
        outbounds.put(ob)
    }

    private fun isIpLiteral(s: String): Boolean =
        s.matches(Regex("^\\d{1,3}(\\.\\d{1,3}){3}$")) || s.contains(':')
}
