package com.loneshield.android.parser

import com.loneshield.android.model.ProtocolConfig
import com.loneshield.android.model.RealityConfig
import com.loneshield.android.model.ServerNode
import com.loneshield.android.model.TlsConfig
import com.loneshield.android.model.TransportConfig
import org.bouncycastle.util.encoders.Base64 as BcBase64
import org.json.JSONObject
import java.net.URI
import java.net.URLDecoder
import java.net.URLEncoder

/**
 * Parses and encodes all 7 proxy URI schemes (`vless`, `vmess`, `trojan`, `ss`, `hy2`/`hysteria2`,
 * `tuic`, `wireguard`/`wg`) cleanly in pure Kotlin with zero external dependencies.
 */
object UriParser {

    fun isPlaceholderNode(server: String, port: Int): Boolean {
        val h = server.trim().lowercase()
        return h.isEmpty() || h == "0" || h == "0.0.0.0" || h == "127.0.0.1" || h == "::" || h == "::1" || port <= 0
    }

    fun extractPlaceholderNotice(uri: String): String? {
        val trimmed = uri.trim()
        if (trimmed.startsWith("vmess://", ignoreCase = true)) {
            val raw = decodeBase64Flexible(trimmed.substring(8)) ?: return null
            val obj = runCatching { JSONObject(raw) }.getOrNull() ?: return null
            val add = obj.optString("add", "").trim()
            val port = obj.opt("port")?.toString()?.toIntOrNull() ?: 0
            if (isPlaceholderNode(add, port)) {
                return obj.optString("ps", "").trim().takeIf { it.isNotEmpty() }
            }
            return null
        }
        val hashIdx = trimmed.indexOf('#')
        if (hashIdx < 0) return null
        val remark = urlDecode(trimmed.substring(hashIdx + 1)).trim()
        if (remark.isEmpty()) return null
        val schemeEnd = trimmed.indexOf("://")
        if (schemeEnd < 0) return null
        val authority = trimmed.substring(schemeEnd + 3, hashIdx).substringBefore('?').substringBefore('/')
        val hostPort = authority.substringAfterLast('@')
        val (host, port) = splitHostPort(hostPort, 443)
        return if (isPlaceholderNode(host, port)) remark else null
    }

    fun parseUri(raw: String, subscriptionId: String? = null): ServerNode? {
        val line = raw.trim()
        if (line.isEmpty() || line.startsWith("#")) return null
        val schemeEnd = line.indexOf("://")
        if (schemeEnd <= 0) return null
        val scheme = line.substring(0, schemeEnd).lowercase()
        return runCatching {
            when (scheme) {
                "vless" -> parseVless(line, subscriptionId)
                "vmess" -> parseVmess(line, subscriptionId)
                "trojan" -> parseTrojan(line, subscriptionId)
                "ss" -> parseShadowsocks(line, subscriptionId)
                "hy2", "hysteria2" -> parseHysteria2(line, subscriptionId)
                "tuic" -> parseTuic(line, subscriptionId)
                "wireguard", "wg" -> parseWireGuard(line, subscriptionId)
                else -> null
            }
        }.getOrNull()?.takeUnless { isPlaceholderNode(it.server, it.port) }
    }

    private fun parseVless(raw: String, subId: String?): ServerNode {
        val (userInfo, host, port, params, name) = parseStandardUrl(raw, 443)
        val uuid = urlDecode(userInfo).trim()
        require(uuid.isNotEmpty())
        val security = params["security"]?.lowercase() ?: "none"
        val tls = parseTlsParams(security, params, host)
        val transport = parseTransportParams(params)
        val flow = params["flow"]?.takeIf { it.isNotBlank() }
        val pkt = params["packetEncoding"] ?: params["packet_encoding"]
        return ServerNode(
            name = name.ifBlank { "$host:$port" },
            server = host,
            port = port,
            protocol = ProtocolConfig.Vless(uuid = uuid, flow = flow, packetEncoding = pkt),
            transport = transport,
            tls = tls,
            subscriptionId = subId,
        )
    }

