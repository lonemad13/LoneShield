package com.loneshield.android.vpn

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.net.VpnService
import androidx.core.content.ContextCompat
import com.loneshield.android.state.StateStore

/**
 * Starts LoneShield's headless `:vpn` service directly on device boot when `autoConnectOnBoot`
 * is enabled and VPN permission was already granted. Never starts the UI process!
 */
class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent?) {
        if (intent?.action != Intent.ACTION_BOOT_COMPLETED) return
        runCatching {
            val (state, _) = StateStore(context).load()
            if (state.settings.autoConnectOnBoot && state.servers.isNotEmpty() && VpnService.prepare(context) == null) {
                val svc = Intent(context, LoneShieldVpnService::class.java).setAction(VpnIpc.ACTION_START)
                ContextCompat.startForegroundService(context, svc)
            }
        }
    }
}
