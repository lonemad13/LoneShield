//! Persistent encrypted storage:
//! - Windows: DPAPI (user-scope) inside admin-ACL'd `%ProgramData%\LoneShield\users\<SID>` when
//!   elevated, with automatic one-time migration from legacy `%APPDATA%\LoneShield`.
//! - Linux: XChaCha20-Poly1305 AEAD backed by a `0600` per-user master key inside `0700`
//!   `$XDG_CONFIG_HOME/loneshield` (or `/var/lib/loneshield/users/<uid>` when running as root).
//!
//! Both platforms zeroize plaintext buffers, replace files atomically, and quarantine corrupt files.

pub mod backup;
pub mod packs;
pub mod schema;

pub use schema::*;

#[cfg(target_os = "linux")]
use crate::platform::{current_user_uid, user_config_base};
#[cfg(windows)]
use crate::platform::{current_user_sid_string, program_data_dir};
use crate::platform::{
    atomic_replace_file, ensure_admin_only_dir, is_elevated, is_path_admin_protected,
    is_reparse_point, singbox_binary_name,
};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
#[cfg(windows)]
use windows::Win32::Foundation::{LocalFree, HLOCAL};
#[cfg(windows)]
use windows::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};
#[cfg(windows)]
use zeroize::Zeroize;
use zeroize::Zeroizing;

#[cfg(windows)]
pub const APP_FOLDER_NAME: &str = "LoneShield";

#[derive(Clone, Debug)]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub runtime_dir: PathBuf,
    pub datasets_dir: PathBuf,
    pub exe_dir: Option<PathBuf>,
}

