//! Encrypted LoneShield backup & restore (`LSBACKUP` format).
//! Uses Argon2id (m=64 MiB, t=3, p=1) + XChaCha20-Poly1305 with header AAD authentication,
//! zeroized key material, and complete serialization of 100% of `PersistedState`.

use crate::state::{now_ms, PersistedState};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use std::path::Path;
use zeroize::Zeroizing;

pub const BACKUP_MAGIC: &[u8; 8] = b"LSBACKUP";
pub const BACKUP_EXT: &str = "lsbackup";
const MAX_BACKUP_BYTES: usize = 32 * 1024 * 1024;
const MAX_HEADER_BYTES: usize = 32 * 1024;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
struct BackupHeader {
    version: u32,
    created_at: u64,
    app_version: String,
    salt_b64: String,
    nonce_b64: String,
    argon2_m_kib: u32,
    argon2_t: u32,
    argon2_p: u32,
}

fn derive_key(
    password: &str,
    salt: &[u8],
    m_kib: u32,
    t: u32,
    p: u32,
) -> Result<Zeroizing<[u8; 32]>, String> {
    if !(8 * 1024..=128 * 1024).contains(&m_kib) || !(1..=5).contains(&t) || !(1..=4).contains(&p)
    {
        return Err("Backup KDF parameters out of safe bounds".into());
    }
    let params = Params::new(m_kib, t, p, Some(32))
        .map_err(|e| format!("Invalid KDF params: {e}"))?;
    let kdf = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = Zeroizing::new([0u8; 32]);
    kdf.hash_password_into(password.as_bytes(), salt, key.as_mut())
        .map_err(|e| format!("Key derivation failed: {e}"))?;
    Ok(key)
}

