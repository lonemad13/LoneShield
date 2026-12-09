//! Operations behind Profiles, Intelligence, Diagnostics, Doctor and Quick Actions. Like
//! `commands`, every function works on the real state and reports failure instead of guessing.

use crate::commands;
use crate::diagnostics::{self, Progress, Report};
use crate::doctor::{self, ActionRecord, Fix, Issue, RecordStatus};
use crate::intel::{Scenario, Source};
use crate::model::{now_ms, Mode, ProfileKind, Settings, UsageProfile};
use crate::notify::{self, Kind};
use crate::profiles;
use crate::shim::AppHandle;
use crate::AppCtx;
use std::sync::atomic::Ordering;
use std::collections::HashMap;
use std::sync::Arc;

type Ctx<'a> = &'a Arc<AppCtx>;

fn running(ctx: &AppCtx) -> bool {
    matches!(ctx.tunnel.snapshot().state.as_str(), "connected" | "starting")
}

fn save(ctx: &AppCtx) -> Result<(), String> {
    ctx.save().map_err(|e| format!("Could not save: {e}"))
}

// ------------------------------------------------------------------ profiles

#[derive(Clone, Debug)]
pub struct ApplyReport {
    pub name: String,
    /// Settings that did not end up as the profile has them.
    pub problems: Vec<String>,
    pub note: Option<String>,
    pub reconnected: bool,
}

/// Makes `id` the active profile. While connected it needs `reconnect` (the UI asks first):
/// LoneShield disconnects, applies the profile, checks it was applied, and connects again.
pub async fn activate_profile(ctx: Ctx<'_>, app: AppHandle, id: String, reconnect: bool) -> Result<ApplyReport, String> {
    let was_running = running(ctx);
    if was_running && !reconnect {
        return Err("Switching profiles restarts the connection".into());
    }
    let target = ctx.data.lock().unwrap().usage_profiles.iter().find(|p| p.id == id).cloned().ok_or("Profile not found")?;
    // Validate before touching anything, so a broken profile changes nothing.
    let base = ctx.data.lock().unwrap().settings.clone();
    let next = profiles::settings_for(&base, &target);
    crate::singbox_config::validate_settings(&next)?;
    let rules: Vec<crate::model::CustomRule> = target
        .rules
        .iter()
        .cloned()
        .map(crate::routing::normalize_rule)
        .collect::<Result<_, _>>()
        .map_err(|e| format!("The profile has a rule LoneShield cannot use: {e}"))?;

    if was_running {
        commands::disconnect(ctx, app.clone()).await?;
    }
    let mut note = None;
    {
        let mut d = ctx.data.lock().unwrap();
        // The profile being left keeps the live configuration it had.
        profiles::sync_active(&mut d);
        d.settings = next;
        d.rules = rules;
        profiles::apply_packs(&mut d, &target);
        match &target.server_id {
            Some(sid) if d.profiles.iter().any(|p| &p.id == sid) => d.active_profile_id = Some(sid.clone()),
            Some(_) => note = Some("Its server no longer exists; the current server is kept".to_string()),
            None => {}
        }
        d.active_usage_profile = Some(target.id.clone());
        if let Some(p) = d.usage_profiles.iter_mut().find(|p| p.id == target.id) {
            p.last_used = Some(now_ms());
        }
    }
    save(ctx)?;
    // Read back what is live now and compare it with the profile.
    let problems = {
        let d = ctx.data.lock().unwrap();
        let applied = d.usage_profiles.iter().find(|p| p.id == target.id).cloned().unwrap_or(target.clone());
        let mut want = target.clone();
        if note.is_some() {
            want.server_id = applied.server_id.clone();
        }
        profiles::verify_applied(&d, &want)
    };
    notify::event(ctx, Kind::ProfileSwitched, format!("Profile: {}", target.name), profiles::description(target.kind));
    let _ = crate::shim::Emitter::emit(&app, "profiles-changed", ());
    let mut reconnected = false;
    if was_running {
        match commands::connect(ctx, app).await {
            Ok(_) => reconnected = true,
            Err(e) => return Err(format!("Profile {} applied, but reconnecting failed: {e}", target.name)),
        }
    }
    Ok(ApplyReport { name: target.name, problems, note, reconnected })
}

/// The next profile in the list after the active one.
pub async fn next_profile(ctx: Ctx<'_>, app: AppHandle) -> Result<ApplyReport, String> {
    let id = {
        let d = ctx.data.lock().unwrap();
        if d.usage_profiles.is_empty() {
            return Err("No profiles".into());
        }
        let at = d.active_usage_profile.as_ref().and_then(|a| d.usage_profiles.iter().position(|p| &p.id == a));
        let next = at.map(|i| (i + 1) % d.usage_profiles.len()).unwrap_or(0);
        d.usage_profiles[next].id.clone()
    };
    activate_profile(ctx, app, id, true).await
}

/// A new profile from the live configuration. `kind` other than Custom gets its preset.
pub fn create_profile(ctx: Ctx<'_>, name: &str, kind: ProfileKind) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Give the profile a name".into());
    }
    let id = {
        let mut d = ctx.data.lock().unwrap();
        let mut p = UsageProfile {
            id: crate::model::new_id(),
            name: profiles::unique_name(&d, name),
            description: profiles::description(kind).into(),
            kind,
            builtin: false,
            server_id: None,
            mode: Mode::Vpn,
            games: Vec::new(),
            proxy_port: 10808,
            rules: Vec::new(),
            rule_priority: crate::model::RulePriority::AfterIran,
            direct_dns: String::new(),
            proxy_dns: String::new(),
            proxy_dns_type: crate::model::DnsProxyType::Tls,
            ipv6: false,
            kill_switch: false,
            mtu: 9000,
            auto_switch_server: false,
            auto_reconnect: false,
            dns_private: false,
            enabled_packs: None,
            created_at: now_ms(),
            last_used: None,
        };
        profiles::capture(&d, &mut p);
        profiles::apply_preset(&mut p);
        let id = p.id.clone();
        d.usage_profiles.push(p);
        id
    };
    save(ctx)?;
    Ok(id)
}

pub fn duplicate_profile(ctx: Ctx<'_>, id: &str) -> Result<String, String> {
    let new_id = {
        let mut d = ctx.data.lock().unwrap();
        profiles::sync_active(&mut d);
        let src = d.usage_profiles.iter().find(|p| p.id == id).cloned().ok_or("Profile not found")?;
        let mut p = src.clone();
        p.id = crate::model::new_id();
        p.name = profiles::unique_name(&d, &format!("{} copy", src.name));
        p.builtin = false;
        p.created_at = now_ms();
        p.last_used = None;
        let id = p.id.clone();
        d.usage_profiles.push(p);
        id
    };
    save(ctx)?;
    Ok(new_id)
}

pub fn rename_profile(ctx: Ctx<'_>, id: &str, name: &str, description: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Give the profile a name".into());
    }
    {
        let mut d = ctx.data.lock().unwrap();
        if d.usage_profiles.iter().any(|p| p.id != id && p.name == name) {
            return Err("Another profile already has this name".into());
        }
        let p = d.usage_profiles.iter_mut().find(|p| p.id == id).ok_or("Profile not found")?;
        p.name = name.chars().take(60).collect();
        p.description = description.trim().chars().take(200).collect();
    }
    save(ctx)
}

