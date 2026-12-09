//! Network Diagnostics: real tests of the network, DNS, the proxy core and server, the TUN
//! adapter, routing and IPv4/IPv6, each with a status, timing, technical details and a plain
//! explanation. Tests do not change anything and never interrupt a running tunnel.
//!
//! Windows facts (adapters, addresses, routes, DNS servers) come from one PowerShell call, as in
//! the rest of LoneShield, because `netsh`/`ipconfig` output is localised.

use crate::model::{now_ms, Mode};
use crate::singbox_config::{IPV6_SUPPORTED, TUN_NAME};
use crate::AppCtx;
use serde::Serialize;
use serde_json::Value;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Passed,
    Warning,
    Failed,
    NotApplicable,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Status::Passed => "Passed",
            Status::Warning => "Warning",
            Status::Failed => "Failed",
            Status::NotApplicable => "Not applicable",
        }
    }
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Connectivity,
    Dns,
    Proxy,
    Tun,
    Routing,
    Ip,
}

impl Category {
    pub const ALL: [Category; 6] = [Category::Connectivity, Category::Dns, Category::Proxy, Category::Tun, Category::Routing, Category::Ip];

    pub fn label(self) -> &'static str {
        match self {
            Category::Connectivity => "Network connectivity",
            Category::Dns => "DNS",
            Category::Proxy => "Proxy",
            Category::Tun => "TUN adapter",
            Category::Routing => "Routing",
            Category::Ip => "IPv4 / IPv6",
        }
    }
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CheckResult {
    pub id: &'static str,
    pub category: Category,
    pub name: &'static str,
    pub status: Status,
    /// One line: what was found.
    pub result: String,
    /// What it means for the user, in plain words.
    pub explanation: String,
    /// Technical details for advanced users.
    pub detail: String,
    pub duration_ms: Option<u64>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub started_at: u64,
    pub finished_at: u64,
    pub tunnel_state: String,
    pub mode: Mode,
    pub checks: Vec<CheckResult>,
}

impl Report {
    pub fn get(&self, id: &str) -> Option<&CheckResult> {
        self.checks.iter().find(|c| c.id == id)
    }

    pub fn count(&self, status: Status) -> usize {
        self.checks.iter().filter(|c| c.status == status).count()
    }
}

/// Progress of a running scan, read by the UI.
#[derive(Default)]
pub struct Progress {
    pub total: AtomicUsize,
    pub done: AtomicUsize,
    pub current: Mutex<String>,
}

impl Progress {
    fn step(&self, name: &str) {
        *self.current.lock().unwrap() = name.to_string();
    }

    fn finished(&self) {
        self.done.fetch_add(1, Ordering::SeqCst);
    }
}

/// Every check id, in run order.
pub const ALL_CHECKS: [&str; 27] = [
    "net.adapter",
    "net.gateway",
    "net.internet",
    "net.https",
    "net.iran",
    "dns.config",
    "dns.system",
    "dns.direct",
    "dns.proxy",
    "proxy.core",
    "proxy.server",
    "proxy.reach",
    "proxy.relay",
    "proxy.session",
    "proxy.interruptions",
    "tun.admin",
    "tun.adapter",
    "tun.routes",
    "tun.conflicts",
    "tun.killswitch",
    "route.dataset",
    "route.rules",
    "route.conflicts",
    "route.live",
    "ip.v4",
    "ip.v6",
    "ip.v6leak",
];

struct Run<'a> {
    only: Option<&'a [&'a str]>,
    out: Vec<CheckResult>,
    progress: Arc<Progress>,
}

impl Run<'_> {
    fn wants(&self, id: &str) -> bool {
        self.only.map(|o| o.contains(&id)).unwrap_or(true)
    }

    fn push(&mut self, c: CheckResult) {
        self.out.push(c);
        self.progress.finished();
    }
}

fn check(id: &'static str, category: Category, name: &'static str, status: Status, result: impl Into<String>, explanation: impl Into<String>, detail: impl Into<String>, duration_ms: Option<u64>) -> CheckResult {
    CheckResult { id, category, name, status, result: result.into(), explanation: explanation.into(), detail: detail.into(), duration_ms }
}

fn na(id: &'static str, category: Category, name: &'static str, why: &str) -> CheckResult {
    check(id, category, name, Status::NotApplicable, why, why, "", None)
}

fn ms(t: Instant) -> u64 {
    t.elapsed().as_millis() as u64
}

// ------------------------------------------------------------------ Windows network facts

#[derive(Clone, Debug, Default)]
pub struct Adapter {
    pub name: String,
    pub description: String,
    pub up: bool,
    pub index: i64,
    pub hardware: bool,
}

#[derive(Clone, Debug)]
pub struct Address {
    pub ip: IpAddr,
    pub alias: String,
    pub index: i64,
    pub preferred: bool,
}

#[derive(Clone, Debug, Default)]
pub struct NetEnv {
    pub adapters: Vec<Adapter>,
    pub addresses: Vec<Address>,
    /// (prefix, next hop, interface alias, metric)
    pub default_routes: Vec<(String, String, String, i64)>,
    /// (interface alias, servers)
    pub dns: Vec<(String, Vec<String>)>,
    pub tun_routes: i64,
    /// Gateway, ping status, round trip in ms.
    pub gateway_ping: Option<(String, String, i64)>,
    pub error: Option<String>,
}

const ENV_SCRIPT: &str = r#"$ErrorActionPreference='SilentlyContinue';
$a = @(Get-NetAdapter | ForEach-Object { [pscustomobject]@{ Name=[string]$_.Name; Desc=[string]$_.InterfaceDescription; Status=[string]$_.Status; Index=[int]$_.ifIndex; Hardware=[bool]$_.HardwareInterface } });
$ip = @(Get-NetIPAddress | ForEach-Object { [pscustomobject]@{ Ip=[string]$_.IPAddress; Alias=[string]$_.InterfaceAlias; Index=[int]$_.InterfaceIndex; State=[string]$_.AddressState } });
$r = @(Get-NetRoute -DestinationPrefix '0.0.0.0/0','::/0' | ForEach-Object { [pscustomobject]@{ Prefix=[string]$_.DestinationPrefix; Hop=[string]$_.NextHop; Alias=[string]$_.InterfaceAlias; Metric=[int]($_.RouteMetric + $_.InterfaceMetric) } });
$d = @(Get-DnsClientServerAddress | Where-Object { $_.ServerAddresses.Count -gt 0 } | ForEach-Object { [pscustomobject]@{ Alias=[string]$_.InterfaceAlias; Servers=@($_.ServerAddresses | ForEach-Object { [string]$_ }) } });
$t = @(Get-NetRoute -InterfaceAlias 'LoneShield').Count;
$gw = $r | Where-Object { $_.Prefix -eq '0.0.0.0/0' -and $_.Alias -ne 'LoneShield' -and $_.Hop -ne '0.0.0.0' } | Sort-Object Metric | Select-Object -First 1;
$ping = $null;
if ($gw) { try { $res = (New-Object System.Net.NetworkInformation.Ping).Send($gw.Hop, 1000); $ping = [pscustomobject]@{ Hop=$gw.Hop; Status=[string]$res.Status; Rtt=[int]$res.RoundtripTime } } catch { $ping = [pscustomobject]@{ Hop=$gw.Hop; Status='Error'; Rtt=0 } } };
[pscustomobject]@{ adapters=$a; addresses=$ip; routes=$r; dns=$d; tunRoutes=$t; ping=$ping } | ConvertTo-Json -Depth 4 -Compress"#;

