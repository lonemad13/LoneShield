//! GitHub Releases update checker and SHA-256 verified installer launcher.
//! Hardened against URL traversal, untrusted redirects, Unicode PowerShell injection,
//! and elevated TOCTOU staging races, with full download cancellation support.

use crate::platform::{
    ensure_admin_only_dir, is_elevated, is_reparse_point, safe_redirect_policy,
};
#[cfg(windows)]
use crate::platform::{hidden_command, plain_path, powershell_exe, program_data_dir};
use futures_util::StreamExt;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub const REPO_SLUG: &str = "lonemad13/LoneShield";
const RELEASE_API: &str = "https://api.github.com/repos/lonemad13/LoneShield/releases/latest";
const ALLOWED_PATH_PREFIX: &str = "/lonemad13/LoneShield/releases/download/";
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
    pub cancelled: AtomicBool,
    cancel_notify: tokio::sync::Notify,
}

impl DownloadProgress {
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.cancel_notify.notify_waiters();
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    pub async fn cancelled(&self) {
        if self.is_cancelled() {
            return;
        }
        let notified = self.cancel_notify.notified();
        if self.is_cancelled() {
            return;
        }
        notified.await;
    }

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

/// Validates and normalizes a GitHub Release download URL (rejecting `..` path traversal,
/// non-HTTPS schemes, and untrusted hosts). Returns the exact asset filename segment.
fn validate_github_release_url(raw: &str) -> Result<(url::Url, String), String> {
    let parsed =
        url::Url::parse(raw.trim()).map_err(|e| format!("Invalid update URL: {e}"))?;
    if parsed.scheme() != "https" {
        return Err("Refusing non-HTTPS update URL".into());
    }
    if parsed
        .host_str()
        .is_none_or(|h| !h.eq_ignore_ascii_case("github.com"))
    {
        return Err("Refusing update download from untrusted host".into());
    }
    if parsed.username() != "" || parsed.password().is_some() || parsed.port().is_some() {
        return Err("Refusing update URL with credentials or custom port".into());
    }
    // `url::Url` normalizes dot-segments (`..`) before `path()`.
    if !parsed.path().starts_with(ALLOWED_PATH_PREFIX) {
        return Err("Refusing update download from untrusted repository path".into());
    }
    let file_name = parsed
        .path_segments()
        .and_then(|mut s| s.next_back())
        .filter(|seg| !seg.is_empty())
        .ok_or_else(|| "Update URL missing asset filename".to_string())?
        .to_string();
    Ok((parsed, file_name))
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

/// Builds a GitHub-restricted HTTPS client (honoring optional local proxy URL when in Proxy mode).
pub fn build_updater_http_client(proxy_url: Option<&str>) -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder()
        .user_agent(format!("LoneShield/{}", env!("CARGO_PKG_VERSION")))
        .redirect(safe_redirect_policy(true))
        .pool_max_idle_per_host(0);
    if let Some(p_url) = proxy_url {
        let proxy = reqwest::Proxy::all(p_url).map_err(|e| format!("Invalid proxy: {e}"))?;
        builder = builder.proxy(proxy);
    } else {
        builder = builder.no_proxy();
    }
    builder
        .build()
        .map_err(|e| format!("Failed to construct updater HTTP client: {e}"))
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
    let latest = rel
        .tag_name
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();

    // Pair the platform-appropriate installer asset strictly with its exact `<name>.sha256` sibling!
    #[cfg(windows)]
    let installer_asset = rel
        .assets
        .iter()
        .find(|a| a.name.ends_with("_x64-setup.exe"));
    #[cfg(target_os = "linux")]
    let installer_asset = if std::env::var_os("APPIMAGE").is_some() {
        rel.assets
            .iter()
            .find(|a| a.name.ends_with("_x86_64.AppImage"))
            .or_else(|| rel.assets.iter().find(|a| a.name.ends_with("_amd64.deb")))
    } else {
        rel.assets
            .iter()
            .find(|a| a.name.ends_with("_amd64.deb"))
            .or_else(|| {
                rel.assets
                    .iter()
                    .find(|a| a.name.ends_with("_x86_64.AppImage"))
            })
    };
    #[cfg(not(any(windows, target_os = "linux")))]
    let installer_asset: Option<&GhAsset> = None;
    let installer_url = installer_asset.map(|a| a.browser_download_url.clone());
    let sha256_url = installer_asset.and_then(|inst| {
        let expected_sum_name = format!("{}.sha256", inst.name);
        rel.assets
            .iter()
            .find(|a| a.name == expected_sum_name)
            .map(|a| a.browser_download_url.clone())
    });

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

/// Returns the protected staging directory for update packages.
pub fn secure_update_staging_dir() -> Result<PathBuf, String> {
    #[cfg(windows)]
    {
        if is_elevated() {
            let root = program_data_dir().join(crate::state::APP_FOLDER_NAME);
            ensure_admin_only_dir(&root)?;
            let dir = root.join("updates");
            ensure_admin_only_dir(&dir)?;
            Ok(dir)
        } else {
            let dir = std::env::temp_dir().join("LoneShield-Update");
            std::fs::create_dir_all(&dir).map_err(|e| format!("Temp dir error: {e}"))?;
            Ok(dir)
        }
    }
    #[cfg(target_os = "linux")]
    {
        let root = if is_elevated() {
            PathBuf::from("/var/lib/loneshield")
        } else {
            crate::platform::user_config_base().join("loneshield")
        };
        ensure_admin_only_dir(&root)?;
        let dir = root.join("updates");
        ensure_admin_only_dir(&dir)?;
        Ok(dir)
    }
}

struct StagingFileGuard(Option<PathBuf>);
impl StagingFileGuard {
    fn disarm(&mut self) {
        self.0 = None;
    }
}
impl Drop for StagingFileGuard {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

pub async fn download_and_verify_installer(
    client: &reqwest::Client,
    installer_url: &str,
    sha256_url: Option<&str>,
    progress: Arc<DownloadProgress>,
) -> Result<(PathBuf, String), String> {
    if progress.is_cancelled() {
        return Err("Update cancelled".into());
    }

    let (_inst_parsed, inst_filename) = validate_github_release_url(installer_url)?;
    let sum_url = sha256_url.ok_or_else(|| {
        "Release is missing required SHA-256 checksum asset; update aborted".to_string()
    })?;
    let (_sum_parsed, sum_filename) = validate_github_release_url(sum_url)?;
    if sum_filename != format!("{inst_filename}.sha256") {
        return Err("Checksum asset filename does not match installer asset; update aborted".into());
    }

    let body = tokio::select! {
        biased;
        _ = progress.cancelled() => return Err("Update cancelled".into()),
        res = async {
            client
                .get(sum_url)
                .timeout(Duration::from_secs(15))
                .send()
                .await
                .map_err(|e| format!("Failed to fetch SHA-256 checksum: {e}"))?
                .error_for_status()
                .map_err(|e| format!("Checksum fetch failed: {e}"))?
                .text()
                .await
                .map_err(|e| format!("Failed to read checksum text: {e}"))
        } => res?,
    };
    let expected_sha256 = body
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if expected_sha256.len() != 64 || !expected_sha256.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("Invalid SHA-256 checksum format in release".into());
    }

    if progress.is_cancelled() {
        return Err("Update cancelled".into());
    }

    let resp = tokio::select! {
        biased;
        _ = progress.cancelled() => return Err("Update cancelled".into()),
        res = async {
            client
                .get(installer_url)
                .timeout(Duration::from_secs(180))
                .send()
                .await
                .map_err(|e| format!("Installer download failed: {e}"))?
                .error_for_status()
                .map_err(|e| format!("Installer download error: {e}"))
        } => res?,
    };

    if let Some(len) = resp.content_length() {
        let len_usize = len as usize;
        if !(MIN_INSTALLER_BYTES..=MAX_INSTALLER_BYTES).contains(&len_usize) {
            return Err(format!("Unexpected installer size: {len} bytes"));
        }
        progress.total.store(len, Ordering::Relaxed);
    }

    let update_dir = secure_update_staging_dir()?;
    let ext = if inst_filename.ends_with(".AppImage") {
        "AppImage"
    } else if inst_filename.ends_with(".deb") {
        "deb"
    } else {
        "exe"
    };
    let installer_path =
        update_dir.join(format!("LoneShield-setup-{}.{ext}", crate::state::new_id()));
    if is_reparse_point(&installer_path) {
        return Err("Refusing to write update installer through reparse point".into());
    }
    let mut cleanup_guard = StagingFileGuard(Some(installer_path.clone()));

    let mut hasher = Sha256::new();
    let mut header_magic = Vec::with_capacity(8);
    let mut total_written = 0usize;
    let mut file = tokio::fs::File::create(&installer_path)
        .await
        .map_err(|e| format!("Cannot create staged installer: {e}"))?;

    use tokio::io::AsyncWriteExt;
    let mut stream = resp.bytes_stream();
    let download_res: Result<(), String> = async {
        loop {
            let next_chunk = tokio::select! {
                biased;
                _ = progress.cancelled() => return Err("Update cancelled".into()),
                chunk = stream.next() => chunk,
            };
            let Some(chunk) = next_chunk else {
                break;
            };
            if progress.is_cancelled() {
                return Err("Update cancelled".into());
            }
            let bytes = chunk.map_err(|e| format!("Download interrupted: {e}"))?;
            total_written = total_written.saturating_add(bytes.len());
            if total_written > MAX_INSTALLER_BYTES {
                return Err("Installer download exceeded 200 MB limit".into());
            }
            if header_magic.len() < 8 {
                let need = 8 - header_magic.len();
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
    download_res?;

    if progress.is_cancelled() {
        return Err("Update cancelled".into());
    }

    let valid_magic = match ext {
        "exe" => header_magic.starts_with(b"MZ"),
        "AppImage" => header_magic.starts_with(b"\x7fELF"),
        "deb" => header_magic.starts_with(b"!<arch>\n"),
        _ => false,
    };
    if total_written < MIN_INSTALLER_BYTES || !valid_magic {
        return Err("Downloaded file is not a valid installer package".into());
    }

    let actual = hex::encode(hasher.finalize());
    if actual != expected_sha256 {
        return Err("SHA-256 checksum mismatch; update aborted for security".into());
    }

    cleanup_guard.disarm();
    Ok((installer_path, expected_sha256))
}

/// Re-verifies SHA-256 and installs/launches the verified update package.
#[cfg(windows)]
pub fn launch_installer(installer_path: &Path, expected_sha256: &str) -> Result<(), String> {
    if is_reparse_point(installer_path) {
        return Err("Refusing to launch installer through reparse point".into());
    }
    if is_elevated() && !crate::platform::is_path_admin_protected(installer_path) {
        return Err("Refusing to launch elevated installer from a user-writable directory".into());
    }
    let exe = std::env::current_exe().map_err(|e| format!("Cannot resolve current exe: {e}"))?;
    let install_dir = exe
        .parent()
        .ok_or_else(|| "Cannot resolve installation directory".to_string())?;
    let inst_plain = plain_path(installer_path);
    let dir_plain = plain_path(install_dir);
    let exe_plain = plain_path(&exe);
    // NSIS requires `/D=...` to be the FINAL argument WITHOUT quotes around the directory path.
    let nsis_args = format!("/S /D={dir_plain}");
    let hash_lower = expected_sha256.to_ascii_lowercase();

    let script = "\
        Start-Sleep -Milliseconds 500; \
        $inst = $env:LONESHIELD_INST_PATH; \
        try { \
          $actual = (Get-FileHash -Algorithm SHA256 -LiteralPath $inst).Hash.ToLowerInvariant(); \
          if ($actual -ne $env:LONESHIELD_INST_HASH) { exit 99 }; \
          $p = Start-Process -FilePath $inst -ArgumentList $env:LONESHIELD_INST_ARGS -PassThru -Wait; \
          if ($p -and $p.ExitCode -eq 0) { Start-Sleep -Milliseconds 400; Start-Process -FilePath $env:LONESHIELD_APP_EXE } \
        } finally { \
          Remove-Item -Force -LiteralPath $inst -ErrorAction SilentlyContinue \
        }";

    hidden_command(powershell_exe())
        .env("LONESHIELD_INST_PATH", &inst_plain)
        .env("LONESHIELD_INST_HASH", &hash_lower)
        .env("LONESHIELD_INST_ARGS", &nsis_args)
        .env("LONESHIELD_APP_EXE", &exe_plain)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script,
        ])
        .spawn()
        .map_err(|e| format!("Failed to start updater process: {e}"))?;
    Ok(())
}

/// Re-verifies SHA-256 and installs the verified Linux `.AppImage` or `.deb` package.
#[cfg(target_os = "linux")]
pub fn launch_installer(installer_path: &Path, expected_sha256: &str) -> Result<(), String> {
    use std::io::Read;
    use std::os::unix::fs::PermissionsExt;

    if is_reparse_point(installer_path) {
        return Err("Refusing to launch installer through symlink".into());
    }
    if is_elevated() && !crate::platform::is_path_admin_protected(installer_path) {
        return Err("Refusing to launch elevated installer from a user-writable directory".into());
    }

    // Re-verify SHA-256 directly before executing/replacing.
    let mut f = std::fs::File::open(installer_path)
        .map_err(|e| format!("Failed to open staged update: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 16384];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    drop(f);
    let actual = hex::encode(hasher.finalize());
    if actual != expected_sha256.to_ascii_lowercase() {
        let _ = std::fs::remove_file(installer_path);
        return Err("SHA-256 checksum mismatch right before install".into());
    }

    let ext = installer_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");
    if ext == "AppImage" {
        std::fs::set_permissions(installer_path, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("Failed to chmod AppImage: {e}"))?;
        if let Some(target_appimage) = std::env::var_os("APPIMAGE").map(PathBuf::from) {
            if is_reparse_point(&target_appimage) {
                return Err("Refusing to overwrite symlink AppImage target".into());
            }
            let tmp_dest = target_appimage.with_extension("AppImage.new");
            std::fs::copy(installer_path, &tmp_dest)
                .map_err(|e| format!("Failed to stage AppImage copy: {e}"))?;
            std::fs::set_permissions(&tmp_dest, std::fs::Permissions::from_mode(0o755))
                .map_err(|e| format!("Failed to chmod staged AppImage: {e}"))?;
            std::fs::rename(&tmp_dest, &target_appimage)
                .map_err(|e| format!("Failed to replace AppImage: {e}"))?;
            let _ = std::fs::remove_file(installer_path);
            std::process::Command::new(&target_appimage)
                .spawn()
                .map_err(|e| format!("Failed to relaunch updated AppImage: {e}"))?;
            return Ok(());
        }
        std::process::Command::new(installer_path)
            .spawn()
            .map_err(|e| format!("Failed to launch updated AppImage: {e}"))?;
        return Ok(());
    }

    if ext == "deb" {
        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("/usr/bin/loneshield"));
        let inst_str = installer_path.to_string_lossy().to_string();
        let exe_str = exe.to_string_lossy().to_string();
        let script = r#"
sleep 0.5
if [ "$(id -u)" -eq 0 ]; then
  dpkg -i "$LONESHIELD_INST_PATH" && rm -f "$LONESHIELD_INST_PATH" && nohup "$LONESHIELD_APP_EXE" >/dev/null 2>&1 &
elif command -v pkexec >/dev/null 2>&1; then
  pkexec dpkg -i "$LONESHIELD_INST_PATH" && rm -f "$LONESHIELD_INST_PATH" && nohup "$LONESHIELD_APP_EXE" >/dev/null 2>&1 &
fi
"#;
        std::process::Command::new("/bin/sh")
            .arg("-c")
            .arg(script)
            .env("LONESHIELD_INST_PATH", &inst_str)
            .env("LONESHIELD_APP_EXE", &exe_str)
            .spawn()
            .map_err(|e| format!("Failed to launch .deb updater: {e}"))?;
        return Ok(());
    }

    Err(format!("Unsupported Linux update package: {}", installer_path.display()))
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

    #[test]
    fn github_url_validation_blocks_traversal_and_untrusted_hosts() {
        assert!(validate_github_release_url(
            "https://github.com/lonemad13/LoneShield/releases/download/v3.6.0/LoneShield_3.6.0_x64-setup.exe"
        )
        .is_ok());
        assert!(validate_github_release_url(
            "https://github.com/lonemad13/LoneShield/releases/download/../../../evil/repo/releases/download/v1/x.exe"
        )
        .is_err());
        assert!(validate_github_release_url(
            "http://github.com/lonemad13/LoneShield/releases/download/v3.6.0/x.exe"
        )
        .is_err());
        assert!(validate_github_release_url("https://evil.example/x.exe").is_err());
    }
}