pub fn delete_profile(ctx: Ctx<'_>, id: &str) -> Result<(), String> {
    {
        let mut d = ctx.data.lock().unwrap();
        let p = d.usage_profiles.iter().find(|p| p.id == id).ok_or("Profile not found")?;
        if p.builtin {
            return Err("Built-in profiles can be changed or reset, not deleted".into());
        }
        if d.active_usage_profile.as_deref() == Some(id) {
            return Err("Switch to another profile before deleting this one".into());
        }
        d.usage_profiles.retain(|p| p.id != id);
        if d.default_usage_profile.as_deref() == Some(id) {
            d.default_usage_profile = None;
        }
    }
    save(ctx)
}

pub fn set_default_profile(ctx: Ctx<'_>, id: Option<String>) -> Result<(), String> {
    {
        let mut d = ctx.data.lock().unwrap();
        if let Some(id) = &id {
            if !d.usage_profiles.iter().any(|p| &p.id == id) {
                return Err("Profile not found".into());
            }
        }
        d.default_usage_profile = id;
    }
    save(ctx)
}

/// Sets the server of a profile that is not active (the active one follows the live server).
pub fn set_profile_server(ctx: Ctx<'_>, id: &str, server: Option<String>) -> Result<(), String> {
    let is_running = running(ctx);
    {
        let mut d = ctx.data.lock().unwrap();
        if let Some(s) = &server {
            if !d.profiles.iter().any(|p| &p.id == s) {
                return Err("Server not found".into());
            }
        }
        if d.active_usage_profile.as_deref() == Some(id) {
            // The active profile's server is the live one.
            if is_running {
                return Err("Disconnect before changing the server, or use Switch server".into());
            }
            d.active_profile_id = server;
        } else {
            d.usage_profiles.iter_mut().find(|p| p.id == id).ok_or("Profile not found")?.server_id = server;
        }
    }
    save(ctx)
}

/// Puts a built-in profile's predefined choices back. The active profile is applied live, so
/// it needs the tunnel to be disconnected.
pub fn reset_profile(ctx: Ctx<'_>, id: &str) -> Result<(), String> {
    let active = ctx.data.lock().unwrap().active_usage_profile.as_deref() == Some(id);
    if active && running(ctx) {
        return Err("Disconnect before resetting the active profile".into());
    }
    {
        let mut d = ctx.data.lock().unwrap();
        let general = d.usage_profiles.iter().find(|p| p.kind == ProfileKind::General).cloned();
        let p = d.usage_profiles.iter_mut().find(|p| p.id == id).ok_or("Profile not found")?;
        if !p.builtin {
            return Err("Only built-in profiles have defaults to reset to".into());
        }
        // Start from LoneShield's defaults (rules from General, which holds the user's own).
        let defaults = Settings::default();
        p.mode = Mode::Vpn;
        p.games = general.as_ref().map(|g| g.games.clone()).unwrap_or_default();
        p.proxy_port = defaults.proxy_port;
        p.rules = general.as_ref().map(|g| g.rules.clone()).unwrap_or_default();
        p.rule_priority = defaults.rule_priority.clone();
        p.direct_dns = defaults.direct_dns.clone();
        p.proxy_dns = defaults.proxy_dns.clone();
        p.proxy_dns_type = defaults.proxy_dns_type.clone();
        p.ipv6 = false;
        p.kill_switch = false;
        p.mtu = defaults.mtu;
        p.auto_switch_server = false;
        p.auto_reconnect = false;
        p.description = profiles::description(p.kind).into();
        profiles::apply_preset(p);
        if active {
            let p = p.clone();
            let base = d.settings.clone();
            d.settings = profiles::settings_for(&base, &p);
            d.rules = p.rules.clone();
        }
    }
    save(ctx)
}

pub fn export_profile(ctx: Ctx<'_>, id: &str) -> Result<String, String> {
    let mut d = ctx.data.lock().unwrap();
    profiles::sync_active(&mut d);
    profiles::export(&d, id)
}

pub fn import_profile(ctx: Ctx<'_>, text: &str) -> Result<(String, Option<String>), String> {
    let (p, note) = profiles::import(&ctx.data.lock().unwrap(), text)?;
    let name = p.name.clone();
    ctx.data.lock().unwrap().usage_profiles.push(p);
    save(ctx)?;
    Ok((name, note))
}

/// Applies the default profile at start-up, if another one is active. Never while connected.
pub async fn apply_default_at_start(ctx: Arc<AppCtx>, app: AppHandle) {
    let target = {
        let d = ctx.data.lock().unwrap();
        d.default_usage_profile.clone().filter(|id| d.active_usage_profile.as_ref() != Some(id))
    };
    if let Some(id) = target {
        if !running(&ctx) {
            match activate_profile(&ctx, app, id, false).await {
                Ok(r) => ctx.logs.push(crate::logs::system(format!("Default profile \"{}\" applied at start-up", r.name), "info")),
                Err(e) => ctx.logs.push(crate::logs::system(format!("The default profile could not be applied: {e}"), "error")),
            };
        }
    }
}

// ------------------------------------------------------------------ servers

/// Makes `id` the active server. While connected, LoneShield reconnects through it.
pub async fn switch_server(ctx: Ctx<'_>, app: AppHandle, id: String) -> Result<String, String> {
    let name = ctx.data.lock().unwrap().profiles.iter().find(|p| p.id == id).map(|p| p.name.clone()).ok_or("Server not found")?;
    let was = running(ctx);
    if was {
        ctx.tunnel.set_state(|s| {
            s.state = "reconnecting".into();
            s.error = None;
        });
        let _ = crate::shim::Emitter::emit(&app, "tunnel-status", ctx.tunnel.snapshot());
        commands::disconnect(ctx, app.clone()).await?;
    }
    commands::set_active_profile(ctx, Some(id.clone())).await?;
    let _ = crate::shim::Emitter::emit(&app, "profiles-changed", ());
    if was {
        ctx.tunnel.set_state(|s| {
            s.state = "reconnecting".into();
            s.profile_id = Some(id.clone());
            s.profile_name = Some(name.clone());
        });
        let _ = crate::shim::Emitter::emit(&app, "tunnel-status", ctx.tunnel.snapshot());
        commands::connect(ctx, app).await.map_err(|e| format!("Switched to {name}, but connecting failed: {e}"))?;
        notify::event(ctx, Kind::ServerChanged, "Server changed", format!("Now connected through {name}"));
        Ok(format!("Connected through {name}"))
    } else {
        notify::event(ctx, Kind::ServerChanged, "Server changed", format!("{name} is selected"));
        Ok(format!("{name} selected"))
    }
}

/// Changes the mode. While connected, LoneShield reconnects in the new mode.
pub async fn set_mode(ctx: Ctx<'_>, app: AppHandle, mode: Mode) -> Result<String, String> {
    let was = running(ctx);
    if was {
        commands::disconnect(ctx, app.clone()).await?;
    }
    update_settings(ctx, |s| s.mode = mode)?;
    let _ = crate::shim::Emitter::emit(&app, "profiles-changed", ());
    let label = match mode {
        Mode::Vpn => "VPN",
        Mode::Gaming => "Gaming",
        Mode::Proxy => "Proxy",
    };
    if was {
        commands::connect(ctx, app).await.map_err(|e| format!("{label} mode set, but connecting failed: {e}"))?;
        Ok(format!("{label} mode; reconnected"))
    } else {
        Ok(format!("{label} mode"))
    }
}

pub fn recommended(ctx: &AppCtx) -> Option<(String, String, u32)> {
    let ids = ctx.server_ids();
    let rec = ctx.intel.recommend(&ids, ctx.scenario())?;
    let name = ctx.server_name(&rec.server_id);
    Some((rec.server_id, name, rec.score.unwrap_or(0)))
}

