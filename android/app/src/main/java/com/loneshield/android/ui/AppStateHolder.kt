package com.loneshield.android.ui

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.Message
import android.os.Messenger
import androidx.core.content.ContextCompat
import com.loneshield.android.core.ApkUpdater
import com.loneshield.android.core.DatasetManager
import com.loneshield.android.core.DatasetStatus
import com.loneshield.android.core.DiagnosticsReport
import com.loneshield.android.core.DiagnosticsRunner
import com.loneshield.android.core.LatencyProber
import com.loneshield.android.core.RulePacks
import com.loneshield.android.core.UpdateInfo
import com.loneshield.android.model.AppSettings
import com.loneshield.android.model.PersistedState
import com.loneshield.android.model.RoutingRule
import com.loneshield.android.model.RuleAction
import com.loneshield.android.model.RuleKind
import com.loneshield.android.model.ServerNode
import com.loneshield.android.model.Subscription
import com.loneshield.android.model.newId
import com.loneshield.android.parser.ImportParser
import com.loneshield.android.parser.SubscriptionFetcher
import com.loneshield.android.state.BackupCrypto
import com.loneshield.android.state.StateStore
import com.loneshield.android.vpn.LoneShieldVpnService
import com.loneshield.android.vpn.VpnIpc
import com.loneshield.android.vpn.VpnState
import com.loneshield.android.vpn.VpnStatusSnapshot
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

data class InstalledAppItem(
    val packageName: String,
    val label: String,
    val isSystem: Boolean,
    val isIranian: Boolean,
)

data class UiState(
    val persisted: PersistedState = PersistedState(),
    val vpn: VpnStatusSnapshot = VpnStatusSnapshot(),
    val datasets: DatasetStatus = DatasetStatus(false, null, null, null),
    val latencies: Map<String, Long?> = emptyMap(),
    val logs: List<String> = emptyList(),
    val diagnostics: DiagnosticsReport? = null,
    val publicIp: Pair<String, String?>? = null,
    val updateInfo: UpdateInfo? = null,
    val updateProgress: Float? = null,
    val busyTag: String? = null,
    val toastMessage: String? = null,
    val installedApps: List<InstalledAppItem> = emptyList(),
    val loadingApps: Boolean = false,
)

/**
 * Lean UI-process state holder:
 * - Zero `libbox` / Go runtime loaded in this process!
 * - Binds to `:vpn` ONLY while Activity is visible (`onStart`..`onStop`), releasing IPC & status
 *   streaming cleanly whenever the user leaves the app.
 */
