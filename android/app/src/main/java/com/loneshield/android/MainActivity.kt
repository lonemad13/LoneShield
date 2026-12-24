package com.loneshield.android

import android.Manifest
import android.content.ComponentCallbacks2
import android.content.pm.PackageManager
import android.net.VpnService
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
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
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.ContextCompat
import com.loneshield.android.ui.AppStateHolder
import com.loneshield.android.ui.components.LsIcons
import com.loneshield.android.ui.components.QrScannerDialog
import com.loneshield.android.ui.i18n.LocalLanguage
import com.loneshield.android.ui.i18n.tr
import com.loneshield.android.ui.screens.HomeScreen
import com.loneshield.android.ui.screens.RulesScreen
import com.loneshield.android.ui.screens.ServersScreen
import com.loneshield.android.ui.screens.ToolsSettingsScreen
import com.loneshield.android.ui.theme.LocalLoneShieldPalette
import com.loneshield.android.ui.theme.LoneShieldTheme

class MainActivity : ComponentActivity() {

    private lateinit var holder: AppStateHolder
    private var pendingBackupPassword: String = ""
    private var showQrScanner by mutableStateOf(false)

    private val vpnConsentLauncher = registerForActivityResult(
        ActivityResultContracts.StartActivityForResult(),
    ) { result ->
        if (result.resultCode == RESULT_OK) {
            holder.startVpn()
        }
    }

    private val notifPermLauncher = registerForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { _ ->
        proceedStartVpn()
    }

    private val cameraPermLauncher = registerForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { granted ->
        if (granted) showQrScanner = true
    }

    private val exportBackupLauncher = registerForActivityResult(
        ActivityResultContracts.CreateDocument("application/octet-stream"),
    ) { uri ->
        val pw = pendingBackupPassword
        pendingBackupPassword = ""
        if (uri != null && pw.isNotEmpty()) holder.exportBackupToUri(uri, pw)
    }

    private val importBackupLauncher = registerForActivityResult(
        ActivityResultContracts.OpenDocument(),
    ) { uri ->
        val pw = pendingBackupPassword
        pendingBackupPassword = ""
        if (uri != null && pw.isNotEmpty()) holder.importBackupFromUri(uri, pw)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        holder = AppStateHolder(applicationContext)

        setContent {
            val state by holder.ui.collectAsState()
            val settings = state.persisted.settings
            val snackbarHostState = remember { SnackbarHostState() }
            var activeTab by remember { mutableIntStateOf(0) }

            LaunchedEffect(state.toastMessage) {
                val msg = state.toastMessage
                if (!msg.isNullOrBlank()) {
                    snackbarHostState.showSnackbar(msg)
                    holder.clearToast()
                }
            }

            CompositionLocalProvider(LocalLanguage provides settings.language) {
                LoneShieldTheme(darkMode = settings.darkMode, isRtl = settings.language.isRtl) {
                    val pal = LocalLoneShieldPalette.current
                    Box(modifier = Modifier.fillMaxSize().background(pal.bg)) {
                        Column(modifier = Modifier.fillMaxSize()) {
                            // Configs tab (1) uses V2Box's own full-bleed top bar; other tabs use LoneShield header
                            if (activeTab != 1) {
                                TopHeaderBar(
                                    darkMode = settings.darkMode,
                                    langLabel = if (settings.language.isRtl) "EN" else "FA",
                                    onToggleTheme = { holder.updateSettings { it.copy(darkMode = !it.darkMode) } },
                                    onToggleLang = { holder.updateSettings { it.copy(language = it.language.toggle()) } },
                                )
                            }
                            Box(modifier = Modifier.weight(1f).fillMaxWidth()) {
                                when (activeTab) {
                                    0 -> HomeScreen(
                                        state = state,
                                        holder = holder,
                                        onConnectClick = { requestConnectVpn() },
                                        onOpenServers = { activeTab = 1 },
                                    )
                                    1 -> ServersScreen(
                                        state = state,
                                        holder = holder,
                                        onRequestScanQr = { requestOpenQrScanner() },
                                    )
                                    2 -> RulesScreen(state = state, holder = holder)
                                    else -> ToolsSettingsScreen(
                                        state = state,
                                        holder = holder,
                                        onRequestExportBackup = { pw ->
                                            pendingBackupPassword = pw
                                            exportBackupLauncher.launch("loneshield-backup.lsbackup")
                                        },
                                        onRequestImportBackup = { pw ->
                                            pendingBackupPassword = pw
                                            importBackupLauncher.launch(arrayOf("*/*"))
                                        },
                                    )
                                }
                            }
                        }

                        // Snackbar above floating bottom nav
                        SnackbarHost(
                            hostState = snackbarHostState,
                            modifier = Modifier
                                .align(Alignment.BottomCenter)
                                .navigationBarsPadding()
                                .padding(bottom = 82.dp),
                        )

                        // V2Box-style Floating Capsule Bottom Navigation Bar
                        FloatingCapsuleBottomNav(
                            activeTab = activeTab,
                            onSelect = { activeTab = it },
                            modifier = Modifier
                                .align(Alignment.BottomCenter)
                                .navigationBarsPadding()
                                .padding(horizontal = 18.dp, vertical = 10.dp),
                        )
                    }

                    if (showQrScanner) {
                        QrScannerDialog(
                            onScanned = { text ->
                                showQrScanner = false
                                holder.importInput(text)
                            },
                            onDismiss = { showQrScanner = false },
                        )
                    }
                }
            }
        }
    }