// ------------------------------------------------------------------ intelligence

/// Measures every server: `attempts` requests each, four servers at a time.
pub async fn analyze_servers(ctx: Ctx<'_>, attempts: u32) -> Result<usize, String> {
    let profiles = ctx.data.lock().unwrap().profiles.clone();
    if profiles.is_empty() {
        return Err("No servers to analyze".into());
    }
    let settings = ctx.data.lock().unwrap().settings.clone();
    let bin = crate::tunnel::find_singbox(ctx, &settings).ok_or("sing-box.exe was not found. Set its path in Settings.")?;
    let gate = Arc::new(tokio::sync::Semaphore::new(4));
    let mut handles = Vec::new();
    for p in profiles {
        let c = ctx.clone();
        let bin = bin.clone();
        let gate = gate.clone();
        handles.push(tokio::spawn(async move {
            let _permit = gate.acquire_owned().await.ok();
            match crate::tunnel::relay_probe(&p, &bin, &c.dirs.runtime, attempts).await {
                Ok(list) => {
                    c.intel.record_round(&p.id, Source::Test, list.len() as u32, list.iter().flatten().copied().collect());
                    true
                }
                Err(_) => false,
            }
        }));
    }
    let mut measured = 0;
    for h in handles {
        if matches!(h.await, Ok(true)) {
            measured += 1;
        }
    }
    ctx.intel.save();
    if measured == 0 {
        return Err("No server could be tested".into());
    }
    Ok(measured)
}

/// A real speed test through one server.
pub async fn speed_test(ctx: Ctx<'_>, id: String) -> Result<String, String> {
    let profile = ctx.data.lock().unwrap().profiles.iter().find(|p| p.id == id).cloned().ok_or("Server not found")?;
    let settings = ctx.data.lock().unwrap().settings.clone();
    let bin = crate::tunnel::find_singbox(ctx, &settings).ok_or("sing-box.exe was not found")?;
    let (down, up, problem) = crate::tunnel::speed_test(&profile, &bin, &ctx.dirs.runtime).await?;
    ctx.intel.record_speed(&id, Source::Test, down, up);
    ctx.intel.save();
    let mbps = |b: u64| format!("{:.1} Mbit/s", b as f64 * 8.0 / 1e6);
    match (down, up) {
        (None, None) => Err(problem.unwrap_or_else(|| "The speed test failed".into())),
        _ => Ok(format!(
            "{}: download {}, upload {}",
            profile.name,
            down.map(mbps).unwrap_or_else(|| "failed".into()),
            up.map(mbps).unwrap_or_else(|| "failed".into())
        )),
    }
}

// ------------------------------------------------------------------ diagnostics and doctor

/// Runs a scan (or only `only`), unless one is already running. Keeps a full scan as the
/// latest report.
pub async fn run_scan(ctx: Ctx<'_>, only: Option<Vec<&'static str>>) -> Result<Report, String> {
    if ctx.scanning.swap(true, Ordering::SeqCst) {
        return Err("A scan is already running".into());
    }
    let progress: Arc<Progress> = ctx.diag_progress.clone();
    let report = diagnostics::run(ctx, only.as_deref(), progress).await;
    ctx.scanning.store(false, Ordering::SeqCst);
    if only.is_none() {
        *ctx.last_report.lock().unwrap() = Some(report.clone());
        let failed = report.count(diagnostics::Status::Failed);
        let warnings = report.count(diagnostics::Status::Warning);
        let level = if failed > 0 { crate::timeline::Level::Warning } else { crate::timeline::Level::Info };
        ctx.timeline.add(crate::timeline::Cat::Diagnostics, level, format!("Diagnostic scan: {} passed, {warnings} warnings, {failed} failed", report.count(diagnostics::Status::Passed)), None, None);
    }
    Ok(report)
}

/// What the Doctor needs besides a scan.
pub fn doctor_issues(ctx: &AppCtx, report: &Report) -> Vec<Issue> {
    let t = ctx.tunnel.snapshot();
    let (settings, active, subs) = {
        let d = ctx.data.lock().unwrap();
        (d.settings.clone(), d.active_profile_id.clone(), d.subscriptions.clone())
    };
    let defaults = Settings::default();
    let ids = ctx.server_ids();
    let scenario = ctx.scenario();
    let recommended = ctx
        .intel
        .recommend(&ids, scenario)
        .filter(|r| Some(&r.server_id) != active.as_ref())
        .map(|r| (r.server_id.clone(), ctx.server_name(&r.server_id)));
    let names = |id: &str| ctx.server_name(id);
    let degradation: Vec<String> = ctx
        .intel
        .insights(&ids, active.as_deref(), None, scenario, &names)
        .into_iter()
        .filter(|i| i.tone == "warning")
        .map(|i| format!("{} {}", i.text, i.evidence))
        .collect();
    let cx = doctor::Context {
        connected: t.state == "connected",
        tunnel_error: if t.state == "error" { t.error.as_deref() } else { None },
        recommended,
        active_server: active,
        failed_subscriptions: subs.iter().filter_map(|s| s.last_error.as_ref().map(|e| (s.id.clone(), s.name.clone(), e.clone()))).collect(),
        auto_reconnect: settings.auto_reconnect,
        default_dns: settings.direct_dns == defaults.direct_dns && settings.proxy_dns == defaults.proxy_dns,
        degradation,
    };
    doctor::analyze(report, &cx)
}

/// A full Doctor scan: problems found are recorded in the history; open problems it no longer
/// finds are marked resolved.
pub async fn doctor_scan(ctx: Ctx<'_>) -> Result<(Report, Vec<Issue>), String> {
    let report = run_scan(ctx, None).await?;
    let issues = doctor_issues(ctx, &report);
    for i in &issues {
        ctx.doctor.report(i, "scan");
    }
    let keys: Vec<String> = issues.iter().map(|i| i.key.clone()).collect();
    ctx.doctor.resolve_missing(&keys, &doctor::scan_covers);
    Ok((report, issues))
}

async fn reconnect_if_running(ctx: Ctx<'_>, app: &AppHandle) -> Result<bool, String> {
    if running(ctx) {
        commands::disconnect(ctx, app.clone()).await?;
        commands::connect(ctx, app.clone()).await?;
        return Ok(true);
    }
    Ok(false)
}

fn update_settings(ctx: &AppCtx, f: impl FnOnce(&mut Settings)) -> Result<(), String> {
    {
        let mut d = ctx.data.lock().unwrap();
        let mut s = d.settings.clone();
        f(&mut s);
        crate::singbox_config::validate_settings(&s)?;
        d.settings = s;
    }
    save(ctx)
}

