//! v2rayN & V2Box-style dual latency probe engine + speed test runner:
//! 1. **Real Delay (HTTP 204 via raw SOCKS5 keep-alive):** Spawns ONE shared short-lived
//!    sing-box process with a loopback SOCKS5 inbound routing each node by `auth_user`,
//!    establishes a raw RFC 1928/1929 SOCKS5 tunnel (`ATYP=DOMAIN`, `TCP_NODELAY`) directly
//!    through the encrypted proxy to the target (default `http://cp.cloudflare.com/generate_204`),
//!    verifies end-to-end connectivity on Request 1, and measures exact 1-RTT latency on
//!    Request 2 over the *same* live socket without extra proxy re-dial or nested TLS inflation.
//! 2. **TCPing (Direct TCP handshake):** Instant non-core TCP socket timing with shared batch
//!    DNS pre-resolution (identical to v2rayN `Ctrl+P` / V2Box TCP Ping).

use crate::core::singbox::{compile_batch_probe_config, compile_probe_config};
use crate::platform::{configure_tokio_command, pin_tcp_socket_v4, PhysicalBind};
use crate::state::{new_id, ServerNode, DEFAULT_PING_URL};
use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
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

/// Parses an HTTP probe URL into `(host, port, path)`.
/// Always uses plain HTTP (port 80 by default) over the already-encrypted proxy tunnel so
/// latency is never inflated by a redundant nested remote TLS handshake.
pub fn parse_http_probe_target(raw_url: &str) -> (String, u16, String) {
    let trimmed = raw_url.trim();
    let candidate = if trimmed.is_empty() {
        DEFAULT_PING_URL
    } else {
        trimmed
    };
    let parsed = url::Url::parse(candidate)
        .or_else(|_| url::Url::parse(&format!("http://{candidate}")))
        .ok();
    if let Some(u) = parsed {
        if let Some(host) = u.host_str() {
            let host = host.trim_matches(['[', ']']);
            if !host.is_empty() && host.len() <= 253 {
                let port = match u.port() {
                    Some(p) if p > 0 && p != 443 => p,
                    _ => 80,
                };
                let mut path = u.path().to_string();
                if path.is_empty() {
                    path.push('/');
                }
                if let Some(q) = u.query() {
                    path.push('?');
                    path.push_str(q);
                }
                return (host.to_string(), port, path);
            }
        }
    }
    ("cp.cloudflare.com".to_string(), 80, "/generate_204".to_string())
}

