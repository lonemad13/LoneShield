//! Core tunnel supervisor: manages sing-box lifecycle, 4-step startup progress,
//! Clash API live monitoring, decoupled periodic latency probes, UTF-8 safe secret redaction,
//! generation-guarded async tasks, and unclean-exit crash recovery.

pub mod clash_api;
pub mod datasets;
pub mod diagnostics;
pub mod probe;
pub mod singbox;

use crate::core::clash_api::{probe_proxy_delay, AppStats, ClashMonitor};
use crate::core::datasets::DatasetManager;
use crate::core::probe::{measure_socks5_http_rtt, pick_two_free_ports};
use crate::core::singbox::{
    compile_tunnel_config, validate_node_for_singbox, CompileInput, MAX_URLTEST_NODES,
    OUTBOUND_PROXY, PROBE_AUTH_USER, TUN_ADAPTER_NAME,
};
use crate::service::logbook::Logbook;
use crate::state::{
    new_id, now_ms, AppPaths, AppSettings, RoutingMode, RoutingRule, ServerNode, TunnelMode,
    AUTO_DNS, FALLBACK_DIRECT_DNS,
};
use crate::win::{
    firewall, is_elevated, is_singbox_pid, kill_pid, proxy, remove_tun_routes,
    resolve_physical_dns, CREATE_NO_WINDOW,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::watch;

pub type TrafficCallback = Arc<dyn Fn((u64, u64), (u64, u64)) + Send + Sync>;
pub type NotifyCallback = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionState {
    Disconnected,
    Starting,
    Connected,
    Reconnecting,
    Stopping,
    Error,
}

impl ConnectionState {
    pub fn is_active(self) -> bool {
        matches!(
            self,
            ConnectionState::Starting
                | ConnectionState::Connected
                | ConnectionState::Reconnecting
                | ConnectionState::Stopping
        )
    }
}

#[derive(Clone, Debug)]
pub struct TunnelSnapshot {
    pub state: ConnectionState,
    /// 1..=4 during `Starting`
    pub start_step: u8,
    pub failed_step: Option<u8>,
    pub server_id: Option<String>,
    pub server_name: String,
    pub server_address: String,
    #[allow(dead_code)]
    pub protocol: String,
    pub tunnel_mode: TunnelMode,
    pub routing_mode: RoutingMode,
    pub error: Option<String>,
    pub connected_at_ms: Option<u64>,
    pub latency_ms: Option<u64>,
    pub consecutive_probe_failures: u32,
    pub up_speed_bps: u64,
    pub down_speed_bps: u64,
    pub direct_up_total: u64,
    pub direct_down_total: u64,
    pub proxy_up_total: u64,
    pub proxy_down_total: u64,
    pub open_connections: usize,
    pub apps: Vec<AppStats>,
    pub kill_switch_engaged: bool,
    pub system_proxy_engaged: bool,
    pub active_direct_dns: Option<String>,
    pub auto_select_active: bool,
    pub urltest_count: usize,
    pub lan_config_signature: Option<String>,
    pub lan_firewall_open: bool,
    pub config_fingerprint: Option<String>,
}

impl Default for TunnelSnapshot {
    fn default() -> Self {
        Self {
            state: ConnectionState::Disconnected,
            start_step: 0,
            failed_step: None,
            server_id: None,
            server_name: String::new(),
            server_address: String::new(),
            protocol: String::new(),
            tunnel_mode: TunnelMode::Vpn,
            routing_mode: RoutingMode::Smart,
            error: None,
            connected_at_ms: None,
            latency_ms: None,
            consecutive_probe_failures: 0,
            up_speed_bps: 0,
            down_speed_bps: 0,
            direct_up_total: 0,
            direct_down_total: 0,
            proxy_up_total: 0,
            proxy_down_total: 0,
            open_connections: 0,
            apps: Vec::new(),
            kill_switch_engaged: false,
            system_proxy_engaged: false,
            active_direct_dns: None,
            auto_select_active: false,
            urltest_count: 0,
            lan_config_signature: None,
            lan_firewall_open: false,
            config_fingerprint: None,
        }
    }
}

/// Computes a stable SHA-256 fingerprint of all settings & rules that affect a running
/// sing-box tunnel configuration (excluding UI-only preferences and live-toggled Kill Switch).
pub fn compute_config_fingerprint(settings: &AppSettings, rules: &[RoutingRule]) -> String {
    let payload = serde_json::json!({
        "tunnel_mode": settings.tunnel_mode,
        "routing_mode": settings.routing_mode,
        "rule_priority": settings.rule_priority,
        "enabled_packs": settings.enabled_packs,
        "proxy_port": settings.proxy_port,
        "system_proxy": settings.system_proxy,
        "mtu": settings.mtu,
        "direct_dns": settings.direct_dns.trim(),
        "proxy_dns": settings.proxy_dns.trim(),
        "proxy_dns_protocol": settings.proxy_dns_protocol,
        "dns_private": settings.dns_private,
        "block_ipv6_leaks": settings.block_ipv6_leaks,
        "tls_fragment_default": settings.tls_fragment_default,
        "auto_select_fastest": settings.auto_select_fastest,
        "ping_test_url": settings.ping_test_url.trim(),
        "games": settings.games,
        "lan_share": settings.lan_share,
        "lan_port": settings.lan_port,
        "lan_auth": settings.lan_auth,
        "lan_user": settings.lan_user,
        "lan_password": settings.lan_password,
        "log_level": settings.log_level,
        "rules": rules,
    });
    let bytes = serde_json::to_vec(&payload).unwrap_or_default();
    hex::encode(Sha256::digest(&bytes))
}

#[derive(Serialize, Deserialize)]
struct SessionMarker {
    pid: Option<u32>,
    started_at: u64,
    uses_tun: bool,
}

struct RunningCore {
    child: tokio::process::Child,
    stop_tx: watch::Sender<bool>,
}

pub struct CoreSupervisor {
    snapshot: Mutex<TunnelSnapshot>,
    running: tokio::sync::Mutex<Option<RunningCore>>,
    secrets: Mutex<Vec<String>>,
    busy: AtomicBool,
    generation: AtomicU64,
    recovery_lock: tokio::sync::Mutex<()>,
}

impl Default for CoreSupervisor {
    fn default() -> Self {
        Self {
            snapshot: Mutex::new(TunnelSnapshot::default()),
            running: tokio::sync::Mutex::new(None),
            secrets: Mutex::new(Vec::new()),
            busy: AtomicBool::new(false),
            generation: AtomicU64::new(0),
            recovery_lock: tokio::sync::Mutex::new(()),
        }
    }
}

struct BusyGuard<'a>(&'a AtomicBool);
impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Redacts credentials and truncates safely at a UTF-8 character boundary (never panics on Farsi/Unicode).
pub fn redact_and_truncate(text: &str, secrets: &[String], max_bytes: usize) -> String {
    let mut out = text.to_string();
    for s in secrets.iter().filter(|s| s.len() >= 3) {
        out = out.replace(s.as_str(), "[redacted]");
    }
    if out.len() > max_bytes {
        let mut end = max_bytes;
        while end > 0 && !out.is_char_boundary(end) {
            end -= 1;
        }
        out.truncate(end);
        out.push('…');
    }
    out
}

