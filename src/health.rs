//! Internet Reality Check: whether the internet actually works, layer by layer.
//!
//! For several independent domestic and international HTTPS endpoints it measures name
//! resolution, the TCP connection, the TLS handshake, the time to the first byte and a transfer,
//! then repeats short connections to see stability. Results are classified (offline, local only,
//! domestic only, DNS failure, TLS failure…) and summarised as a health status with the reasons.
//! A reply to ping is never taken as proof that the internet works. While LoneShield is connected,
//! international tests go through the tunnel, and the results say so.

use crate::model::now_ms;
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const TIMEOUT: Duration = Duration::from_secs(8);
const HISTORY_FILE: &str = "health.json";
const HISTORY_MAX: usize = 1000;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Region {
    Domestic,
    International,
}

/// Endpoints run by different companies, so one outage is not mistaken for the internet.
pub const ENDPOINTS: &[(Region, &str, &str)] = &[
    (Region::Domestic, "www.aparat.com", "/"),
    (Region::Domestic, "www.digikala.com", "/"),
    (Region::Domestic, "snapp.ir", "/"),
    (Region::International, "www.gstatic.com", "/generate_204"),
    (Region::International, "www.cloudflare.com", "/cdn-cgi/trace"),
    (Region::International, "www.apple.com", "/library/test/success.html"),
];

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Dns,
    Tcp,
    Tls,
    Http,
}

