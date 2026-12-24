//! Application service controller: orchestrates state persistence, tunnel operations,
//! subscriptions, server latency/speed probes, rule management, serialized OS side effects,
//! and background tasks.

pub mod logbook;

use crate::core::datasets::{DatasetManager, DatasetMeta, DatasetStatus};
use crate::core::diagnostics::{run_quick_diagnostics, DiagnosticsReport};
use crate::core::probe::{
    measure_batch_relay_delays, measure_batch_tcp_pings, measure_relay_delay, measure_speed,
    measure_tcp_ping, SpeedResult,
};
use crate::core::singbox::TUN_ADAPTER_NAME;
use crate::core::{
    compute_config_fingerprint, ConnectionState, CoreSupervisor, TunnelSnapshot,
};
use crate::parser::parse_import_text;
use crate::parser::subscription::{
    fetch_subscription, merge_subscription_servers, MergeSummary,
};
use crate::service::logbook::{LogEntry, LogKind, Logbook};
use crate::state::{
    backup, generate_lan_password, new_id, now_ms, AppPaths, AppSettings, DayTraffic, DpapiStore,
    PersistedState, PingMode, RoutingMode, RoutingRule, RuleAction, RuleKind, ServerNode,
    Subscription, TunnelMode, AUTO_DNS, FALLBACK_DIRECT_DNS,
};
use crate::platform::{
    autostart, can_autostart, can_use_kill_switch, can_use_tun, configure_tokio_command, firewall,
    is_elevated, physical_network_signature, proxy, remove_tun_routes, resolve_physical_bind,
    resolve_physical_dns, resolve_physical_interface, safe_redirect_policy, singbox_binary_name,
    updater, PhysicalBind,
};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, Notify};
use zeroize::Zeroizing;

enum SideEffect {
    SetAutostart(bool),
    SetLiveKillSwitch {
        enable: bool,
        singbox_path: String,
    },
}

struct AtomicResetGuard<'a>(&'a AtomicBool);
impl Drop for AtomicResetGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

struct PingProgressGuard<'a> {
    done: &'a AtomicUsize,
    total: &'a AtomicUsize,
    gen: &'a AtomicU64,
    my_gen: u64,
}
impl Drop for PingProgressGuard<'_> {
    fn drop(&mut self) {
        if self.gen.load(Ordering::Acquire) == self.my_gen {
            self.done.store(0, Ordering::Release);
            self.total.store(0, Ordering::Release);
        }
    }
}

#[derive(Clone, Debug)]
pub struct AppSnapshot {
    pub persisted: Arc<PersistedState>,
    pub tunnel: Arc<TunnelSnapshot>,
    pub datasets: DatasetStatus,
    pub singbox_found: bool,
    pub can_use_tun: bool,
    pub can_autostart: bool,
    pub can_kill_switch: bool,
    pub kill_switch_file_present: bool,
    pub config_diverged: bool,
    pub tray_rev: u64,
}

pub struct AppController {
    pub paths: AppPaths,
    store: DpapiStore,
    /// Serializes snapshot cloning + encrypted disk save + `persisted_arc` updates to eliminate
    /// lost-update races between concurrent writers (e.g. traffic flush vs settings/server edits).
    save_mu: Mutex<()>,
    pub data: Mutex<PersistedState>,
    persisted_arc: Mutex<Arc<PersistedState>>,
    cached_fingerprint: Mutex<String>,
    cached_singbox_found: AtomicBool,
    cached_can_use_tun: AtomicBool,
    cached_ks_file: AtomicBool,
    tray_rev: AtomicU64,
    pub supervisor: Arc<CoreSupervisor>,
    pub datasets: Arc<DatasetManager>,
    pub logbook: Arc<Logbook>,
    pub http: reqwest::Client,
    pub elevated: bool,
    waker: Mutex<Option<cpui::Waker>>,
    latencies: Mutex<HashMap<String, Option<u64>>>,
    speeds: Mutex<HashMap<String, SpeedResult>>,
    ping_done: AtomicUsize,
    ping_total: AtomicUsize,
    ping_gen: AtomicU64,
    ping_lock: tokio::sync::Mutex<()>,
    dirty_traffic: AtomicBool,
    failover_in_progress: AtomicBool,
    side_effect_tx: Mutex<Option<mpsc::UnboundedSender<SideEffect>>>,
    dataset_wake: Arc<Notify>,
    pending_errors: Mutex<Vec<String>>,
}

impl AppController {
    pub fn initialize() -> Result<(Arc<Self>, Option<String>), String> {
        let paths = AppPaths::resolve()?;
        Self::initialize_with_paths(paths)
    }

    #[cfg(debug_assertions)]
    pub fn initialize_in(data_dir: std::path::PathBuf) -> Result<(Arc<Self>, Option<String>), String> {
        let paths = AppPaths::resolve_at(data_dir)?;
        Self::initialize_with_paths(paths)
    }

    fn initialize_with_paths(paths: AppPaths) -> Result<(Arc<Self>, Option<String>), String> {
        let store = DpapiStore::new(paths.state_file());
        let (persisted, load_warning, migrated) = store.load();
        // Only re-encrypt and save on startup when a real schema/default migration occurred!
        if migrated && paths.state_file().exists() && load_warning.is_none() {
            let _ = store.save(&persisted);
        }
        let http = reqwest::Client::builder()
            .user_agent(format!("LoneShield/{}", env!("CARGO_PKG_VERSION")))
            .redirect(safe_redirect_policy(false))
            .pool_max_idle_per_host(2)
            .pool_idle_timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| format!("Failed to construct HTTP client: {e}"))?;
        let logbook = Arc::new(Logbook::default());
        if let Some(w) = &load_warning {
            logbook.push_system("error", w.clone());
        }

        let datasets = Arc::new(DatasetManager::new(paths.datasets_dir.clone()));
        let singbox_exe = paths.find_singbox(&persisted.settings.singbox_path);
        let singbox_found = singbox_exe.is_some();
        let tun_ok = can_use_tun(singbox_exe.as_deref());
        let ks_present = firewall::is_active(&paths.killswitch_file());
        let initial_fp = Self::compute_fp_for(&persisted, &datasets.status());
        let persisted_arc = Arc::new(persisted.clone());

