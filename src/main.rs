// Hide the console window in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod core;
mod parser;
mod service;
mod state;
mod ui;
mod win;

use cpui_desktop::{Acquired, Error as DesktopError, SingleInstance};

fn main() {
    let args: Vec<String> = std::env::args().collect();

    // Standalone cleanup CLI hook invoked by NSIS installer/uninstaller before stopping or removing files.
    if args.iter().any(|a| a == "--cleanup-network") {
        if let Ok(paths) = state::AppPaths::resolve() {
            if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                rt.block_on(core::cleanup_network_standalone(&paths));
            }
        }
        return;
    }

    let start_hidden = args.iter().any(|a| a == "--minimized");
    let screenshots_dir = args
        .iter()
        .position(|a| a == "--screenshots")
        .and_then(|i| args.get(i + 1))
        .map(std::path::PathBuf::from);
    let demo_mode = args.iter().any(|a| a == "--demo");
    let narrow_mode = args.iter().any(|a| a == "--narrow");
    let wide_mode = args.iter().any(|a| a == "--wide");

    // Isolate single-instance pipe name when LONESHIELD_DATA_DIR is set for dev builds.
    let instance_id = match std::env::var("LONESHIELD_DATA_DIR") {
        Ok(dir) if !dir.trim().is_empty() => {
            use sha2::{Digest, Sha256};
            let hash = hex::encode(Sha256::digest(dir.trim().to_ascii_lowercase().as_bytes()));
            format!("{}.dev.{}", ui::APP_INSTANCE_ID, &hash[..12])
        }
        _ => ui::APP_INSTANCE_ID.to_string(),
    };

    let instance = if screenshots_dir.is_some() {
        None
    } else {
        match SingleInstance::acquire(&instance_id) {
            Ok(Acquired::Held(inst)) => Some(inst),
            Ok(Acquired::Forwarded) => return,
            Err(DesktopError::Unreachable) => {
                // Another instance (commonly elevated) already owns the lock — do not launch a duplicate!
                eprintln!("LoneShield is already running.");
                return;
            }
            Err(e) => {
                // Fail safely instead of racing two instances on %APPDATA%\LoneShield state/runtime files.
                eprintln!("LoneShield: single-instance lock unavailable ({e}); exiting to protect state.");
                return;
            }
        }
    };

    // Lean Tokio runtime: LoneShield is a desktop proxy manager, not a 32-core server.
    // Capping worker threads (2) and blocking pool (8) with 1 MiB stacks saves tens of MB
    // of virtual & committed stack memory on high-core-count Windows CPUs.
    let rt = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .max_blocking_threads(8)
        .thread_stack_size(1024 * 1024)
        .thread_name("ls-worker")
        .enable_all()
        .build()
    {
        Ok(r) => r,
        Err(e) => {
            eprintln!("LoneShield: failed to initialize async runtime: {e}");
            return;
        }
    };

    if let Some(dir) = screenshots_dir {
        // Always isolate screenshot rendering in a disposable temp folder so user data is never touched.
        let temp_data = std::env::temp_dir().join(format!("loneshield-shots-{}", state::new_id()));
        let (ctrl, _) = match service::AppController::initialize_in(temp_data.clone()) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("LoneShield: screenshot init failed: {e}");
                return;
            }
        };
        ui::locale::install_translations(state::Language::En);
        let app = ui::LoneShieldApp::new(ctrl, rt, None, true, None);
        if let Err(e) = ui::render_screenshots(app, &dir, demo_mode, narrow_mode, wide_mode) {
            eprintln!("LoneShield: screenshot render failed: {e}");
        }
        let _ = std::fs::remove_dir_all(&temp_data);
        return;
    }

    let (ctrl, warning) = match service::AppController::initialize() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("LoneShield: initialization failed: {e}");
            return;
        }
    };

    let (initial_lang, initial_dark) = {
        let g = ctrl.data.lock().unwrap_or_else(|e| e.into_inner());
        (g.settings.language, g.settings.dark_mode)
    };
    ui::locale::install_translations(initial_lang);
    ui::theme::set_dark_flag(initial_dark);

    {
        let _guard = rt.enter();
        ctrl.start_background_tasks();
    }

    // Install Windows shutdown/logoff listener (`WM_ENDSESSION`) so rebooting while connected
    // cleanly restores Kill Switch firewall defaults, WinINET proxy, and sing-box routes.
    let shutdown_paths = ctrl.paths.clone();
    win::spawn_shutdown_listener(move || {
        if let Ok(mini_rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            mini_rt.block_on(core::cleanup_network_standalone(&shutdown_paths));
        }
    });

    let exit_ctrl = std::sync::Arc::clone(&ctrl);
    let app = ui::LoneShieldApp::new(ctrl, rt, instance, start_hidden, warning);
    if let Err(e) = cpui::run_in_background(ui::shared_options(initial_dark), app) {
        eprintln!("LoneShield: fatal UI error: {e:?}");
    }

    // Safety-net cleanup if UI event loop exits without going through `pending_quit`.
    if exit_ctrl.supervisor.snapshot().state.is_active()
        || exit_ctrl.paths.killswitch_file().exists()
        || exit_ctrl.paths.sysproxy_file().exists()
        || exit_ctrl.paths.lan_firewall_file().exists()
    {
        if let Ok(mini_rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            mini_rt.block_on(core::cleanup_network_standalone(&exit_ctrl.paths));
        }
    }
}
