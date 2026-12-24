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
use crate::platform::{
    can_use_kill_switch, can_use_tun, configure_tokio_command, firewall, is_elevated,
    is_singbox_pid, kill_pid, proxy, remove_tun_routes, resolve_physical_dns, singbox_binary_name,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashSet, VecDeque};
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::sync::{watch, Notify};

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
    pub apps: Arc<Vec<AppStats>>,
    pub kill_switch_engaged: bool,
    pub system_proxy_engaged: bool,
    #[allow(dead_code)]
    pub active_direct_dns: Option<String>,
    pub auto_select_active: bool,
    pub urltest_count: usize,
    pub lan_config_signature: Option<String>,
    pub lan_firewall_open: bool,
    pub active_proxy_port: Option<u16>,
    pub split_whitelist_active: bool,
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
            apps: Arc::new(Vec::new()),
            kill_switch_engaged: false,
            system_proxy_engaged: false,
            active_direct_dns: None,
            auto_select_active: false,
            urltest_count: 0,
            lan_config_signature: None,
            lan_firewall_open: false,
            active_proxy_port: None,
            split_whitelist_active: false,
            config_fingerprint: None,
        }
    }
}

/// Computes a stable, order-independent SHA-256 fingerprint of all settings, rules, active
/// server definitions, and datasets that affect a running sing-box tunnel configuration.
pub fn compute_config_fingerprint(
    settings: &AppSettings,
    rules: &[RoutingRule],
    active_server: Option<&ServerNode>,
    all_servers: &[ServerNode],
    dataset_sig: Option<&str>,
) -> String {
    let mut packs = settings.enabled_packs.clone();
    packs.sort();
    packs.dedup();
    let mut games: Vec<String> = settings
        .games
        .iter()
        .map(|g| g.trim().to_ascii_lowercase())
        .filter(|g| !g.is_empty())
        .collect();
    games.sort();
    games.dedup();
    let mut split_apps: Vec<String> = settings
        .split_tunnel_apps
        .iter()
        .map(|a| a.trim().to_ascii_lowercase())
        .filter(|a| !a.is_empty())
        .collect();
    split_apps.sort();
    split_apps.dedup();

    let server_payload = if settings.auto_select_fastest {
        let mut keys: Vec<String> = all_servers
            .iter()
            .filter(|n| validate_node_for_singbox(n).is_ok())
            .take(MAX_URLTEST_NODES)
            .map(ServerNode::identity_key)
            .collect();
        keys.sort();
        serde_json::json!({ "mode": "urltest", "nodes": keys })
    } else {
        serde_json::json!({
            "mode": "single",
            "node": active_server.map(ServerNode::identity_key)
        })
    };

    let payload = serde_json::json!({
        "tunnel_mode": settings.tunnel_mode,
        "routing_mode": settings.routing_mode,
        "rule_priority": settings.rule_priority,
        "enabled_packs": packs,
        "singbox_path": settings.singbox_path.trim(),
        "dataset_sig": dataset_sig.unwrap_or(""),
        "server": server_payload,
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
        "games": games,
        "app_split_mode": settings.app_split_mode,
        "split_tunnel_apps": split_apps,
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
    snapshot: Mutex<Arc<TunnelSnapshot>>,
    running: tokio::sync::Mutex<Option<RunningCore>>,
    probe_endpoint: Mutex<Option<(u16, String)>>,
    secrets: Mutex<Vec<String>>,
    validated_configs: Mutex<HashSet<String>>,
    busy: AtomicBool,
    cancel_start: AtomicBool,
    start_cancel_tx: Mutex<Option<watch::Sender<bool>>>,
    generation: AtomicU64,
    ui_visible: AtomicBool,
    ui_live_stats: AtomicBool,
    monitor_wake: Arc<Notify>,
    recovery_lock: tokio::sync::Mutex<()>,
    /// Serializes every Windows Firewall mutation (`connect`, `disconnect`, live Kill Switch toggle,
    /// and `unlock_network`) so concurrent calls can never leave the firewall locked.
    pub firewall_lock: tokio::sync::Mutex<()>,
}

impl Default for CoreSupervisor {
    fn default() -> Self {
        Self {
            snapshot: Mutex::new(Arc::new(TunnelSnapshot::default())),
            running: tokio::sync::Mutex::new(None),
            probe_endpoint: Mutex::new(None),
            secrets: Mutex::new(Vec::new()),
            validated_configs: Mutex::new(HashSet::new()),
            busy: AtomicBool::new(false),
            cancel_start: AtomicBool::new(false),
            start_cancel_tx: Mutex::new(None),
            generation: AtomicU64::new(0),
            ui_visible: AtomicBool::new(true),
            ui_live_stats: AtomicBool::new(true),
            monitor_wake: Arc::new(Notify::new()),
            recovery_lock: tokio::sync::Mutex::new(()),
            firewall_lock: tokio::sync::Mutex::new(()),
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
    if can_use_kill_switch() && firewall::is_active(&ks_file) {
        let _ = tokio::task::spawn_blocking(move || firewall::disable_kill_switch(&ks_file)).await;
    }

    let sp_file = paths.sysproxy_file();
    let _ = tokio::task::spawn_blocking(move || proxy::restore_system_proxy(&sp_file)).await;

    let lan_file = paths.lan_firewall_file();
    if lan_file.exists() && can_use_kill_switch() {
        let _ = tokio::task::spawn_blocking(move || firewall::remove_lan_rules(&lan_file)).await;
    }

    if is_elevated() {
        let _ = tokio::task::spawn_blocking(|| remove_tun_routes(TUN_ADAPTER_NAME)).await;
    }
}

impl CoreSupervisor {
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    /// Returns the authenticated loopback mixed probe endpoint `(port, secret)` when a tunnel
    /// is live, so public-IP & diagnostics work cleanly even in TUN + Whitelist (`OnlySelected`) mode.
    pub fn active_probe_proxy(&self) -> Option<(u16, String)> {
        self.probe_endpoint
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Signals an in-flight `connect()` startup sequence to abort promptly and roll back cleanly.
    pub fn request_cancel_start(&self) {
        self.cancel_start.store(true, Ordering::SeqCst);
        if let Some(tx) = self
            .start_cancel_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            let _ = tx.send(true);
        }
    }

    fn is_start_cancelled(&self) -> bool {
        self.cancel_start.load(Ordering::SeqCst)
    }

    /// Updates whether the main UI window is visible and whether a live-telemetry page
    /// (Home/Tools) is open so background Clash polling throttles automatically when minimized.
    pub fn set_ui_visibility(&self, visible: bool, live_stats: bool) {
        let prev_vis = self.ui_visible.swap(visible, Ordering::Relaxed);
        let prev_live = self.ui_live_stats.swap(live_stats, Ordering::Relaxed);
        if (visible && !prev_vis) || (live_stats && !prev_live) {
            self.monitor_wake.notify_waiters();
        }
    }

    /// Atomically updates `TunnelSnapshot` only if `self.generation() == expected_gen`.
    pub fn update_snapshot_if_gen(
        &self,
        expected_gen: u64,
        f: impl FnOnce(&mut TunnelSnapshot),
    ) -> bool {
        let mut guard = self.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        if self.generation.load(Ordering::SeqCst) != expected_gen {
            return false;
        }
        f(Arc::make_mut(&mut *guard));
        true
    }

    /// O(1) zero-clone snapshot read (atomic `Arc` ref-count bump only).
    pub fn snapshot(&self) -> Arc<TunnelSnapshot> {
        Arc::clone(&self.snapshot.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn update_snapshot(&self, f: impl FnOnce(&mut TunnelSnapshot)) {
        let mut guard = self.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        f(Arc::make_mut(&mut *guard));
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

        let can_fw = can_use_kill_switch();

        let ks_file = paths.killswitch_file();
        let ks_active = {
            let ks_check = ks_file.clone();
            tokio::task::spawn_blocking(move || firewall::is_active(&ks_check))
                .await
                .unwrap_or(false)
        };
        if ks_active {
            if can_fw {
                let ks_clone = ks_file.clone();
                let res =
                    tokio::task::spawn_blocking(move || firewall::disable_kill_switch(&ks_clone))
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()));
                match res {
                    Ok(()) => logbook.push_system(
                        "info",
                        "Restored system firewall defaults from previous session",
                    ),
                    Err(e) => logbook.push_system(
                        "error",
                        format!("Failed to restore firewall defaults: {e}"),
                    ),
                }
            } else {
                logbook.push_system(
                    "error",
                    "Kill Switch marker detected from previous session — elevated privileges are required to unlock the firewall.",
                );
            }
        }

        let sp_file = paths.sysproxy_file();
        let had_sp_file = sp_file.exists();
        match tokio::task::spawn_blocking(move || proxy::restore_system_proxy(&sp_file))
            .await
            .unwrap_or_else(|e| Err(e.to_string()))
        {
            Ok(()) if had_sp_file => {
                logbook.push_system("info", "Restored system proxy settings");
            }
            Ok(()) => {}
            Err(e) => {
                logbook.push_system("error", format!("Failed to restore system proxy: {e}"));
            }
        }

        let lan_file = paths.lan_firewall_file();
        if lan_file.exists() {
            if can_fw {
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
                    "Stale LAN firewall marker present; elevated privileges needed to remove rule.",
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
        self.cancel_start.store(false, Ordering::SeqCst);
        let (cancel_tx, mut cancel_rx) = watch::channel(false);
        *self
            .start_cancel_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(cancel_tx);
        struct CancelTxGuard<'a>(&'a Mutex<Option<watch::Sender<bool>>>);
        impl Drop for CancelTxGuard<'_> {
            fn drop(&mut self) {
                *self.0.lock().unwrap_or_else(|e| e.into_inner()) = None;
            }
        }
        let _cancel_guard = CancelTxGuard(&self.start_cancel_tx);

        // Remember if a healthy tunnel is already running so Step 1 pre-flight validation errors
        // (e.g., XHTTP node, missing datasets, bad DNS) NEVER kill a live tunnel or lock Kill Switch!
        let had_live_tunnel = self.running.lock().await.is_some();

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

        let uses_tun = settings.tunnel_mode.uses_tun();
        let split_whitelist_active = uses_tun
            && settings.app_split_mode == crate::state::AppSplitMode::OnlySelected
            && settings
                .split_tunnel_apps
                .iter()
                .any(|a| !a.trim().is_empty());

        if !had_live_tunnel {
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
        }

        // Helper for Step 1 failures: if a live tunnel is running, preserve it untouched!
        macro_rules! fail_preflight {
            ($msg:expr) => {{
                let msg_str: String = $msg.into();
                if had_live_tunnel {
                    let clean = self.redact(&msg_str);
                    logbook.push_system("error", clean.clone());
                    on_notify();
                    return Err(clean);
                } else {
                    return self
                        .fail_start(1, &msg_str, paths, uses_tun, logbook, &on_notify)
                        .await;
                }
            }};
        }

        // Step 1 (Pre-flight): Validate sing-box binary, TUN privileges, datasets, DNS, and config
        // BEFORE stopping any currently running tunnel!
        let bin_name = singbox_binary_name();
        let Some(singbox_exe) = paths.find_singbox(&settings.singbox_path) else {
            fail_preflight!(format!(
                "{bin_name} was not found. Install the full LoneShield package or set the sing-box path in Settings."
            ));
        };

        if uses_tun && !can_use_tun(Some(&singbox_exe)) {
            #[cfg(windows)]
            fail_preflight!(
                "Administrator rights are required for VPN/Gaming TUN mode. Run LoneShield as administrator or switch to Proxy mode."
            );
            #[cfg(not(windows))]
            fail_preflight!(format!(
                "VPN/Gaming TUN mode requires CAP_NET_ADMIN on sing-box or root privileges. Install the .deb package, run `sudo setcap cap_net_admin,cap_net_raw,cap_net_bind_service=+ep {}`, or switch to Proxy mode.",
                singbox_exe.display()
            ));
        }

        let resolved_ds = if settings.routing_mode == RoutingMode::Smart {
            match datasets.resolve() {
                Ok(ds) => Some(ds),
                Err(e) => fail_preflight!(e),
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
            Err(e) => fail_preflight!(e),
        };
        let clash_secret = new_id();

        let mut next_secrets = vec![clash_secret.clone()];
        if settings.auto_select_fastest {
            for n in &all_nodes {
                n.collect_secrets(&mut next_secrets);
            }
        } else if let Some(n) = &effective_single {
            n.collect_secrets(&mut next_secrets);
        }
        if !settings.lan_password.is_empty() {
            next_secrets.push(settings.lan_password.clone());
        }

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
            Err(e) => fail_preflight!(e),
        };

        let ds_sig = datasets
            .status()
            .active_meta
            .map(|m| format!("{}:{}", m.sha256_geoip, m.sha256_geosite));
        let cfg_fp = compute_config_fingerprint(
            &settings,
            &rules,
            effective_single.as_ref(),
            &all_nodes,
            ds_sig.as_deref(),
        );

        // Write compact JSON (faster & smaller than pretty-printed) to staging before touching live config.
        let staging_cfg_path = paths.runtime_dir.join("singbox-config.staging.json");
        if let Err(e) = std::fs::write(
            &staging_cfg_path,
            serde_json::to_vec(&config_json).unwrap_or_default(),
        ) {
            fail_preflight!(format!("Cannot write sing-box config: {e}"));
        }

        // Fast-path connect: skip redundant `sing-box check` when disconnected (`sing-box run`
        // performs the exact same validation itself with stderr capture!) OR when switching to a
        // config fingerprint already validated in this session. Only pre-check unknown configs
        // when switching over an active live tunnel so a broken config never drops the live VPN.
        let already_validated = self
            .validated_configs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(&cfg_fp);
        if had_live_tunnel && !already_validated {
            let mut check_cmd = tokio::process::Command::new(&singbox_exe);
            check_cmd
                .args(["check", "-c"])
                .arg(&staging_cfg_path)
                .kill_on_drop(true);
            configure_tokio_command(&mut check_cmd);
            let check_out = tokio::select! {
                biased;
                _ = cancel_rx.changed() => {
                    let _ = std::fs::remove_file(&staging_cfg_path);
                    return Err("Connection cancelled".into());
                }
                res = tokio::time::timeout(Duration::from_secs(15), check_cmd.output()) => res,
            };
            match check_out {
                Ok(Ok(out)) if out.status.success() => {}
                Ok(Ok(out)) => {
                    let _ = std::fs::remove_file(&staging_cfg_path);
                    let err_txt = String::from_utf8_lossy(&out.stderr);
                    let msg = format!(
                        "sing-box config validation failed: {}",
                        redact_and_truncate(err_txt.trim(), &next_secrets, 600)
                    );
                    fail_preflight!(msg);
                }
                Ok(Err(e)) => {
                    let _ = std::fs::remove_file(&staging_cfg_path);
                    fail_preflight!(format!("Cannot execute {bin_name}: {e}"));
                }
                Err(_) => {
                    let _ = std::fs::remove_file(&staging_cfg_path);
                    fail_preflight!("sing-box config check timed out");
                }
            }
        }

        if self.is_start_cancelled() {
            let _ = std::fs::remove_file(&staging_cfg_path);
            if !had_live_tunnel {
                self.abort_start_to_disconnected(paths, logbook, &on_notify).await;
            }
            return Err("Connection cancelled".into());
        }

        // Step 1 passed! Now stop any prior tunnel cleanly (keeping Kill Switch across TUN->TUN switches).
        let keep_kill_switch = settings.kill_switch && settings.tunnel_mode.uses_tun();
        if had_live_tunnel {
            self.stop_running_inner(paths, logbook, !keep_kill_switch)
                .await;
        } else if !keep_kill_switch && can_use_kill_switch() {
            let ks_check = paths.killswitch_file();
            let ks_active = tokio::task::spawn_blocking(move || firewall::is_active(&ks_check))
                .await
                .unwrap_or(false);
            if ks_active {
                let _fw = self.firewall_lock.lock().await;
                let ks_clone = paths.killswitch_file();
                let _ =
                    tokio::task::spawn_blocking(move || firewall::disable_kill_switch(&ks_clone))
                        .await;
            }
        }

        let my_gen = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        *self.secrets.lock().unwrap_or_else(|e| e.into_inner()) = next_secrets;

        let config_path = paths.config_file();
        let _ = std::fs::remove_file(&config_path);
        if let Err(e) = std::fs::rename(&staging_cfg_path, &config_path).or_else(|_| {
            std::fs::copy(&staging_cfg_path, &config_path)
                .map(|_| ())
                .inspect(|_| {
                    let _ = std::fs::remove_file(&staging_cfg_path);
                })
        }) {
            let _ = std::fs::remove_file(&staging_cfg_path);
            return self
                .fail_start(
                    2,
                    &format!("Cannot promote sing-box config: {e}"),
                    paths,
                    uses_tun,
                    logbook,
                    &on_notify,
                )
                .await;
        }

        // Step 2: Spawn sing-box core and record session marker
        let ks_currently_on = paths.killswitch_file().exists();
        self.update_snapshot(|s| {
            *s = TunnelSnapshot {
                state: ConnectionState::Starting,
                start_step: 2,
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
                active_direct_dns: Some(direct_dns.clone()),
                kill_switch_engaged: ks_currently_on,
                ..Default::default()
            };
        });
        on_notify();

        let _ = write_session_marker(&paths.session_file(), None, uses_tun);

        let mut cmd = tokio::process::Command::new(&singbox_exe);
        cmd.args(["run", "-c"])
            .arg(&config_path)
            .arg("-D")
            .arg(&paths.runtime_dir)
            // Keep Go heap lean (~25-45 MB steady-state instead of 90-150 MB default)
            .env("GOGC", "50")
            .env("GOMEMLIMIT", "48MiB")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        configure_tokio_command(&mut cmd);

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

        // Capture the LAST 8 stderr lines (ring buffer) so early exit reports the actual FATAL error!
        let startup_stderr: Arc<Mutex<VecDeque<String>>> =
            Arc::new(Mutex::new(VecDeque::with_capacity(8)));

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
            let err_buf = Arc::clone(&startup_stderr);
            tokio::spawn(async move {
                let mut lines = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let clean = sup.redact(&line);
                    {
                        let mut g = err_buf.lock().unwrap_or_else(|e| e.into_inner());
                        if g.len() >= 8 {
                            g.pop_front();
                        }
                        g.push_back(clean.clone());
                    }
                    let lvl = if clean.contains("ERROR") || clean.contains("FATAL") {
                        "error"
                    } else {
                        "info"
                    };
                    lb.push_core(lvl, clean);
                }
            });
        }

        // Step 3: Ultra-fast Clash API readiness check via raw loopback TCP/HTTP + adaptive backoff
        self.update_snapshot(|s| s.start_step = 3);
        on_notify();

        let ready_deadline = tokio::time::Instant::now() + Duration::from_secs(15);
        let backoff_ms: &[u64] = &[10, 15, 20, 25, 30, 40, 50, 75, 100];
        let mut attempt = 0usize;
        let mut api_ready = false;
        while tokio::time::Instant::now() < ready_deadline {
            if self.is_start_cancelled() {
                let _ = child.kill().await;
                let _ = child.wait().await;
                self.abort_start_to_disconnected(paths, logbook, &on_notify).await;
                return Err("Connection cancelled".into());
            }
            if let Ok(Some(exit_status)) = child.try_wait() {
                // Give stderr reader a brief moment to flush the final error line.
                tokio::time::sleep(Duration::from_millis(25)).await;
                let detail = {
                    let g = startup_stderr.lock().unwrap_or_else(|e| e.into_inner());
                    g.iter()
                        .rev()
                        .find(|l| !l.trim().is_empty())
                        .cloned()
                };
                let msg = match detail {
                    Some(d) => format!("sing-box startup failed: {d}"),
                    None => format!("sing-box stopped unexpectedly during startup ({exit_status})"),
                };
                return self
                    .fail_start(3, &msg, paths, uses_tun, logbook, &on_notify)
                    .await;
            }
            let ready = tokio::select! {
                biased;
                _ = cancel_rx.changed() => {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    self.abort_start_to_disconnected(paths, logbook, &on_notify).await;
                    return Err("Connection cancelled".into());
                }
                ok = probe_clash_ready_fast(clash_port, &clash_secret) => ok,
            };
            if ready {
                api_ready = true;
                break;
            }
            let wait_ms = backoff_ms[attempt.min(backoff_ms.len() - 1)];
            attempt += 1;
            tokio::select! {
                biased;
                _ = cancel_rx.changed() => {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    self.abort_start_to_disconnected(paths, logbook, &on_notify).await;
                    return Err("Connection cancelled".into());
                }
                _ = tokio::time::sleep(Duration::from_millis(wait_ms)) => {}
            }
        }

        if !api_ready {
            let _ = child.kill().await;
            let _ = child.wait().await;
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

        if self.is_start_cancelled() {
            let _ = child.kill().await;
            let _ = child.wait().await;
            self.abort_start_to_disconnected(paths, logbook, &on_notify).await;
            return Err("Connection cancelled".into());
        }

        // Step 4: Apply Kill Switch / LAN rules (single native COM session) & System Proxy concurrently
        self.update_snapshot(|s| s.start_step = 4);
        on_notify();

        let need_ks = settings.kill_switch && uses_tun;
        let need_lan_fw = settings.lan_share && can_use_kill_switch();
        if settings.lan_share && !can_use_kill_switch() {
            logbook.push_system(
                "info",
                "LAN sharing active without firewall privileges; allow the LAN port manually in your firewall if devices cannot connect.",
            );
        }
        let app_exe_opt = if need_ks {
            match std::env::current_exe() {
                Ok(p) => Some(p),
                Err(e) => {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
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
            }
        } else {
            None
        };

        let fw_future = async {
            if !need_ks && !need_lan_fw {
                return (Ok(false), Ok(false));
            }
            let _fw = self.firewall_lock.lock().await;
            let ks_file = paths.killswitch_file();
            let lan_file = paths.lan_firewall_file();
            let sb_clone = singbox_exe.clone();
            let lan_port = settings.lan_port;
            tokio::task::spawn_blocking(move || {
                let ks_arg = app_exe_opt
                    .as_deref()
                    .map(|app| (ks_file.as_path(), sb_clone.as_path(), app, TUN_ADAPTER_NAME));
                let lan_arg =
                    need_lan_fw.then_some((lan_file.as_path(), lan_port, Some(sb_clone.as_path())));
                firewall::apply_connect_rules(ks_arg, lan_arg)
            })
            .await
            .unwrap_or_else(|e| (Err(e.to_string()), Ok(false)))
        };

        let need_sys_proxy = settings.tunnel_mode == TunnelMode::Proxy && settings.system_proxy;
        let sp_future = async {
            if !need_sys_proxy {
                return Ok(false);
            }
            let sp_file = paths.sysproxy_file();
            let port = settings.proxy_port;
            tokio::task::spawn_blocking(move || proxy::enable_system_proxy(&sp_file, port).map(|()| true))
                .await
                .unwrap_or_else(|e| Err(e.to_string()))
        };

        let ((ks_res, lan_res), sp_res) = tokio::join!(fw_future, sp_future);

        let ks_engaged = match ks_res {
            Ok(v) => v,
            Err(e) => {
                // Fail closed: roll back any concurrent System Proxy / LAN rules applied in Step 4!
                let _ = child.kill().await;
                let _ = child.wait().await;
                if matches!(sp_res, Ok(true)) || paths.sysproxy_file().exists() {
                    let sp_undo = paths.sysproxy_file();
                    let _ = tokio::task::spawn_blocking(move || proxy::restore_system_proxy(&sp_undo))
                        .await;
                }
                if (matches!(lan_res, Ok(true)) || paths.lan_firewall_file().exists())
                    && can_use_kill_switch()
                {
                    let _fw = self.firewall_lock.lock().await;
                    let lan_undo = paths.lan_firewall_file();
                    let _ =
                        tokio::task::spawn_blocking(move || firewall::remove_lan_rules(&lan_undo))
                            .await;
                }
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
        };
        let sys_proxy_engaged = match sp_res {
            Ok(v) => v,
            Err(e) => {
                logbook.push_system("error", format!("System proxy could not be enabled: {e}"));
                false
            }
        };
        let lan_fw_open = match lan_res {
            Ok(v) => v,
            Err(e) => {
                logbook.push_system("error", format!("LAN firewall rule could not open: {e}"));
                false
            }
        };

        if self.is_start_cancelled() {
            let _ = child.kill().await;
            let _ = child.wait().await;
            self.abort_start_to_disconnected(paths, logbook, &on_notify).await;
            return Err("Connection cancelled".into());
        }

        let (stop_tx, stop_rx) = watch::channel(false);
        *self.running.lock().await = Some(RunningCore { child, stop_tx });
        *self
            .probe_endpoint
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some((probe_port, clash_secret.clone()));

        // Remember this validated config hash so future server switches skip `sing-box check`.
        {
            let mut cache = self
                .validated_configs
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if cache.len() >= 64 {
                cache.clear();
            }
            cache.insert(cfg_fp.clone());
        }

        let lan_sig = settings.lan_config_signature();
        let active_proxy_port =
            (settings.tunnel_mode == TunnelMode::Proxy).then_some(settings.proxy_port);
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
            s.active_proxy_port = active_proxy_port;
            s.split_whitelist_active = split_whitelist_active;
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

        // Spawn adaptive Clash traffic & process monitor:
        // - 1s ticks when window is visible (only wakes UI when viewing Home/Tools!)
        // - 4s ticks when hidden to System Tray (75% less background CPU & allocations; wakes
        //   instantly via `monitor_wake` the moment the user reopens the window!)
        let sup_mon = Arc::clone(self);
        let paths_mon = paths.clone();
        let lb_mon = Arc::clone(logbook);
        let notify_mon = Arc::clone(&on_notify);
        let secret_mon = clash_secret.clone();
        let wake_mon = Arc::clone(&self.monitor_wake);
        let mut stop_mon = stop_rx.clone();
        tokio::spawn(async move {
            let Ok(mut monitor) = ClashMonitor::new(clash_port, secret_mon) else {
                return;
            };
            loop {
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
                    sup_mon
                        .handle_unexpected_exit(my_gen, &paths_mon, &lb_mon, &notify_mon)
                        .await;
                    break;
                }
                let visible = sup_mon.ui_visible.load(Ordering::Relaxed);
                let live_stats = visible && sup_mon.ui_live_stats.load(Ordering::Relaxed);
                let poll_res = tokio::select! {
                    biased;
                    _ = stop_mon.changed() => break,
                    res = monitor.poll_once(&lb_mon, live_stats) => res,
                };
                if sup_mon.generation.load(Ordering::SeqCst) != my_gen {
                    break;
                }
                if let Ok(tick) = poll_res {
                    on_traffic(tick.delta_direct, tick.delta_proxy);
                    if !sup_mon.update_snapshot_if_gen(my_gen, |s| {
                        s.up_speed_bps = tick.up_speed_bps;
                        s.down_speed_bps = tick.down_speed_bps;
                        s.direct_up_total = tick.direct_up_total;
                        s.direct_down_total = tick.direct_down_total;
                        s.proxy_up_total = tick.proxy_up_total;
                        s.proxy_down_total = tick.proxy_down_total;
                        s.open_connections = tick.open_connections;
                        if live_stats {
                            s.apps = tick.apps;
                        }
                    }) {
                        break;
                    }
                    if live_stats {
                        notify_mon();
                    }
                }
                let sleep_dur = if visible {
                    Duration::from_secs(1)
                } else {
                    Duration::from_secs(4)
                };
                tokio::select! {
                    biased;
                    _ = stop_mon.changed() => break,
                    _ = wake_mon.notified() => {}
                    _ = tokio::time::sleep(sleep_dur) => {}
                }
            }
        });

        // Spawn decoupled periodic relay latency probe (immediate on connect, then adaptive:
        // 20s while window visible, 45s while minimized to tray).
        {
            let sup_probe = Arc::clone(self);
            let notify_probe = Arc::clone(&on_notify);
            let ping_url = settings.ping_test_url.clone();
            let mut stop_probe = stop_rx;
            tokio::spawn(async move {
                loop {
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
                    let updated = match probe_res {
                        Ok(ms) => sup_probe.update_snapshot_if_gen(my_gen, |s| {
                            s.latency_ms = Some(ms);
                            s.consecutive_probe_failures = 0;
                        }),
                        Err(_) => sup_probe.update_snapshot_if_gen(my_gen, |s| {
                            s.latency_ms = None;
                            s.consecutive_probe_failures =
                                s.consecutive_probe_failures.saturating_add(1);
                        }),
                    };
                    if !updated {
                        break;
                    }
                    if sup_probe.ui_visible.load(Ordering::Relaxed) {
                        notify_probe();
                    }
                    let wait = if sup_probe.ui_visible.load(Ordering::Relaxed) {
                        Duration::from_secs(20)
                    } else {
                        Duration::from_secs(45)
                    };
                    tokio::select! {
                        biased;
                        _ = stop_probe.changed() => break,
                        _ = tokio::time::sleep(wait) => {}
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
        // If `connect()` is currently mid-flight (`Starting`), cancel it immediately and wait
        // up to 5 seconds for it to unwind before completing teardown!
        let mut acquired = self
            .busy
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok();
        if !acquired {
            self.request_cancel_start();
            for _ in 0..50 {
                tokio::time::sleep(Duration::from_millis(100)).await;
                if self
                    .busy
                    .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                    .is_ok()
                {
                    acquired = true;
                    break;
                }
            }
        }
        if !acquired {
            return Err("A connection transition is already in progress".into());
        }
        let _busy_guard = BusyGuard(&self.busy);

        self.update_snapshot(|s| s.state = ConnectionState::Stopping);
        on_notify();

        self.stop_running_inner(paths, logbook, true).await;

        let ks_check = paths.killswitch_file();
        let ks_remaining = tokio::task::spawn_blocking(move || firewall::is_active(&ks_check))
            .await
            .unwrap_or(false);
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
        let ks_check = paths.killswitch_file();
        let ks_still_on = tokio::task::spawn_blocking(move || firewall::is_active(&ks_check))
            .await
            .unwrap_or(false);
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
        *self
            .probe_endpoint
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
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
        let sp_task = async {
            if sp_file.exists() {
                let sp_clone = sp_file.clone();
                if let Ok(Err(e)) =
                    tokio::task::spawn_blocking(move || proxy::restore_system_proxy(&sp_clone))
                        .await
                {
                    logbook.push_system("error", format!("Failed to restore system proxy: {e}"));
                }
            }
        };

        let fw_task = async {
            if !can_use_kill_switch() {
                return;
            }
            let _fw = self.firewall_lock.lock().await;
            let lan_file = paths.lan_firewall_file();
            let ks_file = paths.killswitch_file();
            let do_lan = lan_file.exists();
            let do_ks = disable_kill_switch;
            if !do_lan && !do_ks {
                return;
            }
            let (lan_err, ks_err) = tokio::task::spawn_blocking(move || {
                let ks_active = do_ks && firewall::is_active(&ks_file);
                if !do_lan && !ks_active {
                    return (None, None);
                }
                firewall::cleanup_disconnect_rules(
                    do_lan.then_some(lan_file.as_path()),
                    ks_active.then_some(ks_file.as_path()),
                )
            })
            .await
            .unwrap_or_else(|e| (Some(e.to_string()), None));
            if let Some(e) = lan_err {
                logbook.push_system("error", format!("Failed to remove LAN firewall rules: {e}"));
            }
            if let Some(e) = ks_err {
                logbook.push_system("error", format!("Failed to disable kill switch: {e}"));
            }
        };

        let uses_tun = self.snapshot().tunnel_mode.uses_tun();
        let tun_task = async {
            if uses_tun {
                let _ = tokio::task::spawn_blocking(|| remove_tun_routes(TUN_ADAPTER_NAME)).await;
            }
        };

        tokio::join!(sp_task, fw_task, tun_task);

        let _ = std::fs::remove_file(paths.session_file());
        let _ = std::fs::remove_file(paths.config_file());
        self.secrets
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    async fn abort_start_to_disconnected(
        &self,
        paths: &AppPaths,
        logbook: &Arc<Logbook>,
        on_notify: &NotifyCallback,
    ) {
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
        logbook.push_system("info", "Connection attempt cancelled");
        on_notify();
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
        *self
            .probe_endpoint
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        let ks_check = paths.killswitch_file();
        let ks_still_on = tokio::task::spawn_blocking(move || firewall::is_active(&ks_check))
            .await
            .unwrap_or(false);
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

/// Zero-overhead loopback HTTP check for Clash API `/version` (~0.3ms, no reqwest/TLS init).
async fn probe_clash_ready_fast(port: u16, secret: &str) -> bool {
    let fut = async {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).await.ok()?;
        let _ = stream.set_nodelay(true);
        let req = format!(
            "GET /version HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {secret}\r\nConnection: close\r\n\r\n"
        );
        stream.write_all(req.as_bytes()).await.ok()?;
        let mut buf = [0u8; 64];
        let n = stream.read(&mut buf).await.ok()?;
        let head = std::str::from_utf8(&buf[..n]).ok()?;
        Some(head.starts_with("HTTP/1.1 200") || head.starts_with("HTTP/1.0 200"))
    };
    tokio::time::timeout(Duration::from_millis(250), fut)
        .await
        .ok()
        .flatten()
        .unwrap_or(false)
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

    #[test]
    fn config_fingerprint_is_order_independent_and_tracks_server_edits() {
        let s1 = AppSettings {
            enabled_packs: vec!["ai".into(), "iran_apps".into()],
            games: vec!["Valorant.exe".into(), "cs2.exe".into()],
            ..Default::default()
        };
        let mut s2 = s1.clone();
        s2.enabled_packs = vec!["iran_apps".into(), "ai".into()];
        s2.games = vec!["cs2.exe".into(), "valorant.exe".into()];

        let mut node = ServerNode {
            id: "n1".into(),
            name: "DE".into(),
            server: "de1.example.com".into(),
            port: 443,
            protocol: crate::state::ProtocolConfig::Trojan {
                password: "pw".into(),
            },
            transport: crate::state::TransportConfig::Tcp,
            tls: crate::state::TlsConfig::default(),
            subscription_id: None,
            favorite: false,
            created_at: 0,
        };
        let fp1 = compute_config_fingerprint(&s1, &[], Some(&node), &[], Some("ds1"));
        let fp2 = compute_config_fingerprint(&s2, &[], Some(&node), &[], Some("ds1"));
        assert_eq!(fp1, fp2, "reordering packs/games must not cause false divergence");

        node.port = 8443;
        let fp3 = compute_config_fingerprint(&s1, &[], Some(&node), &[], Some("ds1"));
        assert_ne!(fp1, fp3, "editing active server port must trigger reconnect banner");
    }
}
