package com.loneshield.android.vpn

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.VpnService
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import androidx.core.content.ContextCompat
import com.loneshield.android.MainActivity

/**
 * 1-tap Android Quick Settings Tile for connecting/disconnecting LoneShield directly from the
 * notification shade without opening the full UI (0 extra UI RAM!).
 */
class LoneShieldTileService : TileService() {

    private var currentState = VpnState.DISCONNECTED
    private var currentServer = ""
    private var registered = false

    private val receiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            if (intent?.action == VpnIpc.ACTION_STATE_BROADCAST) {
                currentState = VpnState.fromCode(intent.getIntExtra("state", 0))
                currentServer = intent.getStringExtra("serverName").orEmpty()
                renderTile()
            }
        }
    }

    override fun onStartListening() {
        super.onStartListening()
        if (!registered) {
            val filter = IntentFilter(VpnIpc.ACTION_STATE_BROADCAST)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                registerReceiver(receiver, filter, RECEIVER_NOT_EXPORTED)
            } else {
                @Suppress("DEPRECATION")
                registerReceiver(receiver, filter)
            }
            registered = true
        }
        renderTile()
    }

    override fun onStopListening() {
        if (registered) {
            runCatching { unregisterReceiver(receiver) }
            registered = false
        }
        super.onStopListening()
    }

    override fun onClick() {
        super.onClick()
        if (currentState.isActive) {
            val stopIntent = Intent(this, LoneShieldVpnService::class.java).setAction(VpnIpc.ACTION_STOP)
            startService(stopIntent)
        } else {
            val prep = VpnService.prepare(this)
            if (prep != null) {
                // Need interactive VPN consent dialog first
                val launch = Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
                    val pi = android.app.PendingIntent.getActivity(
                        this, 20, launch,
                        android.app.PendingIntent.FLAG_IMMUTABLE or android.app.PendingIntent.FLAG_UPDATE_CURRENT,
                    )
                    startActivityAndCollapse(pi)
                } else {
                    @Suppress("DEPRECATION")
                    startActivityAndCollapse(launch)
                }
            } else {
                val startIntent = Intent(this, LoneShieldVpnService::class.java).setAction(VpnIpc.ACTION_START)
                ContextCompat.startForegroundService(this, startIntent)
            }
        }
    }

    private fun renderTile() {
        val tile = qsTile ?: return
        tile.label = "LoneShield"
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            tile.subtitle = when (currentState) {
                VpnState.CONNECTED -> currentServer.ifBlank { "Connected" }
                VpnState.STARTING -> "Connecting..."
                VpnState.KILL_SWITCH_LOCKED -> "Kill Switch"
                else -> "Off"
            }
        }
        tile.state = when (currentState) {
            VpnState.CONNECTED, VpnState.STARTING, VpnState.KILL_SWITCH_LOCKED -> Tile.STATE_ACTIVE
            else -> Tile.STATE_INACTIVE
        }
        tile.updateTile()
    }
}