fn as_list(v: Option<&Value>) -> Vec<Value> {
    match v {
        Some(Value::Array(a)) => a.clone(),
        Some(Value::Null) | None => Vec::new(),
        Some(other) => vec![other.clone()],
    }
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string()
}

fn i(v: &Value, k: &str) -> i64 {
    v.get(k).and_then(|x| x.as_i64()).unwrap_or(0)
}

pub fn parse_env(json: &str) -> Result<NetEnv, String> {
    let v: Value = serde_json::from_str(json).map_err(|_| "Unexpected output from Windows".to_string())?;
    let mut env = NetEnv::default();
    for a in as_list(v.get("adapters")) {
        env.adapters.push(Adapter {
            name: s(&a, "Name"),
            description: s(&a, "Desc"),
            up: s(&a, "Status") == "Up",
            index: i(&a, "Index"),
            hardware: a.get("Hardware").and_then(|x| x.as_bool()).unwrap_or(false),
        });
    }
    for a in as_list(v.get("addresses")) {
        let raw = s(&a, "Ip");
        // Link-local IPv6 comes with a zone ("fe80::1%12").
        let ip = raw.split('%').next().unwrap_or("").parse::<IpAddr>();
        if let Ok(ip) = ip {
            env.addresses.push(Address { ip, alias: s(&a, "Alias"), index: i(&a, "Index"), preferred: s(&a, "State") == "Preferred" });
        }
    }
    for r in as_list(v.get("routes")) {
        env.default_routes.push((s(&r, "Prefix"), s(&r, "Hop"), s(&r, "Alias"), i(&r, "Metric")));
    }
    for d in as_list(v.get("dns")) {
        let servers = as_list(d.get("Servers")).iter().filter_map(|x| x.as_str().map(str::to_string)).collect();
        env.dns.push((s(&d, "Alias"), servers));
    }
    env.tun_routes = v.get("tunRoutes").and_then(|x| x.as_i64()).unwrap_or(0);
    if let Some(p) = v.get("ping").filter(|p| !p.is_null()) {
        env.gateway_ping = Some((s(p, "Hop"), s(p, "Status"), i(p, "Rtt")));
    }
    Ok(env)
}

pub fn read_env() -> NetEnv {
    match crate::system::run_ps(ENV_SCRIPT).and_then(|j| parse_env(&j)) {
        Ok(env) => env,
        Err(e) => NetEnv { error: Some(e), ..Default::default() },
    }
}

/// Adapters that belong to other VPNs or tunnels.
fn is_vpn_like(a: &Adapter) -> bool {
    let d = format!("{} {}", a.name, a.description).to_ascii_lowercase();
    ["tap-windows", "wireguard", "wintun", "openvpn", "tunnel", "vpn", "anyconnect", "fortinet", "zerotier", "tailscale", "nordlynx", "proton", "outline", "v2ray", "clash", "hiddify", "sing-tun"]
        .iter()
        .any(|k| d.contains(k))
}

fn is_loneshield(alias: &str) -> bool {
    alias.eq_ignore_ascii_case(TUN_NAME)
}

fn physical_v4(env: &NetEnv) -> Vec<&Address> {
    env.addresses
        .iter()
        .filter(|a| !is_loneshield(&a.alias) && !a.alias.to_ascii_lowercase().contains("loopback"))
        .filter(|a| matches!(a.ip, IpAddr::V4(v4) if !v4.is_loopback()))
        .collect()
}

fn is_global_v6(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V6(v6) => {
            let first = v6.segments()[0];
            (0x2000..=0x3fff).contains(&first)
        }
        _ => false,
    }
}

/// "192.168.1.x": the network part only, for reports.
pub fn mask_ip(ip: &IpAddr) -> String {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            format!("{}.{}.{}.x", o[0], o[1], o[2])
        }
        IpAddr::V6(v6) => {
            let s = v6.segments();
            format!("{:x}:{:x}:{:x}::…", s[0], s[1], s[2])
        }
    }
}

// ------------------------------------------------------------------ DNS over UDP

fn dns_query(name: &str, id: u16) -> Vec<u8> {
    let mut q = Vec::with_capacity(32 + name.len());
    q.extend_from_slice(&id.to_be_bytes());
    q.extend_from_slice(&[0x01, 0x00, 0, 1, 0, 0, 0, 0, 0, 0]);
    for label in name.trim_end_matches('.').split('.') {
        q.push(label.len() as u8);
        q.extend_from_slice(label.as_bytes());
    }
    q.extend_from_slice(&[0, 0, 1, 0, 1]);
    q
}

fn skip_name(buf: &[u8], mut at: usize) -> Option<usize> {
    loop {
        let len = *buf.get(at)? as usize;
        if len & 0xC0 == 0xC0 {
            return Some(at + 2);
        }
        if len == 0 {
            return Some(at + 1);
        }
        at += 1 + len;
    }
}

/// The response code and the IPv4 answers of a DNS response.
pub fn parse_dns_answer(buf: &[u8], id: u16) -> Result<(u8, Vec<Ipv4Addr>), String> {
    if buf.len() < 12 || u16::from_be_bytes([buf[0], buf[1]]) != id {
        return Err("malformed answer".into());
    }
    let rcode = buf[3] & 0x0F;
    let qd = u16::from_be_bytes([buf[4], buf[5]]) as usize;
    let an = u16::from_be_bytes([buf[6], buf[7]]) as usize;
    let mut at = 12;
    for _ in 0..qd {
        at = skip_name(buf, at).ok_or("malformed question")? + 4;
    }
    let mut ips = Vec::new();
    for _ in 0..an {
        at = skip_name(buf, at).ok_or("malformed answer")?;
        let head = buf.get(at..at + 10).ok_or("short answer")?;
        let kind = u16::from_be_bytes([head[0], head[1]]);
        let len = u16::from_be_bytes([head[8], head[9]]) as usize;
        at += 10;
        let data = buf.get(at..at + len).ok_or("short answer")?;
        if kind == 1 && len == 4 {
            ips.push(Ipv4Addr::new(data[0], data[1], data[2], data[3]));
        }
        at += len;
    }
    Ok((rcode, ips))
}

/// A raw DNS A query to `server` (used by the route simulator).
pub async fn udp_dns_pub(server: IpAddr, name: &str) -> Result<(u8, Vec<Ipv4Addr>), String> {
    udp_dns(server, name).await
}

async fn udp_dns(server: IpAddr, name: &str) -> Result<(u8, Vec<Ipv4Addr>), String> {
    let bind: SocketAddr = if server.is_ipv4() { "0.0.0.0:0".parse().unwrap() } else { "[::]:0".parse().unwrap() };
    let sock = tokio::net::UdpSocket::bind(bind).await.map_err(|e| e.to_string())?;
    let id: u16 = rand::random();
    sock.send_to(&dns_query(name, id), (server, 53)).await.map_err(|e| e.to_string())?;
    let mut buf = [0u8; 1500];
    let (n, _) = tokio::time::timeout(Duration::from_secs(3), sock.recv_from(&mut buf))
        .await
        .map_err(|_| "no answer within 3 seconds".to_string())?
        .map_err(|e| e.to_string())?;
    parse_dns_answer(&buf[..n], id)
}