    private fun parseVmess(raw: String, subId: String?): ServerNode {
        val body = raw.substring("vmess://".length).trim()
        val decoded = decodeBase64Flexible(body)
            ?: throw IllegalArgumentException("Invalid VMess base64")
        val o = JSONObject(decoded)
        val host = o.optString("add", "").trim()
        val port = o.opt("port")?.toString()?.toIntOrNull() ?: 443
        val uuid = o.optString("id", "").trim()
        require(host.isNotEmpty() && uuid.isNotEmpty())
        val name = o.optString("ps", "").trim().ifBlank { "$host:$port" }
        val aid = o.opt("aid")?.toString()?.toIntOrNull() ?: 0
        val scy = o.optString("scy", "auto").ifBlank { "auto" }
        val net = o.optString("net", "tcp").lowercase()
        val path = o.optString("path", "/").ifBlank { "/" }
        val hostHdr = o.optString("host", "").trim().takeIf { it.isNotEmpty() }
        val transport = when (net) {
            "ws" -> TransportConfig.Ws(path = path, host = hostHdr)
            "grpc" -> TransportConfig.Grpc(serviceName = path.removePrefix("/"))
            "httpupgrade" -> TransportConfig.HttpUpgrade(path = path, host = hostHdr)
            "h2", "http" -> TransportConfig.Http(host = hostHdr?.split(',')?.map { it.trim() } ?: emptyList(), path = path)
            "xhttp", "splithttp" -> TransportConfig.Xhttp(path = path, host = hostHdr)
            else -> TransportConfig.Tcp
        }
        val tlsEnabled = o.optString("tls", "").equals("tls", ignoreCase = true)
        val sni = o.optString("sni", "").trim().ifEmpty { hostHdr ?: "" }.takeIf { it.isNotEmpty() }
        val alpn = o.optString("alpn", "").split(',').map { it.trim() }.filter { it.isNotEmpty() }
        val fp = o.optString("fp", "").trim().takeIf { it.isNotEmpty() }
        return ServerNode(
            name = name,
            server = host,
            port = port,
            protocol = ProtocolConfig.Vmess(uuid = uuid, alterId = aid, security = scy),
            transport = transport,
            tls = TlsConfig(enabled = tlsEnabled, serverName = sni, alpn = alpn, fingerprint = fp),
            subscriptionId = subId,
        )
    }

    private fun parseTrojan(raw: String, subId: String?): ServerNode {
        val (userInfo, host, port, params, name) = parseStandardUrl(raw, 443)
        val password = urlDecode(userInfo)
        require(password.isNotEmpty())
        val security = params["security"]?.lowercase() ?: "tls"
        val tls = parseTlsParams(security, params, host)
        val transport = parseTransportParams(params)
        return ServerNode(
            name = name.ifBlank { "$host:$port" },
            server = host,
            port = port,
            protocol = ProtocolConfig.Trojan(password = password),
            transport = transport,
            tls = tls,
            subscriptionId = subId,
        )
    }

    private fun parseShadowsocks(raw: String, subId: String?): ServerNode {
        val withoutScheme = raw.substring("ss://".length)
        val hashIdx = withoutScheme.indexOf('#')
        val name = if (hashIdx >= 0) urlDecode(withoutScheme.substring(hashIdx + 1)).trim() else ""
        val beforeHash = if (hashIdx >= 0) withoutScheme.substring(0, hashIdx) else withoutScheme
        val queryIdx = beforeHash.indexOf('?')
        val mainPart = if (queryIdx >= 0) beforeHash.substring(0, queryIdx) else beforeHash
        val params = if (queryIdx >= 0) parseQuery(beforeHash.substring(queryIdx + 1)) else emptyMap()

        val method: String
        val password: String
        val host: String
        val port: Int

        if (mainPart.contains('@')) {
            val userPart = mainPart.substringBeforeLast('@')
            val hpPart = mainPart.substringAfterLast('@').substringBefore('/')
            val decodedUser = if (userPart.contains(':')) {
                urlDecode(userPart)
            } else {
                decodeBase64Flexible(urlDecode(userPart)) ?: urlDecode(userPart)
            }
            val colon = decodedUser.indexOf(':')
            require(colon > 0)
            method = decodedUser.substring(0, colon).trim()
            password = decodedUser.substring(colon + 1)
            val hp = splitHostPort(hpPart, 8388)
            host = hp.first
            port = hp.second
        } else {
            val decoded = decodeBase64Flexible(mainPart.substringBefore('/'))
                ?: throw IllegalArgumentException("Invalid legacy SS URI")
            val at = decoded.lastIndexOf('@')
            require(at > 0)
            val creds = decoded.substring(0, at)
            val colon = creds.indexOf(':')
            require(colon > 0)
            method = creds.substring(0, colon).trim()
            password = creds.substring(colon + 1)
            val hp = splitHostPort(decoded.substring(at + 1), 8388)
            host = hp.first
            port = hp.second
        }
        val uot = params["uot"] == "1" || params["uot"].equals("true", ignoreCase = true)
        return ServerNode(
            name = name.ifBlank { "$host:$port" },
            server = host,
            port = port,
            protocol = ProtocolConfig.Shadowsocks(method = method, password = password, udpOverTcp = uot),
            subscriptionId = subId,
        )
    }

