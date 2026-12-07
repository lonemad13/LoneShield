// Prevents an additional console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    smartroute_lib::startup_log("main() entered");
    std::panic::set_hook(Box::new(|info| {
        smartroute_lib::startup_log(&format!("PANIC: {info}"));
    }));
    smartroute_lib::run();
    smartroute_lib::startup_log("run() returned");
}
