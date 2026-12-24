package com.loneshield.android.vpn

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.net.LinkProperties
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.net.VpnService
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.Message
import android.os.Messenger
import android.os.ParcelFileDescriptor
import android.os.PowerManager
import androidx.core.app.NotificationCompat
import com.loneshield.android.BuildConfig
import com.loneshield.android.MainActivity
import com.loneshield.android.R
import com.loneshield.android.core.DatasetManager
import com.loneshield.android.core.LatencyProber
import com.loneshield.android.core.RulePacks
import com.loneshield.android.core.SingBoxConfigCompiler
import com.loneshield.android.model.AppSplitMode
import com.loneshield.android.model.FALLBACK_DIRECT_DNS
import com.loneshield.android.model.RoutingMode
import com.loneshield.android.model.newId
import com.loneshield.android.model.nowMs
import com.loneshield.android.state.StateStore
import com.loneshield.android.ui.i18n.formatSpeed
import io.nekohasekai.libbox.BridgeOptions
import io.nekohasekai.libbox.BridgeSession
import io.nekohasekai.libbox.CommandClient
import io.nekohasekai.libbox.CommandClientHandler
import io.nekohasekai.libbox.CommandClientOptions
import io.nekohasekai.libbox.CommandServer
import io.nekohasekai.libbox.CommandServerHandler
import io.nekohasekai.libbox.ConnectionEvents
import io.nekohasekai.libbox.ConnectionOwner
import io.nekohasekai.libbox.InterfaceUpdateListener
import io.nekohasekai.libbox.Libbox
import io.nekohasekai.libbox.LocalDNSTransport
import io.nekohasekai.libbox.LogIterator
import io.nekohasekai.libbox.NeighborUpdateListener
import io.nekohasekai.libbox.NetworkInterface
import io.nekohasekai.libbox.NetworkInterfaceIterator
import io.nekohasekai.libbox.Notification
import io.nekohasekai.libbox.OutboundGroupItemIterator
import io.nekohasekai.libbox.OutboundGroupIterator
import io.nekohasekai.libbox.OverrideOptions
import io.nekohasekai.libbox.PlatformInterface
import io.nekohasekai.libbox.PlatformUser
import io.nekohasekai.libbox.ShellSession
import io.nekohasekai.libbox.StatusMessage
import io.nekohasekai.libbox.StringIterator
import io.nekohasekai.libbox.SystemProxyStatus
import io.nekohasekai.libbox.TunOptions
import io.nekohasekai.libbox.WIFIState
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import java.io.File
import java.io.IOException
import java.net.Inet4Address
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.util.ArrayDeque
import java.util.concurrent.CopyOnWriteArraySet

/**
 * Isolated `:vpn` process hosting `sing-box 1.14.8` (`libbox`) with aggressive mobile RAM
 * optimization:
 * - Hard Go memory limit (`OomKillerEnabled = true`, `OomMemoryLimit = 28 MiB` -> ~22 MiB soft GC cap).
 * - Automatically calls `commandServer.pause()` when screen turns off and `wake()` on screen on.
 * - Suspends live `CommandClient` status streaming whenever no UI client is attached, eliminating
 *   background CPU wakeups and heap churn!
 * - Native kernel Per-App Split Tunneling & Iranian App auto-bypass via `VpnService.Builder`.
 */
class LoneShieldVpnService : VpnService(), PlatformInterface, CommandServerHandler {

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val clients = CopyOnWriteArraySet<Messenger>()
    private val logRing = ArrayDeque<String>(160)
    private val logLock = Any()

    @Volatile
    private var snapshot = VpnStatusSnapshot()

    @Volatile
    private var commandServer: CommandServer? = null

    @Volatile
    private var statusClient: CommandClient? = null

    @Volatile
    private var tunPfd: ParcelFileDescriptor? = null

    @Volatile
    private var defaultNetworkCallback: ConnectivityManager.NetworkCallback? = null