/// Standalone cleanup used by `--cleanup-network` CLI flag (NSIS installer/uninstaller hook).
pub async fn cleanup_network_standalone(paths: &AppPaths) {
    let session_path = paths.session_file();
    if let Ok(bytes) = std::fs::read(&session_path) {
        if let Ok(marker) = serde_json::from_slice::<SessionMarker>(&bytes) {
            let _ = tokio::task::spawn_blocking(move || {
                if let Some(pid) = marker.pid {
                    if is_singbox_pid(pid) {
                        kill_pid(pid);
                    }
                }
                if marker.uses_tun {
                    remove_tun_routes(TUN_ADAPTER_NAME);
                }
            })
            .await;
        }
        let _ = std::fs::remove_file(&session_path);
    }
    let _ = std::fs::remove_file(paths.config_file());

    let ks_file = paths.killswitch_file();
    if ks_file.exists() && is_elevated() {
        let _ = tokio::task::spawn_blocking(move || firewall::disable_kill_switch(&ks_file)).await;
    }

    let sp_file = paths.sysproxy_file();
    if sp_file.exists() {
        let _ = tokio::task::spawn_blocking(move || proxy::restore_system_proxy(&sp_file)).await;
    }

    let lan_file = paths.lan_firewall_file();
    if lan_file.exists() && is_elevated() {
        let _ = tokio::task::spawn_blocking(move || firewall::remove_lan_rules(&lan_file)).await;
    }
}

impl CoreSupervisor {
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    pub fn snapshot(&self) -> TunnelSnapshot {
        self.snapshot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn update_snapshot(&self, f: impl FnOnce(&mut TunnelSnapshot)) {
        let mut guard = self.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut guard);
    }

    fn redact(&self, text: &str) -> String {
        let secrets = self.secrets.lock().unwrap_or_else(|e| e.into_inner());
        redact_and_truncate(text, &secrets, 600)
    }

