//! Iranian GeoIP and GeoSite binary `.srs` dataset manager.
//! Downloads over HTTPS with size bounds, validates `SRS` binary magic + SHA-256 integrity,
//! serializes concurrent updates, and promotes safely without losing `previous/` on file locks.

use crate::state::{now_ms, AppSettings};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::sync::Mutex;

const MIN_SRS_BYTES: usize = 16;
const MAX_SRS_BYTES: usize = 32 * 1024 * 1024;
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(45);

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DatasetMeta {
    pub updated_at: u64,
    pub sha256_geoip: String,
    pub sha256_geosite: String,
    pub size_geoip: u64,
    pub size_geosite: u64,
    pub geoip_url: String,
    pub geosite_url: String,
}

#[derive(Clone, Debug, Default)]
pub struct DatasetStatus {
    pub ready: bool,
    pub active_meta: Option<DatasetMeta>,
    #[allow(dead_code)]
    pub previous_available: bool,
}

#[derive(Clone, Debug)]
pub struct ResolvedDatasets {
    pub geoip_path: PathBuf,
    pub geosite_path: PathBuf,
}

pub struct DatasetManager {
    root: PathBuf,
    update_lock: Mutex<()>,
}

impl DatasetManager {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            update_lock: Mutex::new(()),
        }
    }

    fn active_dir(&self) -> PathBuf {
        self.root.join("active")
    }

    fn previous_dir(&self) -> PathBuf {
        self.root.join("previous")
    }

    fn staging_dir(&self) -> PathBuf {
        self.root.join("staging")
    }

    pub fn status(&self) -> DatasetStatus {
        let active_ok = self.verify_dir(&self.active_dir()).is_ok();
        let prev_ok = self.verify_dir(&self.previous_dir()).is_ok();
        let meta = std::fs::read(self.active_dir().join("meta.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<DatasetMeta>(&b).ok());
        DatasetStatus {
            ready: active_ok || prev_ok,
            active_meta: if active_ok { meta } else { None },
            previous_available: prev_ok,
        }
    }

    pub fn resolve(&self) -> Result<ResolvedDatasets, String> {
        for dir in [self.active_dir(), self.previous_dir()] {
            if self.verify_dir(&dir).is_ok() {
                return Ok(ResolvedDatasets {
                    geoip_path: dir.join("geoip-ir.srs"),
                    geosite_path: dir.join("geosite-ir.srs"),
                });
            }
        }
        Err("Iranian routing datasets are missing. Download them from Dashboard or Rules first.".into())
    }

    pub async fn update(
        &self,
        client: &reqwest::Client,
        settings: &AppSettings,
    ) -> Result<DatasetMeta, String> {
        let _guard = self.update_lock.lock().await;

        let geoip_url = settings.geoip_url.trim();
        let geosite_url = settings.geosite_url.trim();
        if !geoip_url.starts_with("https://") || !geosite_url.starts_with("https://") {
            return Err("Dataset URLs must use HTTPS".into());
        }

        let staging = self.staging_dir();
        let _ = std::fs::remove_dir_all(&staging);
        std::fs::create_dir_all(&staging)
            .map_err(|e| format!("Failed to create staging dir: {e}"))?;

        let (geoip_bytes, geoip_sha) = fetch_srs(client, geoip_url).await?;
        let (geosite_bytes, geosite_sha) = fetch_srs(client, geosite_url).await?;

        std::fs::write(staging.join("geoip-ir.srs"), &geoip_bytes)
            .map_err(|e| format!("Failed to write geoip-ir.srs: {e}"))?;
        std::fs::write(staging.join("geosite-ir.srs"), &geosite_bytes)
            .map_err(|e| format!("Failed to write geosite-ir.srs: {e}"))?;

        let meta = DatasetMeta {
            updated_at: now_ms(),
            sha256_geoip: geoip_sha,
            sha256_geosite: geosite_sha,
            size_geoip: geoip_bytes.len() as u64,
            size_geosite: geosite_bytes.len() as u64,
            geoip_url: geoip_url.to_string(),
            geosite_url: geosite_url.to_string(),
        };
        let meta_json = serde_json::to_vec_pretty(&meta).map_err(|e| e.to_string())?;
        std::fs::write(staging.join("meta.json"), meta_json)
            .map_err(|e| format!("Failed to write dataset metadata: {e}"))?;

        self.promote_staging()?;
        Ok(meta)
    }

    /// Promotes `staging -> active` while moving the previous `active -> previous`.
    /// Never deletes `previous` until `active` has already been safely moved aside!
    fn promote_staging(&self) -> Result<(), String> {
        let active = self.active_dir();
        let previous = self.previous_dir();
        let staging = self.staging_dir();
        let rotating = self.root.join("rotating-prev");
        let _ = std::fs::remove_dir_all(&rotating);

        let had_active = active.exists();
        if had_active {
            if let Err(e) = std::fs::rename(&active, &rotating) {
                return Err(format!(
                    "Cannot rotate active datasets (tunnel may hold files open): {e}"
                ));
            }
        }

        if let Err(e) = std::fs::rename(&staging, &active) {
            if had_active {
                let _ = std::fs::rename(&rotating, &active);
            }
            return Err(format!("Failed to promote staging datasets: {e}"));
        }

        if had_active {
            let _ = std::fs::remove_dir_all(&previous);
            let _ = std::fs::rename(&rotating, &previous);
        }
        Ok(())
    }

    fn verify_dir(&self, dir: &Path) -> Result<(), String> {
        let geoip = dir.join("geoip-ir.srs");
        let geosite = dir.join("geosite-ir.srs");
        validate_srs_file(&geoip)?;
        validate_srs_file(&geosite)?;
        if let Ok(meta_bytes) = std::fs::read(dir.join("meta.json")) {
            if let Ok(meta) = serde_json::from_slice::<DatasetMeta>(&meta_bytes) {
                if sha256_file(&geoip)? != meta.sha256_geoip
                    || sha256_file(&geosite)? != meta.sha256_geosite
                {
                    return Err("Dataset SHA-256 verification failed".into());
                }
            }
        }
        Ok(())
    }
}

async fn fetch_srs(client: &reqwest::Client, url: &str) -> Result<(Vec<u8>, String), String> {
    let resp = client
        .get(url)
        .timeout(DOWNLOAD_TIMEOUT)
        .send()
        .await
        .map_err(|e| format!("Download failed for {url}: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {} downloading {url}", resp.status()));
    }
    if let Some(len) = resp.content_length() {
        if (len as usize) > MAX_SRS_BYTES {
            return Err("Dataset file exceeds 32 MB safety limit".into());
        }
    }

    let mut data = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| format!("Stream read error: {e}"))?;
        if data.len().saturating_add(bytes.len()) > MAX_SRS_BYTES {
            return Err("Dataset file exceeds 32 MB safety limit".into());
        }
        data.extend_from_slice(&bytes);
    }

    validate_srs_header(&data)?;
    let hash = hex::encode(Sha256::digest(&data));
    Ok((data, hash))
}

