//! Shared application context and the background jobs that used to live in the Tauri `lib.rs`.

use crate::datasets::Datasets;
use crate::logs::{self, LogStore};
use crate::model::{self, Persisted};
use crate::shim::{AppHandle, Emitter};
use crate::store::Store;
use crate::tunnel::{self, Tunnel};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Same folder the earlier Tauri/LoneShield builds used, so saved servers, rules and settings carry over.
pub const APP_ID: &str = "com.smartroute.desktop";

pub struct Dirs {
    pub app_data: PathBuf,
    pub runtime: PathBuf,
    /// Folder of the executable; the installer puts `bin/sing-box.exe` beside it.
    pub resource_dir: Option<PathBuf>,
}

pub struct AppCtx {
    pub data: Mutex<Persisted>,
    pub store: Store,
    pub logs: LogStore,
    pub tunnel: Tunnel,
    pub dirs: Dirs,
    pub datasets: Datasets,
    pub http: reqwest::Client,
    /// Checked once at startup: TUN mode needs administrator rights.
    pub elevated: bool,
    /// Measurements and scores of servers (LoneShield Intelligence).
    pub intel: crate::intel::Intel,
    /// Problems found and repaired (LoneShield Doctor).
    pub doctor: crate::doctor::DoctorStore,
    /// The newest diagnostic scan and the progress of a running one.
    pub last_report: Mutex<Option<crate::diagnostics::Report>>,
    pub diag_progress: Arc<crate::diagnostics::Progress>,
    /// One scan at a time.
    pub scanning: std::sync::atomic::AtomicBool,
    /// Server groups of the running session.
    pub groups: crate::groups::Groups,
    /// Per-app traffic history.
    pub analytics: crate::analytics::Analytics,
    /// Indexes downloaded from rule pack sources (memory only).
    pub pack_catalog: Mutex<std::collections::HashMap<String, Vec<crate::packs::IndexEntry>>>,
    /// Upload limits Windows holds (`None` before the first check).
    pub limits_state: Mutex<Option<Result<Vec<(String, u64)>, String>>>,
    pub timeline: crate::timeline::Timeline,
    pub health: crate::health::HealthStore,
    /// The network this PC is on now.
    pub network: Mutex<Option<crate::netid::Identity>>,
    /// Public IP and provider from the last allowed lookup (memory only).
    pub isp: Mutex<Option<crate::netid::IspInfo>>,
    /// Latest test of each DNS resolver.
    pub dns_health: Mutex<Vec<crate::dnsintel::Health>>,
    /// The direct resolver the running session uses.
    pub dns_in_use: Mutex<Option<String>>,
    /// Real Connection Benchmark results.
    pub bench: crate::bench::BenchStore,
}

impl AppCtx {
    /// Persists the current state. Callers must not hold the `data` lock across this call.
    /// The active LoneShield profile is updated from the live configuration first, so a profile
    /// always holds what the user last set while it was active.
    pub fn save(&self) -> Result<(), String> {
        let mut d = self.data.lock().unwrap();
        crate::profiles::sync_active(&mut d);
        self.store.save(&d)
    }

    /// Server ids, in the user's order.
    pub fn server_ids(&self) -> Vec<String> {
        self.data.lock().unwrap().profiles.iter().map(|p| p.id.clone()).collect()
    }

    pub fn server_name(&self, id: &str) -> String {
        self.data.lock().unwrap().profiles.iter().find(|p| p.id == id).map(|p| p.name.clone()).unwrap_or_else(|| "A removed server".into())
    }

    /// The Intelligence scenario of the active LoneShield profile.
    pub fn scenario(&self) -> crate::intel::Scenario {
        let d = self.data.lock().unwrap();
        let kind = d.active_usage_profile.as_ref().and_then(|id| d.usage_profiles.iter().find(|p| &p.id == id)).map(|p| p.kind).unwrap_or_default();
        crate::intel::Scenario::for_profile(kind)
    }
}