impl AppPaths {
    pub fn resolve_at(data_dir: PathBuf) -> Result<Self, String> {
        let runtime_dir = data_dir.join("runtime");
        let datasets_dir = data_dir.join("datasets");
        if is_reparse_point(&data_dir)
            || is_reparse_point(&runtime_dir)
            || is_reparse_point(&datasets_dir)
        {
            return Err("Refusing to use symlink/junction data directory".into());
        }
        std::fs::create_dir_all(&runtime_dir)
            .map_err(|e| format!("Failed to create {}: {e}", runtime_dir.display()))?;
        std::fs::create_dir_all(&datasets_dir)
            .map_err(|e| format!("Failed to create {}: {e}", datasets_dir.display()))?;
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()));
        Ok(Self {
            data_dir,
            runtime_dir,
            datasets_dir,
            exe_dir,
        })
    }

    pub fn resolve() -> Result<Self, String> {
        // Security (SEC-01/SEC-14): Only honor LONESHIELD_DATA_DIR in debug builds!
        #[cfg(debug_assertions)]
        if let Ok(custom) = std::env::var("LONESHIELD_DATA_DIR") {
            let trimmed = custom.trim();
            if !trimmed.is_empty() {
                return Self::resolve_at(PathBuf::from(trimmed));
            }
        }

        #[cfg(windows)]
        {
            if is_elevated() {
                // Security (SEC-01/SEC-05): Keep state.ls, live singbox-config.json, markers, and
                // datasets inside an admin-ACL'd `<ProgramData>\LoneShield\users\<SID>` directory so
                // Medium-integrity processes cannot decrypt/re-encrypt DPAPI state or plant junctions.
                let root = program_data_dir().join(APP_FOLDER_NAME);
                ensure_admin_only_dir(&root)?;
                let users_root = root.join("users");
                ensure_admin_only_dir(&users_root)?;
                let sid = current_user_sid_string().unwrap_or_else(|| "default".to_string());
                let safe_sid: String = sid
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
                    .collect();
                let user_dir = users_root.join(if safe_sid.is_empty() {
                    "default"
                } else {
                    &safe_sid
                });
                ensure_admin_only_dir(&user_dir)?;
                let runtime_dir = user_dir.join("runtime");
                let datasets_dir = user_dir.join("datasets");
                ensure_admin_only_dir(&runtime_dir)?;
                ensure_admin_only_dir(&datasets_dir)?;

                let exe_dir = std::env::current_exe()
                    .ok()
                    .and_then(|p| p.parent().map(|d| d.to_path_buf()));
                let paths = Self {
                    data_dir: user_dir,
                    runtime_dir,
                    datasets_dir,
                    exe_dir,
                };
                migrate_legacy_appdata_once(&paths);
                return Ok(paths);
            }

            let appdata =
                std::env::var("APPDATA").map_err(|_| "APPDATA environment variable is missing")?;
            Self::resolve_at(PathBuf::from(appdata).join(APP_FOLDER_NAME))
        }

        #[cfg(target_os = "linux")]
        {
            let user_dir = if is_elevated() {
                let root = PathBuf::from("/var/lib/loneshield");
                ensure_admin_only_dir(&root)?;
                let users_root = root.join("users");
                ensure_admin_only_dir(&users_root)?;
                users_root.join(current_user_uid().to_string())
            } else {
                user_config_base().join("loneshield")
            };
            ensure_admin_only_dir(&user_dir)?;
            let runtime_dir = user_dir.join("runtime");
            let datasets_dir = user_dir.join("datasets");
            ensure_admin_only_dir(&runtime_dir)?;
            ensure_admin_only_dir(&datasets_dir)?;
            let exe_dir = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.to_path_buf()));
            Ok(Self {
                data_dir: user_dir,
                runtime_dir,
                datasets_dir,
                exe_dir,
            })
        }
    }

    pub fn state_file(&self) -> PathBuf {
        self.data_dir.join("state.ls")
    }

    pub fn session_file(&self) -> PathBuf {
        self.runtime_dir.join("session.json")
    }

    pub fn config_file(&self) -> PathBuf {
        self.runtime_dir.join("singbox-config.json")
    }

    pub fn killswitch_file(&self) -> PathBuf {
        self.runtime_dir.join("killswitch.json")
    }

    pub fn sysproxy_file(&self) -> PathBuf {
        self.runtime_dir.join("sysproxy.json")
    }

    pub fn lan_firewall_file(&self) -> PathBuf {
        self.runtime_dir.join("lan_firewall.json")
    }

    /// Locates the bundled or custom `sing-box` binary safely.
    /// Security (SEC-01):
    /// - Never loads binaries from user-writable data directories.
    /// - When elevated/root, refuses custom `singbox_path` outside root/admin-protected paths (or
    ///   through symlinks/reparse points), and requires the exact platform binary filename.
    pub fn find_singbox(&self, custom_path: &str) -> Option<PathBuf> {
        let bin_name = singbox_binary_name();
        let elevated = is_elevated();
        let exe_is_protected = self
            .exe_dir
            .as_deref()
            .is_some_and(is_path_admin_protected);

        let custom = custom_path.trim();
        if !custom.is_empty() {
            let p = PathBuf::from(custom);
            let name_ok = p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                #[cfg(windows)]
                {
                    n.eq_ignore_ascii_case(bin_name)
                }
                #[cfg(not(windows))]
                {
                    n == bin_name
                }
            });
            if !name_ok || !p.is_file() || is_reparse_point(&p) {
                return None;
            }
            if elevated && !is_path_admin_protected(&p) {
                return None;
            }
            return Some(p);
        }

        let mut candidates: Vec<PathBuf> = Vec::with_capacity(6);
        if let Some(d) = self.exe_dir.as_ref() {
            candidates.push(d.join("bin").join(bin_name));
            candidates.push(d.join(bin_name));
        }
        #[cfg(target_os = "linux")]
        {
            candidates.push(PathBuf::from("/usr/lib/loneshield/bin").join(bin_name));
            candidates.push(PathBuf::from("/usr/local/bin").join(bin_name));
            candidates.push(PathBuf::from("/usr/bin").join(bin_name));
        }

        candidates.into_iter().find(|candidate| {
            if !candidate.is_file() || is_reparse_point(candidate) {
                return false;
            }
            if elevated && exe_is_protected && !is_path_admin_protected(candidate) {
                return false;
            }
            true
        })
    }
}

