//! Tunnel supervisor: owns the sing-box child process, the Clash API monitor, and teardown.
//!
//! State machine: disconnected → starting → connected → stopping → disconnected
//!                                   └──── unexpected exit ──→ error
//!
//! Every connect runs `sing-box check` before the tunnel is started. Teardown removes only the
//! routes that belong to the LoneShield adapter and deletes the session and runtime config.

use crate::datasets::Resolved;
use crate::logs::{self, LogEntry};
use crate::model::{now_ms, Profile, Protocol, RoutingMode, Settings, Transport};
use crate::netwin;
use crate::singbox_config::{GenInput, TUN_NAME};
use crate::AppCtx;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use crate::shim::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{watch, Mutex as AsyncMutex};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const SESSION_FILE: &str = "session.json";
const CONFIG_FILE: &str = "config.json";
pub(crate) const LATENCY_URL: &str = "https://www.gstatic.com/generate_204";

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct TunnelStatus {
    /// disconnected | starting | connected | stopping | error
    pub state: String,
    pub profile_id: Option<String>,
    pub profile_name: Option<String>,
    pub error: Option<String>,
    #[serde(default)]
    pub notice: Option<String>,
    /// Startup checkpoint currently running: 1 core, 2 TUN, 3 routes, 4 relay verification.
    #[serde(default)]
    pub progress_step: u8,
    /// Failed startup checkpoint, if the connection did not complete.
    #[serde(default)]
    pub failed_step: Option<u8>,
    pub connected_at: Option<u64>,
    pub latency_ms: Option<u64>,
    pub latency_error: Option<String>,
    pub upload_speed: u64,
    pub download_speed: u64,
    pub total_upload: u64,
    pub total_download: u64,
    pub direct_upload: u64,
    pub direct_download: u64,
    pub proxy_upload: u64,
    pub proxy_download: u64,
    pub active_connections: usize,
    pub dataset_source: Option<String>,
    /// Per-application usage, busiest first. Names come from the process executable.
    pub apps: Vec<AppUsage>,
    /// Why the kill switch could not be enabled for the current session, if it could not.
    #[serde(default)]
    pub kill_switch_error: Option<String>,
    /// Mode of the running session.
    #[serde(default)]
    pub mode: Option<crate::model::Mode>,
    /// Proxy mode: the local SOCKS5/HTTP port.
    #[serde(default)]
    pub proxy_port: Option<u16>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct AppUsage {
    pub name: String,
    /// "DIRECT" | "PROXY" | "MIXED": the route(s) its open connections use right now.
    pub route: String,
    pub up: u64,
    pub down: u64,
    pub direct: u32,
    pub proxy: u32,
    /// Destinations this program reached this session (domain, or IP when no domain was seen),
    /// busiest first, so a mixed app such as a browser can be opened and tuned per site.
    #[serde(default)]
    pub hosts: Vec<HostUsage>,
    /// Bytes per second in the last second.
    #[serde(default)]
    pub down_speed: u64,
    #[serde(default)]
    pub up_speed: u64,
    /// Outbound tag of its most recent proxied connection (server or group), for labels.
    #[serde(default)]
    pub outbound: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct HostUsage {
    pub host: String,
    /// "DIRECT" | "PROXY": the route of its most recent connection.
    pub route: String,
    pub up: u64,
    pub down: u64,
    /// Connections to it that are open right now.
    pub open: u32,
}

#[derive(Default)]
struct HostAcc {
    route: String,
    up: u64,
    down: u64,
}

#[derive(Default)]
struct AppAcc {
    up: u64,
    down: u64,
    hosts: HashMap<String, HostAcc>,
}

/// Most destinations kept per program, busiest first.
const HOSTS_PER_APP: usize = 60;

pub struct Tunnel {
    pub status: Mutex<TunnelStatus>,
    child: AsyncMutex<Option<Child>>,
    stop: Mutex<Option<watch::Sender<bool>>>,
    busy: AtomicBool,
    /// Values that must never appear in logs (UUID, passwords, API secret).
    secrets: Mutex<Vec<String>>,
    /// Clash API port and secret of the running session, for diagnostics.
    api: Mutex<Option<(u16, String)>>,
    /// How the running session's configuration was generated (servers, groups, rule origins).
    pub trace: Mutex<Option<crate::singbox_config::Trace>>,
    /// Open connections (refreshed every second) and recently closed ones.
    pub conns: Mutex<Vec<ConnInfo>>,
    pub closed: Mutex<std::collections::VecDeque<ConnInfo>>,
    /// LAN sharing: the port opened in the firewall (0: closed), and devices seen this session.
    pub lan_open: std::sync::atomic::AtomicU16,
    pub lan_seen: Mutex<std::collections::HashSet<String>>,
}

impl Tunnel {
    pub fn new() -> Self {
        Tunnel {
            status: Mutex::new(TunnelStatus { state: "disconnected".into(), ..Default::default() }),
            child: AsyncMutex::new(None),
            stop: Mutex::new(None),
            busy: AtomicBool::new(false),
            secrets: Mutex::new(Vec::new()),
            api: Mutex::new(None),
            trace: Mutex::new(None),
            conns: Mutex::new(Vec::new()),
            closed: Mutex::new(std::collections::VecDeque::new()),
            lan_open: std::sync::atomic::AtomicU16::new(0),
            lan_seen: Mutex::new(std::collections::HashSet::new()),
        }
    }

    /// GET on the running session's Clash API (diagnostics). Errors when no session runs.
    pub async fn api_get(&self, path: &str) -> Result<serde_json::Value, String> {
        let (port, secret) = self.api.lock().unwrap().clone().ok_or("The tunnel is not running")?;
        clash_get(&local_client(), port, &secret, path).await
    }

    /// The parts of the status the tray menu shows, without copying the whole status.
    pub fn tray_signature(&self) -> (String, Option<String>, Option<u64>) {
        let s = self.status.lock().unwrap();
        (s.state.clone(), s.profile_name.clone(), s.latency_ms)
    }

    pub fn snapshot(&self) -> TunnelStatus {
        self.status.lock().unwrap().clone()
    }

    fn acquire(&self) -> Result<BusyGuard<'_>, String> {
        if self
            .busy
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Err("Another tunnel operation is in progress".into());
        }
        Ok(BusyGuard(&self.busy))
    }

    fn redact(&self, text: &str) -> String {
        redact_with(text, &self.secrets.lock().unwrap())
    }

    pub(crate) fn set_state(&self, f: impl FnOnce(&mut TunnelStatus)) {
        f(&mut self.status.lock().unwrap());
    }
}

struct BusyGuard<'a>(&'a AtomicBool);

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

fn redact_with(text: &str, secrets: &[String]) -> String {
    let mut out = text.to_string();
    for s in secrets.iter().filter(|s| s.len() >= 4) {
        out = out.replace(s.as_str(), "[redacted]");
    }
    if out.len() > 600 {
        out.truncate(600);
        out.push('…');
    }
    out
}

fn emit_status(app: &AppHandle, ctx: &AppCtx) {
    let _ = app.emit("tunnel-status", ctx.tunnel.snapshot());
}