/// The Iranian filter answers blocked names with 10.10.34.x.
fn is_filter_answer(ip: &IpAddr) -> bool {
    matches!(ip, IpAddr::V4(v4) if v4.octets()[0..3] == [10, 10, 34])
}

async fn resolves(name: &str) -> bool {
    match tokio::time::timeout(Duration::from_secs(6), tokio::net::lookup_host((name, 443))).await {
        Ok(Ok(mut addrs)) => addrs.next().is_some(),
        _ => false,
    }
}

async fn tcp_ping(addr: (IpAddr, u16)) -> Result<u64, String> {
    let t = Instant::now();
    tokio::time::timeout(Duration::from_secs(5), tokio::net::TcpStream::connect(addr))
        .await
        .map_err(|_| "timed out after 5 s".to_string())?
        .map_err(|e| e.to_string())?;
    Ok(ms(t))
}

async fn https_get(ctx: &AppCtx, url: &str) -> Result<(u16, u64), String> {
    let t = Instant::now();
    let r = ctx
        .http
        .get(url)
        .timeout(Duration::from_secs(10))
        .send()
        .await
        .map_err(|e| {
            if e.is_timeout() {
                "timed out after 10 s".to_string()
            } else if e.is_connect() {
                "could not connect".to_string()
            } else {
                e.without_url().to_string()
            }
        })?;
    Ok((r.status().as_u16(), ms(t)))
}

// ------------------------------------------------------------------ the scan