    private fun parseHysteria2(raw: String, subId: String?): ServerNode {
        val (userInfo, host, port, params, name) = parseStandardUrl(raw, 443)
        val password = urlDecode(userInfo)
        val sni = params["sni"]?.takeIf { it.isNotBlank() } ?: host
        val insecure = params["insecure"] == "1" || params["insecure"].equals("true", ignoreCase = true)
        val obfs = params["obfs"]?.takeIf { it.isNotBlank() && it != "none" }
        val obfsPass = params["obfs-password"]?.takeIf { it.isNotBlank() }
        val up = params["upmbps"]?.toIntOrNull()
        val down = params["downmbps"]?.toIntOrNull()
        return ServerNode(
            name = name.ifBlank { "$host:$port" },
            server = host,
            port = port,
            protocol = ProtocolConfig.Hysteria2(
                password = password,
                obfsType = obfs,
                obfsPassword = obfsPass,
                upMbps = up,
                downMbps = down,
            ),
            tls = TlsConfig(enabled = true, serverName = sni, insecure = insecure),
            subscriptionId = subId,
        )
    }

    private fun parseTuic(raw: String, subId: String?): ServerNode {
        val (userInfo, host, port, params, name) = parseStandardUrl(raw, 443)
        val decoded = urlDecode(userInfo)
        val colon = decoded.indexOf(':')
        val uuid = if (colon >= 0) decoded.substring(0, colon) else decoded
        val password = if (colon >= 0) decoded.substring(colon + 1) else ""
        val sni = params["sni"]?.takeIf { it.isNotBlank() } ?: host
        val insecure = params["allow_insecure"] == "1" || params["insecure"] == "1"
        val alpn = params["alpn"]?.split(',')?.map { it.trim() }?.filter { it.isNotEmpty() } ?: listOf("h3")
        return ServerNode(
            name = name.ifBlank { "$host:$port" },
            server = host,
            port = port,
            protocol = ProtocolConfig.Tuic(
                uuid = uuid,
                password = password,
                congestionControl = params["congestion_control"] ?: "bbr",
                udpRelayMode = params["udp_relay_mode"] ?: "native",
            ),
            tls = TlsConfig(enabled = true, serverName = sni, insecure = insecure, alpn = alpn),
            subscriptionId = subId,
        )
    }

