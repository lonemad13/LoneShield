//! Persistent storage backed by Windows DPAPI (user-scope encryption) with serialized
//! atomic writes (`sync_all` + unique temp files) and safe quarantine of corrupted files.

pub mod backup;
pub mod packs;
pub mod schema;

pub use schema::*;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};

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
        let data_dir = match std::env::var("LONESHIELD_DATA_DIR") {
            Ok(custom) if !custom.trim().is_empty() => PathBuf::from(custom.trim()),
            _ => {
                let appdata = std::env::var("APPDATA")
                    .map_err(|_| "APPDATA environment variable is missing")?;
                PathBuf::from(appdata).join(APP_FOLDER_NAME)
            }
        };
        Self::resolve_at(data_dir)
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

    pub fn find_singbox(&self, custom_path: &str) -> Option<PathBuf> {
        let custom = custom_path.trim();
        if !custom.is_empty() {
            let p = PathBuf::from(custom);
            if p.is_file() {
                return Some(p);
            }
            return None;
        }
        let candidates = [
            self.exe_dir.as_ref().map(|d| d.join("bin").join("sing-box.exe")),
            self.exe_dir.as_ref().map(|d| d.join("sing-box.exe")),
            Some(self.data_dir.join("bin").join("sing-box.exe")),
        ];
        candidates
            .into_iter()
            .flatten()
            .find(|candidate| candidate.is_file())
    }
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

        let res = dpapi_unprotect(&blob).and_then(|plain| {
            serde_json::from_slice::<PersistedState>(&plain)
                .map_err(|e| format!("JSON decode error: {e}"))
        });

        match res {
            Ok(mut state) => {
                let migrated = state.settings.migrate_legacy_defaults();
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
        let json = serde_json::to_vec(state).map_err(|e| format!("Serialize error: {e}"))?;
        let encrypted = dpapi_protect(&json)?;
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Create directory error: {e}"))?;
        }
        let tmp = unique_temp_path(&self.path);
        let write_res = (|| -> Result<(), String> {
            let mut f = std::fs::File::create(&tmp)
                .map_err(|e| format!("Create temp state error: {e}"))?;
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
        if let Err(e) = std::fs::rename(&tmp, &self.path) {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("Commit state error: {e}"));
        }
        Ok(())
    }
}

fn unique_temp_path(target: &Path) -> PathBuf {
    let file_name = target
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("state.ls");
    target.with_file_name(format!("{file_name}.{}.tmp", new_id()))
}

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

pub fn dpapi_unprotect(cipher: &[u8]) -> Result<Vec<u8>, String> {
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
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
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