/// Runs every check, or only those in `only`. Never changes anything.
pub async fn run(ctx: &Arc<AppCtx>, only: Option<&[&str]>, progress: Arc<Progress>) -> Report {
    let started_at = now_ms();
    let wanted = ALL_CHECKS.iter().filter(|id| only.map(|o| o.contains(id)).unwrap_or(true)).count();
    progress.total.store(wanted, Ordering::SeqCst);
    progress.done.store(0, Ordering::SeqCst);
    let tunnel = ctx.tunnel.snapshot();
    let (settings, rules, active, profiles, subscriptions) = {
        let d = ctx.data.lock().unwrap();
        let active = d.active_profile_id.as_ref().and_then(|id| d.profiles.iter().find(|p| &p.id == id)).cloned();
        (d.settings.clone(), d.rules.clone(), active, d.profiles.clone(), d.subscriptions.clone())
    };
    let _ = (&profiles, &subscriptions);
    let connected = tunnel.state == "connected";
    let mode = if connected { tunnel.mode.unwrap_or(settings.mode) } else { settings.mode };
    let tun_up = connected && mode.uses_tun();
    let mut run = Run { only, out: Vec::new(), progress: progress.clone() };

    progress.step("Reading the network setup");
    let env = tokio::task::spawn_blocking(read_env).await.unwrap_or_default();
    let phys_adapters: Vec<&Adapter> = env.adapters.iter().filter(|a| a.up && !is_loneshield(&a.name) && !is_vpn_like(a)).collect();
    let v4 = physical_v4(&env);
    let via = if tun_up { " (through LoneShield)" } else { "" };

    // -------------------------------------------------- connectivity
    use Category::*;
    if run.wants("net.adapter") {
        let c = if let Some(e) = &env.error {
            check("net.adapter", Connectivity, "Network adapter", Status::Warning, "Could not read the network adapters", "Windows did not report its network setup, so some tests below have less to go on.", e.clone(), None)
        } else if phys_adapters.is_empty() {
            check("net.adapter", Connectivity, "Network adapter", Status::Failed, "No network adapter is connected", "This PC is not connected to a network (Wi-Fi or cable). Nothing can reach the internet until it is.", "No adapter with status Up besides tunnels", None)
        } else {
            let names: Vec<String> = phys_adapters.iter().map(|a| format!("{} ({})", a.name, a.description)).collect();
            check("net.adapter", Connectivity, "Network adapter", Status::Passed, format!("{} connected", phys_adapters.len()), "Your network adapter is connected.", names.join("; "), None)
        };
        run.push(c);
    }
    if run.wants("net.gateway") {
        let c = match &env.gateway_ping {
            Some((hop, status, rtt)) if status == "Success" => check("net.gateway", Connectivity, "Local network (router)", Status::Passed, format!("Router answered in {rtt} ms"), "Your router is reachable.", format!("Default gateway {hop}"), Some(*rtt as u64)),
            Some((hop, status, _)) => check("net.gateway", Connectivity, "Local network (router)", Status::Warning, "Router did not answer a ping", "Many routers ignore pings, so this alone is not a problem. If the internet tests below also fail, check the router.", format!("Default gateway {hop}: {status}"), None),
            None if env.error.is_some() => na("net.gateway", Connectivity, "Local network (router)", "The network setup could not be read"),
            None => check("net.gateway", Connectivity, "Local network (router)", Status::Failed, "No default gateway", "Windows has no route to the internet: the network gives this PC no router.", "No 0.0.0.0/0 route outside LoneShield", None),
        };
        run.push(c);
    }
    if run.wants("net.internet") {
        progress.step("Reaching the internet");
        let a = tcp_ping((IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1)), 443)).await;
        let b = tcp_ping((IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8)), 443)).await;
        let detail = format!("TCP 1.1.1.1:443 {}; TCP 8.8.8.8:443 {}{via}", fmt_ms(&a), fmt_ms(&b));
        let c = match (a, b) {
            (Ok(x), Ok(y)) => check("net.internet", Connectivity, "External connectivity", Status::Passed, format!("Reached in {} ms{via}", x.min(y)), "The internet is reachable.", detail, Some(x.min(y))),
            (Ok(x), Err(_)) | (Err(_), Ok(x)) => check("net.internet", Connectivity, "External connectivity", Status::Warning, format!("One of two hosts reached{via}"), "The internet is reachable, but one well-known host was not.", detail, Some(x)),
            _ => check(
                "net.internet",
                Connectivity,
                "External connectivity",
                Status::Failed,
                format!("No external host reached{via}"),
                if tun_up { "Traffic through LoneShield does not get out. The server or the core may not be working." } else { "The internet is not reachable from this PC, even without LoneShield." },
                detail,
                None,
            ),
        };
        run.push(c);
    }
    if run.wants("net.https") {
        progress.step("Loading a test page");
        let c = match https_get(ctx, "https://www.gstatic.com/generate_204").await {
            Ok((code, t)) if code == 204 || code == 200 => check("net.https", Connectivity, "Web access (foreign site)", Status::Passed, format!("Loaded in {t} ms{via}"), "Foreign websites load.", format!("GET https://www.gstatic.com/generate_204 → HTTP {code}"), Some(t)),
            Ok((code, t)) => check("net.https", Connectivity, "Web access (foreign site)", Status::Warning, format!("Unexpected answer (HTTP {code})"), "Something between you and the site changed the answer, such as a filter or a captive portal.", format!("HTTP {code} after {t} ms{via}"), Some(t)),
            Err(e) => check(
                "net.https",
                Connectivity,
                "Web access (foreign site)",
                if connected { Status::Failed } else { Status::Warning },
                format!("Did not load{via}"),
                if connected { "Foreign websites do not load through LoneShield." } else { "Foreign websites do not load without LoneShield; this is expected where they are filtered." },
                e,
                None,
            ),
        };
        run.push(c);
    }
    if run.wants("net.iran") {
        progress.step("Loading an Iranian site");
        let c = match https_get(ctx, "https://www.aparat.com/").await {
            Ok((code, t)) if code < 500 => check("net.iran", Connectivity, "Web access (Iranian site)", Status::Passed, format!("Loaded in {t} ms"), "Iranian websites load.", format!("GET https://www.aparat.com/ → HTTP {code}"), Some(t)),
            Ok((code, t)) => check("net.iran", Connectivity, "Web access (Iranian site)", Status::Warning, format!("Server error (HTTP {code})"), "The Iranian test site answered with an error; it may be down.", format!("HTTP {code} after {t} ms"), Some(t)),
            Err(e) => check("net.iran", Connectivity, "Web access (Iranian site)", Status::Failed, "Did not load", "Iranian websites do not load. They normally go direct, so the local network or the direct route has a problem.", e, None),
        };
        run.push(c);
    }

    // -------------------------------------------------- DNS
    if run.wants("dns.config") {
        let mut problems = Vec::new();
        if settings.direct_dns.trim() != crate::model::AUTO_DNS && settings.direct_dns.parse::<IpAddr>().is_err() {
            problems.push("direct resolver is neither an IP address nor auto");
        }
        if settings.proxy_dns.parse::<IpAddr>().is_err() {
            problems.push("proxy resolver is not an IP address");
        }
        let system: Vec<String> = env
            .dns
            .iter()
            .filter(|(alias, _)| !is_loneshield(alias) && phys_adapters.iter().any(|a| &a.name == alias))
            .flat_map(|(alias, list)| list.iter().map(move |s| format!("{s} ({alias})")))
            .collect();
        let detail = format!(
            "LoneShield: direct {} · proxy {} over {} · Windows: {}",
            settings.direct_dns,
            settings.proxy_dns,
            if settings.proxy_dns_type == crate::model::DnsProxyType::Tls { "TLS" } else { "UDP" },
            if system.is_empty() { "none reported".into() } else { system.join(", ") }
        );
        let c = if problems.is_empty() {
            check("dns.config", Dns, "DNS configuration", Status::Passed, "Resolvers are set correctly", "LoneShield's DNS settings are valid.", detail, None)
        } else {
            check("dns.config", Dns, "DNS configuration", Status::Failed, problems.join("; "), "LoneShield cannot use these DNS settings. Set both resolvers to IP addresses in Settings.", detail, None)
        };
        run.push(c);
    }
    if run.wants("dns.system") {
        progress.step("Resolving names");
        let t = Instant::now();
        let foreign = resolves("www.google.com").await;
        let foreign_ms = ms(t);
        let t = Instant::now();
        let iranian = resolves("www.aparat.com").await;
        let iranian_ms = ms(t);
        let ok = |r: &bool| *r;
        let detail = format!(
            "www.google.com {} · www.aparat.com {}{}",
            if ok(&foreign) { format!("{foreign_ms} ms") } else { "failed".into() },
            if ok(&iranian) { format!("{iranian_ms} ms") } else { "failed".into() },
            if tun_up { " · answered by LoneShield's DNS (port 53 is captured while connected)" } else { "" }
        );
        let c = match (ok(&foreign), ok(&iranian)) {
            (true, true) => {
                let worst = foreign_ms.max(iranian_ms);
                let status = if worst > 1500 { Status::Warning } else { Status::Passed };
                let expl = if status == Status::Warning { "Names resolve, but slowly; pages will take longer to start loading." } else { "Website names are found quickly." };
                check("dns.system", Dns, "DNS resolution", status, format!("Resolved in {worst} ms"), expl, detail, Some(worst))
            }
            (false, false) => check("dns.system", Dns, "DNS resolution", Status::Failed, "No name could be resolved", "Website names cannot be turned into addresses, so no site opens by name.", detail, None),
            _ => check("dns.system", Dns, "DNS resolution", Status::Warning, "Only some names resolved", "Some website names cannot be found.", detail, None),
        };
        run.push(c);
    }
    if run.wants("dns.direct") {
        progress.step("Asking the direct resolver");
        let direct = if settings.direct_dns.trim() == crate::model::AUTO_DNS {
            tokio::task::spawn_blocking(crate::tunnel::resolve_direct_dns).await.map(|(ip, _)| ip).unwrap_or_default()
        } else {
            settings.direct_dns.clone()
        };
        let c = match direct.parse::<IpAddr>() {
            Err(_) => na("dns.direct", Dns, "Direct resolver", "The direct resolver is not an IP address"),
            // While the tunnel runs, sing-box's strict route blocks DNS that does not go through
            // it (leak protection), so a query straight to the resolver always times out. Test the
            // real path instead: an Iranian name through LoneShield's DNS, which sends it to the direct
            // resolver.
            Ok(_) if tun_up => {
                let t = Instant::now();
                let r = tokio::time::timeout(Duration::from_secs(6), tokio::net::lookup_host(("ganj.irandoc.ac.ir", 443))).await;
                let took = ms(t);
                match r {
                    Ok(Ok(addrs)) => {
                        let ips: Vec<String> = addrs.map(|a| a.ip().to_string()).collect();
                        if ips.is_empty() {
                            check("dns.direct", Dns, "Direct resolver", Status::Failed, "No address for an Iranian site", "Iranian sites whose DNS answers only Iranian resolvers cannot be found while connected.", "ganj.irandoc.ac.ir: empty answer through LoneShield", None)
                        } else {
                            check("dns.direct", Dns, "Direct resolver", if took > 1500 { Status::Warning } else { Status::Passed }, format!("Iranian sites resolve in {took} ms"), "Names of Iranian sites are found through the direct resolver.", format!("ganj.irandoc.ac.ir → {} (asked through LoneShield's DNS)", ips.join(", ")), Some(took))
                        }
                    }
                    _ => check("dns.direct", Dns, "Direct resolver", Status::Failed, "Iranian sites cannot be resolved", "The resolver LoneShield uses for Iranian sites does not answer, so some of them do not open while connected.", format!("ganj.irandoc.ac.ir: no answer through LoneShield's DNS after {took} ms"), None),
                }
            }
            Ok(server) => {
                let t = Instant::now();
                // A name whose own DNS servers answer only Iranian resolvers: it fails on a
                // resolver outside Iran even when popular Iranian names still work.
                let r = udp_dns(server, "ganj.irandoc.ac.ir").await;
                let took = ms(t);
                let note = "";
                match r {
                    Ok((0, ips)) if !ips.is_empty() => check("dns.direct", Dns, "Direct resolver", if took > 1000 { Status::Warning } else { Status::Passed }, format!("{server} answered in {took} ms"), "The resolver used for Iranian sites answers.", format!("A ganj.irandoc.ac.ir → {}{note}", ips.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(", ")), Some(took)),
                    Ok((code, _)) => check("dns.direct", Dns, "Direct resolver", Status::Warning, format!("{server} answered without an address (code {code})"), "The direct resolver cannot resolve an Iranian site whose DNS answers only Iranian resolvers; it is probably outside Iran. Use auto.", format!("rcode {code}{note}"), Some(took)),
                    Err(e) => check("dns.direct", Dns, "Direct resolver", Status::Failed, format!("{server} did not answer"), "The resolver LoneShield uses for Iranian sites does not answer, so they may not open while connected.", format!("{e}{note}"), None),
                }
            }
        };
        run.push(c);
    }
    if run.wants("dns.proxy") {
        let c = if !tun_up {
            na("dns.proxy", Dns, "DNS through the proxy", "Only tested while connected in VPN or Gaming mode")
        } else {
            progress.step("Checking DNS through the proxy");
            let t = Instant::now();
            let r = tokio::time::timeout(Duration::from_secs(8), tokio::net::lookup_host(("www.youtube.com", 443))).await;
            let took = ms(t);
            match r {
                Ok(Ok(addrs)) => {
                    let ips: Vec<IpAddr> = addrs.map(|a| a.ip()).collect();
                    let listed = ips.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(", ");
                    if ips.iter().any(is_filter_answer) {
                        check("dns.proxy", Dns, "DNS through the proxy", Status::Failed, "Answered with the filter's address", "Blocked sites resolve to the filter (10.10.34.x) instead of their real address, so they will not open.", format!("www.youtube.com → {listed}"), Some(took))
                    } else {
                        check("dns.proxy", Dns, "DNS through the proxy", Status::Passed, format!("Real address in {took} ms"), "Blocked sites get their real addresses through the proxy.", format!("www.youtube.com → {listed}"), Some(took))
                    }
                }
                _ => check("dns.proxy", Dns, "DNS through the proxy", Status::Failed, "No answer", "Names of foreign sites cannot be resolved through the proxy.", format!("www.youtube.com: no answer after {took} ms"), None),
            }
        };
        run.push(c);
    }

    // -------------------------------------------------- proxy
    let bin = crate::tunnel::find_singbox(ctx, &settings);
    if run.wants("proxy.core") {
        progress.step("Checking the sing-box core");
        let t = Instant::now();
        let c = match &bin {
            None => check("proxy.core", Proxy, "Core service (sing-box)", Status::Failed, "sing-box.exe was not found", "LoneShield cannot connect without its core. Reinstall LoneShield or set the path in Settings.", "", None),
            Some(path) => match crate::commands::check_singbox(ctx).await {
                Ok(v) => check("proxy.core", Proxy, "Core service (sing-box)", Status::Passed, v.clone(), "The core that carries your traffic is installed and runs.", path.display().to_string(), Some(ms(t))),
                Err(e) => check("proxy.core", Proxy, "Core service (sing-box)", Status::Failed, "The core did not run", "The sing-box file is there but does not start; it may be damaged or blocked by antivirus.", format!("{}: {e}", path.display()), None),
            },
        };
        run.push(c);
    }
    if run.wants("proxy.server") {
        let c = match &active {
            None => check("proxy.server", Proxy, "Selected server", Status::Failed, "No server selected", "Choose a server before connecting.", "", None),
            Some(p) => match p.validate() {
                Ok(()) => check("proxy.server", Proxy, "Selected server", Status::Passed, p.name.clone(), "A valid server is selected.", format!("{} · port {}", p.protocol.as_str(), p.port), None),
                Err(e) => check("proxy.server", Proxy, "Selected server", Status::Failed, "The server's settings are not valid", "The selected server is missing something it needs. Edit it on the Servers page or import it again.", e, None),
            },
        };
        run.push(c);
    }
    if run.wants("proxy.reach") {
        let c = match &active {
            None => na("proxy.reach", Proxy, "Server reachability", "No server selected"),
            Some(_) if tun_up => na("proxy.reach", Proxy, "Server reachability", "Measured by the relay test below while the tunnel runs"),
            Some(p) => {
                progress.step("Reaching the server");
                let t = Instant::now();
                let r = tokio::time::timeout(Duration::from_secs(6), tokio::net::TcpStream::connect((p.server.as_str(), p.port))).await;
                let took = ms(t);
                match r {
                    Ok(Ok(_)) => check("proxy.reach", Proxy, "Server reachability", Status::Passed, format!("Reached in {took} ms"), "Your server's address answers.", format!("TCP connection to port {} opened", p.port), Some(took)),
                    Ok(Err(e)) => check("proxy.reach", Proxy, "Server reachability", Status::Failed, "Connection refused or unreachable", "The server's address does not accept connections. The server may be down, blocked, or its address changed.", e.to_string(), None),
                    Err(_) => check("proxy.reach", Proxy, "Server reachability", Status::Failed, "No answer within 6 s", "The server's address does not answer. It may be down or blocked.", "TCP connect timed out", None),
                }
            }
        };
        run.push(c);
    }
    if run.wants("proxy.relay") {
        let c = match (&active, &bin) {
            (None, _) => na("proxy.relay", Proxy, "Connection through the server", "No server selected"),
            (_, None) => na("proxy.relay", Proxy, "Connection through the server", "The core is missing"),
            (Some(p), Some(bin)) => {
                progress.step("Testing requests through the server");
                match crate::tunnel::relay_probe(p, bin, &ctx.dirs.runtime, 3).await {
                    Ok(list) => {
                        let lat: Vec<u32> = list.iter().flatten().copied().collect();
                        ctx.intel.record_round(&p.id, crate::intel::Source::Test, list.len() as u32, lat.clone());
                        let lost = list.len() - lat.len();
                        let detail = format!("{} requests: {}", list.len(), list.iter().map(|x| x.map(|v| format!("{v} ms")).unwrap_or_else(|| "no answer".into())).collect::<Vec<_>>().join(", "));
                        if lat.is_empty() {
                            check("proxy.relay", Proxy, "Connection through the server", Status::Failed, "No request got through", "Your server does not carry traffic: requests through it get no answer.", detail, None)
                        } else {
                            let best = *lat.iter().min().unwrap() as u64;
                            if lost > 0 {
                                check("proxy.relay", Proxy, "Connection through the server", Status::Warning, format!("{lost} of {} requests lost", list.len()), "The server works but drops some requests; pages may stall now and then.", detail, Some(best))
                            } else {
                                check("proxy.relay", Proxy, "Connection through the server", Status::Passed, format!("{best} ms"), "Requests through your server succeed.", detail, Some(best))
                            }
                        }
                    }
                    Err(e) => check("proxy.relay", Proxy, "Connection through the server", Status::Failed, "The test could not run", "LoneShield could not start a test connection to this server; its settings may be rejected by the core.", e, None),
                }
            }
        };
        run.push(c);
    }
    if run.wants("proxy.session") {
        let c = match tunnel.state.as_str() {
            "connected" => {
                let t = Instant::now();
                match ctx.tunnel.api_get("/version").await {
                    Ok(_) => check("proxy.session", Proxy, "Active connection", Status::Passed, format!("Connected via {}", tunnel.profile_name.clone().unwrap_or_default()), "LoneShield is connected and its core responds.", format!("{} open connections · core API answered in {} ms", tunnel.active_connections, ms(t)), Some(ms(t))),
                    Err(e) => check("proxy.session", Proxy, "Active connection", Status::Failed, "The core does not respond", "LoneShield shows connected but its core no longer answers; traffic may be stuck.", e, None),
                }
            }
            "error" => check("proxy.session", Proxy, "Active connection", Status::Failed, "The connection stopped with an error", "The last connection ended unexpectedly.", tunnel.error.clone().unwrap_or_default(), None),
            "starting" | "stopping" => check("proxy.session", Proxy, "Active connection", Status::Warning, "Connecting or disconnecting", "LoneShield is changing state; run the scan again in a moment.", "", None),
            _ => na("proxy.session", Proxy, "Active connection", "Not connected"),
        };
        run.push(c);
    }
    if run.wants("proxy.interruptions") {
        let ids: Vec<String> = profiles.iter().map(|p| p.id.clone()).collect();
        let since = now_ms().saturating_sub(24 * 3600 * 1000);
        let drops: usize = ids
            .iter()
            .map(|id| ctx.intel.record(id).events.iter().filter(|e| e.kind == crate::intel::EventKind::Dropped && e.ts >= since).count())
            .sum();
        let c = match drops {
            0 => check("proxy.interruptions", Proxy, "Connection interruptions", Status::Passed, "None in the last 24 hours", "Your connection has not dropped unexpectedly.", "", None),
            1 => check("proxy.interruptions", Proxy, "Connection interruptions", Status::Warning, "1 drop in the last 24 hours", "The connection dropped once without you disconnecting.", "", None),
            n => check("proxy.interruptions", Proxy, "Connection interruptions", Status::Failed, format!("{n} drops in the last 24 hours"), "The connection keeps dropping. The server or the network under it is unstable.", "", None),
        };
        run.push(c);
    }

    // -------------------------------------------------- TUN
    let uses_tun = mode.uses_tun();
    if run.wants("tun.admin") {
        let c = if !uses_tun {
            na("tun.admin", Tun, "Administrator rights", "Proxy mode does not use the TUN adapter")
        } else if ctx.elevated {
            check("tun.admin", Tun, "Administrator rights", Status::Passed, "Running as administrator", "LoneShield can create its network adapter.", "", None)
        } else {
            check("tun.admin", Tun, "Administrator rights", Status::Failed, "Not running as administrator", "VPN and Gaming modes need administrator rights to create the LoneShield adapter.", "", None)
        };
        run.push(c);
    }
    let loneshield_adapter = env.adapters.iter().find(|a| is_loneshield(&a.name));
    if run.wants("tun.adapter") {
        let c = if !uses_tun {
            na("tun.adapter", Tun, "TUN interface", "Proxy mode does not use the TUN adapter")
        } else if tun_up {
            let addr = env.addresses.iter().find(|a| is_loneshield(&a.alias) && a.ip.is_ipv4());
            match (loneshield_adapter, addr) {
                (Some(a), Some(ip)) if a.up => check("tun.adapter", Tun, "TUN interface", Status::Passed, "Up", "The LoneShield adapter is running.", format!("{} · {}", a.description, ip.ip), None),
                (Some(_), _) => check("tun.adapter", Tun, "TUN interface", Status::Failed, "Present but not working", "The LoneShield adapter exists but is down or has no address; traffic cannot enter the tunnel.", "", None),
                (None, _) if env.error.is_some() => na("tun.adapter", Tun, "TUN interface", "The network setup could not be read"),
                (None, _) => check("tun.adapter", Tun, "TUN interface", Status::Failed, "Missing while connected", "LoneShield is connected but its adapter is not there; traffic does not go through the tunnel.", "", None),
            }
        } else if loneshield_adapter.map(|a| a.up).unwrap_or(false) {
            check("tun.adapter", Tun, "TUN interface", Status::Warning, "Left over from an earlier session", "The LoneShield adapter is still up while disconnected.", "", None)
        } else {
            na("tun.adapter", Tun, "TUN interface", "Created when you connect")
        };
        run.push(c);
    }
    if run.wants("tun.routes") {
        let c = if env.error.is_some() {
            na("tun.routes", Tun, "Tunnel routes", "The network setup could not be read")
        } else if tun_up {
            if env.tun_routes > 0 {
                check("tun.routes", Tun, "Tunnel routes", Status::Passed, format!("{} routes", env.tun_routes), "Traffic is routed into the tunnel.", "", None)
            } else {
                check("tun.routes", Tun, "Tunnel routes", Status::Failed, "No routes into the tunnel", "Windows does not send traffic to LoneShield, so apps bypass it.", "", None)
            }
        } else if env.tun_routes > 0 {
            check("tun.routes", Tun, "Tunnel routes", Status::Failed, format!("{} leftover routes", env.tun_routes), "Routes from an earlier session still point at LoneShield while it is disconnected; some traffic may go nowhere.", "", None)
        } else {
            na("tun.routes", Tun, "Tunnel routes", "Added when you connect")
        };
        run.push(c);
    }
    if run.wants("tun.conflicts") {
        let others: Vec<&Adapter> = env.adapters.iter().filter(|a| a.up && !is_loneshield(&a.name) && is_vpn_like(a)).collect();
        let c = if env.error.is_some() {
            na("tun.conflicts", Tun, "Other VPN adapters", "The network setup could not be read")
        } else if others.is_empty() {
            check("tun.conflicts", Tun, "Other VPN adapters", Status::Passed, "None active", "No other VPN is competing with LoneShield.", "", None)
        } else {
            let list: Vec<String> = others.iter().map(|a| format!("{} ({})", a.name, a.description)).collect();
            check(
                "tun.conflicts",
                Tun,
                "Other VPN adapters",
                if uses_tun { Status::Warning } else { Status::Passed },
                format!("{} active", others.len()),
                if uses_tun { "Another VPN or tunnel is running. Two system-wide tunnels fight over traffic; close the other one or use Proxy mode." } else { "Another VPN is running; Proxy mode does not conflict with it." },
                list.join("; "),
                None,
            )
        };
        run.push(c);
    }
    if run.wants("tun.killswitch") {
        let active_file = ctx.dirs.runtime.join("killswitch.json").exists();
        let c = if active_file && !connected {
            check("tun.killswitch", Tun, "Kill switch", Status::Failed, "Blocking while disconnected", "The kill switch is still blocking traffic although LoneShield is not connected, so nothing gets online.", "Firewall default outbound action is Block", None)
        } else if active_file {
            check("tun.killswitch", Tun, "Kill switch", Status::Passed, "Active", "Traffic outside the tunnel is blocked, as you asked.", "", None)
        } else if let Some(e) = &tunnel.kill_switch_error {
            check("tun.killswitch", Tun, "Kill switch", Status::Warning, "Could not be enabled", "You turned the kill switch on, but Windows refused it for this session.", e.clone(), None)
        } else {
            na("tun.killswitch", Tun, "Kill switch", if settings.kill_switch { "Activates when you connect" } else { "Off" })
        };
        run.push(c);
    }

    // -------------------------------------------------- routing
    if run.wants("route.dataset") {
        let ds = ctx.datasets.status();
        let age = ds.active.as_ref().map(|m| now_ms().saturating_sub(m.updated_at) / (24 * 3600 * 1000));
        let c = match (&ds.in_use, age) {
            (None, _) => check("route.dataset", Routing, "Iranian rule-set", Status::Failed, "Not installed", "LoneShield does not know which destinations are Iranian, so it cannot connect.", "", None),
            (Some(src), Some(days)) if days > 14 => check("route.dataset", Routing, "Iranian rule-set", Status::Warning, format!("{days} days old"), "The list of Iranian sites is old; newer Iranian sites may go through the proxy.", format!("in use: {src}"), None),
            (Some(src), _) => check("route.dataset", Routing, "Iranian rule-set", Status::Passed, "Installed", "LoneShield knows which destinations are Iranian.", format!("in use: {src}"), None),
        };
        run.push(c);
    }
    if run.wants("route.rules") {
        let bad: Vec<String> = rules
            .iter()
            .enumerate()
            .filter_map(|(n, r)| crate::routing::normalize_rule(r.clone()).err().map(|e| format!("rule {} ({}): {e}", n + 1, r.value)))
            .collect();
        let c = if bad.is_empty() {
            check("route.rules", Routing, "Rule validity", Status::Passed, format!("{} rules valid", rules.len()), "All your rules are valid.", "", None)
        } else {
            check("route.rules", Routing, "Rule validity", Status::Failed, format!("{} invalid", bad.len()), "Some rules are not valid and would stop LoneShield from connecting.", bad.join("; "), None)
        };
        run.push(c);
    }
    if run.wants("route.conflicts") {
        let found = rule_conflicts(&rules, &settings);
        let c = if found.is_empty() {
            check("route.conflicts", Routing, "Rule conflicts", Status::Passed, "None", "No two rules contradict each other.", "", None)
        } else {
            check("route.conflicts", Routing, "Rule conflicts", Status::Warning, format!("{} found", found.len()), "Some rules contradict each other or can never apply, so traffic may not take the route you expect.", found.join("; "), None)
        };
        run.push(c);
    }
    if run.wants("route.live") {
        let c = if !tun_up {
            na("route.live", Routing, "Direct / Proxy classification", "Only tested while connected in VPN or Gaming mode")
        } else {
            progress.step("Checking which route traffic takes");
            let start = now_ms();
            let _ = https_get(ctx, "https://www.aparat.com/").await;
            let _ = https_get(ctx, "https://www.gstatic.com/generate_204").await;
            // The monitor reads connections once a second.
            tokio::time::sleep(Duration::from_millis(2200)).await;
            let entries = ctx.logs.list(None, Some("connection"), 600);
            let route_of = |host: &str| entries.iter().filter(|e| e.ts + 2000 >= start && e.host.ends_with(host)).map(|e| e.route.clone()).next();
            let ir = route_of("aparat.com");
            let foreign = route_of("gstatic.com");
            let detail = format!("aparat.com → {} · gstatic.com → {}", ir.clone().unwrap_or_else(|| "not seen".into()), foreign.clone().unwrap_or_else(|| "not seen".into()));
            match (ir.as_deref(), foreign.as_deref()) {
                (Some("DIRECT"), Some("PROXY")) => check("route.live", Routing, "Direct / Proxy classification", Status::Passed, "Iranian direct, foreign through the proxy", "Traffic takes the route it should.", detail, None),
                (None, _) | (_, None) => check("route.live", Routing, "Direct / Proxy classification", Status::Warning, "Could not observe both test connections", "The test requests did not show up in the connection list, so the routes could not be confirmed.", detail, None),
                _ => check("route.live", Routing, "Direct / Proxy classification", Status::Failed, "Traffic is taking the wrong route", "A test site took an unexpected route: Iranian sites may be slow or foreign sites blocked.", detail, None),
            }
        };
        run.push(c);
    }

    // -------------------------------------------------- IPv4 / IPv6
    if run.wants("ip.v4") {
        let usable: Vec<&&Address> = v4.iter().filter(|a| !matches!(a.ip, IpAddr::V4(x) if x.is_link_local())).collect();
        let c = if env.error.is_some() {
            na("ip.v4", Ip, "IPv4 address", "The network setup could not be read")
        } else if !usable.is_empty() {
            check("ip.v4", Ip, "IPv4 address", Status::Passed, "Assigned", "This PC has a working IPv4 address.", usable.iter().map(|a| format!("{} on {}", mask_ip(&a.ip), a.alias)).collect::<Vec<_>>().join(", "), None)
        } else if !v4.is_empty() {
            check("ip.v4", Ip, "IPv4 address", Status::Failed, "Only a 169.254.x.x address", "The network did not give this PC an address (DHCP failed). Reconnect to Wi-Fi or restart the router.", "", None)
        } else {
            check("ip.v4", Ip, "IPv4 address", Status::Failed, "No IPv4 address", "This PC has no IPv4 address, so it cannot reach most of the internet.", "", None)
        };
        run.push(c);
    }
    let global_v6: Vec<&Address> = env.addresses.iter().filter(|a| !is_loneshield(&a.alias) && is_global_v6(&a.ip)).collect();
    let mut v6_reached: Option<bool> = None;
    if run.wants("ip.v6") || run.wants("ip.v6leak") {
        if !global_v6.is_empty() {
            progress.step("Testing IPv6");
            let r = tcp_ping(("2606:4700:4700::1111".parse().unwrap(), 443)).await;
            v6_reached = Some(r.is_ok());
            if run.wants("ip.v6") {
                let c = match r {
                    Ok(t) => check("ip.v6", Ip, "IPv6 connectivity", Status::Passed, format!("Working ({t} ms)"), "Your network supports IPv6.", format!("{} global address(es)", global_v6.len()), Some(t)),
                    Err(e) => check("ip.v6", Ip, "IPv6 connectivity", Status::Warning, "Address but no connectivity", "This PC has an IPv6 address but IPv6 does not reach the internet. Apps usually fall back to IPv4, sometimes after a delay.", e, None),
                };
                run.push(c);
            }
        } else if run.wants("ip.v6") {
            run.push(check("ip.v6", Ip, "IPv6 connectivity", Status::NotApplicable, "No IPv6 address", "Your network does not use IPv6; this is common and not a problem.", "", None));
        }
    }
    if run.wants("ip.v6leak") {
        let c = if !tun_up || IPV6_SUPPORTED && settings.ipv6 {
            na("ip.v6leak", Ip, "IPv6 outside the tunnel", "Only tested while connected with IPv4-only tunnel")
        } else if v6_reached == Some(true) {
            check("ip.v6leak", Ip, "IPv6 outside the tunnel", Status::Warning, "IPv6 traffic bypasses LoneShield", "The tunnel carries IPv4 only, but this PC can still reach the internet over IPv6. Apps that prefer IPv6 go around LoneShield.", "TCP to 2606:4700:4700::1111:443 succeeded while connected", None)
        } else {
            check("ip.v6leak", Ip, "IPv6 outside the tunnel", Status::Passed, "No IPv6 path outside the tunnel", "All traffic goes through LoneShield.", "", None)
        };
        run.push(c);
    }

    progress.step("Done");
    Report { started_at, finished_at: now_ms(), tunnel_state: tunnel.state, mode, checks: run.out }
}