    private fun parseWireGuard(raw: String, subId: String?): ServerNode {
        val (userInfo, host, port, params, name) = parseStandardUrl(raw, 51820)
        val privKey = urlDecode(userInfo).trim()
        val pubKey = (params["publickey"] ?: params["peer_public_key"] ?: params["pbk"]).orEmpty().trim()
        require(privKey.isNotEmpty() && pubKey.isNotEmpty())
        val addrs = (params["address"] ?: params["ip"] ?: "172.16.0.2/32")
            .split(',').map { it.trim() }.filter { it.isNotEmpty() }
            .map { if (it.contains('/')) it else if (it.contains(':')) "$it/128" else "$it/32" }
        val reserved = params["reserved"]?.let { r ->
            val ints = r.split(',').mapNotNull { it.trim().toIntOrNull() }
            if (ints.size == 3) ints else {
                runCatching {
                    val b = BcBase64.decode(r)
                    if (b.size == 3) listOf(b[0].toInt() and 0xFF, b[1].toInt() and 0xFF, b[2].toInt() and 0xFF) else null
                }.getOrNull()
            }
        }
        return ServerNode(
            name = name.ifBlank { "$host:$port" },
            server = host,
            port = port,
            protocol = ProtocolConfig.WireGuard(
                privateKey = privKey,
                peerPublicKey = pubKey,
                preSharedKey = params["presharedkey"] ?: params["psk"],
                localAddresses = addrs,
                reserved = reserved,
                mtu = params["mtu"]?.toIntOrNull(),
            ),
            subscriptionId = subId,
        )
    }

    fun encodeUri(node: ServerNode): String {
        val frag = urlEncode(node.name)
        val hostPart = if (node.server.contains(':') && !node.server.startsWith('[')) "[${node.server}]" else node.server
        return when (val p = node.protocol) {
            is ProtocolConfig.Vless -> {
                val q = buildCommonQuery(node)
                if (!p.flow.isNullOrBlank()) q["flow"] = p.flow
                "vless://${urlEncode(p.uuid)}@$hostPart:${node.port}?${formatQuery(q)}#$frag"
            }
            is ProtocolConfig.Vmess -> {
                val o = JSONObject().apply {
                    put("v", "2")
                    put("ps", node.name)
                    put("add", node.server)
                    put("port", node.port.toString())
                    put("id", p.uuid)
                    put("aid", p.alterId.toString())
                    put("scy", p.security)
                    when (val t = node.transport) {
                        TransportConfig.Tcp -> put("net", "tcp")
                        is TransportConfig.Ws -> { put("net", "ws"); put("path", t.path); t.host?.let { put("host", it) } }
                        is TransportConfig.Grpc -> { put("net", "grpc"); put("path", t.serviceName) }
                        is TransportConfig.HttpUpgrade -> { put("net", "httpupgrade"); put("path", t.path); t.host?.let { put("host", it) } }
                        is TransportConfig.Http -> { put("net", "h2"); put("path", t.path); put("host", t.host.joinToString(",")) }
                        is TransportConfig.Xhttp -> { put("net", "xhttp"); put("path", t.path); t.host?.let { put("host", it) } }
                    }
                    put("tls", if (node.tls.enabled) "tls" else "")
                    node.tls.serverName?.let { put("sni", it) }
                    node.tls.fingerprint?.let { put("fp", it) }
                    if (node.tls.alpn.isNotEmpty()) put("alpn", node.tls.alpn.joinToString(","))
                }
                "vmess://" + BcBase64.toBase64String(o.toString().toByteArray(Charsets.UTF_8))
            }
            is ProtocolConfig.Trojan -> {
                val q = buildCommonQuery(node)
                "trojan://${urlEncode(p.password)}@$hostPart:${node.port}?${formatQuery(q)}#$frag"
            }
            is ProtocolConfig.Shadowsocks -> {
                val creds = BcBase64.toBase64String("${p.method}:${p.password}".toByteArray(Charsets.UTF_8))
                    .trimEnd('=')
                "ss://$creds@$hostPart:${node.port}#$frag"
            }
            is ProtocolConfig.Hysteria2 -> {
                val q = LinkedHashMap<String, String>()
                node.tls.serverName?.let { q["sni"] = it }
                if (node.tls.insecure) q["insecure"] = "1"
                p.obfsType?.let { q["obfs"] = it }
                p.obfsPassword?.let { q["obfs-password"] = it }
                "hysteria2://${urlEncode(p.password)}@$hostPart:${node.port}?${formatQuery(q)}#$frag"
            }
            is ProtocolConfig.Tuic -> {
                val q = LinkedHashMap<String, String>()
                node.tls.serverName?.let { q["sni"] = it }
                if (node.tls.insecure) q["allow_insecure"] = "1"
                p.congestionControl?.let { q["congestion_control"] = it }
                "tuic://${urlEncode(p.uuid)}:${urlEncode(p.password)}@$hostPart:${node.port}?${formatQuery(q)}#$frag"
            }
            is ProtocolConfig.WireGuard -> {
                val q = LinkedHashMap<String, String>()
                q["publickey"] = p.peerPublicKey
                q["address"] = p.localAddresses.joinToString(",")
                p.reserved?.let { q["reserved"] = it.joinToString(",") }
                p.mtu?.let { q["mtu"] = it.toString() }
                "wireguard://${urlEncode(p.privateKey)}@$hostPart:${node.port}?${formatQuery(q)}#$frag"
            }
        }
    }

