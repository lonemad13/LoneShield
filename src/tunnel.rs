//! Tunnel supervisor: owns the sing-box child process, the Clash API monitor, and teardown.
//!
//! State machine: disconnected → starting → connected → stopping → disconnected
//!                                   └──── unexpected exit ──→ error
//!
//! Every connect runs `sing-box check` before the tunnel is started. Teardown removes only the
//! routes that belong to its TUN adapter (named "RouteX" for upgrade compatibility) and deletes
//! the session and runtime config.

use crate::datasets::Resolved;
use crate::logs::{self, LogEntry};
use crate::model::{now_ms, Profile, Settings};
use crate::netwin;
use crate::singbox_config::{build_config, GenInput, TUN_NAME};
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
const LATENCY_URL: &str = "https://www.gstatic.com/generate_204";

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct TunnelStatus {
    /// disconnected | starting | connected | stopping | error
    pub state: String,
    pub profile_id: Option<String>,
    pub profile_name: Option<String>,
    pub error: Option<String>,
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
}

impl Tunnel {
    pub fn new() -> Self {
        Tunnel {
            status: Mutex::new(TunnelStatus { state: "disconnected".into(), ..Default::default() }),
            child: AsyncMutex::new(None),
            stop: Mutex::new(None),
            busy: AtomicBool::new(false),
            secrets: Mutex::new(Vec::new()),
        }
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

    fn set_state(&self, f: impl FnOnce(&mut TunnelStatus)) {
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
    ctx.logs.push(logs::system(message, status));
    emit_logs(app);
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

fn local_client() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(4))
        .build()
        .expect("local HTTP client")
}

async fn clash_get(client: &reqwest::Client, port: u16, secret: &str, path: &str) -> Result<serde_json::Value, String> {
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
            s.error = Some(msg.into());
        });
        emit_status(&app, &ctx);
        return Err(msg.into());
    }

    let (profile, settings, rules) = {
        let d = ctx.data.lock().unwrap();
        let profile = d
            .active_profile_id
            .as_ref()
            .and_then(|id| d.profiles.iter().find(|p| &p.id == id))
            .cloned()
            .ok_or("Select a proxy configuration first")?;
        (profile, d.settings.clone(), d.rules.clone())
    };
    let fail = |ctx: &AppCtx, app: &AppHandle, msg: String| -> String {
        ctx.tunnel.set_state(|s| {
            s.state = "error".into();
            s.error = Some(msg.clone());
        });
        emit_status(app, ctx);
        log_system(app, ctx, format!("Start failed: {msg}"), "error");
        msg
    };

    let resolved: Resolved = match ctx.datasets.resolve() {
        Some(r) => r,
        None => {
            return Err(fail(
                &ctx,
                &app,
                "No Iranian rule-set is available yet. Run 'Update datasets' first.".into(),
            ))
        }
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

    ctx.tunnel.set_state(|s| {
        *s = TunnelStatus {
            state: "starting".into(),
            profile_id: Some(profile.id.clone()),
            profile_name: Some(profile.name.clone()),
            dataset_source: Some(resolved.source.to_string()),
            mode: Some(settings.mode),
            proxy_port: (!settings.mode.uses_tun()).then_some(settings.proxy_port),
            ..Default::default()
        }
    });
    emit_status(&app, &ctx);
    log_system(&app, &ctx, format!("Starting tunnel via \"{}\"", profile.name), "info");
    if resolved.source == "previous" {
        log_system(&app, &ctx, "Active rule-set is invalid; using the previous known-good rule-set", "info");
    }

    let port = free_local_port().map_err(|e| fail(&ctx, &app, e))?;
    let secret = random_secret();
    let runtime = ctx.dirs.runtime.clone();
    std::fs::create_dir_all(&runtime).map_err(|e| fail(&ctx, &app, format!("Cannot create runtime folder: {e}")))?;
    *ctx.tunnel.secrets.lock().unwrap() = collect_secrets(&profile, &secret);

    let config_path = runtime.join(CONFIG_FILE);
    let cache_path = runtime.join("cache.db");
    let config = build_config(&GenInput {
        profile: &profile,
        settings: &settings,
        rules: &rules,
        geoip_path: &path_str(&resolved.geoip),
        geosite_path: &path_str(&resolved.geosite),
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
    spawn_log_reader(child.stdout.take(), ctx.clone(), app.clone());
    spawn_log_reader(child.stderr.take(), ctx.clone(), app.clone());

    // Wait until the Clash API answers, the process exits, or 15 seconds pass.
    let client = local_client();
    let mut ready = false;
    for _ in 0..60 {
        if let Ok(Some(status)) = child.try_wait() {
            let msg = format!("sing-box exited during startup (code {})", status.code().unwrap_or(-1));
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
        teardown(&ctx, false).await;
        return Err(fail(&ctx, &app, "sing-box did not become ready within 15 seconds".into()));
    }

    *ctx.tunnel.child.lock().await = Some(child);
    let (tx, rx) = watch::channel(false);
    *ctx.tunnel.stop.lock().unwrap() = Some(tx);
    ctx.tunnel.set_state(|s| {
        s.state = "connected".into();
        s.connected_at = Some(now_ms());
        s.error = None;
    });
    emit_status(&app, &ctx);
    if settings.kill_switch && settings.mode.uses_tun() {
        enable_kill_switch_for(&ctx, &app, bin.clone()).await;
    }
    crate::refresh_tray(&app);
    log_system(&app, &ctx, format!("Tunnel connected via \"{}\"", profile.name), "info");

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

/// Stops sing-box (optionally), removes the TUN adapter's routes, and deletes session files.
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
}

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
    let mut failed_probes: u8 = 0;
    let mut apps: HashMap<String, AppAcc> = HashMap::new();
    let mut prev_split: ((u64, u64), (u64, u64)) = ((0, 0), (0, 0));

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
                ctx.tunnel.set_state(|s| {
                    s.state = "error".into();
                    s.error = Some(msg.clone());
                    s.upload_speed = 0;
                    s.download_speed = 0;
                });
                log_system(&app, &ctx, msg, "error");
                teardown(&ctx, false).await;
                emit_status(&app, &ctx);
                crate::refresh_tray(&app);
                if ctx.data.lock().unwrap().settings.auto_failover {
                    let failover_ctx = ctx.clone();
                    let failover_app = app.clone();
                    let failed_profile = ctx.tunnel.snapshot().profile_id;
                    tokio::spawn(async move {
                        run_auto_failover(failover_ctx, failover_app, failed_profile).await;
                    });
                }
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
                ConnTrack { route: route.into(), up: 0, down: 0, log_id, start_ms }
            });
            let du = up.saturating_sub(track.up);
            let dd = down.saturating_sub(track.down);
            track.up = up;
            track.down = down;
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
            let healthy = lat.as_ref().ok().and_then(|x| x.get("delay")).and_then(|d| d.as_u64()).is_some();
            if healthy {
                failed_probes = 0;
            } else {
                failed_probes = failed_probes.saturating_add(1);
            }
            ctx.tunnel.set_state(|s| match lat.as_ref().ok().and_then(|x| x.get("delay")).and_then(|d| d.as_u64()) {
                Some(ms) => {
                    s.latency_ms = Some(ms);
                    s.latency_error = None;
                }
                None => {
                    s.latency_ms = None;
                    s.latency_error = Some("Latency probe failed".into());
                }
            });
            if failed_probes >= 2 && ctx.data.lock().unwrap().settings.auto_failover {
                let active_id = ctx.tunnel.snapshot().profile_id;
                let failover_ctx = ctx.clone();
                let failover_app = app.clone();
                tokio::spawn(async move {
                    run_auto_failover(failover_ctx, failover_app, active_id).await;
                });
                break;
            }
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
                AppUsage {
                    name: name.clone(),
                    route: route.into(),
                    up: acc.up,
                    down: acc.down,
                    direct: direct_n,
                    proxy: proxy_n,
                    hosts,
                }
            })
            .collect();
        app_list.sort_by(|a, b| (b.up + b.down).cmp(&(a.up + a.down)));
        app_list.truncate(30);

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
            s.apps = app_list;
        });
        emit_status(&app, &ctx);
        emit_logs(&app);
    }
}