fn fmt_ms(r: &Result<u64, String>) -> String {
    match r {
        Ok(t) => format!("{t} ms"),
        Err(e) => e.clone(),
    }
}

/// Contradicting rules, and rules that can never apply because an earlier rule always wins.
pub fn rule_conflicts(rules: &[crate::model::CustomRule], settings: &crate::model::Settings) -> Vec<String> {
    use crate::model::{RouteAction, RuleKind, RulePriority};
    let mut out = Vec::new();
    let enabled: Vec<&crate::model::CustomRule> = rules.iter().filter(|r| r.enabled).collect();
    for (n, a) in enabled.iter().enumerate() {
        for b in enabled.iter().skip(n + 1) {
            if a.kind == b.kind && a.value.eq_ignore_ascii_case(&b.value) && a.program == b.program {
                if a.action != b.action {
                    out.push(format!("{} is set both Direct and Proxy; the first one wins", a.value));
                } else {
                    out.push(format!("{} is listed twice", a.value));
                }
            }
        }
        // Iranian names always go direct before user rules when user rules run after them.
        if settings.rule_priority == RulePriority::AfterIran
            && a.action == RouteAction::Proxy
            && matches!(a.kind, RuleKind::Domain | RuleKind::DomainSuffix)
            && (a.value.eq_ignore_ascii_case("ir") || a.value.to_ascii_lowercase().ends_with(".ir"))
        {
            out.push(format!("{} → Proxy never applies: Iranian rules run first and send .ir direct", a.value));
        }
    }
    out
}

