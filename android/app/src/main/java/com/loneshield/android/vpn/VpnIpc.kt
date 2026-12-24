package com.loneshield.android.vpn

import android.os.Bundle

enum class VpnState(val code: Int) {
    DISCONNECTED(0),
    STARTING(1),
    CONNECTED(2),
    STOPPING(3),
    ERROR(4),
    KILL_SWITCH_LOCKED(5);

    val isActive: Boolean get() = this == STARTING || this == CONNECTED || this == KILL_SWITCH_LOCKED

    companion object {
        fun fromCode(code: Int): VpnState = entries.find { it.code == code } ?: DISCONNECTED
    }
}

data class VpnStatusSnapshot(
    val state: VpnState = VpnState.DISCONNECTED,
    val serverId: String? = null,
    val serverName: String = "",
    val connectedAtMs: Long = 0L,
    val upSpeedBps: Long = 0L,
    val downSpeedBps: Long = 0L,
    val upTotalBytes: Long = 0L,
    val downTotalBytes: Long = 0L,
    val latencyMs: Long? = null,
    val memoryBytes: Long = 0L,
    val error: String? = null,
    val probePort: Int = 0,
    val probeSecret: String = "",
) {
    fun toBundle(): Bundle = Bundle().apply {
        putInt("state", state.code)
        putString("serverId", serverId)
        putString("serverName", serverName)
        putLong("connectedAtMs", connectedAtMs)
        putLong("upSpeedBps", upSpeedBps)
        putLong("downSpeedBps", downSpeedBps)
        putLong("upTotalBytes", upTotalBytes)
        putLong("downTotalBytes", downTotalBytes)
        putLong("latencyMs", latencyMs ?: -1L)
        putLong("memoryBytes", memoryBytes)
        putString("error", error)
        putInt("probePort", probePort)
        putString("probeSecret", probeSecret)
    }

    companion object {
        fun fromBundle(b: Bundle): VpnStatusSnapshot {
            val lat = b.getLong("latencyMs", -1L)
            return VpnStatusSnapshot(
                state = VpnState.fromCode(b.getInt("state", 0)),
                serverId = b.getString("serverId"),
                serverName = b.getString("serverName", ""),
                connectedAtMs = b.getLong("connectedAtMs", 0L),
                upSpeedBps = b.getLong("upSpeedBps", 0L),
                downSpeedBps = b.getLong("downSpeedBps", 0L),
                upTotalBytes = b.getLong("upTotalBytes", 0L),
                downTotalBytes = b.getLong("downTotalBytes", 0L),
                latencyMs = if (lat > 0L) lat else null,
                memoryBytes = b.getLong("memoryBytes", 0L),
                error = b.getString("error"),
                probePort = b.getInt("probePort", 0),
                probeSecret = b.getString("probeSecret", ""),
            )
        }
    }
}

object VpnIpc {
    const val ACTION_START = "com.loneshield.android.vpn.START"
    const val ACTION_STOP = "com.loneshield.android.vpn.STOP"
    const val ACTION_UNLOCK_KILL_SWITCH = "com.loneshield.android.vpn.UNLOCK_KS"
    const val ACTION_STATE_BROADCAST = "com.loneshield.android.vpn.STATE_CHANGED"

    const val MSG_REGISTER_CLIENT = 1
    const val MSG_UNREGISTER_CLIENT = 2
    const val MSG_STATUS_UPDATE = 3
    const val MSG_REQUEST_LOGS = 4
    const val MSG_LOGS_UPDATE = 5
    const val MSG_CLEAR_LOGS = 6
    const val MSG_PROBE_ACTIVE = 7
}