    override fun onStart() {
        super.onStart()
        holder.onForeground()
    }

    override fun onStop() {
        holder.onBackground()
        holder.trimUiMemory()
        super.onStop()
    }

    override fun onTrimMemory(level: Int) {
        super.onTrimMemory(level)
        if (level >= ComponentCallbacks2.TRIM_MEMORY_UI_HIDDEN && ::holder.isInitialized) {
            holder.trimUiMemory()
        }
    }

    override fun onDestroy() {
        holder.destroy()
        super.onDestroy()
    }

    private fun requestConnectVpn() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            notifPermLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
            return
        }
        proceedStartVpn()
    }

    private fun proceedStartVpn() {
        val prep = VpnService.prepare(this)
        if (prep != null) {
            vpnConsentLauncher.launch(prep)
        } else {
            holder.startVpn()
        }
    }

    private fun requestOpenQrScanner() {
        if (ContextCompat.checkSelfPermission(this, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
            showQrScanner = true
        } else {
            cameraPermLauncher.launch(Manifest.permission.CAMERA)
        }
    }
}

@Composable
private fun TopHeaderBar(
    darkMode: Boolean,
    langLabel: String,
    onToggleTheme: () -> Unit,
    onToggleLang: () -> Unit,
) {
    val pal = LocalLoneShieldPalette.current
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .background(pal.surface)
            .statusBarsPadding()
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(
                imageVector = LsIcons.Shield,
                contentDescription = null,
                tint = pal.primaryBright,
                modifier = Modifier.size(24.dp),
            )
            Spacer(Modifier.width(8.dp))
            Text("LoneShield", color = pal.text, style = MaterialTheme.typography.titleLarge)
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(
                modifier = Modifier
                    .clip(RoundedCornerShape(10.dp))
                    .background(pal.surfaceElevated)
                    .border(1.dp, pal.border, RoundedCornerShape(10.dp))
                    .clickable { onToggleTheme() }
                    .padding(horizontal = 10.dp, vertical = 6.dp),
            ) {
                Icon(
                    imageVector = if (darkMode) LsIcons.Sun else LsIcons.Moon,
                    contentDescription = "Theme",
                    tint = pal.text,
                    modifier = Modifier.size(18.dp),
                )
            }
            Box(
                modifier = Modifier
                    .clip(RoundedCornerShape(10.dp))
                    .background(pal.surfaceElevated)
                    .border(1.dp, pal.border, RoundedCornerShape(10.dp))
                    .clickable { onToggleLang() }
                    .padding(horizontal = 11.dp, vertical = 6.dp),
            ) {
                Text(langLabel, color = pal.text, style = MaterialTheme.typography.labelLarge)
            }
        }
    }
}

@Composable
private fun FloatingCapsuleBottomNav(
    activeTab: Int,
    onSelect: (Int) -> Unit,
    modifier: Modifier = Modifier,
) {
    val pal = LocalLoneShieldPalette.current
    val items = listOf(
        Triple(0, LsIcons.Home, tr("Home", "خانه")),
        Triple(1, LsIcons.MenuList, tr("Configs", "سرورها")),
        Triple(2, LsIcons.Rules, tr("Rules", "قوانین")),
        Triple(3, LsIcons.SettingsGear, tr("Settings", "تنظیمات")),
    )
    val capsuleBg = if (pal.isDark) Color(0xEB15151E) else Color(0xF5FFFFFF)
    val selectedPillBg = if (pal.isDark) Color(0xFF252534) else pal.primarySubtle
    val borderCol = if (pal.isDark) Color(0xFF323244) else pal.borderStrong

    Row(
        modifier = modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(50))
            .background(capsuleBg)
            .border(1.dp, borderCol, RoundedCornerShape(50))
            .padding(horizontal = 6.dp, vertical = 5.dp),
        horizontalArrangement = Arrangement.SpaceEvenly,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        for ((idx, icon, label) in items) {
            val selected = activeTab == idx
            Column(
                modifier = Modifier
                    .weight(1f)
                    .clip(RoundedCornerShape(50))
                    .background(if (selected) selectedPillBg else Color.Transparent)
                    .clickable { onSelect(idx) }
                    .padding(vertical = 7.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                Icon(
                    imageVector = icon,
                    contentDescription = label,
                    tint = if (selected) pal.primaryBright else pal.text,
                    modifier = Modifier.size(20.dp),
                )
                Text(
                    text = label,
                    color = if (selected) pal.primaryBright else pal.text,
                    fontSize = 10.5.sp,
                    maxLines = 1,
                )
            }
        }
    }
}
