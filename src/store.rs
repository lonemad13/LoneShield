//! Persistence. The whole state (including proxy credentials) is serialized to JSON and encrypted
//! with Windows DPAPI in user scope, so only the same Windows user on the same machine can read
//! it. Writes are atomic (temp file + rename). An unreadable file is quarantined, not deleted.

use crate::model::{now_ms, Persisted};
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB};

pub struct Store {
    path: PathBuf,
}

impl Store {
    pub fn new(path: PathBuf) -> Self {
        Store { path }
    }

    /// Returns the persisted state plus an optional warning for the user.
    pub fn load(&self) -> (Persisted, Option<String>) {
        if !self.path.exists() {
            return (Persisted::default(), None);
        }
        let attempt = std::fs::read(&self.path)
            .map_err(|e| format!("read failed: {e}"))
            .and_then(|enc| unprotect(&enc))
            .and_then(|plain| serde_json::from_slice::<Persisted>(&plain).map_err(|e| format!("parse failed: {e}")));
        match attempt {
            Ok(p) => (p, None),
            Err(reason) => {
                let quarantine = self.path.with_file_name(format!("state.corrupt-{}.bin", now_ms()));
                let moved = std::fs::rename(&self.path, &quarantine).is_ok();
                let msg = if moved {
                    format!("Saved data could not be read ({reason}). It was moved to {}", quarantine.display())
                } else {
                    format!("Saved data could not be read ({reason})")
                };
                (Persisted::default(), Some(msg))
            }
        }
    }

    pub fn save(&self, p: &Persisted) -> Result<(), String> {
        let json = serde_json::to_vec(p).map_err(|e| format!("serialize failed: {e}"))?;
        let enc = protect(&json)?;
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("create dir failed: {e}"))?;
        }
        let tmp = tmp_path(&self.path);
        std::fs::write(&tmp, &enc).map_err(|e| format!("write failed: {e}"))?;
        std::fs::rename(&tmp, &self.path).map_err(|e| format!("commit failed: {e}"))?;
        Ok(())
    }
}

fn tmp_path(path: &Path) -> PathBuf {
    path.with_extension("tmp")
}

pub fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
    unsafe {
        let input = CRYPT_INTEGER_BLOB {
            cbData: data.len() as u32,
            pbData: data.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB::default();
        CryptProtectData(&input, None, None, None, None, 0, &mut output)
            .map_err(|e| format!("DPAPI protect failed: {e}"))?;
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        let _ = LocalFree(HLOCAL(output.pbData as *mut core::ffi::c_void));
        Ok(bytes)
    }
}

pub fn unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
    unsafe {
        let input = CRYPT_INTEGER_BLOB {
            cbData: data.len() as u32,
            pbData: data.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB::default();
        CryptUnprotectData(&input, None, None, None, None, 0, &mut output)
            .map_err(|e| format!("DPAPI unprotect failed: {e}"))?;
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        let _ = LocalFree(HLOCAL(output.pbData as *mut core::ffi::c_void));
        Ok(bytes)
    }
}