class AppStateHolder(private val appContext: Context) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val store = StateStore(appContext)
    private val datasetMgr = DatasetManager(appContext)

    private val _ui = MutableStateFlow(UiState())
    val ui: StateFlow<UiState> = _ui.asStateFlow()

    private var serviceMessenger: Messenger? = null
    private var bound = false

    private val replyMessenger = Messenger(
        object : Handler(Looper.getMainLooper()) {
            override fun handleMessage(msg: Message) {
                when (msg.what) {
                    VpnIpc.MSG_STATUS_UPDATE -> {
                        val snap = VpnStatusSnapshot.fromBundle(msg.data)
                        val prevConnected = _ui.value.vpn.state == VpnState.CONNECTED
                        _ui.update { it.copy(vpn = snap) }
                        if (!prevConnected && snap.state == VpnState.CONNECTED) {
                            refreshPublicIp()
                        }
                    }
                    VpnIpc.MSG_LOGS_UPDATE -> {
                        val list = msg.data.getStringArrayList("logs").orEmpty()
                        _ui.update { it.copy(logs = list) }
                    }
                }
            }
        },
    )

    private val connection = object : ServiceConnection {
        override fun onServiceConnected(name: ComponentName?, service: IBinder?) {
            serviceMessenger = Messenger(service)
            sendToService(VpnIpc.MSG_REGISTER_CLIENT)
        }

        override fun onServiceDisconnected(name: ComponentName?) {
            serviceMessenger = null
        }
    }

    init {
        scope.launch {
            val (loaded, warn) = withContext(Dispatchers.IO) { store.load() }
            val ds = withContext(Dispatchers.IO) { datasetMgr.status() }
            _ui.update { it.copy(persisted = loaded, datasets = ds, toastMessage = warn) }

            // Background daily dataset refresh (non-blocking)
            if (loaded.settings.autoUpdateDatasets && datasetMgr.needsDailyRefresh()) {
                refreshDatasets(silent = true)
            }
            // Optional startup subscription refresh + ping
            if (loaded.settings.autoRefreshOnStartup && loaded.subscriptions.isNotEmpty()) {
                refreshAllSubscriptions(silent = true, pingAfter = true)
            }
        }
    }

    fun onForeground() {
        if (!bound) {
            val intent = Intent(appContext, LoneShieldVpnService::class.java)
            bound = appContext.bindService(intent, connection, Context.BIND_AUTO_CREATE)
        } else {
            sendToService(VpnIpc.MSG_REGISTER_CLIENT)
        }
    }

    fun onBackground() {
        if (bound) {
            sendToService(VpnIpc.MSG_UNREGISTER_CLIENT)
            runCatching { appContext.unbindService(connection) }
            bound = false
            serviceMessenger = null
        }
    }

    fun clearInstalledAppsCache() {
        // Free PackageManager list memory as soon as the app picker closes
        _ui.update { it.copy(installedApps = emptyList()) }
    }

    /** Called on `onTrimMemory` / backgrounding to minimize UI process RSS. */
    fun trimUiMemory() {
        _ui.update {
            it.copy(
                installedApps = emptyList(),
                logs = emptyList(),
                diagnostics = null,
            )
        }
    }

    fun unlockKillSwitch() {
        val intent = Intent(appContext, LoneShieldVpnService::class.java)
            .setAction(VpnIpc.ACTION_UNLOCK_KILL_SWITCH)
        appContext.startService(intent)
        showToast("Kill Switch unlocked")
    }

    fun destroy() {
        onBackground()
        scope.cancel()
    }

    fun clearToast() {
        _ui.update { it.copy(toastMessage = null) }
    }

    private fun showToast(msg: String) {
        _ui.update { it.copy(toastMessage = msg) }
    }

    private fun sendToService(what: Int) {
        runCatching {
            val msg = Message.obtain(null, what).apply { replyTo = replyMessenger }
            serviceMessenger?.send(msg)
        }
    }

    private fun mutateState(block: (PersistedState) -> PersistedState) {
        val next = block(_ui.value.persisted)
        _ui.update { it.copy(persisted = next) }
        scope.launch(Dispatchers.IO) { store.save(next) }
    }

    fun updateSettings(block: (AppSettings) -> AppSettings) {
        mutateState { it.copy(settings = block(it.settings)) }
    }

    fun startVpn() {
        val intent = Intent(appContext, LoneShieldVpnService::class.java).setAction(VpnIpc.ACTION_START)
        ContextCompat.startForegroundService(appContext, intent)
    }

    fun stopVpn() {
        val intent = Intent(appContext, LoneShieldVpnService::class.java).setAction(VpnIpc.ACTION_STOP)
        appContext.startService(intent)
    }

    fun selectServer(id: String) {
        mutateState { it.copy(activeServerId = id, settings = it.settings.copy(autoSelectFastest = false)) }
        if (_ui.value.vpn.state.isActive) {
            startVpn()
        }
    }

    fun toggleFavorite(id: String) {
        mutateState { st ->
            st.copy(servers = st.servers.map { if (it.id == id) it.copy(favorite = !it.favorite) else it })
        }
    }

    fun updateServer(updated: ServerNode) {
        mutateState { st ->
            st.copy(servers = st.servers.map { if (it.id == updated.id) updated else it })
        }
        showToast("Saved ${updated.name}")
    }

    fun deleteServer(id: String) {
        mutateState { st ->
            val rem = st.servers.filterNot { it.id == id }
            val nextActive = if (st.activeServerId == id) rem.firstOrNull()?.id else st.activeServerId
            st.copy(servers = rem, activeServerId = nextActive)
        }
    }

    fun deleteUnreachableServers() {
        val lats = _ui.value.latencies
        val deadIds = lats.filterValues { it == null }.keys
        if (deadIds.isEmpty()) {
            showToast("No unreachable servers to remove")
            return
        }
        mutateState { st ->
            val rem = st.servers.filterNot { deadIds.contains(it.id) }
            val nextActive = if (rem.any { it.id == st.activeServerId }) st.activeServerId else rem.firstOrNull()?.id
            st.copy(servers = rem, activeServerId = nextActive)
        }
        _ui.update { it.copy(latencies = it.latencies - deadIds) }
        showToast("Removed ${deadIds.size} unreachable server(s)")
    }

    fun deleteLocalServers() {
        mutateState { st ->
            val rem = st.servers.filter { it.subscriptionId != null }
            val nextActive = if (rem.any { it.id == st.activeServerId }) st.activeServerId else rem.firstOrNull()?.id
            st.copy(servers = rem, activeServerId = nextActive)
        }
        showToast("Cleared local servers")
    }

    fun deleteSubscription(subId: String) {
        mutateState { st ->
            val remSubs = st.subscriptions.filterNot { it.id == subId }
            val remServers = st.servers.filterNot { it.subscriptionId == subId }
            val nextActive = if (remServers.any { it.id == st.activeServerId }) st.activeServerId else remServers.firstOrNull()?.id
            st.copy(subscriptions = remSubs, servers = remServers, activeServerId = nextActive)
        }
    }

    fun importInput(rawInput: String, subName: String = "") {
        val trimmed = rawInput.trim()
        if (trimmed.isEmpty()) return
        // Single HTTP(S) URL -> add subscription & fetch
        if ((trimmed.startsWith("http://", true) || trimmed.startsWith("https://", true)) && !trimmed.contains('\n')) {
            scope.launch {
                _ui.update { it.copy(busyTag = "import") }
                try {
                    val subId = newId()
                    val fetched = withContext(Dispatchers.IO) { SubscriptionFetcher.fetch(trimmed, subId) }
                    val name = subName.trim().ifEmpty { fetched.title ?: "Subscription" }
                    val sub = Subscription(id = subId, name = name, url = trimmed)
                    mutateState { st ->
                        val (merged, updatedSub) = SubscriptionFetcher.mergeServers(st.servers, sub, fetched)
                        st.copy(
                            servers = merged,
                            subscriptions = st.subscriptions + updatedSub,
                            activeServerId = st.activeServerId ?: merged.firstOrNull()?.id,
                        )
                    }
                    showToast("Imported ${fetched.servers.size} servers from $name")
                    pingAllServers()
                } catch (e: Exception) {
                    showToast(e.message ?: "Failed to fetch subscription")
                } finally {
                    _ui.update { it.copy(busyTag = null) }
                }
            }
            return
        }

        // Direct URI / Base64 / YAML / JSON import
        val parsed = ImportParser.parseText(trimmed)
        if (parsed.servers.isEmpty()) {
            showToast("No valid servers found in input")
            return
        }
        mutateState { st ->
            val existingKeys = st.servers.map { it.identityKey() }.toHashSet()
            val added = parsed.servers.filter { existingKeys.add(it.identityKey()) }
            val all = st.servers + added
            st.copy(servers = all, activeServerId = st.activeServerId ?: all.firstOrNull()?.id)
        }
        showToast("Imported ${parsed.servers.size} server(s)")
    }

    fun refreshAllSubscriptions(silent: Boolean = false, pingAfter: Boolean = false) {
        val subs = _ui.value.persisted.subscriptions
        if (subs.isEmpty()) return
        scope.launch {
            if (!silent) _ui.update { it.copy(busyTag = "refresh_subs") }
            var okCount = 0
            for (sub in subs) {
                runCatching {
                    val fetched = withContext(Dispatchers.IO) { SubscriptionFetcher.fetch(sub.url, sub.id) }
                    mutateState { st ->
                        val (merged, updatedSub) = SubscriptionFetcher.mergeServers(st.servers, sub, fetched)
                        st.copy(
                            servers = merged,
                            subscriptions = st.subscriptions.map { if (it.id == sub.id) updatedSub else it },
                            activeServerId = if (merged.any { it.id == st.activeServerId }) st.activeServerId else merged.firstOrNull()?.id,
                        )
                    }
                    okCount++
                }
            }
            if (!silent) {
                _ui.update { it.copy(busyTag = null) }
                showToast("Updated $okCount / ${subs.size} subscription(s)")
            }
            if (pingAfter) pingAllServers()
        }
    }

    fun pingSingleServer(node: ServerNode) {
        scope.launch {
            val ms = LatencyProber.measureTcpPing(node)
            _ui.update { it.copy(latencies = it.latencies + (node.id to ms)) }
        }
    }

    fun refreshSingleSubscription(subId: String, pingAfter: Boolean = true) {
        val sub = _ui.value.persisted.subscriptions.find { it.id == subId } ?: return
        scope.launch {
            _ui.update { it.copy(busyTag = "sub-$subId") }
            try {
                val fetched = withContext(Dispatchers.IO) { SubscriptionFetcher.fetch(sub.url, sub.id) }
                mutateState { st ->
                    val (merged, updatedSub) = SubscriptionFetcher.mergeServers(st.servers, sub, fetched)
                    st.copy(
                        servers = merged,
                        subscriptions = st.subscriptions.map { if (it.id == sub.id) updatedSub else it },
                        activeServerId = if (merged.any { it.id == st.activeServerId }) st.activeServerId else merged.firstOrNull()?.id,
                    )
                }
                showToast("Updated ${sub.name} (${fetched.servers.size} servers)")
                if (pingAfter) {
                    val subNodes = _ui.value.persisted.servers.filter { it.subscriptionId == subId }
                    pingServers(subNodes, tag = "ping-sub-$subId")
                }
            } catch (e: Exception) {
                showToast(e.message ?: "Failed to update ${sub.name}")
            } finally {
                _ui.update { it.copy(busyTag = null) }
            }
        }
    }

    fun pingServers(nodes: List<ServerNode>, tag: String = "ping_all") {
        if (nodes.isEmpty()) return
        scope.launch {
            _ui.update { it.copy(busyTag = tag) }
            LatencyProber.measureBatchTcpPings(nodes) { id, ms ->
                _ui.update { it.copy(latencies = it.latencies + (id to ms)) }
            }
            _ui.update { it.copy(busyTag = null) }
        }
    }

    fun pingAllServers() {
        pingServers(_ui.value.persisted.servers, tag = "ping_all")
    }

    fun selectFastestCached() {
        val bestId = _ui.value.latencies.entries
            .filter { it.value != null && _ui.value.persisted.servers.any { s -> s.id == it.key } }
            .minByOrNull { it.value!! }?.key
        if (bestId != null) {
            selectServer(bestId)
            showToast("Selected fastest server")
        } else {
            pingAllServers()
        }
    }

    fun probeActiveTunnel() {
        sendToService(VpnIpc.MSG_PROBE_ACTIVE)
    }

    fun addRule(kind: RuleKind, rawValue: String, action: RuleAction) {
        val value = rawValue.trim().lowercase().removePrefix("https://").removePrefix("http://").substringBefore('/')
        if (value.isEmpty()) return
        mutateState { st ->
            st.copy(rules = st.rules + RoutingRule(kind = kind, value = value, action = action))
        }
    }

    fun deleteRule(id: String) {
        mutateState { st -> st.copy(rules = st.rules.filterNot { it.id == id }) }
    }

    fun togglePack(packId: String) {
        updateSettings { s ->
            val next = if (s.enabledPacks.contains(packId)) s.enabledPacks - packId else s.enabledPacks + packId
            s.copy(enabledPacks = next)
        }
    }

    fun refreshDatasets(silent: Boolean = false) {
        scope.launch {
            if (!silent) _ui.update { it.copy(busyTag = "datasets") }
            val res = runCatching { withContext(Dispatchers.IO) { datasetMgr.update(_ui.value.persisted.settings) } }
            res.onSuccess { ds ->
                _ui.update { it.copy(datasets = ds) }
                if (!silent) showToast("Iran GeoIP/GeoSite datasets updated")
            }.onFailure { e ->
                if (!silent) showToast(e.message ?: "Dataset update failed")
            }
            if (!silent) _ui.update { it.copy(busyTag = null) }
        }
    }

    fun loadInstalledAppsLazy() {
        if (_ui.value.installedApps.isNotEmpty() || _ui.value.loadingApps) return
        scope.launch {
            _ui.update { it.copy(loadingApps = true) }
            val apps = withContext(Dispatchers.IO) {
                val pm = appContext.packageManager
                val list = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    pm.getInstalledApplications(PackageManager.ApplicationInfoFlags.of(0))
                } else {
                    @Suppress("DEPRECATION")
                    pm.getInstalledApplications(0)
                }
                list.asSequence()
                    .filter { it.packageName != appContext.packageName }
                    .map { info ->
                        val label = runCatching { pm.getApplicationLabel(info).toString() }.getOrDefault(info.packageName)
                        val isSys = (info.flags and ApplicationInfo.FLAG_SYSTEM) != 0
                        InstalledAppItem(
                            packageName = info.packageName,
                            label = label,
                            isSystem = isSys,
                            isIranian = RulePacks.IRAN_ANDROID_PACKAGES.contains(info.packageName),
                        )
                    }
                    .sortedWith(compareBy<InstalledAppItem>({ it.isSystem }, { it.label.lowercase() }))
                    .toList()
            }
            _ui.update { it.copy(installedApps = apps, loadingApps = false) }
        }
    }

    fun requestLogs() = sendToService(VpnIpc.MSG_REQUEST_LOGS)
    fun clearLogs() = sendToService(VpnIpc.MSG_CLEAR_LOGS)

    fun refreshPublicIp() {
        scope.launch {
            val info = DiagnosticsRunner.fetchPublicIp()
            _ui.update { it.copy(publicIp = info) }
        }
    }

    fun runDiagnostics() {
        scope.launch {
            _ui.update { it.copy(busyTag = "diagnostics") }
            val report = DiagnosticsRunner.runAll(_ui.value.datasets.ready, _ui.value.vpn.state == VpnState.CONNECTED)
            _ui.update {
                it.copy(
                    diagnostics = report,
                    publicIp = report.publicIp?.let { ip -> ip to report.countryCode } ?: it.publicIp,
                    busyTag = null,
                )
            }
        }
    }

    fun exportBackupToUri(uri: Uri, password: String) {
        scope.launch {
            _ui.update { it.copy(busyTag = "backup") }
            val res = runCatching {
                val blob = withContext(Dispatchers.Default) {
                    BackupCrypto.encryptBackup(_ui.value.persisted, password)
                }
                withContext(Dispatchers.IO) {
                    appContext.contentResolver.openOutputStream(uri)?.use { it.write(blob) }
                        ?: throw IllegalStateException("Cannot open output file")
                }
            }
            _ui.update { it.copy(busyTag = null) }
            showToast(res.fold({ "Encrypted backup saved (.lsbackup)" }, { it.message ?: "Backup failed" }))
        }
    }

    fun importBackupFromUri(uri: Uri, password: String) {
        scope.launch {
            _ui.update { it.copy(busyTag = "backup") }
            val res = runCatching {
                val blob = withContext(Dispatchers.IO) {
                    appContext.contentResolver.openInputStream(uri)?.use { it.readBytes() }
                        ?: throw IllegalStateException("Cannot read backup file")
                }
                val restored = withContext(Dispatchers.Default) {
                    BackupCrypto.decryptBackup(blob, password)
                }
                withContext(Dispatchers.IO) { store.save(restored) }
                _ui.update { it.copy(persisted = restored) }
                restored
            }
            _ui.update { it.copy(busyTag = null) }
            showToast(res.fold({ "Restored ${it.servers.size} servers from backup!" }, { it.message ?: "Restore failed" }))
        }
    }

    fun checkForUpdates() {
        scope.launch {
            _ui.update { it.copy(busyTag = "update") }
            val res = runCatching { ApkUpdater.checkLatest() }
            res.onSuccess { info ->
                _ui.update { it.copy(updateInfo = info, busyTag = null) }
                if (!info.updateAvailable) showToast("LoneShield v${info.currentVersion} is up to date")
            }.onFailure { e ->
                _ui.update { it.copy(busyTag = null) }
                showToast(e.message ?: "Update check failed")
            }
        }
    }

    fun downloadAndInstallUpdate(info: UpdateInfo) {
        val apkUrl = info.apkUrl ?: return
        val shaUrl = info.sha256Url ?: run {
            showToast("Release is missing required .sha256 checksum")
            return
        }
        scope.launch {
            _ui.update { it.copy(updateProgress = 0.01f) }
            val res = runCatching {
                val apk = ApkUpdater.downloadAndVerifyApk(appContext, apkUrl, shaUrl) { p ->
                    _ui.update { it.copy(updateProgress = p) }
                }
                appContext.startActivity(ApkUpdater.buildInstallIntent(appContext, apk))
            }
            _ui.update { it.copy(updateProgress = null) }
            res.onFailure { e -> showToast(e.message ?: "Update download failed") }
        }
    }
}
