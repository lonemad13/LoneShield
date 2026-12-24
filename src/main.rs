// Hide the console window in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod core;
mod parser;
mod service;
mod state;
mod ui;
mod win;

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

    // Security (SEC-14): Keep screenshot/demo harness strictly debug-only so elevated release builds
    // cannot be invoked with arbitrary output paths.
    #[cfg(debug_assertions)]
    let (screenshots_dir, demo_mode, narrow_mode, wide_mode) = (
        args.iter()
            .position(|a| a == "--screenshots")
            .and_then(|i| args.get(i + 1))
            .map(std::path::PathBuf::from),
        args.iter().any(|a| a == "--demo"),
        args.iter().any(|a| a == "--narrow"),
        args.iter().any(|a| a == "--wide"),
    );
    #[cfg(not(debug_assertions))]
    let screenshots_dir: Option<std::path::PathBuf> = None;

    // Resolve the canonical data directory FIRST so single-instance locking keys on the actual
    // storage root (preventing LONESHIELD_DATA_DIR from bypassing the lock even in debug builds).
    let single_instance_scope = if screenshots_dir.is_some() {
        ui::APP_INSTANCE_ID.to_string()
    } else {
        match state::AppPaths::resolve() {
            Ok(p) => {
                let canon = std::fs::canonicalize(&p.data_dir).unwrap_or(p.data_dir);
                format!("{}|{}", ui::APP_INSTANCE_ID, canon.to_string_lossy().to_ascii_lowercase())
            }
            Err(_) => ui::APP_INSTANCE_ID.to_string(),
        }
    };

    // Security (SEC-07): Native Win32 kernel Mutex (`Global\` with admin-only SD when elevated)
    // eliminates predictable Named Pipe squatting and `ImpersonateNamedPipeClient` EoP.
    let instance = if screenshots_dir.is_some() {
        None
    } else {
        match win::SingleInstanceGuard::acquire(&single_instance_scope) {
            Ok(Some(guard)) => Some(guard),
            Ok(None) => return, // Signaled existing instance to focus; exit cleanly.
            Err(e) => {
                let msg = format!(
                    "Single-instance lock unavailable; exiting to protect state.\n\n{e}"
                );
                eprintln!("LoneShield: {msg}");
                win::show_fatal_error_dialog("LoneShield — Startup Error", &msg);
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
            let msg = format!("Failed to initialize async runtime:\n\n{e}");
            eprintln!("LoneShield: {msg}");
            win::show_fatal_error_dialog("LoneShield — Startup Error", &msg);
            return;
        }
    };

    #[cfg(debug_assertions)]
    if let Some(dir) = screenshots_dir {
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
            let msg = format!("Failed to initialize LoneShield:\n\n{e}");
            eprintln!("LoneShield: {msg}");
            win::show_fatal_error_dialog("LoneShield — Startup Error", &msg);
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

    // Install Windows shutdown/logoff + single-instance activation listener (`WM_ENDSESSION` + `WM_APP+1`).
    let shutdown_paths = ctrl.paths.clone();
    let window_class = instance
        .as_ref()
        .map(|i| i.window_class.clone())
        .unwrap_or_else(|| "LoneShieldShutdownWindow".to_string());
    let activate_flag = instance.as_ref().map(|i| i.activation_flag());
    let activate_ctrl = std::sync::Arc::clone(&ctrl);
    win::spawn_shutdown_listener(
        window_class,
        move || {
            if let Ok(mini_rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                mini_rt.block_on(core::cleanup_network_standalone(&shutdown_paths));
            }
        },
        move || {
            if let Some(ref flag) = activate_flag {
                flag.store(true, std::sync::atomic::Ordering::Release);
            }
            activate_ctrl.wake_ui();
        },
    );

    let exit_ctrl = std::sync::Arc::clone(&ctrl);
    let app = ui::LoneShieldApp::new(ctrl, rt, instance, start_hidden, warning);
    if let Err(e) = cpui::run_in_background(ui::shared_options(initial_dark), app) {
        let msg = format!("Fatal UI error:\n\n{e:?}");
        eprintln!("LoneShield: {msg}");
        win::show_fatal_error_dialog("LoneShield — UI Error", &msg);
    }

    // Safety-net cleanup if UI event loop exits without going through `pending_quit`.
    if exit_ctrl.supervisor.snapshot().state.is_active()
        || win::firewall::is_active(&exit_ctrl.paths.killswitch_file())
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
