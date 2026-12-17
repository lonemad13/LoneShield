//! Isolated short-lived sing-box core runner for server relay latency and speed tests.
//! Uses ONE shared multi-outbound sing-box process for batch testing (eliminating multi-process
//! spawn jitter) and warm HTTP/1.1 keep-alive 204 probes to measure true single-RTT proxy latency.

use crate::core::clash_api::DELAY_TEST_URL;
use crate::core::singbox::{compile_batch_probe_config, compile_probe_config};
use crate::state::{new_id, ServerNode};
use crate::win::CREATE_NO_WINDOW;
use std::collections::HashSet;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;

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

/// Builds a keep-alive HTTP client routed through a local sing-box `mixed` proxy port.
pub fn build_probe_http_client(
    mixed_port: u16,
    auth: Option<(&str, &str)>,
) -> Result<reqwest::Client, String> {
    let mut proxy = reqwest::Proxy::http(format!("http://127.0.0.1:{mixed_port}"))
        .map_err(|e| format!("Invalid probe proxy URL: {e}"))?;
    if let Some((user, pass)) = auth {
        proxy = proxy.basic_auth(user, pass);
    }
    reqwest::Client::builder()
        .proxy(proxy)
        .pool_max_idle_per_host(2)
        .pool_idle_timeout(Duration::from_secs(45))
        .timeout(Duration::from_secs(5))
        .build()
        .map_err(|e| format!("Failed to build probe HTTP client: {e}"))
}

async fn send_204_once(client: &reqwest::Client, timeout: Duration) -> Result<u64, String> {
    let start = Instant::now();
    let resp = client
        .get(DELAY_TEST_URL)
        .timeout(timeout)
        .send()
        .await
        .map_err(|e| format!("Proxy unreachable: {e}"))?;
    let status = resp.status();
    // Consume empty 204 body so hyper returns the connection to the HTTP/1.1 keep-alive pool.
    let _ = resp.bytes().await;
    let elapsed = start.elapsed().as_millis() as u64;
    if status.as_u16() == 204 || status.is_success() {
        Ok(elapsed.max(1))
    } else {
        Err(format!("Unexpected HTTP status {status}"))
    }
}

/// Measures true end-to-end 1-RTT latency through a local proxy `client`:
/// 1. Warmup GET `http://www.gstatic.com/generate_204` (with 1 automatic retry on transient
///    packet loss) verifies full proxy tunnel establishment and primes the keep-alive socket.
/// 2. Immediate second GET on the pooled keep-alive connection measures pure single-RTT
///    end-to-end latency without TCP/REALITY cold-handshake inflation.
pub async fn measure_http_204_rtt(client: &reqwest::Client) -> Result<u64, String> {
    let first_ms = match send_204_once(client, Duration::from_secs(5)).await {
        Ok(ms) => ms,
        Err(_) => {
            tokio::time::sleep(Duration::from_millis(120)).await;
            send_204_once(client, Duration::from_secs(5)).await?
        }
    };
    match send_204_once(client, Duration::from_secs(4)).await {
        Ok(second_ms) => Ok(second_ms.min(first_ms).max(1)),
        Err(_) => Ok(first_ms.max(1)),
    }
}

/// Measures latency on an already-warm persistent client (used by the 15s live tunnel monitor).
/// If the first request hits a cold/idle-closed socket (> 280ms), takes one immediate follow-up
/// measurement on the freshly warmed keep-alive connection so live Home ping stays accurate.
pub async fn measure_live_http_204_rtt(client: &reqwest::Client) -> Result<u64, String> {
    let first_ms = send_204_once(client, Duration::from_secs(5)).await?;
    if first_ms > 240 {
        if let Ok(second_ms) = send_204_once(client, Duration::from_secs(4)).await {
            return Ok(second_ms.min(first_ms).max(1));
        }
    }
    Ok(first_ms.max(1))
}