fn emit_logs(app: &AppHandle) {
    let _ = app.emit("logs-changed", ());
}

fn log_system(app: &AppHandle, ctx: &AppCtx, message: impl Into<String>, status: &str) {
    let message = message.into();
    // Everything the tunnel reports about itself also goes on the network timeline.
    let level = match status {
        "error" if message.starts_with("Routing:") => crate::timeline::Level::Warning,
        "error" => crate::timeline::Level::Error,
        _ => crate::timeline::Level::Info,
    };
    ctx.timeline.add(crate::timeline::Cat::Connection, level, message.clone(), None, None);
    ctx.logs.push(logs::system(message, status));
    emit_logs(app);
}

/// The resolver for Iranian names when the setting is "auto": the DNS server Windows uses on the
/// adapter that carries the default route (the router or the ISP, inside Iran). An address
/// outside the private ranges is used only if it is not a known foreign public resolver; anything
/// else falls back to Iran's national resolver. Returns the address and where it came from.
pub fn resolve_direct_dns() -> (String, &'static str) {
    const FOREIGN: [&str; 8] = ["1.1.1.1", "1.0.0.1", "8.8.8.8", "8.8.4.4", "9.9.9.9", "149.112.112.112", "223.5.5.5", "223.6.6.6"];
    let script = format!(
        "$r = Get-NetRoute -DestinationPrefix '0.0.0.0/0' -ErrorAction SilentlyContinue | Where-Object {{ $_.InterfaceAlias -ne '{TUN_NAME}' }} | Sort-Object {{ $_.RouteMetric + $_.InterfaceMetric }} | Select-Object -First 1;          if ($r) {{ (Get-DnsClientServerAddress -InterfaceIndex $r.InterfaceIndex -AddressFamily IPv4 -ErrorAction SilentlyContinue).ServerAddresses -join ',' }}"
    );
    let found = crate::system::run_ps(&script).unwrap_or_default();
    for candidate in found.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let Ok(ip) = candidate.parse::<std::net::Ipv4Addr>() else { continue };
        if ip.is_loopback() || ip.is_unspecified() || ip.octets()[0..3] == [172, 19, 0] {
            continue;
        }
        if ip.is_private() {
            return (ip.to_string(), "your router");
        }
        if !FOREIGN.contains(&candidate) {
            return (ip.to_string(), "your network's DNS");
        }
    }
    (crate::model::FALLBACK_DIRECT_DNS.to_string(), "Iran's national resolver")
}

/// Locates sing-box.exe: the configured path, then the app-data copy, then the bundled copy.
pub fn find_singbox(ctx: &AppCtx, settings: &Settings) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if !settings.singbox_path.trim().is_empty() {
        candidates.push(PathBuf::from(settings.singbox_path.trim()));
    }
    candidates.push(ctx.dirs.app_data.join("bin").join("sing-box.exe"));
    if let Some(res) = &ctx.dirs.resource_dir {
        candidates.push(res.join("bin").join("sing-box.exe"));
    }
    candidates
        .into_iter()
        .find(|p| p.is_file())
        .map(|p| PathBuf::from(crate::system::plain_path(&p)))
}

fn free_local_port() -> Result<u16, String> {
    let l = std::net::TcpListener::bind("127.0.0.1:0").map_err(|e| format!("Cannot allocate a local port: {e}"))?;
    Ok(l.local_addr().map_err(|e| e.to_string())?.port())
}

fn random_secret() -> String {
    hex::encode(rand::random::<[u8; 16]>())
}

pub(crate) fn local_client() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(4))
        .build()
        .expect("local HTTP client")
}

pub(crate) async fn clash_get(client: &reqwest::Client, port: u16, secret: &str, path: &str) -> Result<serde_json::Value, String> {
    let resp = client
        .get(format!("http://127.0.0.1:{port}{path}"))
        .bearer_auth(secret)
        .send()
        .await
        .map_err(|_| "Clash API unreachable".to_string())?;
    if !resp.status().is_success() {
        return Err(format!("Clash API returned HTTP {}", resp.status().as_u16()));
    }
    resp.json().await.map_err(|_| "Clash API returned invalid JSON".to_string())
}

