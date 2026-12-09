// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// The backend modules expose a full command surface; not every function is used by this front end.
#![allow(dead_code)]

mod analytics;
mod backup;
mod bench;
mod commands;
mod compat;
mod ctx;
mod datasets;
mod diagnostics;
mod dnsintel;
mod doctor;
mod features;
mod groups;
mod health;
mod hotkeys;
mod insight;
mod intel;
mod logs;
mod model;
mod netid;
mod netwin;
mod notify;
mod packs;
mod parse;
mod profiles;
mod route_eval;
mod routing;
mod shim;
mod single;
mod singbox_config;
mod store;
mod system;
mod timeline;
mod tunnel;
mod ui;
mod watch;

pub use ctx::{record_traffic, refresh_tray, AppCtx};

fn main() {
    // One LoneShield per session: a second launch brings the running one forward and exits.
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
            eprintln!("LoneShield: cannot start the async runtime: {e}");
            return;
        }
    };
    let (ctx, warning) = match ctx::init() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("LoneShield: {e}");
            return;
        }
    };

    if !rendering_only {
        // The toast icon: the window icon, written next to the app data.
        let icon = ctx.dirs.app_data.join("notify-icon.png");
        let _ = std::fs::write(&icon, include_bytes!("../assets/window.png"));
        notify::init(Some(icon));
    }

    // Development only: an application compatibility check (`--compat discord`).
    if let Some(i) = std::env::args().position(|a| a == "--compat") {
        if std::env::var("ROUTEX_DATA_DIR").map(|d| !d.is_empty()).unwrap_or(false) {
            let id = std::env::args().nth(i + 1).unwrap_or_default();
            if let Some(p) = compat::builtin().into_iter().find(|p| p.id == id) {
                match runtime.block_on(compat::check(&ctx, &p, &p.programs[0])) {
                    Ok(r) => {
                        println!("{} ({}): {}", r.profile, r.program, r.verdict.label());
                        for t in &r.results {
                            println!("  {:?} {}:{} via {} -> ok {} {:?} {}", t.target.kind, t.target.host, t.target.port, t.route, t.ok, t.ms, t.failed.clone().unwrap_or_default());
                        }
                        for e in &r.explanation {
                            println!("  * {e}");
                        }
                    }
                    Err(e) => println!("error: {e}"),
                }
            }
        }
        return;
    }
    // Development only: a Quick benchmark of the active server and of the plain connection.
    if std::env::args().any(|a| a == "--bench") && std::env::var("ROUTEX_DATA_DIR").map(|d| !d.is_empty()).unwrap_or(false) {
        let active = ctx.data.lock().unwrap().active_profile_id.clone();
        for server in [active, None] {
            let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let r = runtime.block_on(insight::benchmark(&ctx, server, bench::Plan::of(bench::Mode::Quick), cancel));
            println!(
                "{}: error {:?} latency {:?} jitter {:?} loss {:?} dns {:?} connect {:?} tls {:?} ttfb {:?} down {:?}/{:?} B/s ok {}/{}",
                r.server_name, r.error, r.latency_ms, r.jitter_ms, r.loss, r.dns_ms, r.connect_ms, r.tls_ms, r.ttfb_ms, r.initial_down, r.sustained_down, r.successes, r.attempts
            );
            for n in &r.notes {
                println!("  * {n}");
            }
        }
        return;
    }
    // Development only: test the DNS resolvers and run the leak test.
    if std::env::args().any(|a| a == "--dns") && std::env::var("ROUTEX_DATA_DIR").map(|d| !d.is_empty()).unwrap_or(false) {
        let names: Vec<(String, String)> = ctx.data.lock().unwrap().settings.dns_resolvers.iter().map(|r| (r.id.clone(), format!("{} {} {:?}", r.name, r.address, r.proto))).collect();
        let run = runtime.block_on(insight::test_resolvers(&ctx));
        println!("skipped (tunnel up): {}", run.skipped);
        let results = run.results;
        for h in &results {
            let name = names.iter().find(|(id, _)| id == &h.id).map(|(_, n)| n.as_str()).unwrap_or("?");
            println!("{name:<40} answered {}/{} median {:?} filtered {} ir {:?} v6 {:?} {} {}", h.answered, h.asked, h.median_ms, h.filtered, h.iranian_ok, h.ipv6, h.path, h.error.clone().unwrap_or_default());
        }
        println!("inconsistent: {:?}", dnsintel::inconsistent(&results));
        let s = ctx.data.lock().unwrap().settings.clone();
        println!("best direct {:?} proxy {:?}", dnsintel::choose(&s.dns_resolvers, &results, true, None), dnsintel::choose(&s.dns_resolvers, &results, false, None));
        println!("whoami {:?}", runtime.block_on(dnsintel::whoami()));
        println!("windows cache {:?}", dnsintel::windows_cache_count());
        return;
    }
    // Development only: run the Internet Reality Check from the command line.
    if std::env::args().any(|a| a == "--health") && std::env::var("ROUTEX_DATA_DIR").map(|d| !d.is_empty()).unwrap_or(false) {
        let r = runtime.block_on(health::check(true, false));
        println!("status {:?}: {}", r.status, r.diagnosis);
        for p in r.domestic.probes.iter().chain(&r.international.probes) {
            println!("  {:<22} dns {:?} tcp {:?} tls {:?} ttfb {:?} status {:?} bytes {} rate {:?} failed {:?} {}", p.host, p.dns_ms, p.tcp_ms, p.tls_ms, p.ttfb_ms, p.status, p.bytes, p.rate, p.failed_at, p.error.clone().unwrap_or_default());
        }
        println!("  stability domestic {:?} international {:?} gateway {:?}", r.domestic.stability, r.international.stability, r.gateway);
        return;
    }
    // Development only (own data folder): evaluate routes from the command line, the same way
    // the Route simulator does. `loneshield --simulate "chrome.exe github.com" "aparat.com"`.
    if let Some(i) = std::env::args().position(|a| a == "--simulate") {
        if std::env::var("ROUTEX_DATA_DIR").map(|d| !d.is_empty()).unwrap_or(false) {
            let lines: Vec<String> = std::env::args().skip(i + 1).filter(|a| !a.starts_with("--")).collect();
            runtime.block_on(async {
                for line in lines {
                    let mut p = line.split_whitespace();
                    let (a, b) = (p.next().unwrap_or(""), p.next());
                    let req = match b {
                        Some(d) => route_eval::Request { process: Some(a.into()), domain: Some(d.into()), port: 443, ..Default::default() },
                        None => route_eval::Request { domain: Some(a.into()), port: 443, ..Default::default() },
                    };
                    match features::simulate(&ctx, req, true).await {
                        Ok(r) => {
                            println!("{line}
  -> {} | {}{}
  dns: {}
  addr: {}", r.outbound, r.rule, if r.decision.estimated { " (estimated)" } else { "" }, r.dns, r.resolved.clone().unwrap_or_default());
                            if std::env::args().any(|a| a == "--steps") {
                                for st in &r.decision.steps {
                                    println!("     {:?} {} :: {}", st.status, st.label, st.reason);
                                }
                            }
                        }
                        Err(e) => println!("{line}
  error: {e}"),
                    }
                }
                if std::env::args().any(|a| a == "--inspect") {
                    match features::inspect_rules(&ctx) {
                        Ok(f) => {
                            println!("inspector: {} finding(s)", f.len());
                            for x in f {
                                println!("  [{}] {} :: {}", x.kind, x.rule, x.problem);
                            }
                        }
                        Err(e) => println!("inspector error: {e}"),
                    }
                }
            });
        }
        return;
    }

    let bus = ui::Bus::new();
    let app = shim::AppHandle::new(bus.sink());
    {
        let _guard = runtime.enter();
        // Rendering screenshots must not touch the network, the firewall or saved history.
        if !rendering_only {
            ctx::start_background(ctx.clone(), app.clone());
        }
    }

    let args: Vec<String> = std::env::args().collect();
    let start_hidden = args.iter().any(|a| a == "--minimized");
    let loneshield = ui::LoneShield::new(ctx, app, runtime, bus, start_hidden, warning);
    if let Some(i) = args.iter().position(|a| a == "--screenshots") {
        let dir = args.get(i + 1).map(std::path::PathBuf::from).unwrap_or_else(|| "screenshots".into());
        let demo = args.iter().any(|a| a == "--demo");
        if let Err(e) = ui::screenshots(loneshield, &dir, demo) {
            eprintln!("LoneShield: screenshots failed: {e}");
        }
        return;
    }
    if let Err(e) = cpui::run_in_background(ui::shared_options(), loneshield) {
        eprintln!("LoneShield: {e:?}");
    }
}
