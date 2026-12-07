//! RouteX backend: wires the modules together and owns the shared application context.

pub mod commands;
pub mod datasets;
pub mod logs;
pub mod model;
pub mod netwin;
pub mod parse;
pub mod routing;
pub mod singbox_config;
pub mod store;
pub mod system;
pub mod tunnel;

use datasets::Datasets;
use logs::LogStore;
use model::Persisted;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use store::Store;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, RunEvent, WindowEvent};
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
    /// Checked once at startup: TUN mode needs administrator rights.
    pub elevated: bool,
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

fn show_main_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Snapshot of what the tray menu needs, read from the shared state.
fn tray_state(app: &AppHandle) -> Option<(Vec<model::Profile>, Option<String>, String)> {
    let ctx = app.try_state::<Arc<AppCtx>>()?;
    let (profiles, active) = {
        let d = ctx.data.lock().unwrap();
        (d.profiles.clone(), d.active_profile_id.clone())
    };
    Some((profiles, active, ctx.tunnel.snapshot().state))
}

/// Rebuilds the tray menu from the current profiles and tunnel state. Called on startup, after
/// every snapshot reload, and when the tunnel connects or disconnects.
pub fn refresh_tray(app: &AppHandle) {
    let Some((profiles, active, state)) = tray_state(app) else { return };
    let running = state == "connected" || state == "starting";
    let Some(tray) = app.tray_by_id("main-tray") else { return };

    let build = || -> tauri::Result<Menu<tauri::Wry>> {
        let show = MenuItem::with_id(app, "show", "Show RouteX", true, None::<&str>)?;
        let toggle_label = if running { "Disconnect" } else { "Connect" };
        let toggle = MenuItem::with_id(app, "toggle", toggle_label, true, None::<&str>)?;
        let quit = MenuItem::with_id(app, "quit", "Quit RouteX", true, None::<&str>)?;

        let mut checks: Vec<CheckMenuItem<tauri::Wry>> = Vec::with_capacity(profiles.len());
        for p in &profiles {
            let checked = active.as_deref() == Some(p.id.as_str());
            checks.push(CheckMenuItem::with_id(
                app,
                format!("profile:{}", p.id),
                &p.name,
                !running,
                checked,
                None::<&str>,
            )?);
        }
        let empty = MenuItem::with_id(app, "no-profiles", "No configurations yet", false, None::<&str>)?;
        let refs: Vec<&dyn tauri::menu::IsMenuItem<tauri::Wry>> = if checks.is_empty() {
            vec![&empty]
        } else {
            checks.iter().map(|c| c as &dyn tauri::menu::IsMenuItem<tauri::Wry>).collect()
        };
        let label = if running { "Configuration (disconnect to change)" } else { "Switch configuration" };
        let sub = Submenu::with_items(app, label, true, &refs)?;

        Menu::with_items(app, &[&show, &toggle, &sub, &quit])
    };

    if let Ok(menu) = build() {
        let _ = tray.set_menu(Some(menu));
    }
    let tip = match state.as_str() {
        "connected" => "RouteX: connected",
        "starting" => "RouteX: connecting…",
        "error" => "RouteX: error",
        _ => "RouteX: disconnected",
    };
    let _ = tray.set_tooltip(Some(tip));
}

/// Makes a profile the active one from the tray. Refused while the tunnel is running.
fn activate_profile_from_tray(app: &AppHandle, id: &str) {
    let Some(ctx) = app.try_state::<Arc<AppCtx>>() else { return };
    let state = ctx.tunnel.snapshot().state;
    if state == "connected" || state == "starting" {
        return;
    }
    let changed = {
        let mut d = ctx.data.lock().unwrap();
        if d.profiles.iter().any(|p| p.id == id) {
            d.active_profile_id = Some(id.to_string());
            true
        } else {
            false
        }
    };
    if changed {
        let _ = ctx.save();
        refresh_tray(app);
        let _ = app.emit("profiles-changed", ());
    }
}

/// Tray icon: Show, Connect/Disconnect, configuration switcher, Quit. Closing the window only
/// hides it; Quit is the only way to exit, and it tears the tunnel down first.
fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let mut builder = TrayIconBuilder::with_id("main-tray")
        .tooltip("RouteX")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            let id = event.id.as_ref();
            if let Some(profile_id) = id.strip_prefix("profile:") {
                activate_profile_from_tray(app, profile_id);
                return;
            }
            match id {
                "show" => show_main_window(app),
                "toggle" => {
                    if let Some(ctx) = app.try_state::<Arc<AppCtx>>() {
                        let ctx = ctx.inner().clone();
                        let handle = app.clone();
                        tauri::async_runtime::spawn(async move {
                            let state = ctx.tunnel.snapshot().state;
                            if state == "connected" || state == "starting" {
                                let _ = tunnel::disconnect(ctx, handle.clone()).await;
                            } else {
                                let _ = tunnel::connect(ctx, handle.clone()).await;
                            }
                            let _ = handle.emit("profiles-changed", ());
                        });
                    }
                }
                "quit" => app.exit(0),
                _ => {}
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    refresh_tray(app);
    Ok(())
}

pub fn run() {
    let app = tauri::Builder::default()
        .setup(|app| {
            let app_data = app.path().app_data_dir()?;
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
                elevated: netwin::is_elevated(),
                http: reqwest::Client::builder()
                    .user_agent("RouteX")
                    .build()
                    .expect("HTTP client"),
            });
            if let Some(w) = warning {
                ctx.logs.push(logs::system(w, "error"));
            }
            app.manage(ctx.clone());
            build_tray(app.handle())?;
            if std::env::args().any(|a| a == "--minimized") {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.hide();
                }
            }

            let handle = app.handle().clone();
            let c = ctx.clone();
            tauri::async_runtime::spawn(async move {
                tunnel::recover_stale_session(c.clone()).await;
                tunnel::recover_kill_switch(c.clone()).await;
                tauri::async_runtime::spawn(subscription_auto_refresh(c.clone()));
                dataset_auto_update(c, handle).await;
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            // Close button and Alt+F4 hide the window to the tray instead of quitting.
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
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
            commands::unlock_network,
            commands::select_best_profile,
            commands::check_update,
        ])
        .build(tauri::generate_context!())
        .expect("error while building RouteX");

    app.run(|app_handle, event| {
        // Quit (tray or Alt+F4 after the window is hidden): restore the network before exit.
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

const SUBSCRIPTION_INTERVAL: Duration = Duration::from_secs(60 * 60);
const SUBSCRIPTION_MAX_AGE_MS: u64 = 6 * 60 * 60 * 1000;

/// Refreshes subscriptions older than six hours, checked hourly. A failed refresh keeps the
/// existing profiles (see `commands::refresh_subscription_inner`).
async fn subscription_auto_refresh(ctx: Arc<AppCtx>) {
    loop {
        let due: Vec<String> = {
            let d = ctx.data.lock().unwrap();
            d.subscriptions
                .iter()
                .filter(|s| model::now_ms().saturating_sub(s.last_updated.unwrap_or(0)) > SUBSCRIPTION_MAX_AGE_MS)
                .map(|s| s.id.clone())
                .collect()
        };
        for id in due {
            let _ = commands::refresh_subscription_inner(&ctx, id).await;
        }
        tokio::time::sleep(SUBSCRIPTION_INTERVAL).await;
    }
}

/// Adds the seconds of traffic seen in one monitor tick to today's bucket. Keeps 60 days.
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