/// Performs a repair, records it, and checks the result. Returns what happened; an error means
/// the repair itself failed. Whether the problem is gone is in the second value.
pub async fn apply_fix(ctx: Ctx<'_>, app: AppHandle, issue: Issue, fix: Fix, label: String) -> Result<(String, bool), String> {
    let key = issue.key.clone();
    ctx.doctor.report(&issue, "scan");
    let outcome: Result<String, String> = async {
        match &fix {
            Fix::RestartTunnel => {
                if running(ctx) {
                    commands::disconnect(ctx, app.clone()).await?;
                }
                commands::connect(ctx, app.clone()).await?;
                Ok("Reconnected".to_string())
            }
            Fix::SwitchServer(id) => switch_server(ctx, app.clone(), id.clone()).await,
            Fix::AnalyzeServers => analyze_servers(ctx, 5).await.map(|n| match recommended(ctx) {
                Some((_, name, score)) => format!("Measured {n} servers; {name} is recommended (score {score})"),
                None => format!("Measured {n} servers; none answered well enough to recommend"),
            }),
            Fix::UpdateDatasets => commands::update_datasets(ctx, app.clone()).await.map(|_| "Rule-sets updated".to_string()),
            Fix::ResetDns => {
                let d = Settings::default();
                update_settings(ctx, |s| {
                    s.direct_dns = d.direct_dns.clone();
                    s.proxy_dns = d.proxy_dns.clone();
                    s.proxy_dns_type = d.proxy_dns_type.clone();
                })?;
                let re = reconnect_if_running(ctx, &app).await?;
                Ok(format!("Default resolvers set{}", if re { " and reconnected" } else { "" }))
            }
            Fix::RemoveStaleRoutes => {
                if running(ctx) {
                    return Err("Disconnect first".to_string());
                }
                let n = tokio::task::spawn_blocking(|| crate::netwin::remove_tun_routes(crate::singbox_config::TUN_NAME))
                    .await
                    .map_err(|e| e.to_string())??;
                Ok(format!("Removed {n} routes"))
            }
            Fix::UnlockNetwork => commands::unlock_network(ctx, app.clone()).await.map(|_| "Firewall defaults restored".to_string()),
            Fix::UseProxyMode => {
                update_settings(ctx, |s| s.mode = Mode::Proxy)?;
                let re = reconnect_if_running(ctx, &app).await?;
                Ok(format!("Proxy mode on{}", if re { " and reconnected" } else { "" }))
            }
            Fix::RulesBeforeIran => {
                update_settings(ctx, |s| s.rule_priority = crate::model::RulePriority::BeforeIran)?;
                let re = reconnect_if_running(ctx, &app).await?;
                Ok(format!("Your rules now run first{}", if re { "; reconnected" } else { "" }))
            }
            Fix::RefreshSubscription(id) => {
                let r = commands::refresh_subscription(ctx, id.clone()).await?;
                if r.added > 0 {
                    Ok(format!("Subscription updated: {} servers", r.added))
                } else {
                    Err(r.errors.first().cloned().unwrap_or_else(|| "Refresh failed".into()))
                }
            }
            Fix::EnableAutoReconnect => update_settings(ctx, |s| s.auto_reconnect = true).map(|_| "Automatic reconnect turned on".to_string()),
        }
    }
    .await;

    let ok = outcome.is_ok();
    let text = match &outcome {
        Ok(t) => t.clone(),
        Err(e) => e.clone(),
    };
    ctx.doctor.add_action(&key, ActionRecord { ts: now_ms(), label: label.clone(), ok, outcome: text.clone() });
    if !ok {
        ctx.doctor.set_status(&key, RecordStatus::Unresolved, format!("{label} failed: {text}"));
        return Err(text);
    }

    // Verify: the issue's own checks again, or the state it depends on.
    let gone = match &fix {
        Fix::AnalyzeServers | Fix::EnableAutoReconnect => false,
        Fix::RefreshSubscription(id) => ctx.data.lock().unwrap().subscriptions.iter().any(|s| &s.id == id && s.last_error.is_none()),
        _ if key == "tunnel.stopped" => ctx.tunnel.snapshot().state == "connected",
        _ if issue.checks.is_empty() => false,
        _ => {
            let report = run_scan(ctx, Some(issue.checks.clone())).await?;
            !doctor_issues(ctx, &report).iter().any(|i| i.key == key)
        }
    };
    let (level, what) = if gone { (crate::timeline::Level::Info, "fixed") } else { (crate::timeline::Level::Warning, "still detected after the repair") };
    ctx.timeline.add(crate::timeline::Cat::Recovery, level, format!("{}: {what} ({label}: {text})", issue.title), None, None);
    if gone {
        ctx.doctor.set_status(&key, RecordStatus::Resolved, format!("{label}: {text}"));
        notify::event(ctx, Kind::Recovery, "Problem fixed", format!("{}: {text}", issue.title));
    } else if !matches!(fix, Fix::AnalyzeServers | Fix::EnableAutoReconnect) {
        ctx.doctor.set_status(&key, RecordStatus::Unresolved, format!("{label} ran, but the problem is still detected"));
    }
    Ok((text, gone))
}

/// The diagnostic report as text, with credentials and server addresses removed.
pub async fn export_report(ctx: Ctx<'_>, report: Report) -> String {
    let env = tokio::task::spawn_blocking(diagnostics::read_env).await.unwrap_or_default();
    let mut secrets: Vec<String> = Vec::new();
    {
        let d = ctx.data.lock().unwrap();
        for p in &d.profiles {
            secrets.push(p.server.clone());
            secrets.extend(p.uuid.clone());
            secrets.extend(p.password.clone());
            secrets.extend(p.tls.server_name.clone());
            secrets.extend(p.tls.reality.as_ref().map(|r| r.public_key.clone()));
            secrets.extend(p.transport.host.clone());
        }
        for s in &d.subscriptions {
            secrets.push(s.url.clone());
        }
    }
    let text = diagnostics::export_text(&report, &diagnostics::env_summary(&env));
    diagnostics::redact(&text, &secrets)
}

/// Scenario of the active profile, unless the user picked one on the Intelligence page.
pub fn scenario_or(ctx: &AppCtx, chosen: Option<Scenario>) -> Scenario {
    chosen.unwrap_or_else(|| ctx.scenario())
}

// ------------------------------------------------------------------ route simulator & inspector

use crate::route_eval::{self, Decision, Request, RuleSets, StepStatus};
use crate::singbox_config::{build_config_traced, GenInput, Trace};

/// Everything the routing engine is generated from, read like `tunnel::connect` reads it.
pub struct Engine {
    pub config: serde_json::Value,
    pub trace: Trace,
    pub rules: Vec<(crate::model::CustomRule, crate::model::RuleOrigin)>,
    pub bin: Option<std::path::PathBuf>,
}

pub fn engine(ctx: &AppCtx) -> Result<Engine, String> {
    let d = ctx.data.lock().unwrap();
    let profile = d
        .active_profile_id
        .as_ref()
        .and_then(|id| d.profiles.iter().find(|p| &p.id == id))
        .cloned()
        .ok_or("Choose a server first: routing is generated for the active server")?;
    let rules = d.effective_rules();
    let plain: Vec<crate::model::CustomRule> = rules.iter().map(|(r, _)| r.clone()).collect();
    let resolved = ctx.datasets.resolve();
    let (geoip, geosite) = resolved
        .as_ref()
        .map(|r| (r.geoip.to_string_lossy().into_owned(), r.geosite.to_string_lossy().into_owned()))
        .unwrap_or_default();
    let (config, trace) = build_config_traced(&GenInput {
        profile: &profile,
        settings: &d.settings,
        rules: &plain,
        servers: &d.profiles,
        groups: &d.server_groups,
        geoip_path: &geoip,
        geosite_path: &geosite,
        cache_path: "",
        clash_port: 1,
        clash_secret: "-",
    })?;
    let bin = crate::tunnel::find_singbox(ctx, &d.settings);
    Ok(Engine { config, trace, rules, bin })
}

struct NoSets;
impl RuleSets for NoSets {
    fn matches(&self, _tag: &str, _q: &str) -> Result<bool, String> {
        Err("the Iranian rule-set or sing-box is not available".into())
    }
}