pub fn validate_srs_header(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() < MIN_SRS_BYTES || bytes.len() > MAX_SRS_BYTES {
        return Err("Invalid SRS file size".into());
    }
    if &bytes[..3] != b"SRS" {
        return Err("File does not have sing-box SRS magic header".into());
    }
    let version = bytes[3];
    if version == 0 || version > 16 {
        return Err(format!("Unsupported SRS format version: {version}"));
    }
    Ok(())
}

fn validate_srs_file(path: &Path) -> Result<(), String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("Missing {}: {e}", path.display()))?;
    let len = meta.len() as usize;
    if !(MIN_SRS_BYTES..=MAX_SRS_BYTES).contains(&len) {
        return Err("Invalid SRS file size".into());
    }
    let mut header = [0u8; 4];
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    f.read_exact(&mut header).map_err(|e| e.to_string())?;
    if &header[..3] != b"SRS" || header[3] == 0 || header[3] > 16 {
        return Err("Invalid SRS header bytes".into());
    }
    Ok(())
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 16384];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_srs_magic() {
        let mut ok = vec![0u8; 32];
        ok[..4].copy_from_slice(&[b'S', b'R', b'S', 3]);
        assert!(validate_srs_header(&ok).is_ok());

        let bad = vec![0u8; 32];
        assert!(validate_srs_header(&bad).is_err());
    }
}
