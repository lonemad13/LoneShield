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
/// RouteX disconnects, applies the profile, checks it was applied, and connects again.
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
        .map_err(|e| format!("The profile has a rule RouteX cannot use: {e}"))?;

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
        // Start from RouteX's defaults (rules from General, which holds the user's own).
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

/// Makes `id` the active server. While connected, RouteX reconnects through it.
pub async fn switch_server(ctx: Ctx<'_>, app: AppHandle, id: String) -> Result<String, String> {
    let name = ctx.data.lock().unwrap().profiles.iter().find(|p| p.id == id).map(|p| p.name.clone()).ok_or("Server not found")?;
    let was = running(ctx);
    if was {
        commands::disconnect(ctx, app.clone()).await?;
    }
    commands::set_active_profile(ctx, Some(id)).await?;
    let _ = crate::shim::Emitter::emit(&app, "profiles-changed", ());
    if was {
        commands::connect(ctx, app).await.map_err(|e| format!("Switched to {name}, but connecting failed: {e}"))?;
        notify::event(ctx, Kind::ServerChanged, "Server changed", format!("Now connected through {name}"));
        Ok(format!("Connected through {name}"))
    } else {
        notify::event(ctx, Kind::ServerChanged, "Server changed", format!("{name} is selected"));
        Ok(format!("{name} selected"))
    }
}

/// Changes the mode. While connected, RouteX reconnects in the new mode.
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