/// Finds a reachable alternate before changing the active connection, then reconnects through it.
async fn run_auto_failover(ctx: Arc<AppCtx>, app: AppHandle, failed_profile: Option<String>) {
    let results = match crate::commands::test_all_profiles_inner(&ctx).await {
        Ok(results) => results,
        Err(e) => {
            finish_failed_failover(&ctx, &app, format!("Automatic failover could not test servers: {e}")).await;
            return;
        }
    };
    let candidate = results
        .into_iter()
        .filter(|r| Some(r.profile_id.as_str()) != failed_profile.as_deref())
        .filter_map(|r| r.latency_ms.map(|ms| (r.profile_id, ms)))
        .min_by_key(|(_, ms)| *ms);
    let Some((profile_id, delay)) = candidate else {
        finish_failed_failover(&ctx, &app, "Automatic failover found no other reachable server".into()).await;
        return;
    };
    if let Err(e) = disconnect(ctx.clone(), app.clone()).await {
        log_system(&app, &ctx, format!("Automatic failover could not stop the current connection: {e}"), "error");
        return;
    }
    {
        let mut data = ctx.data.lock().unwrap();
        if !data.profiles.iter().any(|p| p.id == profile_id) {
            return;
        }
        data.active_profile_id = Some(profile_id.clone());
    }
    if let Err(e) = ctx.save() {
        log_system(&app, &ctx, format!("Automatic failover could not save the selected server: {e}"), "error");
        return;
    }
    let name = ctx.data.lock().unwrap().profiles.iter().find(|p| p.id == profile_id).map(|p| p.name.clone()).unwrap_or_default();
    let message = format!("Server failed; switching to \"{name}\" ({delay} ms)");
    log_system(&app, &ctx, message.clone(), "warning");
    let _ = app.emit("settings-effect", message);
    if let Err(e) = connect(ctx.clone(), app.clone()).await {
        log_system(&app, &ctx, format!("Automatic reconnect failed: {e}"), "error");
    }
}

