//! Real Connection Benchmark: measures what using a server (or the plain connection) is like,
//! not just its ping.
//!
//! Through a server it runs a short-lived sing-box with only that server and a local port, and
//! sends real HTTPS requests through it (HTTP CONNECT, then TLS end to end), timing each stage:
//! the tunnel set-up (proxy handshake and the server's own connection), the TLS handshake, the
//! first byte, the first second of a download and the rest of it, and an upload. Latency, jitter
//! and loss come from repeated requests through the server's core. DNS time cannot be seen
//! through a proxy (the server resolves names) and is reported as unavailable there.

use crate::model::{now_ms, Profile};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const FILE: &str = "benchmarks.json";
const KEEP: usize = 300;
const DOWN_HOST: &str = "speed.cloudflare.com";
const TTFB_HOST: &str = "www.gstatic.com";

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Quick,
    Full,
    Stability,
    Custom,
}

impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Mode::Quick => "Quick test",
            Mode::Full => "Full benchmark",
            Mode::Stability => "Stability test",
            Mode::Custom => "Custom",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub mode: Mode,
    /// Latency probes through the server.
    pub probes: u32,
    /// Full requests (for set-up, TLS and first-byte times).
    pub requests: u32,
    pub download_mb: u32,
    pub upload_mb: u32,
    /// Stability test length.
    pub minutes: u32,
}

impl Plan {
    pub fn of(mode: Mode) -> Plan {
        match mode {
            Mode::Quick => Plan { mode, probes: 5, requests: 1, download_mb: 3, upload_mb: 0, minutes: 0 },
            Mode::Full => Plan { mode, probes: 10, requests: 3, download_mb: 25, upload_mb: 8, minutes: 0 },
            Mode::Stability => Plan { mode, probes: 0, requests: 0, download_mb: 0, upload_mb: 0, minutes: 3 },
            Mode::Custom => Plan { mode, probes: 10, requests: 3, download_mb: 10, upload_mb: 4, minutes: 0 },
        }
    }

