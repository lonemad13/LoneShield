package com.loneshield.android.ui.screens

import android.content.Intent
import android.provider.Settings
import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.LinearProgressIndicator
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
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import com.loneshield.android.BuildConfig
import com.loneshield.android.core.CheckStatus
import com.loneshield.android.model.DnsProtocol
import com.loneshield.android.model.Language
import com.loneshield.android.ui.AppStateHolder
import com.loneshield.android.ui.UiState
import com.loneshield.android.ui.components.QrCodeImage
import com.loneshield.android.ui.i18n.LocalLanguage
import com.loneshield.android.ui.i18n.tr
import com.loneshield.android.ui.theme.LocalLoneShieldPalette

@Composable
fun ToolsSettingsScreen(
    state: UiState,
    holder: AppStateHolder,
    onRequestExportBackup: (String) -> Unit,
    onRequestImportBackup: (String) -> Unit,
) {
    val pal = LocalLoneShieldPalette.current
    val lang = LocalLanguage.current
    val context = LocalContext.current
    val clipboard = LocalClipboardManager.current
    val settings = state.persisted.settings

    var showLogsDialog by remember { mutableStateOf(false) }
    var backupDialogMode by remember { mutableStateOf<String?>(null) } // "export" | "import"

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 14.dp, vertical = 10.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        // ─── Quick Diagnostics ───
        SectionCard(title = tr("Quick Diagnostics", "عیب‌یابی سریع")) {
            Button(
                onClick = { holder.runDiagnostics() },
                enabled = state.busyTag != "diagnostics",
                modifier = Modifier.fillMaxWidth(),
                colors = ButtonDefaults.buttonColors(containerColor = pal.primary),
                shape = RoundedCornerShape(12.dp),
            ) {
                Text(
                    if (state.busyTag == "diagnostics") tr("Testing...", "در حال بررسی...")
                    else tr("Run 4-Point Health Check", "شروع تست سلامت شبکه و DNS"),
                    color = Color.White,
                )
            }
            state.diagnostics?.let { report ->
                for (item in report.items) {
                    val col = when (item.status) {
                        CheckStatus.PASS -> pal.success
                        CheckStatus.WARN -> pal.warning
                        CheckStatus.FAIL -> pal.danger
                    }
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
                            Text(if (lang == Language.FA) item.titleFa else item.titleEn, color = pal.text, style = MaterialTheme.typography.bodyMedium)
                            Text(if (lang == Language.FA) item.detailFa else item.detailEn, color = pal.textMuted, style = MaterialTheme.typography.bodySmall)
                        }
                        Text(
                            text = when (item.status) {
                                CheckStatus.PASS -> "OK"
                                CheckStatus.WARN -> "!"
                                CheckStatus.FAIL -> "X"
                            },
                            color = col,
                            style = MaterialTheme.typography.labelLarge,
                        )
                    }
                }
            }
        }

        // ─── Native Android Kill Switch Shortcut ───
        SectionCard(title = tr("Android Always-On VPN & Kill Switch", "کیل‌سوئیچ بومی اندروید")) {
            Text(
                text = tr(
                    "Android provides a kernel-level Kill Switch built into VPN Settings (enable 'Always-on VPN' and 'Block connections without VPN').",
                    "اندروید کیل‌سوئیچ سطح کرنل داخلی دارد؛ با دکمه زیر وارد تنظیمات VPN گوشی شده و گزینه‌های Always-on VPN و Block connections without VPN را فعال کنید.",
                ),
                color = pal.textMuted,
                style = MaterialTheme.typography.bodySmall,
            )
            OutlinedButton(
                onClick = {
                    runCatching {
                        context.startActivity(Intent(Settings.ACTION_VPN_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                    }
                },
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text(tr("Open Android VPN Settings", "باز کردن تنظیمات VPN اندروید"), color = pal.primaryBright)
            }
        }

        // ─── Hotspot / LAN Proxy Sharing ───
        SectionCard(title = tr("Hotspot & LAN Sharing", "اشتراک شبکه محلی (Hotspot / LAN)")) {
            QuickSwitchRow(
                title = tr("Enable LAN Proxy Listener", "فعال‌سازی اشتراک پروکسی محلی"),
                subtitle = tr(
                    "Share VPN on 0.0.0.0:${settings.lanPort} (HTTP & SOCKS5)",
                    "اشتراک پروکسی HTTP/SOCKS5 روی پورت ${settings.lanPort}",
                ),
                checked = settings.lanShare,
                onCheckedChange = { on -> holder.updateSettings { it.copy(lanShare = on) } },
            )
            if (settings.lanShare) {
                val lanIp = remember(settings.lanShare) { holder.localLanIpv4() ?: "192.168.43.1" }
                val proxyUri = if (settings.lanAuth && settings.lanPassword.isNotBlank()) {
                    "http://${settings.lanUser}:${settings.lanPassword}@$lanIp:${settings.lanPort}"
                } else {
                    "http://$lanIp:${settings.lanPort}"
                }
                Column(horizontalAlignment = Alignment.CenterHorizontally, modifier = Modifier.fillMaxWidth()) {
                    QrCodeImage(proxyUri, modifier = Modifier.size(160.dp))
                    Spacer(Modifier.height(6.dp))
                    Text("$lanIp:${settings.lanPort}", color = pal.primaryBright, style = MaterialTheme.typography.titleMedium)
                    if (settings.lanAuth) {
                        Text("${settings.lanUser} / ${settings.lanPassword}", color = pal.textMuted, style = MaterialTheme.typography.bodySmall)
                    }
                }
            }
        }

        // ─── Core & DNS Settings ───
        SectionCard(title = tr("Network, DNS & Battery", "تنظیمات شبکه، DNS و بهینه‌سازی")) {
            QuickSwitchRow(
                title = tr("Block IPv6 Leaks", "مسدودسازی نشت IPv6"),
                checked = settings.blockIpv6Leaks,
                onCheckedChange = { v -> holder.updateSettings { it.copy(blockIpv6Leaks = v) } },
            )
            QuickSwitchRow(
                title = tr("Private Proxy DNS (Anti-Poisoning)", "DNS خصوصی اکید (ضد مسمومیت)"),
                checked = settings.dnsPrivate,
                onCheckedChange = { v -> holder.updateSettings { it.copy(dnsPrivate = v) } },
            )
            QuickSwitchRow(
                title = tr("TLS Fragment (Anti-DPI)", "تکه‌تکه‌سازی پیش‌فرض TLS"),
                checked = settings.tlsFragmentDefault,
                onCheckedChange = { v -> holder.updateSettings { it.copy(tlsFragmentDefault = v) } },
            )
            QuickSwitchRow(
                title = tr("Auto-Refresh Subs on Launch", "بروزرسانی خودکار اشتراک هنگام اجرا"),
                checked = settings.autoRefreshOnStartup,
                onCheckedChange = { v -> holder.updateSettings { it.copy(autoRefreshOnStartup = v) } },
            )
            QuickSwitchRow(
                title = tr("Auto-Connect on Device Boot", "اتصال خودکار پس از روشن شدن گوشی"),
                checked = settings.autoConnectOnBoot,
                onCheckedChange = { v -> holder.updateSettings { it.copy(autoConnectOnBoot = v) } },
            )
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), modifier = Modifier.fillMaxWidth()) {
                SegmentPill("DoT", settings.proxyDnsProtocol == DnsProtocol.TLS, Modifier.weight(1f)) {
                    holder.updateSettings { it.copy(proxyDnsProtocol = DnsProtocol.TLS) }
                }
                SegmentPill("DoH", settings.proxyDnsProtocol == DnsProtocol.HTTPS, Modifier.weight(1f)) {
                    holder.updateSettings { it.copy(proxyDnsProtocol = DnsProtocol.HTTPS) }
                }
                SegmentPill("UDP", settings.proxyDnsProtocol == DnsProtocol.UDP, Modifier.weight(1f)) {
                    holder.updateSettings { it.copy(proxyDnsProtocol = DnsProtocol.UDP) }
                }
            }
            OutlinedButton(
                onClick = {
                    holder.requestLogs()
                    showLogsDialog = true
                },
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text(tr("View Core Logs", "مشاهده گزارش زنده هسته"), color = pal.text)
            }
        }

        // ─── Encrypted Cross-Platform Backup (.lsbackup) ───
        SectionCard(title = tr("Encrypted Backup (.lsbackup)", "پشتیبان‌گیری رمزنگاری‌شده (.lsbackup)")) {
            Text(
                text = tr(
                    "Argon2id + XChaCha20-Poly1305 format — 100% compatible with LoneShield Windows & Linux.",
                    "سازگار ۱۰۰٪ با نسخه ویندوز و لینوکس LoneShield برای انتقال سرورها، اشتراک‌ها و قوانین.",
                ),
                color = pal.textMuted,
                style = MaterialTheme.typography.bodySmall,
            )
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                Button(
                    onClick = { backupDialogMode = "export" },
                    modifier = Modifier.weight(1f),
                    colors = ButtonDefaults.buttonColors(containerColor = pal.primary),
                ) { Text(tr("Export", "خروجی"), color = Color.White) }
                OutlinedButton(
                    onClick = { backupDialogMode = "import" },
                    modifier = Modifier.weight(1f),
                ) { Text(tr("Restore", "بازیابی"), color = pal.primaryBright) }
            }
        }

        // ─── GitHub Releases SHA-256 Auto-Updater ───
        SectionCard(title = tr("Updates & About", "بروزرسانی و درباره LoneShield")) {
            Text(
                text = "LoneShield Android v${BuildConfig.VERSION_NAME} · sing-box 1.14.8 (Low-RAM)",
                color = pal.textMuted,
                style = MaterialTheme.typography.bodySmall,
            )
            state.updateProgress?.let { p ->
                LinearProgressIndicator(
                    progress = { p },
                    modifier = Modifier.fillMaxWidth().height(7.dp).clip(RoundedCornerShape(4.dp)),
                    color = pal.primary,
                )
            }
            val info = state.updateInfo
            if (info != null && info.updateAvailable && info.apkUrl != null) {
                Button(
                    onClick = { holder.downloadAndInstallUpdate(info) },
                    enabled = state.updateProgress == null,
                    modifier = Modifier.fillMaxWidth(),
                    colors = ButtonDefaults.buttonColors(containerColor = pal.success),
                ) {
                    Text(tr("Install v${info.latestVersion} (SHA-256 Verified)", "نصب نسخه v${info.latestVersion} (تایید SHA-256)"), color = Color.White)
                }
            } else {
                OutlinedButton(
                    onClick = { holder.checkForUpdates() },
                    enabled = state.busyTag != "update",
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(
                        if (state.busyTag == "update") "..." else tr("Check for Updates", "بررسی بروزرسانی"),
                        color = pal.primaryBright,
                    )
                }
            }
        }
    }

    if (showLogsDialog) {
        AlertDialog(
            onDismissRequest = { showLogsDialog = false },
            containerColor = pal.surface,
            title = { Text(tr("Core Logs", "گزارش هسته"), color = pal.text) },
            text = {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(320.dp)
                        .clip(RoundedCornerShape(10.dp))
                        .background(pal.bg)
                        .verticalScroll(rememberScrollState())
                        .padding(10.dp),
                ) {
                    val text = if (state.logs.isEmpty()) tr("No log entries yet.", "هنوز گزارشی ثبت نشده.")
                    else state.logs.joinToString("\n")
                    Text(text, color = pal.textMuted, style = MaterialTheme.typography.bodySmall)
                }
            },
            confirmButton = {
                TextButton(onClick = {
                    clipboard.setText(AnnotatedString(state.logs.joinToString("\n")))
                }) { Text(tr("Copy", "کپی"), color = pal.primaryBright) }
            },
            dismissButton = {
                Row {
                    TextButton(onClick = { holder.clearLogs() }) { Text(tr("Clear", "پاک کردن"), color = pal.danger) }
                    TextButton(onClick = { showLogsDialog = false }) { Text(tr("Close", "بستن"), color = pal.textMuted) }
                }
            },
        )
    }

    backupDialogMode?.let { mode ->
        var password by remember { mutableStateOf("") }
        AlertDialog(
            onDismissRequest = { backupDialogMode = null },
            containerColor = pal.surface,
            title = {
                Text(
                    if (mode == "export") tr("Encrypt Backup", "رمزنگاری فایل پشتیبان")
                    else tr("Decrypt Backup", "رمزگشایی فایل پشتیبان"),
                    color = pal.text,
                )
            },
            text = {
                OutlinedTextField(
                    value = password,
                    onValueChange = { password = it },
                    placeholder = { Text(tr("Password (min 6 chars)", "رمز عبور (حداقل ۶ کاراکتر)")) },
                    visualTransformation = PasswordVisualTransformation(),
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
            },
            confirmButton = {
                Button(
                    onClick = {
                        if (password.length >= 6) {
                            val pw = password
                            backupDialogMode = null
                            if (mode == "export") onRequestExportBackup(pw) else onRequestImportBackup(pw)
                        }
                    },
                    enabled = password.length >= 6,
                    colors = ButtonDefaults.buttonColors(containerColor = pal.primary),
                ) { Text(tr("Continue", "ادامه"), color = Color.White) }
            },
            dismissButton = {
                TextButton(onClick = { backupDialogMode = null }) {
                    Text(tr("Cancel", "لغو"), color = pal.textMuted)
                }
            },
        )
    }
}

@Composable
private fun SectionCard(
    title: String,
    content: @Composable () -> Unit,
) {
    val pal = LocalLoneShieldPalette.current
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(16.dp))
            .background(pal.surface)
            .border(1.dp, pal.border, RoundedCornerShape(16.dp))
            .padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Text(title, color = pal.text, style = MaterialTheme.typography.titleMedium)
        content()
    }
}