fn sets_for(e: &Engine) -> Box<dyn RuleSets + Send> {
    match &e.bin {
        Some(bin) if e.config["route"]["rule_set"][0]["path"].as_str().map(|p| !p.is_empty()).unwrap_or(false) => Box::new(route_eval::SingBoxSets::from_config(bin.clone(), &e.config)),
        _ => Box::new(NoSets),
    }
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SimResult {
    pub request: Request,
    pub decision: Decision,
    pub outbound: String,
    /// The rule that decided, in words, with where it came from.
    pub rule: String,
    pub profile: String,
    pub mode: Mode,
    pub dns: String,
    pub resolved: Option<String>,
    pub warnings: Vec<String>,
    /// Labels of the engine rules, for the step list.
    pub rule_labels: Vec<String>,
}

pub fn rule_text(r: &crate::model::CustomRule, origin: &crate::model::RuleOrigin, names: &dyn Fn(&str) -> String, groups: &[crate::model::ServerGroup]) -> String {
    let what = match r.kind {
        crate::model::RuleKind::Domain => format!("name {}", r.value),
        crate::model::RuleKind::DomainSuffix => format!("names ending in {}", r.value),
        crate::model::RuleKind::Ip => format!("address {}", r.value),
        crate::model::RuleKind::Cidr => format!("range {}", r.value),
        crate::model::RuleKind::ProcessName => format!("program {}", r.value),
    };
    let scope = r.program.as_ref().map(|p| format!(" in {p}")).unwrap_or_default();
    let target = match (&r.action, &r.via) {
        (crate::model::RouteAction::Direct, _) => "Direct".to_string(),
        (_, None) => "Proxy (active server)".to_string(),
        (_, Some(crate::model::Via::Server(id))) => format!("Proxy via {}", names(id)),
        (_, Some(crate::model::Via::Group(id))) => format!("Proxy via group {}", groups.iter().find(|g| &g.id == id).map(|g| g.name.clone()).unwrap_or_else(|| "(removed)".into())),
        (_, Some(crate::model::Via::Auto)) => "Proxy, automatic server".to_string(),
    };
    let from = match origin {
        crate::model::RuleOrigin::User => "your rule".to_string(),
        crate::model::RuleOrigin::Pack(_, name) => format!("rule pack {name}"),
    };
    format!("{what}{scope} → {target} ({from})")
}

/// Simulates one request. With `resolve`, a name is turned into an address the way real traffic
/// would: through LoneShield's DNS while connected in VPN or Gaming mode, otherwise by asking the
/// direct resolver (and saying so).
pub async fn simulate(ctx: Ctx<'_>, mut req: Request, resolve: bool) -> Result<SimResult, String> {
    if let Some(p) = req.process.clone().filter(|p| !p.trim().is_empty()) {
        req.process = Some(crate::model::program_name(&p)?);
    } else {
        req.process = None;
    }
    req.domain = req.domain.map(|d| d.trim().trim_end_matches('/').trim_start_matches("https://").trim_start_matches("http://").split('/').next().unwrap_or("").to_ascii_lowercase()).filter(|d| !d.is_empty());
    if let Some(d) = &req.domain {
        if let Ok(ip) = d.parse::<std::net::IpAddr>() {
            req.ip = Some(ip);
            req.domain = None;
        } else {
            crate::model::validate_host(d)?;
        }
    }
    if req.domain.is_none() && req.ip.is_none() && req.process.is_none() {
        return Err("Enter a site, an address or a program".into());
    }
    if req.port == 0 {
        req.port = 443;
    }
    let e = engine(ctx)?;
    let t = ctx.tunnel.snapshot();
    let tun_up = t.state == "connected" && t.mode.map(|m| m.uses_tun()).unwrap_or(false);
    let mut resolved = None;
    if resolve && req.ip.is_none() {
        if let Some(name) = req.domain.clone() {
            if tun_up {
                if let Ok(Ok(mut a)) = tokio::time::timeout(std::time::Duration::from_secs(6), tokio::net::lookup_host((name.as_str(), 443))).await {
                    if let Some(addr) = a.find(|x| x.is_ipv4()) {
                        req.ip = Some(addr.ip());
                        resolved = Some(format!("{} (resolved now through LoneShield's DNS, as real traffic is)", addr.ip()));
                    }
                }
            } else {
                let direct = {
                    let s = ctx.data.lock().unwrap().settings.direct_dns.clone();
                    if s.trim() == crate::model::AUTO_DNS {
                        tokio::task::spawn_blocking(crate::tunnel::resolve_direct_dns).await.map(|(ip, _)| ip).unwrap_or_default()
                    } else {
                        s
                    }
                };
                if let Ok(server) = direct.parse() {
                    if let Ok((0, ips)) = crate::diagnostics::udp_dns_pub(server, &name).await {
                        if let Some(ip) = ips.first() {
                            req.ip = Some(std::net::IpAddr::V4(*ip));
                            resolved = Some(format!("{ip} (answer of the direct resolver {direct}; while connected, a name outside Iran is resolved through the proxy and may get another address)"));
                        }
                    }
                }
                // The direct resolver can be unreachable from here (for example another tunnel
                // with strict routing is up): ask Windows instead, and say so.
                if req.ip.is_none() {
                    if let Ok(Ok(mut a)) = tokio::time::timeout(std::time::Duration::from_secs(6), tokio::net::lookup_host((name.as_str(), 443))).await {
                        if let Some(addr) = a.find(|x| x.is_ipv4()) {
                            req.ip = Some(addr.ip());
                            resolved = Some(format!("{} (from Windows' resolver, because the direct resolver did not answer from here; LoneShield may get another address when connected)", addr.ip()));
                        }
                    }
                }
            }
            if req.ip.is_none() {
                resolved = Some("The name could not be resolved now; address rules are estimated".into());
            }
        }
    }
    let sets = sets_for(&e);
    let req_eval = req.clone();
    let config = e.config.clone();
    let trace = e.trace.clone();
    let decision = tokio::task::spawn_blocking(move || route_eval::evaluate(&config, &trace, &req_eval, sets.as_ref())).await.map_err(|e| e.to_string())?;
    let names = |id: &str| ctx.server_name(id);
    let groups = ctx.data.lock().unwrap().server_groups.clone();
    let rule_labels: Vec<String> = e.rules.iter().map(|(r, o)| rule_text(r, o, &names, &groups)).collect();
    let member = |tag: &str| ctx.groups.active_of(tag);
    let outbound = route_eval::outbound_label(&decision.outbound, &e.trace, &names, &member);
    let rule = match decision.decided_by.map(|i| (i, e.trace.rules.get(i).cloned())) {
        Some((_, Some(crate::singbox_config::RuleSource::Rule(n)))) => rule_labels.get(n).cloned().unwrap_or_default(),
        Some((i, _)) => decision.steps.get(i).map(|s| s.source.clone()).unwrap_or_default(),
        None => "No rule matched: everything else goes through the proxy (final rule)".into(),
    };
    let dns = dns_explanation(&e, &req, sets_for(&e).as_ref());
    let (profile, mode) = {
        let d = ctx.data.lock().unwrap();
        (d.active_usage_profile.as_ref().and_then(|id| d.usage_profiles.iter().find(|p| &p.id == id)).map(|p| p.name.clone()).unwrap_or_else(|| "None".into()), d.settings.mode)
    };
    let result = SimResult { request: req, decision, outbound, rule, profile, mode, dns, resolved, warnings: e.trace.warnings.clone(), rule_labels };
    sim_history_push(ctx, &result);
    Ok(result)
}

/// Which resolver LoneShield's DNS would use for the name, from the generated DNS rules.
fn dns_explanation(e: &Engine, req: &Request, sets: &dyn RuleSets) -> String {
    let Some(host) = &req.domain else { return "No name: no DNS lookup".into() };
    let rules = e.config["dns"]["rules"].as_array().cloned().unwrap_or_default();
    for r in &rules {
        let list = |k: &str| r[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect::<Vec<_>>()).unwrap_or_default();
        if r["action"] == "route" {
            if list("domain").iter().any(|d| d == host) {
                return "Direct resolver: it is a proxy server's own name".into();
            }
            if list("domain_suffix").iter().any(|s| route_eval::suffix_match(host, s)) {
                return "Direct resolver: .ir names and your direct sites resolve directly".into();
            }
            if list("rule_set").iter().any(|t| sets.matches(t, host).unwrap_or(false)) {
                return "Direct resolver: the name is in the Iranian list".into();
            }
        }
    }
    match &req.ip {
        Some(ip) if sets.matches(crate::singbox_config::RULESET_GEOIP_IR, &ip.to_string()).unwrap_or(false) => {
            "Direct resolver: asked first, and its answer is an Iranian address, so it is kept".into()
        }
        Some(ip) => format!("Direct resolver asked first; its answer ({ip}) is not an Iranian address, so the proxy resolver answers through the proxy"),
        None => "Direct resolver asked first; if its answer is not an Iranian address, the proxy resolver answers through the proxy (not resolved now, so this is estimated)".into(),
    }
}

const SIM_FILE: &str = "simulations.json";
const SIM_MAX: usize = 50;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SimRecord {
    pub ts: u64,
    pub request: Request,
    pub outbound: String,
    pub rule: String,
    pub estimated: bool,
}

pub fn sim_history(ctx: &AppCtx) -> Vec<SimRecord> {
    std::fs::read(ctx.dirs.app_data.join(SIM_FILE)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn sim_history_push(ctx: &AppCtx, r: &SimResult) {
    let mut list = sim_history(ctx);
    list.insert(0, SimRecord { ts: now_ms(), request: r.request.clone(), outbound: r.outbound.clone(), rule: r.rule.clone(), estimated: r.decision.estimated });
    list.truncate(SIM_MAX);
    if let Ok(b) = serde_json::to_vec(&list) {
        let _ = std::fs::write(ctx.dirs.app_data.join(SIM_FILE), b);
    }
}

pub fn sim_history_clear(ctx: &AppCtx) {
    let _ = std::fs::remove_file(ctx.dirs.app_data.join(SIM_FILE));
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    /// "conflict" | "redundant" | "ineffective"
    pub kind: &'static str,
    pub rule: String,
    pub problem: String,
    pub suggestion: String,
}

/// Rules that never apply (an earlier rule always decides for what they name), rules that
/// disagree, and rules whose server is gone. Each rule is checked by evaluating what it names
/// with the same evaluator the simulator uses.
pub fn inspect_rules(ctx: &AppCtx) -> Result<Vec<Finding>, String> {
    use crate::model::RuleKind;
    let e = engine(ctx)?;
    let sets = sets_for(&e);
    let names = |id: &str| ctx.server_name(id);
    let groups = ctx.data.lock().unwrap().server_groups.clone();
    let labels: Vec<String> = e.rules.iter().map(|(r, o)| rule_text(r, o, &names, &groups)).collect();
    let mut out = Vec::new();
    for w in &e.trace.warnings {
        out.push(Finding { kind: "ineffective", rule: w.clone(), problem: "The server or group this rule names cannot be used, so it uses the active server.".into(), suggestion: "Edit the rule and choose an existing server or group.".into() });
    }
    // Step index of each engine rule in the generated configuration.
    let step_of: HashMap<usize, usize> = e.trace.rules.iter().enumerate().filter_map(|(i, s)| match s {
        crate::singbox_config::RuleSource::Rule(n) => Some((*n, i)),
        _ => None,
    }).collect();
    for (n, (r, _)) in e.rules.iter().enumerate() {
        let Some(my_step) = step_of.get(&n) else { continue };
        let mut req = Request { port: 443, ..Default::default() };
        match r.kind {
            RuleKind::Domain | RuleKind::DomainSuffix => req.domain = Some(r.value.clone()),
            RuleKind::Ip => req.ip = r.value.parse().ok(),
            RuleKind::Cidr => req.ip = r.value.split('/').next().and_then(|a| a.parse().ok()),
            RuleKind::ProcessName => req.process = Some(r.value.clone()),
        }
        if let Some(p) = &r.program {
            req.process = Some(p.clone());
        }
        let d = route_eval::evaluate(&e.config, &e.trace, &req, sets.as_ref());
        let Some(by) = d.decided_by else { continue };
        if by >= *my_step {
            continue;
        }
        let mine = e.config["route"]["rules"][*my_step]["outbound"].as_str().unwrap_or("").to_string();
        let earlier = match e.trace.rules.get(by) {
            Some(crate::singbox_config::RuleSource::Rule(m)) => labels.get(*m).cloned().unwrap_or_default(),
            _ => d.steps.get(by).map(|s| s.source.clone()).unwrap_or_default(),
        };
        let same = mine == d.outbound;
        out.push(Finding {
            kind: if same { "redundant" } else { "conflict" },
            rule: labels[n].clone(),
            problem: if same {
                format!("Never decides: \"{earlier}\" comes first and already sends {} the same way.", r.value)
            } else {
                format!("Never applies to {}: \"{earlier}\" comes first and sends it elsewhere.", r.value)
            },
            suggestion: match e.trace.rules.get(by) {
                Some(crate::singbox_config::RuleSource::IranSuffix | crate::singbox_config::RuleSource::IranDomains | crate::singbox_config::RuleSource::IranIps) => "Set \"Your rules run before the Iranian rules\" on the Rules page, if this rule should win.".into(),
                _ if same => "Remove it, or keep it if you want it to remain after the other rule changes.".into(),
                _ => "Remove one of the two, or make the earlier one narrower (a full name instead of a suffix, or limited to a program).".into(),
            },
        });
        let _ = StepStatus::Decided;
    }
    Ok(out)
}

// ------------------------------------------------------------------ server groups

pub fn save_group(ctx: Ctx<'_>, mut g: crate::model::ServerGroup) -> Result<String, String> {
    g.name = g.name.trim().chars().take(60).collect();
    if g.name.is_empty() {
        return Err("Give the group a name".into());
    }
    {
        let mut d = ctx.data.lock().unwrap();
        g.members.retain(|m| d.profiles.iter().any(|p| &p.id == m));
        g.members.dedup();
        if g.members.is_empty() {
            return Err("Add at least one server to the group".into());
        }
        if let Some(p) = &g.preferred {
            if !g.members.contains(p) {
                g.preferred = None;
            }
        }
        g.check_secs = g.check_secs.clamp(30, 3600);
        g.fail_threshold = g.fail_threshold.clamp(1, 10);
        g.recover_threshold = g.recover_threshold.clamp(1, 20);
        if g.id.is_empty() {
            g.id = crate::model::new_id();
        }
        if d.server_groups.iter().any(|x| x.id != g.id && x.name == g.name) {
            return Err("Another group already has this name".into());
        }
        match d.server_groups.iter_mut().find(|x| x.id == g.id) {
            Some(slot) => *slot = g.clone(),
            None => d.server_groups.push(g.clone()),
        }
    }
    save(ctx)?;
    Ok(g.id)
}

/// Deletes a group. Rules that used it then use the active server (shown by the inspector).
pub fn delete_group(ctx: Ctx<'_>, id: &str) -> Result<usize, String> {
    let users = {
        let mut d = ctx.data.lock().unwrap();
        d.server_groups.retain(|g| g.id != id);
        d.effective_rules().iter().filter(|(r, _)| r.via == Some(crate::model::Via::Group(id.into()))).count()
    };
    save(ctx)?;
    Ok(users)
}

/// Measures every member of a group (three requests each, four servers at a time).
pub async fn test_group(ctx: Ctx<'_>, id: String) -> Result<String, String> {
    let members = ctx.data.lock().unwrap().server_groups.iter().find(|g| g.id == id).map(|g| g.members.clone()).ok_or("Group not found")?;
    let profiles: Vec<crate::model::Profile> = {
        let d = ctx.data.lock().unwrap();
        members.iter().filter_map(|m| d.profiles.iter().find(|p| &p.id == m).cloned()).collect()
    };
    let settings = ctx.data.lock().unwrap().settings.clone();
    let bin = crate::tunnel::find_singbox(ctx, &settings).ok_or("sing-box.exe was not found")?;
    let gate = Arc::new(tokio::sync::Semaphore::new(4));
    let mut set = tokio::task::JoinSet::new();
    for p in profiles {
        let (c, bin, gate) = (ctx.clone(), bin.clone(), gate.clone());
        set.spawn(async move {
            let _permit = gate.acquire_owned().await.ok();
            let r = crate::tunnel::relay_probe(&p, &bin, &c.dirs.runtime, 3).await;
            if let Ok(list) = &r {
                c.intel.record_round(&p.id, Source::Test, list.len() as u32, list.iter().flatten().copied().collect());
            }
            r.map(|l| l.iter().flatten().count())
        });
    }
    let (mut ok, mut total) = (0, 0);
    while let Some(r) = set.join_next().await {
        total += 1;
        if matches!(r, Ok(Ok(n)) if n > 0) {
            ok += 1;
        }
    }
    ctx.intel.save();
    Ok(format!("{ok} of {total} servers answered"))
}

// ------------------------------------------------------------------ rule packs

/// Installs or updates a validated pack (after the user saw its preview).
pub fn install_pack(ctx: Ctx<'_>, pack: crate::model::RulePack, source: Option<String>) -> Result<(), String> {
    let updating = ctx.data.lock().unwrap().rule_packs.iter().any(|p| p.id == pack.id);
    if updating {
        backup_before_change(ctx, "rule pack update");
    }
    {
        let mut d = ctx.data.lock().unwrap();
        crate::packs::install(&mut d, pack, source);
    }
    save(ctx)
}

pub fn remove_pack(ctx: Ctx<'_>, id: &str) -> Result<(), String> {
    ctx.data.lock().unwrap().rule_packs.retain(|p| p.id != id);
    save(ctx)
}

pub fn set_pack(ctx: Ctx<'_>, id: &str, enabled: Option<bool>, via: Option<Option<crate::model::Via>>) -> Result<(), String> {
    {
        let mut d = ctx.data.lock().unwrap();
        let p = d.rule_packs.iter_mut().find(|p| p.id == id).ok_or("Pack not found")?;
        if let Some(e) = enabled {
            p.enabled = e;
        }
        if let Some(v) = via {
            p.via = v;
        }
    }
    save(ctx)
}

pub fn rollback_pack(ctx: Ctx<'_>, id: &str) -> Result<String, String> {
    let v = crate::packs::rollback(&mut ctx.data.lock().unwrap(), id)?;
    save(ctx)?;
    Ok(v)
}

/// Downloads the index of each enabled source.
pub async fn refresh_sources(ctx: Ctx<'_>) -> Result<usize, String> {
    let sources: Vec<crate::model::PackSource> = ctx.data.lock().unwrap().pack_sources.iter().filter(|s| s.enabled).cloned().collect();
    let mut found = 0;
    for s in sources {
        let r = crate::packs::fetch_index(&ctx.http, &s).await;
        {
            let mut d = ctx.data.lock().unwrap();
            if let Some(x) = d.pack_sources.iter_mut().find(|x| x.id == s.id) {
                x.last_refreshed = Some(now_ms());
                x.last_error = r.as_ref().err().cloned();
            }
        }
        if let Ok(list) = r {
            found += list.len();
            ctx.pack_catalog.lock().unwrap().insert(s.id.clone(), list);
        }
    }
    save(ctx)?;
    Ok(found)
}

pub fn add_source(ctx: Ctx<'_>, name: &str, url: &str) -> Result<(), String> {
    let url = crate::packs::validate_source_url(url)?;
    {
        let mut d = ctx.data.lock().unwrap();
        if d.pack_sources.iter().any(|s| s.url == url) {
            return Err("This source is already added".into());
        }
        d.pack_sources.push(crate::model::PackSource { id: crate::model::new_id(), name: if name.trim().is_empty() { url.clone() } else { name.trim().into() }, url, enabled: true, last_refreshed: None, last_error: None });
    }
    save(ctx)
}

pub fn remove_source(ctx: Ctx<'_>, id: &str) -> Result<(), String> {
    ctx.data.lock().unwrap().pack_sources.retain(|s| s.id != id);
    ctx.pack_catalog.lock().unwrap().remove(id);
    save(ctx)
}

/// Newer versions available: built-in examples and refreshed sources. (pack id, entry source,
/// version)
pub fn pack_updates(ctx: &AppCtx) -> Vec<(String, String, String)> {
    let d = ctx.data.lock().unwrap();
    let catalog = ctx.pack_catalog.lock().unwrap();
    let mut out = Vec::new();
    for p in &d.rule_packs {
        if p.source.as_deref() == Some("builtin") {
            if let Some(b) = crate::packs::builtin().into_iter().find(|b| b.id == p.id && crate::packs::newer(&b.version, &p.version)) {
                out.push((p.id.clone(), "builtin".into(), b.version));
            }
        } else if let Some(src) = &p.source {
            if let Some(e) = catalog.get(src).and_then(|l| l.iter().find(|e| e.id == p.id && crate::packs::newer(&e.version, &p.version))) {
                out.push((p.id.clone(), src.clone(), e.version.clone()));
            }
        }
    }
    out
}

// ------------------------------------------------------------------ backups

pub fn backup_folder(ctx: &AppCtx) -> std::path::PathBuf {
    let s = ctx.data.lock().unwrap().settings.backup.folder.clone();
    if !s.trim().is_empty() {
        return std::path::PathBuf::from(s);
    }
    std::env::var("USERPROFILE").map(|h| std::path::PathBuf::from(h).join("Documents").join("LoneShield Backups")).unwrap_or_else(|_| ctx.dirs.app_data.join("backups"))
}

/// A DPAPI-protected copy of the current configuration, kept locally (last five), so a restore
/// can be undone.
pub fn recovery_point(ctx: &AppCtx) -> Result<std::path::PathBuf, String> {
    let dir = ctx.dirs.app_data.join("recovery");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("state-{}.bin", now_ms()));
    {
        let d = ctx.data.lock().unwrap();
        crate::store::Store::new(path.clone()).save(&d)?;
    }
    let mut files: Vec<_> = std::fs::read_dir(&dir).map_err(|e| e.to_string())?.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.file_name().map(|n| n.to_string_lossy().starts_with("state-")).unwrap_or(false)).collect();
    files.sort();
    while files.len() > 5 {
        let _ = std::fs::remove_file(files.remove(0));
    }
    Ok(path)
}

/// Undoes the last restore: loads the newest recovery point.
pub fn undo_restore(ctx: Ctx<'_>) -> Result<(), String> {
    let dir = ctx.dirs.app_data.join("recovery");
    let mut files: Vec<_> = std::fs::read_dir(&dir).map_err(|_| "There is no recovery point".to_string())?.filter_map(|e| e.ok()).map(|e| e.path()).collect();
    files.sort();
    let last = files.pop().ok_or("There is no recovery point")?;
    let (state, warn) = crate::store::Store::new(last.clone()).load();
    if let Some(w) = warn {
        return Err(w);
    }
    *ctx.data.lock().unwrap() = state;
    save(ctx)?;
    let _ = std::fs::remove_file(last);
    Ok(())
}

fn auto_key(ctx: &AppCtx) -> Option<(zeroize::Zeroizing<[u8; 32]>, Vec<u8>)> {
    use base64::Engine as _;
    let b = ctx.data.lock().unwrap().settings.backup.clone();
    let enc = base64::engine::general_purpose::STANDARD.decode(b.key?).ok()?;
    let salt = base64::engine::general_purpose::STANDARD.decode(b.salt?).ok()?;
    let plain = zeroize::Zeroizing::new(crate::store::unprotect(&enc).ok()?);
    let mut key = zeroize::Zeroizing::new([0u8; 32]);
    if plain.len() != 32 {
        return None;
    }
    key.copy_from_slice(&plain);
    Some((key, salt))
}

/// Sets the password automatic backups use. Only the derived key is kept, protected by DPAPI.
pub fn set_auto_backup_password(ctx: Ctx<'_>, password: &str) -> Result<(), String> {
    use base64::Engine as _;
    crate::backup::check_password(password)?;
    let salt = crate::backup::new_salt();
    let key = crate::backup::derive_key(password, &salt, 64 * 1024, 3, 1)?;
    let enc = crate::store::protect(key.as_ref())?;
    {
        let mut d = ctx.data.lock().unwrap();
        d.settings.backup.key = Some(base64::engine::general_purpose::STANDARD.encode(enc));
        d.settings.backup.salt = Some(base64::engine::general_purpose::STANDARD.encode(salt));
    }
    save(ctx)
}

fn write_backup(ctx: &AppCtx, kind: &str) -> Result<std::path::PathBuf, String> {
    let (key, salt) = auto_key(ctx).ok_or("Set a password for automatic backups first")?;
    let bytes = {
        let d = ctx.data.lock().unwrap();
        crate::backup::seal(&d, &crate::backup::Category::ALL, &key, &salt, kind)?
    };
    let dir = backup_folder(ctx);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Cannot create {}: {e}", dir.display()))?;
    let path = dir.join(format!("LoneShield-{kind}-{}.{}", chrono::Local::now().format("%Y%m%d-%H%M%S"), crate::backup::EXTENSION));
    std::fs::write(&path, bytes).map_err(|e| format!("Cannot write the backup: {e}"))?;
    // Keep only the newest automatic ones; manual backups are never deleted.
    let keep = ctx.data.lock().unwrap().settings.backup.keep.max(1) as usize;
    let prefix = format!("LoneShield-{kind}-");
    let mut mine: Vec<_> = std::fs::read_dir(&dir).map(|r| r.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.file_name().map(|n| n.to_string_lossy().starts_with(&prefix)).unwrap_or(false)).collect()).unwrap_or_default();
    mine.sort();
    while mine.len() > keep {
        let _ = std::fs::remove_file(mine.remove(0));
    }
    Ok(path)
}