/// Opens a raw RFC 1928/1929 SOCKS5 stream (`ATYP=DOMAIN`) to `target_host:target_port`
/// through `127.0.0.1:socks_port` with `TCP_NODELAY` enabled.
async fn socks5_connect_domain(
    socks_port: u16,
    auth: Option<(&str, &str)>,
    target_host: &str,
    target_port: u16,
    timeout: Duration,
) -> Result<TcpStream, String> {
    tokio::time::timeout(timeout, async {
        let mut stream = TcpStream::connect(("127.0.0.1", socks_port))
            .await
            .map_err(|e| format!("SOCKS5 loopback connect failed: {e}"))?;
        let _ = stream.set_nodelay(true);

        // 1. Greeting + optional RFC 1929 Username/Password authentication
        if let Some((user, pass)) = auth {
            let ub = user.as_bytes();
            let pb = pass.as_bytes();
            if ub.len() > 255 || pb.len() > 255 {
                return Err("SOCKS5 credentials exceed 255 bytes".into());
            }
            stream
                .write_all(&[0x05, 0x01, 0x02])
                .await
                .map_err(|e| e.to_string())?;
            let mut resp = [0u8; 2];
            stream.read_exact(&mut resp).await.map_err(|e| e.to_string())?;
            if resp[0] != 0x05 || resp[1] != 0x02 {
                return Err(format!("SOCKS5 auth method rejected ({:?})", resp));
            }
            let mut auth_pkt = Vec::with_capacity(3 + ub.len() + pb.len());
            auth_pkt.push(0x01);
            auth_pkt.push(ub.len() as u8);
            auth_pkt.extend_from_slice(ub);
            auth_pkt.push(pb.len() as u8);
            auth_pkt.extend_from_slice(pb);
            stream.write_all(&auth_pkt).await.map_err(|e| e.to_string())?;
            let mut auth_resp = [0u8; 2];
            stream
                .read_exact(&mut auth_resp)
                .await
                .map_err(|e| e.to_string())?;
            if auth_resp[1] != 0x00 {
                return Err("SOCKS5 authentication failed".into());
            }
        } else {
            stream
                .write_all(&[0x05, 0x01, 0x00])
                .await
                .map_err(|e| e.to_string())?;
            let mut resp = [0u8; 2];
            stream.read_exact(&mut resp).await.map_err(|e| e.to_string())?;
            if resp[0] != 0x05 || resp[1] != 0x00 {
                return Err(format!("SOCKS5 handshake rejected ({:?})", resp));
            }
        }

        // 2. CONNECT command with ATYP=0x03 (domain resolved remotely at the proxy exit!)
        let hb = target_host.as_bytes();
        if hb.is_empty() || hb.len() > 255 {
            return Err("Invalid probe target host".into());
        }
        let mut req = Vec::with_capacity(7 + hb.len());
        req.extend_from_slice(&[0x05, 0x01, 0x00, 0x03, hb.len() as u8]);
        req.extend_from_slice(hb);
        req.extend_from_slice(&target_port.to_be_bytes());
        stream.write_all(&req).await.map_err(|e| e.to_string())?;

        // 3. Read reply header & drain bound address
        let mut hdr = [0u8; 4];
        stream.read_exact(&mut hdr).await.map_err(|e| e.to_string())?;
        if hdr[0] != 0x05 || hdr[1] != 0x00 {
            return Err(format!("SOCKS5 CONNECT failed (code {})", hdr[1]));
        }
        match hdr[3] {
            0x01 => {
                let mut skip = [0u8; 6];
                stream.read_exact(&mut skip).await.map_err(|e| e.to_string())?;
            }
            0x03 => {
                let mut len = [0u8; 1];
                stream.read_exact(&mut len).await.map_err(|e| e.to_string())?;
                let mut skip = vec![0u8; len[0] as usize + 2];
                stream.read_exact(&mut skip).await.map_err(|e| e.to_string())?;
            }
            0x04 => {
                let mut skip = [0u8; 18];
                stream.read_exact(&mut skip).await.map_err(|e| e.to_string())?;
            }
            other => return Err(format!("Unknown SOCKS5 ATYP {other}")),
        }

        Ok(stream)
    })
    .await
    .map_err(|_| "SOCKS5 connect timed out".to_string())?
}

/// Reads an HTTP/1.x response header block (and drains small fixed Content-Length bodies so
/// keep-alive streams stay aligned for Request 2) and returns `(status_code, keep_alive_ok)`.
async fn read_http_response_head(
    stream: &mut TcpStream,
    timeout: Duration,
) -> Result<(u16, bool), String> {
    tokio::time::timeout(timeout, async {
        let mut buf = Vec::with_capacity(512);
        let mut chunk = [0u8; 512];
        let header_end = loop {
            let n = stream.read(&mut chunk).await.map_err(|e| e.to_string())?;
            if n == 0 {
                return Err("Remote closed connection before HTTP headers".into());
            }
            buf.extend_from_slice(&chunk[..n]);
            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break pos + 4;
            }
            if buf.len() > 8192 {
                return Err("HTTP response header exceeded 8 KiB".into());
            }
        };

        let head_str = String::from_utf8_lossy(&buf[..header_end]);
        let status_line = head_str.lines().next().unwrap_or("");
        let status_code = status_line
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse::<u16>().ok())
            .ok_or_else(|| format!("Malformed HTTP status line: {status_line}"))?;

        let mut content_len: usize = 0;
        let mut conn_close = false;
        let mut is_chunked = false;
        for line in head_str.lines().skip(1) {
            if let Some((k, v)) = line.split_once(':') {
                let key = k.trim();
                if key.eq_ignore_ascii_case("content-length") {
                    content_len = v.trim().parse::<usize>().unwrap_or(0);
                } else if key.eq_ignore_ascii_case("connection")
                    && v.to_ascii_lowercase().contains("close")
                {
                    conn_close = true;
                } else if key.eq_ignore_ascii_case("transfer-encoding")
                    && v.to_ascii_lowercase().contains("chunked")
                {
                    is_chunked = true;
                }
            }
        }

        // Drain any small fixed body (generate_204 has Content-Length: 0) before Request 2.
        // Chunked responses cannot be trivially length-drained here, so skip keep-alive reuse safely.
        let already_read = buf.len().saturating_sub(header_end);
        let remaining = content_len.saturating_sub(already_read);
        let keep_alive = !conn_close && !is_chunked && remaining <= 16_384;
        if keep_alive && remaining > 0 {
            let mut drain = vec![0u8; remaining];
            stream.read_exact(&mut drain).await.map_err(|e| e.to_string())?;
        }

        Ok((status_code, keep_alive))
    })
    .await
    .map_err(|_| "HTTP response timed out".to_string())?
}

