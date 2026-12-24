package com.loneshield.android.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.loneshield.android.core.CountryFlags
import com.loneshield.android.model.PingMode
import com.loneshield.android.model.ProtocolConfig
import com.loneshield.android.model.ServerNode
import com.loneshield.android.model.Subscription
import com.loneshield.android.parser.UriParser
import com.loneshield.android.ui.AppStateHolder
import com.loneshield.android.ui.UiState
import com.loneshield.android.ui.components.LsIcons
import com.loneshield.android.ui.components.QrCodeImage
import com.loneshield.android.ui.i18n.formatBytes
import com.loneshield.android.ui.i18n.tr
import com.loneshield.android.ui.theme.LocalLoneShieldPalette

private enum class ConfigSortMode {
    PING,
    NAME,
    DEFAULT;

    fun next(): ConfigSortMode = when (this) {
        PING -> NAME
        NAME -> DEFAULT
        DEFAULT -> PING
    }
}

/**
 * V2Box-inspired Configs screen:
 * - Top circular QR button + combined `[+ | ≡]` pill
 * - Bold `Configs` title + `SORT BY: Ping` | `Ping All ⚙` toolbar
 * - Collapsible `Local (N)` & `Subscription (N)` cards with refresh, quota bar, days left,
 *   per-group speedometer ping, and `...` menu
 * - 3-part server rows: vertical rotated protocol badge + flag/name/masked-address/solid ping pill +
 *   circular Edit (pencil) & Share (arrow) buttons
 * - Pinned bottom `[QR Code]` & `[Clipboard]` quick-import bar right above the floating capsule nav
 */
