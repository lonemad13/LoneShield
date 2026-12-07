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
pub mod tunnel;

use datasets::Datasets;
use logs::LogStore;
use model::Persisted;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use store::Store;
use tauri::menu::{Menu, MenuItem};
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

/// Tray icon with Show / Connect-Disconnect / Quit. Closing the window only hides it; Quit is the
/// only way to exit, and it tears down the tunnel first.
fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Show RouteX", true, None::<&str>)?;
    let toggle = MenuItem::with_id(app, "toggle", "Connect / Disconnect", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit RouteX", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &toggle, &quit])?;

    let mut builder = TrayIconBuilder::with_id("main-tray")
        .tooltip("RouteX")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main_window(app),
            "toggle" => {
                if let Some(ctx) = app.try_state::<Arc<AppCtx>>() {
                    let ctx = ctx.inner().clone();
                    let handle = app.clone();
                    tauri::async_runtime::spawn(async move {
                        let state = ctx.tunnel.snapshot().state;
                        if state == "connected" || state == "starting" {
                            let _ = tunnel::disconnect(ctx, handle).await;
                        } else {
                            let _ = tunnel::connect(ctx, handle).await;
                        }
                    });
                }
            }
            "quit" => app.exit(0),
            _ => {}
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

            let handle = app.handle().clone();
            let c = ctx.clone();
            tauri::async_runtime::spawn(async move {
                tunnel::recover_stale_session(c.clone()).await;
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
