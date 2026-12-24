package com.loneshield.android.ui.screens

import androidx.compose.animation.animateColorAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.loneshield.android.core.CountryFlags
import com.loneshield.android.model.RoutingMode
import com.loneshield.android.ui.AppStateHolder
import com.loneshield.android.ui.UiState
import com.loneshield.android.ui.components.LsIcons
import com.loneshield.android.ui.i18n.formatBytes
import com.loneshield.android.ui.i18n.formatDuration
import com.loneshield.android.ui.i18n.formatSpeed
import com.loneshield.android.ui.i18n.tr
import com.loneshield.android.ui.theme.LocalLoneShieldPalette
import com.loneshield.android.vpn.VpnState
import kotlinx.coroutines.delay

@Composable
fun HomeScreen(
    state: UiState,
    holder: AppStateHolder,
    onConnectClick: () -> Unit,
    onOpenServers: () -> Unit,
) {
    val pal = LocalLoneShieldPalette.current
    val vpn = state.vpn
    val settings = state.persisted.settings
    val activeNode = state.persisted.activeServerId?.let { id -> state.persisted.servers.find { it.id == id } }
        ?: state.persisted.servers.firstOrNull()

    // Live 1s elapsed timer ONLY while connected & on screen
    var nowTick by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(vpn.state) {
        while (vpn.state == VpnState.CONNECTED) {
            nowTick = System.currentTimeMillis()
            delay(1000L)
        }
    }

    val orbColor by animateColorAsState(
        targetValue = when (vpn.state) {
            VpnState.CONNECTED -> pal.success
            VpnState.STARTING, VpnState.STOPPING -> pal.warning
            VpnState.ERROR, VpnState.KILL_SWITCH_LOCKED -> pal.danger
            VpnState.DISCONNECTED -> pal.primary
        },
        label = "orb",
    )

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 10.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        // ─── Hero Connection Card ───
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(22.dp))
                .background(
                    Brush.verticalGradient(
                        listOf(
                            orbColor.copy(alpha = if (pal.isDark) 0.16f else 0.10f),
                            pal.surface,
                        ),
                    ),
                )
                .border(1.dp, pal.border, RoundedCornerShape(22.dp))
                .padding(vertical = 22.dp, horizontal = 18.dp),
            contentAlignment = Alignment.Center,
        ) {
            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                // Status pill
                Box(
                    modifier = Modifier
                        .clip(RoundedCornerShape(50))
                        .background(orbColor.copy(alpha = 0.16f))
                        .border(1.dp, orbColor.copy(alpha = 0.45f), RoundedCornerShape(50))
                        .padding(horizontal = 12.dp, vertical = 4.dp),
                ) {
                    val statusLabel = when (vpn.state) {
                        VpnState.CONNECTED -> tr("Protected · Connected", "محافظت‌شده · متصل")
                        VpnState.STARTING -> tr("Connecting...", "در حال اتصال...")
                        VpnState.STOPPING -> tr("Disconnecting...", "در حال قطع...")
                        VpnState.KILL_SWITCH_LOCKED -> tr("Kill Switch Locked", "کیل‌سوئیچ فعال · شبکه قفل")
                        VpnState.ERROR -> tr("Connection Error", "خطا در اتصال")
                        VpnState.DISCONNECTED -> tr("Not Connected", "متصل نیست")
                    }
                    Text(statusLabel, color = orbColor, style = MaterialTheme.typography.labelMedium)
                }

                Spacer(Modifier.height(18.dp))

                // Big Power Orb
                Box(
                    modifier = Modifier
                        .size(134.dp)
                        .clip(CircleShape)
                        .background(orbColor.copy(alpha = 0.14f))
                        .border(2.dp, orbColor.copy(alpha = 0.55f), CircleShape)
                        .clickable {
                            when {
                                vpn.state == VpnState.KILL_SWITCH_LOCKED -> holder.unlockKillSwitch()
                                vpn.state.isActive -> holder.stopVpn()
                                else -> onConnectClick()
                            }
                        },
                    contentAlignment = Alignment.Center,
                ) {
                    Box(
                        modifier = Modifier
                            .size(96.dp)
                            .clip(CircleShape)
                            .background(orbColor),
                        contentAlignment = Alignment.Center,
                    ) {
                        Icon(
                            imageVector = if (vpn.state == VpnState.KILL_SWITCH_LOCKED) LsIcons.Lock else LsIcons.Power,
                            contentDescription = "Toggle VPN",
                            tint = Color.White,
                            modifier = Modifier.size(44.dp),
                        )
                    }
                }

                Spacer(Modifier.height(14.dp))

                if (vpn.state == VpnState.KILL_SWITCH_LOCKED) {
                    Text(
                        text = tr("Traffic blocked to prevent leaks · Tap orb to unlock", "ترافیک برای جلوگیری از نشت مسدود شد · برای باز کردن لمس کنید"),
                        color = pal.danger,
                        style = MaterialTheme.typography.bodySmall,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                } else if (vpn.state == VpnState.CONNECTED && vpn.connectedAtMs > 0L) {
                    val elapsed = formatDuration((nowTick - vpn.connectedAtMs).coerceAtLeast(0L))
                    val memLabel = if (vpn.memoryBytes > 0L) " · RAM ${formatBytes(vpn.memoryBytes)}" else ""
                    Text(
                        text = "$elapsed$memLabel",
                        color = pal.textMuted,
                        style = MaterialTheme.typography.labelMedium,
                    )
                } else if (!vpn.error.isNullOrBlank()) {
                    Text(
                        text = vpn.error,
                        color = pal.danger,
                        style = MaterialTheme.typography.bodySmall,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                } else {
                    Text(
                        text = tr("Tap to connect securely", "برای اتصال امن لمس کنید"),
                        color = pal.textMuted,
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
            }
        }

        // ─── Active Server Picker Card ───
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(16.dp))
                .background(pal.surface)
                .border(1.dp, pal.border, RoundedCornerShape(16.dp))
                .clickable { onOpenServers() }
                .padding(horizontal = 14.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.weight(1f)) {
                val code = activeNode?.let { CountryFlags.detectCode(it.name) }
                Text(
                    text = if (settings.autoSelectFastest) "\u26A1" else CountryFlags.emojiForCode(code),
                    fontSize = 24.sp,
                )
                Spacer(Modifier.width(12.dp))
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = when {
                            settings.autoSelectFastest && state.persisted.servers.size >= 2 ->
                                tr("Auto Fastest (${state.persisted.servers.size})", "خودکار (سریع‌ترین · ${state.persisted.servers.size})")
                            activeNode != null -> CountryFlags.cleanName(activeNode.name)
                            else -> tr("No server selected — Tap to add", "سروری انتخاب نشده — لمس کنید")
                        },
                        color = pal.text,
                        style = MaterialTheme.typography.titleMedium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        text = activeNode?.let { "${it.protocol.label()} · ${it.addressDisplay()}" }
                            ?: tr("Paste or scan a subscription link", "لینک اشتراک یا سرور اضافه کنید"),
                        color = pal.textMuted,
                        style = MaterialTheme.typography.bodySmall,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            Text(
                text = tr("Change", "تغییر"),
                color = pal.primaryBright,
                style = MaterialTheme.typography.labelLarge,
            )
        }

        // ─── 2×2 Live Metrics Grid ───
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.fillMaxWidth()) {
            MetricBox(
                title = tr("Download", "دانلود"),
                value = formatSpeed(vpn.downSpeedBps),
                sub = formatBytes(vpn.downTotalBytes),
                accent = pal.primaryBright,
                modifier = Modifier.weight(1f),
            )
            MetricBox(
                title = tr("Upload", "آپلود"),
                value = formatSpeed(vpn.upSpeedBps),
                sub = formatBytes(vpn.upTotalBytes),
                accent = pal.success,
                modifier = Modifier.weight(1f),
            )
        }
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.fillMaxWidth()) {
            val pingVal = vpn.latencyMs ?: activeNode?.let { state.latencies[it.id] }
            MetricBox(
                title = tr("Real Delay", "پینگ واقعی"),
                value = pingVal?.let { "$it ms" } ?: "—",
                sub = tr("Tap to test", "لمس برای تست"),
                accent = pingColor(pingVal),
                modifier = Modifier
                    .weight(1f)
                    .clickable {
                        if (vpn.state == VpnState.CONNECTED) holder.probeActiveTunnel()
                        else activeNode?.let { holder.pingSingleServer(it) }
                    },
            )
            MetricBox(
                title = tr("Exit IP", "آی‌پی خروجی"),
                value = state.publicIp?.first ?: "—",
                sub = state.publicIp?.second?.let { "${CountryFlags.emojiForCode(it)} $it" }
                    ?: tr("Tap to check", "لمس برای بررسی"),
                accent = pal.info,
                modifier = Modifier
                    .weight(1f)
                    .clickable { holder.refreshPublicIp() },
            )
        }

        // ─── Quick Toggles Card ───
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(16.dp))
                .background(pal.surface)
                .border(1.dp, pal.border, RoundedCornerShape(16.dp))
                .padding(horizontal = 14.dp, vertical = 10.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            QuickSwitchRow(
                title = tr("Smart Iran Routing", "مسیریابی هوشمند ایران"),
                subtitle = tr("Iranian sites & apps go Direct", "سایت‌ها و اپلیکیشن‌های ایرانی مستقیم"),
                checked = settings.routingMode == RoutingMode.SMART,
                onCheckedChange = { smart ->
                    holder.updateSettings { it.copy(routingMode = if (smart) RoutingMode.SMART else RoutingMode.GLOBAL) }
                },
            )
            QuickSwitchRow(
                title = tr("Kill Switch", "کیل‌سوئیچ"),
                subtitle = tr("Block traffic if tunnel drops unexpectedly", "مسدودسازی شبکه هنگام قطع ناگهانی تونل"),
                checked = settings.killSwitch,
                onCheckedChange = { on -> holder.updateSettings { it.copy(killSwitch = on) } },
            )
            QuickSwitchRow(
                title = tr("Auto Fastest Server", "انتخاب خودکار سریع‌ترین سرور"),
                subtitle = tr("Native sing-box urltest", "تست خودکار هوشمند"),
                checked = settings.autoSelectFastest,
                onCheckedChange = { on -> holder.updateSettings { it.copy(autoSelectFastest = on) } },
            )
        }

        // ─── Active Subscription Quota & Version Notices ───
        val activeSub = activeNode?.subscriptionId?.let { sid -> state.persisted.subscriptions.find { it.id == sid } }
            ?: state.persisted.subscriptions.firstOrNull()
        if (activeSub != null) {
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
                    Text(activeSub.name, color = pal.text, style = MaterialTheme.typography.titleMedium)
                    val remDays = activeSub.remainingDays()
                    if (remDays != null) {
                        val dayText = if (remDays < 0) tr("Expired", "منقضی‌شده") else tr("${remDays}d left", "$remDays روز باقی‌مانده")
                        Text(dayText, color = if (remDays <= 3) pal.warning else pal.textMuted, style = MaterialTheme.typography.labelMedium)
                    }
                }
                val total = activeSub.total
                if (total != null && total > 0L) {
                    val used = activeSub.usedBytes()
                    val ratio = (used.toFloat() / total.toFloat()).coerceIn(0f, 1f)
                    LinearProgressIndicator(
                        progress = { ratio },
                        modifier = Modifier.fillMaxWidth().height(7.dp).clip(RoundedCornerShape(4.dp)),
                        color = if (ratio > 0.85f) pal.warning else pal.primary,
                        trackColor = pal.surfaceElevated,
                    )
                    Text(
                        text = "${formatBytes(used)} / ${formatBytes(total)}",
                        color = pal.textMuted,
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
                for (notice in activeSub.infoNotices.take(3)) {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(10.dp))
                            .background(pal.primarySubtle)
                            .padding(horizontal = 10.dp, vertical = 6.dp),
                    ) {
                        Text(notice, color = pal.primaryBright, style = MaterialTheme.typography.bodySmall)
                    }
                }
            }
        }
        Spacer(Modifier.navigationBarsPadding().height(92.dp))
    }
}

