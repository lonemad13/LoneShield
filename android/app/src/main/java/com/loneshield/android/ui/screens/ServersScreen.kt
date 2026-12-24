package com.loneshield.android.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.loneshield.android.core.CountryFlags
import com.loneshield.android.model.ServerNode
import com.loneshield.android.parser.UriParser
import com.loneshield.android.ui.AppStateHolder
import com.loneshield.android.ui.UiState
import com.loneshield.android.ui.components.LsIcons
import com.loneshield.android.ui.components.QrCodeImage
import com.loneshield.android.ui.i18n.formatBytes
import com.loneshield.android.ui.i18n.tr
import com.loneshield.android.ui.theme.LocalLoneShieldPalette

@Composable
fun ServersScreen(
    state: UiState,
    holder: AppStateHolder,
    onRequestScanQr: () -> Unit,
) {
    val pal = LocalLoneShieldPalette.current
    val clipboard = LocalClipboardManager.current
    var search by remember { mutableStateOf("") }
    var protoFilter by remember { mutableStateOf("ALL") }
    var showAddDialog by remember { mutableStateOf(false) }
    var shareNode by remember { mutableStateOf<ServerNode?>(null) }

    val protocols = remember(state.persisted.servers) {
        listOf("ALL") + state.persisted.servers.map { it.protocol.label() }.distinct()
    }

    val filtered = remember(state.persisted.servers, search, protoFilter) {
        val q = search.trim().lowercase()
        state.persisted.servers
            .filter { node ->
                (protoFilter == "ALL" || node.protocol.label() == protoFilter) &&
                    (q.isEmpty() || node.name.lowercase().contains(q) || node.server.lowercase().contains(q) || node.protocol.label().lowercase().contains(q))
            }
            .sortedWith(compareByDescending<ServerNode> { it.favorite }.thenBy { it.createdAt })
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(horizontal = 14.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        // Action chips row
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            ActionChip(tr("Scan QR", "اسکن QR"), primary = true) { onRequestScanQr() }
            ActionChip(tr("Paste", "پیست کلیپ‌بورد")) {
                clipboard.getText()?.text?.let { holder.importInput(it) }
            }
            ActionChip(tr("Add Link", "افزودن دستی")) { showAddDialog = true }
            ActionChip(if (state.busyTag == "ping_all") "..." else tr("Ping All", "تست پینگ همه")) {
                holder.pingAllServers()
            }
            ActionChip(tr("Fastest", "سریع‌ترین")) { holder.selectFastestCached() }
            if (state.persisted.subscriptions.isNotEmpty()) {
                ActionChip(if (state.busyTag == "refresh_subs") "..." else tr("Update Subs", "آپدیت ساب")) {
                    holder.refreshAllSubscriptions(pingAfter = true)
                }
            }
        }

        // Search input
        OutlinedTextField(
            value = search,
            onValueChange = { search = it },
            placeholder = { Text(tr("Search servers...", "جستجوی سرور..."), color = pal.textMuted) },
            singleLine = true,
            modifier = Modifier.fillMaxWidth(),
            shape = RoundedCornerShape(14.dp),
        )

        if (protocols.size > 2) {
            Row(
                modifier = Modifier.horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                for (p in protocols) {
                    val active = protoFilter == p
                    Box(
                        modifier = Modifier
                            .clip(RoundedCornerShape(50))
                            .background(if (active) pal.primary else pal.surface)
                            .border(1.dp, if (active) pal.primary else pal.border, RoundedCornerShape(50))
                            .clickable { protoFilter = p }
                            .padding(horizontal = 12.dp, vertical = 5.dp),
                    ) {
                        Text(
                            text = if (p == "ALL") tr("All", "همه") else p,
                            color = if (active) Color.White else pal.textMuted,
                            style = MaterialTheme.typography.labelMedium,
                        )
                    }
                }
            }
        }

        LazyColumn(
            modifier = Modifier.weight(1f),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            if (filtered.isEmpty()) {
                item {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(16.dp))
                            .background(pal.surface)
                            .border(1.dp, pal.border, RoundedCornerShape(16.dp))
                            .padding(24.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(
                            text = tr("No servers yet. Scan a QR code or paste your subscription link.", "هنوز سروری اضافه نشده. QR کد را اسکن کنید یا لینک اشتراک را پیست کنید."),
                            color = pal.textMuted,
                            style = MaterialTheme.typography.bodyMedium,
                        )
                    }
                }
            } else {
                items(filtered, key = { it.id }) { node ->
                    val isSelected = node.id == state.persisted.activeServerId
                    val hasPing = state.latencies.containsKey(node.id)
                    val ms = state.latencies[node.id]
                    val code = CountryFlags.detectCode(node.name)

                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(15.dp))
                            .background(if (isSelected) pal.primarySubtle else pal.surface)
                            .border(
                                width = if (isSelected) 1.5.dp else 1.dp,
                                color = if (isSelected) pal.primary else pal.border,
                                shape = RoundedCornerShape(15.dp),
                            )
                            .clickable { holder.selectServer(node.id) }
                            .padding(horizontal = 12.dp, vertical = 10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(CountryFlags.emojiForCode(code), fontSize = 22.sp)
                        Spacer(Modifier.width(10.dp))
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = CountryFlags.cleanName(node.name),
                                color = pal.text,
                                style = MaterialTheme.typography.titleMedium,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                Text(
                                    text = node.protocol.label(),
                                    color = pal.primaryBright,
                                    style = MaterialTheme.typography.labelSmall,
                                )
                                Text(
                                    text = node.addressDisplay(),
                                    color = pal.textMuted,
                                    style = MaterialTheme.typography.labelSmall,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                        }

                        // Ping pill (tap to single ping)
                        Box(
                            modifier = Modifier
                                .clip(RoundedCornerShape(8.dp))
                                .background(pal.surfaceElevated)
                                .clickable { holder.pingSingleServer(node) }
                                .padding(horizontal = 8.dp, vertical = 4.dp),
                        ) {
                            val label = when {
                                ms != null -> "$ms ms"
                                hasPing -> tr("Timeout", "قطع")
                                else -> tr("Ping", "پینگ")
                            }
                            Text(label, color = pingColor(ms), style = MaterialTheme.typography.labelSmall)
                        }

                        Spacer(Modifier.width(6.dp))

                        // Share QR button
                        Icon(
                            imageVector = LsIcons.QrCode,
                            contentDescription = "Share QR",
                            tint = pal.textMuted,
                            modifier = Modifier
                                .size(22.dp)
                                .clickable { shareNode = node },
                        )

                        Spacer(Modifier.width(8.dp))

                        Text(
                            text = if (node.favorite) "\u2605" else "\u2606",
                            color = if (node.favorite) pal.warning else pal.textMuted,
                            fontSize = 18.sp,
                            modifier = Modifier.clickable { holder.toggleFavorite(node.id) },
                        )
                    }
                }
            }

            // Subscriptions management section
            if (state.persisted.subscriptions.isNotEmpty()) {
                item {
                    Spacer(Modifier.height(6.dp))
                    Text(
                        text = tr("Subscriptions", "اشتراک‌ها"),
                        color = pal.text,
                        style = MaterialTheme.typography.titleMedium,
                    )
                }
                items(state.persisted.subscriptions, key = { "sub-${it.id}" }) { sub ->
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(14.dp))
                            .background(pal.surface)
                            .border(1.dp, pal.border, RoundedCornerShape(14.dp))
                            .padding(12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text(sub.name, color = pal.text, style = MaterialTheme.typography.bodyLarge)
                            val quota = sub.total?.takeIf { it > 0 }?.let { "${formatBytes(sub.usedBytes())} / ${formatBytes(it)}" } ?: sub.url
                            Text(quota, color = pal.textMuted, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                        TextButton(onClick = { holder.deleteSubscription(sub.id) }) {
                            Text(tr("Delete", "حذف"), color = pal.danger)
                        }
                    }
                }
            }
        }
    }

    if (showAddDialog) {
        var inputText by remember { mutableStateOf("") }
        var nameText by remember { mutableStateOf("") }
        AlertDialog(
            onDismissRequest = { showAddDialog = false },
            containerColor = pal.surface,
            title = { Text(tr("Import Subscription or Config", "افزودن اشتراک یا کانفیگ"), color = pal.text) },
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
private fun ActionChip(
    label: String,
    primary: Boolean = false,
    onClick: () -> Unit,
) {
    val pal = LocalLoneShieldPalette.current
    Box(
        modifier = Modifier
            .clip(RoundedCornerShape(12.dp))
            .background(if (primary) pal.primary else pal.surface)
            .border(1.dp, if (primary) pal.primary else pal.border, RoundedCornerShape(12.dp))
            .clickable { onClick() }
            .padding(horizontal = 13.dp, vertical = 8.dp),
    ) {
        Text(
            text = label,
            color = if (primary) Color.White else pal.text,
            style = MaterialTheme.typography.labelLarge,
        )
    }
}