@Composable
fun ServersScreen(
    state: UiState,
    holder: AppStateHolder,
    onRequestScanQr: () -> Unit,
) {
    val pal = LocalLoneShieldPalette.current
    val clipboard = LocalClipboardManager.current

    var sortMode by remember { mutableStateOf(ConfigSortMode.PING) }
    var showAddDialog by remember { mutableStateOf(false) }
    var showTopMenu by remember { mutableStateOf(false) }
    var showPingSettings by remember { mutableStateOf(false) }
    var editNode by remember { mutableStateOf<ServerNode?>(null) }
    var shareNode by remember { mutableStateOf<ServerNode?>(null) }

    val expandedGroups = remember { mutableStateMapOf<String, Boolean>() }

    // Group servers: Local (subscriptionId == null) + each Subscription
    val localNodesRaw = remember(state.persisted.servers) {
        state.persisted.servers.filter { it.subscriptionId == null }
    }
    val subNodesMap = remember(state.persisted.servers, state.persisted.subscriptions) {
        state.persisted.subscriptions.associate { sub ->
            sub.id to state.persisted.servers.filter { it.subscriptionId == sub.id }
        }
    }

    // Auto-expand the group that contains the active server (or first subscription if non-empty)
    LaunchedEffect(state.persisted.subscriptions.size, localNodesRaw.size) {
        if (expandedGroups.isEmpty()) {
            val active = state.persisted.servers.find { it.id == state.persisted.activeServerId }
            if (active?.subscriptionId != null) {
                expandedGroups["sub-${active.subscriptionId}"] = true
            } else if (state.persisted.subscriptions.isNotEmpty()) {
                expandedGroups["sub-${state.persisted.subscriptions.first().id}"] = true
            } else if (localNodesRaw.isNotEmpty()) {
                expandedGroups["local"] = true
            }
        }
    }

    fun sortNodes(nodes: List<ServerNode>): List<ServerNode> = when (sortMode) {
        ConfigSortMode.PING -> nodes.sortedWith(
            compareBy<ServerNode> { state.latencies[it.id] ?: Long.MAX_VALUE }
                .thenBy { CountryFlags.cleanName(it.name).lowercase() },
        )
        ConfigSortMode.NAME -> nodes.sortedBy { CountryFlags.cleanName(it.name).lowercase() }
        ConfigSortMode.DEFAULT -> nodes
    }

    val localNodes = remember(localNodesRaw, sortMode, state.latencies) { sortNodes(localNodesRaw) }

    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(pal.bg)
            .statusBarsPadding(),
    ) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(horizontal = 14.dp),
        ) {
            Spacer(Modifier.height(6.dp))

            // ─── Top Bar: Left Circular QR + Right `[+ | ≡]` Pill ───
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Box(
                    modifier = Modifier
                        .size(44.dp)
                        .clip(CircleShape)
                        .background(pal.surface)
                        .border(1.dp, pal.border, CircleShape)
                        .clickable { onRequestScanQr() },
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(
                        imageVector = LsIcons.QrCode,
                        contentDescription = tr("Scan QR", "اسکن QR"),
                        tint = pal.text,
                        modifier = Modifier.size(21.dp),
                    )
                }

                Box {
                    Row(
                        modifier = Modifier
                            .height(44.dp)
                            .clip(RoundedCornerShape(50))
                            .background(pal.surface)
                            .border(1.dp, pal.border, RoundedCornerShape(50))
                            .padding(horizontal = 6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Box(
                            modifier = Modifier
                                .size(38.dp)
                                .clip(CircleShape)
                                .clickable { showAddDialog = true },
                            contentAlignment = Alignment.Center,
                        ) {
                            Icon(
                                imageVector = LsIcons.Plus,
                                contentDescription = tr("Add Config", "افزودن کانفیگ"),
                                tint = pal.text,
                                modifier = Modifier.size(22.dp),
                            )
                        }
                        Spacer(Modifier.width(8.dp))
                        Box(
                            modifier = Modifier
                                .size(38.dp)
                                .clip(CircleShape)
                                .clickable { showTopMenu = true },
                            contentAlignment = Alignment.Center,
                        ) {
                            Icon(
                                imageVector = LsIcons.MenuList,
                                contentDescription = tr("More", "منو"),
                                tint = pal.text,
                                modifier = Modifier.size(22.dp),
                            )
                        }
                    }

                    DropdownMenu(
                        expanded = showTopMenu,
                        onDismissRequest = { showTopMenu = false },
                        modifier = Modifier.background(pal.surfaceElevated),
                    ) {
                        DropdownMenuItem(
                            text = { Text(tr("Update All Subscriptions", "آپدیت همه اشتراک‌ها"), color = pal.text) },
                            onClick = {
                                showTopMenu = false
                                holder.refreshAllSubscriptions(pingAfter = true)
                            },
                        )
                        DropdownMenuItem(
                            text = { Text(tr("Select Fastest Server", "انتخاب سریع‌ترین سرور"), color = pal.text) },
                            onClick = {
                                showTopMenu = false
                                holder.selectFastestCached()
                            },
                        )
                        DropdownMenuItem(
                            text = { Text(tr("Remove Unreachable Servers", "حذف سرورهای بدون پاسخ"), color = pal.danger) },
                            onClick = {
                                showTopMenu = false
                                holder.deleteUnreachableServers()
                            },
                        )
                    }
                }
            }

            Spacer(Modifier.height(14.dp))

            // ─── Big Bold Header ("Configs" / "سرورها") ───
            Text(
                text = tr("Configs", "سرورها"),
                color = pal.text,
                fontSize = 30.sp,
                fontWeight = FontWeight.Bold,
                lineHeight = 36.sp,
            )

            Spacer(Modifier.height(10.dp))

            // ─── Sort & Ping All Toolbar ───
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 2.dp, vertical = 4.dp),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Row(
                    modifier = Modifier
                        .clip(RoundedCornerShape(8.dp))
                        .clickable { sortMode = sortMode.next() }
                        .padding(vertical = 4.dp, horizontal = 2.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Text(
                        text = tr("SORT BY:", "مرتب‌سازی:"),
                        color = pal.primaryBright,
                        fontSize = 12.5.sp,
                        fontWeight = FontWeight.SemiBold,
                    )
                    val sortLabel = when (sortMode) {
                        ConfigSortMode.PING -> tr("Ping", "پینگ")
                        ConfigSortMode.NAME -> tr("Name", "نام")
                        ConfigSortMode.DEFAULT -> tr("Default", "پیش‌فرض")
                    }
                    Text(
                        text = sortLabel,
                        color = pal.text,
                        fontSize = 13.5.sp,
                        fontWeight = FontWeight.SemiBold,
                    )
                }

                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Text(
                        text = if (state.busyTag == "ping_all") tr("Pinging...", "تست پینگ...") else tr("Ping All", "تست همه"),
                        color = pal.primaryBright,
                        fontSize = 14.sp,
                        fontWeight = FontWeight.SemiBold,
                        modifier = Modifier
                            .clip(RoundedCornerShape(8.dp))
                            .clickable { holder.pingAllServers() }
                            .padding(horizontal = 4.dp, vertical = 4.dp),
                    )
                    Icon(
                        imageVector = LsIcons.SettingsGear,
                        contentDescription = tr("Ping Settings", "تنظیمات پینگ"),
                        tint = pal.textMuted,
                        modifier = Modifier
                            .size(20.dp)
                            .clickable { showPingSettings = true },
                    )
                }
            }

            Spacer(Modifier.height(6.dp))

            // ─── Collapsible Groups + Server List ───
            LazyColumn(
                modifier = Modifier
                    .weight(1f)
                    .fillMaxWidth(),
                contentPadding = PaddingValues(bottom = 152.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                // 1) Local Group Card
                val localExpanded = expandedGroups["local"] == true
                item(key = "group-local") {
                    LocalGroupHeaderCard(
                        count = localNodes.size,
                        expanded = localExpanded,
                        isPinging = state.busyTag == "ping-local",
                        onToggleExpand = { expandedGroups["local"] = !localExpanded },
                        onPingGroup = { holder.pingServers(localNodes, tag = "ping-local") },
                        onAddManual = { showAddDialog = true },
                        onPasteClipboard = { clipboard.getText()?.text?.let { holder.importInput(it) } },
                        onClearLocal = { holder.deleteLocalServers() },
                    )
                }

                if (localExpanded) {
                    items(localNodes, key = { "loc-${it.id}" }) { node ->
                        V2BoxServerRow(
                            node = node,
                            isSelected = node.id == state.persisted.activeServerId,
                            hasPing = state.latencies.containsKey(node.id),
                            pingMs = state.latencies[node.id],
                            onSelect = { holder.selectServer(node.id) },
                            onPing = { holder.pingSingleServer(node) },
                            onEdit = { editNode = node },
                            onShare = { shareNode = node },
                        )
                    }
                }

                // 2) Subscription Group Cards
                for (sub in state.persisted.subscriptions) {
                    val key = "sub-${sub.id}"
                    val subExpanded = expandedGroups[key] == true
                    val nodesForSub = sortNodes(subNodesMap[sub.id].orEmpty())

                    item(key = "header-$key") {
                        SubscriptionGroupHeaderCard(
                            sub = sub,
                            count = nodesForSub.size,
                            expanded = subExpanded,
                            isRefreshing = state.busyTag == "sub-${sub.id}" || state.busyTag == "refresh_subs",
                            isPinging = state.busyTag == "ping-sub-${sub.id}",
                            onToggleExpand = { expandedGroups[key] = !subExpanded },
                            onRefresh = { holder.refreshSingleSubscription(sub.id) },
                            onPingGroup = { holder.pingServers(nodesForSub, tag = "ping-sub-${sub.id}") },
                            onCopyUrl = { clipboard.setText(AnnotatedString(sub.url)) },
                            onDelete = { holder.deleteSubscription(sub.id) },
                        )
                    }

                    if (subExpanded) {
                        items(nodesForSub, key = { "subnode-${it.id}" }) { node ->
                            V2BoxServerRow(
                                node = node,
                                isSelected = node.id == state.persisted.activeServerId,
                                hasPing = state.latencies.containsKey(node.id),
                                pingMs = state.latencies[node.id],
                                onSelect = { holder.selectServer(node.id) },
                                onPing = { holder.pingSingleServer(node) },
                                onEdit = { editNode = node },
                                onShare = { shareNode = node },
                            )
                        }
                    }
                }
            }
        }

        // ─── Pinned Bottom Quick-Import Bar (`QR Code` | `Clipboard`) Above Floating Nav ───
        Row(
            modifier = Modifier
                .align(Alignment.BottomCenter)
                .navigationBarsPadding()
                .fillMaxWidth()
                .padding(start = 14.dp, end = 14.dp, bottom = 84.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            QuickImportPill(
                icon = LsIcons.QrCode,
                label = tr("QR Code", "اسکن QR"),
                modifier = Modifier.weight(1f),
                onClick = onRequestScanQr,
            )
            QuickImportPill(
                icon = LsIcons.Paste,
                label = tr("Clipboard", "کلیپ‌بورد"),
                modifier = Modifier.weight(1f),
                onClick = {
                    val txt = clipboard.getText()?.text
                    if (!txt.isNullOrBlank()) holder.importInput(txt)
                    else showAddDialog = true
                },
            )
        }
    }

    // ─── Add Config / Subscription Dialog ───
    if (showAddDialog) {
        var inputText by remember { mutableStateOf("") }
        var nameText by remember { mutableStateOf("") }
        AlertDialog(
            onDismissRequest = { showAddDialog = false },
            containerColor = pal.surface,
            title = { Text(tr("Add Subscription or Config", "افزودن اشتراک یا کانفیگ"), color = pal.text) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedTextField(
                        value = nameText,
                        onValueChange = { nameText = it },
                        placeholder = { Text(tr("Subscription name (optional)", "نام اشتراک (اختیاری)")) },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    OutlinedTextField(
                        value = inputText,
                        onValueChange = { inputText = it },
                        placeholder = { Text(tr("Paste https:// subscription, vless://, YAML, or JSON", "لینک اشتراک، کانفیگ، YAML یا JSON را وارد کنید")) },
                        minLines = 3,
                        maxLines = 6,
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
            },
            confirmButton = {
                Button(
                    onClick = {
                        holder.importInput(inputText, nameText)
                        showAddDialog = false
                    },
                    colors = ButtonDefaults.buttonColors(containerColor = pal.primary),
                ) {
                    Text(tr("Import", "افزودن"), color = Color.White)
                }
            },
            dismissButton = {
                TextButton(onClick = { showAddDialog = false }) {
                    Text(tr("Cancel", "لغو"), color = pal.textMuted)
                }
            },
        )
    }

    // ─── Ping Quick Options Dialog (Gear Icon) ───
    if (showPingSettings) {
        val settings = state.persisted.settings
        AlertDialog(
            onDismissRequest = { showPingSettings = false },
            containerColor = pal.surface,
            title = { Text(tr("Ping & Selection Options", "تنظیمات پینگ و انتخاب"), color = pal.text) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                        SegmentPill(
                            label = "Real Delay",
                            selected = settings.pingMode == PingMode.REAL_DELAY,
                            modifier = Modifier.weight(1f),
                        ) { holder.updateSettings { it.copy(pingMode = PingMode.REAL_DELAY) } }
                        SegmentPill(
                            label = "TCPing",
                            selected = settings.pingMode == PingMode.TCP,
                            modifier = Modifier.weight(1f),
                        ) { holder.updateSettings { it.copy(pingMode = PingMode.TCP) } }
                    }
                    QuickSwitchRow(
                        title = tr("Auto Fastest Server", "انتخاب خودکار سریع‌ترین"),
                        checked = settings.autoSelectFastest,
                        onCheckedChange = { on -> holder.updateSettings { it.copy(autoSelectFastest = on) } },
                    )
                }
            },
            confirmButton = {
                TextButton(onClick = { showPingSettings = false }) {
                    Text(tr("Done", "تایید"), color = pal.primaryBright)
                }
            },
        )
    }

    // ─── Edit Server Dialog (Pencil Button) ───
    editNode?.let { node ->
        var nameVal by remember(node.id) { mutableStateOf(node.name) }
        var hostVal by remember(node.id) { mutableStateOf(node.server) }
        var portVal by remember(node.id) { mutableStateOf(node.port.toString()) }
        var sniVal by remember(node.id) { mutableStateOf(node.tls.serverName.orEmpty()) }
        AlertDialog(
            onDismissRequest = { editNode = null },
            containerColor = pal.surface,
            title = { Text(tr("Edit Config", "ویرایش سرور"), color = pal.text) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedTextField(
                        value = nameVal,
                        onValueChange = { nameVal = it },
                        label = { Text(tr("Name", "نام")) },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    OutlinedTextField(
                        value = hostVal,
                        onValueChange = { hostVal = it },
                        label = { Text(tr("Address", "آدرس")) },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    OutlinedTextField(
                        value = portVal,
                        onValueChange = { portVal = it.filter { ch -> ch.isDigit() } },
                        label = { Text(tr("Port", "پورت")) },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    if (node.tls.enabled) {
                        OutlinedTextField(
                            value = sniVal,
                            onValueChange = { sniVal = it },
                            label = { Text("SNI") },
                            singleLine = true,
                            modifier = Modifier.fillMaxWidth(),
                        )
                    }
                }
            },
            confirmButton = {
                Button(
                    onClick = {
                        val parsedPort = portVal.toIntOrNull()?.coerceIn(1, 65535) ?: node.port
                        val updated = node.copy(
                            name = nameVal.trim().ifEmpty { node.name },
                            server = hostVal.trim().ifEmpty { node.server },
                            port = parsedPort,
                            tls = node.tls.copy(serverName = sniVal.trim().ifEmpty { null }),
                        )
                        holder.updateServer(updated)
                        editNode = null
                    },
                    colors = ButtonDefaults.buttonColors(containerColor = pal.primary),
                ) {
                    Text(tr("Save", "ذخیره"), color = Color.White)
                }
            },
            dismissButton = {
                Row {
                    TextButton(onClick = {
                        holder.deleteServer(node.id)
                        editNode = null
                    }) { Text(tr("Delete", "حذف"), color = pal.danger) }
                    TextButton(onClick = { editNode = null }) {
                        Text(tr("Cancel", "لغو"), color = pal.textMuted)
                    }
                }
            },
        )
    }

    // ─── Share Server QR / Link / Delete Dialog (Forward Arrow Button) ───
    shareNode?.let { node ->
        val uri = remember(node) { UriParser.encodeUri(node) }
        AlertDialog(
            onDismissRequest = { shareNode = null },
            containerColor = pal.surface,
            title = { Text(CountryFlags.cleanName(node.name), color = pal.text, maxLines = 1, overflow = TextOverflow.Ellipsis) },
            text = {
                Column(
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    QrCodeImage(uri, modifier = Modifier.size(220.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Button(
                            onClick = {
                                clipboard.setText(AnnotatedString(uri))
                                shareNode = null
                            },
                            colors = ButtonDefaults.buttonColors(containerColor = pal.primary),
                        ) {
                            Text(tr("Copy Link", "کپی لینک"), color = Color.White)
                        }
                        OutlinedButton(onClick = {
                            holder.deleteServer(node.id)
                            shareNode = null
                        }) {
                            Text(tr("Delete", "حذف"), color = pal.danger)
                        }
                    }
                }
            },
            confirmButton = {
                TextButton(onClick = { shareNode = null }) {
                    Text(tr("Close", "بستن"), color = pal.textMuted)
                }
            },
        )
    }
}

@Composable
private fun LocalGroupHeaderCard(
    count: Int,
    expanded: Boolean,
    isPinging: Boolean,
    onToggleExpand: () -> Unit,
    onPingGroup: () -> Unit,
    onAddManual: () -> Unit,
    onPasteClipboard: () -> Unit,
    onClearLocal: () -> Unit,
) {
    val pal = LocalLoneShieldPalette.current
    var showMenu by remember { mutableStateOf(false) }

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .background(pal.surface)
            .border(1.dp, pal.border.copy(alpha = 0.55f), RoundedCornerShape(14.dp))
            .clickable { onToggleExpand() }
            .padding(horizontal = 14.dp, vertical = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(
            imageVector = if (expanded) LsIcons.ChevronDown else LsIcons.ChevronRight,
            contentDescription = null,
            tint = pal.textMuted,
            modifier = Modifier.size(20.dp),
        )
        Spacer(Modifier.width(14.dp))
        Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(
                text = tr("Local ($count)", "محلی ($count)"),
                color = pal.text,
                fontSize = 17.sp,
                fontWeight = FontWeight.Medium,
            )
            Text(
                text = if (count == 0) tr("No information", "اطلاعاتی وجود ندارد")
                else tr("$count manual config(s)", "$count کانفیگ دستی"),
                color = pal.textMuted,
                fontSize = 12.sp,
            )
        }
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            Icon(
                imageVector = LsIcons.Speedometer,
                contentDescription = tr("Ping Local", "تست پینگ محلی"),
                tint = if (isPinging) pal.warning else pal.primaryBright.copy(alpha = if (count > 0) 1f else 0.45f),
                modifier = Modifier
                    .size(22.dp)
                    .clickable(enabled = count > 0) { onPingGroup() },
            )
            Box {
                Icon(
                    imageVector = LsIcons.MoreDots,
                    contentDescription = tr("Options", "گزینه‌ها"),
                    tint = pal.textMuted,
                    modifier = Modifier
                        .size(22.dp)
                        .clickable { showMenu = true },
                )
                DropdownMenu(
                    expanded = showMenu,
                    onDismissRequest = { showMenu = false },
                    modifier = Modifier.background(pal.surfaceElevated),
                ) {
                    DropdownMenuItem(
                        text = { Text(tr("Add Manual Config", "افزودن کانفیگ دستی"), color = pal.text) },
                        onClick = { showMenu = false; onAddManual() },
                    )
                    DropdownMenuItem(
                        text = { Text(tr("Paste from Clipboard", "درون‌ریزی از کلیپ‌بورد"), color = pal.text) },
                        onClick = { showMenu = false; onPasteClipboard() },
                    )
                    if (count > 0) {
                        DropdownMenuItem(
                            text = { Text(tr("Clear Local Configs", "حذف سرورهای محلی"), color = pal.danger) },
                            onClick = { showMenu = false; onClearLocal() },
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun SubscriptionGroupHeaderCard(
    sub: Subscription,
    count: Int,
    expanded: Boolean,
    isRefreshing: Boolean,
    isPinging: Boolean,
    onToggleExpand: () -> Unit,
    onRefresh: () -> Unit,
    onPingGroup: () -> Unit,
    onCopyUrl: () -> Unit,
    onDelete: () -> Unit,
) {
    val pal = LocalLoneShieldPalette.current
    var showMenu by remember { mutableStateOf(false) }

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .background(pal.surface)
            .border(1.dp, pal.border.copy(alpha = 0.55f), RoundedCornerShape(14.dp))
            .clickable { onToggleExpand() }
            .padding(horizontal = 14.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            // Left stacked Refresh + Chevron (exact V2Box signature!)
            Column(
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Icon(
                    imageVector = LsIcons.Refresh,
                    contentDescription = tr("Refresh Subscription", "آپدیت اشتراک"),
                    tint = if (isRefreshing) pal.warning else pal.primaryBright,
                    modifier = Modifier
                        .size(21.dp)
                        .clickable { onRefresh() },
                )
                Icon(
                    imageVector = if (expanded) LsIcons.ChevronDown else LsIcons.ChevronRight,
                    contentDescription = null,
                    tint = pal.textMuted,
                    modifier = Modifier.size(18.dp),
                )
            }

            Spacer(Modifier.width(14.dp))

            // Middle: Title + Quota Bar + Usage & Remaining Days
            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Text(
                    text = "${sub.name} ($count)",
                    color = pal.text,
                    fontSize = 17.sp,
                    fontWeight = FontWeight.Medium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )

                val total = sub.total
                if (total != null && total > 0L) {
                    val used = sub.usedBytes()
                    val ratio = (used.toFloat() / total.toFloat()).coerceIn(0f, 1f)
                    LinearProgressIndicator(
                        progress = { ratio },
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(5.dp)
                            .clip(RoundedCornerShape(4.dp)),
                        color = if (ratio > 0.9f) pal.warning else pal.primaryBright,
                        trackColor = pal.surfaceElevated,
                    )
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Text(
                            text = "${formatBytes(used)} / ${formatBytes(total)}",
                            color = pal.textMuted,
                            fontSize = 12.sp,
                        )
                        val remDays = sub.remainingDays()
                        if (remDays != null) {
                            val daysTxt = if (remDays < 0) tr("Expired", "منقضی‌شده")
                            else tr("$remDays Days left", "$remDays روز باقی‌مانده")
                            Text(
                                text = daysTxt,
                                color = if (remDays <= 3) pal.warning else pal.textMuted,
                                fontSize = 12.sp,
                            )
                        }
                    }
                } else {
                    val remDays = sub.remainingDays()
                    val meta = if (remDays != null) {
                        if (remDays < 0) tr("Expired", "منقضی‌شده") else tr("$remDays Days left", "$remDays روز باقی‌مانده")
                    } else {
                        tr("Tap refresh to update", "برای بروزرسانی لمس کنید")
                    }
                    Text(meta, color = pal.textMuted, fontSize = 12.sp)
                }
            }

            Spacer(Modifier.width(12.dp))

            // Right: Speedometer Ping + `...` Options
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                Icon(
                    imageVector = LsIcons.Speedometer,
                    contentDescription = tr("Ping Subscription", "تست پینگ اشتراک"),
                    tint = if (isPinging) pal.warning else pal.primaryBright,
                    modifier = Modifier
                        .size(22.dp)
                        .clickable(enabled = count > 0) { onPingGroup() },
                )
                Box {
                    Icon(
                        imageVector = LsIcons.MoreDots,
                        contentDescription = tr("Subscription Options", "گزینه‌های اشتراک"),
                        tint = pal.textMuted,
                        modifier = Modifier
                            .size(22.dp)
                            .clickable { showMenu = true },
                    )
                    DropdownMenu(
                        expanded = showMenu,
                        onDismissRequest = { showMenu = false },
                        modifier = Modifier.background(pal.surfaceElevated),
                    ) {
                        DropdownMenuItem(
                            text = { Text(tr("Update Subscription", "بروزرسانی اشتراک"), color = pal.text) },
                            onClick = { showMenu = false; onRefresh() },
                        )
                        DropdownMenuItem(
                            text = { Text(tr("Copy Subscription URL", "کپی لینک اشتراک"), color = pal.text) },
                            onClick = { showMenu = false; onCopyUrl() },
                        )
                        DropdownMenuItem(
                            text = { Text(tr("Delete Subscription", "حذف اشتراک"), color = pal.danger) },
                            onClick = { showMenu = false; onDelete() },
                        )
                    }
                }
            }
        }

        // Preserve subscription version/notice pills (e.g. `v3.3.1 | آپدیت کنید`) cleanly!
        if (sub.infoNotices.isNotEmpty()) {
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                for (notice in sub.infoNotices.take(2)) {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(8.dp))
                            .background(pal.primarySubtle)
                            .padding(horizontal = 10.dp, vertical = 4.dp),
                    ) {
                        Text(
                            text = notice,
                            color = pal.primaryBright,
                            fontSize = 11.5.sp,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
        }
    }
}

/**
 * Exact V2Box 3-part server card:
 * [Vertical Protocol Tag]  [Flag + Name / Masked Host + Solid Ping Pill | Edit + Share Circles]
 */
@Composable
private fun V2BoxServerRow(
    node: ServerNode,
    isSelected: Boolean,
    hasPing: Boolean,
    pingMs: Long?,
    onSelect: () -> Unit,
    onPing: () -> Unit,
    onEdit: () -> Unit,
    onShare: () -> Unit,
) {
    val pal = LocalLoneShieldPalette.current
    val code = remember(node.name) { CountryFlags.detectCode(node.name) }
    val cleanTitle = remember(node.name) { CountryFlags.cleanName(node.name) }
    val maskedHost = remember(node.server, node.port) { maskAddressV2Box(node.server, node.port) }
    val protoShort = remember(node.protocol) { shortProtocolTag(node.protocol) }

    val selectedCardBg = if (pal.isDark) Color(0xFF2B4650) else Color(0xFFD6EEF8)
    val actionPanelBg = if (pal.isDark) Color(0xFF1A1A22) else pal.surfaceElevated

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .height(74.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        // Part 1: Vertical Rotated Protocol Pill
        Box(
            modifier = Modifier
                .width(36.dp)
                .fillMaxHeight()
                .clip(RoundedCornerShape(12.dp))
                .background(if (isSelected) pal.primaryBright else pal.surface)
                .clickable { onSelect() },
            contentAlignment = Alignment.Center,
        ) {
            Text(
                text = protoShort,
                color = if (isSelected) Color(0xFF061018) else pal.text,
                fontSize = 11.5.sp,
                fontWeight = FontWeight.Bold,
                letterSpacing = 0.6.sp,
                maxLines = 1,
                softWrap = false,
                textAlign = TextAlign.Center,
                modifier = Modifier
                    .requiredWidth(68.dp)
                    .rotate(-90f),
            )
        }

        // Part 2 & 3: Joined Main Info Card + Right Action Strip
        Row(
            modifier = Modifier
                .weight(1f)
                .fillMaxHeight()
                .clip(RoundedCornerShape(14.dp))
                .background(if (isSelected) selectedCardBg else pal.surface),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            // Center info area (tappable to select)
            Column(
                modifier = Modifier
                    .weight(1f)
                    .fillMaxHeight()
                    .clickable { onSelect() }
                    .padding(horizontal = 12.dp, vertical = 10.dp),
                verticalArrangement = Arrangement.SpaceBetween,
            ) {
                // Top: Flag + Server Name
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Text(
                        text = CountryFlags.emojiForCode(code),
                        fontSize = 17.sp,
                    )
                    Text(
                        text = cleanTitle,
                        color = pal.text,
                        fontSize = 15.sp,
                        fontWeight = FontWeight.Medium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }

                // Bottom: Masked Host + Solid Ping Pill
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = maskedHost,
                        color = if (isSelected) pal.text.copy(alpha = 0.85f) else pal.textMuted,
                        fontSize = 12.5.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                    Spacer(Modifier.width(6.dp))
                    V2BoxPingPill(
                        hasPing = hasPing,
                        pingMs = pingMs,
                        onClick = onPing,
                    )
                }
            }

            // Right Action Strip: Circular Edit (Pencil) + Share (Arrow)
            Row(
                modifier = Modifier
                    .fillMaxHeight()
                    .background(actionPanelBg)
                    .padding(horizontal = 9.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                // Pencil circle (filled grey, dark icon — exact V2Box look!)
                Box(
                    modifier = Modifier
                        .size(30.dp)
                        .clip(CircleShape)
                        .background(if (pal.isDark) Color(0xFF8C8C96) else Color(0xFFD2D0DE))
                        .clickable { onEdit() },
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(
                        imageVector = LsIcons.Edit,
                        contentDescription = tr("Edit", "ویرایش"),
                        tint = Color(0xFF14141B),
                        modifier = Modifier.size(16.dp),
                    )
                }

                // Share / Forward circle (outlined circle with arrow)
                Box(
                    modifier = Modifier
                        .size(30.dp)
                        .clip(CircleShape)
                        .border(1.5.dp, if (pal.isDark) Color(0xFF8C8C96) else Color(0xFF9C99AE), CircleShape)
                        .clickable { onShare() },
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(
                        imageVector = LsIcons.ShareForward,
                        contentDescription = tr("Share", "اشتراک‌گذاری"),
                        tint = if (pal.isDark) Color(0xFFB5B5C0) else pal.textMuted,
                        modifier = Modifier.size(16.dp),
                    )
                }
            }
        }
    }
}

@Composable
private fun V2BoxPingPill(
    hasPing: Boolean,
    pingMs: Long?,
    onClick: () -> Unit,
) {
    val pal = LocalLoneShieldPalette.current
    val (bg, fg, label) = when {
        pingMs != null && pingMs < 250L -> Triple(Color(0xFF10B981), Color(0xFF042618), "${pingMs}ms")
        pingMs != null && pingMs < 550L -> Triple(Color(0xFFF59E0B), Color(0xFF241602), "${pingMs}ms")
        pingMs != null -> Triple(Color(0xFFEF4444), Color.White, "${pingMs}ms")
        hasPing -> Triple(Color(0x38EF4444), Color(0xFFFCA5A5), "timeout")
        else -> Triple(pal.surfaceElevated, pal.textMuted, "—")
    }
    Box(
        modifier = Modifier
            .clip(RoundedCornerShape(6.dp))
            .background(bg)
            .clickable { onClick() }
            .padding(horizontal = 7.dp, vertical = 2.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = label,
            color = fg,
            fontSize = 11.5.sp,
            fontWeight = FontWeight.Bold,
            maxLines = 1,
        )
    }
}

@Composable
private fun QuickImportPill(
    icon: androidx.compose.ui.graphics.vector.ImageVector,
    label: String,
    modifier: Modifier = Modifier,
    onClick: () -> Unit,
) {
    val pal = LocalLoneShieldPalette.current
    Row(
        modifier = modifier
            .height(46.dp)
            .clip(RoundedCornerShape(14.dp))
            .background(pal.surface)
            .border(1.dp, pal.border, RoundedCornerShape(14.dp))
            .clickable { onClick() }
            .padding(horizontal = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.Center,
    ) {
        Icon(
            imageVector = icon,
            contentDescription = label,
            tint = pal.primaryBright,
            modifier = Modifier.size(19.dp),
        )
        Spacer(Modifier.width(8.dp))
        Text(
            text = label,
            color = pal.text,
            fontSize = 14.sp,
            fontWeight = FontWeight.SemiBold,
            maxLines = 1,
        )
    }
}

private fun maskAddressV2Box(server: String, port: Int): String {
    val s = server.trim()
    val prefix = if (s.length <= 4) s else s.take(4)
    return "${prefix}****$port"
}

private fun shortProtocolTag(protocol: ProtocolConfig): String = when (protocol) {
    is ProtocolConfig.Vless -> "VLESS"
    is ProtocolConfig.Vmess -> "VMESS"
    is ProtocolConfig.Trojan -> "TROJ"
    is ProtocolConfig.Shadowsocks -> "SS"
    is ProtocolConfig.Hysteria2 -> "HY2"
    is ProtocolConfig.Tuic -> "TUIC"
    is ProtocolConfig.WireGuard -> "WG"
}