/// Starts the tunnel with the active profile. Returns the status once sing-box answers its API.
pub async fn connect(ctx: Arc<AppCtx>, app: AppHandle) -> Result<TunnelStatus, String> {
    let _busy = ctx.tunnel.acquire()?;
    {
        let s = ctx.tunnel.snapshot();
        if s.state == "connected" || s.state == "starting" {
            return Err("The tunnel is already running".into());
        }
    }
    let tun_mode = ctx.data.lock().unwrap().settings.mode.uses_tun();
    if tun_mode && !netwin::is_elevated() {
        let msg = "LoneShield must run as administrator to create the TUN adapter. Restart it and accept the UAC prompt.";
        ctx.tunnel.set_state(|s| {
            s.state = "error".into();
            s.failed_step = Some(2);
            s.error = Some(msg.into());
        });
        emit_status(&app, &ctx);
        return Err(msg.into());
    }

    let (profile, mut settings, rules, servers, groups) = {
        let d = ctx.data.lock().unwrap();
        let settings = d.settings.clone();
        let profile = if settings.routing_mode == RoutingMode::Direct {
            Profile {
                id: String::new(),
                name: "Direct connection".into(),
                protocol: Protocol::Vless,
                server: String::new(),
                port: 0,
                uuid: None,
                flow: None,
                password: None,
                method: None,
                transport: Transport::default(),
                tls: Default::default(),
                subscription_id: None,
                created_at: 0,
            }
        } else {
            d.active_profile_id
                .as_ref()
                .and_then(|id| d.profiles.iter().find(|p| &p.id == id))
                .cloned()
                .ok_or("Select a proxy configuration first")?
        };
        let rules: Vec<crate::model::CustomRule> = d.effective_rules().into_iter().map(|(r, _)| r).collect();
        (profile, settings, rules, d.profiles.clone(), d.server_groups.clone())
    };
    let direct_only = settings.routing_mode == RoutingMode::Direct;
    ctx.tunnel.set_state(|s| {
        *s = TunnelStatus {
            state: "starting".into(),
            profile_id: (!direct_only).then(|| profile.id.clone()),
            profile_name: Some(profile.name.clone()),
            mode: Some(settings.mode),
            proxy_port: (!settings.mode.uses_tun()).then_some(settings.proxy_port),
            progress_step: 1,
            ..Default::default()
        }
    });
    emit_status(&app, &ctx);
    let fail = |ctx: &AppCtx, app: &AppHandle, msg: String| -> String {
        ctx.tunnel.set_state(|s| {
            s.state = "error".into();
            s.failed_step = Some(s.progress_step.max(1));
            s.error = Some(msg.clone());
        });
        emit_status(app, ctx);
        crate::commands::cleanup_removed_profiles(ctx);
        log_system(app, ctx, format!("Start failed: {msg}"), "error");
        msg
    };

    let resolved: Option<Resolved> = match ctx.datasets.resolve() {
        Some(r) => Some(r),
        None if settings.routing_mode != RoutingMode::Smart => None,
        None => return Err(fail(&ctx, &app, "No Iranian rule-set is available yet. Run 'Update datasets' first.".into())),
    };
    let bin = match find_singbox(&ctx, &settings) {
        Some(b) => b,
        None => {
            return Err(fail(
                &ctx,
                &app,
                "sing-box.exe was not found. Set its path in Settings.".into(),
            ))
        }
    };

    ctx.tunnel.set_state(|s| s.dataset_source = resolved.as_ref().map(|r| r.source.to_string()));
    emit_status(&app, &ctx);
    log_system(&app, &ctx, if direct_only { "Starting direct connection".into() } else { format!("Starting tunnel via \"{}\"", profile.name) }, "info");
    if resolved.as_ref().is_some_and(|r| r.source == "previous") {
        log_system(&app, &ctx, "Active rule-set is invalid; using the previous known-good rule-set", "info");
    }

    if settings.direct_dns.trim() == crate::model::AUTO_DNS {
        // With automatic selection, the best recently tested Iranian resolver; otherwise (or if
        // none was tested) the network's own DNS.
        let tested = settings.dns_auto_direct.then(|| {
            let health = ctx.dns_health.lock().unwrap().clone();
            let current = ctx.dns_in_use.lock().unwrap().clone();
            crate::dnsintel::choose(&settings.dns_resolvers, &health, true, current.as_deref())
        }).flatten();
        let (ip, source) = match tested {
            Some(ip) => (ip, "the best tested Iranian resolver"),
            None => tokio::task::spawn_blocking(resolve_direct_dns).await.unwrap_or_else(|_| (crate::model::FALLBACK_DIRECT_DNS.to_string(), "Iran's national resolver")),
        };
        *ctx.dns_in_use.lock().unwrap() = Some(ip.clone());
        log_system(&app, &ctx, format!("Iranian sites resolve through {ip} ({source})"), "info");
        settings.direct_dns = ip;
    }

    let port = free_local_port().map_err(|e| fail(&ctx, &app, e))?;
    let secret = random_secret();
    let runtime = ctx.dirs.runtime.clone();
    std::fs::create_dir_all(&runtime).map_err(|e| fail(&ctx, &app, format!("Cannot create runtime folder: {e}")))?;
    {
        // Every server's credentials stay out of the logs, not only the active one's.
        let mut all = collect_secrets(&profile, &secret);
        for s in &servers {
            all.extend(collect_secrets(s, &secret).into_iter().skip(1));
        }
        *ctx.tunnel.secrets.lock().unwrap() = all;
    }

    let config_path = runtime.join(CONFIG_FILE);
    let cache_path = runtime.join("cache.db");
    let geoip_path = resolved.as_ref().map(|r| path_str(&r.geoip)).unwrap_or_default();
    let geosite_path = resolved.as_ref().map(|r| path_str(&r.geosite)).unwrap_or_default();
    let (config, trace) = crate::singbox_config::build_config_traced(&GenInput {
        profile: &profile,
        settings: &settings,
        rules: &rules,
        servers: &servers,
        groups: &groups,
        geoip_path: &geoip_path,
        geosite_path: &geosite_path,
        cache_path: &path_str(&cache_path),
        clash_port: port,
        clash_secret: &secret,
    })
    .map_err(|e| fail(&ctx, &app, e))?;
    let body = serde_json::to_vec_pretty(&config).map_err(|e| fail(&ctx, &app, e.to_string()))?;
    write_private(&config_path, &body).map_err(|e| fail(&ctx, &app, e))?;

    // Validate the generated configuration before touching the network stack.
    if let Err(e) = run_check(&bin, &config_path, &ctx.tunnel).await {
        teardown(&ctx, false).await;
        return Err(fail(&ctx, &app, e));
    }

    ctx.tunnel.set_state(|s| s.progress_step = 2);
    emit_status(&app, &ctx);
    write_session(&runtime, None).map_err(|e| fail(&ctx, &app, e))?;
    let mut cmd = Command::new(&bin);
    cmd.arg("run")
        .arg("-c")
        .arg(&config_path)
        .arg("-D")
        .arg(&runtime)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    cmd.creation_flags(CREATE_NO_WINDOW);
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            teardown(&ctx, false).await;
            return Err(fail(&ctx, &app, format!("Could not start sing-box: {e}")));
        }
    };
    if let Some(pid) = child.id() {
        let _ = write_session(&runtime, Some(pid));
    }
    ctx.tunnel.set_state(|s| s.progress_step = 3);
    emit_status(&app, &ctx);
    spawn_log_reader(child.stdout.take(), ctx.clone(), app.clone());
    spawn_log_reader(child.stderr.take(), ctx.clone(), app.clone());

    // Wait until the Clash API answers, the process exits, or 15 seconds pass.
    let client = local_client();
    let mut ready = false;
    for _ in 0..60 {
        if let Ok(Some(status)) = child.try_wait() {
            let msg = format!("sing-box exited during startup (code {})", status.code().unwrap_or(-1));
            if !direct_only { ctx.intel.record_event(&profile.id, crate::intel::EventKind::FailedStart); }
            teardown(&ctx, false).await;
            return Err(fail(&ctx, &app, msg));
        }
        if clash_get(&client, port, &secret, "/version").await.is_ok() {
            ready = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    if !ready {
        let _ = child.start_kill();
        if !direct_only { ctx.intel.record_event(&profile.id, crate::intel::EventKind::FailedStart); }
        teardown(&ctx, false).await;
        return Err(fail(&ctx, &app, "sing-box did not become ready within 15 seconds".into()));
    }

    ctx.tunnel.set_state(|s| s.progress_step = 4);
    emit_status(&app, &ctx);
    *ctx.tunnel.child.lock().await = Some(child);
    *ctx.tunnel.api.lock().unwrap() = Some((port, secret.clone()));
    if !direct_only { ctx.intel.record_event(&profile.id, crate::intel::EventKind::Connected); }
    if !direct_only {
        let mut d = ctx.data.lock().unwrap();
        d.recent_servers.retain(|id| id != &profile.id);
        d.recent_servers.insert(0, profile.id.clone());
        d.recent_servers.truncate(8);
    }
    let (tx, rx) = watch::channel(false);
    *ctx.tunnel.stop.lock().unwrap() = Some(tx);
    ctx.tunnel.set_state(|s| {
        s.state = "connected".into();
        s.connected_at = Some(now_ms());
        s.error = None;
        s.failed_step = None;
    });
    emit_status(&app, &ctx);
    if settings.kill_switch && settings.mode.uses_tun() {
        enable_kill_switch_for(&ctx, &app, bin.clone()).await;
    }
    crate::refresh_tray(&app);
    log_system(&app, &ctx, if direct_only { "Direct connection is active".into() } else { format!("Tunnel connected via \"{}\"", profile.name) }, "info");
    if settings.lan_share {
        let port = settings.lan_port;
        match tokio::task::spawn_blocking(move || crate::system::allow_lan_port(port)).await.unwrap_or_else(|e| Err(e.to_string())) {
            Ok(()) => {
                ctx.tunnel.lan_open.store(port, std::sync::atomic::Ordering::SeqCst);
                ctx.timeline.add(crate::timeline::Cat::Sharing, crate::timeline::Level::Info, format!("Sharing the connection on the local network, port {port}"), None, None);
            }
            Err(e) => {
                ctx.timeline.add(crate::timeline::Cat::Sharing, crate::timeline::Level::Warning, "LAN sharing: the firewall could not be opened, so other devices may not reach LoneShield", None, Some(e.clone()));
                log_system(&app, &ctx, format!("LAN sharing: could not open the firewall: {e}"), "error");
            }
        }
    }

    for w in &trace.warnings {
        log_system(&app, &ctx, format!("Routing: {w}"), "error");
    }
    let has_groups = !trace.groups.is_empty();
    *ctx.tunnel.trace.lock().unwrap() = Some(trace);
    if has_groups {
        tokio::spawn(crate::groups::controller(ctx.clone(), app.clone(), port, secret.clone(), rx.clone()));
    }
    tokio::spawn(monitor_loop(ctx.clone(), app.clone(), port, secret, rx));
    Ok(ctx.tunnel.snapshot())
}

pub async fn disconnect(ctx: Arc<AppCtx>, app: AppHandle) -> Result<TunnelStatus, String> {
    let _busy = ctx.tunnel.acquire()?;
    disable_kill_switch_now(&ctx, &app).await;
    let state = ctx.tunnel.snapshot().state;
    if state == "disconnected" || state == "error" {
        teardown(&ctx, false).await;
        ctx.tunnel.set_state(|s| {
            *s = TunnelStatus { state: "disconnected".into(), ..Default::default() };
        });
        emit_status(&app, &ctx);
        return Ok(ctx.tunnel.snapshot());
    }
    ctx.tunnel.set_state(|s| s.state = "stopping".into());
    if let Some(id) = ctx.tunnel.snapshot().profile_id {
        ctx.intel.record_event(&id, crate::intel::EventKind::Disconnected);
    }
    emit_status(&app, &ctx);
    if let Some(tx) = ctx.tunnel.stop.lock().unwrap().take() {
        let _ = tx.send(true);
    }
    teardown(&ctx, true).await;
    ctx.tunnel.set_state(|s| {
        *s = TunnelStatus { state: "disconnected".into(), ..Default::default() };
    });
    emit_status(&app, &ctx);
    crate::refresh_tray(&app);
    log_system(&app, &ctx, "Tunnel stopped; routes restored", "info");
    Ok(ctx.tunnel.snapshot())
}

/// Stops sing-box (optionally), removes LoneShield-adapter routes, and deletes session files.
async fn teardown(ctx: &Arc<AppCtx>, kill: bool) {
    if kill {
        if let Some(mut child) = ctx.tunnel.child.lock().await.take() {
            let _ = child.start_kill();
            let _ = tokio::time::timeout(Duration::from_secs(5), child.wait()).await;
        }
    } else {
        ctx.tunnel.child.lock().await.take();
    }
    let _ = tokio::task::spawn_blocking(|| netwin::remove_tun_routes(TUN_NAME)).await;
    let runtime = &ctx.dirs.runtime;
    let _ = std::fs::remove_file(runtime.join(SESSION_FILE));
    let _ = std::fs::remove_file(runtime.join(CONFIG_FILE));
    ctx.tunnel.secrets.lock().unwrap().clear();
    *ctx.tunnel.api.lock().unwrap() = None;
    *ctx.tunnel.trace.lock().unwrap() = None;
    ctx.tunnel.conns.lock().unwrap().clear();
    ctx.tunnel.lan_seen.lock().unwrap().clear();
    if ctx.tunnel.lan_open.swap(0, std::sync::atomic::Ordering::SeqCst) != 0 {
        let _ = tokio::task::spawn_blocking(crate::system::remove_lan_rule).await;
        ctx.timeline.add(crate::timeline::Cat::Sharing, crate::timeline::Level::Info, "Stopped sharing the connection on the local network", None, None);
    }
    ctx.groups.clear();
    ctx.analytics.flush(true);
}

/// Called at startup. Cleans up after a crash or forced kill of an earlier run.
pub async fn recover_stale_session(ctx: Arc<AppCtx>) {
    let path = ctx.dirs.runtime.join(SESSION_FILE);
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(_) => return,
    };
    let pid = serde_json::from_str::<Session>(&text).ok().and_then(|s| s.pid);
    let mut notes = Vec::new();
    if let Some(pid) = pid {
        if netwin::is_singbox_pid(pid) {
            let killed = tokio::task::spawn_blocking(move || netwin::kill_pid(pid)).await.unwrap_or(false);
            notes.push(if killed { "stopped an orphaned sing-box process" } else { "could not stop an orphaned sing-box process" });
        }
    }
    let removed = tokio::task::spawn_blocking(|| netwin::remove_tun_routes(TUN_NAME)).await.unwrap_or(Ok(0)).unwrap_or(0);
    // A LAN sharing port left open by the crashed session.
    let _ = tokio::task::spawn_blocking(crate::system::remove_lan_rule).await;
    if removed > 0 {
        notes.push("removed leftover TUN routes");
    }
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(ctx.dirs.runtime.join(CONFIG_FILE));
    let msg = if notes.is_empty() {
        "Found a session from an earlier run and cleaned it up".to_string()
    } else {
        format!("Recovered from an unclean shutdown: {}", notes.join(", "))
    };
    ctx.logs.push(logs::system(msg, "info"));
}

