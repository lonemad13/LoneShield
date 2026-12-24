package com.loneshield.android

import com.loneshield.android.core.ApkUpdater
import com.loneshield.android.core.CountryFlags
import com.loneshield.android.core.DiagnosticsRunner
import com.loneshield.android.core.SingBoxConfigCompiler
import com.loneshield.android.model.AppSettings
import com.loneshield.android.model.Language
import com.loneshield.android.model.PersistedState
import com.loneshield.android.model.ProtocolConfig
import com.loneshield.android.model.RoutingMode
import com.loneshield.android.parser.ImportParser
import com.loneshield.android.parser.UriParser
import com.loneshield.android.state.BackupCrypto
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.net.InetAddress

class CoreUnitTests {

    @Test
    fun parsesAndRoundtripsAllProtocols() {
        val uris = listOf(
            "vless://11111111-2222-3333-4444-555555555555@de.example.com:443?security=reality&pbk=AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE&sid=deadbeef&sni=www.cloudflare.com&fp=chrome#DE%20Reality",
            "trojan://secretpass@nl.example.com:443?sni=nl.example.com#NL%20Trojan",
            "ss://YWVzLTI1Ni1nY206cGFzcw@tr.example.com:8388#TR%20SS",
            "hysteria2://hy2pass@fi.example.com:443?sni=fi.example.com#FI%20Hy2",
            "tuic://11111111-2222-3333-4444-555555555555:tuicpass@se.example.com:443?sni=se.example.com#SE%20TUIC",
            "wireguard://AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=@wg.example.com:51820?publickey=AgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgI=&address=172.16.0.2/32#WG",
        )
        for (u in uris) {
            val node = UriParser.parseUri(u)
            assertNotNull("Failed to parse $u", node)
            val reEncoded = UriParser.encodeUri(node!!)
            val reparsed = UriParser.parseUri(reEncoded)
            assertNotNull("Failed to re-parse $reEncoded", reparsed)
            assertEquals(node.identityKey(), reparsed!!.identityKey())
        }
    }

    @Test
    fun extractsPlaceholderVersionNoticesWithoutFakeServers() {
        val text = """
            vless://11111111-2222-3333-4444-555555555555@0:100#v3.3.1%20%7C%20Update
            vless://11111111-2222-3333-4444-555555555555@de1.example.com:443?security=tls#DE1
        """.trimIndent()
        val parsed = ImportParser.parseText(text)
        assertEquals(1, parsed.servers.size)
        assertEquals("de1.example.com", parsed.servers[0].server)
        assertTrue(parsed.notices.any { it.contains("v3.3.1") })
    }

    @Test
    fun parsesClashYamlCleanly() {
        val yaml = """
            proxies:
              - name: "DE Frankfurt"
                type: trojan
                server: de.example.com
                port: 443
                password: pw123
                sni: de.example.com
        """.trimIndent()
        val res = ImportParser.parseText(yaml)
        assertEquals(1, res.servers.size)
        assertTrue(res.servers[0].protocol is ProtocolConfig.Trojan)
    }

