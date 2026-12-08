// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// The backend modules expose a full command surface; not every function is used by this front end.
#![allow(dead_code)]

mod commands;
mod ctx;
mod datasets;
mod diagnostics;
mod doctor;
mod features;
mod hotkeys;
mod intel;
mod logs;
mod model;
mod netwin;
mod notify;
mod parse;
mod profiles;
mod routing;
mod shim;
mod single;
mod singbox_config;
mod store;
mod system;
mod tunnel;
mod ui;
mod watch;

pub use ctx::{record_traffic, refresh_tray, AppCtx};

fn main() {
    // One RouteX per session: a second launch brings the running one forward and exits.
    let rendering_only = std::env::args().any(|a| a == "--screenshots");
    let _instance = if rendering_only {
        None
    } else {
        match single::acquire() {
            Some(guard) => Some(guard),
            None => {
                single::signal_running();
                return;
            }
        }
    };

    let runtime = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("RouteX: cannot start the async runtime: {e}");
            return;
        }
    };
    let (ctx, warning) = match ctx::init() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("RouteX: {e}");
            return;
        }
    };

    if !rendering_only {
        // The toast icon: the window icon, written next to the app data.
        let icon = ctx.dirs.app_data.join("notify-icon.png");
        let _ = std::fs::write(&icon, include_bytes!("../assets/window.png"));
        notify::init(Some(icon));
    }

    let bus = ui::Bus::new();
    let app = shim::AppHandle::new(bus.sink());
    {
        let _guard = runtime.enter();
        ctx::start_background(ctx.clone(), app.clone());
    }

    let args: Vec<String> = std::env::args().collect();
    let start_hidden = args.iter().any(|a| a == "--minimized");
    let routex = ui::RouteX::new(ctx, app, runtime, bus, start_hidden, warning);
    if let Some(i) = args.iter().position(|a| a == "--screenshots") {
        let dir = args.get(i + 1).map(std::path::PathBuf::from).unwrap_or_else(|| "screenshots".into());
        let demo = args.iter().any(|a| a == "--demo");
        if let Err(e) = ui::screenshots(routex, &dir, demo) {
            eprintln!("RouteX: screenshots failed: {e}");
        }
        return;
    }
    if let Err(e) = cpui::run_in_background(ui::shared_options(), routex) {
        eprintln!("RouteX: {e:?}");
    }
}