/// A plain-text report without credentials, server addresses, UUIDs, keys or subscription data.
pub fn export_text(report: &Report, env_summary: &str) -> String {
    let mut t = String::new();
    t.push_str("LoneShield diagnostic report\n========================\n\n");
    t.push_str(&format!("LoneShield version: {}\n", env!("CARGO_PKG_VERSION")));
    t.push_str(&format!("Windows: {}\n", os_version()));
    t.push_str(&format!("Created: {}\n", fmt_time(report.finished_at)));
    t.push_str(&format!("Tunnel: {} · mode {:?}\n\n", report.tunnel_state, report.mode));
    t.push_str("Network environment\n-------------------\n");
    t.push_str(env_summary);
    t.push_str("\n\nResults\n-------\n");
    t.push_str(&format!(
        "{} passed · {} warnings · {} failed · {} not applicable\n",
        report.count(Status::Passed),
        report.count(Status::Warning),
        report.count(Status::Failed),
        report.count(Status::NotApplicable)
    ));
    for cat in Category::ALL {
        let items: Vec<&CheckResult> = report.checks.iter().filter(|c| c.category == cat).collect();
        if items.is_empty() {
            continue;
        }
        t.push_str(&format!("\n[{}]\n", cat.label()));
        for c in items {
            t.push_str(&format!("- {}: {} — {}", c.name, c.status.label(), c.result));
            if let Some(d) = c.duration_ms {
                t.push_str(&format!(" ({d} ms)"));
            }
            t.push('\n');
            if c.status != Status::Passed && c.status != Status::NotApplicable {
                t.push_str(&format!("    {}\n", c.explanation));
            }
            if !c.detail.is_empty() {
                t.push_str(&format!("    details: {}\n", c.detail));
            }
        }
    }
    t
}