        let ctrl = Arc::new(Self {
            datasets,
            paths,
            store,
            save_mu: Mutex::new(()),
            data: Mutex::new(persisted),
            persisted_arc: Mutex::new(persisted_arc),
            cached_fingerprint: Mutex::new(initial_fp),
            cached_singbox_found: AtomicBool::new(singbox_found),
            cached_can_use_tun: AtomicBool::new(tun_ok),
            cached_ks_file: AtomicBool::new(ks_present),
            tray_rev: AtomicU64::new(1),
            supervisor: Arc::new(CoreSupervisor::default()),
            logbook,
            http,
            elevated: is_elevated(),
            waker: Mutex::new(None),
            latencies: Mutex::new(HashMap::new()),
            speeds: Mutex::new(HashMap::new()),
            ping_done: AtomicUsize::new(0),
            ping_total: AtomicUsize::new(0),
            ping_gen: AtomicU64::new(0),
            ping_lock: tokio::sync::Mutex::new(()),
            dirty_traffic: AtomicBool::new(false),
            failover_in_progress: AtomicBool::new(false),
            side_effect_tx: Mutex::new(None),
            dataset_wake: Arc::new(Notify::new()),
            pending_errors: Mutex::new(Vec::new()),
        });
        Ok((ctrl, load_warning))
    }

    /// Creates an isolated in-memory-backed controller for headless `cpui-test` UI tests.
    #[cfg(test)]
    pub fn for_test(dir: &std::path::Path) -> Arc<Self> {
        let paths = AppPaths {
            data_dir: dir.to_path_buf(),
            runtime_dir: dir.join("runtime"),
            datasets_dir: dir.join("datasets"),
            exe_dir: None,
        };
        let _ = std::fs::create_dir_all(&paths.runtime_dir);
        let _ = std::fs::create_dir_all(&paths.datasets_dir);
        let store = DpapiStore::new(paths.state_file());
        let http = reqwest::Client::builder()
            .redirect(safe_redirect_policy(false))
            .build()
            .unwrap();
        let persisted = PersistedState::default();
        let datasets = Arc::new(DatasetManager::new(paths.datasets_dir.clone()));
        let singbox_found = paths.find_singbox(&persisted.settings.singbox_path).is_some();
        let initial_fp = Self::compute_fp_for(&persisted, &datasets.status());
        let persisted_arc = Arc::new(persisted.clone());
        Arc::new(Self {
            datasets,
            paths,
            store,
            save_mu: Mutex::new(()),
            data: Mutex::new(persisted),
            persisted_arc: Mutex::new(persisted_arc),
            cached_fingerprint: Mutex::new(initial_fp),
            cached_singbox_found: AtomicBool::new(singbox_found),
            cached_can_use_tun: AtomicBool::new(true),
            cached_ks_file: AtomicBool::new(false),
            tray_rev: AtomicU64::new(1),
            supervisor: Arc::new(CoreSupervisor::default()),
            logbook: Arc::new(Logbook::default()),
            http,
            elevated: true,
            waker: Mutex::new(None),
            latencies: Mutex::new(HashMap::new()),
            speeds: Mutex::new(HashMap::new()),
            ping_done: AtomicUsize::new(0),
            ping_total: AtomicUsize::new(0),
            ping_gen: AtomicU64::new(0),
            ping_lock: tokio::sync::Mutex::new(()),
            dirty_traffic: AtomicBool::new(false),
            failover_in_progress: AtomicBool::new(false),
            side_effect_tx: Mutex::new(None),
            dataset_wake: Arc::new(Notify::new()),
            pending_errors: Mutex::new(Vec::new()),
        })
    }

    fn compute_fp_for(persisted: &PersistedState, datasets: &DatasetStatus) -> String {
        let active_server = persisted
            .active_server_id
            .as_ref()
            .and_then(|id| persisted.servers.iter().find(|s| &s.id == id));
        let ds_sig = datasets
            .active_meta
            .as_ref()
            .map(|m| format!("{}:{}", m.sha256_geoip, m.sha256_geosite));
        compute_config_fingerprint(
            &persisted.settings,
            &persisted.rules,
            active_server,
            &persisted.servers,
            ds_sig.as_deref(),
        )
    }

    /// Refreshes the lock-free/O(1) UI snapshot caches (`persisted_arc`, config SHA-256,
    /// `singbox_found`, and `tray_rev`) whenever persisted state changes.
    pub fn refresh_state_cache(&self) {
        let _save_guard = self.save_mu.lock().unwrap_or_else(|e| e.into_inner());
        let cloned = self.data.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let singbox_exe = self.paths.find_singbox(&cloned.settings.singbox_path);
        let singbox_found = singbox_exe.is_some();
        let tun_ok = self.elevated || can_use_tun(singbox_exe.as_deref());
        let fp = Self::compute_fp_for(&cloned, &self.datasets.status());
        *self.persisted_arc.lock().unwrap_or_else(|e| e.into_inner()) = Arc::new(cloned);
        *self
            .cached_fingerprint
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = fp;
        self.cached_singbox_found
            .store(singbox_found, Ordering::Release);
        self.cached_can_use_tun.store(tun_ok, Ordering::Release);
        self.tray_rev.fetch_add(1, Ordering::AcqRel);
    }

    fn refresh_fingerprint_cache(&self) {
        let persisted = Arc::clone(&self.persisted_arc.lock().unwrap_or_else(|e| e.into_inner()));
        let fp = Self::compute_fp_for(&persisted, &self.datasets.status());
        *self
            .cached_fingerprint
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = fp;
    }

    async fn refresh_ks_cache_async(&self) {
        let ks_file = self.paths.killswitch_file();
        let present = tokio::task::spawn_blocking(move || firewall::is_active(&ks_file))
            .await
            .unwrap_or(false);
        self.cached_ks_file.store(present, Ordering::Release);
    }

    pub fn set_waker(&self, waker: cpui::Waker) {
        *self.waker.lock().unwrap_or_else(|e| e.into_inner()) = Some(waker);
    }

    pub fn wake_ui(&self) {
        if let Some(w) = self.waker.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            w.wake();
        }
    }

    fn push_ui_error(&self, msg: String) {
        self.pending_errors
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(msg);
        self.wake_ui();
    }

    pub fn take_pending_errors(&self) -> Vec<String> {
        let mut g = self
            .pending_errors
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *g)
    }

    /// Returns an HTTP client respecting the active tunnel mode.
    /// Uses `active_proxy_port` (not mutable `settings.proxy_port`) when Proxy mode is connected,
    /// and returns a fresh no-keepalive client when `fresh_pool` is true (critical across TUN
    /// connect/disconnect transitions so stale physical-NIC sockets are never reused).
    pub fn http_client(&self) -> reqwest::Client {
        self.build_http_client(false)
    }

    fn build_http_client(&self, fresh_pool: bool) -> reqwest::Client {
        self.build_http_client_opts(fresh_pool, false)
    }

    /// Builds an HTTP client with safe redirect policy. When `force_tunnel_in_whitelist` is true
    /// and the tunnel is connected in TUN + `OnlySelected` Whitelist mode, routes via the internal
    /// authenticated loopback `probe-in` mixed proxy so exit-IP checks reflect the VPN tunnel!
    fn build_http_client_opts(&self, fresh_pool: bool, force_tunnel_in_whitelist: bool) -> reqwest::Client {
        let snap = self.supervisor.snapshot();
        let ua = format!("LoneShield/{}", env!("CARGO_PKG_VERSION"));
        let proxy_url = if snap.state == ConnectionState::Connected {
            if snap.tunnel_mode == TunnelMode::Proxy {
                let port = snap.active_proxy_port.unwrap_or_else(|| {
                    self.data
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .settings
                        .proxy_port
                });
                Some(format!("http://127.0.0.1:{port}"))
            } else if force_tunnel_in_whitelist && snap.split_whitelist_active {
                self.supervisor.active_probe_proxy().map(|(port, secret)| {
                    format!(
                        "http://{}:{}@127.0.0.1:{port}",
                        crate::core::singbox::PROBE_AUTH_USER,
                        secret
                    )
                })
            } else {
                None
            }
        } else {
            None
        };

        if let Some(p_url) = proxy_url {
            if let Ok(proxy) = reqwest::Proxy::all(p_url) {
                let mut builder = reqwest::Client::builder()
                    .proxy(proxy)
                    .redirect(safe_redirect_policy(false))
                    .user_agent(&ua);
                if fresh_pool {
                    builder = builder.pool_max_idle_per_host(0);
                }
                if let Ok(c) = builder.build() {
                    return c;
                }
            }
        }
        if fresh_pool {
            if let Ok(c) = reqwest::Client::builder()
                .no_proxy()
                .redirect(safe_redirect_policy(false))
                .pool_max_idle_per_host(0)
                .user_agent(&ua)
                .build()
            {
                return c;
            }
        }
        self.http.clone()
    }

    /// O(1) snapshot for UI rendering: zero deep clones of `PersistedState` or `TunnelSnapshot`,
    /// zero per-frame SHA-256 hashing, and zero NTFS `Path::exists()` syscalls!
    pub fn snapshot(&self) -> AppSnapshot {
        let persisted = Arc::clone(&self.persisted_arc.lock().unwrap_or_else(|e| e.into_inner()));
        let tunnel = self.supervisor.snapshot();
        let datasets = self.datasets.status();
        let config_diverged = tunnel.state == ConnectionState::Connected
            && tunnel.config_fingerprint.as_deref().is_some_and(|fp| {
                let cur = self
                    .cached_fingerprint
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                fp != cur.as_str()
            });
        AppSnapshot {
            persisted,
            tunnel,
            datasets,
            singbox_found: self.cached_singbox_found.load(Ordering::Acquire),
            can_use_tun: self.cached_can_use_tun.load(Ordering::Acquire),
            can_autostart: self.elevated || can_autostart(),
            can_kill_switch: self.elevated || can_use_kill_switch(),
            kill_switch_file_present: self.cached_ks_file.load(Ordering::Acquire),
            config_diverged,
            tray_rev: self.tray_rev.load(Ordering::Acquire),
        }
    }

    pub fn latencies_snapshot(&self) -> HashMap<String, Option<u64>> {
        self.latencies
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn speeds_snapshot(&self) -> HashMap<String, SpeedResult> {
        self.speeds
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Lock-free live `(completed, total)` counter for active batch ping operations.
    pub fn ping_progress(&self) -> (usize, usize) {
        (
            self.ping_done.load(Ordering::Acquire),
            self.ping_total.load(Ordering::Acquire),
        )
    }

    /// Returns the ID of the lowest-latency reachable server from the current latency cache.
    pub fn fastest_cached_server_id(&self) -> Option<String> {
        let server_ids: HashSet<String> = self
            .data
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .servers
            .iter()
            .map(|s| s.id.clone())
            .collect();
        self.latencies
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter_map(|(id, ms)| {
                if server_ids.contains(id) {
                    ms.map(|v| (id.clone(), v))
                } else {
                    None
                }
            })
            .min_by_key(|(_, ms)| *ms)
            .map(|(id, _)| id)
    }

    #[cfg(debug_assertions)]
    pub fn set_demo_metrics(&self, id: &str, latency_ms: Option<u64>, speed: Option<SpeedResult>) {
        self.latencies
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id.to_string(), latency_ms);
        if let Some(sp) = speed {
            self.speeds
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(id.to_string(), sp);
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let _save_guard = self.save_mu.lock().unwrap_or_else(|e| e.into_inner());
        let state = self.data.lock().unwrap_or_else(|e| e.into_inner()).clone();
        self.store.save(&state)?;
        let singbox_exe = self.paths.find_singbox(&state.settings.singbox_path);
        let singbox_found = singbox_exe.is_some();
        let tun_ok = self.elevated || can_use_tun(singbox_exe.as_deref());
        let fp = Self::compute_fp_for(&state, &self.datasets.status());
        *self.persisted_arc.lock().unwrap_or_else(|e| e.into_inner()) = Arc::new(state);
        *self
            .cached_fingerprint
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = fp;
        self.cached_singbox_found
            .store(singbox_found, Ordering::Release);
        self.cached_can_use_tun.store(tun_ok, Ordering::Release);
        self.tray_rev.fetch_add(1, Ordering::AcqRel);
        Ok(())
    }

    pub fn start_background_tasks(self: &Arc<Self>) {
        // 0. Serialized OS side-effect worker (Autostart + Live Kill Switch) so UI thread
        // never calls bare `tokio::spawn` and rapid toggles execute strictly in order.
        let (tx, mut rx) = mpsc::unbounded_channel::<SideEffect>();
        *self
            .side_effect_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(tx);
        let c0 = Arc::clone(self);
        tokio::spawn(async move {
            while let Some(effect) = rx.recv().await {
                match effect {
                    SideEffect::SetAutostart(enable) => {
                        let res = match std::env::current_exe() {
                            Ok(exe) => tokio::task::spawn_blocking(move || {
                                autostart::set_autostart(enable, &exe)
                            })
                            .await
                            .unwrap_or_else(|e| Err(e.to_string())),
                            Err(e) => Err(e.to_string()),
                        };
                        if let Err(e) = res {
                            {
                                let mut g = c0.data.lock().unwrap_or_else(|e| e.into_inner());
                                g.settings.autostart = !enable;
                            }
                            let _ = c0.save();
                            let msg = format!("Autostart update failed: {e}");
                            c0.logbook.push_system("error", msg.clone());
                            c0.push_ui_error(msg);
                        }
                    }
                    SideEffect::SetLiveKillSwitch {
                        enable,
                        singbox_path,
                    } => {
                        // Serialize strictly with connect()/disconnect()/unlock_network() so a
                        // live toggle can NEVER re-lock Windows Firewall after the user disconnects!
                        let _fw = c0.supervisor.firewall_lock.lock().await;
                        let start_gen = c0.supervisor.generation();
                        let tun_snap = c0.supervisor.snapshot();
                        if tun_snap.state != ConnectionState::Connected
                            || !tun_snap.tunnel_mode.uses_tun()
                        {
                            continue;
                        }
                        let ks_file = c0.paths.killswitch_file();
                        let res = if enable {
                            match (
                                c0.paths.find_singbox(&singbox_path),
                                std::env::current_exe().ok(),
                            ) {
                                (Some(sb), Some(app)) => tokio::task::spawn_blocking(move || {
                                    firewall::enable_kill_switch(
                                        &ks_file,
                                        &sb,
                                        &app,
                                        TUN_ADAPTER_NAME,
                                    )
                                })
                                .await
                                .unwrap_or_else(|e| Err(e.to_string())),
                                _ => Err("sing-box binary not found for kill switch".into()),
                            }
                        } else {
                            tokio::task::spawn_blocking(move || {
                                firewall::disable_kill_switch(&ks_file)
                            })
                            .await
                            .unwrap_or_else(|e| Err(e.to_string()))
                        };
                        match res {
                            Ok(()) => {
                                // Re-check generation inside firewall_lock: if disconnect raced
                                // during enable, immediately undo the firewall block!
                                if enable && c0.supervisor.generation() != start_gen {
                                    let ks_undo = c0.paths.killswitch_file();
                                    let _ = tokio::task::spawn_blocking(move || {
                                        firewall::disable_kill_switch(&ks_undo)
                                    })
                                    .await;
                                    c0.refresh_ks_cache_async().await;
                                    continue;
                                }
                                c0.refresh_ks_cache_async().await;
                                c0.supervisor.update_snapshot_if_gen(start_gen, |s| {
                                    s.kill_switch_engaged = enable;
                                });
                                c0.wake_ui();
                            }
                            Err(e) => {
                                {
                                    let mut g =
                                        c0.data.lock().unwrap_or_else(|e| e.into_inner());
                                    g.settings.kill_switch = !enable;
                                }
                                let _ = c0.save();
                                c0.refresh_ks_cache_async().await;
                                let ks_actual = c0.cached_ks_file.load(Ordering::Acquire);
                                c0.supervisor
                                    .update_snapshot(|s| s.kill_switch_engaged = ks_actual);
                                let msg = format!("Kill switch toggle failed: {e}");
                                c0.logbook.push_system("error", msg.clone());
                                c0.push_ui_error(msg);
                            }
                        }
                    }
                }
            }
        });

        // 1. Stale session / firewall / WinINET recovery + orphan server cleanup
        let c1 = Arc::clone(self);
        tokio::spawn(async move {
            c1.supervisor
                .recover_stale_session(&c1.paths, &c1.logbook)
                .await;
            c1.refresh_ks_cache_async().await;
            if !c1.supervisor.snapshot().state.is_active() && c1.cleanup_removed_servers() {
                let _ = c1.save();
            }
            c1.wake_ui();
        });

        // 2. Daily Iranian dataset auto-updater (runs when disconnected OR in Global mode where
        //    `.srs` files aren't locked by sing-box; also wakes immediately when dataset URLs change).
        let c2 = Arc::clone(self);
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(300));
            ticker.tick().await;
            tokio::time::sleep(Duration::from_secs(12)).await;
            loop {
                let (auto_ds, settings) = {
                    let g = c2.data.lock().unwrap_or_else(|e| e.into_inner());
                    (g.settings.auto_update_datasets, g.settings.clone())
                };
                let tun = c2.supervisor.snapshot();
                let srs_locked =
                    tun.state.is_active() && tun.routing_mode == RoutingMode::Smart;
                if auto_ds && !srs_locked {
                    let active_meta = c2.datasets.status().active_meta;
                    let last = active_meta.as_ref().map(|m| m.updated_at).unwrap_or(0);
                    let source_changed = active_meta.as_ref().is_some_and(|m| {
                        m.geoip_url.trim() != settings.geoip_url.trim()
                            || m.geosite_url.trim() != settings.geosite_url.trim()
                    });
                    let day_ms = 24 * 60 * 60 * 1000u64;
                    if source_changed || now_ms().saturating_sub(last) >= day_ms {
                        let client = c2.build_http_client(true);
                        match c2.datasets.update(&client, &settings).await {
                            Ok(_) => {
                                c2.refresh_fingerprint_cache();
                                c2.logbook
                                    .push_system("info", "Iranian rule-sets updated automatically");
                                c2.wake_ui();
                            }
                            Err(e) => {
                                c2.logbook
                                    .push_system("error", format!("Auto dataset update failed: {e}"));
                            }
                        }
                    }
                }
                tokio::select! {
                    _ = ticker.tick() => {}
                    _ = c2.dataset_wake.notified() => {}
                }
            }
        });

        // 3. Subscription auto-refresh loop (checks once per minute)
        let c3 = Arc::clone(self);
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(60));
            ticker.tick().await;
            loop {
                ticker.tick().await;
                let now = now_ms();
                let due: Vec<String> = {
                    let g = c3.data.lock().unwrap_or_else(|e| e.into_inner());
                    let Some(interval_secs) = g.settings.subscription_refresh.seconds() else {
                        continue;
                    };
                    let interval_ms = interval_secs.saturating_mul(1000);
                    g.subscriptions
                        .iter()
                        .filter(|s| {
                            s.auto_update
                                && s.retry_after.is_none_or(|t| now >= t)
                                && now.saturating_sub(s.last_updated.unwrap_or(0)) >= interval_ms
                        })
                        .map(|s| s.id.clone())
                        .collect()
                };
                for sub_id in due {
                    let _ = c3.refresh_subscription(&sub_id).await;
                }
            }
        });

        // 4. Unified Auto-Failover + Sleep/Wake & Network-Change Recovery Watchdog + traffic persistence
        let c4 = Arc::clone(self);
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(5));
            // Always wait a full 5s after the loop body completes so long async awaits (e.g.,
            // auto-failover batch probes) never cause burst ticks or false sleep-jump detections!
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            ticker.tick().await;
            let mut save_counter = 0u32;
            let mut net_gen: Option<u64> = None;
            let mut baseline_sig: Option<String> = None;
            let mut pending_sig: Option<String> = None;
            let mut pending_wake_reconnect = false;

            loop {
                let last_wall_secs = crate::state::now_secs();
                ticker.tick().await;
                let now_s = crate::state::now_secs();
                let wall_jump = now_s.saturating_sub(last_wall_secs);

                save_counter = save_counter.wrapping_add(1);
                if save_counter.is_multiple_of(12) && c4.dirty_traffic.swap(false, Ordering::AcqRel)
                {
                    let _ = c4.save();
                }

                let snap = c4.supervisor.snapshot();
                if snap.state != ConnectionState::Connected {
                    net_gen = None;
                    baseline_sig = None;
                    pending_sig = None;
                    pending_wake_reconnect = false;
                    continue;
                }

                let cur_gen = c4.supervisor.generation();
                let auto_net_rec = c4
                    .data
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .settings
                    .auto_reconnect_on_network_change;

                if auto_net_rec {
                    let woke_from_sleep = wall_jump >= 20;
                    if woke_from_sleep {
                        pending_wake_reconnect = true;
                        baseline_sig = None;
                        pending_sig = None;
                    }
                    let cur_sig = tokio::task::spawn_blocking(|| {
                        physical_network_signature(TUN_ADAPTER_NAME)
                    })
                    .await
                    .ok()
                    .flatten();

                    if pending_wake_reconnect {
                        let online = if cur_sig.is_some() {
                            true
                        } else if woke_from_sleep {
                            tokio::time::sleep(Duration::from_secs(2)).await;
                            tokio::task::spawn_blocking(|| {
                                physical_network_signature(TUN_ADAPTER_NAME)
                            })
                            .await
                            .ok()
                            .flatten()
                            .is_some()
                        } else {
                            false
                        };
                        if online {
                            c4.reconnect_after_network_event(cur_gen, "System wake from sleep")
                                .await;
                            net_gen = None;
                            baseline_sig = None;
                            pending_sig = None;
                            pending_wake_reconnect = false;
                            continue;
                        }
                    } else if net_gen != Some(cur_gen) {
                        net_gen = Some(cur_gen);
                        baseline_sig = cur_sig.clone();
                        pending_sig = None;
                    } else if let Some(new_sig) = cur_sig {
                        if baseline_sig.as_deref() != Some(new_sig.as_str()) {
                            if baseline_sig.is_none() {
                                c4.reconnect_after_network_event(
                                    cur_gen,
                                    "Network link restored",
                                )
                                .await;
                                net_gen = None;
                                baseline_sig = None;
                                pending_sig = None;
                                continue;
                            } else if pending_sig.as_deref() == Some(new_sig.as_str()) {
                                c4.reconnect_after_network_event(
                                    cur_gen,
                                    "Active network interface changed",
                                )
                                .await;
                                net_gen = None;
                                baseline_sig = None;
                                pending_sig = None;
                                continue;
                            } else {
                                pending_sig = Some(new_sig);
                            }
                        } else {
                            pending_sig = None;
                        }
                    } else {
                        baseline_sig = None;
                        pending_sig = None;
                    }
                } else {
                    pending_wake_reconnect = false;
                }

                c4.check_auto_failover().await;
            }
        });
    }

    async fn reconnect_after_network_event(self: &Arc<Self>, start_gen: u64, reason: &str) {
        if self.supervisor.generation() != start_gen
            || self.supervisor.snapshot().state != ConnectionState::Connected
        {
            return;
        }
        if self
            .failover_in_progress
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        let _reset_guard = AtomicResetGuard(&self.failover_in_progress);
        if self.supervisor.generation() != start_gen
            || self.supervisor.snapshot().state != ConnectionState::Connected
        {
            return;
        }
        self.logbook
            .push_system("info", format!("{reason} — reconnecting tunnel cleanly"));
        self.supervisor.update_snapshot_if_gen(start_gen, |s| {
            if s.state == ConnectionState::Connected {
                s.state = ConnectionState::Reconnecting;
            }
        });
        self.wake_ui();
        if let Err(e) = self.connect().await {
            self.logbook
                .push_system("error", format!("Auto-reconnect after network change failed: {e}"));
            self.supervisor.update_snapshot_if_gen(start_gen, |s| {
                if s.state == ConnectionState::Reconnecting {
                    s.state = ConnectionState::Connected;
                }
            });
            self.wake_ui();
        }
    }

    async fn check_auto_failover(self: &Arc<Self>) {
        let snap = self.supervisor.snapshot();
        if snap.state != ConnectionState::Connected || snap.auto_select_active {
            return;
        }
        let start_gen = self.supervisor.generation();
        let (enabled, threshold, current_id, others) = {
            let g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            let cur = snap.server_id.clone();
            let alts: Vec<ServerNode> = g
                .servers
                .iter()
                .filter(|s| cur.as_deref() != Some(s.id.as_str()))
                .cloned()
                .collect();
            (
                g.settings.auto_failover,
                g.settings.failover_threshold.max(1),
                cur,
                alts,
            )
        };
        if !enabled || snap.consecutive_probe_failures < threshold || others.is_empty() {
            return;
        }
        if self
            .failover_in_progress
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        let _reset_guard = AtomicResetGuard(&self.failover_in_progress);

        self.logbook.push_system(
            "info",
            format!(
                "Active server failed {} checks; probing {} backup server(s) for failover",
                snap.consecutive_probe_failures,
                others.len()
            ),
        );
        // Atomically guard the transition to `Reconnecting` with `start_gen` so a concurrent
        // manual switch/reconnect can never get stuck in `Reconnecting`.
        let entered = self.supervisor.update_snapshot_if_gen(start_gen, |s| {
            if s.state == ConnectionState::Connected {
                s.state = ConnectionState::Reconnecting;
            }
        });
        if !entered || self.supervisor.snapshot().state != ConnectionState::Reconnecting {
            return;
        }
        self.wake_ui();

        let best = self.find_fastest_from(others).await;

        // Re-validate state after async probe: user may have disconnected, switched servers,
        // disabled auto-failover, or deleted the candidate while probes were running.
        if self.supervisor.generation() != start_gen
            || self.supervisor.snapshot().state != ConnectionState::Reconnecting
        {
            return;
        }

        let still_allowed = |candidate_id: &str| {
            let g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            g.settings.auto_failover
                && !g.settings.auto_select_fastest
                && g.servers.iter().any(|s| s.id == candidate_id)
        };

        if let Some((best_id, ms)) = best {
            if Some(best_id.as_str()) != current_id.as_deref() && still_allowed(&best_id) {
                // Re-check generation right before mutating active_server_id & reconnecting!
                if self.supervisor.generation() != start_gen
                    || self.supervisor.snapshot().state != ConnectionState::Reconnecting
                {
                    return;
                }
                {
                    let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
                    if self.supervisor.generation() != start_gen {
                        return;
                    }
                    g.active_server_id = Some(best_id.clone());
                }
                let _ = self.save();
                self.logbook.push_system(
                    "info",
                    format!("Auto-failover switching to reachable server ({ms} ms)"),
                );
                if self.supervisor.generation() != start_gen {
                    return;
                }
                if let Err(e) = self.connect().await {
                    self.logbook
                        .push_system("error", format!("Auto-failover connect failed: {e}"));
                    // Ensure UI never stays stuck in `Reconnecting` if connect() rejected early.
                    self.supervisor.update_snapshot_if_gen(start_gen, |s| {
                        if s.state == ConnectionState::Reconnecting {
                            s.state = ConnectionState::Connected;
                            s.consecutive_probe_failures = 0;
                        }
                    });
                    self.wake_ui();
                }
                return;
            }
        }

        self.supervisor.update_snapshot_if_gen(start_gen, |s| {
            if s.state == ConnectionState::Reconnecting {
                s.state = ConnectionState::Connected;
                s.consecutive_probe_failures = 0;
            }
        });
        self.wake_ui();
    }

    pub async fn connect(self: &Arc<Self>) -> Result<(), String> {
        let (node, all_nodes, settings, rules, generated_pw) = {
            let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            let mut gen = false;
            if g.settings.lan_share && g.settings.lan_auth && g.settings.lan_password.is_empty() {
                g.settings.lan_password = generate_lan_password();
                gen = true;
            }
            let node = g
                .active_server_id
                .as_ref()
                .and_then(|id| g.servers.iter().find(|s| &s.id == id))
                .cloned();
            (
                node,
                g.servers.clone(),
                g.settings.clone(),
                g.rules.clone(),
                gen,
            )
        };
        if generated_pw {
            let _ = self.save();
        }

        let c_traffic = Arc::clone(self);
        let on_traffic = Arc::new(move |direct: (u64, u64), proxied: (u64, u64)| {
            c_traffic.record_traffic_delta(direct, proxied);
        });
        let c_notify = Arc::clone(self);
        let on_notify = Arc::new(move || {
            c_notify.wake_ui();
        });

        let res = self
            .supervisor
            .connect(
                &self.paths,
                &self.datasets,
                &self.logbook,
                node,
                all_nodes,
                settings,
                rules,
                on_traffic,
                on_notify,
            )
            .await;
        self.refresh_ks_cache_async().await;
        res
    }

    /// Selects a server and seamlessly reconnects if the tunnel is currently connected or reconnecting.
    /// Rolls back selection cleanly if Step 1 pre-flight validation fails while preserving the running tunnel,
    /// and only prunes stale upstream-removed servers after reconnection succeeds!
    pub async fn switch_server(self: &Arc<Self>, id: String) -> Result<(), String> {
        let pre_gen = self.supervisor.generation();
        let (prev_active, prev_auto) = {
            let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            if !g.servers.iter().any(|s| s.id == id) {
                return Err("Server not found".into());
            }
            let prev = (g.active_server_id.clone(), g.settings.auto_select_fastest);
            g.active_server_id = Some(id.clone());
            g.settings.auto_select_fastest = false;
            prev
        };
        self.save()?;
        self.wake_ui();
        let state = self.supervisor.snapshot().state;
        if matches!(state, ConnectionState::Connected | ConnectionState::Reconnecting) {
            if let Err(e) = self.connect().await {
                if self.supervisor.generation() == pre_gen {
                    {
                        let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
                        g.active_server_id = prev_active;
                        g.settings.auto_select_fastest = prev_auto;
                    }
                    let _ = self.save();
                    self.wake_ui();
                }
                return Err(e);
            }
        }
        // Now that the new server is active (or tunnel is disconnected), prune stale removed servers.
        let pruned = {
            let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            let stale: HashSet<String> = g
                .removed_server_ids
                .iter()
                .filter(|rid| rid.as_str() != id.as_str())
                .cloned()
                .collect();
            if !stale.is_empty() {
                g.servers.retain(|s| !stale.contains(&s.id));
                g.removed_server_ids.retain(|rid| !stale.contains(rid));
                true
            } else {
                false
            }
        };
        if pruned {
            let _ = self.save();
            self.wake_ui();
        }
        Ok(())
    }

    /// Enables or disables native sing-box `urltest` auto-selection, reconnecting if connected.
    pub async fn set_auto_select(self: &Arc<Self>, enabled: bool) -> Result<(), String> {
        let pre_gen = self.supervisor.generation();
        let prev_auto = {
            let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            let prev = g.settings.auto_select_fastest;
            g.settings.auto_select_fastest = enabled;
            prev
        };
        self.save()?;
        self.wake_ui();
        let state = self.supervisor.snapshot().state;
        if matches!(state, ConnectionState::Connected | ConnectionState::Reconnecting) {
            if let Err(e) = self.connect().await {
                if self.supervisor.generation() == pre_gen {
                    {
                        let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
                        g.settings.auto_select_fastest = prev_auto;
                    }
                    let _ = self.save();
                    self.wake_ui();
                }
                return Err(e);
            }
        }
        Ok(())
    }

    pub async fn disconnect(self: &Arc<Self>) -> Result<(), String> {
        let c_notify = Arc::clone(self);
        let on_notify: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            c_notify.wake_ui();
        });
        let res = self
            .supervisor
            .disconnect(&self.paths, &self.logbook, &on_notify)
            .await;
        self.refresh_ks_cache_async().await;
        if self.cleanup_removed_servers() {
            let _ = self.save();
        } else {
            self.flush_traffic();
        }
        self.dataset_wake.notify_one();
        self.wake_ui();
        res
    }

    /// Flushes any unsaved daily traffic deltas to encrypted disk storage immediately.
    pub fn flush_traffic(&self) {
        if self.dirty_traffic.swap(false, Ordering::AcqRel) {
            let _ = self.save();
        }
    }

    pub async fn unlock_network(self: &Arc<Self>) -> Result<(), String> {
        let _fw = self.supervisor.firewall_lock.lock().await;
        let ks = self.paths.killswitch_file();
        let sp = self.paths.sysproxy_file();
        let lan = self.paths.lan_firewall_file();
        let can_fw = self.elevated || can_use_kill_switch();
        let errs = tokio::task::spawn_blocking(move || {
            let mut out = Vec::new();
            if can_fw {
                if let Err(e) = firewall::disable_kill_switch(&ks) {
                    out.push(format!("Kill Switch: {e}"));
                }
                if let Err(e) = firewall::remove_lan_rules(&lan) {
                    out.push(format!("LAN rules: {e}"));
                }
            } else if ks.exists() {
                out.push("Elevated privileges required to unlock the system firewall".to_string());
            }
            if let Err(e) = proxy::restore_system_proxy(&sp) {
                out.push(format!("System proxy: {e}"));
            }
            remove_tun_routes(TUN_ADAPTER_NAME);
            out
        })
        .await
        .map_err(|e| e.to_string())?;

        self.refresh_ks_cache_async().await;
        let ks_still_on = self.cached_ks_file.load(Ordering::Acquire);
        self.supervisor.update_snapshot(|s| {
            s.kill_switch_engaged = ks_still_on;
            s.lan_firewall_open = self.paths.lan_firewall_file().exists();
        });
        if !errs.is_empty() {
            let msg = errs.join("; ");
            self.logbook.push_system("error", msg.clone());
            self.wake_ui();
            return Err(msg);
        }
        self.logbook
            .push_system("info", "Network unlocked and firewall/proxy defaults restored");
        self.wake_ui();
        Ok(())
    }

    fn cleanup_removed_servers(&self) -> bool {
        let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
        if g.removed_server_ids.is_empty() {
            return false;
        }
        let stale: HashSet<String> = g.removed_server_ids.drain(..).collect();
        g.servers.retain(|s| !stale.contains(&s.id));
        if g.active_server_id
            .as_ref()
            .is_some_and(|id| stale.contains(id))
        {
            g.active_server_id = g.servers.first().map(|s| s.id.clone());
        }
        true
    }

    fn record_traffic_delta(&self, direct: (u64, u64), proxied: (u64, u64)) {
        if direct == (0, 0) && proxied == (0, 0) {
            return;
        }
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        let _save_guard = self.save_mu.lock().unwrap_or_else(|e| e.into_inner());
        let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
        let idx = match g.traffic_history.iter().position(|d| d.day == today) {
            Some(i) => i,
            None => {
                g.traffic_history.push(DayTraffic {
                    day: today,
                    ..Default::default()
                });
                g.traffic_history.len() - 1
            }
        };
        let day = &mut g.traffic_history[idx];
        day.direct_up = day.direct_up.saturating_add(direct.0);
        day.direct_down = day.direct_down.saturating_add(direct.1);
        day.proxy_up = day.proxy_up.saturating_add(proxied.0);
        day.proxy_down = day.proxy_down.saturating_add(proxied.1);
        if g.traffic_history.len() > 60 {
            let excess = g.traffic_history.len() - 60;
            g.traffic_history.drain(0..excess);
        }
        let cloned = g.clone();
        drop(g);
        *self.persisted_arc.lock().unwrap_or_else(|e| e.into_inner()) = Arc::new(cloned);
        self.dirty_traffic.store(true, Ordering::Release);
    }

    // ─── Servers & Subscriptions ────────────────────────────────────────────

    pub fn import_links(&self, raw: &str) -> Result<(usize, usize, Vec<String>), String> {
        let report = parse_import_text(raw, None);
        if report.nodes.is_empty() {
            return Err(report
                .errors
                .into_iter()
                .next()
                .unwrap_or_else(|| "No valid servers found".into()));
        }

        let (added, skipped) = {
            let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            let mut existing: HashSet<String> =
                g.servers.iter().map(|s| s.identity_key()).collect();
            let mut added = 0usize;
            let mut skipped = 0usize;
            for node in report.nodes {
                let key = node.identity_key();
                if existing.insert(key) {
                    if g.active_server_id.is_none() {
                        g.active_server_id = Some(node.id.clone());
                    }
                    g.servers.push(node);
                    added += 1;
                } else {
                    skipped += 1;
                }
            }
            (added, skipped)
        };
        self.save()?;
        self.wake_ui();
        Ok((added, skipped, report.errors))
    }

    pub async fn add_subscription(
        &self,
        url: String,
        custom_name: String,
        auto_update: bool,
    ) -> Result<(Subscription, MergeSummary), String> {
        let trimmed_url = url.trim().to_string();
        let sub_id = new_id();
        let client = self.http_client();
        let fetched = fetch_subscription(&client, &trimmed_url, sub_id.clone()).await?;

        let (sub_out, summary) = {
            let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            let auto_name = custom_name.trim().is_empty();
            let name = if auto_name {
                fetched
                    .title
                    .clone()
                    .unwrap_or_else(|| format!("Subscription {}", g.subscriptions.len() + 1))
            } else {
                custom_name.trim().to_string()
            };
            g.subscriptions.push(Subscription {
                id: sub_id.clone(),
                name,
                auto_name,
                auto_update,
                url: trimmed_url,
                ..Default::default()
            });
            let running = self.supervisor.snapshot().state.is_active();
            let summary = merge_subscription_servers(&mut g, &sub_id, fetched, running);
            let sub_out = g
                .subscriptions
                .iter()
                .find(|s| s.id == sub_id)
                .cloned()
                .unwrap_or_default();
            (sub_out, summary)
        };

        self.save()?;
        self.wake_ui();
        Ok((sub_out, summary))
    }

    pub async fn refresh_subscription(&self, sub_id: &str) -> Result<MergeSummary, String> {
        let url = {
            let g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            g.subscriptions
                .iter()
                .find(|s| s.id == sub_id)
                .map(|s| s.url.clone())
                .ok_or_else(|| "Subscription not found".to_string())?
        };

        let client = self.http_client();
        match fetch_subscription(&client, &url, sub_id.to_string()).await {
            Ok(fetched) => {
                let running = self.supervisor.snapshot().state.is_active();
                let summary = {
                    let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
                    // Guard against subscription deleted while the HTTP fetch was in flight.
                    if !g.subscriptions.iter().any(|s| s.id == sub_id) {
                        return Err("Subscription was removed during refresh".into());
                    }
                    merge_subscription_servers(&mut g, sub_id, fetched, running)
                };
                self.save()?;
                self.wake_ui();
                Ok(summary)
            }
            Err(err) => {
                {
                    let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(sub) = g.subscriptions.iter_mut().find(|s| s.id == sub_id) {
                        sub.failed_updates = sub.failed_updates.saturating_add(1);
                        let backoff_mins = (5u64 << (sub.failed_updates.min(9) - 1)).min(24 * 60);
                        sub.retry_after = Some(now_ms() + backoff_mins * 60 * 1000);
                        sub.last_error = Some(err.clone());
                    }
                }
                let _ = self.save();
                self.wake_ui();
                Err(err)
            }
        }
    }

    pub async fn refresh_all_subscriptions(&self) -> (usize, usize) {
        let ids: Vec<String> = {
            let g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            g.subscriptions.iter().map(|s| s.id.clone()).collect()
        };
        let mut ok = 0usize;
        let mut fail = 0usize;
        for id in ids {
            match self.refresh_subscription(&id).await {
                Ok(_) => ok += 1,
                Err(_) => fail += 1,
            }
        }
        (ok, fail)
    }

    /// Refreshes all subscriptions that have `auto_update` enabled (used immediately on startup).
    pub async fn refresh_auto_subscriptions(&self) -> (usize, usize) {
        let ids: Vec<String> = {
            let g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            g.subscriptions
                .iter()
                .filter(|s| s.auto_update)
                .map(|s| s.id.clone())
                .collect()
        };
        if ids.is_empty() {
            return (0, 0);
        }
        let mut ok = 0usize;
        let mut fail = 0usize;
        for id in ids {
            match self.refresh_subscription(&id).await {
                Ok(_) => ok += 1,
                Err(_) => fail += 1,
            }
        }
        self.logbook.push_system(
            "info",
            format!("Startup subscription refresh completed: {ok} ok, {fail} failed"),
        );
        (ok, fail)
    }

    pub fn rename_subscription(&self, sub_id: &str, new_name: &str) -> Result<(), String> {
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return Err("Subscription name cannot be empty".into());
        }
        {
            let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            let sub = g
                .subscriptions
                .iter_mut()
                .find(|s| s.id == sub_id)
                .ok_or_else(|| "Subscription not found".to_string())?;
            sub.name = trimmed.to_string();
            sub.auto_name = false;
        }
        self.save()?;
        self.wake_ui();
        Ok(())
    }

    pub fn remove_subscription(&self, sub_id: &str) -> Result<(), String> {
        let tun = self.supervisor.snapshot();
        if tun.state.is_active() {
            if tun.auto_select_active {
                return Err("Disconnect Auto (Fastest) before removing a subscription".into());
            }
            if let Some(active_tun_id) = tun.server_id.as_deref() {
                let g = self.data.lock().unwrap_or_else(|e| e.into_inner());
                if g.servers.iter().any(|s| {
                    s.id == active_tun_id && s.subscription_id.as_deref() == Some(sub_id)
                }) {
                    return Err(
                        "Disconnect the active server before removing its subscription".into(),
                    );
                }
            }
        }
        let removed_ids: Vec<String> = {
            let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            let ids: Vec<String> = g
                .servers
                .iter()
                .filter(|s| s.subscription_id.as_deref() == Some(sub_id))
                .map(|s| s.id.clone())
                .collect();
            let id_set: HashSet<&str> = ids.iter().map(String::as_str).collect();
            g.subscriptions.retain(|s| s.id != sub_id);
            g.servers
                .retain(|s| s.subscription_id.as_deref() != Some(sub_id));
            g.removed_server_ids
                .retain(|rid| !id_set.contains(rid.as_str()));
            if let Some(active) = &g.active_server_id {
                if !g.servers.iter().any(|s| &s.id == active) {
                    g.active_server_id = g.servers.first().map(|s| s.id.clone());
                }
            }
            ids
        };
        if !removed_ids.is_empty() {
            let mut lat = self.latencies.lock().unwrap_or_else(|e| e.into_inner());
            let mut spd = self.speeds.lock().unwrap_or_else(|e| e.into_inner());
            for id in &removed_ids {
                lat.remove(id);
                spd.remove(id);
            }
        }
        self.save()?;
        self.wake_ui();
        Ok(())
    }

    #[allow(dead_code)]
    pub fn set_active_server(&self, id: String) -> Result<(), String> {
        {
            let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            if !g.servers.iter().any(|s| s.id == id) {
                return Err("Server not found".into());
            }
            g.active_server_id = Some(id);
        }
        self.save()?;
        self.wake_ui();
        Ok(())
    }

    pub fn update_server(&self, updated: ServerNode) -> Result<(), String> {
        updated.validate()?;
        {
            let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            let slot = g
                .servers
                .iter_mut()
                .find(|s| s.id == updated.id)
                .ok_or_else(|| "Server not found".to_string())?;
            *slot = updated;
        }
        self.save()?;
        self.wake_ui();
        Ok(())
    }

    pub fn delete_server(&self, id: &str) -> Result<(), String> {
        let tun = self.supervisor.snapshot();
        if tun.state.is_active() {
            if tun.auto_select_active {
                return Err("Disconnect Auto (Fastest) before deleting servers".into());
            }
            if tun.server_id.as_deref() == Some(id) {
                return Err("Disconnect before deleting the active server".into());
            }
        }
        {
            let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            g.servers.retain(|s| s.id != id);
            g.removed_server_ids.retain(|rid| rid != id);
            if g.active_server_id.as_deref() == Some(id) {
                g.active_server_id = g.servers.first().map(|s| s.id.clone());
            }
        }
        self.latencies
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id);
        self.speeds
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id);
        self.save()?;
        self.wake_ui();
        Ok(())
    }

    /// Toggles the pinned/favorite (`★`) star on a server so it floats to the top of Servers,
    /// Command Palette (`Ctrl+K`), and System Tray menus.
    pub fn toggle_server_favorite(&self, id: &str) -> Result<bool, String> {
        let next = {
            let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            let slot = g
                .servers
                .iter_mut()
                .find(|s| s.id == id)
                .ok_or_else(|| "Server not found".to_string())?;
            slot.favorite = !slot.favorite;
            slot.favorite
        };
        self.save()?;
        self.wake_ui();
        Ok(next)
    }

    /// Bulk-deletes unreachable/dead server IDs in a single encrypted save while refusing to
    /// delete any server currently backing an active tunnel.
    pub fn delete_servers_bulk(&self, ids: &[String]) -> Result<usize, String> {
        if ids.is_empty() {
            return Ok(0);
        }
        let tun = self.supervisor.snapshot();
        let running = tun.state.is_active();
        if running && tun.auto_select_active {
            return Err("Disconnect Auto (Fastest) before bulk-deleting servers".into());
        }
        let active_tun_id = running.then(|| tun.server_id.clone()).flatten();

        let target: HashSet<&str> = ids
            .iter()
            .map(String::as_str)
            .filter(|id| active_tun_id.as_deref() != Some(*id))
            .collect();
        if target.is_empty() {
            return Ok(0);
        }

        let removed: Vec<String> = {
            let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            let mut deleted = Vec::new();
            g.servers.retain(|s| {
                if target.contains(s.id.as_str()) {
                    deleted.push(s.id.clone());
                    false
                } else {
                    true
                }
            });
            g.removed_server_ids
                .retain(|rid| !target.contains(rid.as_str()));
            if g.active_server_id
                .as_deref()
                .is_some_and(|aid| target.contains(aid))
            {
                g.active_server_id = g.servers.first().map(|s| s.id.clone());
            }
            deleted
        };

        if removed.is_empty() {
            return Ok(0);
        }
        {
            let mut lat = self.latencies.lock().unwrap_or_else(|e| e.into_inner());
            let mut spd = self.speeds.lock().unwrap_or_else(|e| e.into_inner());
            for id in &removed {
                lat.remove(id);
                spd.remove(id);
            }
        }
        self.save()?;
        self.wake_ui();
        Ok(removed.len())
    }

    // ─── Latency & Speed Probes ─────────────────────────────────────────────

    async fn resolve_probe_env(&self) -> Result<ProbeEnv, String> {
        let settings = self
            .data
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .settings
            .clone();
        let sb = self
            .paths
            .find_singbox(&settings.singbox_path)
            .ok_or_else(|| format!("{} not found", singbox_binary_name()))?;
        let need_auto_dns = settings.direct_dns.trim().eq_ignore_ascii_case(AUTO_DNS);
        let custom_dns = settings.direct_dns.trim().to_string();
        let tun_active = {
            let snap = self.supervisor.snapshot();
            snap.state.is_active() && snap.tunnel_mode.uses_tun()
        };

        let (dns, physical_iface) = tokio::task::spawn_blocking(move || {
            let dns = if need_auto_dns {
                resolve_physical_dns(TUN_ADAPTER_NAME)
                    .unwrap_or_else(|| FALLBACK_DIRECT_DNS.to_string())
            } else {
                custom_dns
            };
            let iface = if tun_active {
                resolve_physical_interface(TUN_ADAPTER_NAME)
            } else {
                None
            };
            (dns, iface)
        })
        .await
        .map_err(|e| e.to_string())?;

        Ok(ProbeEnv {
            singbox: sb,
            direct_dns: dns,
            tls_fragment_default: settings.tls_fragment_default,
            physical_iface,
            ping_url: settings.ping_test_url,
        })
    }

    async fn resolve_tcp_physical_bind(&self) -> Option<PhysicalBind> {
        let snap = self.supervisor.snapshot();
        if snap.state.is_active() && snap.tunnel_mode.uses_tun() && !snap.split_whitelist_active {
            tokio::task::spawn_blocking(|| resolve_physical_bind(TUN_ADAPTER_NAME))
                .await
                .ok()
                .flatten()
        } else {
            None
        }
    }

    pub async fn test_server_latency(&self, id: &str) -> Result<u64, String> {
        let (node, ping_mode) = {
            let g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            let node = g
                .servers
                .iter()
                .find(|s| s.id == id)
                .cloned()
                .ok_or_else(|| "Server not found".to_string())?;
            (node, g.settings.ping_mode)
        };
        let res = match ping_mode {
            PingMode::Tcp => {
                let phys_bind = self.resolve_tcp_physical_bind().await;
                measure_tcp_ping(&node, phys_bind).await
            }
            PingMode::RealDelay => {
                let env = self.resolve_probe_env().await?;
                measure_relay_delay(
                    &env.singbox,
                    &self.paths.runtime_dir,
                    &node,
                    &env.direct_dns,
                    env.tls_fragment_default,
                    env.physical_iface.as_deref(),
                    &env.ping_url,
                )
                .await
            }
        };
        {
            let mut map = self.latencies.lock().unwrap_or_else(|e| e.into_inner());
            map.insert(id.to_string(), res.as_ref().ok().copied());
        }
        self.wake_ui();
        res
    }

    pub async fn test_server_speed(&self, id: &str) -> Result<SpeedResult, String> {
        let node = {
            let g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            g.servers
                .iter()
                .find(|s| s.id == id)
                .cloned()
                .ok_or_else(|| "Server not found".to_string())?
        };
        let env = self.resolve_probe_env().await?;
        let res = measure_speed(
            &env.singbox,
            &self.paths.runtime_dir,
            &node,
            &env.direct_dns,
            env.tls_fragment_default,
            env.physical_iface.as_deref(),
            &env.ping_url,
        )
        .await?;
        {
            self.latencies
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(id.to_string(), Some(res.latency_ms));
            self.speeds
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(id.to_string(), res.clone());
        }
        self.wake_ui();
        Ok(res)
    }

    pub async fn test_all_servers(self: &Arc<Self>) -> usize {
        let _ping_guard = self.ping_lock.lock().await;
        let (nodes, ping_mode) = {
            let g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            (g.servers.clone(), g.settings.ping_mode)
        };
        if nodes.is_empty() {
            return 0;
        }
        let my_gen = self.ping_gen.fetch_add(1, Ordering::AcqRel) + 1;
        self.ping_done.store(0, Ordering::Release);
        self.ping_total.store(nodes.len(), Ordering::Release);
        let _prog_guard = PingProgressGuard {
            done: &self.ping_done,
            total: &self.ping_total,
            gen: &self.ping_gen,
            my_gen,
        };
        self.wake_ui();

        let c = Arc::clone(self);
        let results = match ping_mode {
            PingMode::Tcp => {
                let phys_bind = self.resolve_tcp_physical_bind().await;
                measure_batch_tcp_pings(&nodes, phys_bind, move |id, latency| {
                    c.latencies
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .insert(id.to_string(), latency);
                    c.ping_done.fetch_add(1, Ordering::AcqRel);
                    c.wake_ui();
                })
                .await
            }
            PingMode::RealDelay => {
                let Ok(env) = self.resolve_probe_env().await else {
                    return 0;
                };
                measure_batch_relay_delays(
                    &env.singbox,
                    &self.paths.runtime_dir,
                    &nodes,
                    &env.direct_dns,
                    env.tls_fragment_default,
                    env.physical_iface.as_deref(),
                    &env.ping_url,
                    move |id, latency| {
                        c.latencies
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .insert(id.to_string(), latency);
                        c.ping_done.fetch_add(1, Ordering::AcqRel);
                        c.wake_ui();
                    },
                )
                .await
            }
        };
        let ok = results.into_iter().filter(|(_, ms)| ms.is_some()).count();
        drop(_prog_guard);
        self.wake_ui();
        ok
    }

    async fn find_fastest_from(self: &Arc<Self>, nodes: Vec<ServerNode>) -> Option<(String, u64)> {
        let _ping_guard = self.ping_lock.lock().await;
        // Always use Real Delay (end-to-end HTTP 204 through proxy) for auto-selection & failover
        // so we never switch to a dead/blocked relay that only completed a local TCP handshake.
        let Ok(env) = self.resolve_probe_env().await else {
            return None;
        };
        let my_gen = self.ping_gen.fetch_add(1, Ordering::AcqRel) + 1;
        self.ping_done.store(0, Ordering::Release);
        self.ping_total.store(nodes.len(), Ordering::Release);
        let _prog_guard = PingProgressGuard {
            done: &self.ping_done,
            total: &self.ping_total,
            gen: &self.ping_gen,
            my_gen,
        };
        self.wake_ui();

        let c = Arc::clone(self);
        let results = measure_batch_relay_delays(
            &env.singbox,
            &self.paths.runtime_dir,
            &nodes,
            &env.direct_dns,
            env.tls_fragment_default,
            env.physical_iface.as_deref(),
            &env.ping_url,
            move |id, latency| {
                c.latencies
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(id.to_string(), latency);
                c.ping_done.fetch_add(1, Ordering::AcqRel);
                c.wake_ui();
            },
        )
        .await;
        let best = results
            .into_iter()
            .filter_map(|(id, ms)| ms.map(|v| (id, v)))
            .min_by_key(|(_, ms)| *ms);
        drop(_prog_guard);
        self.wake_ui();
        best
    }

    /// Probes all servers, selects the fastest one, turns off auto-select urltest,
    /// and seamlessly reconnects if the tunnel is currently running.
    pub async fn select_fastest_server(self: &Arc<Self>) -> Result<(String, u64), String> {
        let nodes = {
            let g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            g.servers.clone()
        };
        if nodes.is_empty() {
            return Err("Add at least one server first".into());
        }
        let Some((id, ms)) = self.find_fastest_from(nodes).await else {
            return Err("No reachable server answered the relay probe".into());
        };
        self.switch_server(id.clone()).await?;
        Ok((id, ms))
    }

    // ─── Rules, Settings & System Operations ────────────────────────────────

    pub fn save_rules(&self, rules: Vec<RoutingRule>) -> Result<(), String> {
        let mut clean = Vec::with_capacity(rules.len());
        for r in rules {
            clean.push(r.normalize()?);
        }
        {
            let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            g.rules = clean;
        }
        self.save()?;
        self.wake_ui();
        Ok(())
    }

    /// Adds or removes an executable from `settings.split_tunnel_apps` (Whitelist Split Tunneling).
    pub fn set_split_tunnel_app(&self, exe: &str, selected: bool) -> Result<(), String> {
        let prog = crate::state::normalize_program_name(exe)?;
        {
            let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            g.settings
                .split_tunnel_apps
                .retain(|a| !a.eq_ignore_ascii_case(&prog));
            if selected {
                g.settings.split_tunnel_apps.push(prog);
                g.settings.split_tunnel_apps.sort();
            }
        }
        self.save()?;
        self.wake_ui();
        Ok(())
    }

    pub fn set_app_rule(&self, exe: &str, action: Option<RuleAction>) -> Result<(), String> {
        let prog = crate::state::normalize_program_name(exe)?;
        {
            let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            g.rules
                .retain(|r| !(r.kind == RuleKind::ProcessName && r.value == prog));
            if let Some(act) = action {
                g.rules.insert(
                    0,
                    RoutingRule {
                        id: new_id(),
                        kind: RuleKind::ProcessName,
                        value: prog,
                        action: act,
                        enabled: true,
                        program: None,
                    },
                );
            }
        }
        self.save()?;
        self.wake_ui();
        Ok(())
    }

    pub fn set_site_for_app_rule(
        &self,
        exe: &str,
        host: &str,
        action: Option<RuleAction>,
    ) -> Result<(), String> {
        let prog = crate::state::normalize_program_name(exe)?;
        let raw_domain = host.trim().to_ascii_lowercase();
        let kind = if raw_domain.parse::<std::net::IpAddr>().is_ok() {
            RuleKind::Ip
        } else {
            RuleKind::Domain
        };
        // Normalize BEFORE matching/removing so URL inputs like `https://example.com/` never duplicate!
        let normalized_probe = RoutingRule {
            id: new_id(),
            kind,
            value: raw_domain,
            action: action.unwrap_or(RuleAction::Direct),
            enabled: true,
            program: Some(prog.clone()),
        }
        .normalize()?;
        let normalized_host = normalized_probe.value.clone();
        let new_rule = action.map(|_| normalized_probe);
        {
            let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            g.rules.retain(|r| {
                !(r.program.as_deref() == Some(prog.as_str())
                    && r.value.eq_ignore_ascii_case(&normalized_host))
            });
            if let Some(rule) = new_rule {
                g.rules.insert(0, rule);
            }
        }
        self.save()?;
        self.wake_ui();
        Ok(())
    }

    pub fn export_rules_json(&self) -> String {
        let g = self.data.lock().unwrap_or_else(|e| e.into_inner());
        serde_json::to_string_pretty(&serde_json::json!({
            "loneshieldRules": 1,
            "rules": &g.rules
        }))
        .unwrap_or_else(|_| "[]".into())
    }

    pub fn import_rules_json(&self, text: &str) -> Result<usize, String> {
        let val: serde_json::Value =
            serde_json::from_str(text).map_err(|e| format!("Invalid JSON: {e}"))?;
        let arr = val
            .get("rules")
            .unwrap_or(&val)
            .as_array()
            .ok_or_else(|| "Expected a JSON array of rules".to_string())?;
        if arr.len() > 2000 {
            return Err("Rules import exceeds 2000 rule limit".into());
        }
        let mut parsed = Vec::with_capacity(arr.len());
        for item in arr {
            let rule: RoutingRule =
                serde_json::from_value(item.clone()).map_err(|e| format!("Invalid rule: {e}"))?;
            parsed.push(rule.normalize()?);
        }
        let count = parsed.len();
        {
            let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            g.rules = parsed;
        }
        self.save()?;
        self.wake_ui();
        Ok(count)
    }

    pub fn update_settings(&self, mutate: impl FnOnce(&mut AppSettings)) -> Result<AppSettings, String> {
        let (prev, next) = {
            let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            let prev = g.settings.clone();
            mutate(&mut g.settings);
            clamp_settings(&mut g.settings);
            if g.settings.lan_share
                && g.settings.lan_auth
                && g.settings.lan_password.trim().is_empty()
            {
                g.settings.lan_password = generate_lan_password();
            }
            (prev, g.settings.clone())
        };
        if let Err(e) = self.save() {
            // Roll back in-memory mutation if DPAPI save fails!
            let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            g.settings = prev;
            drop(g);
            self.refresh_state_cache();
            return Err(e);
        }

        // Dispatch OS side effects via serialized worker channel (safe from any thread; no tokio::spawn panic).
        if let Some(tx) = self
            .side_effect_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            if prev.autostart != next.autostart {
                let _ = tx.send(SideEffect::SetAutostart(next.autostart));
            }
            let tun_snap = self.supervisor.snapshot();
            if prev.kill_switch != next.kill_switch
                && tun_snap.state == ConnectionState::Connected
                && tun_snap.tunnel_mode.uses_tun()
            {
                let _ = tx.send(SideEffect::SetLiveKillSwitch {
                    enable: next.kill_switch,
                    singbox_path: next.singbox_path.clone(),
                });
            }
        }

        if prev.geoip_url.trim() != next.geoip_url.trim()
            || prev.geosite_url.trim() != next.geosite_url.trim()
        {
            self.dataset_wake.notify_one();
        }

        self.wake_ui();
        Ok(next)
    }

    pub async fn update_datasets(&self) -> Result<DatasetMeta, String> {
        let settings = self
            .data
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .settings
            .clone();
        let client = self.http_client();
        let meta = self.datasets.update(&client, &settings).await?;
        self.refresh_fingerprint_cache();
        self.logbook
            .push_system("info", "Iranian GeoIP/GeoSite datasets updated");
        self.wake_ui();
        Ok(meta)
    }

    pub async fn check_singbox_version(&self, custom_path: Option<&str>) -> Result<String, String> {
        let (path_str, saved_path) = {
            let saved = self
                .data
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .settings
                .singbox_path
                .clone();
            let chosen = match custom_path {
                Some(p) => p.to_string(),
                None => saved.clone(),
            };
            (chosen, saved)
        };
        let bin_name = singbox_binary_name();
        let found_exe = self.paths.find_singbox(&path_str);
        if custom_path.is_none() || path_str.trim() == saved_path.trim() {
            self.cached_singbox_found
                .store(found_exe.is_some(), Ordering::Release);
            self.cached_can_use_tun.store(
                self.elevated || can_use_tun(found_exe.as_deref()),
                Ordering::Release,
            );
            self.tray_rev.fetch_add(1, Ordering::AcqRel);
            self.wake_ui();
        }
        let exe = found_exe.ok_or_else(|| {
            if !path_str.trim().is_empty() && self.elevated {
                format!("{bin_name} not found (elevated mode requires a root/administrator-protected {bin_name} path)")
            } else {
                format!("{bin_name} not found")
            }
        })?;
        let mut ver_cmd = tokio::process::Command::new(&exe);
        ver_cmd.arg("version");
        configure_tokio_command(&mut ver_cmd);
        let out = ver_cmd
            .output()
            .await
            .map_err(|e| format!("Failed to run {bin_name}: {e}"))?;
        if !out.status.success() {
            return Err(format!("sing-box exited with {}", out.status));
        }
        if let Some(saved_exe) = self.paths.find_singbox(&saved_path) {
            self.cached_singbox_found.store(true, Ordering::Release);
            self.cached_can_use_tun.store(
                self.elevated || can_use_tun(Some(&saved_exe)),
                Ordering::Release,
            );
            self.tray_rev.fetch_add(1, Ordering::AcqRel);
            self.wake_ui();
        }
        let first_line = String::from_utf8_lossy(&out.stdout)
            .lines()
            .next()
            .unwrap_or("sing-box")
            .trim()
            .to_string();
        Ok(first_line)
    }

    /// Fetches the current public exit IP and optional 2-letter ISO country code
    /// (`api.country.is` Cloudflare edge with seamless fallback to `api.ipify.org`).
    /// Always uses a fresh non-pooled HTTP client and routes through `probe-in` when TUN + Whitelist
    /// (`OnlySelected`) is active so Home displays the real VPN exit IP and destination flag!
    pub async fn fetch_public_ip(&self) -> Result<(String, Option<String>), String> {
        let client = self.build_http_client_opts(true, true);
        if let Ok(resp) = client
            .get("https://api.country.is/")
            .timeout(Duration::from_secs(4))
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(val) = resp.json::<serde_json::Value>().await {
                    if let Some(ip) = val
                        .get("ip")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| s.parse::<std::net::IpAddr>().is_ok())
                    {
                        let cc = val
                            .get("country")
                            .and_then(|v| v.as_str())
                            .map(|c| c.trim().to_ascii_uppercase())
                            .filter(|c| c.len() == 2 && c.bytes().all(|b| b.is_ascii_alphabetic()));
                        return Ok((ip.to_string(), cc));
                    }
                }
            }
        }

        let resp = client
            .get("https://api.ipify.org")
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Err(format!("IP lookup returned HTTP {}", resp.status()));
        }
        let text = resp.text().await.map_err(|e| e.to_string())?;
        let trimmed = text.trim().to_string();
        if trimmed.parse::<std::net::IpAddr>().is_ok() {
            Ok((trimmed, None))
        } else {
            Err("Invalid IP response".into())
        }
    }

    fn build_updater_client(&self) -> Result<reqwest::Client, String> {
        let snap = self.supervisor.snapshot();
        let proxy_url = if snap.state == ConnectionState::Connected {
            if snap.tunnel_mode == TunnelMode::Proxy {
                let port = snap.active_proxy_port.unwrap_or_else(|| {
                    self.data
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .settings
                        .proxy_port
                });
                Some(format!("http://127.0.0.1:{port}"))
            } else if snap.split_whitelist_active {
                self.supervisor.active_probe_proxy().map(|(port, secret)| {
                    format!(
                        "http://{}:{}@127.0.0.1:{port}",
                        crate::core::singbox::PROBE_AUTH_USER,
                        secret
                    )
                })
            } else {
                None
            }
        } else {
            None
        };
        updater::build_updater_http_client(proxy_url.as_deref())
    }

    pub async fn check_update(&self) -> Result<updater::UpdateInfo, String> {
        let client = self.build_updater_client()?;
        updater::check_latest_release(&client).await
    }

    pub async fn install_update(
        self: &Arc<Self>,
        info: updater::UpdateInfo,
        progress: Arc<updater::DownloadProgress>,
    ) -> Result<(), String> {
        if !info.update_available {
            return Err("Already running the latest version".into());
        }
        if progress.is_cancelled() {
            return Err("Update cancelled".into());
        }
        let url = info
            .installer_url
            .ok_or_else(|| "No Windows x64 installer asset found in this release".to_string())?;
        let client = self.build_updater_client()?;
        let (installer, expected_sha) = updater::download_and_verify_installer(
            &client,
            &url,
            info.sha256_url.as_deref(),
            Arc::clone(&progress),
        )
        .await?;

        struct InstallerCleanupGuard(Option<std::path::PathBuf>);
        impl Drop for InstallerCleanupGuard {
            fn drop(&mut self) {
                if let Some(p) = self.0.take() {
                    let _ = std::fs::remove_file(p);
                }
            }
        }
        let mut installer_guard = InstallerCleanupGuard(Some(installer.clone()));

        if progress.is_cancelled() {
            return Err("Update cancelled".into());
        }
        if self.supervisor.snapshot().state.is_active() {
            self.disconnect().await?;
        } else {
            let ks_check = self.paths.killswitch_file();
            let ks_on = tokio::task::spawn_blocking(move || firewall::is_active(&ks_check))
                .await
                .unwrap_or(false);
            if ks_on {
                self.unlock_network().await?;
            }
        }
        if progress.is_cancelled() {
            return Err("Update cancelled".into());
        }
        updater::launch_installer(&installer, &expected_sha)?;
        installer_guard.0 = None;
        Ok(())
    }

    pub fn toggle_rule_pack(&self, pack_id: &str, enabled: bool) -> Result<(), String> {
        {
            let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            let packs = &mut g.settings.enabled_packs;
            if enabled {
                if !packs.iter().any(|p| p == pack_id) {
                    packs.push(pack_id.to_string());
                }
            } else {
                packs.retain(|p| p != pack_id);
            }
        }
        self.save()?;
        self.wake_ui();
        Ok(())
    }

    pub async fn export_encrypted_backup(
        &self,
        path: std::path::PathBuf,
        password: String,
    ) -> Result<(), String> {
        let password = Zeroizing::new(password);
        let state = self.data.lock().unwrap_or_else(|e| e.into_inner()).clone();
        tokio::task::spawn_blocking(move || backup::write_backup_file(&path, &state, &password))
            .await
            .map_err(|e| e.to_string())??;
        self.logbook
            .push_system("info", "Exported encrypted LoneShield backup");
        Ok(())
    }

    pub async fn restore_encrypted_backup(
        self: &Arc<Self>,
        path: std::path::PathBuf,
        password: String,
    ) -> Result<usize, String> {
        let password = Zeroizing::new(password);
        let mut restored =
            tokio::task::spawn_blocking(move || backup::read_backup_file(&path, &password))
                .await
                .map_err(|e| e.to_string())??;
        // Sanitize & clamp restored settings, servers, subscriptions, rules, and pointers.
        restored.removed_server_ids.clear();
        restored.sanitize();

        let server_count = restored.servers.len();
        if self.supervisor.snapshot().state.is_active() {
            self.disconnect().await?;
        }

        // Persist first, rolling back in-memory state if DPAPI save fails.
        let prev_state = {
            let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            let prev = g.clone();
            *g = restored;
            prev
        };
        if let Err(e) = self.save() {
            let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            *g = prev_state;
            drop(g);
            self.refresh_state_cache();
            return Err(e);
        }

        if prev_state.settings.autostart {
            if let Some(tx) = self
                .side_effect_tx
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
            {
                let _ = tx.send(SideEffect::SetAutostart(false));
            }
        }

        self.latencies
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.speeds
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.logbook.push_system(
            "info",
            format!("Restored encrypted backup ({server_count} servers)"),
        );
        self.wake_ui();
        Ok(server_count)
    }

    pub async fn run_diagnostics(self: &Arc<Self>) -> DiagnosticsReport {
        let (settings, active_server) = {
            let g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            let active = g
                .active_server_id
                .as_ref()
                .and_then(|id| g.servers.iter().find(|s| &s.id == id))
                .cloned();
            (g.settings.clone(), active)
        };
        let snap = (*self.supervisor.snapshot()).clone();
        let probe_proxy = self.supervisor.active_probe_proxy();
        let report = run_quick_diagnostics(
            self.paths.clone(),
            self.datasets.status(),
            settings,
            active_server,
            snap,
            probe_proxy,
        )
        .await;
        self.wake_ui();
        report
    }

    pub fn logs(&self, kind: Option<LogKind>, route: Option<&str>) -> Vec<LogEntry> {
        self.logbook.snapshot(kind, route)
    }

    pub fn log_count(&self) -> usize {
        self.logbook.len()
    }

    pub fn clear_logs(&self) {
        self.logbook.clear();
        self.wake_ui();
    }
}

struct ProbeEnv {
    singbox: std::path::PathBuf,
    direct_dns: String,
    tls_fragment_default: bool,
    physical_iface: Option<String>,
    ping_url: String,
}

fn clamp_settings(s: &mut AppSettings) {
    s.clamp_and_normalize();
}
