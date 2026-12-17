//! Application service controller: orchestrates state persistence, tunnel operations,
//! subscriptions, server latency/speed probes, rule management, and background tasks.

pub mod logbook;

use crate::core::datasets::{DatasetManager, DatasetMeta, DatasetStatus};
use crate::core::diagnostics::{run_quick_diagnostics, DiagnosticsReport};
use crate::core::probe::{measure_relay_delay, measure_speed, SpeedResult};
use crate::core::singbox::TUN_ADAPTER_NAME;
use crate::core::{ConnectionState, CoreSupervisor, TunnelSnapshot};
use crate::parser::subscription::{
    fetch_subscription, merge_subscription_servers, MergeSummary,
};
use crate::parser::parse_import_text;
use crate::service::logbook::{LogEntry, LogKind, Logbook};
use crate::state::{
    backup, generate_lan_password, new_id, now_ms, AppPaths, AppSettings, DayTraffic, DpapiStore,
    PersistedState, RoutingRule, RuleAction, RuleKind, ServerNode, Subscription, AUTO_DNS,
    FALLBACK_DIRECT_DNS,
};
use crate::win::{
    autostart, firewall, is_elevated, proxy, resolve_physical_dns, updater, CREATE_NO_WINDOW,
};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Semaphore;

#[derive(Clone, Debug)]
pub struct AppSnapshot {
    pub persisted: PersistedState,
    pub tunnel: TunnelSnapshot,
    pub datasets: DatasetStatus,
    pub singbox_found: bool,
    pub elevated: bool,
    pub kill_switch_file_present: bool,
}

pub struct AppController {
    pub paths: AppPaths,
    store: DpapiStore,
    pub data: Mutex<PersistedState>,
    pub supervisor: Arc<CoreSupervisor>,
    pub datasets: Arc<DatasetManager>,
    pub logbook: Arc<Logbook>,
    pub http: reqwest::Client,
    pub elevated: bool,
    waker: Mutex<Option<cpui::Waker>>,
    latencies: Mutex<HashMap<String, Option<u64>>>,
    speeds: Mutex<HashMap<String, SpeedResult>>,
    dirty_traffic: AtomicBool,
    failover_in_progress: AtomicBool,
}

impl AppController {
    pub fn initialize() -> Result<(Arc<Self>, Option<String>), String> {
        let paths = AppPaths::resolve()?;
        Self::initialize_with_paths(paths)
    }

    pub fn initialize_in(data_dir: std::path::PathBuf) -> Result<(Arc<Self>, Option<String>), String> {
        let paths = AppPaths::resolve_at(data_dir)?;
        Self::initialize_with_paths(paths)
    }