/// Safe one-time migration from legacy `%APPDATA%\LoneShield\state.ls` (and verified datasets)
/// into the admin-protected `<ProgramData>\LoneShield\users\<SID>` folder.
/// Persists a `.migrated-v1` marker unconditionally so a later missing/quarantined `state.ls`
/// can NEVER re-import untrusted `%APPDATA%` data, rejects reparse points at every level,
/// clears `singbox_path`, and verifies legacy dataset SHA-256 integrity before copying.
#[cfg(windows)]
fn migrate_legacy_appdata_once(new_paths: &AppPaths) {
    let marker = new_paths.data_dir.join(".migrated-v1");
    if marker.exists() {
        return;
    }
    if new_paths.state_file().exists() {
        let _ = std::fs::write(&marker, b"1");
        return;
    }
    let Ok(appdata) = std::env::var("APPDATA") else {
        let _ = std::fs::write(&marker, b"1");
        return;
    };
    let legacy_dir = PathBuf::from(appdata).join(APP_FOLDER_NAME);
    if !legacy_dir.exists() || is_reparse_point(&legacy_dir) {
        let _ = std::fs::write(&marker, b"1");
        return;
    }
    let legacy_state = legacy_dir.join("state.ls");
    if legacy_state.is_file() && !is_reparse_point(&legacy_state) {
        if let Some(mut state) = std::fs::read(&legacy_state)
            .ok()
            .and_then(|blob| dpapi_unprotect(&blob).ok())
            .and_then(|plain| serde_json::from_slice::<PersistedState>(&plain).ok())
        {
            // Clear potentially untrusted binary path before importing into admin-protected storage!
            state.settings.singbox_path.clear();
            state.settings.migrate_legacy_defaults();
            state.sanitize();
            let store = DpapiStore::new(new_paths.state_file());
            let _ = store.save(&state);
        }
    }

    // Copy legacy active datasets ONLY if no intermediate directory is a reparse point AND
    // full SRS magic + SHA-256 verification succeeds!
    let legacy_ds_root = legacy_dir.join("datasets");
    let legacy_active_ds = legacy_ds_root.join("active");
    let new_active_ds = new_paths.datasets_dir.join("active");
    if !is_reparse_point(&legacy_ds_root)
        && legacy_active_ds.is_dir()
        && !is_reparse_point(&legacy_active_ds)
        && !new_active_ds.exists()
        && crate::core::datasets::verify_dir(&legacy_active_ds).is_ok()
        && ensure_admin_only_dir(&new_active_ds).is_ok()
    {
        for fname in ["geoip-ir.srs", "geosite-ir.srs", "meta.json"] {
            let src = legacy_active_ds.join(fname);
            if src.is_file() && !is_reparse_point(&src) {
                let _ = std::fs::copy(&src, new_active_ds.join(fname));
            }
        }
    }
    let _ = std::fs::write(&marker, b"1");
}

pub struct DpapiStore {
    path: PathBuf,
    save_lock: Mutex<()>,
}

