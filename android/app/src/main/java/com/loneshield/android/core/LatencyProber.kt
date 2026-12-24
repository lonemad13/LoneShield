package com.loneshield.android.core

import com.loneshield.android.model.DEFAULT_PING_URL
import com.loneshield.android.model.ServerNode
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.withContext
import java.io.ByteArrayOutputStream
import java.net.InetSocketAddress
import java.net.Socket
import java.net.URL

/**
 * Ultra-low-RAM dual latency probe engine:
 * 1. **Real Delay (HTTP 204 over keep-alive SOCKS5 `probe-in`):** Measures exact 1-RTT HTTP delay
 *    through the active encrypted proxy tunnel (v2rayN Real Delay / V2Box HTTP style).
 * 2. **TCPing:** Fast concurrent direct TCP handshake timing with a capped coroutine semaphore
 *    (8 parallel sockets max so mobile memory & battery stay tiny!).
 */
object LatencyProber {

    fun parseHttpProbeTarget(rawUrl: String): Triple<String, Int, String> {
        val candidate = rawUrl.trim().ifEmpty { DEFAULT_PING_URL }
        val normalized = if (candidate.contains("://")) candidate else "http://$candidate"
        return runCatching {
            val u = URL(normalized)
            val host = u.host.trim('[', ']')
            require(host.isNotEmpty())
            val port = if (u.port in 1..65535 && u.port != 443) u.port else 80
            val path = buildString {
                append(u.path.ifEmpty { "/" })
                if (!u.query.isNullOrEmpty()) append("?${u.query}")
            }
            Triple(host, port, path)
        }.getOrElse { Triple("cp.cloudflare.com", 80, "/generate_204") }
    }

    /** Measures direct TCP handshake RTT for one server. */
    suspend fun measureTcpPing(node: ServerNode): Long? = withContext(Dispatchers.IO) {
        if (node.server.isBlank() || node.port !in 1..65535) return@withContext null
        repeat(2) { attempt ->
            val t0 = System.nanoTime()
            val ok = runCatching {
                Socket().use { sock ->
                    sock.tcpNoDelay = true
                    sock.connect(InetSocketAddress(node.server, node.port), 3000)
                }
            }.isSuccess
            if (ok) {
                val ms = ((System.nanoTime() - t0) / 1_000_000L).coerceAtLeast(1L)
                return@withContext ms
            }
            if (attempt == 0) kotlinx.coroutines.delay(80)
        }
        null
    }

    /** Batch TCPing across all servers with bounded parallelism (8 max) and live callback. */
    suspend fun measureBatchTcpPings(
        nodes: List<ServerNode>,
        onResult: (String, Long?) -> Unit,
    ): Map<String, Long?> = coroutineScope {
        val sem = Semaphore(8)
        nodes.map { node ->
            async(Dispatchers.IO) {
                sem.withPermit {
                    val ms = measureTcpPing(node)
                    onResult(node.id, ms)
                    node.id to ms
                }
            }
        }.awaitAll().toMap()
    }

    /**
     * Exact 1-RTT HTTP 204 Real Delay through the active tunnel's authenticated loopback SOCKS5
     * `probe-in` listener (Request 1 warms proxy+TCP stream, Request 2 times exact 1-RTT!).
     */
    suspend fun measureSocks5HttpRtt(
        socksPort: Int,
        username: String,
        password: String,
        targetUrl: String,
    ): Long? = withContext(Dispatchers.IO) {
        val (host, port, path) = parseHttpProbeTarget(targetUrl)
        repeat(2) { attempt ->
            val ms = runCatching { runSocks5ProbeOnce(socksPort, username, password, host, port, path) }.getOrNull()
            if (ms != null) return@withContext ms
            if (attempt == 0) kotlinx.coroutines.delay(120)
        }
        null
    }

