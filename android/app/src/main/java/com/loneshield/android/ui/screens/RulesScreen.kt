package com.loneshield.android.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CheckboxDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import com.loneshield.android.core.RulePacks
import com.loneshield.android.model.AppSplitMode
import com.loneshield.android.model.Language
import com.loneshield.android.model.RoutingMode
import com.loneshield.android.model.RuleAction
import com.loneshield.android.model.RuleKind
import com.loneshield.android.ui.AppStateHolder
import com.loneshield.android.ui.UiState
import com.loneshield.android.ui.i18n.LocalLanguage
import com.loneshield.android.ui.i18n.tr
import com.loneshield.android.ui.theme.LocalLoneShieldPalette

@Composable
fun RulesScreen(
    state: UiState,
    holder: AppStateHolder,
) {
    val pal = LocalLoneShieldPalette.current
    val lang = LocalLanguage.current
    val settings = state.persisted.settings
    var showAppPicker by remember { mutableStateOf(false) }
    var showAddRule by remember { mutableStateOf(false) }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 14.dp, vertical = 10.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        // ─── Routing Mode & Iran Datasets ───
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(16.dp))
                .background(pal.surface)
                .border(1.dp, pal.border, RoundedCornerShape(16.dp))
                .padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Text(tr("Routing Mode", "حالت مسیریابی"), color = pal.text, style = MaterialTheme.typography.titleMedium)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                SegmentPill(
                    label = tr("Smart (Iran Direct)", "هوشمند (ایران مستقیم)"),
                    selected = settings.routingMode == RoutingMode.SMART,
                    modifier = Modifier.weight(1f),
                ) { holder.updateSettings { it.copy(routingMode = RoutingMode.SMART) } }
                SegmentPill(
                    label = tr("Global (All Proxy)", "سراسری (همه پروکسی)"),
                    selected = settings.routingMode == RoutingMode.GLOBAL,
                    modifier = Modifier.weight(1f),
                ) { holder.updateSettings { it.copy(routingMode = RoutingMode.GLOBAL) } }
            }
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                val dsLabel = if (state.datasets.ready) {
                    tr("Iran GeoIP/GeoSite: Ready", "دیتاست ایران: آماده است")
                } else {
                    tr("Iran GeoIP/GeoSite: Not downloaded", "دیتاست ایران: دانلود نشده")
                }
                Text(
                    text = dsLabel,
                    color = if (state.datasets.ready) pal.success else pal.warning,
                    style = MaterialTheme.typography.bodySmall,
                )
                OutlinedButton(
                    onClick = { holder.refreshDatasets() },
                    enabled = state.busyTag != "datasets",
                ) {
                    Text(
                        if (state.busyTag == "datasets") "..." else tr("Update", "بروزرسانی"),
                        color = pal.primaryBright,
                    )
                }
            }
        }

        // ─── Per-App Split Tunneling (Native Android Kernel Bypass) ───
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(16.dp))
                .background(pal.surface)
                .border(1.dp, pal.border, RoundedCornerShape(16.dp))
                .padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        tr("Per-App Split Tunneling", "تفکیک برنامه‌های گوشی"),
                        color = pal.text,
                        style = MaterialTheme.typography.titleMedium,
                    )
                    Text(
                        tr(
                            "Zero-overhead kernel bypass for games, Iranian banks, or whitelist-only apps",
                            "عبور مستقیم بازی‌ها، همراه بانک‌ها یا فیلترشکن فقط برای اپ‌های انتخاب‌شده",
                        ),
                        color = pal.textMuted,
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
            }

            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                SegmentPill(
                    label = tr("All Apps (Exclude)", "همه (با استثنا)"),
                    selected = settings.appSplitMode == AppSplitMode.ALL_APPS,
                    modifier = Modifier.weight(1f),
                ) { holder.updateSettings { it.copy(appSplitMode = AppSplitMode.ALL_APPS) } }
                SegmentPill(
                    label = tr("Only Selected", "فقط انتخاب‌شده‌ها"),
                    selected = settings.appSplitMode == AppSplitMode.ONLY_SELECTED,
                    modifier = Modifier.weight(1f),
                ) { holder.updateSettings { it.copy(appSplitMode = AppSplitMode.ONLY_SELECTED) } }
            }

            val count = if (settings.appSplitMode == AppSplitMode.ONLY_SELECTED) {
                settings.splitTunnelApps.size
            } else {
                settings.excludedApps.size
            }
            Button(
                onClick = { showAppPicker = true },
                modifier = Modifier.fillMaxWidth(),
                colors = ButtonDefaults.buttonColors(containerColor = pal.primary),
                shape = RoundedCornerShape(12.dp),
            ) {
                val btnText = if (settings.appSplitMode == AppSplitMode.ONLY_SELECTED) {
                    tr("Choose Proxied Apps ($count selected)", "انتخاب برنامه‌های پروکسی ($count مورد)")
                } else {
                    tr("Choose Bypassed Apps & Games ($count excluded)", "انتخاب بازی‌ها و برنامه‌های مستقیم ($count مورد)")
                }
                Text(btnText, color = Color.White)
            }
        }

        // ─── 5 Built-in One-Click Rule Packs ───
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(16.dp))
                .background(pal.surface)
                .border(1.dp, pal.border, RoundedCornerShape(16.dp))
                .padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(tr("One-Click Rule Packs", "پک‌های آماده قوانین"), color = pal.text, style = MaterialTheme.typography.titleMedium)
            for (pack in RulePacks.ALL) {
                val enabled = settings.enabledPacks.contains(pack.id)
                QuickSwitchRow(
                    title = if (lang == Language.FA) pack.titleFa else pack.titleEn,
                    subtitle = if (lang == Language.FA) pack.descFa else pack.descEn,
                    checked = enabled,
                    onCheckedChange = { holder.togglePack(pack.id) },
                )
            }
        }

        // ─── Custom Rules ───
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(16.dp))
                .background(pal.surface)
                .border(1.dp, pal.border, RoundedCornerShape(16.dp))
                .padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    tr("Custom Rules (${state.persisted.rules.size})", "قوانین سفارشی (${state.persisted.rules.size})"),
                    color = pal.text,
                    style = MaterialTheme.typography.titleMedium,
                )
                OutlinedButton(onClick = { showAddRule = true }) {
                    Text(tr("+ Add", "+ افزودن"), color = pal.primaryBright)
                }
            }
            if (state.persisted.rules.isEmpty()) {
                Text(
                    tr("Example: chatgpt.com (Proxy) or digikala.com (Direct)", "مثال: chatgpt.com (پروکسی) یا digikala.com (مستقیم)"),
                    color = pal.textMuted,
                    style = MaterialTheme.typography.bodySmall,
                )
            } else {
                for (r in state.persisted.rules) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(10.dp))
                            .background(pal.surfaceElevated)
                            .padding(horizontal = 10.dp, vertical = 8.dp),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text(r.value, color = pal.text, style = MaterialTheme.typography.bodyMedium)
                            Text("${r.kind.wire} · ${r.action.wire}", color = pal.textMuted, style = MaterialTheme.typography.labelSmall)
                        }
                        TextButton(onClick = { holder.deleteRule(r.id) }) {
                            Text(tr("Delete", "حذف"), color = pal.danger)
                        }
                    }
                }
            }
        }
        Spacer(Modifier.navigationBarsPadding().height(92.dp))
    }

    if (showAppPicker) {
        AppPickerDialog(
            state = state,
            holder = holder,
            onDismiss = {
                showAppPicker = false
                holder.clearInstalledAppsCache()
            },
        )
    }

    if (showAddRule) {
        var value by remember { mutableStateOf("") }
        var action by remember { mutableStateOf(RuleAction.DIRECT) }
        var kind by remember { mutableStateOf(RuleKind.DOMAIN_SUFFIX) }
        AlertDialog(
            onDismissRequest = { showAddRule = false },
            containerColor = pal.surface,
            title = { Text(tr("Add Custom Rule", "افزودن قانون سفارشی"), color = pal.text) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedTextField(
                        value = value,
                        onValueChange = { value = it },
                        placeholder = { Text(tr("e.g. openai.com or 1.2.3.4/24", "مثلاً openai.com یا 1.2.3.4/24")) },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp), modifier = Modifier.fillMaxWidth()) {
                        SegmentPill(tr("Domain", "دامنه"), kind == RuleKind.DOMAIN_SUFFIX, Modifier.weight(1f)) { kind = RuleKind.DOMAIN_SUFFIX }
                        SegmentPill(tr("IP/CIDR", "آی‌پی"), kind == RuleKind.IP_CIDR, Modifier.weight(1f)) { kind = RuleKind.IP_CIDR }
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp), modifier = Modifier.fillMaxWidth()) {
                        SegmentPill(tr("Direct", "مستقیم"), action == RuleAction.DIRECT, Modifier.weight(1f)) { action = RuleAction.DIRECT }
                        SegmentPill(tr("Proxy", "پروکسی"), action == RuleAction.PROXY, Modifier.weight(1f)) { action = RuleAction.PROXY }
                        SegmentPill(tr("Block", "مسدود"), action == RuleAction.BLOCK, Modifier.weight(1f)) { action = RuleAction.BLOCK }
                    }
                }
            },
            confirmButton = {
                Button(
                    onClick = {
                        holder.addRule(kind, value, action)
                        showAddRule = false
                    },
                    colors = ButtonDefaults.buttonColors(containerColor = pal.primary),
                ) { Text(tr("Add", "افزودن"), color = Color.White) }
            },
            dismissButton = {
                TextButton(onClick = { showAddRule = false }) {
                    Text(tr("Cancel", "لغو"), color = pal.textMuted)
                }
            },
        )
    }
}