pub fn env_summary(env: &NetEnv) -> String {
    if let Some(e) = &env.error {
        return format!("Could not be read: {e}");
    }
    let mut lines = Vec::new();
    for a in env.adapters.iter().filter(|a| a.up) {
        let addrs: Vec<String> = env.addresses.iter().filter(|x| x.alias == a.name).map(|x| mask_ip(&x.ip)).collect();
        lines.push(format!("- {} ({}): up, {}", a.name, a.description, if addrs.is_empty() { "no address".into() } else { addrs.join(", ") }));
    }
    for (prefix, hop, alias, metric) in &env.default_routes {
        lines.push(format!("- default route {prefix} via {} on {alias} (metric {metric})", hop.parse::<IpAddr>().map(|ip| mask_ip(&ip)).unwrap_or_else(|_| hop.clone())));
    }
    lines.join("\n")
}

/// Removes anything that looks like a credential from free text: UUIDs, long hex or base64
/// strings, and the given secrets (server addresses, passwords).
pub fn redact(text: &str, secrets: &[String]) -> String {
    let mut out = text.to_string();
    for s in secrets.iter().filter(|s| s.len() >= 4) {
        out = out.replace(s.as_str(), "[redacted]");
    }
    out.split_inclusive(|c: char| c.is_whitespace() || c == ',' || c == ';')
        .map(|w| {
            let core = w.trim_end_matches(|c: char| c.is_whitespace() || c == ',' || c == ';');
            let tail = &w[core.len()..];
            let token = core.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_' && c != '+' && c != '/' && c != '=');
            let looks_secret = crate::model::is_uuid(token)
                || (token.len() >= 24 && token.chars().all(|c| c.is_ascii_alphanumeric() || "+/=_-".contains(c)) && token.chars().any(|c| c.is_ascii_digit()));
            if looks_secret {
                format!("{}{tail}", core.replace(token, "[redacted]"))
            } else {
                w.to_string()
            }
        })
        .collect()
}