impl DpapiStore {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            save_lock: Mutex::new(()),
        }
    }

    pub fn load(&self) -> (PersistedState, Option<String>, bool) {
        if !self.path.exists() {
            return (PersistedState::default(), None, false);
        }
        if is_reparse_point(&self.path) {
            return (
                PersistedState::default(),
                Some("Refusing to read state through a symbolic link or junction.".into()),
                false,
            );
        }
        // Distinguish transient file read / permission errors from actual corrupt data
        // so we never quarantine a healthy state file held momentarily by AV/sync tools.
        let blob = match std::fs::read(&self.path) {
            Ok(b) => b,
            Err(e) => {
                return (
                    PersistedState::default(),
                    Some(format!(
                        "Could not read saved state ({e}). Your state file was left untouched."
                    )),
                    false,
                );
            }
        };

        let res = self.unprotect_blob(&blob).and_then(|plain| {
            serde_json::from_slice::<PersistedState>(&plain)
                .map_err(|e| format!("JSON decode error: {e}"))
        });

        match res {
            Ok(mut state) => {
                let migrated = state.settings.migrate_legacy_defaults();
                state.sanitize();
                if state.version > STATE_SCHEMA_VERSION {
                    let warn = format!(
                        "Saved state was created by a newer LoneShield schema (v{} > v{}). Some newer fields may be ignored.",
                        state.version, STATE_SCHEMA_VERSION
                    );
                    (state, Some(warn), migrated)
                } else {
                    (state, None, migrated)
                }
            }
            Err(reason) => {
                let quarantine = self
                    .path
                    .with_file_name(format!("state.corrupt-{}.ls", now_ms()));
                let moved = std::fs::rename(&self.path, &quarantine).is_ok();
                let warning = if moved {
                    format!(
                        "Saved state could not be loaded ({reason}). Previous file moved to {}.",
                        quarantine.display()
                    )
                } else {
                    format!("Saved state could not be loaded ({reason}).")
                };
                (PersistedState::default(), Some(warning), false)
            }
        }
    }

    pub fn save(&self, state: &PersistedState) -> Result<(), String> {
        let _guard = self.save_lock.lock().unwrap_or_else(|e| e.into_inner());
        let json = Zeroizing::new(
            serde_json::to_vec(state).map_err(|e| format!("Serialize error: {e}"))?,
        );
        if let Some(parent) = self.path.parent() {
            if is_reparse_point(parent) {
                return Err("Refusing to write state into a symlink/junction directory".into());
            }
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Create directory error: {e}"))?;
        }
        let encrypted = self.protect_blob(&json)?;
        let tmp = unique_temp_path(&self.path);
        let write_res = (|| -> Result<(), String> {
            let mut f = std::fs::File::create(&tmp)
                .map_err(|e| format!("Create temp state error: {e}"))?;
            #[cfg(target_os = "linux")]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = f.set_permissions(std::fs::Permissions::from_mode(0o600));
            }
            f.write_all(&encrypted)
                .map_err(|e| format!("Write temp state error: {e}"))?;
            f.sync_all()
                .map_err(|e| format!("Sync temp state error: {e}"))?;
            Ok(())
        })();
        if let Err(e) = write_res {
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
        if let Err(e) = atomic_replace_file(&tmp, &self.path) {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("Commit state error: {e}"));
        }
        Ok(())
    }

    fn protect_blob(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
        #[cfg(windows)]
        {
            dpapi_protect(plain)
        }
        #[cfg(target_os = "linux")]
        {
            let key = linux_load_or_create_key(&self.path)?;
            linux_aead_protect(&key, plain)
        }
    }

    fn unprotect_blob(&self, cipher: &[u8]) -> Result<Zeroizing<Vec<u8>>, String> {
        #[cfg(windows)]
        {
            dpapi_unprotect(cipher)
        }
        #[cfg(target_os = "linux")]
        {
            let key = linux_load_existing_key(&self.path)?;
            linux_aead_unprotect(&key, cipher)
        }
    }
}

#[cfg(target_os = "linux")]
const LINUX_STATE_MAGIC: &[u8; 8] = b"LSST01\0\0";

#[cfg(target_os = "linux")]
fn linux_key_path(state_path: &Path) -> PathBuf {
    state_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(".state.key")
}

#[cfg(target_os = "linux")]
fn linux_load_existing_key(state_path: &Path) -> Result<Zeroizing<[u8; 32]>, String> {
    let kp = linux_key_path(state_path);
    if is_reparse_point(&kp) {
        return Err("Refusing symlink state key file".into());
    }
    let raw = Zeroizing::new(
        std::fs::read(&kp).map_err(|e| format!("Failed to read state encryption key: {e}"))?,
    );
    if raw.len() != 32 {
        return Err("Corrupted state encryption key length".into());
    }
    let mut key = Zeroizing::new([0u8; 32]);
    key.copy_from_slice(&raw);
    Ok(key)
}

#[cfg(target_os = "linux")]
fn linux_load_or_create_key(state_path: &Path) -> Result<Zeroizing<[u8; 32]>, String> {
    use rand::RngCore;
    use std::os::unix::fs::OpenOptionsExt;

    let kp = linux_key_path(state_path);
    if kp.exists() {
        return linux_load_existing_key(state_path);
    }
    if let Some(parent) = kp.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create state key directory: {e}"))?;
    }
    let mut key = Zeroizing::new([0u8; 32]);
    rand::thread_rng().fill_bytes(key.as_mut());

    let tmp = unique_temp_path(&kp);
    let write_res = (|| -> Result<(), String> {
        let mut f = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&tmp)
            .map_err(|e| format!("Create temp state key error: {e}"))?;
        f.write_all(key.as_ref())
            .map_err(|e| format!("Write temp state key error: {e}"))?;
        f.sync_all()
            .map_err(|e| format!("Sync temp state key error: {e}"))?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = atomic_replace_file(&tmp, &kp) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("Commit state key error: {e}"));
    }
    Ok(key)
}