    @Test
    fun compilesSmartIranAndroidSingBoxConfig() {
        val node = UriParser.parseUri("hysteria2://pw@a.example.com:443?sni=a.example.com#DE")!!
        val cfg = SingBoxConfigCompiler.compile(
            SingBoxConfigCompiler.CompileInput(
                node = node,
                allNodes = listOf(node),
                settings = AppSettings(routingMode = RoutingMode.SMART, enabledPacks = listOf("iran_apps", "adblock")),
                rules = emptyList(),
                geoipPath = "/data/geoip-ir.srs",
                geositePath = "/data/geosite-ir.srs",
                directDns = "217.218.155.155",
                probePort = 18080,
                probeSecret = "abc",
                excludePackages = listOf("com.loneshield.android", "ir.eitaa.messenger"),
            ),
        )
        val inbounds = cfg.getJSONArray("inbounds")
        assertEquals(2, inbounds.length())
        assertEquals("tun", inbounds.getJSONObject(0).getString("type"))
        assertEquals("gvisor", inbounds.getJSONObject(0).getString("stack"))
        assertEquals("ir.eitaa.messenger", inbounds.getJSONObject(0).getJSONArray("exclude_package").getString(1))
        assertEquals("probe-in", inbounds.getJSONObject(1).getString("tag"))

        val dns = cfg.getJSONObject("dns")
        assertFalse(dns.getBoolean("independent_cache"))
        val dnsServers = dns.getJSONArray("servers")
        val directDns = (0 until dnsServers.length()).map { dnsServers.getJSONObject(it) }
            .first { it.getString("tag") == "dns-direct" }
        assertEquals("udp", directDns.getString("type"))
        assertEquals("217.218.155.155", directDns.getString("server"))

        // Auto DNS compiles to `local` (backed by AndroidLocalDnsTransport)
        val autoCfg = SingBoxConfigCompiler.compile(
            SingBoxConfigCompiler.CompileInput(
                node = node,
                allNodes = listOf(node),
                settings = AppSettings(routingMode = RoutingMode.SMART),
                rules = emptyList(),
                geoipPath = null,
                geositePath = null,
                directDns = "auto",
                probePort = 18081,
                probeSecret = "xyz",
            ),
        )
        val autoDnsServers = autoCfg.getJSONObject("dns").getJSONArray("servers")
        val autoDirect = (0 until autoDnsServers.length()).map { autoDnsServers.getJSONObject(it) }
            .first { it.getString("tag") == "dns-direct" }
        assertEquals("local", autoDirect.getString("type"))

        val route = cfg.getJSONObject("route")
        assertEquals(2, route.getJSONArray("rule_set").length())
        // Ensure find_process is NOT enabled on Android for lowest CPU/RAM!
        assertFalse(route.has("find_process"))
    }

    @Test
    fun lsbackupRoundtripAndTamperDetection() {
        val node = UriParser.parseUri("trojan://pw@de.example.com:443?sni=de.example.com#DE")!!
        val state = PersistedState(
            servers = listOf(node),
            settings = AppSettings(language = Language.FA, killSwitch = true),
            activeServerId = node.id,
        )
        val blob = BackupCrypto.encryptBackup(state, "StrongPass123")
        val restored = BackupCrypto.decryptBackup(blob, "StrongPass123")
        assertEquals(Language.FA, restored.settings.language)
        assertTrue(restored.settings.killSwitch)
        assertEquals(1, restored.servers.size)
        assertEquals("de.example.com", restored.servers[0].server)

        // Wrong password fails
        val wrong = runCatching { BackupCrypto.decryptBackup(blob, "WrongPass123") }
        assertTrue(wrong.isFailure)

        // Tampered byte fails Poly1305 verification
        val tampered = blob.copyOf()
        tampered[tampered.lastIndex] = (tampered[tampered.lastIndex].toInt() xor 0xFF).toByte()
        val bad = runCatching { BackupCrypto.decryptBackup(tampered, "StrongPass123") }
        assertTrue(bad.isFailure)
    }

    @Test
    fun detectsCountryFlagsSinkholeDnsAndSemver() {
        assertEquals("DE", CountryFlags.detectCode("\uD83C\uDDE9\uD83C\uDDEA DE1"))
        assertEquals("NL", CountryFlags.detectCode("سرور هلند ۱"))
        assertTrue(DiagnosticsRunner.isDnsSinkholeIp(InetAddress.getByName("10.10.34.35")))
        assertFalse(DiagnosticsRunner.isDnsSinkholeIp(InetAddress.getByName("1.1.1.1")))
        assertTrue(ApkUpdater.isNewerVersion("1.1.0", "1.0.0"))
        assertFalse(ApkUpdater.isNewerVersion("1.0.0", "1.0.0"))
    }
}
