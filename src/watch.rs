//! One background watchdog (started once with the app): it follows the real tunnel state and the
//! live latency probe, records problems in the Doctor history, sends notifications, and runs the
//! recoveries the user turned on (reconnect after a drop, switch to the recommended server).

use crate::doctor::{ActionRecord, Issue, RecordStatus, Severity};
use crate::features;
use crate::model::now_ms;
use crate::notify::{self, Kind};
use crate::shim::AppHandle;
use crate::AppCtx;
use std::sync::Arc;
use std::time::Duration;

const TICK: Duration = Duration::from_secs(5);

fn monitor_issue(key: &str, title: &str, explanation: &str, impact: &str, evidence: String) -> Issue {
    Issue {
        key: key.into(),
        title: title.into(),
        explanation: explanation.into(),
        impact: impact.into(),
        severity: Severity::High,
        guidance: None,
        fixes: vec![],
        checks: vec![],
        evidence: vec![evidence],
    }
}

pub async fn watchdog(ctx: Arc<AppCtx>, app: AppHandle) {
    features::apply_default_at_start(ctx.clone(), app.clone()).await;
    if ctx.elevated {
        if let Err(e) = features::apply_limits(&ctx).await {
            ctx.logs.push(crate::logs::system(format!("Upload limits could not be applied: {e}"), "error"));
        }
    }
    let mut ticks: u64 = 0;
    let mut last_state = ctx.tunnel.snapshot().state;
    let mut unresponsive_reported = false;
    let mut switched_for_streak = false;
    loop {
        tokio::time::sleep(TICK).await;
        ticks += 1;
        // Automatic backups: checked once a minute, written when due.
        if ticks % 12 == 1 {
            let c = ctx.clone();
            let _ = tokio::task::spawn_blocking(move || features::auto_backup_if_due(&c)).await;
        }
        let t = ctx.tunnel.snapshot();
        let settings = ctx.data.lock().unwrap().settings.clone();

        if t.state != last_state {
            if t.state == "connected" {
                notify::event(&ctx, Kind::Connected, "LoneShield connected", format!("Through {}", t.profile_name.clone().unwrap_or_default()));
            }
            // An unexpected drop: the monitor set "error" without the user disconnecting.
            if last_state == "connected" && t.state == "error" {
                let err = t.error.clone().unwrap_or_else(|| "The core stopped".into());
                let issue = monitor_issue(
                    "tunnel.stopped",
                    "The connection stopped unexpectedly",
                    "The core stopped while you were connected. LoneShield restored your normal routes.",
                    "Your traffic is no longer routed through LoneShield.",
                    err.clone(),
                );
                ctx.doctor.report(&issue, "monitor");
                notify::event(&ctx, Kind::Interrupted, "LoneShield connection interrupted", err);
                if settings.auto_reconnect {
                    tokio::time::sleep(Duration::from_secs(3)).await;
                    let result = crate::commands::connect(&ctx, app.clone()).await;
                    let ok = result.is_ok();
                    let outcome = match &result {
                        Ok(_) => "Reconnected on the same server".to_string(),
                        Err(e) => format!("Reconnect failed: {e}"),
                    };
                    ctx.doctor.add_action("tunnel.stopped", ActionRecord { ts: now_ms(), label: "Automatic reconnect".into(), ok, outcome: outcome.clone() });
                    if ok {
                        ctx.doctor.set_status("tunnel.stopped", RecordStatus::Resolved, "Reconnected automatically");
                        notify::event(&ctx, Kind::Recovery, "Automatic recovery completed", outcome);
                    } else {
                        ctx.doctor.set_status("tunnel.stopped", RecordStatus::Unresolved, outcome.clone());
                        notify::event(&ctx, Kind::Recovery, "Automatic recovery failed", outcome);
                    }
                }
            }
            if t.state == "connected" && ctx.doctor.open_keys().iter().any(|k| k == "tunnel.stopped") {
                ctx.doctor.set_status("tunnel.stopped", RecordStatus::Resolved, "Connected again");
            }
            last_state = ctx.tunnel.snapshot().state;
            crate::refresh_tray(&app);
            continue;
        }

        if t.state != "connected" {
            unresponsive_reported = false;
            switched_for_streak = false;
            continue;
        }
        let Some(server) = t.profile_id.clone() else { continue };
        let fail_threshold = settings.failed_checks_before_switching.clamp(1, 10);
        let streak = ctx.intel.live_failure_streak(&server);
        if streak >= fail_threshold && !unresponsive_reported {
            unresponsive_reported = true;
            let name = ctx.server_name(&server);
            let issue = monitor_issue(
                "monitor.unresponsive",
                "Your server stopped answering",
                "LoneShield is connected, but its regular test requests through the server get no answer.",
                "Foreign sites stop loading until the server answers again.",
                format!("{streak} probes in a row through {name} got no answer"),
            );
            ctx.doctor.report(&issue, "monitor");
            notify::event(&ctx, Kind::Interrupted, "Server not responding", format!("{name} stopped answering"));
        }
        if streak >= fail_threshold && settings.auto_failover && !switched_for_streak {
            switched_for_streak = true;
            if let Some((id, name, score)) = features::recommended(&ctx).filter(|(id, _, _)| id != &server) {
                let result = features::switch_server(&ctx, app.clone(), id).await;
                let ok = result.is_ok();
                let outcome = match result {
                    Ok(_) => format!("Switched to {name} (score {score})"),
                    Err(e) => format!("Switching to {name} failed: {e}"),
                };
                if ok {
                    ctx.tunnel.set_state(|status| status.notice = Some(format!("Switched to {name}")));
                    let _ = crate::shim::Emitter::emit(&app, "tunnel-status", ctx.tunnel.snapshot());
                }
                ctx.doctor.add_action("monitor.unresponsive", ActionRecord { ts: now_ms(), label: "Automatic server switch".into(), ok, outcome: outcome.clone() });
                notify::event(&ctx, Kind::Recovery, if ok { "Automatic recovery completed" } else { "Automatic recovery failed" }, outcome);
            }
        }
        if streak == 0 && unresponsive_reported {
            unresponsive_reported = false;
            switched_for_streak = false;
            ctx.doctor.set_status("monitor.unresponsive", RecordStatus::Resolved, "The server answers again");
        }
    }
}