/// If no replacement is available, stop the unmonitored tunnel and restore normal routing.
async fn finish_failed_failover(ctx: &Arc<AppCtx>, app: &AppHandle, message: String) {
    let _ = disconnect(ctx.clone(), app.clone()).await;
    ctx.tunnel.set_state(|s| {
        s.state = "error".into();
        s.error = Some(message.clone());
        s.upload_speed = 0;
        s.download_speed = 0;
    });
    emit_status(app, ctx);
    log_system(app, ctx, message, "error");
    crate::refresh_tray(app);
}

/// Relay delay of one profile: a short-lived sing-box with only that proxy outbound is started,
/// and its Clash API measures a real request through the proxy (the same test the tunnel uses).
/// It has no TUN and no inbound, so it needs no administrator rights and does not touch routes.
pub async fn relay_delay(profile: &Profile, bin: &Path, runtime: &Path) -> Result<u64, String> {
    let dir = runtime.join("tests");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Cannot create test folder: {e}"))?;
    let port = free_local_port()?;
    let secret = random_secret();
    let path = dir.join(format!("relay-{}.json", profile.id));
    let config = crate::singbox_config::build_test_config(profile, port, &secret, &path_str(&dir.join("unused.db")))?;
    let body = serde_json::to_vec_pretty(&config).map_err(|e| e.to_string())?;
    std::fs::write(&path, body).map_err(|e| format!("Cannot write test config: {e}"))?;

    let result = relay_delay_run(&path, &dir, bin, port, &secret, profile).await;
    let _ = std::fs::remove_file(&path);
    result
}

async fn relay_delay_run(path: &Path, dir: &Path, bin: &Path, port: u16, secret: &str, profile: &Profile) -> Result<u64, String> {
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
    let mut ready = false;
    for _ in 0..40 {
        if child.try_wait().ok().flatten().is_some() {
            break;
        }
        if clash_get(&client, port, secret, "/version").await.is_ok() {
            ready = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    let result = if !ready {
        Err("The relay test did not start".to_string())
    } else {
        let path = format!("/proxies/{}/delay?url={}&timeout=5000", crate::singbox_config::PROXY_TAG, LATENCY_URL);
        match clash_get(&client, port, secret, &path).await {
            Ok(v) => v
                .get("delay")
                .and_then(|d| d.as_u64())
                .ok_or_else(|| "No delay in the answer".to_string()),
            Err(_) => Err("No response through the proxy (timeout)".to_string()),
        }
    };
    let _ = child.start_kill();
    let _ = tokio::time::timeout(Duration::from_secs(5), child.wait()).await;
    result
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
    let routex = std::env::current_exe().unwrap_or_default();
    let result = tokio::task::spawn_blocking(move || {
        crate::system::enable_kill_switch(&path, &bin, &routex, TUN_NAME)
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