    private fun buildCommonQuery(node: ServerNode): LinkedHashMap<String, String> {
        val q = LinkedHashMap<String, String>()
        when (val t = node.transport) {
            TransportConfig.Tcp -> q["type"] = "tcp"
            is TransportConfig.Ws -> {
                q["type"] = "ws"
                q["path"] = t.path
                t.host?.let { q["host"] = it }
            }
            is TransportConfig.Grpc -> {
                q["type"] = "grpc"
                q["serviceName"] = t.serviceName
            }
            is TransportConfig.HttpUpgrade -> {
                q["type"] = "httpupgrade"
                q["path"] = t.path
                t.host?.let { q["host"] = it }
            }
            is TransportConfig.Http -> {
                q["type"] = "http"
                q["path"] = t.path
            }
            is TransportConfig.Xhttp -> {
                q["type"] = "xhttp"
                q["path"] = t.path
            }
        }
        when {
            node.tls.reality != null -> {
                q["security"] = "reality"
                q["pbk"] = node.tls.reality.publicKey
                node.tls.reality.shortId?.let { q["sid"] = it }
            }
            node.tls.enabled -> q["security"] = "tls"
            else -> q["security"] = "none"
        }
        node.tls.serverName?.let { q["sni"] = it }
        node.tls.fingerprint?.let { q["fp"] = it }
        if (node.tls.alpn.isNotEmpty()) q["alpn"] = node.tls.alpn.joinToString(",")
        if (node.tls.insecure) q["allowInsecure"] = "1"
        return q
    }

    private data class ParsedUrl(
        val userInfo: String,
        val host: String,
        val port: Int,
        val params: Map<String, String>,
        val fragment: String,
    )

    private fun parseStandardUrl(raw: String, defaultPort: Int): ParsedUrl {
        val schemeEnd = raw.indexOf("://")
        val body = raw.substring(schemeEnd + 3)
        val hashIdx = body.indexOf('#')
        val fragment = if (hashIdx >= 0) urlDecode(body.substring(hashIdx + 1)).trim() else ""
        val beforeHash = if (hashIdx >= 0) body.substring(0, hashIdx) else body
        val qIdx = beforeHash.indexOf('?')
        val params = if (qIdx >= 0) parseQuery(beforeHash.substring(qIdx + 1)) else emptyMap()
        val authorityAndPath = if (qIdx >= 0) beforeHash.substring(0, qIdx) else beforeHash
        val authority = authorityAndPath.substringBefore('/')
        val atIdx = authority.lastIndexOf('@')
        val userInfo = if (atIdx >= 0) authority.substring(0, atIdx) else ""
        val hp = if (atIdx >= 0) authority.substring(atIdx + 1) else authority
        val (host, port) = splitHostPort(hp, defaultPort)
        return ParsedUrl(userInfo, host, port, params, fragment)
    }

    private fun splitHostPort(hp: String, defaultPort: Int): Pair<String, Int> {
        val s = hp.trim()
        if (s.startsWith('[')) {
            val endBracket = s.indexOf(']')
            if (endBracket > 0) {
                val host = s.substring(1, endBracket)
                val rest = s.substring(endBracket + 1)
                val port = rest.removePrefix(":").toIntOrNull() ?: defaultPort
                return host to port
            }
        }
        val lastColon = s.lastIndexOf(':')
        return if (lastColon > 0 && s.indexOf(':') == lastColon) {
            s.substring(0, lastColon) to (s.substring(lastColon + 1).toIntOrNull() ?: defaultPort)
        } else {
            s to defaultPort
        }
    }