impl Stage {
    pub fn label(self) -> &'static str {
        match self {
            Stage::Dns => "name resolution",
            Stage::Tcp => "TCP connection",
            Stage::Tls => "TLS handshake",
            Stage::Http => "HTTP request",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Probe {
    pub host: String,
    pub dns_ms: Option<u64>,
    pub tcp_ms: Option<u64>,
    pub tls_ms: Option<u64>,
    pub ttfb_ms: Option<u64>,
    pub status: Option<u16>,
    pub bytes: u64,
    /// Bytes per second over the body, when the body was large enough to say.
    pub rate: Option<u64>,
    pub failed_at: Option<Stage>,
    pub error: Option<String>,
    pub ip: Option<IpAddr>,
    /// The TCP connection opened instantly for a distant host: a tunnel on this PC (LoneShield's or
    /// another) accepts connections itself, so TCP time says nothing about the internet.
    #[serde(default)]
    pub intercepted: bool,
}

impl Probe {
    pub fn ok(&self) -> bool {
        self.failed_at.is_none() && self.status.map(|s| s < 500).unwrap_or(false)
    }
}

// The ring provider is the one reqwest already uses here; its newer replacement only adds
// post-quantum key exchange, which the measurements do not need.
#[allow(deprecated)]
pub fn tls_config() -> Arc<rustls::ClientConfig> {
    let roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    Arc::new(rustls::ClientConfig::builder_with_provider(provider).with_safe_default_protocol_versions().expect("TLS versions").with_root_certificates(roots).with_no_client_auth())
}

/// Whether a TCP connect of `tcp` ms followed by a TLS handshake of `tls` ms means the TCP
/// connection was answered locally.
pub fn looks_intercepted(tcp: u64, tls: u64) -> bool {
    tcp < 2 || tls > tcp * 6 + 60
}

fn ms(t: Instant) -> u64 {
    t.elapsed().as_millis() as u64
}

/// One HTTPS GET, timed stage by stage. Reads at most `max_body` bytes of the body.
pub async fn probe(host: &str, path: &str, max_body: u64) -> Probe {
    let mut p = Probe { host: host.into(), ..Default::default() };
    let t = Instant::now();
    let addr: SocketAddr = match tokio::time::timeout(TIMEOUT, tokio::net::lookup_host((host, 443))).await {
        Ok(Ok(mut a)) => match a.find(|x| x.is_ipv4()).or_else(|| None) {
            Some(x) => x,
            None => {
                p.failed_at = Some(Stage::Dns);
                p.error = Some("no IPv4 address".into());
                return p;
            }
        },
        Ok(Err(e)) => {
            p.failed_at = Some(Stage::Dns);
            p.error = Some(e.to_string());
            return p;
        }
        Err(_) => {
            p.failed_at = Some(Stage::Dns);
            p.error = Some("timed out".into());
            return p;
        }
    };
    p.dns_ms = Some(ms(t));
    p.ip = Some(addr.ip());
    let t = Instant::now();
    let tcp = match tokio::time::timeout(TIMEOUT, tokio::net::TcpStream::connect(addr)).await {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => {
            p.failed_at = Some(Stage::Tcp);
            p.error = Some(e.to_string());
            return p;
        }
        Err(_) => {
            p.failed_at = Some(Stage::Tcp);
            p.error = Some("timed out".into());
            return p;
        }
    };
    p.tcp_ms = Some(ms(t));
    p.intercepted = p.tcp_ms.unwrap_or(0) < 2 && !crate::route_eval::is_private(&addr.ip());
    let _ = tcp.set_nodelay(true);
    let t = Instant::now();
    let name = match rustls::pki_types::ServerName::try_from(host.to_string()) {
        Ok(n) => n,
        Err(_) => {
            p.failed_at = Some(Stage::Tls);
            p.error = Some("bad host name".into());
            return p;
        }
    };
    let mut tls = match tokio::time::timeout(TIMEOUT, tokio_rustls::TlsConnector::from(tls_config()).connect(name, tcp)).await {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => {
            p.failed_at = Some(Stage::Tls);
            p.error = Some(e.to_string());
            return p;
        }
        Err(_) => {
            p.failed_at = Some(Stage::Tls);
            p.error = Some("timed out".into());
            return p;
        }
    };
    p.tls_ms = Some(ms(t));
    // A handshake takes one or two round trips; far longer than the TCP connect allows means the
    // connection was accepted on this PC (a tunnel's own stack) and only the handshake crossed
    // the internet.
    if !p.intercepted && !crate::route_eval::is_private(&addr.ip()) {
        p.intercepted = looks_intercepted(p.tcp_ms.unwrap_or(0), p.tls_ms.unwrap_or(0));
    }
    let req = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: LoneShield\r\nAccept: */*\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n");
    let t = Instant::now();
    if let Err(e) = tls.write_all(req.as_bytes()).await {
        p.failed_at = Some(Stage::Http);
        p.error = Some(e.to_string());
        return p;
    }
    let mut buf = vec![0u8; 16 * 1024];
    let first = match tokio::time::timeout(TIMEOUT, tls.read(&mut buf)).await {
        Ok(Ok(n)) if n > 0 => n,
        Ok(Ok(_)) => {
            p.failed_at = Some(Stage::Http);
            p.error = Some("the server closed the connection without answering".into());
            return p;
        }
        Ok(Err(e)) => {
            p.failed_at = Some(Stage::Http);
            p.error = Some(e.to_string());
            return p;
        }
        Err(_) => {
            p.failed_at = Some(Stage::Http);
            p.error = Some("no answer in 8 s".into());
            return p;
        }
    };
    p.ttfb_ms = Some(ms(t));
    let head = String::from_utf8_lossy(&buf[..first.min(64)]).to_string();
    p.status = head.split_whitespace().nth(1).and_then(|s| s.parse().ok());
    if p.status.is_none() {
        p.failed_at = Some(Stage::Http);
        p.error = Some("not an HTTP answer".into());
        return p;
    }
    let mut got = first as u64;
    let body_start = Instant::now();
    while got < max_body && body_start.elapsed() < Duration::from_secs(10) {
        match tokio::time::timeout(Duration::from_secs(5), tls.read(&mut buf)).await {
            Ok(Ok(0)) | Err(_) | Ok(Err(_)) => break,
            Ok(Ok(n)) => got += n as u64,
        }
    }
    p.bytes = got;
    let secs = body_start.elapsed().as_secs_f64();
    if got > 150_000 && secs > 0.05 {
        p.rate = Some((got as f64 / secs) as u64);
    }
    p
}

/// Short HTTPS requests in a row to one host: how many failed, and the spread of their time to
/// the first byte. Full requests, not bare TCP connections, so a tunnel that accepts connections
/// locally cannot make a dead link look stable.
pub async fn stability(host: &'static str, path: &'static str, n: usize) -> (u32, u32, Option<u64>, Option<u64>) {
    let mut times = Vec::new();
    let mut failed = 0;
    for _ in 0..n {
        let p = probe(host, path, 4096).await;
        match (p.ok(), p.tls_ms, p.ttfb_ms) {
            (true, Some(a), Some(b)) => times.push(a + b),
            _ => failed += 1,
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    let median = {
        let mut s = times.clone();
        s.sort_unstable();
        s.get(s.len() / 2).copied()
    };
    let jitter = (times.len() >= 3).then(|| times.windows(2).map(|w| w[0].abs_diff(w[1])).sum::<u64>() / (times.len() as u64 - 1));
    (failed as u32, n as u32, median, jitter)
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum HealthStatus {
    Offline,
    Critical,
    Unstable,
    Degraded,
    Good,
    Excellent,
}

impl HealthStatus {
    pub fn label(self) -> &'static str {
        match self {
            HealthStatus::Offline => "Offline",
            HealthStatus::Critical => "Critical",
            HealthStatus::Unstable => "Unstable",
            HealthStatus::Degraded => "Degraded",
            HealthStatus::Good => "Good",
            HealthStatus::Excellent => "Excellent",
        }
    }
}

/// Conditions the check can establish.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Condition {
    NoInternet,
    LocalOnly,
    DomesticOnly,
    InternationalOnly,
    Partial,
    DnsFailure,
    TcpFailure,
    TlsFailure,
    HttpFailure,
    Unstable,
    HighLatency,
    PacketLoss,
    SlowTransfer,
}

impl Condition {
    pub fn label(self) -> &'static str {
        match self {
            Condition::NoInternet => "No internet connectivity",
            Condition::LocalOnly => "Local network only",
            Condition::DomesticOnly => "Domestic connectivity only",
            Condition::InternationalOnly => "International connectivity only",
            Condition::Partial => "Partial connectivity",
            Condition::DnsFailure => "DNS resolution failure",
            Condition::TcpFailure => "TCP connections fail",
            Condition::TlsFailure => "TLS handshakes fail",
            Condition::HttpFailure => "HTTP requests fail",
            Condition::Unstable => "Unstable connectivity",
            Condition::HighLatency => "High latency",
            Condition::PacketLoss => "Connection attempts lost",
            Condition::SlowTransfer => "Slow data transfer",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct RegionResult {
    pub probes: Vec<Probe>,
    pub stability: Option<(u32, u32, Option<u64>, Option<u64>)>,
}

impl RegionResult {
    pub fn ok_count(&self) -> usize {
        self.probes.iter().filter(|p| p.ok()).count()
    }

    fn median(&self, f: impl Fn(&Probe) -> Option<u64>) -> Option<u64> {
        let mut v: Vec<u64> = self.probes.iter().filter_map(&f).collect();
        v.sort_unstable();
        v.get(v.len() / 2).copied()
    }

    /// Time to reach the hosts: the TCP connect, or the TLS handshake when a local tunnel
    /// answers TCP itself.
    pub fn tcp_ms(&self) -> Option<u64> {
        self.median(|p| if p.intercepted { p.tls_ms } else { p.tcp_ms })
    }

    pub fn intercepted(&self) -> bool {
        self.probes.iter().any(|p| p.intercepted)
    }
    pub fn dns_ms(&self) -> Option<u64> {
        self.median(|p| p.dns_ms)
    }
    pub fn tls_ms(&self) -> Option<u64> {
        self.median(|p| p.tls_ms)
    }
    pub fn ttfb_ms(&self) -> Option<u64> {
        self.median(|p| p.ttfb_ms)
    }
    pub fn rate(&self) -> Option<u64> {
        self.probes.iter().filter_map(|p| p.rate).max()
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct HealthReport {
    pub ts: u64,
    pub full: bool,
    /// "through LoneShield" or "direct (LoneShield not connected)".
    pub path: String,
    pub adapter_up: Option<bool>,
    pub gateway: Option<(String, bool)>,
    pub domestic: RegionResult,
    pub international: RegionResult,
    pub conditions: Vec<Condition>,
    pub status: HealthStatus,
    pub diagnosis: String,
    #[serde(default)]
    pub net: Option<String>,
}

/// Turns measurements into conditions, a status and a diagnosis. Pure, so it is unit-tested.
pub fn classify(adapter_up: Option<bool>, gateway_ok: Option<bool>, d: &RegionResult, i: &RegionResult) -> (Vec<Condition>, HealthStatus, String) {
    let mut c = Vec::new();
    let all: Vec<&Probe> = d.probes.iter().chain(&i.probes).collect();
    let (d_ok, i_ok) = (d.ok_count(), i.ok_count());
    let (d_n, i_n) = (d.probes.len(), i.probes.len());
    if adapter_up == Some(false) {
        c.push(Condition::NoInternet);
        return (c, HealthStatus::Offline, "This PC has no working network connection.".into());
    }
    if d_ok == 0 && i_ok == 0 {
        let dns_fail = all.iter().all(|p| p.failed_at == Some(Stage::Dns));
        if dns_fail {
            c.push(Condition::DnsFailure);
            return (c, HealthStatus::Critical, "Names cannot be resolved, so no site opens by name. The network itself may still work.".into());
        }
        if gateway_ok == Some(true) {
            c.push(Condition::LocalOnly);
            c.push(Condition::NoInternet);
            return (c, HealthStatus::Offline, "Your router answers, but nothing on the internet does: the problem is beyond your local network.".into());
        }
        c.push(Condition::NoInternet);
        return (c, HealthStatus::Offline, "No test site could be reached.".into());
    }
    // Which layer fails most, among failures.
    let failed: Vec<&&Probe> = all.iter().filter(|p| !p.ok()).collect();
    for (stage, cond) in [(Stage::Dns, Condition::DnsFailure), (Stage::Tcp, Condition::TcpFailure), (Stage::Tls, Condition::TlsFailure), (Stage::Http, Condition::HttpFailure)] {
        let n = failed.iter().filter(|p| p.failed_at == Some(stage)).count();
        if n >= 2 {
            c.push(cond);
        }
    }
    let mut status = HealthStatus::Excellent;
    let mut why: Vec<String> = Vec::new();
    if d_ok > 0 && i_ok == 0 {
        c.push(Condition::DomesticOnly);
        status = HealthStatus::Critical;
        why.push("Domestic sites work but international ones do not".into());
    } else if i_ok > 0 && d_ok == 0 {
        c.push(Condition::InternationalOnly);
        status = HealthStatus::Critical;
        why.push("International sites work but domestic ones do not".into());
    } else if d_ok < d_n || i_ok < i_n {
        c.push(Condition::Partial);
        status = status.min(HealthStatus::Degraded);
        why.push(format!("{} of {} test sites failed", (d_n - d_ok) + (i_n - i_ok), d_n + i_n));
    }
    for (name, r) in [("domestic", d), ("international", i)] {
        if let Some((lost, n, _, jitter)) = r.stability {
            if n > 0 && lost * 5 >= n {
                c.push(Condition::PacketLoss);
                c.push(Condition::Unstable);
                status = status.min(HealthStatus::Unstable);
                why.push(format!("{lost} of {n} {name} test requests failed"));
            } else if jitter.map(|j| j > 250).unwrap_or(false) {
                c.push(Condition::Unstable);
                status = status.min(HealthStatus::Unstable);
                why.push(format!("{name} connection times vary a lot"));
            }
        }
    }
    // Limits for the time to reach a host (TCP, or the TLS handshake behind a local tunnel,
    // which takes about two round trips).
    let lat_limit = |r: Region, intercepted: bool| match (r, intercepted) {
        (Region::Domestic, false) => 150,
        (Region::Domestic, true) => 300,
        (Region::International, false) => 400,
        (Region::International, true) => 900,
    };
    for (name, r, region) in [("domestic", d, Region::Domestic), ("international", i, Region::International)] {
        if let Some(t) = r.tcp_ms() {
            if t > lat_limit(region, r.intercepted()) {
                c.push(Condition::HighLatency);
                status = status.min(HealthStatus::Degraded);
                why.push(format!("{name} latency is high ({t} ms to reach)"));
            }
        }
    }
    if let Some(rate) = i.rate() {
        if rate < 125_000 {
            c.push(Condition::SlowTransfer);
            status = status.min(HealthStatus::Degraded);
            why.push(format!("international transfer is slow ({:.1} Mbit/s)", rate as f64 * 8.0 / 1e6));
        }
    }
    if status == HealthStatus::Excellent {
        let (dl, il) = (if d.intercepted() { 120 } else { 60 }, if i.intercepted() { 500 } else { 200 });
        let slowish = d.tcp_ms().map(|t| t > dl).unwrap_or(false) || i.tcp_ms().map(|t| t > il).unwrap_or(false);
        if slowish {
            status = HealthStatus::Good;
        }
    }
    c.dedup();
    let diagnosis = if why.is_empty() {
        "Domestic and international sites load normally.".to_string()
    } else {
        let mut s = why.join("; ");
        if let Some(f) = s.get_mut(0..1) {
            f.make_ascii_uppercase();
        }
        s.push('.');
        if c.contains(&Condition::TlsFailure) && !c.contains(&Condition::TcpFailure) {
            s.push_str(" Connections open but secure handshakes fail, which points at interference with TLS rather than a dead link.");
        }
        s
    };
    (c, status, diagnosis)
}

/// Runs a check. `full` adds the network setup, a data transfer and the stability series; the
/// light check (used for monitoring) makes one small request per region.
pub async fn check(full: bool, connected: bool) -> HealthReport {
    let picks: Vec<&(Region, &str, &str)> = if full { ENDPOINTS.iter().collect() } else { vec![&ENDPOINTS[0], &ENDPOINTS[3]] };
    let mut set = tokio::task::JoinSet::new();
    for (region, host, path) in picks.into_iter().cloned() {
        set.spawn(async move { (region, probe(host, path, if full { 400_000 } else { 32_000 }).await) });
    }
    if full {
        set.spawn(async { (Region::International, probe("speed.cloudflare.com", "/__down?bytes=1500000", 1_500_000).await) });
    }
    let (mut d, mut i) = (RegionResult::default(), RegionResult::default());
    while let Some(Ok((region, p))) = set.join_next().await {
        match region {
            Region::Domestic => d.probes.push(p),
            Region::International => i.probes.push(p),
        }
    }
    let (mut adapter_up, mut gateway) = (None, None);
    if full {
        let pick = |r: &RegionResult, region: Region| ENDPOINTS.iter().find(|(rg, h, _)| *rg == region && r.probes.iter().any(|p| p.ok() && p.host == *h)).map(|(_, h, p)| (*h, *p));
        let (d_host, i_host) = (pick(&d, Region::Domestic), pick(&i, Region::International));
        let (ds, is) = tokio::join!(async { if let Some((h, p)) = d_host { Some(stability(h, p, 6).await) } else { None } }, async { if let Some((h, p)) = i_host { Some(stability(h, p, 6).await) } else { None } });
        d.stability = ds;
        i.stability = is;
        let env = tokio::task::spawn_blocking(crate::diagnostics::read_env).await.unwrap_or_default();
        if env.error.is_none() {
            adapter_up = Some(env.adapters.iter().any(|a| a.up && !a.name.eq_ignore_ascii_case("LoneShield")));
            gateway = env.gateway_ping.as_ref().map(|(h, s, _)| (h.clone(), s == "Success"));
        }
    }
    let (conditions, status, diagnosis) = classify(adapter_up, gateway.as_ref().map(|g| g.1), &d, &i);
    HealthReport { ts: now_ms(), full, path: if connected { "through LoneShield".into() } else { "direct (LoneShield not connected)".into() }, adapter_up, gateway, domestic: d, international: i, conditions, status, diagnosis, net: None }
}

/// A compact record kept for graphs and the timeline.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct HealthPoint {
    pub ts: u64,
    pub status: HealthStatus,
    pub domestic_ms: Option<u64>,
    pub international_ms: Option<u64>,
    pub dns_ms: Option<u64>,
    pub ok: u32,
    pub total: u32,
    #[serde(default)]
    pub net: Option<String>,
}

pub struct HealthStore {
    path: std::path::PathBuf,
    pub points: std::sync::Mutex<std::collections::VecDeque<HealthPoint>>,
    pub last: std::sync::Mutex<Option<HealthReport>>,
}

impl HealthStore {
    pub fn load(dir: &std::path::Path) -> HealthStore {
        let path = dir.join(HISTORY_FILE);
        let points = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        HealthStore { path, points: std::sync::Mutex::new(points), last: std::sync::Mutex::new(None) }
    }

    pub fn empty() -> HealthStore {
        HealthStore { path: std::path::PathBuf::new(), points: Default::default(), last: Default::default() }
    }

    pub fn record(&self, r: &HealthReport) {
        let p = HealthPoint {
            ts: r.ts,
            status: r.status,
            domestic_ms: r.domestic.tcp_ms(),
            international_ms: r.international.tcp_ms(),
            dns_ms: r.domestic.dns_ms().max(r.international.dns_ms()),
            ok: (r.domestic.ok_count() + r.international.ok_count()) as u32,
            total: (r.domestic.probes.len() + r.international.probes.len()) as u32,
            net: r.net.clone(),
        };
        let body = {
            let mut g = self.points.lock().unwrap();
            g.push_back(p);
            while g.len() > HISTORY_MAX {
                g.pop_front();
            }
            serde_json::to_vec(&*g)
        };
        *self.last.lock().unwrap() = Some(r.clone());
        if !self.path.as_os_str().is_empty() {
            if let Ok(b) = body {
                let _ = std::fs::write(&self.path, b);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(host: &str, tcp: u64) -> Probe {
        Probe { host: host.into(), dns_ms: Some(10), tcp_ms: Some(tcp), tls_ms: Some(30), ttfb_ms: Some(50), status: Some(200), ..Default::default() }
    }
    fn fail(host: &str, at: Stage) -> Probe {
        Probe { host: host.into(), failed_at: Some(at), error: Some("x".into()), ..Default::default() }
    }
    fn region(p: Vec<Probe>) -> RegionResult {
        RegionResult { probes: p, stability: None }
    }

    #[test]
    fn local_tunnels_are_recognised() {
        assert!(looks_intercepted(1, 44), "instant connect");
        assert!(looks_intercepted(21, 430), "handshake far longer than the connect allows");
        assert!(!looks_intercepted(20, 45), "a normal direct connection");
        assert!(!looks_intercepted(180, 370), "a distant server reached directly");
    }

    #[test]
    fn classification() {
        let (_, s, _) = classify(Some(true), Some(true), &region(vec![ok("a", 20), ok("b", 25)]), &region(vec![ok("c", 90), ok("d", 100)]));
        assert_eq!(s, HealthStatus::Excellent);
        let (c, s, _) = classify(Some(true), Some(true), &region(vec![ok("a", 20)]), &region(vec![fail("c", Stage::Tls), fail("d", Stage::Tls)]));
        assert_eq!(s, HealthStatus::Critical);
        assert!(c.contains(&Condition::DomesticOnly) && c.contains(&Condition::TlsFailure));
        let (c, s, _) = classify(Some(true), Some(true), &region(vec![fail("a", Stage::Dns)]), &region(vec![fail("c", Stage::Dns)]));
        assert_eq!((s, c[0]), (HealthStatus::Critical, Condition::DnsFailure));
        let (c, s, _) = classify(Some(true), Some(true), &region(vec![fail("a", Stage::Tcp)]), &region(vec![fail("c", Stage::Tcp)]));
        assert_eq!(s, HealthStatus::Offline);
        assert!(c.contains(&Condition::LocalOnly), "the router answers but nothing beyond");
        let (_, s, _) = classify(Some(false), None, &region(vec![]), &region(vec![]));
        assert_eq!(s, HealthStatus::Offline);
        let mut unstable = region(vec![ok("a", 20)]);
        unstable.stability = Some((3, 6, Some(30), Some(10)));
        let (c, s, _) = classify(Some(true), Some(true), &unstable, &region(vec![ok("c", 90)]));
        assert_eq!(s, HealthStatus::Unstable);
        assert!(c.contains(&Condition::PacketLoss));
        let (c, s, _) = classify(Some(true), Some(true), &region(vec![ok("a", 20)]), &region(vec![ok("c", 900), fail("d", Stage::Http)]));
        assert_eq!(s, HealthStatus::Degraded);
        assert!(c.contains(&Condition::HighLatency) && c.contains(&Condition::Partial));
    }
}
