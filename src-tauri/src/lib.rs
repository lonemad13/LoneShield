//! SmartRoute backend: wires the modules together and owns the shared application context.

pub mod commands;
pub mod datasets;
pub mod logs;
pub mod model;
pub mod netwin;
pub mod parse;
pub mod routing;
pub mod singbox_config;
pub mod store;
pub mod tunnel;

use datasets::Datasets;
use logs::LogStore;
use model::Persisted;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use store::Store;
use tauri::{AppHandle, Emitter, Manager, RunEvent};
use tunnel::Tunnel;

pub struct Dirs {
    pub app_data: PathBuf,
    pub runtime: PathBuf,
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
}

impl AppCtx {
    /// Persists the current state. Callers must not hold the `data` lock across this call.
    pub fn save(&self) -> Result<(), String> {
        let d = self.data.lock().unwrap();
        self.store.save(&d)
    }
}

const DATASET_INTERVAL: Duration = Duration::from_secs(60 * 60);
const DATASET_MAX_AGE_MS: u64 = 24 * 60 * 60 * 1000;

/// Refreshes the Iranian rule-sets at most once a day, while the app is open. Never touches a
/// running tunnel: the new set is used at the next connect.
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
                let _ = app.emit("logs-changed", ());
                let _ = app.emit("dataset-changed", ());
            }
        }
        tokio::time::sleep(DATASET_INTERVAL).await;
    }
}

/// Appends one timestamped line to `%APPDATA%\com.smartroute.desktop\startup.log`. Used before the
/// Tauri runtime starts, so a failure at launch leaves a trace even in the no-console release build.
pub fn startup_log(message: &str) {
    let Ok(appdata) = std::env::var("APPDATA") else { return };
    let dir = PathBuf::from(appdata).join("com.smartroute.desktop");
    let _ = std::fs::create_dir_all(&dir);
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("startup.log")) {
        let _ = writeln!(f, "{} {}", model::now_ms(), message);
    }
}

pub fn run() {
    startup_log("run(): building Tauri app");
    let app = tauri::Builder::default()
        .setup(|app| {
            startup_log("setup(): start");
            let app_data = app.path().app_data_dir()?;
            startup_log("setup(): app data dir resolved");
            let resource_dir = app.path().resource_dir().ok();
            let runtime = app_data.join("runtime");
            std::fs::create_dir_all(&runtime)?;
            let store = Store::new(app_data.join("state.bin"));
            let (persisted, warning) = store.load();

            let ctx = Arc::new(AppCtx {
                data: Mutex::new(persisted),
                store,
                logs: LogStore::default(),
                tunnel: Tunnel::new(),
                dirs: Dirs {
                    app_data: app_data.clone(),
                    runtime,
                    resource_dir,
                },
                datasets: Datasets::new(app_data.join("datasets")),
                http: reqwest::Client::builder()
                    .user_agent("SmartRoute")
                    .build()
                    .expect("HTTP client"),
            });
            if let Some(w) = warning {
                ctx.logs.push(logs::system(w, "error"));
            }
            app.manage(ctx.clone());

            let handle = app.handle().clone();
            let c = ctx.clone();
            tauri::async_runtime::spawn(async move {
                tunnel::recover_stale_session(c.clone()).await;
                dataset_auto_update(c, handle).await;
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_snapshot,
            commands::import_profiles,
            commands::add_subscription,
            commands::refresh_subscription,
            commands::remove_subscription,
            commands::update_profile,
            commands::delete_profile,
            commands::set_active_profile,
            commands::test_profile,
            commands::test_all_profiles,
            commands::save_rules,
            commands::export_rules,
            commands::import_rules,
            commands::save_settings,
            commands::update_datasets,
            commands::connect,
            commands::disconnect,
            commands::get_public_ip,
            commands::get_logs,
            commands::clear_logs,
            commands::check_singbox,
        ])
        .build(tauri::generate_context!())
        .expect("error while building SmartRoute");

    startup_log("Tauri app built; entering event loop");
    app.run(|app_handle, event| {
        // Window closed or app quitting: restore the network before the process exits.
        if let RunEvent::Exit = event {
            if let Some(ctx) = app_handle.try_state::<Arc<AppCtx>>() {
                let ctx = ctx.inner().clone();
                let handle = app_handle.clone();
                tauri::async_runtime::block_on(async move {
                    let state = ctx.tunnel.snapshot().state;
                    if state == "connected" || state == "starting" || state == "error" {
                        let _ = tunnel::disconnect(ctx, handle).await;
                    }
                });
            }
        }
    });
}
