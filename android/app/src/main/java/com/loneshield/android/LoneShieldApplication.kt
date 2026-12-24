package com.loneshield.android

import android.app.Application

/**
 * Lightweight Application entry point.
 * Intentionally avoids loading `libbox.so` in the UI process so the UI stays ultra-lean and
 * only the isolated `:vpn` process hosts the Go sing-box runtime.
 */
class LoneShieldApplication : Application() {
    override fun onCreate() {
        super.onCreate()
        instance = this
    }

    companion object {
        @Volatile
        lateinit var instance: LoneShieldApplication
            private set
    }
}