async fn spawn_probe_json(
    singbox_exe: &Path,
    runtime_dir: &Path,
    cfg: &serde_json::Value,
    clash_port: u16,
    secret: &str,
) -> Result<(tokio::process::Child, TempProbeFile), String> {
    let probes_dir = runtime_dir.join("probes");
    std::fs::create_dir_all(&probes_dir).map_err(|e| e.to_string())?;
    let cfg_path = probes_dir.join(format!("probe-{}.json", new_id()));
    std::fs::write(
        &cfg_path,
        serde_json::to_vec(cfg).map_err(|e| e.to_string())?,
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

    // Wait up to 6 seconds for Clash API readiness (absorbs Windows Defender cold-scan jitter).
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_millis(500))
        .build()
        .map_err(|e| e.to_string())?;

    let mut ready = false;
    for _ in 0..40 {
        if let Ok(Some(status)) = child.try_wait() {
            return Err(format!("Probe core exited early ({status})"));
        }
        if let Ok(r) = client
            .get(format!("http://127.0.0.1:{clash_port}/version"))
            .bearer_auth(secret)
            .send()
            .await
        {
            if r.status().is_success() {
                ready = true;
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }

    if !ready {
        let _ = child.kill().await;
        return Err("Probe core timed out starting Clash API".into());
    }

    Ok((child, guard))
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
    let (child, guard) =
        spawn_probe_json(singbox_exe, runtime_dir, &cfg, clash_port, &secret).await?;
    Ok((child, guard, clash_port, mixed_port, secret))
}

/// Tests real end-to-end 1-RTT relay latency through a single `node`.
pub async fn measure_relay_delay(
    singbox_exe: &Path,
    runtime_dir: &Path,
    node: &ServerNode,
    direct_dns: &str,
    tls_fragment_default: bool,
    physical_interface: Option<&str>,
) -> Result<u64, String> {
    let (mut child, _guard, _clash_port, mixed_port, _secret) = start_probe_core(
        singbox_exe,
        runtime_dir,
        node,
        direct_dns,
        tls_fragment_default,
        physical_interface,
    )
    .await?;
    let res = match build_probe_http_client(mixed_port, None) {
        Ok(client) => measure_http_204_rtt(&client).await,
        Err(e) => Err(e),
    };
    let _ = child.kill().await;
    res
}

/// Probes ALL servers using ONE shared short-lived sing-box process (eliminates Defender
/// multi-process storm, shares DNS resolution across relays, and reports each server live).
pub async fn measure_batch_relay_delays<F>(
    singbox_exe: &Path,
    runtime_dir: &Path,
    nodes: &[ServerNode],
    direct_dns: &str,
    tls_fragment_default: bool,
    physical_interface: Option<&str>,
    on_result: F,
) -> Vec<(String, Option<u64>)>
where
    F: Fn(&str, Option<u64>) + Send + Sync + 'static,
{
    if nodes.is_empty() {
        return Vec::new();
    }
    let on_result = Arc::new(on_result);

    let (clash_port, mixed_port) = match pick_two_free_ports() {
        Ok(p) => p,
        Err(_) => {
            return nodes
                .iter()
                .map(|n| {
                    on_result(&n.id, None);
                    (n.id.clone(), None)
                })
                .collect();
        }
    };
    let secret = new_id();

    let Ok((cfg, included)) = compile_batch_probe_config(
        nodes,
        direct_dns,
        clash_port,
        mixed_port,
        &secret,
        tls_fragment_default,
        physical_interface,
    ) else {
        return nodes
            .iter()
            .map(|n| {
                on_result(&n.id, None);
                (n.id.clone(), None)
            })
            .collect();
    };

    let included_ids: HashSet<String> = included.iter().map(|(id, _)| id.clone()).collect();
    let mut results: Vec<(String, Option<u64>)> = Vec::with_capacity(nodes.len());
    for n in nodes {
        if !included_ids.contains(&n.id) {
            on_result(&n.id, None);
            results.push((n.id.clone(), None));
        }
    }

    let Ok((mut child, _guard)) =
        spawn_probe_json(singbox_exe, runtime_dir, &cfg, clash_port, &secret).await
    else {
        for (id, _) in &included {
            on_result(id, None);
            results.push((id.clone(), None));
        }
        return results;
    };

    let sem = Arc::new(Semaphore::new(6));
    let mut handles = Vec::with_capacity(included.len());
    for (id, tag) in included {
        let Ok(permit) = sem.clone().acquire_owned().await else {
            break;
        };
        let sec = secret.clone();
        let cb = Arc::clone(&on_result);
        handles.push(tokio::spawn(async move {
            let _p = permit;
            let latency = match build_probe_http_client(mixed_port, Some((&tag, &sec))) {
                Ok(client) => measure_http_204_rtt(&client).await.ok(),
                Err(_) => None,
            };
            cb(&id, latency);
            (id, latency)
        }));
    }

    for h in handles {
        if let Ok(pair) = h.await {
            results.push(pair);
        }
    }

    let _ = child.kill().await;
    results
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
    let (mut child, _guard, _clash_port, mixed_port, _secret) = start_probe_core(
        singbox_exe,
        runtime_dir,
        node,
        direct_dns,
        tls_fragment_default,
        physical_interface,
    )
    .await?;

    let result = async {
        let probe_client = build_probe_http_client(mixed_port, None)?;
        let latency_ms = measure_http_204_rtt(&probe_client).await?;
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