    /// The largest amount of data a run can move, for the confirmation before it starts.
    pub fn max_mb(&self) -> u32 {
        self.download_mb + self.upload_mb + if self.mode == Mode::Stability { self.minutes } else { 0 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Result_ {
    pub id: String,
    pub ts: u64,
    /// `None`: the plain connection, without a proxy.
    pub server_id: Option<String>,
    pub server_name: String,
    pub mode: Option<Mode>,
    #[serde(default)]
    pub net: Option<String>,
    pub dns_ms: Option<u64>,
    /// Tunnel set-up through the proxy, or TCP connect without one.
    pub connect_ms: Option<u64>,
    pub tls_ms: Option<u64>,
    pub ttfb_ms: Option<u64>,
    pub latency_ms: Option<u64>,
    pub jitter_ms: Option<u64>,
    pub loss: Option<f32>,
    /// Bytes per second.
    pub initial_down: Option<u64>,
    pub sustained_down: Option<u64>,
    pub upload: Option<u64>,
    pub attempts: u32,
    pub successes: u32,
    /// Stability test: (seconds from start, latency or None for a failure).
    #[serde(default)]
    pub series: Vec<(u32, Option<u32>)>,
    pub notes: Vec<String>,
    pub cancelled: bool,
    pub error: Option<String>,
}

impl Result_ {
    pub fn success_rate(&self) -> Option<f32> {
        (self.attempts > 0).then(|| self.successes as f32 / self.attempts as f32)
    }
}

#[derive(Default)]
struct Req {
    connect_ms: Option<u64>,
    tls_ms: Option<u64>,
    ttfb_ms: Option<u64>,
    status: Option<u16>,
    bytes: u64,
    initial_rate: Option<u64>,
    sustained_rate: Option<u64>,
    upload_rate: Option<u64>,
    error: Option<String>,
}

fn ms(t: Instant) -> u64 {
    t.elapsed().as_millis() as u64
}

/// One HTTPS request, through the local proxy port when given. Body bytes are read up to
/// `max_body` or 10 seconds; `upload` bytes are sent as the request body.
async fn request(proxy: Option<u16>, host: &str, path: &str, max_body: u64, upload: Option<usize>, cancel: &AtomicBool) -> Req {
    let mut r = Req::default();
    let t = Instant::now();
    let tcp = match proxy {
        Some(port) => {
            let mut s = match tokio::time::timeout(Duration::from_secs(10), tokio::net::TcpStream::connect(("127.0.0.1", port))).await {
                Ok(Ok(s)) => s,
                _ => {
                    r.error = Some("the local test port did not answer".into());
                    return r;
                }
            };
            let _ = s.write_all(format!("CONNECT {host}:443 HTTP/1.1\r\nHost: {host}:443\r\n\r\n").as_bytes()).await;
            let mut head = Vec::new();
            let mut b = [0u8; 1];
            let read = tokio::time::timeout(Duration::from_secs(12), async {
                while !head.ends_with(b"\r\n\r\n") && head.len() < 2048 {
                    if s.read(&mut b).await.ok()? == 0 {
                        return None;
                    }
                    head.push(b[0]);
                }
                Some(())
            })
            .await;
            if !matches!(read, Ok(Some(()))) || !String::from_utf8_lossy(&head).split_whitespace().nth(1).map(|c| c == "200").unwrap_or(false) {
                r.error = Some("the server did not open a connection to the test site".into());
                return r;
            }
            s
        }
        None => match tokio::time::timeout(Duration::from_secs(10), tokio::net::TcpStream::connect((host, 443))).await {
            Ok(Ok(s)) => s,
            _ => {
                r.error = Some("could not connect".into());
                return r;
            }
        },
    };
    r.connect_ms = Some(ms(t));
    let _ = tcp.set_nodelay(true);
    let t = Instant::now();
    let Ok(name) = rustls::pki_types::ServerName::try_from(host.to_string()) else { return r };
    let mut tls = match tokio::time::timeout(Duration::from_secs(10), tokio_rustls::TlsConnector::from(crate::health::tls_config()).connect(name, tcp)).await {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => {
            r.error = Some(format!("TLS failed: {e}"));
            return r;
        }
        Err(_) => {
            r.error = Some("TLS timed out".into());
            return r;
        }
    };
    r.tls_ms = Some(ms(t));
    let (method, extra) = match upload {
        Some(n) => ("POST", format!("Content-Type: application/octet-stream\r\nContent-Length: {n}\r\n")),
        None => ("GET", String::new()),
    };
    let head = format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: LoneShield\r\nAccept-Encoding: identity\r\n{extra}Connection: close\r\n\r\n");
    let t = Instant::now();
    if tls.write_all(head.as_bytes()).await.is_err() {
        r.error = Some("the request could not be sent".into());
        return r;
    }
    if let Some(n) = upload {
        let chunk = vec![0u8; 64 * 1024];
        let mut sent = 0usize;
        let start = Instant::now();
        while sent < n && !cancel.load(Ordering::Relaxed) && start.elapsed() < Duration::from_secs(15) {
            let k = (n - sent).min(chunk.len());
            if tls.write_all(&chunk[..k]).await.is_err() {
                break;
            }
            sent += k;
        }
        let _ = tls.flush().await;
        if sent == n {
            r.upload_rate = Some((n as f64 / start.elapsed().as_secs_f64().max(0.05)) as u64);
        }
    }
    let mut buf = vec![0u8; 64 * 1024];
    let first = match tokio::time::timeout(Duration::from_secs(15), tls.read(&mut buf)).await {
        Ok(Ok(n)) if n > 0 => n,
        _ => {
            r.error = Some("no answer from the test site".into());
            return r;
        }
    };
    r.ttfb_ms = Some(ms(t));
    r.status = String::from_utf8_lossy(&buf[..first.min(32)]).split_whitespace().nth(1).and_then(|s| s.parse().ok());
    let start = Instant::now();
    let mut got = first as u64;
    let mut at_one_second: Option<(u64, f64)> = None;
    while got < max_body && !cancel.load(Ordering::Relaxed) && start.elapsed() < Duration::from_secs(10) {
        match tokio::time::timeout(Duration::from_secs(5), tls.read(&mut buf)).await {
            Ok(Ok(0)) | Err(_) | Ok(Err(_)) => break,
            Ok(Ok(n)) => got += n as u64,
        }
        if at_one_second.is_none() && start.elapsed() >= Duration::from_secs(1) {
            at_one_second = Some((got, start.elapsed().as_secs_f64()));
        }
    }
    r.bytes = got;
    let total = start.elapsed().as_secs_f64().max(0.05);
    if got > 500_000 {
        match at_one_second {
            Some((b1, t1)) => {
                r.initial_rate = Some((b1 as f64 / t1) as u64);
                if total - t1 > 0.5 {
                    r.sustained_rate = Some(((got - b1) as f64 / (total - t1)) as u64);
                }
            }
            None => r.initial_rate = Some((got as f64 / total) as u64),
        }
    }
    r
}

fn median(mut v: Vec<u64>) -> Option<u64> {
    v.sort_unstable();
    v.get(v.len() / 2).copied()
}

fn jitter(v: &[u64]) -> Option<u64> {
    (v.len() >= 3).then(|| v.windows(2).map(|w| w[0].abs_diff(w[1])).sum::<u64>() / (v.len() as u64 - 1))
}

/// Patterns the numbers show, in words.
pub fn notes(r: &Result_) -> Vec<String> {
    let mut n = Vec::new();
    let mbps = |b: u64| b as f64 * 8.0 / 1e6;
    if let (Some(l), Some(s)) = (r.latency_ms, r.sustained_down.or(r.initial_down)) {
        if l < 200 && mbps(s) < 2.0 {
            n.push(format!("Good latency ({l} ms) but slow downloads ({:.1} Mbit/s): fine for browsing, poor for video or downloads", mbps(s)));
        }
    }
    if let (Some(i), Some(s)) = (r.initial_down, r.sustained_down) {
        if i > s.saturating_mul(2) && mbps(i) > 2.0 {
            n.push(format!("Downloads start fast ({:.1} Mbit/s) then slow down to {:.1} Mbit/s: throttled after the first moments", mbps(i), mbps(s)));
        }
    }
    if let (Some(l), Some(j)) = (r.latency_ms, r.jitter_ms) {
        if j > 40 && j * 3 > l {
            n.push(format!("Latency swings a lot ({j} ms jitter on {l} ms): calls and games may stutter"));
        }
    }
    if let Some(rate) = r.success_rate().filter(|x| *x < 0.95) {
        n.push(format!("{:.0}% of requests failed: intermittent failures", (1.0 - rate) * 100.0));
    }
    n
}

/// Runs a benchmark. `profile` `None` measures the plain connection. `cancel` stops it between
/// steps; what was measured so far is kept.
pub async fn run(profile: Option<&Profile>, bin: Option<&std::path::Path>, runtime: &std::path::Path, plan: &Plan, cancel: Arc<AtomicBool>) -> Result_ {
    let mut r = Result_ { id: crate::model::new_id(), ts: now_ms(), server_id: profile.map(|p| p.id.clone()), server_name: profile.map(|p| p.name.clone()).unwrap_or_else(|| "This connection (no proxy)".into()), mode: Some(plan.mode), ..Default::default() };
    let outcome = match (profile, bin) {
        (Some(p), Some(bin)) => {
            let plan = plan.clone();
            let c = cancel.clone();
            crate::tunnel::with_test_core(p, bin, runtime, true, move |api_port, secret, inbound| async move {
                let mut r = Result_::default();
                measure(&mut r, inbound, Some((api_port, secret, crate::singbox_config::PROXY_TAG)), &plan, &c).await;
                Ok(r)
            })
            .await
        }
        (Some(_), None) => Err("sing-box.exe was not found".to_string()),
        (None, bin) => {
            let mut x = Result_::default();
            // DNS is measurable only without a proxy.
            let t = Instant::now();
            if let Ok(Ok(_)) = tokio::time::timeout(Duration::from_secs(6), tokio::net::lookup_host((DOWN_HOST, 443))).await {
                x.dns_ms = Some(ms(t));
            }
            match bin {
                // Through a core bound to the network adapter, so a running tunnel (which answers
                // connections on this PC) does not stand in for the internet.
                Some(bin) => {
                    let plan = plan.clone();
                    let c = cancel.clone();
                    crate::tunnel::with_direct_core(bin, runtime, move |inbound, api_port, secret| async move {
                        measure(&mut x, Some(inbound), Some((api_port, secret, crate::singbox_config::DIRECT_TAG)), &plan, &c).await;
                        Ok(x)
                    })
                    .await
                }
                None => {
                    measure(&mut x, None, None, plan, &cancel).await;
                    Ok(x)
                }
            }
        }
    };
    match outcome {
        Ok(m) => {
            let (id, ts, sid, name, mode) = (r.id.clone(), r.ts, r.server_id.clone(), r.server_name.clone(), r.mode);
            r = m;
            r.id = id;
            r.ts = ts;
            r.server_id = sid;
            r.server_name = name;
            r.mode = mode;
        }
        Err(e) => r.error = Some(e),
    }
    r.cancelled = cancel.load(Ordering::Relaxed);
    r.notes = notes(&r);
    r
}

/// `api`: the core's Clash API port, secret and the outbound to probe.
async fn measure(r: &mut Result_, inbound: Option<u16>, api: Option<(u16, String, &'static str)>, plan: &Plan, cancel: &AtomicBool) {
    // Latency, jitter and loss: through the server's core when there is one.
    let mut lat = Vec::new();
    let mut lost = 0;
    let probe = |api: &Option<(u16, String, &'static str)>| {
        let api = api.clone();
        async move {
            match api {
                Some((port, secret, tag)) => {
                    let path = format!("/proxies/{tag}/delay?url={}&timeout=5000", crate::tunnel::LATENCY_URL);
                    crate::tunnel::clash_get(&crate::tunnel::local_client(), port, &secret, &path).await.ok().and_then(|v| v.get("delay").and_then(|d| d.as_u64()))
                }
                None => {
                    let t = Instant::now();
                    match tokio::time::timeout(Duration::from_secs(5), tokio::net::TcpStream::connect((TTFB_HOST, 443))).await {
                        Ok(Ok(_)) => Some(ms(t)),
                        _ => None,
                    }
                }
            }
        }
    };
    if plan.mode == Mode::Stability {
        let start = Instant::now();
        let end = Duration::from_secs(plan.minutes.clamp(1, 30) as u64 * 60);
        while start.elapsed() < end && !cancel.load(Ordering::Relaxed) {
            let v = probe(&api).await;
            r.attempts += 1;
            match v {
                Some(ms) => {
                    r.successes += 1;
                    lat.push(ms);
                }
                None => lost += 1,
            }
            r.series.push((start.elapsed().as_secs() as u32, v.map(|x| x as u32)));
            tokio::time::sleep(Duration::from_secs(3)).await;
        }
    } else {
        for _ in 0..plan.probes {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            r.attempts += 1;
            match probe(&api).await {
                Some(ms) => {
                    r.successes += 1;
                    lat.push(ms);
                }
                None => lost += 1,
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    }
    let probes = lat.len() + lost;
    r.latency_ms = median(lat.clone());
    r.jitter_ms = jitter(&lat);
    r.loss = (probes > 0).then(|| lost as f32 / probes as f32);
    // Set-up, TLS and first byte.
    let (mut c, mut t, mut f) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..plan.requests {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let q = request(inbound, TTFB_HOST, "/generate_204", 4096, None, cancel).await;
        r.attempts += 1;
        if q.error.is_none() && q.status.is_some() {
            r.successes += 1;
        }
        c.extend(q.connect_ms);
        t.extend(q.tls_ms);
        f.extend(q.ttfb_ms);
    }
    // A local core answers the proxy request at once and opens the real connection during the
    // TLS handshake, so its "set-up" time is meaningless: it is part of the TLS time then.
    r.connect_ms = median(c).filter(|v| inbound.is_none() || *v > 2);
    r.tls_ms = median(t);
    r.ttfb_ms = median(f);
    if plan.download_mb > 0 && !cancel.load(Ordering::Relaxed) {
        let bytes = plan.download_mb as u64 * 1_000_000;
        let q = request(inbound, DOWN_HOST, &format!("/__down?bytes={bytes}"), bytes, None, cancel).await;
        r.attempts += 1;
        if q.error.is_none() && q.bytes > 0 {
            r.successes += 1;
        } else if let Some(e) = q.error {
            r.notes.push(format!("Download: {e}"));
        }
        r.initial_down = q.initial_rate;
        r.sustained_down = q.sustained_rate;
    }
    if plan.upload_mb > 0 && !cancel.load(Ordering::Relaxed) {
        let q = request(inbound, DOWN_HOST, "/__up", 4096, Some(plan.upload_mb as usize * 1_000_000), cancel).await;
        r.attempts += 1;
        if q.upload_rate.is_some() {
            r.successes += 1;
        }
        r.upload = q.upload_rate;
    }
}

pub struct BenchStore {
    path: std::path::PathBuf,
    pub list: std::sync::Mutex<Vec<Result_>>,
}

impl BenchStore {
    pub fn load(dir: &std::path::Path) -> BenchStore {
        let path = dir.join(FILE);
        let list = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        BenchStore { path, list: std::sync::Mutex::new(list) }
    }

    pub fn empty() -> BenchStore {
        BenchStore { path: std::path::PathBuf::new(), list: Default::default() }
    }

    pub fn add(&self, r: Result_) {
        let body = {
            let mut g = self.list.lock().unwrap();
            g.insert(0, r);
            g.truncate(KEEP);
            serde_json::to_vec(&*g)
        };
        if !self.path.as_os_str().is_empty() {
            if let Ok(b) = body {
                let _ = std::fs::write(&self.path, b);
            }
        }
    }

    /// The previous result for the same server and network, to compare with.
    pub fn previous(&self, r: &Result_) -> Option<Result_> {
        self.list.lock().unwrap().iter().find(|x| x.id != r.id && x.server_id == r.server_id && x.net == r.net && x.error.is_none() && x.mode == r.mode).cloned()
    }

    pub fn clear(&self) {
        self.list.lock().unwrap().clear();
        if !self.path.as_os_str().is_empty() {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_are_named() {
        let r = Result_ { latency_ms: Some(60), sustained_down: Some(150_000), initial_down: Some(1_500_000), jitter_ms: Some(5), attempts: 10, successes: 10, ..Default::default() };
        let n = notes(&r);
        assert!(n.iter().any(|x| x.contains("Good latency")), "{n:?}");
        assert!(n.iter().any(|x| x.contains("start fast")), "{n:?}");
        let r = Result_ { latency_ms: Some(80), jitter_ms: Some(90), attempts: 10, successes: 7, ..Default::default() };
        let n = notes(&r);
        assert!(n.iter().any(|x| x.contains("swings")) && n.iter().any(|x| x.contains("30%")), "{n:?}");
        assert_eq!(Plan::of(Mode::Full).max_mb(), 33);
    }
}