/// Builds the context. Returns a warning when saved data could not be read.
pub fn init() -> Result<(Arc<AppCtx>, Option<String>), String> {
    // LONESHIELD_DATA_DIR points a development build at its own folder, so it never recovers or
    // tears down the session of an installed LoneShield that is running at the same time.
    let app_data = match std::env::var("LONESHIELD_DATA_DIR").or_else(|_| std::env::var("ROUTEX_DATA_DIR")) {
        Ok(dir) if !dir.trim().is_empty() => PathBuf::from(dir),
        _ => {
            let appdata = std::env::var("APPDATA").map_err(|_| "APPDATA is not set".to_string())?;
            PathBuf::from(appdata).join(APP_ID)
        }
    };
    let runtime = app_data.join("runtime");
    std::fs::create_dir_all(&runtime).map_err(|e| format!("Cannot create {}: {e}", runtime.display()))?;
    let store = Store::new(app_data.join("state.bin"));
    let (mut persisted, warning) = store.load();
    // The old default direct resolver was outside Iran and broke sites whose DNS answers only
    // Iranian resolvers. Users who never changed it move to "auto" (the network's own DNS).
    let migrate_dns = persisted.settings.direct_dns.trim() == crate::model::OLD_DEFAULT_DIRECT_DNS;
    if migrate_dns {
        persisted.settings.direct_dns = crate::model::AUTO_DNS.into();
    }
    let seeded = crate::profiles::seed(&mut persisted);
    let resource_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf()));
    let ctx = Arc::new(AppCtx {
        data: Mutex::new(persisted),
        store,
        logs: LogStore::default(),
        tunnel: Tunnel::new(),
        dirs: Dirs { app_data: app_data.clone(), runtime, resource_dir },
        datasets: Datasets::new(app_data.join("datasets")),
        http: reqwest::Client::builder().user_agent("LoneShield").build().map_err(|e| e.to_string())?,
        elevated: crate::netwin::is_elevated(),
        intel: crate::intel::Intel::load(&app_data),
        doctor: crate::doctor::DoctorStore::load(&app_data),
        last_report: Mutex::new(None),
        diag_progress: Arc::new(crate::diagnostics::Progress::default()),
        scanning: std::sync::atomic::AtomicBool::new(false),
        groups: crate::groups::Groups::default(),
        analytics: crate::analytics::Analytics::load(&app_data),
        pack_catalog: Mutex::new(std::collections::HashMap::new()),
        limits_state: Mutex::new(None),
        timeline: crate::timeline::Timeline::load(&app_data),
        health: crate::health::HealthStore::load(&app_data),
        network: Mutex::new(None),
        isp: Mutex::new(None),
        dns_health: Mutex::new(std::fs::read(app_data.join("dnshealth.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()),
        dns_in_use: Mutex::new(None),
        bench: crate::bench::BenchStore::load(&app_data),
    });
    ctx.intel.prune(&ctx.server_ids());
    if seeded && warning.is_none() {
        let _ = ctx.save();
    }
    if let Some(w) = &warning {
        ctx.logs.push(logs::system(w.clone(), "error"));
    }
    if migrate_dns && warning.is_none() {
        let _ = ctx.save();
        ctx.logs.push(logs::system("Direct DNS changed from 223.5.5.5 to auto (your network's DNS) so all Iranian sites resolve", "info"));
    }
    Ok((ctx, warning))
}

/// Starts the recovery step and the periodic jobs. Must run inside the Tokio runtime.
pub fn start_background(ctx: Arc<AppCtx>, app: AppHandle) {
    let c = ctx.clone();
    let a = app.clone();
    tokio::spawn(async move {
        tunnel::recover_stale_session(c.clone()).await;
        tunnel::recover_kill_switch(c.clone()).await;
        let _ = a.emit("logs-changed", ());
    });
    tokio::spawn(subscription_auto_refresh(ctx.clone(), app.clone()));
    tokio::spawn(crate::watch::watchdog(ctx.clone(), app.clone()));
    tokio::spawn(crate::insight::network_watch(ctx.clone(), app.clone()));
    tokio::spawn(crate::insight::health_monitor(ctx.clone(), app.clone()));
    tokio::spawn(dataset_auto_update(ctx, app));
}

const DATASET_INTERVAL: Duration = Duration::from_secs(60 * 60);
const DATASET_MAX_AGE_MS: u64 = 24 * 60 * 60 * 1000;

/// Refreshes the Iranian rule-sets at most once a day, while the app is open.
async fn dataset_auto_update(ctx: Arc<AppCtx>, app: AppHandle) {
    loop {
        let (enabled, settings) = {
            let d = ctx.data.lock().unwrap();
            (d.settings.auto_update_datasets, d.settings.clone())
        };
        if enabled {
            let last = ctx.datasets.status().active.map(|m| m.updated_at).unwrap_or(0);
            if model::now_ms().saturating_sub(last) > DATASET_MAX_AGE_MS {
                match ctx.datasets.update(&ctx.http, &settings).await {
                    Ok(_) => ctx.logs.push(logs::system("Iranian rule-sets updated automatically", "info")),
                    Err(e) => ctx.logs.push(logs::system(format!("Automatic dataset update failed: {e}"), "error")),
                };
                let _ = app.emit("dataset-changed", ());
            }
        }
        tokio::time::sleep(DATASET_INTERVAL).await;
    }
}

/// Refreshes subscriptions at the cadence selected in Settings, checking once a minute.
async fn subscription_auto_refresh(ctx: Arc<AppCtx>, app: AppHandle) {
    loop {
        let now = model::now_ms();
        let due: Vec<String> = {
            let d = ctx.data.lock().unwrap();
            d.subscriptions
                .iter()
                .filter(|s| {
                    if !s.auto_update { return false; }
                    let Some(interval_ms) = d.settings.subscription_refresh_interval.seconds().map(|s| s.saturating_mul(1000)) else { return false };
                    let ready = s.retry_after.map(|at| now >= at).unwrap_or(true);
                    ready && now.saturating_sub(s.last_updated.unwrap_or(0)) >= interval_ms
                })
                .map(|s| s.id.clone())
                .collect()
        };
        if !due.is_empty() {
            for id in due {
                let _ = crate::commands::refresh_subscription_inner(&ctx, id).await;
            }
            let _ = app.emit("profiles-changed", ());
        }
        tokio::time::sleep(Duration::from_secs(60)).await;
    }
}

/// Adds one monitor tick of traffic to today's bucket. Keeps 60 days.
pub fn record_traffic(ctx: &AppCtx, direct: (u64, u64), proxied: (u64, u64)) {
    if direct == (0, 0) && proxied == (0, 0) {
        return;
    }
    let day = chrono::Local::now().format("%Y-%m-%d").to_string();
    let mut d = ctx.data.lock().unwrap();
    let idx = match d.traffic_history.iter().position(|t| t.day == day) {
        Some(i) => i,
        None => {
            d.traffic_history.push(model::DayTraffic { day: day.clone(), ..Default::default() });
            d.traffic_history.len() - 1
        }
    };
    let t = &mut d.traffic_history[idx];
    t.direct_up += direct.0;
    t.direct_down += direct.1;
    t.proxy_up += proxied.0;
    t.proxy_down += proxied.1;
    let len = d.traffic_history.len();
    if len > 60 {
        d.traffic_history.drain(0..len - 60);
    }
}

/// The tray menu is rebuilt by the front end when it sees this event.
pub fn refresh_tray(app: &AppHandle) {
    let _ = app.emit("tray", ());
}

/// At startup, if enabled: check GitHub for a newer release and install it while disconnected.
pub async fn auto_update(ctx: Arc<AppCtx>, app: AppHandle) {
    tokio::time::sleep(Duration::from_secs(20)).await;
    if !ctx.data.lock().unwrap().settings.auto_update {
        return;
    }
    let Ok(info) = crate::commands::check_update(&ctx).await else { return };
    let Some(url) = info.installer_url.filter(|_| info.update_available) else { return };
    let state = ctx.tunnel.snapshot().state;
    if state == "connected" || state == "starting" {
        ctx.logs.push(logs::system(format!("LoneShield {} is available; it installs at the next start while disconnected", info.latest), "info"));
        return;
    }
    ctx.logs.push(logs::system(format!("Installing LoneShield {}", info.latest), "info"));
    let progress = Arc::new(crate::commands::DownloadProgress::default());
    if let Err(e) = crate::commands::install_update(&ctx, app.clone(), url, progress).await {
        ctx.logs.push(logs::system(format!("Automatic update failed: {e}"), "error"));
        let _ = app.emit("settings-effect", format!("Automatic update failed: {e}"));
    }
}