    private fun runSocks5ProbeOnce(
        socksPort: Int,
        user: String,
        pass: String,
        targetHost: String,
        targetPort: Int,
        path: String,
    ): Long? {
        Socket().use { sock ->
            sock.tcpNoDelay = true
            sock.soTimeout = 4500
            sock.connect(InetSocketAddress("127.0.0.1", socksPort), 2500)
            val out = sock.getOutputStream()
            val inp = sock.getInputStream()

            // RFC 1928 greeting + RFC 1929 user/pass auth
            out.write(byteArrayOf(0x05, 0x01, 0x02))
            val greet = readExact(inp, 2)
            if (greet[0] != 0x05.toByte() || greet[1] != 0x02.toByte()) return null
            val ub = user.toByteArray(Charsets.UTF_8)
            val pb = pass.toByteArray(Charsets.UTF_8)
            val authPkt = ByteArrayOutputStream().apply {
                write(0x01); write(ub.size); write(ub); write(pb.size); write(pb)
            }.toByteArray()
            out.write(authPkt)
            val authResp = readExact(inp, 2)
            if (authResp[1] != 0x00.toByte()) return null

            // CONNECT ATYP=0x03 (domain resolved remotely at proxy exit)
            val hb = targetHost.toByteArray(Charsets.UTF_8)
            val connReq = ByteArrayOutputStream().apply {
                write(byteArrayOf(0x05, 0x01, 0x00, 0x03, hb.size.toByte()))
                write(hb)
                write((targetPort ushr 8) and 0xFF)
                write(targetPort and 0xFF)
            }.toByteArray()
            out.write(connReq)
            val hdr = readExact(inp, 4)
            if (hdr[0] != 0x05.toByte() || hdr[1] != 0x00.toByte()) return null
            when (hdr[3].toInt() and 0xFF) {
                0x01 -> readExact(inp, 6)
                0x03 -> {
                    val len = readExact(inp, 1)[0].toInt() and 0xFF
                    readExact(inp, len + 2)
                }
                0x04 -> readExact(inp, 18)
                else -> return null
            }

            // Request 1: warm connection & verify HTTP 204/2xx/3xx
            val req1 = "GET $path HTTP/1.1\r\nHost: $targetHost\r\nUser-Agent: LoneShield\r\nConnection: keep-alive\r\n\r\n"
            val t1 = System.nanoTime()
            out.write(req1.toByteArray(Charsets.US_ASCII))
            out.flush()
            val (code1, keepAlive) = readHttpHead(inp) ?: return null
            val coldMs = ((System.nanoTime() - t1) / 1_000_000L).coerceAtLeast(1L)
            if (code1 != 204 && code1 !in 200..399) return null

            if (keepAlive) {
                val req2 = "GET $path HTTP/1.1\r\nHost: $targetHost\r\nUser-Agent: LoneShield\r\nConnection: close\r\n\r\n"
                val t2 = System.nanoTime()
                out.write(req2.toByteArray(Charsets.US_ASCII))
                out.flush()
                val (code2, _) = readHttpHead(inp) ?: return coldMs
                if (code2 == 204 || code2 in 200..399) {
                    return ((System.nanoTime() - t2) / 1_000_000L).coerceAtLeast(1L)
                }
            }
            return coldMs
        }
    }

    private fun readExact(inp: java.io.InputStream, len: Int): ByteArray {
        val buf = ByteArray(len)
        var off = 0
        while (off < len) {
            val n = inp.read(buf, off, len - off)
            if (n <= 0) throw java.io.EOFException()
            off += n
        }
        return buf
    }

    private fun readHttpHead(inp: java.io.InputStream): Pair<Int, Boolean>? {
        val out = ByteArrayOutputStream(256)
        var state = 0
        while (out.size() < 4096) {
            val b = inp.read()
            if (b < 0) break
            out.write(b)
            state = when {
                b == '\r'.code && (state == 0 || state == 2) -> state + 1
                b == '\n'.code && (state == 1 || state == 3) -> state + 1
                else -> 0
            }
            if (state == 4) break
        }
        val text = out.toString(Charsets.US_ASCII.name())
        val firstLine = text.lineSequence().firstOrNull() ?: return null
        val code = firstLine.split(' ').getOrNull(1)?.toIntOrNull() ?: return null
        val close = text.lowercase().contains("connection: close")
        return code to !close
    }
}