#[derive(Serialize, Deserialize, Default)]
struct Session {
    started_at: u64,
    pid: Option<u32>,
}

fn write_session(runtime: &Path, pid: Option<u32>) -> Result<(), String> {
    let s = Session { started_at: now_ms(), pid };
    let body = serde_json::to_vec(&s).map_err(|e| e.to_string())?;
    std::fs::write(runtime.join(SESSION_FILE), body).map_err(|e| format!("Cannot write session file: {e}"))
}

/// Writes a file that contains credentials: owner-only is enforced by the user profile folder
/// ACL under %APPDATA%; we also avoid leaving the file behind after teardown.
fn write_private(path: &Path, body: &[u8]) -> Result<(), String> {
    std::fs::write(path, body).map_err(|e| format!("Cannot write runtime config: {e}"))
}

fn path_str(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

fn collect_secrets(profile: &Profile, api_secret: &str) -> Vec<String> {
    let mut v = vec![api_secret.to_string()];
    if let Some(u) = &profile.uuid {
        v.push(u.clone());
    }
    if let Some(p) = &profile.password {
        v.push(p.clone());
    }
    v
}

async fn run_check(bin: &Path, config: &Path, tunnel: &Tunnel) -> Result<(), String> {
    let mut cmd = Command::new(bin);
    cmd.arg("check").arg("-c").arg(config).stdin(Stdio::null());
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = tokio::time::timeout(Duration::from_secs(30), cmd.output())
        .await
        .map_err(|_| "sing-box check timed out".to_string())?
        .map_err(|e| format!("Could not run sing-box check: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&out.stderr);
    let detail = stderr
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("unknown error");
    Err(format!("sing-box rejected the configuration: {}", tunnel.redact(detail)))
}

fn spawn_log_reader<R>(stream: Option<R>, ctx: Arc<AppCtx>, app: AppHandle)
where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
{
    let Some(stream) = stream else { return };
    tokio::spawn(async move {
        let mut lines = BufReader::new(stream).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let text = ctx.tunnel.redact(line.trim());
            if text.is_empty() {
                continue;
            }
            let status = if text.contains("ERROR") || text.contains("FATAL") {
                "error"
            } else {
                "info"
            };
            ctx.logs.push(LogEntry {
                id: 0,
                ts: now_ms(),
                kind: "singbox".into(),
                host: String::new(),
                route: String::new(),
                protocol: String::new(),
                status: status.into(),
                duration_ms: None,
                message: text,
            });
            emit_logs(&app);
        }
    });
}

/// Executable name of the process that opened a connection (sing-box `find_process`), or "Unknown".
fn app_name(meta: Option<&serde_json::Value>) -> String {
    let path = meta
        .and_then(|m| m.get("processPath"))
        .and_then(|x| x.as_str())
        .unwrap_or("");
    if path.is_empty() {
        return "Unknown".into();
    }
    Path::new(path)
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Unknown".into())
}

#[derive(Default)]
struct ConnTrack {
    route: String,
    up: u64,
    down: u64,
    log_id: u64,
    start_ms: u64,
    info: ConnInfo,
}

/// One connection as sing-box reports it (Live Connection Inspector). `host` is the name sniffed
/// from the connection (observed); `rule` is the rule sing-box itself says it applied.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct ConnInfo {
    pub id: String,
    pub app: String,
    pub process_path: String,
    /// "tun/tun-in", "mixed/mixed-in", "mixed/lan-in"…
    pub inbound: String,
    pub source: String,
    pub dest_ip: String,
    pub dest_port: String,
    /// Sniffed site name; empty when none was seen.
    pub host: String,
    pub network: String,
    pub route: String,
    pub rule: String,
    pub rule_payload: String,
    /// Outbound chain, target first.
    pub chains: Vec<String>,
    pub start: u64,
    pub up: u64,
    pub down: u64,
    pub up_speed: u64,
    pub down_speed: u64,
    /// Set when it closed.
    pub closed: Option<u64>,
}

/// Recently closed connections kept for the inspector.
const CLOSED_KEEP: usize = 300;

/// Polls the sing-box Clash API once per second: totals and speeds, the per-connection route
/// split, and connection log entries. Also detects unexpected exit of the sing-box process.
async fn monitor_loop(ctx: Arc<AppCtx>, app: AppHandle, port: u16, secret: String, mut stop: watch::Receiver<bool>) {
    let client = local_client();
    let mut ticker = tokio::time::interval(Duration::from_secs(1));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut tracks: HashMap<String, ConnTrack> = HashMap::new();
    let mut base: Option<(u64, u64)> = None;
    let mut last_totals: Option<(u64, u64)> = None;
    let mut last_tick = Instant::now();
    let mut direct = (0u64, 0u64);
    let mut proxied = (0u64, 0u64);
    let mut ticks: u64 = 0;
    let mut apps: HashMap<String, AppAcc> = HashMap::new();
    let mut prev_split: ((u64, u64), (u64, u64)) = ((0, 0), (0, 0));
    let server_id = ctx.tunnel.snapshot().profile_id.unwrap_or_default();
    // Peak download speed carried in the current minute (recorded once a minute).
    let mut peak_down: u64 = 0;

    loop {
        tokio::select! {
            changed = stop.changed() => {
                if changed.is_err() || *stop.borrow() {
                    break;
                }
            }
            _ = ticker.tick() => {}
        }
        if *stop.borrow() {
            break;
        }
        ticks += 1;

        // Detect an unexpected exit of the sing-box process.
        let exited = {
            let mut g = ctx.tunnel.child.lock().await;
            match g.as_mut() {
                Some(c) => c.try_wait().ok().flatten().map(|s| s.code().unwrap_or(-1)),
                None => Some(-1),
            }
        };
        if let Some(code) = exited {
            if ctx.tunnel.snapshot().state != "stopping" {
                let msg = format!("sing-box exited unexpectedly (code {code}). Routes were restored.");
                ctx.intel.record_event(&server_id, crate::intel::EventKind::Dropped);
                ctx.tunnel.set_state(|s| {
                    s.state = "error".into();
                    s.error = Some(msg.clone());
                    s.upload_speed = 0;
                    s.download_speed = 0;
                });
                log_system(&app, &ctx, msg, "error");
                teardown(&ctx, false).await;
                emit_status(&app, &ctx);
                crate::commands::cleanup_removed_profiles(&ctx);
                crate::refresh_tray(&app);
            }
            break;
        }

        let v = match clash_get(&client, port, &secret, "/connections").await {
            Ok(v) => v,
            Err(_) => continue,
        };
        let now = Instant::now();
        let elapsed = now.duration_since(last_tick).as_secs_f64().max(0.001);
        last_tick = now;

        let up_total = v.get("uploadTotal").and_then(|x| x.as_u64()).unwrap_or(0);
        let down_total = v.get("downloadTotal").and_then(|x| x.as_u64()).unwrap_or(0);
        let (b_up, b_down) = *base.get_or_insert((up_total, down_total));
        let total_up = up_total.saturating_sub(b_up);
        let total_down = down_total.saturating_sub(b_down);
        let (speed_up, speed_down) = match last_totals {
            Some((lu, ld)) => (
                (up_total.saturating_sub(lu) as f64 / elapsed) as u64,
                (down_total.saturating_sub(ld) as f64 / elapsed) as u64,
            ),
            None => (0, 0),
        };
        last_totals = Some((up_total, down_total));

        let empty = Vec::new();
        let conns = v.get("connections").and_then(|c| c.as_array()).unwrap_or(&empty);
        let mut seen: Vec<String> = Vec::with_capacity(conns.len());
        let mut open_counts: HashMap<String, (u32, u32)> = HashMap::new();
        let mut open_hosts: HashMap<(String, String), u32> = HashMap::new();
        // This second's bytes per program, by route, for analytics and per-app speeds.
        let mut second: HashMap<String, crate::analytics::Tick> = HashMap::new();
        let mut outbound_of: HashMap<String, String> = HashMap::new();
        for c in conns {
            let id = c.get("id").and_then(|x| x.as_str()).unwrap_or("").to_string();
            if id.is_empty() {
                continue;
            }
            let is_direct = c
                .get("chains")
                .and_then(|x| x.as_array())
                .map(|a| a.iter().any(|s| s.as_str() == Some("direct")))
                .unwrap_or(false);
            let route = if is_direct { "DIRECT" } else { "PROXY" };
            let up = c.get("upload").and_then(|x| x.as_u64()).unwrap_or(0);
            let down = c.get("download").and_then(|x| x.as_u64()).unwrap_or(0);
            let meta = c.get("metadata");
            let track = tracks.entry(id.clone()).or_insert_with(|| {
                let host = meta
                    .and_then(|m| m.get("host").and_then(|x| x.as_str()))
                    .filter(|h| !h.is_empty())
                    .or_else(|| meta.and_then(|m| m.get("destinationIP").and_then(|x| x.as_str())))
                    .unwrap_or("unknown")
                    .to_string();
                let network = meta.and_then(|m| m.get("network")).and_then(|x| x.as_str()).unwrap_or("").to_uppercase();
                let port_s = meta.and_then(|m| m.get("destinationPort")).map(|p| p.to_string().trim_matches('"').to_string()).unwrap_or_default();
                let start_ms = c
                    .get("start")
                    .and_then(|x| x.as_str())
                    .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                    .map(|d| d.timestamp_millis() as u64)
                    .unwrap_or_else(now_ms);
                let log_id = ctx.logs.push(LogEntry {
                    id: 0,
                    ts: start_ms,
                    kind: "connection".into(),
                    host,
                    route: route.into(),
                    protocol: format!("{network}/{port_s}").trim_end_matches('/').to_string(),
                    status: "active".into(),
                    duration_ms: None,
                    message: String::new(),
                });
                let m = |k: &str| meta.and_then(|m| m.get(k)).map(|x| x.as_str().map(str::to_string).unwrap_or_else(|| x.to_string())).unwrap_or_default();
                let info = ConnInfo {
                    id: id.clone(),
                    app: app_name(meta),
                    process_path: m("processPath"),
                    inbound: m("type"),
                    source: format!("{}:{}", m("sourceIP"), m("sourcePort")),
                    dest_ip: m("destinationIP"),
                    dest_port: m("destinationPort"),
                    host: m("host"),
                    network: m("network"),
                    route: route.into(),
                    rule: c.get("rule").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                    rule_payload: c.get("rulePayload").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                    chains: c.get("chains").and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_default(),
                    start: start_ms,
                    ..Default::default()
                };
                if info.inbound.ends_with(crate::singbox_config::LAN_TAG) {
                    let device = info.source.rsplit_once(':').map(|(ip, _)| ip.to_string()).unwrap_or_default();
                    if !device.is_empty() && ctx.tunnel.lan_seen.lock().unwrap().insert(device.clone()) {
                        ctx.timeline.add(crate::timeline::Cat::Sharing, crate::timeline::Level::Info, format!("Device {device} started using the shared connection"), Some(device), None);
                    }
                }
                ConnTrack { route: route.into(), up: 0, down: 0, log_id, start_ms, info }
            });
            let du = up.saturating_sub(track.up);
            let dd = down.saturating_sub(track.down);
            track.up = up;
            track.down = down;
            track.info.up = up;
            track.info.down = down;
            track.info.up_speed = (du as f64 / elapsed) as u64;
            track.info.down_speed = (dd as f64 / elapsed) as u64;
            if track.route == "DIRECT" {
                direct.0 += du;
                direct.1 += dd;
            } else {
                proxied.0 += du;
                proxied.1 += dd;
            }
            let app = app_name(meta);
            let host = meta
                .and_then(|m| m.get("host").and_then(|x| x.as_str()))
                .filter(|h| !h.is_empty())
                .or_else(|| meta.and_then(|m| m.get("destinationIP").and_then(|x| x.as_str())))
                .unwrap_or("unknown")
                .to_ascii_lowercase();
            {
                let t = second.entry(app.clone()).or_default();
                if track.route == "DIRECT" {
                    t.up_direct += du;
                    t.down_direct += dd;
                } else {
                    t.up_proxy += du;
                    t.down_proxy += dd;
                }
            }
            if !is_direct {
                // The chain lists the outbounds used, from the rule's target to the server.
                if let Some(first) = c.get("chains").and_then(|x| x.as_array()).and_then(|a| a.last()).and_then(|x| x.as_str()) {
                    outbound_of.insert(app.clone(), first.to_string());
                }
            }
            let acc = apps.entry(app.clone()).or_default();
            acc.up += du;
            acc.down += dd;
            let h = acc.hosts.entry(host.clone()).or_default();
            h.up += du;
            h.down += dd;
            h.route = if is_direct { "DIRECT".into() } else { "PROXY".into() };
            *open_hosts.entry((app.clone(), host)).or_insert(0) += 1;
            let counts = open_counts.entry(app).or_insert((0, 0));
            if is_direct {
                counts.0 += 1;
            } else {
                counts.1 += 1;
            }
            seen.push(id);
        }

        // Connections that disappeared are closed in the log.
        let closed: Vec<String> = tracks.keys().filter(|k| !seen.contains(*k)).cloned().collect();
        for id in closed {
            if let Some(t) = tracks.remove(&id) {
                let mut info = t.info.clone();
                info.closed = Some(now_ms());
                info.up_speed = 0;
                info.down_speed = 0;
                {
                    let mut g = ctx.tunnel.closed.lock().unwrap();
                    g.push_front(info);
                    g.truncate(CLOSED_KEEP);
                }
                let duration = now_ms().saturating_sub(t.start_ms);
                ctx.logs.update(t.log_id, |e| {
                    e.status = "closed".into();
                    e.duration_ms = Some(duration);
                });
            }
        }

        if ticks % 15 == 1 {
            let lat = clash_get(
                &client,
                port,
                &secret,
                &format!("/proxies/{}/delay?url={}&timeout=5000", crate::singbox_config::PROXY_TAG, LATENCY_URL),
            )
            .await;
            let measured = lat.as_ref().ok().and_then(|x| x.get("delay")).and_then(|d| d.as_u64());
            ctx.intel.record_round(&server_id, crate::intel::Source::Live, 1, measured.map(|ms| vec![ms as u32]).unwrap_or_default());
            if ticks % 60 == 1 {
                ctx.intel.save();
            }
            ctx.tunnel.set_state(|s| match measured {
                Some(ms) => {
                    s.latency_ms = Some(ms);
                    s.latency_error = None;
                }
                None => {
                    s.latency_ms = None;
                    s.latency_error = Some("Latency probe failed".into());
                }
            });
        }

        {
            let dd = (direct.0 - prev_split.0 .0, direct.1 - prev_split.0 .1);
            let pp = (proxied.0 - prev_split.1 .0, proxied.1 - prev_split.1 .1);
            prev_split = (direct, proxied);
            crate::record_traffic(&ctx, dd, pp);
            if ticks % 60 == 0 {
                let _ = ctx.save();
            }
        }
        peak_down = peak_down.max(speed_down);
        if ticks % 60 == 0 {
            // Only minutes that carried real traffic say something about the server's speed.
            if peak_down >= 64 * 1024 {
                ctx.intel.record_speed(&server_id, crate::intel::Source::Live, Some(peak_down), None);
            }
            peak_down = 0;
        }
        let mut app_list: Vec<AppUsage> = apps
            .iter()
            .map(|(name, acc)| {
                let (direct_n, proxy_n) = open_counts.get(name).copied().unwrap_or((0, 0));
                let route = match (direct_n > 0, proxy_n > 0) {
                    (true, true) => "MIXED",
                    (true, false) => "DIRECT",
                    _ => "PROXY",
                };
                let mut hosts: Vec<HostUsage> = acc
                    .hosts
                    .iter()
                    .map(|(host, h)| HostUsage {
                        host: host.clone(),
                        route: h.route.clone(),
                        up: h.up,
                        down: h.down,
                        open: open_hosts.get(&(name.clone(), host.clone())).copied().unwrap_or(0),
                    })
                    .collect();
                hosts.sort_by(|a, b| (b.open > 0).cmp(&(a.open > 0)).then((b.up + b.down).cmp(&(a.up + a.down))));
                hosts.truncate(HOSTS_PER_APP);
                let t = second.get(name).copied().unwrap_or_default();
                AppUsage {
                    name: name.clone(),
                    route: route.into(),
                    up: acc.up,
                    down: acc.down,
                    direct: direct_n,
                    proxy: proxy_n,
                    hosts,
                    down_speed: ((t.down_direct + t.down_proxy) as f64 / elapsed) as u64,
                    up_speed: ((t.up_direct + t.up_proxy) as f64 / elapsed) as u64,
                    outbound: outbound_of.get(name).cloned(),
                }
            })
            .collect();
        app_list.sort_by(|a, b| (b.up + b.down).cmp(&(a.up + a.down)));
        app_list.truncate(30);
        // Per-app analytics: one call per second with what was measured above.
        let analytics_settings = ctx.data.lock().unwrap().settings.analytics.clone();
        for alert in ctx.analytics.add_second(&second, &analytics_settings, now_ms()) {
            ctx.timeline.add(crate::timeline::Cat::Usage, crate::timeline::Level::Warning, alert.title.clone(), None, Some(alert.body.clone()));
            crate::notify::event(&ctx, crate::notify::Kind::Usage, alert.title, alert.body);
        }
        ctx.analytics.flush(false);

        ctx.tunnel.set_state(|s| {
            s.upload_speed = speed_up;
            s.download_speed = speed_down;
            s.total_upload = total_up;
            s.total_download = total_down;
            s.direct_upload = direct.0;
            s.direct_download = direct.1;
            s.proxy_upload = proxied.0;
            s.proxy_download = proxied.1;
            s.active_connections = tracks.len();
        });
        *ctx.tunnel.conns.lock().unwrap() = tracks.values().map(|t| t.info.clone()).collect();
        ctx.tunnel.set_state(|s| {
            s.apps = app_list;
        });
        emit_status(&app, &ctx);
        emit_logs(&app);
    }
}

/// Relay delay of one profile: a short-lived sing-box with only that proxy outbound is started,
/// and its Clash API measures a real request through the proxy (the same test the tunnel uses).
/// It has no TUN and no inbound, so it needs no administrator rights and does not touch routes.
pub async fn relay_delay(profile: &Profile, bin: &Path, runtime: &Path) -> Result<u64, String> {
    let latencies = relay_probe(profile, bin, runtime, 1).await?;
    latencies
        .first()
        .copied()
        .flatten()
        .map(u64::from)
        .ok_or_else(|| "No response through the proxy (timeout)".to_string())
}

/// `attempts` requests through `profile` in one short-lived sing-box: the latency of each, or
/// `None` for a request that got no answer. Errors only when the test itself could not run.
pub async fn relay_probe(profile: &Profile, bin: &Path, runtime: &Path, attempts: u32) -> Result<Vec<Option<u32>>, String> {
    with_test_core(profile, bin, runtime, false, |port, secret, _| async move {
        let client = local_client_for(Duration::from_secs(7));
        let path = format!("/proxies/{}/delay?url={}&timeout=5000", crate::singbox_config::PROXY_TAG, LATENCY_URL);
        let mut out = Vec::with_capacity(attempts as usize);
        for _ in 0..attempts.max(1) {
            let ms = clash_get(&client, port, &secret, &path)
                .await
                .ok()
                .and_then(|v| v.get("delay").and_then(|d| d.as_u64()))
                .map(|d| d as u32);
            out.push(ms);
        }
        Ok(out)
    })
    .await
}

/// Real download and upload through `profile`: bytes per second of each, or why it failed.
pub async fn speed_test(profile: &Profile, bin: &Path, runtime: &Path) -> Result<(Option<u64>, Option<u64>, Option<String>), String> {
    with_test_core(profile, bin, runtime, true, |_, _, inbound| async move {
        let inbound = inbound.ok_or("The speed test could not open its local port")?;
        let proxy = reqwest::Proxy::all(format!("http://127.0.0.1:{inbound}")).map_err(|e| e.to_string())?;
        let client = reqwest::Client::builder()
            .proxy(proxy)
            .timeout(Duration::from_secs(25))
            .user_agent("LoneShield")
            .build()
            .map_err(|e| e.to_string())?;
        let mut problem = None;
        // Download: up to 25 MB, stopped after 10 seconds; the rate counts what arrived.
        let down = async {
            let started = Instant::now();
            let mut resp = client.get(SPEED_DOWN_URL).send().await.map_err(|e| e.without_url().to_string())?;
            if !resp.status().is_success() {
                return Err(format!("download test answered HTTP {}", resp.status().as_u16()));
            }
            let mut got: u64 = 0;
            while let Ok(Some(chunk)) = resp.chunk().await {
                got += chunk.len() as u64;
                if started.elapsed() > Duration::from_secs(10) {
                    break;
                }
            }
            let secs = started.elapsed().as_secs_f64().max(0.05);
            if got < 200_000 {
                return Err("too little data arrived to measure".into());
            }
            Ok((got as f64 / secs) as u64)
        }
        .await;
        let down = match down {
            Ok(v) => Some(v),
            Err(e) => {
                problem = Some(format!("Download: {e}"));
                None
            }
        };
        // Upload: 4 MB.
        let up = async {
            let body = vec![0u8; 4 * 1024 * 1024];
            let started = Instant::now();
            let resp = client.post(SPEED_UP_URL).body(body).send().await.map_err(|e| e.without_url().to_string())?;
            if !resp.status().is_success() {
                return Err(format!("upload test answered HTTP {}", resp.status().as_u16()));
            }
            Ok((4.0 * 1024.0 * 1024.0 / started.elapsed().as_secs_f64().max(0.05)) as u64)
        }
        .await;
        let up = match up {
            Ok(v) => Some(v),
            Err(e) => {
                problem = Some(match problem {
                    Some(p) => format!("{p}; Upload: {e}"),
                    None => format!("Upload: {e}"),
                });
                None
            }
        };
        Ok((down, up, problem))
    })
    .await
}

const SPEED_DOWN_URL: &str = "https://speed.cloudflare.com/__down?bytes=25000000";
const SPEED_UP_URL: &str = "https://speed.cloudflare.com/__up";

fn local_client_for(timeout: Duration) -> reqwest::Client {
    reqwest::Client::builder().no_proxy().timeout(timeout).build().expect("local HTTP client")
}

/// Runs `work` against a short-lived sing-box with only `profile`'s outbound, its Clash API and,
/// with `inbound`, a local HTTP/SOCKS port. No TUN: no administrator rights, no route changes.
pub(crate) async fn with_test_core<F, Fut, T>(profile: &Profile, bin: &Path, runtime: &Path, inbound: bool, work: F) -> Result<T, String>
where
    F: FnOnce(u16, String, Option<u16>) -> Fut,
    Fut: std::future::Future<Output = Result<T, String>>,
{
    let dir = runtime.join("tests");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Cannot create test folder: {e}"))?;
    let port = free_local_port()?;
    let inbound_port = if inbound { Some(free_local_port()?) } else { None };
    let secret = random_secret();
    let path = dir.join(format!("relay-{}-{}.json", profile.id, port));
    let config = crate::singbox_config::build_test_config(profile, port, &secret, &path_str(&dir.join("unused.db")), inbound_port)?;
    let body = serde_json::to_vec_pretty(&config).map_err(|e| e.to_string())?;
    std::fs::write(&path, body).map_err(|e| format!("Cannot write test config: {e}"))?;
    let result = match start_test_core(&path, &dir, bin, port, &secret, profile).await {
        Ok(mut child) => {
            let r = work(port, secret.clone(), inbound_port).await;
            let _ = child.start_kill();
            let _ = tokio::time::timeout(Duration::from_secs(5), child.wait()).await;
            r
        }
        Err(e) => Err(e),
    };
    let _ = std::fs::remove_file(&path);
    result
}

/// Like [`with_test_core`] for the direct path: a short-lived sing-box with only a direct
/// outbound (bound to the physical adapter) and a local port, so a test leaves exactly as direct
/// traffic does, whatever tunnel is running. `work` gets the local port, then the Clash API port
/// and secret (for delay probes on the direct outbound).
pub(crate) async fn with_direct_core<F, Fut, T>(bin: &Path, runtime: &Path, work: F) -> Result<T, String>
where
    F: FnOnce(u16, u16, String) -> Fut,
    Fut: std::future::Future<Output = Result<T, String>>,
{
    let dir = runtime.join("tests");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Cannot create test folder: {e}"))?;
    let (port, inbound, secret) = (free_local_port()?, free_local_port()?, random_secret());
    let path = dir.join(format!("direct-{port}.json"));
    let config = serde_json::json!({
        "log": { "level": "error" },
        "inbounds": [{ "type": "mixed", "tag": "test-in", "listen": "127.0.0.1", "listen_port": inbound }],
        "outbounds": [{ "type": "direct", "tag": crate::singbox_config::DIRECT_TAG }],
        "route": { "auto_detect_interface": true, "final": crate::singbox_config::DIRECT_TAG },
        "experimental": { "clash_api": { "external_controller": format!("127.0.0.1:{port}"), "secret": secret } }
    });
    std::fs::write(&path, serde_json::to_vec(&config).map_err(|e| e.to_string())?).map_err(|e| format!("Cannot write test config: {e}"))?;
    let placeholder = Profile { id: "direct".into(), name: "Direct".into(), protocol: crate::model::Protocol::Trojan, server: "direct".into(), port: 1, uuid: None, flow: None, password: None, method: None, transport: Default::default(), tls: Default::default(), subscription_id: None, created_at: 0 };
    let result = match start_test_core(&path, &dir, bin, port, &secret, &placeholder).await {
        Ok(mut child) => {
            let r = work(inbound, port, secret.clone()).await;
            let _ = child.start_kill();
            let _ = tokio::time::timeout(Duration::from_secs(5), child.wait()).await;
            r
        }
        Err(e) => Err(e),
    };
    let _ = std::fs::remove_file(&path);
    result
}

async fn start_test_core(path: &Path, dir: &Path, bin: &Path, port: u16, secret: &str, profile: &Profile) -> Result<Child, String> {
    // Validate first, so a broken profile reports sing-box's own message.
    let mut check = Command::new(bin);
    check.arg("check").arg("-c").arg(path).stdin(Stdio::null());
    check.creation_flags(CREATE_NO_WINDOW);
    let out = tokio::time::timeout(Duration::from_secs(20), check.output())
        .await
        .map_err(|_| "sing-box check timed out".to_string())?
        .map_err(|e| format!("Could not run sing-box: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let detail = stderr.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("unknown error");
        return Err(redact_with(detail, &collect_secrets(profile, secret)));
    }

    let mut cmd = Command::new(bin);
    cmd.arg("run").arg("-c").arg(path).arg("-D").arg(dir).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).kill_on_drop(true);
    cmd.creation_flags(CREATE_NO_WINDOW);
    let mut child = cmd.spawn().map_err(|e| format!("Could not start sing-box: {e}"))?;

    let client = local_client();
    for _ in 0..40 {
        if child.try_wait().ok().flatten().is_some() {
            break;
        }
        if clash_get(&client, port, secret, "/version").await.is_ok() {
            return Ok(child);
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    let _ = child.start_kill();
    let _ = tokio::time::timeout(Duration::from_secs(5), child.wait()).await;
    Err("The relay test did not start".to_string())
}

const KILL_SWITCH_FILE: &str = "killswitch.json";

fn kill_switch_path(ctx: &AppCtx) -> PathBuf {
    ctx.dirs.runtime.join(KILL_SWITCH_FILE)
}

/// Called at startup: if a previous run left the kill switch on, restore the firewall defaults so
/// the machine is not left without network access.
pub async fn recover_kill_switch(ctx: Arc<AppCtx>) {
    let path = kill_switch_path(&ctx);
    if !path.exists() {
        return;
    }
    let result = tokio::task::spawn_blocking(move || crate::system::disable_kill_switch(&path))
        .await
        .unwrap_or(Err("task failed".into()));
    let msg = match result {
        Ok(()) => "Restored firewall defaults left by the kill switch in an earlier run".to_string(),
        Err(e) => format!("Could not restore firewall defaults from an earlier run: {e}"),
    };
    ctx.logs.push(logs::system(msg, "info"));
}

/// Enables the kill switch for a running tunnel. Failure is logged; the tunnel keeps running.
pub async fn enable_kill_switch_for(ctx: &Arc<AppCtx>, app: &AppHandle, bin: PathBuf) {
    let path = kill_switch_path(ctx);
    let loneshield = std::env::current_exe().unwrap_or_default();
    let result = tokio::task::spawn_blocking(move || {
        crate::system::enable_kill_switch(&path, &bin, &loneshield, TUN_NAME)
    })
    .await
    .unwrap_or(Err("task failed".into()));
    match result {
        Ok(()) => {
            ctx.tunnel.set_state(|s| s.kill_switch_error = None);
            log_system(app, ctx, "Kill switch enabled: non-tunnel traffic is blocked", "info");
        }
        Err(e) => {
            ctx.tunnel.set_state(|s| s.kill_switch_error = Some(e.clone()));
            log_system(app, ctx, format!("Kill switch not enabled: {e}"), "error");
        }
    }
}

/// Restores firewall defaults if the kill switch is active.
pub async fn disable_kill_switch_now(ctx: &Arc<AppCtx>, app: &AppHandle) {
    let path = kill_switch_path(ctx);
    if !path.exists() {
        return;
    }
    let p = path.clone();
    let result = tokio::task::spawn_blocking(move || crate::system::disable_kill_switch(&p))
        .await
        .unwrap_or(Err("task failed".into()));
    match result {
        Ok(()) => log_system(app, ctx, "Kill switch disabled; firewall defaults restored", "info"),
        Err(e) => log_system(app, ctx, format!("Could not restore firewall defaults: {e}"), "error"),
    }
}
