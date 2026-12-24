package com.loneshield.android.state

import com.loneshield.android.BuildConfig
import com.loneshield.android.model.PersistedState
import com.loneshield.android.model.StateCodec
import com.loneshield.android.model.nowMs
import org.bouncycastle.crypto.engines.ChaCha7539Engine
import org.bouncycastle.crypto.generators.Argon2BytesGenerator
import org.bouncycastle.crypto.macs.Poly1305
import org.bouncycastle.crypto.params.Argon2Parameters
import org.bouncycastle.crypto.params.KeyParameter
import org.bouncycastle.crypto.params.ParametersWithIV
import org.json.JSONObject
import org.bouncycastle.util.encoders.Base64 as BcBase64
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.security.MessageDigest
import java.security.SecureRandom

/**
 * 100% wire-compatible `.lsbackup` (LSBACKUP) encrypted backup & restore codec!
 * Matches Windows & Linux LoneShield (`Argon2id m=64MiB t=3 p=1` + `XChaCha20-Poly1305` with
 * `LSBACKUP || headerJson` AAD) so backups transfer seamlessly between desktop and Android.
 */
object BackupCrypto {
    private val MAGIC = "LSBACKUP".toByteArray(Charsets.US_ASCII)
    private const val MAX_BACKUP_BYTES = 32 * 1024 * 1024
    private const val MAX_HEADER_BYTES = 32 * 1024

    fun encryptBackup(state: PersistedState, password: String): ByteArray {
        require(password.length >= 6) { "Backup password must be at least 6 characters" }
        val rng = SecureRandom()
        val salt = ByteArray(16).also { rng.nextBytes(it) }
        val nonce = ByteArray(24).also { rng.nextBytes(it) }
        val mKib = 64 * 1024
        val t = 3
        val p = 1

        val key = deriveArgon2id(password, salt, mKib, t, p)
        val headerObj = JSONObject().apply {
            put("version", 1)
            put("createdAt", nowMs())
            put("appVersion", BuildConfig.VERSION_NAME)
            put("saltB64", BcBase64.toBase64String(salt))
            put("nonceB64", BcBase64.toBase64String(nonce))
            put("argon2MKib", mKib)
            put("argon2T", t)
            put("argon2P", p)
        }
        val headerBytes = headerObj.toString().toByteArray(Charsets.UTF_8)
        val aad = MAGIC + headerBytes
        val plain = StateCodec.encode(state).toString().toByteArray(Charsets.UTF_8)
        val ciphertext = try {
            xchacha20Poly1305Encrypt(key, nonce, plain, aad)
        } finally {
            key.fill(0)
            plain.fill(0)
        }

        val out = ByteBuffer.allocate(8 + 4 + headerBytes.size + ciphertext.size)
            .order(ByteOrder.LITTLE_ENDIAN)
        out.put(MAGIC)
        out.putInt(headerBytes.size)
        out.put(headerBytes)
        out.put(ciphertext)
        return out.array()
    }

    fun decryptBackup(bytes: ByteArray, password: String): PersistedState {
        require(bytes.size in 12..MAX_BACKUP_BYTES) { "Invalid LoneShield backup file size" }
        require(bytes.copyOfRange(0, 8).contentEquals(MAGIC)) {
            "File is not a valid LoneShield backup (.lsbackup)"
        }
        val headerLen = ByteBuffer.wrap(bytes, 8, 4).order(ByteOrder.LITTLE_ENDIAN).int
        require(headerLen in 1..MAX_HEADER_BYTES && 12 + headerLen < bytes.size) {
            "Corrupted backup header"
        }
        val headerBytes = bytes.copyOfRange(12, 12 + headerLen)
        val ciphertext = bytes.copyOfRange(12 + headerLen, bytes.size)
        require(ciphertext.size >= 16) { "Corrupted backup ciphertext" }

        val header = JSONObject(String(headerBytes, Charsets.UTF_8))
        require(header.optInt("version", -1) == 1) { "Unsupported backup format version" }
        val salt = BcBase64.decode(header.getString("saltB64"))
        val nonce = BcBase64.decode(header.getString("nonceB64"))
        require(salt.size == 16 && nonce.size == 24) { "Invalid backup cryptographic parameters" }

        val mKib = header.getInt("argon2MKib")
        val t = header.getInt("argon2T")
        val p = header.getInt("argon2P")
        require(mKib in (8 * 1024)..(128 * 1024) && t in 1..5 && p in 1..4) {
            "Backup KDF parameters out of safe bounds"
        }

        val key = deriveArgon2id(password, salt, mKib, t, p)
        val aad = MAGIC + headerBytes
        val plain = try {
            xchacha20Poly1305Decrypt(key, nonce, ciphertext, aad)
        } finally {
            key.fill(0)
        }
        return try {
            StateCodec.decode(JSONObject(String(plain, Charsets.UTF_8)))
        } finally {
            plain.fill(0)
        }
    }

    private fun deriveArgon2id(password: String, salt: ByteArray, mKib: Int, t: Int, p: Int): ByteArray {
        val params = Argon2Parameters.Builder(Argon2Parameters.ARGON2_id)
            .withVersion(Argon2Parameters.ARGON2_VERSION_13)
            .withMemoryAsKB(mKib)
            .withIterations(t)
            .withParallelism(p)
            .withSalt(salt)
            .build()
        val gen = Argon2BytesGenerator()
        gen.init(params)
        val out = ByteArray(32)
        val pwBytes = password.toByteArray(Charsets.UTF_8)
        try {
            gen.generateBytes(pwBytes, out)
        } finally {
            pwBytes.fill(0)
        }
        return out
    }

    // ─── RFC 8439 / draft-irtf-cfrg-xchacha XChaCha20-Poly1305 ───