#[cfg(target_os = "linux")]
fn linux_aead_protect(key: &[u8; 32], plain: &[u8]) -> Result<Vec<u8>, String> {
    use chacha20poly1305::aead::{Aead, KeyInit, Payload};
    use chacha20poly1305::{XChaCha20Poly1305, XNonce};
    use rand::RngCore;

    if plain.is_empty() {
        return Err("Refusing to encrypt empty state payload".into());
    }
    let mut nonce = [0u8; 24];
    rand::thread_rng().fill_bytes(&mut nonce);
    let cipher = XChaCha20Poly1305::new(key.into());
    let ct = cipher
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: plain,
                aad: LINUX_STATE_MAGIC,
            },
        )
        .map_err(|_| "State encryption failed".to_string())?;
    let mut out = Vec::with_capacity(8 + 24 + ct.len());
    out.extend_from_slice(LINUX_STATE_MAGIC);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ct);
    Ok(out)
}

#[cfg(target_os = "linux")]
fn linux_aead_unprotect(key: &[u8; 32], cipher_blob: &[u8]) -> Result<Zeroizing<Vec<u8>>, String> {
    use chacha20poly1305::aead::{Aead, KeyInit, Payload};
    use chacha20poly1305::{XChaCha20Poly1305, XNonce};

    if cipher_blob.len() < 8 + 24 + 16 || &cipher_blob[..8] != LINUX_STATE_MAGIC {
        return Err("Invalid encrypted state format".into());
    }
    let nonce = &cipher_blob[8..32];
    let ct = &cipher_blob[32..];
    let cipher = XChaCha20Poly1305::new(key.into());
    let plain = cipher
        .decrypt(
            XNonce::from_slice(nonce),
            Payload {
                msg: ct,
                aad: LINUX_STATE_MAGIC,
            },
        )
        .map_err(|_| "State decryption failed (key mismatch or tampered file)".to_string())?;
    Ok(Zeroizing::new(plain))
}

fn unique_temp_path(target: &Path) -> PathBuf {
    let file_name = target
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("state.ls");
    target.with_file_name(format!("{file_name}.{}.tmp", new_id()))
}

#[cfg(windows)]
pub fn dpapi_protect(plain: &[u8]) -> Result<Vec<u8>, String> {
    if plain.is_empty() {
        return Err("Refusing to encrypt empty DPAPI payload".into());
    }
    unsafe {
        let input = CRYPT_INTEGER_BLOB {
            cbData: u32::try_from(plain.len()).map_err(|_| "State payload exceeds u32")?,
            pbData: plain.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB::default();
        CryptProtectData(
            &input,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
        .map_err(|e| format!("DPAPI encrypt failed: {e}"))?;
        if output.pbData.is_null() || output.cbData == 0 {
            return Err("DPAPI encrypt returned empty output".into());
        }
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        let _ = LocalFree(HLOCAL(output.pbData as *mut core::ffi::c_void));
        Ok(bytes)
    }
}

#[cfg(windows)]
pub fn dpapi_unprotect(cipher: &[u8]) -> Result<Zeroizing<Vec<u8>>, String> {
    if cipher.is_empty() {
        return Err("DPAPI cipher payload is empty".into());
    }
    unsafe {
        let input = CRYPT_INTEGER_BLOB {
            cbData: u32::try_from(cipher.len()).map_err(|_| "Cipher payload exceeds u32")?,
            pbData: cipher.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB::default();
        CryptUnprotectData(
            &input,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
        .map_err(|e| format!("DPAPI decrypt failed: {e}"))?;
        if output.pbData.is_null() || output.cbData == 0 {
            return Err("DPAPI decrypt returned empty output".into());
        }
        let slice = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let bytes = Zeroizing::new(slice.to_vec());
        // Security (SEC-12): Zeroize Windows heap buffer before freeing plaintext secrets!
        slice.zeroize();
        let _ = LocalFree(HLOCAL(output.pbData as *mut core::ffi::c_void));
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpapi_roundtrip_and_atomic_store() {
        let dir = tempfile::tempdir().unwrap();
        let store = DpapiStore::new(dir.path().join("state.ls"));
        let mut state = PersistedState::default();
        state.settings.language = Language::Fa;
        state.settings.proxy_port = 10999;
        store.save(&state).unwrap();

        let (loaded, warn, _) = store.load();
        assert!(warn.is_none());
        assert_eq!(loaded, state);
    }
}