    fn initialize_with_paths(paths: AppPaths) -> Result<(Arc<Self>, Option<String>), String> {
        let store = DpapiStore::new(paths.state_file());
        let (persisted, load_warning) = store.load();
        let http = reqwest::Client::builder()
            .user_agent(format!("LoneShield/{}", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| format!("Failed to construct HTTP client: {e}"))?;
        let logbook = Arc::new(Logbook::default());
        if let Some(w) = &load_warning {
            logbook.push_system("error", w.clone());
        }

        let ctrl = Arc::new(Self {
            datasets: Arc::new(DatasetManager::new(paths.datasets_dir.clone())),
            paths,
            store,
            data: Mutex::new(persisted),
            supervisor: Arc::new(CoreSupervisor::default()),
            logbook,
            http,
            elevated: is_elevated(),
            waker: Mutex::new(None),
            latencies: Mutex::new(HashMap::new()),
            speeds: Mutex::new(HashMap::new()),
            dirty_traffic: AtomicBool::new(false),
            failover_in_progress: AtomicBool::new(false),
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
        let http = reqwest::Client::builder().build().unwrap();
        Arc::new(Self {
            datasets: Arc::new(DatasetManager::new(paths.datasets_dir.clone())),
            paths,
            store,
            data: Mutex::new(PersistedState::default()),
            supervisor: Arc::new(CoreSupervisor::default()),
            logbook: Arc::new(Logbook::default()),
            http,
            elevated: true,
            waker: Mutex::new(None),
            latencies: Mutex::new(HashMap::new()),
            speeds: Mutex::new(HashMap::new()),
            dirty_traffic: AtomicBool::new(false),
            failover_in_progress: AtomicBool::new(false),
        })
    }

    pub fn set_waker(&self, waker: cpui::Waker) {
        *self.waker.lock().unwrap_or_else(|e| e.into_inner()) = Some(waker);
    }

    pub fn wake_ui(&self) {
        if let Some(w) = self.waker.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            w.wake();
        }
    }

    pub fn snapshot(&self) -> AppSnapshot {
        let persisted = self.data.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let singbox_found = self
            .paths
            .find_singbox(&persisted.settings.singbox_path)
            .is_some();
        AppSnapshot {
            persisted,
            tunnel: self.supervisor.snapshot(),
            datasets: self.datasets.status(),
            singbox_found,
            elevated: self.elevated,
            kill_switch_file_present: firewall::is_active(&self.paths.killswitch_file()),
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
        let state = self.data.lock().unwrap_or_else(|e| e.into_inner()).clone();
        self.store.save(&state)
    }

    pub fn start_background_tasks(self: &Arc<Self>) {
        // 1. Stale session / firewall / WinINET recovery
        let c1 = Arc::clone(self);
        tokio::spawn(async move {
            c1.supervisor
                .recover_stale_session(&c1.paths, &c1.logbook)
                .await;
            c1.wake_ui();
        });

        // 2. Daily Iranian dataset auto-updater (only while disconnected to avoid file lock contention)
        let c2 = Arc::clone(self);
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(3600));
            ticker.tick().await; // skip immediate first tick; give UI time to settle
            tokio::time::sleep(Duration::from_secs(15)).await;
            loop {
                let (auto_ds, settings) = {
                    let g = c2.data.lock().unwrap_or_else(|e| e.into_inner());
                    (g.settings.auto_update_datasets, g.settings.clone())
                };
                if auto_ds && !c2.supervisor.snapshot().state.is_active() {
                    let last = c2
                        .datasets
                        .status()
                        .active_meta
                        .map(|m| m.updated_at)
                        .unwrap_or(0);
                    let day_ms = 24 * 60 * 60 * 1000u64;
                    if now_ms().saturating_sub(last) >= day_ms {
                        match c2.datasets.update(&c2.http, &settings).await {
                            Ok(_) => {
                                c2.logbook.push_system("info", "Iranian rule-sets updated automatically");
                                c2.wake_ui();
                            }
                            Err(e) => {
                                c2.logbook
                                    .push_system("error", format!("Auto dataset update failed: {e}"));
                            }
                        }
                    }
                }
                ticker.tick().await;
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

        // 4. Unified Auto-Failover Watchdog + periodic traffic persistence
        let c4 = Arc::clone(self);
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(5));
            let mut save_counter = 0u32;
            loop {
                ticker.tick().await;
                save_counter = save_counter.wrapping_add(1);
                if save_counter % 12 == 0 && c4.dirty_traffic.swap(false, Ordering::AcqRel) {
                    let _ = c4.save();
                }
                c4.check_auto_failover().await;
            }
        });
    }

    async fn check_auto_failover(self: &Arc<Self>) {
        let snap = self.supervisor.snapshot();
        if snap.state != ConnectionState::Connected || snap.auto_select_active {
            return;
        }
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

        self.logbook.push_system(
            "info",
            format!(
                "Active server failed {} checks; probing {} backup server(s) for failover",
                snap.consecutive_probe_failures,
                others.len()
            ),
        );
        self.supervisor.update_snapshot(|s| {
            s.state = ConnectionState::Reconnecting;
        });
        self.wake_ui();

        let best = self.find_fastest_from(others).await;
        if let Some((best_id, ms)) = best {
            if Some(best_id.as_str()) != current_id.as_deref() {
                {
                    let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
                    g.active_server_id = Some(best_id.clone());
                }
                let _ = self.save();
                self.logbook.push_system(
                    "info",
                    format!("Auto-failover switching to reachable server ({ms} ms)"),
                );
                let _ = self.connect().await;
            }
        } else {
            self.supervisor.update_snapshot(|s| {
                if s.state == ConnectionState::Reconnecting {
                    s.state = ConnectionState::Connected;
                    s.consecutive_probe_failures = 0;
                }
            });
            self.wake_ui();
        }
        self.failover_in_progress.store(false, Ordering::SeqCst);
    }

    pub async fn connect(self: &Arc<Self>) -> Result<(), String> {
        let (node, all_nodes, settings, rules) = {
            let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            if g.settings.lan_share && g.settings.lan_auth && g.settings.lan_password.is_empty() {
                g.settings.lan_password = generate_lan_password();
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
            )
        };

        let c_traffic = Arc::clone(self);
        let on_traffic = Arc::new(move |direct: (u64, u64), proxied: (u64, u64)| {
            c_traffic.record_traffic_delta(direct, proxied);
        });
        let c_notify = Arc::clone(self);
        let on_notify = Arc::new(move || {
            c_notify.wake_ui();
        });

        self.supervisor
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
            .await
    }