    private fun hchacha20(key: ByteArray, nonce16: ByteArray): ByteArray {
        val s = IntArray(16)
        s[0] = 0x61707865; s[1] = 0x3320646e; s[2] = 0x79622d32; s[3] = 0x6b206574
        for (i in 0 until 8) s[4 + i] = le32(key, i * 4)
        for (i in 0 until 4) s[12 + i] = le32(nonce16, i * 4)
        repeat(10) {
            qr(s, 0, 4, 8, 12); qr(s, 1, 5, 9, 13); qr(s, 2, 6, 10, 14); qr(s, 3, 7, 11, 15)
            qr(s, 0, 5, 10, 15); qr(s, 1, 6, 11, 12); qr(s, 2, 7, 8, 13); qr(s, 3, 4, 9, 14)
        }
        val out = ByteArray(32)
        for (i in 0 until 4) putLe32(out, i * 4, s[i])
        for (i in 0 until 4) putLe32(out, 16 + i * 4, s[12 + i])
        return out
    }

    private fun qr(s: IntArray, a: Int, b: Int, c: Int, d: Int) {
        s[a] += s[b]; s[d] = Integer.rotateLeft(s[d] xor s[a], 16)
        s[c] += s[d]; s[b] = Integer.rotateLeft(s[b] xor s[c], 12)
        s[a] += s[b]; s[d] = Integer.rotateLeft(s[d] xor s[a], 8)
        s[c] += s[d]; s[b] = Integer.rotateLeft(s[b] xor s[c], 7)
    }

    private fun le32(b: ByteArray, off: Int): Int =
        (b[off].toInt() and 0xFF) or
            ((b[off + 1].toInt() and 0xFF) shl 8) or
            ((b[off + 2].toInt() and 0xFF) shl 16) or
            ((b[off + 3].toInt() and 0xFF) shl 24)

    private fun putLe32(b: ByteArray, off: Int, v: Int) {
        b[off] = (v and 0xFF).toByte()
        b[off + 1] = ((v ushr 8) and 0xFF).toByte()
        b[off + 2] = ((v ushr 16) and 0xFF).toByte()
        b[off + 3] = ((v ushr 24) and 0xFF).toByte()
    }

    private fun computePoly1305Tag(subKey: ByteArray, nonce12: ByteArray, aad: ByteArray, ct: ByteArray): ByteArray {
        val block0 = ByteArray(64)
        val engine = ChaCha7539Engine()
        engine.init(true, ParametersWithIV(KeyParameter(subKey), nonce12))
        engine.processBytes(ByteArray(64), 0, 64, block0, 0)
        val polyKey = block0.copyOfRange(0, 32)
        val mac = Poly1305()
        mac.init(KeyParameter(polyKey))
        mac.update(aad, 0, aad.size)
        val aadPad = (16 - (aad.size % 16)) % 16
        if (aadPad > 0) mac.update(ByteArray(aadPad), 0, aadPad)
        mac.update(ct, 0, ct.size)
        val ctPad = (16 - (ct.size % 16)) % 16
        if (ctPad > 0) mac.update(ByteArray(ctPad), 0, ctPad)
        val lens = ByteBuffer.allocate(16).order(ByteOrder.LITTLE_ENDIAN)
            .putLong(aad.size.toLong())
            .putLong(ct.size.toLong())
            .array()
        mac.update(lens, 0, 16)
        val tag = ByteArray(16)
        mac.doFinal(tag, 0)
        polyKey.fill(0)
        block0.fill(0)
        return tag
    }

    internal fun xchacha20Poly1305Encrypt(key: ByteArray, nonce24: ByteArray, plain: ByteArray, aad: ByteArray): ByteArray {
        val subKey = hchacha20(key, nonce24.copyOfRange(0, 16))
        val nonce12 = ByteArray(12).also { System.arraycopy(nonce24, 16, it, 4, 8) }
        val ct = ByteArray(plain.size)
        val engine = ChaCha7539Engine()
        engine.init(true, ParametersWithIV(KeyParameter(subKey), nonce12))
        // Skip block 0 (counter 0 is Poly1305 one-time key; RFC 8439 encryption starts at counter 1)
        engine.processBytes(ByteArray(64), 0, 64, ByteArray(64), 0)
        engine.processBytes(plain, 0, plain.size, ct, 0)
        val tag = computePoly1305Tag(subKey, nonce12, aad, ct)
        subKey.fill(0)
        return ct + tag
    }

    internal fun xchacha20Poly1305Decrypt(key: ByteArray, nonce24: ByteArray, ctAndTag: ByteArray, aad: ByteArray): ByteArray {
        require(ctAndTag.size >= 16) { "Ciphertext truncated" }
        val ct = ctAndTag.copyOfRange(0, ctAndTag.size - 16)
        val tag = ctAndTag.copyOfRange(ctAndTag.size - 16, ctAndTag.size)
        val subKey = hchacha20(key, nonce24.copyOfRange(0, 16))
        val nonce12 = ByteArray(12).also { System.arraycopy(nonce24, 16, it, 4, 8) }
        val expected = computePoly1305Tag(subKey, nonce12, aad, ct)
        if (!MessageDigest.isEqual(expected, tag)) {
            subKey.fill(0)
            throw IllegalArgumentException("Wrong password or tampered backup file")
        }
        val plain = ByteArray(ct.size)
        val engine = ChaCha7539Engine()
        engine.init(false, ParametersWithIV(KeyParameter(subKey), nonce12))
        engine.processBytes(ByteArray(64), 0, 64, ByteArray(64), 0)
        engine.processBytes(ct, 0, ct.size, plain, 0)
        subKey.fill(0)
        return plain
    }
}
