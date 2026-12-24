package com.loneshield.android.state

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import com.loneshield.android.model.PersistedState
import com.loneshield.android.model.StateCodec
import com.loneshield.android.model.nowMs
import org.json.JSONObject
import java.io.File
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Hardware-backed Android Keystore AES-256-GCM encrypted persistent store with atomic replace
 * and corrupt-file quarantine. Zero external dependencies, minimal heap footprint.
 */
class StateStore(context: Context) {
    private val dataDir = File(context.filesDir, "loneshield").apply { mkdirs() }
    private val stateFile = File(dataDir, "state.ls")
    private val lock = Any()

    fun load(): Pair<PersistedState, String?> = synchronized(lock) {
        if (!stateFile.exists()) return PersistedState() to null
        return try {
            val raw = stateFile.readBytes()
            val plain = decrypt(raw)
            val parsed = StateCodec.decode(JSONObject(String(plain, Charsets.UTF_8)))
            plain.fill(0)
            parsed to null
        } catch (e: Exception) {
            val quarantine = File(dataDir, "state.corrupt-${nowMs()}.ls")
            stateFile.renameTo(quarantine)
            PersistedState() to "Saved state could not be loaded (${e.message})"
        }
    }

    fun save(state: PersistedState) = synchronized(lock) {
        dataDir.mkdirs()
        val plain = StateCodec.encode(state).toString().toByteArray(Charsets.UTF_8)
        val encrypted = try {
            encrypt(plain)
        } finally {
            plain.fill(0)
        }
        val tmp = File(dataDir, "state.${nowMs()}.tmp")
        tmp.writeBytes(encrypted)
        if (!tmp.renameTo(stateFile)) {
            stateFile.delete()
            if (!tmp.renameTo(stateFile)) {
                tmp.copyTo(stateFile, overwrite = true)
                tmp.delete()
            }
        }
    }

    private fun getOrCreateKey(): SecretKey {
        val ks = KeyStore.getInstance(KEYSTORE_PROVIDER).apply { load(null) }
        (ks.getKey(KEY_ALIAS, null) as? SecretKey)?.let { return it }
        val gen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE_PROVIDER)
        val spec = KeyGenParameterSpec.Builder(
            KEY_ALIAS,
            KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
        )
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .build()
        gen.init(spec)
        return gen.generateKey()
    }

    private fun encrypt(plain: ByteArray): ByteArray {
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, getOrCreateKey())
        val iv = cipher.iv // 12 bytes
        val ct = cipher.doFinal(plain)
        return MAGIC + byteArrayOf(iv.size.toByte()) + iv + ct
    }

    private fun decrypt(blob: ByteArray): ByteArray {
        if (blob.size < MAGIC.size + 1 + 12 + 16 || !blob.copyOfRange(0, MAGIC.size).contentEquals(MAGIC)) {
            throw IllegalArgumentException("Invalid encrypted state header")
        }
        val ivLen = blob[MAGIC.size].toInt() and 0xFF
        val ivStart = MAGIC.size + 1
        val iv = blob.copyOfRange(ivStart, ivStart + ivLen)
        val ct = blob.copyOfRange(ivStart + ivLen, blob.size)
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.DECRYPT_MODE, getOrCreateKey(), GCMParameterSpec(128, iv))
        return cipher.doFinal(ct)
    }

    companion object {
        private const val KEYSTORE_PROVIDER = "AndroidKeyStore"
        private const val KEY_ALIAS = "loneshield_state_aes256"
        private const val TRANSFORMATION = "AES/GCM/NoPadding"
        private val MAGIC = "LSAND01\u0000".toByteArray(Charsets.US_ASCII)
    }
}