/// Before a restore, a pack update or deleting a profile, when the user asked for it.
pub fn backup_before_change(ctx: &AppCtx, why: &str) {
    let b = ctx.data.lock().unwrap().settings.backup.clone();
    if b.before_changes && b.key.is_some() {
        match write_backup(ctx, "before-change") {
            Ok(p) => ctx.logs.push(crate::logs::system(format!("Backed up before {why}: {}", p.display()), "info")),
            Err(e) => ctx.logs.push(crate::logs::system(format!("Backup before {why} failed: {e}"), "error")),
        };
    }
}

/// Called by the watchdog: makes an automatic backup when one is due.
pub fn auto_backup_if_due(ctx: &AppCtx) {
    let b = ctx.data.lock().unwrap().settings.backup.clone();
    if !b.auto || b.key.is_none() {
        return;
    }
    let due = now_ms().saturating_sub(b.last_auto.unwrap_or(0)) >= b.every_days.max(1) as u64 * 24 * 3_600_000;
    if !due {
        return;
    }
    let r = write_backup(ctx, "auto");
    ctx.data.lock().unwrap().settings.backup.last_auto = Some(now_ms());
    let _ = ctx.save();
    match r {
        Ok(p) => ctx.logs.push(crate::logs::system(format!("Automatic backup saved: {}", p.display()), "info")),
        Err(e) => ctx.logs.push(crate::logs::system(format!("Automatic backup failed: {e}"), "error")),
    };
}