@Composable
private fun AppPickerDialog(
    state: UiState,
    holder: AppStateHolder,
    onDismiss: () -> Unit,
) {
    val pal = LocalLoneShieldPalette.current
    val settings = state.persisted.settings
    val isWhitelist = settings.appSplitMode == AppSplitMode.ONLY_SELECTED
    var query by remember { mutableStateOf("") }
    var showSystem by remember { mutableStateOf(false) }

    LaunchedEffect(Unit) { holder.loadInstalledAppsLazy() }
    DisposableEffect(Unit) { onDispose { holder.clearInstalledAppsCache() } }

    val selectedSet = if (isWhitelist) settings.splitTunnelApps.toSet() else settings.excludedApps.toSet()
    val filtered = remember(state.installedApps, query, showSystem, selectedSet) {
        val q = query.trim().lowercase()
        state.installedApps
            .filter { (!it.isSystem || showSystem || selectedSet.contains(it.packageName)) }
            .filter { q.isEmpty() || it.label.lowercase().contains(q) || it.packageName.lowercase().contains(q) }
            .sortedWith(compareByDescending<com.loneshield.android.ui.InstalledAppItem> { selectedSet.contains(it.packageName) }.thenBy { it.label.lowercase() })
    }

    Dialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(usePlatformDefaultWidth = false),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth(0.94f)
                .fillMaxHeight(0.86f)
                .clip(RoundedCornerShape(20.dp))
                .background(pal.bg)
                .border(1.dp, pal.border, RoundedCornerShape(20.dp))
                .padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = if (isWhitelist) tr("Proxied Apps", "برنامه‌های داخل فیلترشکن") else tr("Bypassed Apps & Games", "برنامه‌ها و بازی‌های مستقیم"),
                    color = pal.text,
                    style = MaterialTheme.typography.titleLarge,
                )
                TextButton(onClick = onDismiss) {
                    Text(tr("Done", "انجام شد"), color = pal.primaryBright)
                }
            }

            OutlinedTextField(
                value = query,
                onValueChange = { query = it },
                placeholder = { Text(tr("Search installed apps...", "جستجوی اپلیکیشن...")) },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
                shape = RoundedCornerShape(12.dp),
            )

            QuickSwitchRow(
                title = tr("Show system apps", "نمایش برنامه‌های سیستمی"),
                checked = showSystem,
                onCheckedChange = { showSystem = it },
            )

            if (state.loadingApps) {
                Box(modifier = Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
                    CircularProgressIndicator(color = pal.primary)
                }
            } else {
                LazyColumn(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    items(filtered, key = { it.packageName }) { app ->
                        val checked = selectedSet.contains(app.packageName)
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clip(RoundedCornerShape(12.dp))
                                .background(pal.surface)
                                .border(1.dp, if (checked) pal.primary else pal.border, RoundedCornerShape(12.dp))
                                .clickable {
                                    holder.updateSettings { s ->
                                        if (isWhitelist) {
                                            val next = if (checked) s.splitTunnelApps - app.packageName else s.splitTunnelApps + app.packageName
                                            s.copy(splitTunnelApps = next)
                                        } else {
                                            val next = if (checked) s.excludedApps - app.packageName else s.excludedApps + app.packageName
                                            s.copy(excludedApps = next)
                                        }
                                    }
                                }
                                .padding(horizontal = 10.dp, vertical = 6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Checkbox(
                                checked = checked,
                                onCheckedChange = null,
                                colors = CheckboxDefaults.colors(checkedColor = pal.primary),
                            )
                            Column(modifier = Modifier.weight(1f).padding(start = 8.dp)) {
                                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                    Text(app.label, color = pal.text, style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                    if (app.isIranian) {
                                        Text("IR", color = pal.success, style = MaterialTheme.typography.labelSmall)
                                    }
                                }
                                Text(app.packageName, color = pal.textMuted, style = MaterialTheme.typography.labelSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
fun SegmentPill(
    label: String,
    selected: Boolean,
    modifier: Modifier = Modifier,
    onClick: () -> Unit,
) {
    val pal = LocalLoneShieldPalette.current
    Box(
        modifier = modifier
            .clip(RoundedCornerShape(11.dp))
            .background(if (selected) pal.primary else pal.surfaceElevated)
            .border(1.dp, if (selected) pal.primary else pal.border, RoundedCornerShape(11.dp))
            .clickable { onClick() }
            .padding(horizontal = 10.dp, vertical = 9.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = label,
            color = if (selected) Color.White else pal.textMuted,
            style = MaterialTheme.typography.labelMedium,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}
