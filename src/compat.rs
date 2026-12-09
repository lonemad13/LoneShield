//! UDP & application compatibility: can a program work through the current LoneShield setup?
//!
//! Each test goes the way that program's traffic would: the route is decided by the same
//! evaluator as the simulator (program + destination), then the test runs through a short-lived
//! core with exactly that outbound (a server, a group's current server, or the direct path).
//! TCP, TLS and DNS are tested with real connections; UDP with a STUN request relayed by the core
//! (SOCKS5 UDP ASSOCIATE), which shows whether the path carries UDP at all. Anything not tested
//! is reported as unverified, never as working.

use crate::features;
use crate::route_eval::Request;
use crate::AppCtx;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Tcp,
    Tls,
    Udp,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub kind: Kind,
    pub host: String,
    pub port: u16,
    /// What this test stands for ("voice", "store", "login").
    #[serde(default)]
    pub purpose: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TestProfile {
    pub id: String,
    pub name: String,
    /// Program names it applies to; the first is used for routing.
    pub programs: Vec<String>,
    pub targets: Vec<Target>,
    #[serde(default)]
    pub custom: bool,
}

fn t(kind: Kind, host: &str, port: u16, purpose: &str) -> Target {
    Target { kind, host: host.into(), port, purpose: purpose.into() }
}

pub fn builtin() -> Vec<TestProfile> {
    let p = |id: &str, name: &str, programs: &[&str], targets: Vec<Target>| TestProfile { id: id.into(), name: name.into(), programs: programs.iter().map(|s| s.to_string()).collect(), targets, custom: false };
    vec![
        p("browser", "Web browsers", &["chrome.exe", "msedge.exe", "firefox.exe"], vec![t(Kind::Tls, "www.google.com", 443, "web"), t(Kind::Tls, "www.youtube.com", 443, "video"), t(Kind::Tls, "www.digikala.com", 443, "Iranian site")]),
        p("discord", "Discord", &["discord.exe"], vec![t(Kind::Tls, "discord.com", 443, "app"), t(Kind::Tls, "gateway.discord.gg", 443, "messages"), t(Kind::Udp, "stun.l.google.com", 19302, "voice (UDP)")]),
        p("steam", "Steam", &["steam.exe"], vec![t(Kind::Tls, "store.steampowered.com", 443, "store"), t(Kind::Tls, "api.steampowered.com", 443, "login"), t(Kind::Udp, "stun.l.google.com", 19302, "game traffic (UDP)")]),
        p("minecraft", "Minecraft", &["javaw.exe", "minecraft.windows.exe"], vec![t(Kind::Tls, "sessionserver.mojang.com", 443, "login"), t(Kind::Tcp, "mc.hypixel.net", 25565, "game server")]),
        p("telegram", "Telegram", &["telegram.exe"], vec![t(Kind::Tcp, "149.154.167.51", 443, "data center"), t(Kind::Tls, "telegram.org", 443, "web")]),
        p("dev", "Development tools", &["code.exe", "git.exe", "node.exe", "python.exe"], vec![t(Kind::Tls, "github.com", 443, "code"), t(Kind::Tls, "registry.npmjs.org", 443, "npm"), t(Kind::Tls, "pypi.org", 443, "PyPI")]),
        p("calls", "Calls and meetings", &["zoom.exe", "teams.exe", "whatsapp.exe"], vec![t(Kind::Tls, "zoom.us", 443, "sign-in"), t(Kind::Udp, "stun.l.google.com", 19302, "audio and video (UDP)")]),
    ]
}

/// "host:port/kind" lines, e.g. "game.example.com:7777/udp".
pub fn parse_targets(text: &str) -> Result<Vec<Target>, String> {
    let mut out = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let (addr, kind) = line.rsplit_once('/').unwrap_or((line, "tls"));
        let kind = match kind.to_ascii_lowercase().as_str() {
            "tcp" => Kind::Tcp,
            "tls" => Kind::Tls,
            "udp" => Kind::Udp,
            k => return Err(format!("\"{k}\": use tcp, tls or udp")),
        };
        let (host, port) = addr.rsplit_once(':').ok_or_else(|| format!("\"{line}\": write host:port"))?;
        let port: u16 = port.parse().map_err(|_| format!("\"{line}\": the port is not a number"))?;
        crate::model::validate_host(host)?;
        if kind == Kind::Udp && port == 0 {
            return Err("UDP needs a port".into());
        }
        out.push(Target { kind, host: host.into(), port, purpose: String::new() });
    }
    if out.is_empty() {
        return Err("Add at least one target".into());
    }
    Ok(out)
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    FullyCompatible,
    PartiallyCompatible,
    IssuesDetected,
    Unverified,
    Failed,
}