    /// Cleans up orphaned sing-box processes, leftover TUN routes, Kill Switch firewall lock,
    /// and WinINET proxy state after an unclean exit. Serialized via `recovery_lock` so
    /// user-triggered `connect()` waits until startup recovery completes.
    pub async fn recover_stale_session(&self, paths: &AppPaths, logbook: &Arc<Logbook>) {
        let _rec_guard = self.recovery_lock.lock().await;

        let session_path = paths.session_file();
        if let Ok(bytes) = std::fs::read(&session_path) {
            if let Ok(marker) = serde_json::from_slice::<SessionMarker>(&bytes) {
                let _ = tokio::task::spawn_blocking(move || {
                    if let Some(pid) = marker.pid {
                        if is_singbox_pid(pid) {
                            kill_pid(pid);
                        }
                    }
                    if marker.uses_tun {
                        remove_tun_routes(TUN_ADAPTER_NAME);
                    }
                })
                .await;
                logbook.push_system("info", "Recovered previous LoneShield session cleanly");
            }
            let _ = std::fs::remove_file(&session_path);
            let _ = std::fs::remove_file(paths.config_file());
        }

        let elevated = is_elevated();

        let ks_file = paths.killswitch_file();
        if ks_file.exists() {
            if elevated {
                let ks_clone = ks_file.clone();
                let res =
                    tokio::task::spawn_blocking(move || firewall::disable_kill_switch(&ks_clone))
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()));
                match res {
                    Ok(()) => logbook.push_system(
                        "info",
                        "Restored Windows Firewall defaults from previous session",
                    ),
                    Err(e) => logbook.push_system(
                        "error",
                        format!("Failed to restore firewall defaults: {e}"),
                    ),
                }
            } else {
                logbook.push_system(
                    "error",
                    "Kill Switch marker detected from previous session — run as Administrator to unlock Windows Firewall.",
                );
            }
        }

        let sp_file = paths.sysproxy_file();
        if sp_file.exists() {
            let sp_clone = sp_file.clone();
            match tokio::task::spawn_blocking(move || proxy::restore_system_proxy(&sp_clone))
                .await
                .unwrap_or_else(|e| Err(e.to_string()))
            {
                Ok(()) => logbook.push_system("info", "Restored Windows system proxy settings"),
                Err(e) => {
                    logbook.push_system("error", format!("Failed to restore system proxy: {e}"))
                }
            }
        }

        let lan_file = paths.lan_firewall_file();
        if lan_file.exists() {
            if elevated {
                let lan_clone = lan_file.clone();
                match tokio::task::spawn_blocking(move || firewall::remove_lan_rules(&lan_clone))
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()))
                {
                    Ok(()) => {
                        logbook.push_system("info", "Cleaned up stale LAN sharing firewall rules")
                    }
                    Err(e) => logbook.push_system(
                        "error",
                        format!("Failed to remove stale LAN firewall rules: {e}"),
                    ),
                }
            } else {
                logbook.push_system(
                    "info",
                    "Stale LAN firewall marker present; administrator rights needed to remove rule.",
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn connect(
        self: &Arc<Self>,
        paths: &AppPaths,
        datasets: &DatasetManager,
        logbook: &Arc<Logbook>,
        node: Option<ServerNode>,
        all_nodes: Vec<ServerNode>,
        settings: AppSettings,
        rules: Vec<RoutingRule>,
        on_traffic: TrafficCallback,
        on_notify: NotifyCallback,
    ) -> Result<(), String> {
        // Wait for startup recovery before touching files, firewall, or routes.
        {
            let _rec = self.recovery_lock.lock().await;
        }

        if self
            .busy
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Err("A connection transition is already in progress".into());
        }
        let _busy_guard = BusyGuard(&self.busy);

        // Keep Kill Switch engaged across TUN+KillSwitch -> TUN+KillSwitch reconnects so
        // there is zero traffic-leak window while switching servers!
        let keep_kill_switch = settings.kill_switch && settings.tunnel_mode.uses_tun();
        self.stop_running_inner(paths, logbook, !keep_kill_switch)
            .await;

        let my_gen = self.generation.fetch_add(1, Ordering::SeqCst) + 1;

        let valid_count = all_nodes
            .iter()
            .filter(|n| validate_node_for_singbox(n).is_ok())
            .count();
        let auto_urltest = settings.auto_select_fastest && valid_count >= 2;
        let urltest_count = if auto_urltest {
            valid_count.min(MAX_URLTEST_NODES)
        } else {
            0
        };
        let effective_single = if settings.auto_select_fastest && valid_count == 1 {
            all_nodes
                .iter()
                .find(|n| validate_node_for_singbox(n).is_ok())
                .cloned()
        } else {
            node.clone()
        };

        // Leave server_name/server_address empty in auto_urltest so the UI localizes them in EN/FA.
        let (server_name, server_addr, proto_label) = if auto_urltest {
            (String::new(), String::new(), "AUTO".to_string())
        } else {
            (
                effective_single
                    .as_ref()
                    .map(|n| n.name.clone())
                    .unwrap_or_default(),
                effective_single
                    .as_ref()
                    .map(|n| n.address_display())
                    .unwrap_or_default(),
                effective_single
                    .as_ref()
                    .map(|n| n.protocol.protocol_label().to_string())
                    .unwrap_or_default(),
            )
        };

        let ks_currently_on = paths.killswitch_file().exists();
        self.update_snapshot(|s| {
            *s = TunnelSnapshot {
                state: ConnectionState::Starting,
                start_step: 1,
                server_id: if auto_urltest {
                    None
                } else {
                    effective_single.as_ref().map(|n| n.id.clone())
                },
                server_name: server_name.clone(),
                server_address: server_addr.clone(),
                protocol: proto_label.clone(),
                tunnel_mode: settings.tunnel_mode,
                routing_mode: settings.routing_mode,
                auto_select_active: auto_urltest,
                urltest_count,
                kill_switch_engaged: ks_currently_on,
                ..Default::default()
            };
        });
        on_notify();

        let uses_tun = settings.tunnel_mode.uses_tun();

        // Step 1: Validate elevation, sing-box binary, datasets, DNS, and generate config.
        if uses_tun && !is_elevated() {
            return self
                .fail_start(
                    1,
                    "Administrator rights are required for VPN/Gaming TUN mode. Run LoneShield as administrator or switch to Proxy mode.",
                    paths,
                    uses_tun,
                    logbook,
                    &on_notify,
                )
                .await;
        }

        let Some(singbox_exe) = paths.find_singbox(&settings.singbox_path) else {
            return self
                .fail_start(
                    1,
                    "sing-box.exe was not found. Install the full LoneShield package or set the sing-box path in Settings.",
                    paths,
                    uses_tun,
                    logbook,
                    &on_notify,
                )
                .await;
        };

        let resolved_ds = if settings.routing_mode == RoutingMode::Smart {
            match datasets.resolve() {
                Ok(ds) => Some(ds),
                Err(e) => {
                    return self
                        .fail_start(1, &e, paths, uses_tun, logbook, &on_notify)
                        .await;
                }
            }
        } else {
            None
        };

        let direct_dns = if settings.direct_dns.trim().eq_ignore_ascii_case(AUTO_DNS) {
            tokio::task::spawn_blocking(|| resolve_physical_dns(TUN_ADAPTER_NAME))
                .await
                .ok()
                .flatten()
                .unwrap_or_else(|| FALLBACK_DIRECT_DNS.to_string())
        } else {
            settings.direct_dns.trim().to_string()
        };

        let (clash_port, probe_port) = match pick_two_free_ports() {
            Ok(ports) => ports,
            Err(e) => {
                return self
                    .fail_start(1, &e, paths, uses_tun, logbook, &on_notify)
                    .await;
            }
        };
        let clash_secret = new_id();

        let mut secrets = vec![clash_secret.clone()];
        if settings.auto_select_fastest {
            for n in &all_nodes {
                n.collect_secrets(&mut secrets);
            }
        } else if let Some(n) = &effective_single {
            n.collect_secrets(&mut secrets);
        }
        if !settings.lan_password.is_empty() {
            secrets.push(settings.lan_password.clone());
        }
        *self.secrets.lock().unwrap_or_else(|e| e.into_inner()) = secrets;

        let config_json = match compile_tunnel_config(&CompileInput {
            node: effective_single.as_ref(),
            all_nodes: &all_nodes,
            settings: &settings,
            rules: &rules,
            datasets: resolved_ds.as_ref(),
            resolved_direct_dns: &direct_dns,
            clash_api_port: clash_port,
            clash_api_secret: &clash_secret,
            probe_port: Some(probe_port),
        }) {
            Ok(v) => v,
            Err(e) => {
                return self
                    .fail_start(1, &e, paths, uses_tun, logbook, &on_notify)
                    .await;
            }
        };

        let config_path = paths.config_file();
        if let Err(e) = std::fs::write(
            &config_path,
            serde_json::to_vec_pretty(&config_json).unwrap_or_default(),
        ) {
            return self
                .fail_start(
                    1,
                    &format!("Cannot write sing-box config: {e}"),
                    paths,
                    uses_tun,
                    logbook,
                    &on_notify,
                )
                .await;
        }

        // Validate config with `sing-box check` (with kill_on_drop so timeout terminates it!)
        let mut check_cmd = tokio::process::Command::new(&singbox_exe);
        check_cmd
            .args(["check", "-c"])
            .arg(&config_path)
            .creation_flags(CREATE_NO_WINDOW)
            .kill_on_drop(true);
        let check_out = tokio::time::timeout(Duration::from_secs(15), check_cmd.output()).await;
        match check_out {
            Ok(Ok(out)) if out.status.success() => {}
            Ok(Ok(out)) => {
                let err_txt = String::from_utf8_lossy(&out.stderr);
                let msg = format!(
                    "sing-box config validation failed: {}",
                    self.redact(err_txt.trim())
                );
                return self
                    .fail_start(1, &msg, paths, uses_tun, logbook, &on_notify)
                    .await;
            }
            Ok(Err(e)) => {
                return self
                    .fail_start(
                        1,
                        &format!("Cannot execute sing-box.exe: {e}"),
                        paths,
                        uses_tun,
                        logbook,
                        &on_notify,
                    )
                    .await;
            }
            Err(_) => {
                return self
                    .fail_start(
                        1,
                        "sing-box config check timed out",
                        paths,
                        uses_tun,
                        logbook,
                        &on_notify,
                    )
                    .await;
            }
        }

        // Step 2: Spawn sing-box core and record session marker
        self.update_snapshot(|s| {
            s.start_step = 2;
            s.active_direct_dns = Some(direct_dns.clone());
        });
        on_notify();

        let _ = write_session_marker(&paths.session_file(), None, uses_tun);

        let mut cmd = tokio::process::Command::new(&singbox_exe);
        cmd.args(["run", "-c"])
            .arg(&config_path)
            .arg("-D")
            .arg(&paths.runtime_dir)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW)
            .kill_on_drop(true);

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                return self
                    .fail_start(
                        2,
                        &format!("Failed to launch sing-box: {e}"),
                        paths,
                        uses_tun,
                        logbook,
                        &on_notify,
                    )
                    .await;
            }
        };

        let _ = write_session_marker(&paths.session_file(), child.id(), uses_tun);

        // Pipe stdout/stderr to logbook with UTF-8 safe secret redaction
        if let Some(stdout) = child.stdout.take() {
            let sup = Arc::clone(self);
            let lb = Arc::clone(logbook);
            tokio::spawn(async move {
                let mut lines = BufReader::new(stdout).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let clean = sup.redact(&line);
                    lb.push_core("info", clean);
                }
            });
        }
        if let Some(stderr) = child.stderr.take() {
            let sup = Arc::clone(self);
            let lb = Arc::clone(logbook);
            tokio::spawn(async move {
                let mut lines = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let clean = sup.redact(&line);
                    let lvl = if clean.contains("ERROR") || clean.contains("FATAL") {
                        "error"
                    } else {
                        "info"
                    };
                    lb.push_core(lvl, clean);
                }
            });
        }

        // Step 3: Wait for Clash API readiness
        self.update_snapshot(|s| s.start_step = 3);
        on_notify();

        let ready_client = match reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_millis(400))
            .build()
        {
            Ok(c) => c,
            Err(e) => {
                let _ = child.kill().await;
                return self
                    .fail_start(
                        3,
                        &format!("Failed to build Clash readiness HTTP client: {e}"),
                        paths,
                        uses_tun,
                        logbook,
                        &on_notify,
                    )
                    .await;
            }
        };

        let mut api_ready = false;
        for _ in 0..60 {
            if let Ok(Some(exit_status)) = child.try_wait() {
                return self
                    .fail_start(
                        3,
                        &format!("sing-box stopped unexpectedly during startup ({exit_status})"),
                        paths,
                        uses_tun,
                        logbook,
                        &on_notify,
                    )
                    .await;
            }
            if let Ok(r) = ready_client
                .get(format!("http://127.0.0.1:{clash_port}/version"))
                .bearer_auth(&clash_secret)
                .send()
                .await
            {
                if r.status().is_success() {
                    api_ready = true;
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }

        if !api_ready {
            let _ = child.kill().await;
            return self
                .fail_start(
                    3,
                    "Timed out waiting for sing-box control API",
                    paths,
                    uses_tun,
                    logbook,
                    &on_notify,
                )
                .await;
        }

        // Step 4: Apply Kill Switch / System Proxy / LAN rules and start background monitors
        self.update_snapshot(|s| s.start_step = 4);
        on_notify();

        let mut ks_engaged = false;
        if settings.kill_switch && uses_tun {
            let app_exe = match std::env::current_exe() {
                Ok(p) => p,
                Err(e) => {
                    let _ = child.kill().await;
                    return self
                        .fail_start(
                            4,
                            &format!("Kill Switch could not locate executable path: {e}"),
                            paths,
                            uses_tun,
                            logbook,
                            &on_notify,
                        )
                        .await;
                }
            };
            let ks_file = paths.killswitch_file();
            let sb_clone = singbox_exe.clone();
            let res = tokio::task::spawn_blocking(move || {
                firewall::enable_kill_switch(&ks_file, &sb_clone, &app_exe, TUN_ADAPTER_NAME)
            })
            .await
            .unwrap_or_else(|e| Err(e.to_string()));
            match res {
                Ok(()) => ks_engaged = true,
                Err(e) => {
                    // Fail closed: never connect silently unprotected when user enabled Kill Switch!
                    let _ = child.kill().await;
                    return self
                        .fail_start(
                            4,
                            &format!("Kill Switch failed to engage (aborted to prevent leaks): {e}"),
                            paths,
                            uses_tun,
                            logbook,
                            &on_notify,
                        )
                        .await;
                }
            }
        }

        let mut sys_proxy_engaged = false;
        if settings.tunnel_mode == TunnelMode::Proxy && settings.system_proxy {
            let sp_file = paths.sysproxy_file();
            let port = settings.proxy_port;
            let res =
                tokio::task::spawn_blocking(move || proxy::enable_system_proxy(&sp_file, port))
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()));
            match res {
                Ok(()) => sys_proxy_engaged = true,
                Err(e) => {
                    logbook.push_system("error", format!("System proxy could not be enabled: {e}"));
                }
            }
        }

        let mut lan_fw_open = false;
        if settings.lan_share {
            if is_elevated() {
                let lan_file = paths.lan_firewall_file();
                let lan_port = settings.lan_port;
                let res =
                    tokio::task::spawn_blocking(move || firewall::allow_lan_port(&lan_file, lan_port))
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()));
                match res {
                    Ok(()) => lan_fw_open = true,
                    Err(e) => {
                        logbook.push_system(
                            "error",
                            format!("LAN firewall rule could not open: {e}"),
                        );
                    }
                }
            } else {
                logbook.push_system(
                    "info",
                    "LAN sharing active without admin rights; allow port manually in Windows Firewall if devices cannot connect.",
                );
            }
        }

        let (stop_tx, stop_rx) = watch::channel(false);
        *self.running.lock().await = Some(RunningCore { child, stop_tx });

        let lan_sig = settings.lan_config_signature();
        let cfg_fp = compute_config_fingerprint(&settings, &rules);
        self.update_snapshot(|s| {
            s.state = ConnectionState::Connected;
            s.start_step = 4;
            s.failed_step = None;
            s.error = None;
            s.connected_at_ms = Some(now_ms());
            s.kill_switch_engaged = ks_engaged;
            s.system_proxy_engaged = sys_proxy_engaged;
            s.auto_select_active = auto_urltest;
            s.urltest_count = urltest_count;
            s.lan_config_signature = lan_sig;
            s.lan_firewall_open = lan_fw_open;
            s.config_fingerprint = Some(cfg_fp);
        });
        let log_target = if auto_urltest {
            format!("Auto (urltest, {urltest_count} servers)")
        } else {
            server_name
        };
        logbook.push_system(
            "info",
            format!(
                "Connected to {} ({:?} / {:?})",
                log_target, settings.tunnel_mode, settings.routing_mode
            ),
        );
        on_notify();

        // Spawn 1-second Clash traffic & process monitor (generation-guarded + biased cancellation)
        let sup_mon = Arc::clone(self);
        let paths_mon = paths.clone();
        let lb_mon = Arc::clone(logbook);
        let notify_mon = Arc::clone(&on_notify);
        let secret_mon = clash_secret.clone();
        let mut stop_mon = stop_rx.clone();
        tokio::spawn(async move {
            let Ok(mut monitor) = ClashMonitor::new(clash_port, secret_mon) else {
                return;
            };
            let mut ticker = tokio::time::interval(Duration::from_secs(1));
            loop {
                tokio::select! {
                    biased;
                    _ = stop_mon.changed() => break,
                    _ = ticker.tick() => {
                        if sup_mon.generation.load(Ordering::SeqCst) != my_gen {
                            break;
                        }
                        let crashed = {
                            let mut guard = sup_mon.running.lock().await;
                            match guard.as_mut() {
                                Some(rc) => matches!(rc.child.try_wait(), Ok(Some(_))),
                                None => true,
                            }
                        };
                        if crashed {
                            sup_mon.handle_unexpected_exit(my_gen, &paths_mon, &lb_mon, &notify_mon).await;
                            break;
                        }
                        let poll_res = tokio::select! {
                            biased;
                            _ = stop_mon.changed() => break,
                            res = monitor.poll_once(&lb_mon) => res,
                        };
                        if sup_mon.generation.load(Ordering::SeqCst) != my_gen {
                            break;
                        }
                        if let Ok(tick) = poll_res {
                            on_traffic(tick.delta_direct, tick.delta_proxy);
                            sup_mon.update_snapshot(|s| {
                                s.up_speed_bps = tick.up_speed_bps;
                                s.down_speed_bps = tick.down_speed_bps;
                                s.direct_up_total = tick.direct_up_total;
                                s.direct_down_total = tick.direct_down_total;
                                s.proxy_up_total = tick.proxy_up_total;
                                s.proxy_down_total = tick.proxy_down_total;
                                s.open_connections = tick.open_connections;
                                s.apps = tick.apps;
                            });
                            notify_mon();
                        }
                    }
                }
            }
        });

        // Spawn decoupled periodic relay latency probe (generation-guarded + biased cancellation)
        // Uses a raw RFC 1928/1929 SOCKS5 keep-alive 1-RTT HTTP 204 probe over the authenticated
        // loopback probe inbound so live Home/Topbar latency matches v2rayN/V2Box Real Delay
        // (and falls back to Clash API if needed).
        {
            let sup_probe = Arc::clone(self);
            let notify_probe = Arc::clone(&on_notify);
            let ping_url = settings.ping_test_url.clone();
            let mut stop_probe = stop_rx;
            tokio::spawn(async move {
                let mut ticker = tokio::time::interval(Duration::from_secs(15));
                loop {
                    tokio::select! {
                        biased;
                        _ = stop_probe.changed() => break,
                        _ = ticker.tick() => {
                            if sup_probe.generation.load(Ordering::SeqCst) != my_gen {
                                break;
                            }
                            let probe_res = tokio::select! {
                                biased;
                                _ = stop_probe.changed() => break,
                                res = async {
                                    if let Ok(ms) = measure_socks5_http_rtt(
                                        probe_port,
                                        Some((PROBE_AUTH_USER, &clash_secret)),
                                        &ping_url,
                                    )
                                    .await
                                    {
                                        return Ok(ms);
                                    }
                                    probe_proxy_delay(
                                        clash_port,
                                        &clash_secret,
                                        OUTBOUND_PROXY,
                                        &ping_url,
                                    )
                                    .await
                                } => res,
                            };
                            if sup_probe.generation.load(Ordering::SeqCst) != my_gen {
                                break;
                            }
                            match probe_res {
                                Ok(ms) => {
                                    sup_probe.update_snapshot(|s| {
                                        s.latency_ms = Some(ms);
                                        s.consecutive_probe_failures = 0;
                                    });
                                }
                                Err(_) => {
                                    sup_probe.update_snapshot(|s| {
                                        s.latency_ms = None;
                                        s.consecutive_probe_failures =
                                            s.consecutive_probe_failures.saturating_add(1);
                                    });
                                }
                            }
                            notify_probe();
                        }
                    }
                }
            });
        }

        Ok(())
    }

    pub async fn disconnect(
        &self,
        paths: &AppPaths,
        logbook: &Arc<Logbook>,
        on_notify: &NotifyCallback,
    ) -> Result<(), String> {
        if self
            .busy
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Err("A connection transition is already in progress".into());
        }
        let _busy_guard = BusyGuard(&self.busy);

        self.update_snapshot(|s| s.state = ConnectionState::Stopping);
        on_notify();

        self.stop_running_inner(paths, logbook, true).await;

        let ks_remaining = paths.killswitch_file().exists();
        self.update_snapshot(|s| {
            *s = TunnelSnapshot {
                state: ConnectionState::Disconnected,
                tunnel_mode: s.tunnel_mode,
                routing_mode: s.routing_mode,
                kill_switch_engaged: ks_remaining,
                ..Default::default()
            };
        });
        logbook.push_system("info", "Disconnected");
        on_notify();
        Ok(())
    }

    async fn handle_unexpected_exit(
        &self,
        expected_gen: u64,
        paths: &AppPaths,
        logbook: &Arc<Logbook>,
        on_notify: &NotifyCallback,
    ) {
        // Ignore stale monitor tasks after a newer connect/disconnect already took over.
        if self.generation.load(Ordering::SeqCst) != expected_gen {
            return;
        }
        // If a connect/disconnect transition already holds `busy`, let it own the state!
        if self
            .busy
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        let _busy_guard = BusyGuard(&self.busy);
        if self.generation.load(Ordering::SeqCst) != expected_gen {
            return;
        }

        // Leave kill switch engaged on crash so traffic does not leak unexpectedly!
        self.stop_running_inner(paths, logbook, false).await;
        let ks_still_on = paths.killswitch_file().exists();
        self.update_snapshot(|s| {
            s.state = ConnectionState::Error;
            s.error = Some("sing-box core exited unexpectedly".into());
            s.up_speed_bps = 0;
            s.down_speed_bps = 0;
            s.open_connections = 0;
            s.kill_switch_engaged = ks_still_on;
        });
        logbook.push_system("error", "sing-box core exited unexpectedly");
        on_notify();
    }

    async fn stop_running_inner(
        &self,
        paths: &AppPaths,
        logbook: &Arc<Logbook>,
        disable_kill_switch: bool,
    ) {
        // Bump generation and signal stop BEFORE killing child so background monitors cancel immediately.
        self.generation.fetch_add(1, Ordering::SeqCst);
        let running = {
            let mut guard = self.running.lock().await;
            if let Some(rc) = guard.as_ref() {
                let _ = rc.stop_tx.send(true);
            }
            guard.take()
        };
        if let Some(mut rc) = running {
            let _ = rc.child.kill().await;
            let _ = tokio::time::timeout(Duration::from_secs(4), rc.child.wait()).await;
        }

        let sp_file = paths.sysproxy_file();
        if sp_file.exists() {
            let sp_clone = sp_file.clone();
            if let Ok(Err(e)) =
                tokio::task::spawn_blocking(move || proxy::restore_system_proxy(&sp_clone)).await
            {
                logbook.push_system("error", format!("Failed to restore system proxy: {e}"));
            }
        }

        let lan_file = paths.lan_firewall_file();
        if lan_file.exists() && is_elevated() {
            let lan_clone = lan_file.clone();
            if let Ok(Err(e)) =
                tokio::task::spawn_blocking(move || firewall::remove_lan_rules(&lan_clone)).await
            {
                logbook.push_system("error", format!("Failed to remove LAN firewall rules: {e}"));
            }
        }

        let ks_file = paths.killswitch_file();
        if disable_kill_switch && ks_file.exists() && is_elevated() {
            let ks_clone = ks_file.clone();
            if let Ok(Err(e)) =
                tokio::task::spawn_blocking(move || firewall::disable_kill_switch(&ks_clone)).await
            {
                logbook.push_system("error", format!("Failed to disable kill switch: {e}"));
            }
        }

        let uses_tun = self.snapshot().tunnel_mode.uses_tun();
        if uses_tun {
            let _ = tokio::task::spawn_blocking(|| remove_tun_routes(TUN_ADAPTER_NAME)).await;
        }

        let _ = std::fs::remove_file(paths.session_file());
        let _ = std::fs::remove_file(paths.config_file());
        self.secrets
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    async fn fail_start(
        &self,
        step: u8,
        msg: &str,
        paths: &AppPaths,
        uses_tun: bool,
        logbook: &Arc<Logbook>,
        on_notify: &NotifyCallback,
    ) -> Result<(), String> {
        let clean = self.redact(msg);
        let _ = std::fs::remove_file(paths.session_file());
        let _ = std::fs::remove_file(paths.config_file());
        self.secrets
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        if uses_tun && step >= 2 {
            let _ = tokio::task::spawn_blocking(|| remove_tun_routes(TUN_ADAPTER_NAME)).await;
        }
        let ks_still_on = paths.killswitch_file().exists();
        self.update_snapshot(|s| {
            s.state = ConnectionState::Error;
            s.failed_step = Some(step);
            s.error = Some(clean.clone());
            s.kill_switch_engaged = ks_still_on;
        });
        logbook.push_system("error", clean.clone());
        on_notify();
        Err(clean)
    }
}

fn write_session_marker(path: &Path, pid: Option<u32>, uses_tun: bool) -> Result<(), String> {
    let marker = SessionMarker {
        pid,
        started_at: now_ms(),
        uses_tun,
    };
    std::fs::write(
        path,
        serde_json::to_vec(&marker).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_safe_redaction_and_truncation_never_panics_on_persian() {
        let persian = "سرور-ایران-".repeat(120) + "secret-uuid-1234";
        let out = redact_and_truncate(&persian, &["secret-uuid-1234".into()], 600);
        assert!(out.ends_with('…'));
        assert!(out.len() <= 604);
    }
}
