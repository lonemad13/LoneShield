//! Iranian rule-set dataset manager.
//!
//! Layout under `<app-data>/datasets/`:
//!   active/    current working set (used for connect)
//!   previous/  last known-good set (fallback when active is missing or invalid)
//!   staging/   download target; only promoted after both files validate
//!
//! Promotion: remove previous → active becomes previous → staging becomes active. If promotion
//! fails midway the previous active is restored, so connectivity is never left without rules.

use crate::model::{now_ms, Settings};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

pub const GEOIP_FILE: &str = "geoip-ir.srs";
pub const GEOSITE_FILE: &str = "geosite-ir.srs";
const META_FILE: &str = "meta.json";
const MAX_RULESET_BYTES: usize = 32 * 1024 * 1024;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DatasetMeta {
    pub updated_at: u64,
    pub geoip_sha256: String,
    pub geosite_sha256: String,
    pub geoip_bytes: u64,
    pub geosite_bytes: u64,
    pub geoip_url: String,
    pub geosite_url: String,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct DatasetStatus {
    pub active: Option<DatasetMeta>,
    pub previous: Option<DatasetMeta>,
    /// "active" | "previous" | None: which set connect would use right now.
    pub in_use: Option<String>,
}

pub struct Datasets {
    root: PathBuf,
}

/// Resolved files that connect will use.
pub struct Resolved {
    pub geoip: PathBuf,
    pub geosite: PathBuf,
    pub source: &'static str,
}

/// sing-box binary rule-sets start with the magic "SRS" followed by a version byte.
pub fn validate_srs(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() < 16 {
        return Err("rule-set is too small".into());
    }
    if bytes.len() > MAX_RULESET_BYTES {
        return Err("rule-set is larger than 32 MB".into());
    }
    if &bytes[0..3] != b"SRS" || !(1..=16).contains(&bytes[3]) {
        return Err("file is not a sing-box binary rule-set".into());
    }
    Ok(())
}

fn validate_file(path: &Path) -> bool {
    match std::fs::read(path) {
        Ok(b) => validate_srs(&b).is_ok(),
        Err(_) => false,
    }
}

impl Datasets {
    pub fn new(root: PathBuf) -> Self {
        Datasets { root }
    }

    fn dir(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    fn read_meta(&self, name: &str) -> Option<DatasetMeta> {
        let text = std::fs::read_to_string(self.dir(name).join(META_FILE)).ok()?;
        serde_json::from_str(&text).ok()
    }

    /// Picks the set connect should use. The active set must have both files valid; otherwise
    /// the previous set is used as the fallback.
    pub fn resolve(&self) -> Option<Resolved> {
        for (name, source) in [("active", "active"), ("previous", "previous")] {
            let d = self.dir(name);
            let geoip = d.join(GEOIP_FILE);
            let geosite = d.join(GEOSITE_FILE);
            if validate_file(&geoip) && validate_file(&geosite) {
                return Some(Resolved { geoip, geosite, source });
            }
        }
        None
    }

    pub fn status(&self) -> DatasetStatus {
        let resolved = self.resolve();
        DatasetStatus {
            active: self.read_meta("active"),
            previous: self.read_meta("previous"),
            in_use: resolved.map(|r| r.source.to_string()),
        }
    }

    /// Downloads both rule-sets, validates them, and promotes them to active. On any error the
    /// existing active set stays in place.
    pub async fn update(&self, client: &reqwest::Client, settings: &Settings) -> Result<DatasetMeta, String> {
        let staging = self.dir("staging");
        let _ = std::fs::remove_dir_all(&staging);
        std::fs::create_dir_all(&staging).map_err(|e| format!("Cannot create staging folder: {e}"))?;

        let result = self.download_and_stage(client, settings, &staging).await;
        if let Err(e) = result {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(e);
        }
        let meta = result.unwrap();

        self.promote(&staging)?;
        Ok(meta)
    }

    async fn download_and_stage(
        &self,
        client: &reqwest::Client,
        settings: &Settings,
        staging: &Path,
    ) -> Result<DatasetMeta, String> {
        let geoip = fetch_ruleset(client, &settings.geoip_url, "geoip").await?;
        let geosite = fetch_ruleset(client, &settings.geosite_url, "geosite").await?;
        std::fs::write(staging.join(GEOIP_FILE), &geoip).map_err(|e| format!("write failed: {e}"))?;
        std::fs::write(staging.join(GEOSITE_FILE), &geosite).map_err(|e| format!("write failed: {e}"))?;
        let meta = DatasetMeta {
            updated_at: now_ms(),
            geoip_sha256: hex::encode(Sha256::digest(&geoip)),
            geosite_sha256: hex::encode(Sha256::digest(&geosite)),
            geoip_bytes: geoip.len() as u64,
            geosite_bytes: geosite.len() as u64,
            geoip_url: settings.geoip_url.clone(),
            geosite_url: settings.geosite_url.clone(),
        };
        let json = serde_json::to_string_pretty(&meta).map_err(|e| e.to_string())?;
        std::fs::write(staging.join(META_FILE), json).map_err(|e| format!("write failed: {e}"))?;
        Ok(meta)
    }

    fn promote(&self, staging: &Path) -> Result<(), String> {
        let active = self.dir("active");
        let previous = self.dir("previous");
        std::fs::create_dir_all(&self.root).map_err(|e| e.to_string())?;

        let _ = std::fs::remove_dir_all(&previous);
        let had_active = active.exists();
        if had_active {
            std::fs::rename(&active, &previous)
                .map_err(|e| format!("Cannot move the active rule-set (is the tunnel using it?): {e}"))?;
        }
        if let Err(e) = std::fs::rename(staging, &active) {
            if had_active {
                let _ = std::fs::rename(&previous, &active);
            }
            return Err(format!("Cannot activate the new rule-set: {e}"));
        }
        Ok(())
    }
}

async fn fetch_ruleset(client: &reqwest::Client, url: &str, label: &str) -> Result<Vec<u8>, String> {
    let parsed = url::Url::parse(url.trim()).map_err(|_| format!("The {label} URL is not valid"))?;
    if parsed.scheme() != "https" && parsed.scheme() != "http" {
        return Err(format!("The {label} URL must be http or https"));
    }
    let resp = client
        .get(parsed)
        .timeout(std::time::Duration::from_secs(60))
        .send()
        .await
        .map_err(|e| format!("Downloading {label} failed: {}", e.without_url()))?;
    if !resp.status().is_success() {
        return Err(format!("Downloading {label} failed: HTTP {}", resp.status().as_u16()));
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Downloading {label} failed: {}", e.without_url()))?;
    validate_srs(&bytes).map_err(|e| format!("Downloaded {label} is invalid: {e}"))?;
    Ok(bytes.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srs_magic_is_checked() {
        let mut good = b"SRS\x02".to_vec();
        good.extend(vec![0u8; 32]);
        assert!(validate_srs(&good).is_ok());
        let mut bad = b"<html>".to_vec();
        bad.extend(vec![0u8; 32]);
        assert!(validate_srs(&bad).is_err());
        assert!(validate_srs(b"SRS").is_err());
    }
}