@Composable
private fun MetricBox(
    title: String,
    value: String,
    sub: String,
    accent: Color,
    modifier: Modifier = Modifier,
) {
    val pal = LocalLoneShieldPalette.current
    Column(
        modifier = modifier
            .clip(RoundedCornerShape(14.dp))
            .background(pal.surface)
            .border(1.dp, pal.border, RoundedCornerShape(14.dp))
            .padding(12.dp),
    ) {
        Text(title, color = pal.textMuted, style = MaterialTheme.typography.labelSmall)
        Spacer(Modifier.height(4.dp))
        Text(
            text = value,
            color = accent,
            style = MaterialTheme.typography.titleMedium.copy(fontWeight = FontWeight.Bold),
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        Text(sub, color = pal.textMuted, style = MaterialTheme.typography.labelSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
fun QuickSwitchRow(
    title: String,
    subtitle: String? = null,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
) {
    val pal = LocalLoneShieldPalette.current
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Column(modifier = Modifier.weight(1f).padding(end = 10.dp)) {
            Text(title, color = pal.text, style = MaterialTheme.typography.bodyLarge)
            if (!subtitle.isNullOrBlank()) {
                Text(subtitle, color = pal.textMuted, style = MaterialTheme.typography.bodySmall)
            }
        }
        Switch(
            checked = checked,
            onCheckedChange = onCheckedChange,
            colors = SwitchDefaults.colors(
                checkedThumbColor = Color.White,
                checkedTrackColor = pal.primary,
                uncheckedThumbColor = pal.textMuted,
                uncheckedTrackColor = pal.surfaceElevated,
            ),
        )
    }
}

@Composable
fun pingColor(ms: Long?): Color {
    val pal = LocalLoneShieldPalette.current
    return when {
        ms == null -> pal.textMuted
        ms < 250L -> pal.success
        ms < 550L -> pal.warning
        else -> pal.danger
    }
}
