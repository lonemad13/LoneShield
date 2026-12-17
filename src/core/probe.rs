//! Isolated short-lived sing-box core runner for server relay latency and speed tests.
//! Uses RAII cleanup so temporary configs and processes are never leaked even on task cancellation.

use crate::core::clash_api::probe_proxy_delay;
use crate::core::singbox::{compile_probe_config, OUTBOUND_PROXY};
use crate::state::{new_id, ServerNode};
use crate::win::CREATE_NO_WINDOW;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct SpeedResult {
    pub latency_ms: u64,
    pub download_mbps: f64,
    pub upload_mbps: f64,
}

struct TempProbeFile(PathBuf);
impl Drop for TempProbeFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub fn pick_free_port() -> Result<u16, String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("Unable to allocate local loopback port: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| e.to_string())?
        .port();
    Ok(port)
}

/// Binds two distinct loopback listeners simultaneously before dropping them so the two
/// returned ports are guaranteed distinct without TOCTOU collision between them.
pub fn pick_two_free_ports() -> Result<(u16, u16), String> {
    let l1 = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("Unable to allocate local loopback port: {e}"))?;
    let l2 = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("Unable to allocate second local loopback port: {e}"))?;
    let p1 = l1.local_addr().map_err(|e| e.to_string())?.port();
    let p2 = l2.local_addr().map_err(|e| e.to_string())?.port();
    drop((l1, l2));
    Ok((p1, p2))
}

async fn start_probe_core(
    singbox_exe: &Path,
    runtime_dir: &Path,
    node: &ServerNode,
    direct_dns: &str,
    tls_fragment_default: bool,
    physical_interface: Option<&str>,
) -> Result<(tokio::process::Child, TempProbeFile, u16, u16, String), String> {
    let (clash_port, mixed_port) = pick_two_free_ports()?;
    let secret = new_id();
    let cfg = compile_probe_config(
        node,
        direct_dns,
        clash_port,
        mixed_port,
        &secret,
        tls_fragment_default,
        physical_interface,
    )?;

    let probes_dir = runtime_dir.join("probes");
    std::fs::create_dir_all(&probes_dir).map_err(|e| e.to_string())?;
    let cfg_path = probes_dir.join(format!("probe-{}.json", new_id()));
    std::fs::write(
        &cfg_path,
        serde_json::to_vec(&cfg).map_err(|e| e.to_string())?,
    )
    .map_err(|e| format!("Failed to write probe config: {e}"))?;
    let guard = TempProbeFile(cfg_path.clone());

    let mut cmd = tokio::process::Command::new(singbox_exe);
    cmd.args(["run", "-c"])
        .arg(&cfg_path)
        .arg("-D")
        .arg(&probes_dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .kill_on_drop(true);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to start probe sing-box: {e}"))?;

    // Wait up to 4 seconds for Clash API to come up.
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_millis(500))
        .build()
        .map_err(|e| e.to_string())?;

    let mut ready = false;
    for _ in 0..25 {
        if let Ok(Some(status)) = child.try_wait() {
            return Err(format!("Probe core exited early ({status})"));
        }
        if let Ok(r) = client
            .get(format!("http://127.0.0.1:{clash_port}/version"))
            .bearer_auth(&secret)
            .send()
            .await
        {
            if r.status().is_success() {
                ready = true;
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(160)).await;
    }

    if !ready {
        let _ = child.kill().await;
        return Err("Probe core timed out starting Clash API".into());
    }

    Ok((child, guard, clash_port, mixed_port, secret))
}

/// Tests real end-to-end relay latency through `node` using a short-lived sing-box process.
pub async fn measure_relay_delay(
    singbox_exe: &Path,
    runtime_dir: &Path,
    node: &ServerNode,
    direct_dns: &str,
    tls_fragment_default: bool,
    physical_interface: Option<&str>,
) -> Result<u64, String> {
    let (mut child, _guard, clash_port, _mixed_port, secret) = start_probe_core(
        singbox_exe,
        runtime_dir,
        node,
        direct_dns,
        tls_fragment_default,
        physical_interface,
    )
    .await?;
    let res = probe_proxy_delay(clash_port, &secret, OUTBOUND_PROXY).await;
    let _ = child.kill().await;
    res
}

/// Runs a real download (10 MB) and upload (2 MB) speed test through `node`.
pub async fn measure_speed(
    singbox_exe: &Path,
    runtime_dir: &Path,
    node: &ServerNode,
    direct_dns: &str,
    tls_fragment_default: bool,
    physical_interface: Option<&str>,
) -> Result<SpeedResult, String> {
    let (mut child, _guard, clash_port, mixed_port, secret) = start_probe_core(
        singbox_exe,
        runtime_dir,
        node,
        direct_dns,
        tls_fragment_default,
        physical_interface,
    )
    .await?;

    let result = async {
        let latency_ms = probe_proxy_delay(clash_port, &secret, OUTBOUND_PROXY).await?;
        let proxy = reqwest::Proxy::all(format!("http://127.0.0.1:{mixed_port}"))
            .map_err(|e| e.to_string())?;
        let client = reqwest::Client::builder()
            .proxy(proxy)
            .timeout(Duration::from_secs(25))
            .build()
            .map_err(|e| e.to_string())?;

        // 10 MB Cloudflare download
        let dl_start = Instant::now();
        let dl_bytes = client
            .get("https://speed.cloudflare.com/__down?bytes=10000000")
            .send()
            .await
            .map_err(|e| format!("Download test failed: {e}"))?
            .error_for_status()
            .map_err(|e| format!("Download test error: {e}"))?
            .bytes()
            .await
            .map_err(|e| format!("Download read failed: {e}"))?;
        let dl_secs = dl_start.elapsed().as_secs_f64().max(0.05);
        let download_mbps = (dl_bytes.len() as f64 * 8.0) / (dl_secs * 1_000_000.0);

        // 2 MB Cloudflare upload (timed until server HTTP response arrives!)
        let payload = vec![0x5Au8; 2_000_000];
        let ul_start = Instant::now();
        client
            .post("https://speed.cloudflare.com/__up")
            .body(payload)
            .send()
            .await
            .map_err(|e| format!("Upload test failed: {e}"))?
            .error_for_status()
            .map_err(|e| format!("Upload test error: {e}"))?;
        let ul_secs = ul_start.elapsed().as_secs_f64().max(0.05);
        let upload_mbps = (2_000_000.0 * 8.0) / (ul_secs * 1_000_000.0);

        Ok(SpeedResult {
            latency_ms,
            download_mbps,
            upload_mbps,
        })
    }
    .await;

    let _ = child.kill().await;
    result
}