    private fun parseTlsParams(security: String, params: Map<String, String>, host: String): TlsConfig {
        val reality = if (security == "reality") {
            val pbk = (params["pbk"] ?: params["publicKey"]).orEmpty().trim()
            if (pbk.isNotEmpty()) RealityConfig(pbk, params["sid"]?.takeIf { it.isNotBlank() }) else null
        } else null
        val enabled = security == "tls" || security == "reality"
        val sni = (params["sni"] ?: params["peer"])?.takeIf { it.isNotBlank() } ?: if (enabled) host else null
        val insecure = params["allowInsecure"] == "1" || params["insecure"] == "1" ||
            params["allowInsecure"].equals("true", ignoreCase = true)
        val alpn = params["alpn"]?.split(',')?.map { it.trim() }?.filter { it.isNotEmpty() } ?: emptyList()
        val fp = params["fp"]?.takeIf { it.isNotBlank() }
        val frag = !params["fragment"].isNullOrBlank()
        return TlsConfig(
            enabled = enabled,
            serverName = sni,
            insecure = insecure,
            alpn = alpn,
            fingerprint = fp,
            reality = reality,
            fragment = frag,
        )
    }

    private fun parseTransportParams(params: Map<String, String>): TransportConfig {
        val type = (params["type"] ?: params["net"] ?: "tcp").lowercase()
        val path = params["path"]?.takeIf { it.isNotBlank() } ?: "/"
        val host = params["host"]?.takeIf { it.isNotBlank() }
        return when (type) {
            "ws" -> {
                val edIdx = path.indexOf("?ed=")
                val (cleanPath, maxEd) = if (edIdx >= 0) {
                    path.substring(0, edIdx).ifEmpty { "/" } to path.substring(edIdx + 4).toIntOrNull()
                } else path to null
                TransportConfig.Ws(
                    path = cleanPath,
                    host = host,
                    maxEarlyData = maxEd,
                    earlyDataHeaderName = if (maxEd != null) "Sec-WebSocket-Protocol" else null,
                )
            }
            "grpc" -> TransportConfig.Grpc(serviceName = (params["serviceName"] ?: params["path"] ?: "").removePrefix("/"))
            "httpupgrade" -> TransportConfig.HttpUpgrade(path = path, host = host)
            "http", "h2" -> TransportConfig.Http(host = host?.split(',')?.map { it.trim() } ?: emptyList(), path = path)
            "xhttp", "splithttp" -> TransportConfig.Xhttp(path = path, host = host, mode = params["mode"])
            else -> TransportConfig.Tcp
        }
    }

    private fun parseQuery(q: String): Map<String, String> {
        val out = LinkedHashMap<String, String>()
        for (pair in q.split('&')) {
            if (pair.isEmpty()) continue
            val eq = pair.indexOf('=')
            if (eq > 0) {
                out[urlDecode(pair.substring(0, eq))] = urlDecode(pair.substring(eq + 1))
            }
        }
        return out
    }

    private fun formatQuery(q: Map<String, String>): String =
        q.entries.joinToString("&") { (k, v) -> "${urlEncode(k)}=${urlEncode(v)}" }

    fun urlDecode(s: String): String =
        runCatching { URLDecoder.decode(s.replace("+", "%2B"), "UTF-8") }.getOrDefault(s)

    private fun urlEncode(s: String): String =
        URLEncoder.encode(s, "UTF-8").replace("+", "%20")

    fun decodeBase64Flexible(input: String): String? {
        val clean = input.trim().replace("\r", "").replace("\n", "").replace(" ", "")
            .replace('-', '+').replace('_', '/')
        if (clean.length < 4) return null
        val padded = when (clean.length % 4) {
            2 -> "$clean=="
            3 -> "$clean="
            else -> clean
        }
        return runCatching { String(BcBase64.decode(padded), Charsets.UTF_8) }.getOrNull()
    }
}