    @Volatile
    private var interfaceListener: InterfaceUpdateListener? = null

    private var probeJob: Job? = null
    private var screenReceiverRegistered = false
    private var libboxInitialized = false

    private val connectivity by lazy { getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager }
    private val powerManager by lazy { getSystemService(Context.POWER_SERVICE) as PowerManager }

    private val screenReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            when (intent?.action) {
                Intent.ACTION_SCREEN_OFF -> {
                    detachStatusClient()
                    runCatching { commandServer?.pause() }
                }
                Intent.ACTION_SCREEN_ON -> {
                    runCatching { commandServer?.wake() }
                    if (clients.isNotEmpty() && snapshot.state == VpnState.CONNECTED) {
                        attachStatusClient()
                    }
                }
            }
        }
    }

    private val incomingHandler = object : Handler(Looper.getMainLooper()) {
        override fun handleMessage(msg: Message) {
            when (msg.what) {
                VpnIpc.MSG_REGISTER_CLIENT -> {
                    msg.replyTo?.let { reply ->
                        clients.add(reply)
                        sendSnapshotTo(reply)
                        if (snapshot.state == VpnState.CONNECTED) attachStatusClient()
                    }
                }
                VpnIpc.MSG_UNREGISTER_CLIENT -> {
                    msg.replyTo?.let { clients.remove(it) }
                    if (clients.isEmpty()) detachStatusClient()
                }
                VpnIpc.MSG_REQUEST_LOGS -> {
                    msg.replyTo?.let { sendLogsTo(it) }
                }
                VpnIpc.MSG_CLEAR_LOGS -> {
                    synchronized(logLock) { logRing.clear() }
                    broadcastLogs()
                }
                VpnIpc.MSG_PROBE_ACTIVE -> {
                    scope.launch { probeActiveTunnelOnce() }
                }
            }
        }
    }

    private val serviceMessenger = Messenger(incomingHandler)

    override fun onBind(intent: Intent?): IBinder? {
        if (intent?.action == SERVICE_INTERFACE) return super.onBind(intent)
        return serviceMessenger.binder
    }

    override fun onCreate() {
        super.onCreate()
        ensureNotificationChannel()
        val filter = IntentFilter().apply {
            addAction(Intent.ACTION_SCREEN_OFF)
            addAction(Intent.ACTION_SCREEN_ON)
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            registerReceiver(screenReceiver, filter, RECEIVER_NOT_EXPORTED)
        } else {
            @Suppress("DEPRECATION")
            registerReceiver(screenReceiver, filter)
        }
        screenReceiverRegistered = true
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            VpnIpc.ACTION_STOP -> {
                scope.launch { stopTunnel(stopSelfAfter = true) }
            }
            VpnIpc.ACTION_START, null -> {
                startForegroundCompat(buildNotification(VpnState.STARTING, "", 0L, 0L))
                scope.launch { startTunnel() }
            }
        }
        return START_NOT_STICKY
    }

    override fun onRevoke() {
        scope.launch { stopTunnel(stopSelfAfter = true) }
        super.onRevoke()
    }

    override fun onDestroy() {
        if (screenReceiverRegistered) {
            runCatching { unregisterReceiver(screenReceiver) }
            screenReceiverRegistered = false
        }
        detachStatusClient()
        closeResourcesSync()
        scope.cancel()
        super.onDestroy()
    }

    private fun ensureLibboxSetup() {
        if (libboxInitialized) return
        val baseDir = File(filesDir, "loneshield/libbox").apply { mkdirs() }
        val workDir = File(baseDir, "work").apply { mkdirs() }
        val tmpDir = File(cacheDir, "libbox-tmp").apply { mkdirs() }
        val opts = io.nekohasekai.libbox.SetupOptions().apply {
            basePath = baseDir.absolutePath
            workingPath = workDir.absolutePath
            tempPath = tmpDir.absolutePath
            fixAndroidStack = true
            logMaxLines = 150L
            debug = false
            // Hard mobile memory cap (~22 MiB soft GC target inside Go runtime!)
            oomKillerEnabled = true
            oomMemoryLimit = 28L * 1024L * 1024L
            appVersion = BuildConfig.VERSION_NAME
            appMarketingVersion = BuildConfig.VERSION_NAME
        }
        Libbox.setup(opts)
        libboxInitialized = true
    }

    private suspend fun startTunnel() {
        try {
            stopTunnel(stopSelfAfter = false)
            updateSnapshot(VpnStatusSnapshot(state = VpnState.STARTING))
            appendLog("Starting LoneShield tunnel...")

            val (state, _) = StateStore(this).load()
            val settings = state.settings
            val activeNode = state.activeServerId?.let { id -> state.servers.find { it.id == id } }
                ?: state.servers.firstOrNull()
            if (activeNode == null && state.servers.isEmpty()) {
                failStart("No server configured. Add a server or subscription first.")
                return
            }

            // Ensure Iran datasets are available in Smart mode
            val dsMgr = DatasetManager(this)
            var dsStatus = dsMgr.status()
            if (settings.routingMode == RoutingMode.SMART && !dsStatus.ready) {
                appendLog("Downloading Iran GeoIP/GeoSite datasets...")
                dsStatus = runCatching { dsMgr.update(settings) }.getOrElse { dsStatus }
            }

            val probePort = pickFreeLoopbackPort()
            val probeSecret = newId().replace("-", "").take(16)
            val physicalDns = resolvePhysicalDnsIpv4() ?: FALLBACK_DIRECT_DNS

            // Compute native kernel package split lists
            val (incPkgs, excPkgs) = buildSplitPackageLists(settings.appSplitMode, settings.splitTunnelApps, settings.excludedApps, settings.enabledPacks)

            val configJson = SingBoxConfigCompiler.compile(
                SingBoxConfigCompiler.CompileInput(
                    node = activeNode,
                    allNodes = state.servers,
                    settings = settings,
                    rules = state.rules,
                    geoipPath = dsStatus.geoipPath,
                    geositePath = dsStatus.geositePath,
                    directDns = if (settings.directDns.equals("auto", true)) physicalDns else settings.directDns,
                    probePort = probePort,
                    probeSecret = probeSecret,
                    includePackages = incPkgs,
                    excludePackages = excPkgs,
                ),
            ).toString()

            ensureLibboxSetup()
            val srv = Libbox.newCommandServer(this, this)
            srv.start()
            commandServer = srv

            val overrideOpts = OverrideOptions().apply {
                autoRedirect = false
            }
            srv.startOrReloadService(configJson, overrideOpts)

            val displayName = if (settings.autoSelectFastest && state.servers.size >= 2) {
                "Auto (${state.servers.size})"
            } else {
                activeNode?.name ?: "LoneShield"
            }

            updateSnapshot(
                VpnStatusSnapshot(
                    state = VpnState.CONNECTED,
                    serverId = activeNode?.id,
                    serverName = displayName,
                    connectedAtMs = nowMs(),
                    probePort = probePort,
                    probeSecret = probeSecret,
                ),
            )
            appendLog("Connected to $displayName")
            updateForegroundNotification()

            if (clients.isNotEmpty() && powerManager.isInteractive) {
                attachStatusClient()
            }
            startPeriodicProbeLoop(settings.pingTestUrl)
        } catch (e: Exception) {
            failStart(e.message ?: e.javaClass.simpleName)
        }
    }

    private fun failStart(msg: String) {
        appendLog("ERROR: $msg")
        closeResourcesSync()
        updateSnapshot(VpnStatusSnapshot(state = VpnState.ERROR, error = msg))
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    private fun stopTunnel(stopSelfAfter: Boolean) {
        probeJob?.cancel()
        probeJob = null
        detachStatusClient()
        if (snapshot.state.isActive) {
            updateSnapshot(snapshot.copy(state = VpnState.STOPPING))
        }
        closeResourcesSync()
        if (stopSelfAfter) {
            updateSnapshot(VpnStatusSnapshot(state = VpnState.DISCONNECTED))
            appendLog("Disconnected")
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf()
        }
    }

    private fun closeResourcesSync() {
        runCatching { commandServer?.closeService() }
        runCatching { commandServer?.close() }
        commandServer = null
        runCatching { tunPfd?.close() }
        tunPfd = null
        defaultNetworkCallback?.let { cb ->
            runCatching { connectivity.unregisterNetworkCallback(cb) }
        }
        defaultNetworkCallback = null
        interfaceListener = null
    }

    private fun startPeriodicProbeLoop(pingUrl: String) {
        probeJob?.cancel()
        probeJob = scope.launch {
            delay(400)
            while (isActive && snapshot.state == VpnState.CONNECTED) {
                if (powerManager.isInteractive) {
                    probeActiveTunnelOnce(pingUrl)
                }
                val intervalMs = if (clients.isNotEmpty()) 25_000L else 60_000L
                delay(intervalMs)
            }
        }
    }

    private suspend fun probeActiveTunnelOnce(pingUrl: String = "http://cp.cloudflare.com/generate_204") {
        val snap = snapshot
        if (snap.state != VpnState.CONNECTED || snap.probePort <= 0) return
        val ms = LatencyProber.measureSocks5HttpRtt(
            socksPort = snap.probePort,
            username = SingBoxConfigCompiler.PROBE_AUTH_USER,
            password = snap.probeSecret,
            targetUrl = pingUrl,
        )
        if (snapshot.state == VpnState.CONNECTED) {
            updateSnapshot(snapshot.copy(latencyMs = ms))
        }
    }

    private fun attachStatusClient() {
        if (statusClient != null || commandServer == null) return
        scope.launch {
            try {
                val opts = CommandClientOptions().apply {
                    addCommand(Libbox.CommandStatus)
                    addCommand(Libbox.CommandLog)
                    statusInterval = 1500L
                }
                val client = Libbox.newCommandClient(
                    object : CommandClientHandler {
                        override fun connected() {}
                        override fun disconnected(message: String?) {}
                        override fun setDefaultLogLevel(level: Int) {}
                        override fun clearLogs() {
                            synchronized(logLock) { logRing.clear() }
                        }

                        override fun writeLogs(messageList: LogIterator?) {
                            if (messageList == null) return
                            var changed = false
                            synchronized(logLock) {
                                while (messageList.hasNext()) {
                                    val entry = messageList.next() ?: continue
                                    val msg = entry.message?.trim() ?: continue
                                    if (msg.isNotEmpty()) {
                                        if (logRing.size >= 150) logRing.removeFirst()
                                        logRing.addLast(msg)
                                        changed = true
                                    }
                                }
                            }
                            if (changed && clients.isNotEmpty()) broadcastLogs()
                        }

                        override fun writeStatus(message: StatusMessage?) {
                            if (message == null || snapshot.state != VpnState.CONNECTED) return
                            val next = snapshot.copy(
                                upSpeedBps = message.uplink,
                                downSpeedBps = message.downlink,
                                upTotalBytes = message.uplinkTotal,
                                downTotalBytes = message.downlinkTotal,
                                memoryBytes = message.memory,
                            )
                            snapshot = next
                            broadcastSnapshotToClients(next)
                            updateForegroundNotification()
                        }

                        override fun writeGroups(message: OutboundGroupIterator?) {}
                        override fun writeOutbounds(message: OutboundGroupItemIterator?) {}
                        override fun initializeClashMode(modeList: StringIterator?, currentMode: String?) {}
                        override fun updateClashMode(newMode: String?) {}
                        override fun writeConnectionEvents(events: ConnectionEvents?) {}
                    },
                    opts,
                )
                client.connect()
                statusClient = client
            } catch (_: Exception) {
            }
        }
    }

    private fun detachStatusClient() {
        val c = statusClient ?: return
        statusClient = null
        scope.launch { runCatching { c.disconnect() } }
    }

    // ─── PlatformInterface (sing-box 1.14.8 libbox) ───

    override fun localDNSTransport(): LocalDNSTransport? = null

    override fun usePlatformAutoDetectInterfaceControl(): Boolean = true

    override fun autoDetectInterfaceControl(fd: Int) {
        if (!protect(fd)) {
            throw IOException("VpnService.protect($fd) returned false")
        }
    }

    override fun openTun(options: TunOptions): Int {
        val builder = Builder()
            .setSession("LoneShield")
            .setMtu(options.getMTU().coerceIn(1280, 1500))

        val v4Addrs = options.getInet4Address()
        while (v4Addrs.hasNext()) {
            val p = v4Addrs.next() ?: continue
            builder.addAddress(p.address(), p.prefix())
        }
        val v6Addrs = options.getInet6Address()
        while (v6Addrs.hasNext()) {
            val p = v6Addrs.next() ?: continue
            builder.addAddress(p.address(), p.prefix())
        }

        if (options.getAutoRoute()) {
            var addedAnyV4 = false
            val v4Routes = options.getInet4RouteRange()
            while (v4Routes.hasNext()) {
                val r = v4Routes.next() ?: continue
                builder.addRoute(r.address(), r.prefix())
                addedAnyV4 = true
            }
            if (!addedAnyV4) builder.addRoute("0.0.0.0", 0)

            val v6Routes = options.getInet6RouteRange()
            while (v6Routes.hasNext()) {
                val r = v6Routes.next() ?: continue
                builder.addRoute(r.address(), r.prefix())
            }

            runCatching {
                val dnsIter = options.getDNSServerAddress()
                while (dnsIter.hasNext()) {
                    val d = dnsIter.next()
                    if (!d.isNullOrBlank()) builder.addDnsServer(d)
                }
            }

            val inc = collectStrings(options.getIncludePackage())
            val exc = collectStrings(options.getExcludePackage())
            if (inc.isNotEmpty()) {
                for (pkg in inc) {
                    if (pkg != packageName) runCatching { builder.addAllowedApplication(pkg) }
                }
            } else {
                runCatching { builder.addDisallowedApplication(packageName) }
                for (pkg in exc) {
                    if (pkg != packageName) runCatching { builder.addDisallowedApplication(pkg) }
                }
            }
        }

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            builder.setMetered(false)
        }

        val pfd = builder.establish() ?: throw IOException("Android VPN permission not granted")
        tunPfd = pfd
        return pfd.fd
    }

    override fun findConnectionOwner(
        ipProtocol: Int,
        sourceAddress: String?,
        sourcePort: Int,
        destinationAddress: String?,
        destinationPort: Int,
    ): ConnectionOwner {
        val owner = ConnectionOwner()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q && !sourceAddress.isNullOrBlank() && !destinationAddress.isNullOrBlank()) {
            runCatching {
                val uid = connectivity.getConnectionOwnerUid(
                    ipProtocol,
                    InetSocketAddress(sourceAddress, sourcePort),
                    InetSocketAddress(destinationAddress, destinationPort),
                )
                if (uid >= 0) {
                    owner.userId = uid
                    val pkgs = packageManager.getPackagesForUid(uid)?.toList().orEmpty()
                    if (pkgs.isNotEmpty()) {
                        owner.setAndroidPackageNames(SimpleStringIterator(pkgs))
                    }
                }
            }
        }
        return owner
    }

    override fun startDefaultInterfaceMonitor(listener: InterfaceUpdateListener) {
        interfaceListener = listener
        val activeNet = connectivity.activeNetwork
        if (activeNet != null) notifyDefaultNetwork(activeNet, listener)

        val cb = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) {
                notifyDefaultNetwork(network, listener)
            }

            override fun onLinkPropertiesChanged(network: Network, linkProperties: LinkProperties) {
                notifyDefaultNetwork(network, listener)
            }

            override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) {
                notifyDefaultNetwork(network, listener)
            }

            override fun onLost(network: Network) {
                val fallback = connectivity.activeNetwork
                if (fallback != null) notifyDefaultNetwork(fallback, listener)
                else listener.updateDefaultInterface("", -1, false, false)
            }
        }
        defaultNetworkCallback = cb
        val req = NetworkRequest.Builder()
            .addCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
            .addCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN)
            .build()
        runCatching { connectivity.registerNetworkCallback(req, cb) }
    }

    override fun closeDefaultInterfaceMonitor(listener: InterfaceUpdateListener?) {
        defaultNetworkCallback?.let { runCatching { connectivity.unregisterNetworkCallback(it) } }
        defaultNetworkCallback = null
        interfaceListener = null
    }

    private fun notifyDefaultNetwork(network: Network, listener: InterfaceUpdateListener) {
        val lp = connectivity.getLinkProperties(network) ?: return
        val name = lp.interfaceName ?: return
        val caps = connectivity.getNetworkCapabilities(network)
        val isExpensive = caps?.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED) == false
        val idx = runCatching { java.net.NetworkInterface.getByName(name)?.index ?: -1 }.getOrDefault(-1)
        if (idx >= 0) {
            listener.updateDefaultInterface(name, idx, isExpensive, false)
        }
    }

    override fun getInterfaces(): NetworkInterfaceIterator {
        val list = mutableListOf<NetworkInterface>()
        val nets = connectivity.allNetworks
        for (net in nets) {
            val lp = connectivity.getLinkProperties(net) ?: continue
            val name = lp.interfaceName ?: continue
            val caps = connectivity.getNetworkCapabilities(net) ?: continue
            if (caps.hasTransport(NetworkCapabilities.TRANSPORT_VPN)) continue
            val jni = runCatching { java.net.NetworkInterface.getByName(name) }.getOrNull() ?: continue
            val boxIface = NetworkInterface().apply {
                index = jni.index
                setMTU(jni.mtu.takeIf { it > 0 } ?: 1500)
                this.name = name
                val addrs = lp.linkAddresses.map { "${it.address.hostAddress}/${it.prefixLength}" }
                addresses = SimpleStringIterator(addrs)
                setDNSServer(SimpleStringIterator(lp.dnsServers.mapNotNull { it.hostAddress }))
                metered = !caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)
                type = when {
                    caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) -> Libbox.InterfaceTypeWIFI
                    caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) -> Libbox.InterfaceTypeCellular
                    caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) -> Libbox.InterfaceTypeEthernet
                    else -> Libbox.InterfaceTypeOther
                }
            }
            list.add(boxIface)
        }
        return SimpleNetworkInterfaceIterator(list)
    }

    override fun underNetworkExtension(): Boolean = false
    override fun includeAllNetworks(): Boolean = false
    override fun readWIFIState(): WIFIState? = null
    override fun clearDNSCache() {}
    override fun sendNotification(notification: Notification?) {}
    override fun cancelNotification(identifier: String?, typeID: Int) {}
    override fun startNeighborMonitor(listener: NeighborUpdateListener?) {}
    override fun closeNeighborMonitor(listener: NeighborUpdateListener?) {}
    override fun registerMyInterface(name: String?) {}
    override fun usePlatformShell(): Boolean = false
    override fun checkPlatformShell() { throw UnsupportedOperationException() }
    override fun openShellSession(
        user: PlatformUser?,
        command: String?,
        environ: StringIterator?,
        term: String?,
        rows: Int,
        cols: Int,
    ): ShellSession { throw UnsupportedOperationException() }
    override fun lookupUser(username: String?): PlatformUser { throw UnsupportedOperationException() }
    override fun lookupSFTPServer(): String = ""
    override fun readSystemSSHHostKey(): String = ""
    override fun tailscaleHostname(): String = ""
    override fun usePlatformBridge(): Boolean = false
    override fun createBridge(options: BridgeOptions?): BridgeSession { throw UnsupportedOperationException() }

    // ─── CommandServerHandler ───

    override fun serviceStop() {
        scope.launch { stopTunnel(stopSelfAfter = true) }
    }

    override fun serviceReload() {
        scope.launch { startTunnel() }
    }

    override fun getSystemProxyStatus(): SystemProxyStatus =
        SystemProxyStatus().apply {
            available = false
            enabled = false
        }

    override fun setSystemProxyEnabled(enabled: Boolean) {}
    override fun triggerNativeCrash() {}
    override fun writeDebugMessage(message: String?) {
        if (!message.isNullOrBlank()) appendLog(message)
    }
    override fun connectSSHAgent(): Int = -1

    // ─── Helpers ───

    private fun buildSplitPackageLists(
        mode: AppSplitMode,
        whitelist: List<String>,
        excluded: List<String>,
        enabledPacks: List<String>,
    ): Pair<List<String>, List<String>> {
        if (mode == AppSplitMode.ONLY_SELECTED && whitelist.isNotEmpty()) {
            return whitelist.filter { it != packageName }.distinct() to emptyList()
        }
        val exc = LinkedHashSet<String>()
        exc.add(packageName)
        exc.addAll(excluded)
        if (enabledPacks.contains("iran_apps")) {
            val pm = packageManager
            for (pkg in RulePacks.IRAN_ANDROID_PACKAGES) {
                val installed = runCatching {
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                        pm.getPackageInfo(pkg, PackageManager.PackageInfoFlags.of(0))
                    } else {
                        @Suppress("DEPRECATION")
                        pm.getPackageInfo(pkg, 0)
                    }
                }.isSuccess
                if (installed) exc.add(pkg)
            }
        }
        return emptyList<String>() to exc.toList()
    }

    private fun resolvePhysicalDnsIpv4(): String? {
        for (net in connectivity.allNetworks) {
            val caps = connectivity.getNetworkCapabilities(net) ?: continue
            if (caps.hasTransport(NetworkCapabilities.TRANSPORT_VPN)) continue
            if (!caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)) continue
            val lp = connectivity.getLinkProperties(net) ?: continue
            val v4 = lp.dnsServers.filterIsInstance<Inet4Address>()
                .firstOrNull { !it.isLoopbackAddress && !it.isAnyLocalAddress }
            if (v4 != null) return v4.hostAddress
        }
        return null
    }

    private fun pickFreeLoopbackPort(): Int = ServerSocket(0).use { it.localPort }

    private fun appendLog(line: String) {
        synchronized(logLock) {
            if (logRing.size >= 150) logRing.removeFirst()
            logRing.addLast(line)
        }
        if (clients.isNotEmpty()) broadcastLogs()
    }

    private fun updateSnapshot(next: VpnStatusSnapshot) {
        snapshot = next
        broadcastSnapshotToClients(next)
        // Notify Quick Settings Tile even when UI process is dead
        sendBroadcast(
            Intent(VpnIpc.ACTION_STATE_BROADCAST).apply {
                setPackage(packageName)
                putExtra("state", next.state.code)
                putExtra("serverName", next.serverName)
            },
        )
    }

    private fun broadcastSnapshotToClients(snap: VpnStatusSnapshot) {
        val dead = mutableListOf<Messenger>()
        for (c in clients) {
            if (!sendSnapshotTo(c, snap)) dead.add(c)
        }
        clients.removeAll(dead.toSet())
    }

    private fun sendSnapshotTo(target: Messenger, snap: VpnStatusSnapshot = snapshot): Boolean =
        runCatching {
            val msg = Message.obtain(null, VpnIpc.MSG_STATUS_UPDATE).apply { data = snap.toBundle() }
            target.send(msg)
            true
        }.getOrDefault(false)

    private fun broadcastLogs() {
        val arr = synchronized(logLock) { ArrayList(logRing) }
        val dead = mutableListOf<Messenger>()
        for (c in clients) {
            val ok = runCatching {
                val msg = Message.obtain(null, VpnIpc.MSG_LOGS_UPDATE).apply {
                    data = Bundle().apply { putStringArrayList("logs", arr) }
                }
                c.send(msg)
                true
            }.getOrDefault(false)
            if (!ok) dead.add(c)
        }
        clients.removeAll(dead.toSet())
    }

    private fun sendLogsTo(target: Messenger) {
        val arr = synchronized(logLock) { ArrayList(logRing) }
        runCatching {
            val msg = Message.obtain(null, VpnIpc.MSG_LOGS_UPDATE).apply {
                data = Bundle().apply { putStringArrayList("logs", arr) }
            }
            target.send(msg)
        }
    }

    private fun ensureNotificationChannel() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val nm = getSystemService(NotificationManager::class.java)
            val ch = NotificationChannel(CHANNEL_ID, "LoneShield VPN", NotificationManager.IMPORTANCE_LOW).apply {
                setShowBadge(false)
                enableLights(false)
                enableVibration(false)
            }
            nm.createNotificationChannel(ch)
        }
    }

    private fun startForegroundCompat(notification: android.app.Notification) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            startForeground(NOTIF_ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE)
        } else {
            startForeground(NOTIF_ID, notification)
        }
    }

    private fun updateForegroundNotification() {
        val s = snapshot
        if (!s.state.isActive) return
        val nm = getSystemService(NotificationManager::class.java)
        nm.notify(NOTIF_ID, buildNotification(s.state, s.serverName, s.downSpeedBps, s.upSpeedBps))
    }

    private fun buildNotification(state: VpnState, server: String, downBps: Long, upBps: Long): android.app.Notification {
        val openIntent = PendingIntent.getActivity(
            this, 0,
            Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val stopIntent = PendingIntent.getService(
            this, 1,
            Intent(this, LoneShieldVpnService::class.java).setAction(VpnIpc.ACTION_STOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val title = when (state) {
            VpnState.STARTING -> "LoneShield · Connecting..."
            VpnState.CONNECTED -> "LoneShield · $server"
            else -> "LoneShield"
        }
        val text = if (state == VpnState.CONNECTED) {
            "↓ ${formatSpeed(downBps)}   ↑ ${formatSpeed(upBps)}"
        } else {
            "Establishing encrypted tunnel"
        }
        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title)
            .setContentText(text)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setContentIntent(openIntent)
            .addAction(0, "Disconnect", stopIntent)
            .build()
    }

    private fun collectStrings(iter: StringIterator?): List<String> {
        if (iter == null) return emptyList()
        val out = mutableListOf<String>()
        while (iter.hasNext()) {
            val v = iter.next()
            if (!v.isNullOrBlank()) out.add(v)
        }
        return out
    }

    private class SimpleStringIterator(private val items: List<String>) : StringIterator {
        private var idx = 0
        override fun len(): Int = items.size
        override fun hasNext(): Boolean = idx < items.size
        override fun next(): String = if (idx < items.size) items[idx++] else ""
    }

    private class SimpleNetworkInterfaceIterator(private val items: List<NetworkInterface>) : NetworkInterfaceIterator {
        private var idx = 0
        override fun hasNext(): Boolean = idx < items.size
        override fun next(): NetworkInterface = items[idx++]
    }

    companion object {
        private const val CHANNEL_ID = "loneshield_vpn"
        private const val NOTIF_ID = 1001
    }
}