fn fmt_time(ms: u64) -> String {
    chrono::DateTime::from_timestamp_millis(ms as i64)
        .map(|d| d.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M:%S %z").to_string())
        .unwrap_or_default()
}

fn os_version() -> String {
    crate::system::run_ps("[string](Get-CimInstance Win32_OperatingSystem | ForEach-Object { $_.Caption + ' ' + $_.Version })")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CustomRule, RouteAction, RuleKind, Settings};

    #[test]
    fn dns_answer_is_parsed() {
        // Answer to "a.ir" A with one record 1.2.3.4, using a compression pointer.
        let id = 0x1234u16;
        let mut b = vec![0x12, 0x34, 0x81, 0x80, 0, 1, 0, 1, 0, 0, 0, 0];
        b.extend_from_slice(&[1, b'a', 2, b'i', b'r', 0, 0, 1, 0, 1]);
        b.extend_from_slice(&[0xC0, 12, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4, 1, 2, 3, 4]);
        let (rcode, ips) = parse_dns_answer(&b, id).unwrap();
        assert_eq!(rcode, 0);
        assert_eq!(ips, vec![Ipv4Addr::new(1, 2, 3, 4)]);
        assert!(parse_dns_answer(&b, 1).is_err());
        assert_eq!(&dns_query("a.ir", id)[12..18], &[1, b'a', 2, b'i', b'r', 0]);
    }

    #[test]
    fn environment_json_is_read() {
        let json = r#"{"adapters":{"Name":"Wi-Fi","Desc":"Intel","Status":"Up","Index":5,"Hardware":true},
            "addresses":[{"Ip":"192.168.1.20","Alias":"Wi-Fi","Index":5,"State":"Preferred"},{"Ip":"fe80::1%5","Alias":"Wi-Fi","Index":5,"State":"Preferred"}],
            "routes":[{"Prefix":"0.0.0.0/0","Hop":"192.168.1.1","Alias":"Wi-Fi","Metric":35}],
            "dns":[{"Alias":"Wi-Fi","Servers":"192.168.1.1"}],"tunRoutes":0,"ping":{"Hop":"192.168.1.1","Status":"Success","Rtt":3}}"#;
        let env = parse_env(json).unwrap();
        assert_eq!(env.adapters.len(), 1);
        assert!(env.adapters[0].up);
        assert_eq!(env.addresses.len(), 2);
        assert_eq!(env.dns[0].1, vec!["192.168.1.1".to_string()]);
        assert_eq!(env.gateway_ping.as_ref().unwrap().2, 3);
        assert!(env_summary(&env).contains("192.168.1.x"));
        assert!(!env_summary(&env).contains("192.168.1.20"));
    }

    #[test]
    fn conflicts_are_found() {
        let r = |v: &str, a| CustomRule { id: String::new(), kind: RuleKind::DomainSuffix, value: v.into(), action: a, enabled: true, program: None, via: None };
        let rules = vec![r("example.com", RouteAction::Direct), r("example.com", RouteAction::Proxy), r("shop.ir", RouteAction::Proxy)];
        let found = rule_conflicts(&rules, &Settings::default());
        assert_eq!(found.len(), 2, "{found:?}");
    }

    #[test]
    fn reports_hide_credentials() {
        let text = "uuid 3f1c2a7e-5b4d-4e8a-9c1f-6a2b8d0e4f17, key AbCdEf0123456789AbCdEf0123, host de1.example.com, normal words";
        let out = redact(text, &["de1.example.com".to_string()]);
        assert!(!out.contains("3f1c2a7e"));
        assert!(!out.contains("AbCdEf0123456789"));
        assert!(!out.contains("de1.example.com"));
        assert!(out.contains("normal words"));
    }
}