impl Verdict {
    pub fn label(self) -> &'static str {
        match self {
            Verdict::FullyCompatible => "Fully compatible",
            Verdict::PartiallyCompatible => "Partially compatible",
            Verdict::IssuesDetected => "Compatibility issues detected",
            Verdict::Unverified => "Unverified",
            Verdict::Failed => "Connection failed",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TargetResult {
    pub target: Target,
    pub route: String,
    pub rule: String,
    pub dns_ms: Option<u64>,
    pub ok: bool,
    pub ms: Option<u64>,
    /// The stage that failed, in words.
    pub failed: Option<String>,
    /// Same result on a second attempt (only failures are retried).
    pub reproducible: Option<bool>,
    /// Proven end to end. A plain TCP test only shows the path accepted the connection: a proxy
    /// answers before it reaches the destination, so it is not counted as verified.
    #[serde(default)]
    pub verified: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub ts: u64,
    pub profile: String,
    pub program: String,
    pub results: Vec<TargetResult>,
    /// From live traffic this session: connections by protocol, and short connections that
    /// closed without receiving anything (often failures).
    pub seen_tcp: u32,
    pub seen_udp: u32,
    pub empty_closed: u32,
    pub verdict: Verdict,
    pub explanation: Vec<String>,
    pub untested: Vec<String>,
}

async fn http_connect(port: u16, host: &str, p: u16) -> Result<tokio::net::TcpStream, String> {
    let mut s = tokio::time::timeout(Duration::from_secs(8), tokio::net::TcpStream::connect(("127.0.0.1", port))).await.map_err(|_| "test port timed out".to_string())?.map_err(|e| e.to_string())?;
    s.write_all(format!("CONNECT {host}:{p} HTTP/1.1\r\nHost: {host}:{p}\r\n\r\n").as_bytes()).await.map_err(|e| e.to_string())?;
    let mut head = Vec::new();
    let mut b = [0u8; 1];
    tokio::time::timeout(Duration::from_secs(12), async {
        while !head.ends_with(b"\r\n\r\n") && head.len() < 2048 {
            if s.read(&mut b).await.map_err(|e| e.to_string())? == 0 {
                return Err("closed".to_string());
            }
            head.push(b[0]);
        }
        Ok(())
    })
    .await
    .map_err(|_| "the connection was not opened in time".to_string())??;
    if String::from_utf8_lossy(&head).split_whitespace().nth(1) != Some("200") {
        return Err("the destination could not be reached".into());
    }
    Ok(s)
}

async fn tcp_test(port: u16, target: &Target) -> Result<u64, String> {
    let t = Instant::now();
    let s = http_connect(port, &target.host, target.port).await.map_err(|e| format!("TCP: {e}"))?;
    if target.kind == Kind::Tls {
        let name = rustls::pki_types::ServerName::try_from(target.host.clone()).map_err(|_| "bad name".to_string())?;
        tokio::time::timeout(Duration::from_secs(10), tokio_rustls::TlsConnector::from(crate::health::tls_config()).connect(name, s)).await.map_err(|_| "TLS: timed out".to_string())?.map_err(|e| format!("TLS: {e}"))?;
    }
    Ok(t.elapsed().as_millis() as u64)
}

/// STUN Binding through SOCKS5 UDP ASSOCIATE: a reply proves UDP reaches the destination and
/// comes back on this path.
async fn udp_test(port: u16, target: &Target) -> Result<u64, String> {
    let mut ctl = tokio::time::timeout(Duration::from_secs(8), tokio::net::TcpStream::connect(("127.0.0.1", port))).await.map_err(|_| "test port timed out".to_string())?.map_err(|e| e.to_string())?;
    ctl.write_all(&[5, 1, 0]).await.map_err(|e| e.to_string())?;
    let mut rep = [0u8; 2];
    ctl.read_exact(&mut rep).await.map_err(|e| e.to_string())?;
    if rep != [5, 0] {
        return Err("UDP: the test port refused SOCKS5".into());
    }
    ctl.write_all(&[5, 3, 0, 1, 0, 0, 0, 0, 0, 0]).await.map_err(|e| e.to_string())?;
    let mut head = [0u8; 10];
    tokio::time::timeout(Duration::from_secs(5), ctl.read_exact(&mut head)).await.map_err(|_| "UDP: no answer to UDP ASSOCIATE".to_string())?.map_err(|e| e.to_string())?;
    if head[1] != 0 {
        return Err("UDP: the path does not offer UDP relaying".into());
    }
    let relay_port = u16::from_be_bytes([head[8], head[9]]);
    let sock = tokio::net::UdpSocket::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
    let txid: [u8; 12] = rand::random();
    let mut pkt = vec![0, 0, 0, 3, target.host.len() as u8];
    pkt.extend_from_slice(target.host.as_bytes());
    pkt.extend_from_slice(&target.port.to_be_bytes());
    pkt.extend_from_slice(&[0x00, 0x01, 0x00, 0x00, 0x21, 0x12, 0xA4, 0x42]);
    pkt.extend_from_slice(&txid);
    let t = Instant::now();
    let mut buf = [0u8; 1500];
    for _ in 0..3 {
        sock.send_to(&pkt, ("127.0.0.1", relay_port)).await.map_err(|e| e.to_string())?;
        if let Ok(Ok((n, _))) = tokio::time::timeout(Duration::from_secs(2), sock.recv_from(&mut buf)).await {
            let start = match buf.get(3) {
                Some(1) => 10,
                Some(4) => 22,
                Some(3) => 7 + buf[4] as usize,
                _ => continue,
            };
            if n >= start + 20 && buf[start..start + 2] == [0x01, 0x01] && buf[start + 8..start + 20] == txid {
                drop(ctl);
                return Ok(t.elapsed().as_millis() as u64);
            }
        }
    }
    Err("UDP: no reply (the server or its protocol may not carry UDP)".into())
}

async fn run_on(port: u16, target: &Target) -> Result<u64, String> {
    match target.kind {
        Kind::Udp => udp_test(port, target).await,
        _ => tcp_test(port, target).await,
    }
}

/// Runs a profile's tests for `program`.
pub async fn check(ctx: &Arc<AppCtx>, profile: &TestProfile, program: &str) -> Result<Report, String> {
    let settings = ctx.data.lock().unwrap().settings.clone();
    let bin = crate::tunnel::find_singbox(ctx, &settings).ok_or("sing-box.exe was not found")?;
    // Route of each target, from the same evaluator as the simulator.
    let mut plan: Vec<(Target, String, String, Option<String>)> = Vec::new();
    for tg in &profile.targets {
        let sim = features::simulate(ctx, Request { process: Some(program.into()), domain: Some(tg.host.clone()), port: tg.port, udp: tg.kind == Kind::Udp, ..Default::default() }, true).await?;
        // The server that carries it: a group uses its current (or default) member.
        let tag = sim.decision.outbound.clone();
        let trace = features::engine(ctx)?.trace;
        let member = trace.groups.iter().find(|g| g.tag == tag).map(|g| ctx.groups.active_of(&g.tag).unwrap_or_else(|| g.default.clone())).unwrap_or(tag.clone());
        let server = if member == crate::singbox_config::DIRECT_TAG { None } else { trace.servers.get(&member).cloned() };
        plan.push((tg.clone(), sim.outbound.clone(), sim.rule.clone(), server));
    }
    // One test core per distinct path.
    let mut by_path: HashMap<Option<String>, Vec<usize>> = HashMap::new();
    for (i, (_, _, _, s)) in plan.iter().enumerate() {
        by_path.entry(s.clone()).or_default().push(i);
    }
    let mut results: Vec<Option<TargetResult>> = vec![None; plan.len()];
    for (server, idxs) in by_path {
        let targets: Vec<Target> = idxs.iter().map(|i| plan[*i].0.clone()).collect();
        let work = |port: u16| {
            let targets = targets.clone();
            async move {
                let mut out = Vec::new();
                for tg in targets {
                    let first = run_on(port, &tg).await;
                    let reproducible = match &first {
                        Err(_) => Some(run_on(port, &tg).await.is_err()),
                        Ok(_) => None,
                    };
                    out.push((first, reproducible));
                }
                Ok(out)
            }
        };
        let outcome = match &server {
            None => crate::tunnel::with_direct_core(&bin, &ctx.dirs.runtime, move |port, _, _| work(port)).await,
            Some(id) => {
                let p = ctx.data.lock().unwrap().profiles.iter().find(|p| &p.id == id).cloned().ok_or("The server was removed")?;
                crate::tunnel::with_test_core(&p, &bin, &ctx.dirs.runtime, true, move |_, _, inbound| work(inbound.unwrap_or(0))).await
            }
        };
        match outcome {
            Ok(list) => {
                for (k, (r, rep)) in idxs.iter().zip(list) {
                    let (tg, route, rule, _) = &plan[*k];
                    let dns = if tg.host.parse::<std::net::IpAddr>().is_ok() { None } else {
                        let t0 = Instant::now();
                        matches!(tokio::time::timeout(Duration::from_secs(5), tokio::net::lookup_host((tg.host.as_str(), tg.port))).await, Ok(Ok(_))).then(|| t0.elapsed().as_millis() as u64)
                    };
                    results[*k] = Some(TargetResult { target: tg.clone(), route: route.clone(), rule: rule.clone(), dns_ms: dns, ok: r.is_ok(), ms: r.as_ref().ok().copied(), failed: r.err(), reproducible: rep, verified: tg.kind != Kind::Tcp });
                }
            }
            Err(e) => {
                for k in &idxs {
                    let (tg, route, rule, _) = &plan[*k];
                    results[*k] = Some(TargetResult { target: tg.clone(), route: route.clone(), rule: rule.clone(), dns_ms: None, ok: false, ms: None, failed: Some(format!("The test path could not start: {e}")), reproducible: None, verified: false });
                }
            }
        }
    }
    let results: Vec<TargetResult> = results.into_iter().flatten().collect();
    // What live traffic of this program showed this session.
    let (mut tcp, mut udp, mut empty) = (0, 0, 0);
    {
        let open = ctx.tunnel.conns.lock().unwrap().clone();
        let closed = ctx.tunnel.closed.lock().unwrap().clone();
        for c in open.iter().chain(closed.iter()).filter(|c| profile.programs.iter().any(|p| p.eq_ignore_ascii_case(&c.app)) || c.app.eq_ignore_ascii_case(program)) {
            match c.network.as_str() {
                "udp" => udp += 1,
                _ => tcp += 1,
            }
            if c.closed.map(|t| t.saturating_sub(c.start) < 3000).unwrap_or(false) && c.down == 0 {
                empty += 1;
            }
        }
    }
    let ok = results.iter().filter(|r| r.ok).count();
    let unverified: Vec<&TargetResult> = results.iter().filter(|r| r.ok && !r.verified).collect();
    let mut explanation = Vec::new();
    for r in results.iter().filter(|r| !r.ok) {
        let what = r.failed.clone().unwrap_or_default();
        explanation.push(format!(
            "{} {}:{} ({}) via {}: {what}{}",
            match r.target.kind {
                Kind::Tcp => "TCP to",
                Kind::Tls => "TLS to",
                Kind::Udp => "UDP to",
            },
            r.target.host,
            r.target.port,
            if r.target.purpose.is_empty() { "custom" } else { &r.target.purpose },
            r.route,
            match r.reproducible {
                Some(true) => "; failed again on a second try",
                Some(false) => "; worked on a second try, so it is intermittent",
                None => "",
            }
        ));
        if r.target.kind == Kind::Udp && r.route != "Direct" {
            explanation.push("UDP through this server failed while TCP may work: the server or its protocol may not relay UDP. Voice, video calls and many games need it. Try another server, or send this program Direct if it is not blocked.".into());
        }
        if r.dns_ms.is_none() && r.target.host.parse::<std::net::IpAddr>().is_err() {
            explanation.push(format!("{} also did not resolve: this may be a DNS problem rather than a blocked connection. Run the DNS checks to compare.", r.target.host));
        }
    }
    if empty >= 3 {
        explanation.push(format!("{empty} of this program's connections this session closed within 3 seconds without receiving data. That often means they were refused or blocked, but it can also be normal for this program; it is shown as a correlation only."));
    }
    let mut untested = vec!["IPv6 (LoneShield's tunnel carries IPv4 only)".to_string()];
    if !profile.targets.iter().any(|t| t.kind == Kind::Udp) {
        untested.push("UDP".into());
    }
    if profile.programs.iter().any(|p| p.contains("chrome") || p.contains("edge")) {
        untested.push("QUIC (HTTP/3 over UDP)".into());
    }
    for r in &unverified {
        untested.push(format!("{}:{} — the TCP connection opened, but the destination itself could not be confirmed (a proxy accepts connections before reaching it)", r.target.host, r.target.port));
    }
    let verdict = if results.is_empty() {
        Verdict::Unverified
    } else if ok == results.len() {
        if empty >= 3 {
            Verdict::IssuesDetected
        } else if unverified.len() == results.len() {
            Verdict::Unverified
        } else if !unverified.is_empty() {
            Verdict::PartiallyCompatible
        } else {
            Verdict::FullyCompatible
        }
    } else if ok == 0 {
        Verdict::Failed
    } else {
        Verdict::PartiallyCompatible
    };
    Ok(Report { ts: crate::model::now_ms(), profile: profile.name.clone(), program: program.into(), results, seen_tcp: tcp, seen_udp: udp, empty_closed: empty, verdict, explanation, untested })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_parse() {
        let v = parse_targets("game.example.com:7777/udp\nexample.org:443").unwrap();
        assert_eq!(v[0].kind, Kind::Udp);
        assert_eq!(v[1].kind, Kind::Tls);
        assert!(parse_targets("x/udp").is_err());
        assert!(parse_targets("a.com:443/quic").is_err());
        assert!(builtin().iter().all(|p| !p.targets.is_empty() && !p.programs.is_empty()));
    }
}
