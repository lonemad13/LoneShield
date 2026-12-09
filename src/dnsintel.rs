//! Smart DNS intelligence: resolvers you keep, their health (speed, reliability, IPv6, DoT and
//! DoH support), whether their answers are correct (not the filter's address, consistent with
//! the others), leak tests and cache control.
//!
//! "Reachable" and "correct" are kept apart: a resolver that answers quickly with the filter's
//! address is reachable but wrong.

use crate::model::now_ms;
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv4Addr};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Proto {
    #[default]
    Udp,
    Tls,
    Https,
}

impl Proto {
    pub fn label(self) -> &'static str {
        match self {
            Proto::Udp => "UDP",
            Proto::Tls => "DNS over TLS",
            Proto::Https => "DNS over HTTPS",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Resolver {
    pub id: String,
    pub name: String,
    /// An IP address; for DNS over HTTPS also a host name is accepted.
    pub address: String,
    #[serde(default)]
    pub proto: Proto,
    #[serde(default = "yes")]
    pub enabled: bool,
    /// Candidate for the direct resolver (Iranian sites).
    #[serde(default)]
    pub direct: bool,
    /// Candidate for the proxy resolver (everything else).
    #[serde(default)]
    pub proxy: bool,
}

fn yes() -> bool {
    true
}

pub fn defaults() -> Vec<Resolver> {
    let r = |id: &str, name: &str, addr: &str, proto, direct, proxy| Resolver { id: id.into(), name: name.into(), address: addr.into(), proto, enabled: true, direct, proxy };
    vec![
        r("tci", "TCI (Iran)", "217.218.155.155", Proto::Udp, true, false),
        r("shecan", "Shecan (Iran)", "178.22.122.100", Proto::Udp, true, false),
        r("electro", "Electro (Iran)", "78.157.42.100", Proto::Udp, true, false),
        r("cf", "Cloudflare", "1.1.1.1", Proto::Tls, false, true),
        r("google", "Google", "8.8.8.8", Proto::Tls, false, true),
        r("quad9", "Quad9", "9.9.9.9", Proto::Tls, false, true),
    ]
}

pub fn validate(r: &Resolver) -> Result<(), String> {
    if r.name.trim().is_empty() {
        return Err("Give the resolver a name".into());
    }
    match r.proto {
        Proto::Udp | Proto::Tls => {
            r.address.trim().parse::<IpAddr>().map_err(|_| "Use an IP address (resolvers that need a name to be found cannot be used without a resolver)".to_string())?;
        }
        Proto::Https => crate::model::validate_host(r.address.trim())?,
    }
    if (r.direct || r.proxy) && r.proto == Proto::Https {
        return Err("LoneShield's tunnel uses UDP or DNS over TLS; DNS over HTTPS resolvers can be tested but not used for routing".into());
    }
    if r.direct && r.proto == Proto::Tls {
        return Err("The direct resolver is plain UDP (as Iranian resolvers are); choose UDP".into());
    }
    Ok(())
}

fn query(name: &str, qtype: u16) -> (u16, Vec<u8>) {
    let id: u16 = rand::random();
    let mut q = id.to_be_bytes().to_vec();
    q.extend_from_slice(&[0x01, 0x00, 0, 1, 0, 0, 0, 0, 0, 0]);
    for l in name.split('.') {
        q.push(l.len() as u8);
        q.extend_from_slice(l.as_bytes());
    }
    q.push(0);
    q.extend_from_slice(&qtype.to_be_bytes());
    q.extend_from_slice(&[0, 1]);
    (id, q)
}

/// rcode, IPv4 answers, and whether any AAAA record came back.
fn answer(buf: &[u8], id: u16) -> Result<(u8, Vec<Ipv4Addr>, bool), String> {
    let (rcode, v4) = crate::diagnostics::parse_dns_answer(buf, id)?;
    // AAAA presence: look for type 28 records in the answer section (good enough for a flag).
    let aaaa = buf.windows(4).any(|w| w == [0, 28, 0, 1]) && buf.len() > 40;
    Ok((rcode, v4, aaaa))
}

/// One UDP exchange through a local SOCKS5 port (UDP ASSOCIATE), IPv4 destinations only.
async fn socks5_udp(port: u16, dest: std::net::SocketAddr, payload: &[u8], timeout: Duration) -> Result<Vec<u8>, String> {
    let IpAddr::V4(ip) = dest.ip() else { return Err("IPv6 resolvers are tested only without a tunnel".into()) };
    let mut ctl = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.map_err(|e| format!("test port: {e}"))?;
    ctl.write_all(&[5, 1, 0]).await.map_err(|e| e.to_string())?;
    let mut rep = [0u8; 2];
    ctl.read_exact(&mut rep).await.map_err(|e| e.to_string())?;
    ctl.write_all(&[5, 3, 0, 1, 0, 0, 0, 0, 0, 0]).await.map_err(|e| e.to_string())?;
    let mut head = [0u8; 10];
    tokio::time::timeout(timeout, ctl.read_exact(&mut head)).await.map_err(|_| "no UDP relay".to_string())?.map_err(|e| e.to_string())?;
    if rep != [5, 0] || head[1] != 0 {
        return Err("the test port refused UDP".into());
    }
    let relay = u16::from_be_bytes([head[8], head[9]]);
    let sock = tokio::net::UdpSocket::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
    let mut pkt = vec![0, 0, 0, 1];
    pkt.extend_from_slice(&ip.octets());
    pkt.extend_from_slice(&dest.port().to_be_bytes());
    pkt.extend_from_slice(payload);
    sock.send_to(&pkt, ("127.0.0.1", relay)).await.map_err(|e| e.to_string())?;
    let mut buf = [0u8; 1600];
    let (n, _) = tokio::time::timeout(timeout, sock.recv_from(&mut buf)).await.map_err(|_| "no answer".to_string())?.map_err(|e| e.to_string())?;
    let start = match buf.get(3) {
        Some(1) => 10,
        Some(4) => 22,
        Some(3) => 7 + buf[4] as usize,
        _ => return Err("unexpected relay answer".into()),
    };
    drop(ctl);
    buf.get(start..n).map(|b| b.to_vec()).ok_or_else(|| "short answer".to_string())
}

/// A TCP connection to `host:port` through a local HTTP port (CONNECT).
async fn http_connect(port: u16, host: &str, p: u16) -> Result<tokio::net::TcpStream, String> {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.map_err(|e| format!("test port: {e}"))?;
    s.write_all(format!("CONNECT {host}:{p} HTTP/1.1\r\nHost: {host}:{p}\r\n\r\n").as_bytes()).await.map_err(|e| e.to_string())?;
    let mut head = Vec::new();
    let mut b = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") && head.len() < 2048 {
        if s.read(&mut b).await.map_err(|e| e.to_string())? == 0 {
            return Err("closed".into());
        }
        head.push(b[0]);
    }
    if String::from_utf8_lossy(&head).split_whitespace().nth(1) != Some("200") {
        return Err(format!("port {p} did not answer"));
    }
    Ok(s)
}

/// Asks `r` one question, directly or (`via`) through a local core's mixed port, which keeps a
/// running tunnel from answering in the resolver's place.
async fn ask(r: &Resolver, name: &str, qtype: u16, via: Option<u16>) -> Result<(u8, Vec<Ipv4Addr>, bool), String> {
    let (id, q) = query(name, qtype);
    let timeout = Duration::from_secs(4);
    match r.proto {
        Proto::Udp => {
            let ip: IpAddr = r.address.trim().parse().map_err(|_| "bad address".to_string())?;
            if let Some(port) = via {
                let b = socks5_udp(port, (ip, 53).into(), &q, timeout).await?;
                return answer(&b, id);
            }
            let sock = tokio::net::UdpSocket::bind(if ip.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" }).await.map_err(|e| e.to_string())?;
            sock.send_to(&q, (ip, 53)).await.map_err(|e| e.to_string())?;
            let mut buf = [0u8; 1500];
            let (n, _) = tokio::time::timeout(timeout, sock.recv_from(&mut buf)).await.map_err(|_| "no answer".to_string())?.map_err(|e| e.to_string())?;
            answer(&buf[..n], id)
        }
        Proto::Tls => {
            let ip: IpAddr = r.address.trim().parse().map_err(|_| "bad address".to_string())?;
            let tcp = match via {
                Some(port) => tokio::time::timeout(timeout, http_connect(port, &ip.to_string(), 853)).await.map_err(|_| "port 853 did not answer".to_string())??,
                None => tokio::time::timeout(timeout, tokio::net::TcpStream::connect((ip, 853))).await.map_err(|_| "port 853 did not answer".to_string())?.map_err(|e| e.to_string())?,
            };
            let name_tls = rustls::pki_types::ServerName::IpAddress(ip.into());
            let mut tls = tokio::time::timeout(timeout, tokio_rustls::TlsConnector::from(crate::health::tls_config()).connect(name_tls, tcp)).await.map_err(|_| "TLS timed out".to_string())?.map_err(|e| format!("TLS failed: {e}"))?;
            let mut msg = (q.len() as u16).to_be_bytes().to_vec();
            msg.extend_from_slice(&q);
            tls.write_all(&msg).await.map_err(|e| e.to_string())?;
            let mut len = [0u8; 2];
            tokio::time::timeout(timeout, tls.read_exact(&mut len)).await.map_err(|_| "no answer".to_string())?.map_err(|e| e.to_string())?;
            let mut buf = vec![0u8; u16::from_be_bytes(len) as usize];
            tokio::time::timeout(timeout, tls.read_exact(&mut buf)).await.map_err(|_| "no answer".to_string())?.map_err(|e| e.to_string())?;
            answer(&buf, id)
        }
        Proto::Https => {
            let url = format!("https://{}/dns-query", r.address.trim());
            let mut client = reqwest::Client::builder().timeout(timeout);
            if let Some(port) = via {
                client = client.proxy(reqwest::Proxy::all(format!("http://127.0.0.1:{port}")).map_err(|e| e.to_string())?);
            }
            let resp = client
                .build()
                .map_err(|e| e.to_string())?
                .post(url)
                .header("content-type", "application/dns-message")
                .header("accept", "application/dns-message")
                .body(q)
                .send()
                .await
                .map_err(|e| e.without_url().to_string())?;
            if !resp.status().is_success() {
                return Err(format!("HTTP {}", resp.status().as_u16()));
            }
            let b = resp.bytes().await.map_err(|e| e.to_string())?;
            answer(&b, id)
        }
    }
}

/// The Iranian filter's answer to blocked names.
pub fn is_filter(ip: &Ipv4Addr) -> bool {
    ip.octets()[0..3] == [10, 10, 34]
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Health {
    pub id: String,
    pub ts: u64,
    pub asked: u32,
    pub answered: u32,
    pub median_ms: Option<u64>,
    /// Answers for a blocked foreign name were the filter's address.
    pub filtered: bool,
    /// Answered an Iranian name whose DNS only answers Iranian resolvers.
    pub iranian_ok: Option<bool>,
    pub ipv6: Option<bool>,
    pub answers: Vec<(String, Vec<String>)>,
    pub error: Option<String>,
    /// How it was asked: "direct" or "through <server>".
    #[serde(default)]
    pub path: String,
}

impl Health {
    pub fn reachable(&self) -> bool {
        self.answered > 0
    }
    pub fn reliability(&self) -> Option<f32> {
        (self.asked > 0).then(|| self.answered as f32 / self.asked as f32)
    }
}

const NAMES: [&str; 3] = ["www.google.com", "www.wikipedia.org", "ganj.irandoc.ac.ir"];

/// Tests one resolver: three names (one foreign and blocked, one foreign, one Iranian that
/// only Iranian resolvers can resolve) and an AAAA query. `via`: a direct core's local port.
pub async fn test(r: &Resolver, via: Option<u16>) -> Health {
    let mut h = Health { id: r.id.clone(), ts: now_ms(), ..Default::default() };
    let mut times = Vec::new();
    for name in NAMES {
        h.asked += 1;
        let t = Instant::now();
        match ask(r, name, 1, via).await {
            Ok((rcode, ips, _)) => {
                h.answered += 1;
                times.push(t.elapsed().as_millis() as u64);
                if name == "www.google.com" && ips.iter().any(is_filter) {
                    h.filtered = true;
                }
                if name.ends_with(".ir") {
                    h.iranian_ok = Some(rcode == 0 && !ips.is_empty());
                }
                h.answers.push((name.into(), ips.iter().map(|i| i.to_string()).collect()));
            }
            Err(e) => {
                if name.ends_with(".ir") {
                    h.iranian_ok = Some(false);
                }
                h.error = Some(e);
            }
        }
    }
    h.asked += 1;
    match ask(r, "www.google.com", 28, via).await {
        Ok((_, _, aaaa)) => {
            h.answered += 1;
            h.ipv6 = Some(aaaa);
        }
        Err(e) => h.error = Some(e),
    }
    times.sort_unstable();
    h.median_ms = times.get(times.len() / 2).copied();
    h
}

/// Resolvers whose answer for a name disagrees with what most others returned (by /16 network,
/// since CDNs give different addresses to different places).
pub fn inconsistent(results: &[Health]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for name in NAMES {
        let nets: Vec<(String, Option<String>)> = results
            .iter()
            .map(|h| (h.id.clone(), h.answers.iter().find(|(n, _)| n == name).and_then(|(_, ips)| ips.first()).and_then(|ip| ip.parse::<Ipv4Addr>().ok()).map(|ip| format!("{}.{}", ip.octets()[0], ip.octets()[1]))))
            .collect();
        let mut counts: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
        for (_, n) in &nets {
            if let Some(n) = n {
                *counts.entry(n.as_str()).or_default() += 1;
            }
        }
        if let Some((top, k)) = counts.iter().max_by_key(|(_, k)| **k).map(|(a, b)| (a.to_string(), *b)) {
            if k >= 2 {
                for (id, n) in &nets {
                    if let Some(n) = n {
                        if n != &top {
                            out.push((id.clone(), name.to_string()));
                        }
                    }
                }
            }
        }
    }
    out
}

/// Picks the best enabled candidate for a role from recent health, or `None`.
/// Keeps `current` unless it is failing or another is clearly better (30% faster), so the
/// choice does not flip on small differences.
pub fn choose(resolvers: &[Resolver], health: &[Health], direct: bool, current: Option<&str>) -> Option<String> {
    let fresh = |id: &str| health.iter().filter(|h| h.id == id && now_ms().saturating_sub(h.ts) < 6 * 3_600_000).max_by_key(|h| h.ts);
    let ok = |r: &&Resolver| {
        r.enabled && if direct { r.direct } else { r.proxy } && fresh(&r.id).map(|h| h.reliability().unwrap_or(0.0) >= 0.75 && !h.filtered || direct && h.reachable()).unwrap_or(false) && (!direct || fresh(&r.id).and_then(|h| h.iranian_ok).unwrap_or(false))
    };
    let mut cands: Vec<(&Resolver, u64)> = resolvers.iter().filter(ok).filter_map(|r| fresh(&r.id).and_then(|h| h.median_ms).map(|m| (r, m))).collect();
    cands.sort_by_key(|(_, m)| *m);
    let best = cands.first()?;
    if let Some(cur) = current {
        if let Some((_, m)) = cands.iter().find(|(r, _)| r.address == cur || r.id == cur) {
            if best.1 * 10 >= m * 7 {
                return Some(cands.iter().find(|(r, _)| r.address == cur || r.id == cur).map(|(r, _)| r.address.clone()).unwrap());
            }
        }
    }
    Some(best.0.address.clone())
}

/// The resolver the authoritative server of `whoami.akamai.net` saw: the address of whoever
/// actually queried the internet on this PC's behalf.
pub async fn whoami() -> Result<Vec<IpAddr>, String> {
    let r = tokio::time::timeout(Duration::from_secs(6), tokio::net::lookup_host(("whoami.akamai.net", 80))).await.map_err(|_| "no answer".to_string())?.map_err(|e| e.to_string())?;
    let v: Vec<IpAddr> = r.map(|a| a.ip()).collect();
    if v.is_empty() {
        Err("no answer".into())
    } else {
        Ok(v)
    }
}

/// Windows' DNS cache: how many entries.
pub fn windows_cache_count() -> Result<usize, String> {
    crate::system::run_ps("@(Get-DnsClientCache -ErrorAction SilentlyContinue).Count").and_then(|s| s.trim().parse().map_err(|_| "unexpected output".to_string()))
}

pub fn clear_windows_cache() -> Result<(), String> {
    crate::system::run_ps("Clear-DnsClientCache").map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(id: &str, ms: u64, ir: bool, filtered: bool, google: &str) -> Health {
        Health { id: id.into(), ts: now_ms(), asked: 4, answered: 4, median_ms: Some(ms), filtered, iranian_ok: Some(ir), ipv6: Some(true), answers: vec![("www.google.com".into(), vec![google.into()])], error: None, path: String::new() }
    }

    #[test]
    fn choice_respects_roles_correctness_and_hysteresis() {
        let rs = defaults();
        let health = vec![h("tci", 20, true, true, "10.10.34.35"), h("shecan", 15, true, false, "142.250.1.1"), h("electro", 60, false, false, "142.250.1.1"), h("cf", 40, false, false, "142.250.2.2"), h("google", 30, false, false, "142.250.3.3")];
        // Direct: must resolve Iranian names; the filter's answers do not disqualify it there.
        assert_eq!(choose(&rs, &health, true, None).as_deref(), Some("178.22.122.100"));
        // Current TCI is within 30%: kept.
        assert_eq!(choose(&rs, &health, true, Some("217.218.155.155")).as_deref(), Some("217.218.155.155"));
        // Proxy role: never a filtered one.
        assert_eq!(choose(&rs, &health, false, None).as_deref(), Some("8.8.8.8"));
        let inc = inconsistent(&health);
        assert!(inc.iter().any(|(id, _)| id == "tci"), "{inc:?}");
        assert!(validate(&Resolver { id: "x".into(), name: "x".into(), address: "dns.google".into(), proto: Proto::Udp, enabled: true, direct: true, proxy: false }).is_err());
    }
}