    /// Selects a server and seamlessly reconnects if the tunnel is currently connected.
    pub async fn switch_server(self: &Arc<Self>, id: String) -> Result<(), String> {
        {
            let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            if !g.servers.iter().any(|s| s.id == id) {
                return Err("Server not found".into());
            }
            g.active_server_id = Some(id);
            g.settings.auto_select_fastest = false;
        }
        self.save()?;
        self.wake_ui();
        if self.supervisor.snapshot().state == ConnectionState::Connected {
            self.connect().await?;
        }
        Ok(())
    }

    /// Enables or disables native sing-box `urltest` auto-selection, reconnecting if connected.
    pub async fn set_auto_select(self: &Arc<Self>, enabled: bool) -> Result<(), String> {
        {
            let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            g.settings.auto_select_fastest = enabled;
        }
        self.save()?;
        self.wake_ui();
        if self.supervisor.snapshot().state == ConnectionState::Connected {
            self.connect().await?;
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
        self.cleanup_removed_servers();
        let _ = self.save();
        self.wake_ui();
        res
    }

    pub async fn unlock_network(self: &Arc<Self>) -> Result<(), String> {
        let ks = self.paths.killswitch_file();
        let sp = self.paths.sysproxy_file();
        let lan = self.paths.lan_firewall_file();
        tokio::task::spawn_blocking(move || {
            let _ = firewall::disable_kill_switch(&ks);
            let _ = firewall::remove_lan_rules(&lan);
            let _ = proxy::restore_system_proxy(&sp);
            crate::win::remove_tun_routes(TUN_ADAPTER_NAME);
        })
        .await
        .map_err(|e| e.to_string())?;
        self.supervisor.update_snapshot(|s| {
            s.kill_switch_engaged = false;
            s.lan_firewall_open = false;
        });
        self.logbook
            .push_system("info", "Network unlocked and firewall/proxy defaults restored");
        self.wake_ui();
        Ok(())
    }

    fn cleanup_removed_servers(&self) {
        let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
        if g.removed_server_ids.is_empty() {
            return;
        }
        let stale: HashSet<String> = g.removed_server_ids.drain(..).collect();
        g.servers.retain(|s| !stale.contains(&s.id));
        if g.active_server_id
            .as_ref()
            .is_some_and(|id| stale.contains(id))
        {
            g.active_server_id = g.servers.first().map(|s| s.id.clone());
        }
    }

    fn record_traffic_delta(&self, direct: (u64, u64), proxied: (u64, u64)) {
        if direct == (0, 0) && proxied == (0, 0) {
            return;
        }
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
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
        let fetched = fetch_subscription(&self.http, &trimmed_url, sub_id.clone()).await?;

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

        match fetch_subscription(&self.http, &url, sub_id.to_string()).await {
            Ok(fetched) => {
                let running = self.supervisor.snapshot().state.is_active();
                let summary = {
                    let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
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
        {
            let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            g.subscriptions.retain(|s| s.id != sub_id);
            g.servers.retain(|s| s.subscription_id.as_deref() != Some(sub_id));
            if let Some(active) = &g.active_server_id {
                if !g.servers.iter().any(|s| &s.id == active) {
                    g.active_server_id = g.servers.first().map(|s| s.id.clone());
                }
            }
        }
        self.save()?;
        self.wake_ui();
        Ok(())
    }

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
        {
            let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            g.servers.retain(|s| s.id != id);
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

    // ─── Latency & Speed Probes ─────────────────────────────────────────────

    fn resolve_probe_env(&self) -> Result<(std::path::PathBuf, String, bool), String> {
        let settings = self
            .data
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .settings
            .clone();
        let sb = self
            .paths
            .find_singbox(&settings.singbox_path)
            .ok_or_else(|| "sing-box.exe not found".to_string())?;
        let dns = if settings.direct_dns.trim().eq_ignore_ascii_case(AUTO_DNS) {
            resolve_physical_dns(TUN_ADAPTER_NAME)
                .unwrap_or_else(|| FALLBACK_DIRECT_DNS.to_string())
        } else {
            settings.direct_dns.clone()
        };
        Ok((sb, dns, settings.tls_fragment_default))
    }

    pub async fn test_server_latency(&self, id: &str) -> Result<u64, String> {
        let node = {
            let g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            g.servers
                .iter()
                .find(|s| s.id == id)
                .cloned()
                .ok_or_else(|| "Server not found".to_string())?
        };
        let (sb, dns, frag) = self.resolve_probe_env()?;
        let res = measure_relay_delay(&sb, &self.paths.runtime_dir, &node, &dns, frag).await;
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
        let (sb, dns, frag) = self.resolve_probe_env()?;
        let res = measure_speed(&sb, &self.paths.runtime_dir, &node, &dns, frag).await?;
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
        let nodes = {
            let g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            g.servers.clone()
        };
        let Ok((sb, dns, frag)) = self.resolve_probe_env() else {
            return 0;
        };
        let sem = Arc::new(Semaphore::new(4));
        let mut handles = Vec::with_capacity(nodes.len());
        for node in nodes {
            let permit = sem.clone().acquire_owned().await.unwrap();
            let c = Arc::clone(self);
            let sb = sb.clone();
            let dns = dns.clone();
            handles.push(tokio::spawn(async move {
                let _p = permit;
                let res = measure_relay_delay(&sb, &c.paths.runtime_dir, &node, &dns, frag).await;
                let ok = res.is_ok();
                c.latencies
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(node.id, res.ok());
                c.wake_ui();
                ok
            }));
        }
        let mut reachable = 0usize;
        for h in handles {
            if matches!(h.await, Ok(true)) {
                reachable += 1;
            }
        }
        reachable
    }

    async fn find_fastest_from(self: &Arc<Self>, nodes: Vec<ServerNode>) -> Option<(String, u64)> {
        let Ok((sb, dns, frag)) = self.resolve_probe_env() else {
            return None;
        };
        let sem = Arc::new(Semaphore::new(4));
        let mut handles = Vec::with_capacity(nodes.len());
        for node in nodes {
            let permit = sem.clone().acquire_owned().await.unwrap();
            let c = Arc::clone(self);
            let sb = sb.clone();
            let dns = dns.clone();
            handles.push(tokio::spawn(async move {
                let _p = permit;
                let res = measure_relay_delay(&sb, &c.paths.runtime_dir, &node, &dns, frag).await;
                c.latencies
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(node.id.clone(), res.as_ref().ok().copied());
                res.ok().map(|ms| (node.id, ms))
            }));
        }
        let mut best: Option<(String, u64)> = None;
        for h in handles {
            if let Ok(Some((id, ms))) = h.await {
                if best.as_ref().is_none_or(|(_, bms)| ms < *bms) {
                    best = Some((id, ms));
                }
            }
        }
        self.wake_ui();
        best
    }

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
        self.set_active_server(id.clone())?;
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
        let domain = host.trim().to_ascii_lowercase();
        let kind = if domain.parse::<std::net::IpAddr>().is_ok() {
            RuleKind::Ip
        } else {
            RuleKind::Domain
        };
        {
            let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            g.rules.retain(|r| {
                !(r.program.as_deref() == Some(prog.as_str())
                    && r.value.eq_ignore_ascii_case(&domain))
            });
            if let Some(act) = action {
                let rule = RoutingRule {
                    id: new_id(),
                    kind,
                    value: domain,
                    action: act,
                    enabled: true,
                    program: Some(prog),
                }
                .normalize()?;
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
            g.settings.mtu = g.settings.mtu.clamp(1280, 9000);
            g.settings.proxy_port = g.settings.proxy_port.max(1024);
            g.settings.lan_port = g.settings.lan_port.max(1024);
            g.settings.failover_threshold = g.settings.failover_threshold.clamp(1, 20);
            if g.settings.lan_share
                && g.settings.lan_auth
                && g.settings.lan_password.trim().is_empty()
            {
                g.settings.lan_password = generate_lan_password();
            }
            (prev, g.settings.clone())
        };
        self.save()?;

        // Apply Windows Autostart asynchronously when changed
        if prev.autostart != next.autostart {
            let enable = next.autostart;
            if let Ok(exe) = std::env::current_exe() {
                let lb = Arc::clone(&self.logbook);
                tokio::spawn(async move {
                    let res = tokio::task::spawn_blocking(move || autostart::set_autostart(enable, &exe))
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()));
                    if let Err(e) = res {
                        lb.push_system("error", format!("Autostart update failed: {e}"));
                    }
                });
            }
        }

        // Apply live Kill Switch toggle ONLY if currently connected in TUN mode!
        let tun_snap = self.supervisor.snapshot();
        if prev.kill_switch != next.kill_switch
            && tun_snap.state == ConnectionState::Connected
            && tun_snap.tunnel_mode.uses_tun()
        {
            let enable = next.kill_switch;
            let ks_file = self.paths.killswitch_file();
            let sb_opt = self.paths.find_singbox(&next.singbox_path);
            let sup = Arc::clone(&self.supervisor);
            let lb = Arc::clone(&self.logbook);
            tokio::spawn(async move {
                let res = if enable {
                    match (sb_opt, std::env::current_exe().ok()) {
                        (Some(sb), Some(app)) => tokio::task::spawn_blocking(move || {
                            firewall::enable_kill_switch(&ks_file, &sb, &app, TUN_ADAPTER_NAME)
                        })
                        .await
                        .unwrap_or_else(|e| Err(e.to_string())),
                        _ => Err("sing-box binary not found for kill switch".into()),
                    }
                } else {
                    tokio::task::spawn_blocking(move || firewall::disable_kill_switch(&ks_file))
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()))
                };
                match res {
                    Ok(()) => sup.update_snapshot(|s| s.kill_switch_engaged = enable),
                    Err(e) => lb.push_system("error", format!("Kill switch toggle failed: {e}")),
                }
            });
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
        let meta = self.datasets.update(&self.http, &settings).await?;
        self.logbook
            .push_system("info", "Iranian GeoIP/GeoSite datasets updated");
        self.wake_ui();
        Ok(meta)
    }

    pub async fn check_singbox_version(&self, custom_path: Option<&str>) -> Result<String, String> {
        let path_str = match custom_path {
            Some(p) => p.to_string(),
            None => self
                .data
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .settings
                .singbox_path
                .clone(),
        };
        let exe = self
            .paths
            .find_singbox(&path_str)
            .ok_or_else(|| "sing-box.exe not found".to_string())?;
        let out = tokio::process::Command::new(&exe)
            .arg("version")
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .await
            .map_err(|e| format!("Failed to run sing-box.exe: {e}"))?;
        if !out.status.success() {
            return Err(format!("sing-box exited with {}", out.status));
        }
        let first_line = String::from_utf8_lossy(&out.stdout)
            .lines()
            .next()
            .unwrap_or("sing-box")
            .trim()
            .to_string();
        Ok(first_line)
    }

    pub async fn fetch_public_ip(&self) -> Result<String, String> {
        let resp = self
            .http
            .get("https://api.ipify.org")
            .timeout(Duration::from_secs(6))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let text = resp.text().await.map_err(|e| e.to_string())?;
        let trimmed = text.trim().to_string();
        if trimmed.parse::<std::net::IpAddr>().is_ok() {
            Ok(trimmed)
        } else {
            Err("Invalid IP response".into())
        }
    }

    pub async fn check_update(&self) -> Result<updater::UpdateInfo, String> {
        updater::check_latest_release(&self.http).await
    }

    pub async fn install_update(
        self: &Arc<Self>,
        info: updater::UpdateInfo,
        progress: Arc<updater::DownloadProgress>,
    ) -> Result<(), String> {
        let url = info
            .installer_url
            .ok_or_else(|| "No Windows x64 installer asset found in this release".to_string())?;
        let installer = updater::download_and_verify_installer(
            &self.http,
            &url,
            info.sha256_url.as_deref(),
            progress,
        )
        .await?;
        let _ = self.disconnect().await;
        updater::launch_installer(&installer)?;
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
        let restored = tokio::task::spawn_blocking(move || backup::read_backup_file(&path, &password))
            .await
            .map_err(|e| e.to_string())??;
        let server_count = restored.servers.len();
        if self.supervisor.snapshot().state.is_active() {
            let _ = self.disconnect().await;
        }
        {
            let mut g = self.data.lock().unwrap_or_else(|e| e.into_inner());
            *g = restored;
        }
        self.latencies
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.speeds
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.save()?;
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
        let snap = self.supervisor.snapshot();
        let report = run_quick_diagnostics(
            self.paths.clone(),
            self.datasets.status(),
            settings,
            active_server,
            snap,
        )
        .await;
        self.wake_ui();
        report
    }

    pub fn logs(&self, kind: Option<LogKind>, route: Option<&str>) -> Vec<LogEntry> {
        self.logbook.snapshot(kind, route)
    }

    pub fn clear_logs(&self) {
        self.logbook.clear();
        self.wake_ui();
    }
}
