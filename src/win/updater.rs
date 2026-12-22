//! GitHub Releases update checker and SHA-256 verified installer launcher.

use crate::win::{hidden_command, plain_path, powershell_exe};
use futures_util::StreamExt;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub const REPO_SLUG: &str = "lonemad13/LoneShield";
const RELEASE_API: &str = "https://api.github.com/repos/lonemad13/LoneShield/releases/latest";
const ALLOWED_DOWNLOAD_PREFIX: &str = "https://github.com/lonemad13/LoneShield/releases/download/";
const MIN_INSTALLER_BYTES: usize = 1024 * 1024;
const MAX_INSTALLER_BYTES: usize = 200 * 1024 * 1024;

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct UpdateInfo {
    pub current: String,
    pub latest: String,
    pub update_available: bool,
    pub notes: String,
    pub release_url: String,
    pub installer_url: Option<String>,
    pub sha256_url: Option<String>,
}

#[derive(Default)]
pub struct DownloadProgress {
    pub downloaded: AtomicU64,
    pub total: AtomicU64,
}

impl DownloadProgress {
    pub fn fraction(&self) -> Option<f32> {
        let total = self.total.load(Ordering::Relaxed);
        if total == 0 {
            None
        } else {
            let dl = self.downloaded.load(Ordering::Relaxed).min(total);
            Some(dl as f32 / total as f32)
        }
    }
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

/// SemVer 2.0 comparison: strips `+build` metadata, sorts stable higher than prereleases,
/// and compares numeric prerelease identifiers numerically (`beta.10 > beta.2`).
pub fn is_newer_version(latest: &str, current: &str) -> bool {
    #[derive(PartialEq, Eq, PartialOrd, Ord)]
    enum PrePart {
        Num(u64),
        Alpha(String),
    }

    fn parse(v: &str) -> ((u64, u64, u64), bool, Vec<PrePart>) {
        let no_build = v.trim().split('+').next().unwrap_or("").trim();
        let stripped = no_build.trim_start_matches(['v', 'V']);
        let (core, pre) = match stripped.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (stripped, None),
        };
        let mut nums = core.split('.').map(|s| s.parse::<u64>().unwrap_or(0));
        let triple = (
            nums.next().unwrap_or(0),
            nums.next().unwrap_or(0),
            nums.next().unwrap_or(0),
        );
        let is_stable = pre.is_none();
        let parts = pre
            .map(|p| {
                p.split('.')
                    .map(|seg| match seg.parse::<u64>() {
                        Ok(n) => PrePart::Num(n),
                        Err(_) => PrePart::Alpha(seg.to_ascii_lowercase()),
                    })
                    .collect()
            })
            .unwrap_or_default();
        (triple, is_stable, parts)
    }
    parse(latest) > parse(current)
}

pub async fn check_latest_release(client: &reqwest::Client) -> Result<UpdateInfo, String> {
    let current = env!("CARGO_PKG_VERSION").to_string();
    let resp = client
        .get(RELEASE_API)
        .timeout(Duration::from_secs(12))
        .send()
        .await
        .map_err(|e| format!("Update check failed: {e}"))?;

    if resp.status().as_u16() == 404 {
        return Ok(UpdateInfo {
            current: current.clone(),
            latest: current,
            update_available: false,
            notes: String::new(),
            release_url: format!("https://github.com/{REPO_SLUG}/releases"),
            installer_url: None,
            sha256_url: None,
        });
    }
    if !resp.status().is_success() {
        return Err(format!("GitHub API returned HTTP {}", resp.status()));
    }

    let rel: GhRelease = resp
        .json()
        .await
        .map_err(|e| format!("Invalid GitHub release JSON: {e}"))?;
    let latest = rel.tag_name.trim().trim_start_matches(['v', 'V']).to_string();
    let installer_url = rel
        .assets
        .iter()
        .find(|a| a.name.ends_with("_x64-setup.exe"))
        .map(|a| a.browser_download_url.clone());
    let sha256_url = rel
        .assets
        .iter()
        .find(|a| a.name.ends_with("_x64-setup.exe.sha256"))
        .map(|a| a.browser_download_url.clone());

    let update_available = is_newer_version(&latest, &current);
    Ok(UpdateInfo {
        current,
        latest,
        update_available,
        notes: rel.body,
        release_url: rel.html_url,
        installer_url,
        sha256_url,
    })
}