async fn run_socks5_probe_once(
    socks_port: u16,
    auth: Option<(&str, &str)>,
    host: &str,
    port: u16,
    path: &str,
) -> Result<u64, String> {
    let mut stream =
        socks5_connect_domain(socks_port, auth, host, port, Duration::from_secs(5)).await?;

    let req1 = format!(
        "GET {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: LoneShield\r\nConnection: keep-alive\r\n\r\n"
    );
    let t1 = Instant::now();
    tokio::time::timeout(Duration::from_secs(5), stream.write_all(req1.as_bytes()))
        .await
        .map_err(|_| "Warmup write timed out".to_string())?
        .map_err(|e| format!("Warmup write failed: {e}"))?;
    let (code1, keep_alive) = read_http_response_head(&mut stream, Duration::from_secs(5)).await?;
    let cold_ms = t1.elapsed().as_millis() as u64;
    if code1 != 204 && !(200..400).contains(&code1) {
        return Err(format!("Unexpected probe HTTP status {code1}"));
    }

    // Request 2 on the EXACT SAME live SOCKS5 stream -> pure end-to-end 1-RTT latency!
    if keep_alive {
        let req2 = format!(
            "GET {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: LoneShield\r\nConnection: close\r\n\r\n"
        );
        let t2 = Instant::now();
        let ok2 = async {
            tokio::time::timeout(Duration::from_secs(4), stream.write_all(req2.as_bytes()))
                .await
                .ok()?
                .ok()?;
            let (code2, _) = read_http_response_head(&mut stream, Duration::from_secs(4))
                .await
                .ok()?;
            (code2 == 204 || (200..400).contains(&code2)).then_some(t2.elapsed().as_millis() as u64)
        }
        .await;
        if let Some(rtt_ms) = ok2 {
            return Ok(rtt_ms.max(1));
        }
    }

    Ok(cold_ms.max(1))
}

/// Measures true end-to-end 1-RTT HTTP 204 delay through a local SOCKS5/mixed proxy port
/// (v2rayN Real Delay / V2Box HTTP style) with 1 automatic retry on transient packet loss.
pub async fn measure_socks5_http_rtt(
    socks_port: u16,
    auth: Option<(&str, &str)>,
    target_url: &str,
) -> Result<u64, String> {
    let (host, port, path) = parse_http_probe_target(target_url);
    match run_socks5_probe_once(socks_port, auth, &host, port, &path).await {
        Ok(ms) => Ok(ms),
        Err(_) => {
            tokio::time::sleep(Duration::from_millis(120)).await;
            run_socks5_probe_once(socks_port, auth, &host, port, &path).await
        }
    }
}