pub fn encrypt_backup(state: &PersistedState, password: &str) -> Result<Vec<u8>, String> {
    if password.chars().count() < 6 {
        return Err("Backup password must be at least 6 characters".into());
    }

    let mut salt = [0u8; 16];
    let mut nonce_bytes = [0u8; 24];
    rand::thread_rng().fill_bytes(&mut salt);
    rand::thread_rng().fill_bytes(&mut nonce_bytes);

    let m_kib = 64 * 1024;
    let t = 3;
    let p = 1;
    let key = derive_key(password, &salt, m_kib, t, p)?;

    let header = BackupHeader {
        version: 1,
        created_at: now_ms(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        salt_b64: STANDARD.encode(salt),
        nonce_b64: STANDARD.encode(nonce_bytes),
        argon2_m_kib: m_kib,
        argon2_t: t,
        argon2_p: p,
    };
    let header_json = serde_json::to_vec(&header).map_err(|e| e.to_string())?;
    let header_len = u32::try_from(header_json.len()).map_err(|_| "Header too large")?;

    let mut aad = Vec::with_capacity(8 + header_json.len());
    aad.extend_from_slice(BACKUP_MAGIC);
    aad.extend_from_slice(&header_json);

    let plain = Zeroizing::new(serde_json::to_vec(state).map_err(|e| e.to_string())?);
    let cipher = XChaCha20Poly1305::new(key.as_ref().into());
    let ciphertext = cipher
        .encrypt(
            XNonce::from_slice(&nonce_bytes),
            Payload {
                msg: plain.as_slice(),
                aad: aad.as_slice(),
            },
        )
        .map_err(|_| "Backup encryption failed".to_string())?;

    let mut out = Vec::with_capacity(8 + 4 + header_json.len() + ciphertext.len());
    out.extend_from_slice(BACKUP_MAGIC);
    out.extend_from_slice(&header_len.to_le_bytes());
    out.extend_from_slice(&header_json);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

pub fn decrypt_backup(bytes: &[u8], password: &str) -> Result<PersistedState, String> {
    if bytes.len() < 12 || bytes.len() > MAX_BACKUP_BYTES {
        return Err("Invalid LoneShield backup file size".into());
    }
    if &bytes[..8] != BACKUP_MAGIC {
        return Err("File is not a valid LoneShield backup (.lsbackup)".into());
    }
    let header_len = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
    if header_len == 0 || header_len > MAX_HEADER_BYTES || 12 + header_len >= bytes.len() {
        return Err("Corrupted backup header".into());
    }
    let header_bytes = &bytes[12..12 + header_len];
    let ciphertext = &bytes[12 + header_len..];

    let header: BackupHeader =
        serde_json::from_slice(header_bytes).map_err(|e| format!("Invalid backup header: {e}"))?;
    if header.version != 1 {
        return Err(format!("Unsupported backup format version: {}", header.version));
    }
    if ciphertext.len() < 16 {
        return Err("Corrupted backup ciphertext".into());
    }
    let salt = STANDARD
        .decode(&header.salt_b64)
        .map_err(|_| "Invalid backup salt".to_string())?;
    if salt.len() != 16 {
        return Err("Invalid backup salt length".into());
    }
    let nonce = STANDARD
        .decode(&header.nonce_b64)
        .map_err(|_| "Invalid backup nonce".to_string())?;
    if nonce.len() != 24 {
        return Err("Invalid backup nonce length".into());
    }

    let key = derive_key(
        password,
        &salt,
        header.argon2_m_kib,
        header.argon2_t,
        header.argon2_p,
    )?;

    let mut aad = Vec::with_capacity(8 + header_bytes.len());
    aad.extend_from_slice(BACKUP_MAGIC);
    aad.extend_from_slice(header_bytes);

    let cipher = XChaCha20Poly1305::new(key.as_ref().into());
    let plain = Zeroizing::new(
        cipher
            .decrypt(
                XNonce::from_slice(&nonce),
                Payload {
                    msg: ciphertext,
                    aad: aad.as_slice(),
                },
            )
            .map_err(|_| "Wrong password or tampered backup file".to_string())?,
    );

    let mut restored: PersistedState = serde_json::from_slice(&plain)
        .map_err(|e| format!("Corrupted backup content: {e}"))?;
    restored.settings.migrate_legacy_defaults();
    // Reset machine-specific paths/autostart to avoid broken paths or hijacked binaries on restore.
    restored.settings.singbox_path.clear();
    restored.settings.autostart = false;
    restored.sanitize();
    Ok(restored)
}

pub fn write_backup_file(path: &Path, state: &PersistedState, password: &str) -> Result<(), String> {
    use std::io::Write;
    if crate::platform::is_reparse_point(path)
        || path.parent().is_some_and(crate::platform::is_reparse_point)
    {
        return Err("Refusing to write backup through a symbolic link or junction".into());
    }
    let blob = encrypt_backup(state, password)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("Create dir error: {e}"))?;
    }
    let tmp = path.with_extension(format!("tmp-{}", crate::state::new_id()));
    let write_res = (|| -> Result<(), String> {
        let mut f = std::fs::File::create(&tmp)
            .map_err(|e| format!("Failed to create temp backup file: {e}"))?;
        f.write_all(&blob)
            .map_err(|e| format!("Failed to write backup file: {e}"))?;
        f.sync_all()
            .map_err(|e| format!("Failed to flush backup file: {e}"))?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    crate::platform::atomic_replace_file(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("Failed to finalize backup file: {e}")
    })
}

pub fn read_backup_file(path: &Path, password: &str) -> Result<PersistedState, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("Cannot open backup file: {e}"))?;
    if meta.len() as usize > MAX_BACKUP_BYTES {
        return Err("Backup file exceeds 32 MB limit".into());
    }
    let blob = std::fs::read(path).map_err(|e| format!("Failed to read backup file: {e}"))?;
    decrypt_backup(&blob, password)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Language;

    #[test]
    fn lsbackup_roundtrip_and_tamper_detection() {
        let mut state = PersistedState::default();
        state.settings.language = Language::Fa;
        state.settings.lan_share = true;
        state.settings.lan_port = 10888;
        state.settings.enabled_packs = vec!["adblock".into(), "ai".into()];

        let mut blob = encrypt_backup(&state, "StrongPass123").unwrap();
        assert_eq!(&blob[..8], BACKUP_MAGIC);

        let restored = decrypt_backup(&blob, "StrongPass123").unwrap();
        assert_eq!(restored.settings.language, Language::Fa);
        assert!(restored.settings.lan_share);
        assert_eq!(restored.settings.lan_port, 10888);
        assert_eq!(restored.settings.enabled_packs, vec!["adblock", "ai"]);

        // Wrong password fails
        assert!(decrypt_backup(&blob, "WrongPass123").is_err());

        // Tampered ciphertext fails Poly1305 verification
        let last = blob.len() - 1;
        blob[last] ^= 0xFF;
        assert!(decrypt_backup(&blob, "StrongPass123").is_err());
    }
}