pub async fn download_and_verify_installer(
    client: &reqwest::Client,
    installer_url: &str,
    sha256_url: Option<&str>,
    progress: Arc<DownloadProgress>,
) -> Result<(PathBuf, String), String> {
    if !installer_url.starts_with(ALLOWED_DOWNLOAD_PREFIX) {
        return Err("Refusing update download from untrusted host".into());
    }

    let sum_url = sha256_url
        .ok_or_else(|| "Release is missing required SHA-256 checksum asset; update aborted".to_string())?;
    if !sum_url.starts_with(ALLOWED_DOWNLOAD_PREFIX) {
        return Err("Refusing checksum download from untrusted host".into());
    }
    let body = client
        .get(sum_url)
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| format!("Failed to fetch SHA-256 checksum: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Checksum fetch failed: {e}"))?
        .text()
        .await
        .map_err(|e| format!("Failed to read checksum text: {e}"))?;
    let expected_sha256 = body
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if expected_sha256.len() != 64 || !expected_sha256.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("Invalid SHA-256 checksum format in release".into());
    }

    let resp = client
        .get(installer_url)
        .timeout(Duration::from_secs(180))
        .send()
        .await
        .map_err(|e| format!("Installer download failed: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Installer download error: {e}"))?;

    if let Some(len) = resp.content_length() {
        let len_usize = len as usize;
        if !(MIN_INSTALLER_BYTES..=MAX_INSTALLER_BYTES).contains(&len_usize) {
            return Err(format!("Unexpected installer size: {len} bytes"));
        }
        progress.total.store(len, Ordering::Relaxed);
    }

    let update_dir = std::env::temp_dir().join("LoneShield-Update");
    std::fs::create_dir_all(&update_dir).map_err(|e| format!("Temp dir error: {e}"))?;
    let installer_path = update_dir.join(format!("LoneShield-setup-{}.exe", crate::state::new_id()));

    let mut hasher = Sha256::new();
    let mut header_magic = Vec::with_capacity(2);
    let mut total_written = 0usize;
    let mut file = tokio::fs::File::create(&installer_path)
        .await
        .map_err(|e| format!("Cannot create temp installer: {e}"))?;

    use tokio::io::AsyncWriteExt;
    let mut stream = resp.bytes_stream();
    let download_res: Result<(), String> = async {
        while let Some(chunk) = stream.next().await {
            let bytes = chunk.map_err(|e| format!("Download interrupted: {e}"))?;
            total_written = total_written.saturating_add(bytes.len());
            if total_written > MAX_INSTALLER_BYTES {
                return Err("Installer download exceeded 200 MB limit".into());
            }
            if header_magic.len() < 2 {
                let need = 2 - header_magic.len();
                header_magic.extend_from_slice(&bytes[..need.min(bytes.len())]);
            }
            hasher.update(&bytes);
            file.write_all(&bytes)
                .await
                .map_err(|e| format!("Disk write error: {e}"))?;
            progress
                .downloaded
                .store(total_written as u64, Ordering::Relaxed);
        }
        file.flush()
            .await
            .map_err(|e| format!("Disk flush error: {e}"))?;
        Ok(())
    }
    .await;
    // Always drop the file handle before removing on Windows (avoids ERROR_SHARING_VIOLATION).
    drop(file);
    if let Err(e) = download_res {
        let _ = std::fs::remove_file(&installer_path);
        return Err(e);
    }

    if total_written < MIN_INSTALLER_BYTES || header_magic.as_slice() != b"MZ" {
        let _ = std::fs::remove_file(&installer_path);
        return Err("Downloaded file is not a valid Windows executable".into());
    }

    let actual = hex::encode(hasher.finalize());
    if actual != expected_sha256 {
        let _ = std::fs::remove_file(&installer_path);
        return Err("SHA-256 checksum mismatch; update aborted for security".into());
    }

    Ok((installer_path, expected_sha256))
}

/// Re-verifies SHA-256 right before launching the NSIS installer silently in place (eliminating
/// the elevated TOCTOU window), passes unquoted NSIS `/D=<dir>` cleanly as a single argument
/// string so spaced paths like `C:\Program Files\LoneShield` work reliably, deletes the temp
/// installer afterwards, and relaunches LoneShield on exit code 0.
pub fn launch_installer(installer_path: &Path, expected_sha256: &str) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("Cannot resolve current exe: {e}"))?;
    let install_dir = exe
        .parent()
        .ok_or_else(|| "Cannot resolve installation directory".to_string())?;
    let inst_plain = plain_path(installer_path);
    let dir_plain = plain_path(install_dir);
    let exe_plain = plain_path(&exe);
    // NSIS requires `/D=...` to be the FINAL argument WITHOUT quotes around the directory path.
    let nsis_args = format!("/S /D={dir_plain}");

    let script = format!(
        "Start-Sleep -Milliseconds 500; \
         $inst = {inst}; \
         try {{ \
           $actual = (Get-FileHash -Algorithm SHA256 -Path $inst).Hash.ToLowerInvariant(); \
           if ($actual -ne {hash}) {{ exit 99 }}; \
           $p = Start-Process -FilePath $inst -ArgumentList {args} -PassThru -Wait; \
           if ($p -and $p.ExitCode -eq 0) {{ Start-Sleep -Milliseconds 400; Start-Process -FilePath {exe} }} \
         }} finally {{ \
           Remove-Item -Force -Path $inst -ErrorAction SilentlyContinue \
         }}",
        inst = crate::win::ps_quote(&inst_plain),
        hash = crate::win::ps_quote(&expected_sha256.to_ascii_lowercase()),
        args = crate::win::ps_quote(&nsis_args),
        exe = crate::win::ps_quote(&exe_plain),
    );

    hidden_command(powershell_exe())
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &script,
        ])
        .spawn()
        .map_err(|e| format!("Failed to start updater process: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_ordering() {
        assert!(is_newer_version("1.1.0", "1.0.0"));
        assert!(is_newer_version("1.0.0", "1.0.0-beta.1"));
        assert!(!is_newer_version("1.0.0-rc.1", "1.0.0"));
        assert!(!is_newer_version("1.0.0", "1.0.0"));
        assert!(is_newer_version("v2.0.0", "1.9.9"));
        assert!(is_newer_version("1.0.0-beta.10", "1.0.0-beta.2"));
        assert!(!is_newer_version("1.0.1+build.42", "1.0.1"));
        assert!(is_newer_version("1.0.2+build.1", "1.0.1+build.99"));
    }
}