/// Instant direct TCPing for a single node (v2rayN `Ctrl+P` / V2Box TCP Ping style).
/// When `physical_bind` is supplied (while TUN is active), pins IPv4 sockets to the physical NIC
/// (`IP_UNICAST_IF` on Windows, `SO_BINDTODEVICE` on Linux) so TCPing bypasses TUN.
pub async fn measure_tcp_ping(
    node: &ServerNode,
    physical_bind: Option<PhysicalBind>,
) -> Result<u64, String> {
    let host = node.server.trim();
    if host.is_empty() || node.port == 0 || host == "0" || host == "0.0.0.0" {
        return Err("Invalid server host or port".into());
    }
    let addr = resolve_tcp_target(host, node.port).await?;
    tcp_connect_rtt(addr, physical_bind.as_ref()).await
}

/// Instant batch TCPing for all servers with shared DNS pre-resolution (finishes in < 0.5s!).
pub async fn measure_batch_tcp_pings<F>(
    nodes: &[ServerNode],
    physical_bind: Option<PhysicalBind>,
    on_result: F,
) -> Vec<(String, Option<u64>)>
where
    F: Fn(&str, Option<u64>) + Send + Sync + 'static,
{
    if nodes.is_empty() {
        return Vec::new();
    }
    let on_result = Arc::new(on_result);

    // Pre-resolve unique hostnames once so shared relays (e.g. 5 ports on one domain)
    // don't pay redundant DNS lookups or inflate TCP handshake timing.
    let mut unique_hosts: Vec<String> = Vec::new();
    for n in nodes {
        let h = n.server.trim().to_ascii_lowercase();
        if !h.is_empty() && h != "0" && h != "0.0.0.0" && !unique_hosts.contains(&h) {
            unique_hosts.push(h);
        }
    }
    let mut resolved_ips: HashMap<String, IpAddr> = HashMap::new();
    let dns_sem = Arc::new(Semaphore::new(12));
    let mut dns_handles = Vec::with_capacity(unique_hosts.len());
    for host in unique_hosts {
        let Ok(permit) = dns_sem.clone().acquire_owned().await else {
            break;
        };
        dns_handles.push(tokio::spawn(async move {
            let _p = permit;
            let ip = resolve_host_ip(&host).await;
            (host, ip)
        }));
    }
    for h in dns_handles {
        if let Ok((host, Some(ip))) = h.await {
            resolved_ips.insert(host, ip);
        }
    }
    let resolved_ips = Arc::new(resolved_ips);

    let sem = Arc::new(Semaphore::new(16));
    let mut handles = Vec::with_capacity(nodes.len());
    for node in nodes {
        let id = node.id.clone();
        let host = node.server.trim().to_ascii_lowercase();
        let port = node.port;
        let cb = Arc::clone(&on_result);
        let ip_opt = if port == 0 || host.is_empty() || host == "0" || host == "0.0.0.0" {
            None
        } else {
            resolved_ips.get(&host).copied()
        };
        let Some(ip) = ip_opt else {
            cb(&id, None);
            handles.push(tokio::spawn(async move { (id, None) }));
            continue;
        };
        let Ok(permit) = sem.clone().acquire_owned().await else {
            break;
        };
        let bind_clone = physical_bind.clone();
        handles.push(tokio::spawn(async move {
            let _p = permit;
            let ms = tcp_connect_rtt(SocketAddr::new(ip, port), bind_clone.as_ref())
                .await
                .ok();
            cb(&id, ms);
            (id, ms)
        }));
    }

    let mut out = Vec::with_capacity(nodes.len());
    for h in handles {
        if let Ok(pair) = h.await {
            out.push(pair);
        }
    }
    out
}

async fn resolve_host_ip(host: &str) -> Option<IpAddr> {
    if let Ok(ip) = host.parse::<IpAddr>() {
        return (!ip.is_unspecified()).then_some(ip);
    }
    let addrs = tokio::time::timeout(
        Duration::from_secs(3),
        tokio::net::lookup_host((host, 443)),
    )
    .await
    .ok()?
    .ok()?;
    let mut v6_fallback = None;
    for sa in addrs {
        if sa.ip().is_unspecified() {
            continue;
        }
        if sa.is_ipv4() {
            return Some(sa.ip());
        }
        if v6_fallback.is_none() {
            v6_fallback = Some(sa.ip());
        }
    }
    v6_fallback
}