#[derive(Clone, Debug)]
pub struct BackupFile {
    pub path: std::path::PathBuf,
    pub size: u64,
    pub header: Result<crate::backup::Header, String>,
}

pub fn list_backups(ctx: &AppCtx) -> Vec<BackupFile> {
    let dir = backup_folder(ctx);
    let mut out: Vec<BackupFile> = std::fs::read_dir(&dir)
        .map(|r| {
            r.filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.extension().map(|x| x == crate::backup::EXTENSION).unwrap_or(false))
                .map(|p| {
                    let size = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
                    // Only the header is read.
                    let header = std::fs::File::open(&p).map_err(|e| e.to_string()).and_then(|mut f| {
                        use std::io::Read;
                        let mut buf = vec![0u8; 70 * 1024];
                        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
                        buf.truncate(n);
                        // read_header wants the tag bytes after the header; pad to satisfy its length check.
                        buf.extend_from_slice(&[0u8; 16]);
                        crate::backup::read_header(&buf).map(|(h, _)| h)
                    });
                    BackupFile { path: p, size, header }
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort_by(|a, b| b.path.cmp(&a.path));
    out
}

/// Applies a restore plan: recovery point first, then one atomic save. If saving fails the old
/// configuration stays in place.
pub fn apply_restore(ctx: Ctx<'_>, plan: crate::backup::Plan) -> Result<(), String> {
    if running(ctx) {
        return Err("Disconnect before restoring".into());
    }
    backup_before_change(ctx, "a restore");
    recovery_point(ctx)?;
    let old = std::mem::replace(&mut *ctx.data.lock().unwrap(), plan.result);
    if let Err(e) = save(ctx) {
        *ctx.data.lock().unwrap() = old;
        return Err(format!("The restore was not saved, nothing changed: {e}"));
    }
    ctx.intel.prune(&ctx.server_ids());
    Ok(())
}

// ------------------------------------------------------------------ upload limits

/// Applies the upload limits and records what Windows actually holds.
pub async fn apply_limits(ctx: Ctx<'_>) -> Result<Vec<(String, u64)>, String> {
    let limits = ctx.data.lock().unwrap().settings.bandwidth_limits.clone();
    if limits.iter().all(|l| !l.enabled) && ctx.limits_state.lock().unwrap().as_ref().map(|r| r.as_ref().map(|v| v.is_empty()).unwrap_or(true)).unwrap_or(true) {
        // Nothing to apply and nothing applied: no PowerShell run.
        *ctx.limits_state.lock().unwrap() = Some(Ok(Vec::new()));
        return Ok(Vec::new());
    }
    let r = tokio::task::spawn_blocking(move || crate::system::apply_bandwidth_limits(&limits)).await.map_err(|e| e.to_string())?;
    *ctx.limits_state.lock().unwrap() = Some(r.clone());
    r
}