async fn resolve_tcp_target(host: &str, port: u16) -> Result<SocketAddr, String> {
    let ip = resolve_host_ip(host)
        .await
        .ok_or_else(|| format!("Could not resolve host: {host}"))?;
    Ok(SocketAddr::new(ip, port))
}

async fn tcp_connect_rtt(addr: SocketAddr, physical_bind: Option<&PhysicalBind>) -> Result<u64, String> {
    for attempt in 0..2 {
        let start = Instant::now();
        let conn_fut = async {
            if let (SocketAddr::V4(_), Some(bind)) = (addr, physical_bind) {
                if let Ok(sock) = tokio::net::TcpSocket::new_v4() {
                    let _ = pin_tcp_socket_v4(&sock, bind);
                    return sock.connect(addr).await;
                }
            }
            TcpStream::connect(addr).await
        };
        match tokio::time::timeout(Duration::from_secs(3), conn_fut).await {
            Ok(Ok(_stream)) => return Ok((start.elapsed().as_millis() as u64).max(1)),
            Ok(Err(e)) if attempt == 1 => return Err(format!("TCP connect failed: {e}")),
            Err(_) if attempt == 1 => return Err("TCP connect timed out".into()),
            _ => tokio::time::sleep(Duration::from_millis(80)).await,
        }
    }
    Err("TCP connect failed".into())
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
        .env("GOGC", "50")
        .env("GOMEMLIMIT", "32MiB")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    configure_tokio_command(&mut cmd);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to start probe sing-box: {e}"))?;

    // Fast raw loopback HTTP readiness probe with adaptive backoff (absorbs Defender cold-scan jitter
    // without allocating a reqwest client or sleeping 150ms when ready in 20ms).
    let req_bytes = format!(
        "GET /version HTTP/1.1\r\nHost: 127.0.0.1:{clash_port}\r\nAuthorization: Bearer {secret}\r\nConnection: close\r\n\r\n"
    )
    .into_bytes();
    let mut ready = false;
    let deadline = Instant::now() + Duration::from_secs(6);
    const BACKOFF_MS: &[u64] = &[10, 15, 20, 25, 30, 50, 75, 100];
    let mut attempt = 0usize;
    while Instant::now() < deadline {
        if let Ok(Some(status)) = child.try_wait() {
            return Err(format!("Probe core exited early ({status})"));
        }
        let ok = tokio::time::timeout(Duration::from_millis(250), async {
            let mut stream = TcpStream::connect(("127.0.0.1", clash_port)).await.ok()?;
            let _ = stream.set_nodelay(true);
            stream.write_all(&req_bytes).await.ok()?;
            let mut buf = [0u8; 32];
            let n = stream.read(&mut buf).await.ok()?;
            std::str::from_utf8(&buf[..n])
                .ok()
                .filter(|s| s.starts_with("HTTP/1.") && s.contains(" 200"))
                .map(|_| ())
        })
        .await
        .ok()
        .flatten()
        .is_some();
        if ok {
            ready = true;
            break;
        }
        let delay = BACKOFF_MS[attempt.min(BACKOFF_MS.len() - 1)];
        attempt += 1;
        tokio::time::sleep(Duration::from_millis(delay)).await;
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

/// Tests real end-to-end 1-RTT HTTP 204 relay latency through a single `node` via raw SOCKS5.
pub async fn measure_relay_delay(
    singbox_exe: &Path,
    runtime_dir: &Path,
    node: &ServerNode,
    direct_dns: &str,
    tls_fragment_default: bool,
    physical_interface: Option<&str>,
    target_url: &str,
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
    let res = measure_socks5_http_rtt(mixed_port, None, target_url).await;
    let _ = child.kill().await;
    res
}

/// Probes ALL servers concurrently (up to 10 in parallel, matching v2rayN) using ONE shared
/// short-lived sing-box SOCKS5 core and true 1-RTT HTTP 204 keep-alive streams.
#[allow(clippy::too_many_arguments)]
pub async fn measure_batch_relay_delays<F>(
    singbox_exe: &Path,
    runtime_dir: &Path,
    nodes: &[ServerNode],
    direct_dns: &str,
    tls_fragment_default: bool,
    physical_interface: Option<&str>,
    target_url: &str,
    on_result: F,
) -> Vec<(String, Option<u64>)>
where
    F: Fn(&str, Option<u64>) + Send + Sync + 'static,
{
    if nodes.is_empty() {
        return Vec::new();
    }
    let on_result = Arc::new(on_result);

    let (clash_port, socks_port) = match pick_two_free_ports() {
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
        socks_port,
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
        // Fallback (TECH-06): If an unexpected edge-case node caused the shared batch sing-box
        // process to fail startup, isolate and probe each candidate individually so one bad
        // subscription node NEVER marks all healthy servers unreachable!
        let fb_sem = Arc::new(Semaphore::new(4));
        let sb_owned = Arc::new(singbox_exe.to_path_buf());
        let rd_owned = Arc::new(runtime_dir.to_path_buf());
        let dns_owned = Arc::new(direct_dns.to_string());
        let iface_owned = Arc::new(physical_interface.map(ToString::to_string));
        let url_owned = Arc::new(target_url.to_string());
        let mut fb_handles = Vec::with_capacity(included.len());
        for (id, _) in included {
            let Some(node) = nodes.iter().find(|n| n.id == id).cloned() else {
                on_result(&id, None);
                results.push((id, None));
                continue;
            };
            let Ok(permit) = fb_sem.clone().acquire_owned().await else {
                break;
            };
            let sb = Arc::clone(&sb_owned);
            let rd = Arc::clone(&rd_owned);
            let dns = Arc::clone(&dns_owned);
            let iface = Arc::clone(&iface_owned);
            let url = Arc::clone(&url_owned);
            let cb = Arc::clone(&on_result);
            fb_handles.push(tokio::spawn(async move {
                let _p = permit;
                let latency = measure_relay_delay(
                    &sb,
                    &rd,
                    &node,
                    &dns,
                    tls_fragment_default,
                    iface.as_deref(),
                    &url,
                )
                .await
                .ok();
                cb(&id, latency);
                (id, latency)
            }));
        }
        for h in fb_handles {
            if let Ok(pair) = h.await {
                results.push(pair);
            }
        }
        return results;
    };

    let sem = Arc::new(Semaphore::new(10));
    let url_owned = Arc::new(target_url.to_string());
    let mut handles = Vec::with_capacity(included.len());
    for (id, tag) in included {
        let Ok(permit) = sem.clone().acquire_owned().await else {
            break;
        };
        let sec = secret.clone();
        let cb = Arc::clone(&on_result);
        let url_ref = Arc::clone(&url_owned);
        handles.push(tokio::spawn(async move {
            let _p = permit;
            let latency = measure_socks5_http_rtt(socks_port, Some((&tag, &sec)), &url_ref)
                .await
                .ok();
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
    target_url: &str,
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
        let latency_ms = measure_socks5_http_rtt(mixed_port, None, target_url).await?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener as AsyncTcpListener;

    #[test]
    fn parses_probe_urls_and_normalizes_https_to_http_port_80() {
        assert_eq!(
            parse_http_probe_target("http://cp.cloudflare.com/generate_204"),
            ("cp.cloudflare.com".into(), 80, "/generate_204".into())
        );
        assert_eq!(
            parse_http_probe_target("https://www.google.com/generate_204"),
            ("www.google.com".into(), 80, "/generate_204".into())
        );
        assert_eq!(
            parse_http_probe_target("http://example.com:8080/ping?ok=1"),
            ("example.com".into(), 8080, "/ping?ok=1".into())
        );
        assert_eq!(
            parse_http_probe_target(""),
            ("cp.cloudflare.com".into(), 80, "/generate_204".into())
        );
    }

    #[tokio::test]
    async fn socks5_keep_alive_probe_measures_second_request_on_same_stream() {
        let listener = AsyncTcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();

        let server = tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            // 1. Greeting (auth=0x02)
            let mut g = [0u8; 3];
            s.read_exact(&mut g).await.unwrap();
            assert_eq!(g, [0x05, 0x01, 0x02]);
            s.write_all(&[0x05, 0x02]).await.unwrap();

            // 2. RFC 1929 auth ("srv-0" / "sec")
            let mut v = [0u8; 2];
            s.read_exact(&mut v).await.unwrap();
            let mut user = vec![0u8; v[1] as usize];
            s.read_exact(&mut user).await.unwrap();
            let mut plen = [0u8; 1];
            s.read_exact(&mut plen).await.unwrap();
            let mut pass = vec![0u8; plen[0] as usize];
            s.read_exact(&mut pass).await.unwrap();
            assert_eq!(user, b"srv-0");
            assert_eq!(pass, b"sec");
            s.write_all(&[0x01, 0x00]).await.unwrap();

            // 3. CONNECT ATYP=DOMAIN
            let mut hdr = [0u8; 5];
            s.read_exact(&mut hdr).await.unwrap();
            assert_eq!(hdr[0..4], [0x05, 0x01, 0x00, 0x03]);
            let mut host_port = vec![0u8; hdr[4] as usize + 2];
            s.read_exact(&mut host_port).await.unwrap();
            s.write_all(&[0x05, 0x00, 0x00, 0x01, 127, 0, 0, 1, 0, 80])
                .await
                .unwrap();

            // 4. Request 1 (slow warmup: 120ms) -> 204 keep-alive
            let mut b1 = [0u8; 256];
            let _ = s.read(&mut b1).await.unwrap();
            tokio::time::sleep(Duration::from_millis(120)).await;
            s.write_all(b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: keep-alive\r\n\r\n")
                .await
                .unwrap();

            // 5. Request 2 on SAME stream (fast 1-RTT: 15ms) -> 204 close
            let mut b2 = [0u8; 256];
            let _ = s.read(&mut b2).await.unwrap();
            tokio::time::sleep(Duration::from_millis(15)).await;
            s.write_all(b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .await
                .unwrap();
        });

        let ms = measure_socks5_http_rtt(
            port,
            Some(("srv-0", "sec")),
            "http://cp.cloudflare.com/generate_204",
        )
        .await
        .unwrap();
        server.await.unwrap();

        // Must reflect Request 2 (~15ms), NOT Request 1 warmup (~120ms)!
        assert!(ms < 90, "expected pure 1-RTT (<90ms), got {ms}ms");
    }

    #[tokio::test]
    async fn tcp_ping_measures_loopback_listener_and_rejects_placeholder_hosts() {
        let listener = AsyncTcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let accept_task = tokio::spawn(async move {
            let _ = listener.accept().await;
            let _ = listener.accept().await;
        });

        let links = format!(
            "vless://11111111-2222-3333-4444-555555555555@127.0.0.1:{port}#LocalOK\n\
             trojan://pw@0:100#StatusInfo"
        );
        let rep = crate::parser::parse_import_text(&links, None);
        assert_eq!(rep.nodes.len(), 1);
        assert_eq!(rep.info_notices, vec!["StatusInfo"]);

        // Also test direct rejection of a legacy placeholder node (0:100) if loaded from state.
        let mut nodes = rep.nodes;
        let mut placeholder = nodes[0].clone();
        placeholder.id = crate::state::new_id();
        placeholder.name = "StatusInfo".into();
        placeholder.server = "0".into();
        placeholder.port = 100;
        nodes.push(placeholder);

        let ok_ms = measure_tcp_ping(&nodes[0], None).await.unwrap();
        assert!((1..500).contains(&ok_ms));
        assert!(measure_tcp_ping(&nodes[1], None).await.is_err());

        let batch = measure_batch_tcp_pings(&nodes, None, |_, _| {}).await;
        assert_eq!(batch.len(), 2);
        let ok_res = batch.iter().find(|(id, _)| id == &nodes[0].id).unwrap().1;
        let bad_res = batch.iter().find(|(id, _)| id == &nodes[1].id).unwrap().1;
        assert!(ok_res.is_some());
        assert!(bad_res.is_none());

        accept_task.abort();
    }
}
