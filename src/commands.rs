//! Tauri command surface. Each command is a thin wrapper over the modules; no command returns
//! placeholder data.

use crate::datasets::DatasetStatus;
use crate::logs::LogEntry;
use crate::model::{new_id, now_ms, CustomRule, Persisted, Profile, Settings, Subscription};
use crate::parse::{self, ImportReport};
use crate::routing;
use crate::singbox_config::validate_settings;
use crate::tunnel::{self, TunnelStatus};
use crate::AppCtx;
use serde::Serialize;
use std::sync::Arc;
use crate::shim::{AppHandle, Emitter};

type Ctx<'a> = &'a Arc<AppCtx>;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub traffic: Vec<crate::model::DayTraffic>,
    pub kill_switch_active: bool,
    pub autostart: bool,
    pub app_version: String,
    pub profiles: Vec<Profile>,
    pub subscriptions: Vec<Subscription>,
    pub rules: Vec<CustomRule>,
    pub settings: Settings,
    pub active_profile_id: Option<String>,
    pub elevated: bool,
    pub singbox_path: Option<String>,
    pub dataset: DatasetStatus,
    pub tunnel: TunnelStatus,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportSummary {
    pub added: usize,
    #[serde(default)]
    pub removed: usize,
    #[serde(default)]
    pub unchanged: usize,
    #[serde(default)]
    pub active_removed: bool,
    #[serde(default)]
    pub active_switched_to: Option<String>,
    pub errors: Vec<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct LatencyResult {
    pub profile_id: String,
    pub latency_ms: Option<u64>,
    pub error: Option<String>,
}

fn summarize(report: &ImportReport) -> ImportSummary {
    ImportSummary {
        added: report.profiles.len(),
        removed: 0,
        unchanged: 0,
        active_removed: false,
        active_switched_to: None,
        errors: report.errors.clone(),
    }
}

fn save_err(e: String) -> String {
    format!("Could not save: {e}")
}

pub async fn get_snapshot(ctx: Ctx<'_>, app: AppHandle) -> Result<Snapshot, String> {
    crate::refresh_tray(&app);
    let ctx = ctx.clone();
    let elevated = ctx.elevated;
    let singbox_path = {
        let settings = ctx.data.lock().unwrap().settings.clone();
        tunnel::find_singbox(&ctx, &settings).map(|p| p.to_string_lossy().into_owned())
    };
    let autostart = ctx.data.lock().unwrap().settings.autostart;
    let kill_switch_on = ctx.dirs.runtime.join("killswitch.json").exists();
    let d = ctx.data.lock().unwrap();
    Ok(Snapshot {
        profiles: d.profiles.clone(),
        subscriptions: d.subscriptions.clone(),
        rules: d.rules.clone(),
        settings: d.settings.clone(),
        active_profile_id: d.active_profile_id.clone(),
        elevated,
        singbox_path,
        dataset: ctx.datasets.status(),
        tunnel: ctx.tunnel.snapshot(),
        traffic: d.traffic_history.clone(),
        kill_switch_active: kill_switch_on,
        autostart,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
    })
}

/// Parses pasted links or JSON and adds every valid profile. Invalid entries are reported, not
/// silently dropped. The first imported profile becomes active when none is selected.
pub async fn import_profiles(ctx: Ctx<'_>, text: String) -> Result<ImportSummary, String> {
    let ctx = ctx.clone();
    let report = parse::parse_import_text(&text, None);
    let summary = summarize(&report);
    if !report.profiles.is_empty() {
        {
            let mut d = ctx.data.lock().unwrap();
            if d.active_profile_id.is_none() {
                d.active_profile_id = report.profiles.first().map(|p| p.id.clone());
            }
            d.profiles.extend(report.profiles);
        }
        ctx.save().map_err(save_err)?;
    }
    Ok(summary)
}

pub async fn add_subscription(ctx: Ctx<'_>, name: String, url: String, auto_update: bool) -> Result<ImportSummary, String> {
    let ctx = ctx.clone();
    let name = name.trim().to_string();
    let (name, auto_name) = {
        let d = ctx.data.lock().unwrap();
        if d.subscriptions.iter().any(|s| s.url.trim().eq_ignore_ascii_case(url.trim())) {
            return Err("This subscription has already been added".into());
        }
        if name.is_empty() {
            let n = d.subscriptions.len() + 1;
            let label = if d.settings.language == "fa" { format!("اشتراک {}", persian_digits(n)) } else { format!("Subscription {n}") };
            (label, true)
        } else { (name, false) }
    };
    let sub_id = new_id();
    let body = parse::fetch_subscription(&ctx.http, &url).await;
    let (profiles, summary, last_error, usage) = match body {
        Ok(fetched) => {
            let report = parse::parse_import_text(&fetched.body, Some(&sub_id));
            let s = summarize(&report);
            let err = if report.profiles.is_empty() { Some("No supported configuration in subscription".to_string()) } else { None };
            (report.profiles, s, err, Some(fetched))
        }
        Err(e) => (Vec::new(), ImportSummary { added: 0, removed: 0, unchanged: 0, active_removed: false, active_switched_to: None, errors: vec![e.clone()] }, Some(e), None),
    };
    if profiles.is_empty() {
        // Nothing usable: report the error and do not create a subscription record.
        return Ok(summary);
    }
    {
        let mut d = ctx.data.lock().unwrap();
        let usage = usage.unwrap_or_default();
        d.subscriptions.push(Subscription {
            id: sub_id.clone(),
            name,
            auto_name,
            auto_update,
            url: url.trim().to_string(),
            last_updated: Some(now_ms()),
            profile_count: profiles.len(),
            last_error,
            upload: usage.upload,
            download: usage.download,
            total: usage.total,
            expire: usage.expire,
            ..Default::default()
        });
        if d.active_profile_id.is_none() {
            d.active_profile_id = profiles.first().map(|p| p.id.clone());
        }
        d.profiles.extend(profiles);
    }
    ctx.save().map_err(save_err)?;
    Ok(summary)
}

fn persian_digits(value: usize) -> String {
    value.to_string().chars().map(|c| match c { '0' => '۰', '1' => '۱', '2' => '۲', '3' => '۳', '4' => '۴', '5' => '۵', '6' => '۶', '7' => '۷', '8' => '۸', '9' => '۹', _ => c }).collect()
}

pub async fn import_new_profiles(ctx: Ctx<'_>, text: String) -> Result<(ImportSummary, usize), String> {
    let ctx = ctx.clone();
    let report = parse::parse_import_text(&text, None);
    let existing: std::collections::HashSet<String> = ctx.data.lock().unwrap().profiles.iter().map(profile_identity).collect();
    let mut seen = std::collections::HashSet::new();
    let parsed_count = report.profiles.len();
    let mut profiles = report.profiles.into_iter().filter(|p| !existing.contains(&profile_identity(p)) && seen.insert(profile_identity(p))).collect::<Vec<_>>();
    let skipped = parsed_count.saturating_sub(profiles.len());
    if profiles.is_empty() { return Err("All links already added".into()); }
    let summary = ImportSummary { added: profiles.len(), removed: 0, unchanged: 0, active_removed: false, active_switched_to: None, errors: report.errors };
    {
        let mut d = ctx.data.lock().unwrap();
        if d.active_profile_id.is_none() { d.active_profile_id = profiles.first().map(|p| p.id.clone()); }
        d.profiles.append(&mut profiles);
    }
    ctx.save().map_err(save_err)?;
    Ok((summary, skipped))
}

/// Re-downloads a subscription. The old profiles are replaced only when the new download parses
/// successfully; a failed refresh keeps the existing profiles and records the error.
pub async fn refresh_subscription(ctx: Ctx<'_>, id: String) -> Result<ImportSummary, String> {
    let ctx = ctx.clone();
    refresh_subscription_inner(&ctx, id).await
}

pub async fn refresh_subscription_inner(ctx: &Arc<AppCtx>, id: String) -> Result<ImportSummary, String> {
    let ctx = ctx.clone();
    let url = {
        let d = ctx.data.lock().unwrap();
        d.subscriptions
            .iter()
            .find(|s| s.id == id)
            .map(|s| s.url.clone())
            .ok_or("Subscription not found")?
    };
    let fetched = parse::fetch_subscription(&ctx.http, &url).await;
    let mut d = ctx.data.lock().unwrap();
    let mut summary = match fetched {
        Ok(fetched) => {
            let mut report = parse::parse_import_text(&fetched.body, Some(&id));
            if report.profiles.is_empty() {
                let msg = "Subscription contained no supported configuration; kept existing profiles".to_string();
                set_sub_error(&mut d, &id, Some(msg.clone()));
                ImportSummary { added: 0, removed: 0, unchanged: 0, active_removed: false, active_switched_to: None, errors: vec![msg] }
            } else {
                let old_profiles: Vec<Profile> = d.profiles.iter().filter(|p| p.subscription_id.as_deref() == Some(&id)).cloned().collect();
                let active_old = d.active_profile_id.as_ref().and_then(|active| old_profiles.iter().find(|p| &p.id == active));
                let active_removed = active_old.is_some_and(|old| !report.profiles.iter().any(|new| profile_identity(new) == profile_identity(old)));
                let tunnel_state = ctx.tunnel.snapshot().state;
                let preserve_active = active_removed && matches!(tunnel_state.as_str(), "connected" | "starting" | "stopping" | "reconnecting");
                let old_by_identity: std::collections::HashMap<String, Vec<Profile>> = {
                    let mut map: std::collections::HashMap<String, Vec<Profile>> = std::collections::HashMap::new();
                    for old in &old_profiles { map.entry(profile_identity(old)).or_default().push(old.clone()); }
                    map
                };
                let mut unchanged = 0usize;
                let mut preserved_ids = Vec::new();
                for new in &mut report.profiles {
                    if let Some(old) = old_by_identity.get(&profile_identity(new)).and_then(|items| items.first()) {
                        new.id = old.id.clone();
                        new.created_at = old.created_at;
                        unchanged += 1;
                        preserved_ids.push(old.id.clone());
                    }
                }
                let new_ids: std::collections::HashSet<String> = report.profiles.iter().map(|p| p.id.clone()).collect();
                let actually_removed: Vec<String> = old_profiles.iter().filter(|p| !preserved_ids.contains(&p.id)).map(|p| p.id.clone()).collect();
                let active_id = d.active_profile_id.clone();
                d.profiles.retain(|p| p.subscription_id.as_deref() != Some(&id) || new_ids.contains(&p.id) || (preserve_active && active_id.as_deref() == Some(p.id.as_str())));
                if preserve_active {
                    for removed in &actually_removed {
                        if !d.removed_profiles.contains(removed) { d.removed_profiles.push(removed.clone()); }
                    }
                }
                let count = report.profiles.len();
                let mut s = summarize(&report);
                s.added = count.saturating_sub(unchanged);
                s.removed = actually_removed.len();
                s.unchanged = unchanged;
                s.active_removed = active_removed;
                d.profiles.extend(report.profiles);
                if d.active_profile_id.is_none() || (active_removed && !preserve_active) {
                    d.active_profile_id = d.profiles.iter().find(|p| p.subscription_id.as_deref() == Some(&id)).map(|p| p.id.clone());
                }
                if let Some(sub) = d.subscriptions.iter_mut().find(|s| s.id == id) {
                    sub.last_updated = Some(now_ms());
                    sub.profile_count = count;
                    sub.last_error = None;
                    sub.upload = fetched.upload;
                    sub.download = fetched.download;
                    sub.total = fetched.total;
                    sub.expire = fetched.expire;
                    sub.failed_updates = 0;
                    sub.retry_after = None;
                }
                s
            }
        }
        Err(e) => {
            set_sub_error(&mut d, &id, Some(e.clone()));
            ImportSummary { added: 0, removed: 0, unchanged: 0, active_removed: false, active_switched_to: None, errors: vec![e] }
        }
    };
    drop(d);
    let state = ctx.tunnel.snapshot().state;
    if summary.active_removed && !matches!(state.as_str(), "connected" | "starting" | "stopping" | "reconnecting") {
        let recommended = crate::features::recommended(&ctx);
        let (selected_id, selected_name) = if let Some((id, name, _)) = recommended {
            (Some(id), Some(name))
        } else {
            let d = ctx.data.lock().unwrap();
            let selected = d.active_profile_id.as_ref().and_then(|id| d.profiles.iter().find(|p| &p.id == id));
            (selected.map(|p| p.id.clone()), selected.map(|p| p.name.clone()))
        };
        if let Some(id) = selected_id {
            let mut d = ctx.data.lock().unwrap();
            if d.profiles.iter().any(|p| p.id == id) { d.active_profile_id = Some(id); }
        }
        summary.active_switched_to = selected_name;
    }
    ctx.save().map_err(save_err)?;
    Ok(summary)
}

pub async fn refresh_all_subscriptions(ctx: Ctx<'_>) -> Result<(usize, usize), String> {
    let ctx = ctx.clone();
    let ids = ctx.data.lock().unwrap().subscriptions.iter().map(|s| s.id.clone()).collect::<Vec<_>>();
    let mut updated = 0;
    let mut failed = 0;
    for id in ids {
        match refresh_subscription_inner(&ctx, id).await {
            Ok(summary) if summary.errors.is_empty() => updated += 1,
            Ok(_) | Err(_) => failed += 1,
        }
    }
    Ok((updated, failed))
}

pub async fn rename_subscription(ctx: Ctx<'_>, id: String, name: String) -> Result<(), String> {
    let ctx = ctx.clone();
    let name = name.trim().chars().take(32).collect::<String>();
    if name.is_empty() { return Err("The name can't be empty.".into()); }
    let mut d = ctx.data.lock().unwrap();
    let sub = d.subscriptions.iter_mut().find(|s| s.id == id).ok_or("Subscription not found")?;
    sub.name = name;
    sub.auto_name = false;
    drop(d);
    ctx.save().map_err(save_err)
}

fn profile_identity(profile: &Profile) -> String {
    format!("{}|{}|{}|{}|{}|{}|{}|{}", profile.protocol.as_str(), profile.server.to_ascii_lowercase(), profile.port,
        profile.uuid.as_deref().unwrap_or(""), profile.flow.as_deref().unwrap_or(""), profile.password.as_deref().unwrap_or(""),
        profile.method.as_deref().unwrap_or(""), serde_json::to_string(&(&profile.transport, &profile.tls)).unwrap_or_default())
}

fn set_sub_error(d: &mut Persisted, id: &str, err: Option<String>) {
    if let Some(sub) = d.subscriptions.iter_mut().find(|s| s.id == id) {
        sub.last_error = err;
        if sub.last_error.is_some() {
            sub.failed_updates = sub.failed_updates.saturating_add(1);
            let exponent = sub.failed_updates.saturating_sub(1).min(8);
            let delay_ms = (5 * 60 * 1000u64).saturating_mul(1u64 << exponent).min(24 * 60 * 60 * 1000);
            sub.retry_after = Some(now_ms().saturating_add(delay_ms));
        }
    }
}

/// Removes stale subscription profiles only after the tunnel has stopped using them.
pub(crate) fn cleanup_removed_profiles(ctx: &AppCtx) {
    let mut d = ctx.data.lock().unwrap();
    if d.removed_profiles.is_empty() { return; }
    let active = d.active_profile_id.clone();
    let active_old = active.as_ref().and_then(|id| d.profiles.iter().find(|p| &p.id == id)).cloned();
    let removed = std::mem::take(&mut d.removed_profiles);
    d.profiles.retain(|p| !removed.contains(&p.id));
    if let Some(old) = active_old.filter(|p| removed.contains(&p.id)) {
        d.active_profile_id = old.subscription_id.as_deref()
            .and_then(|sid| d.profiles.iter().find(|p| p.subscription_id.as_deref() == Some(sid)))
            .or_else(|| d.profiles.first())
            .map(|p| p.id.clone());
    }
    drop(d);
    let _ = ctx.save();
}

pub async fn remove_subscription(ctx: Ctx<'_>, id: String) -> Result<(), String> {
    let ctx = ctx.clone();
    let active = ctx.data.lock().unwrap().active_profile_id.clone();
    let state = ctx.tunnel.snapshot().state;
    if matches!(state.as_str(), "connected" | "starting" | "stopping" | "reconnecting")
        && active.as_ref().is_some_and(|active_id| ctx.data.lock().unwrap().profiles.iter().any(|p| p.id == *active_id && p.subscription_id.as_deref() == Some(id.as_str())))
    {
        return Err("Disconnect before removing the active subscription".into());
    }
    {
        let mut d = ctx.data.lock().unwrap();
        d.profiles.retain(|p| p.subscription_id.as_deref() != Some(&id));
        d.subscriptions.retain(|s| s.id != id);
        if let Some(active) = d.active_profile_id.clone() {
            if !d.profiles.iter().any(|p| p.id == active) {
                d.active_profile_id = None;
            }
        }
    }
    ctx.save().map_err(save_err)
}

pub async fn update_profile(ctx: Ctx<'_>, profile: Profile) -> Result<(), String> {
    let ctx = ctx.clone();
    profile.validate()?;
    {
        let mut d = ctx.data.lock().unwrap();
        let slot = d.profiles.iter_mut().find(|p| p.id == profile.id).ok_or("Profile not found")?;
        let subscription_id = slot.subscription_id.clone();
        let created_at = slot.created_at;
        *slot = Profile { subscription_id, created_at, ..profile };
    }
    ctx.save().map_err(save_err)
}

pub async fn delete_profile(ctx: Ctx<'_>, id: String) -> Result<(), String> {
    let ctx = ctx.clone();
    let state = ctx.tunnel.snapshot();
    {
        let mut d = ctx.data.lock().unwrap();
        if d.active_profile_id.as_deref() == Some(&id) {
            if state.state == "connected" || state.state == "starting" {
                return Err("Disconnect before deleting the active configuration".into());
            }
            return Err("Select another server before deleting the active server".into());
        }
        d.profiles.retain(|p| p.id != id);
        if d.active_profile_id.as_deref() == Some(&id) {
            d.active_profile_id = None;
        }
    }
    ctx.save().map_err(save_err)
}

pub async fn set_active_profile(ctx: Ctx<'_>, id: Option<String>) -> Result<(), String> {
    let ctx = ctx.clone();
    let state = ctx.tunnel.snapshot();
    if state.state == "connected" || state.state == "starting" {
        return Err("Disconnect before switching the active configuration".into());
    }
    {
        let mut d = ctx.data.lock().unwrap();
        if let Some(id) = &id {
            if !d.profiles.iter().any(|p| &p.id == id) {
                return Err("Profile not found".into());
            }
        }
        d.active_profile_id = id;
    }
    ctx.save().map_err(save_err)
}

/// Relay delay of one profile through its own sing-box outbound (see `tunnel::relay_delay`).
/// Works whether or not the tunnel is running.
pub async fn test_profile(ctx: Ctx<'_>, id: String) -> Result<u64, String> {
    let ctx = ctx.clone();
    let profile = ctx.data.lock().unwrap().profiles.iter().find(|p| p.id == id).cloned().ok_or("Profile not found")?;
    let settings = ctx.data.lock().unwrap().settings.clone();
    let bin = tunnel::find_singbox(&ctx, &settings).ok_or("sing-box.exe was not found. Set its path in Settings.")?;
    tunnel::relay_delay(&profile, &bin, &ctx.dirs.runtime).await
}

/// Relay delay of every profile. At most four sing-box test processes run at once.
pub async fn test_all_profiles(ctx: Ctx<'_>) -> Result<Vec<LatencyResult>, String> {
    let ctx = ctx.clone();
    test_all_profiles_inner(&ctx).await
}

pub async fn test_all_profiles_inner(ctx: &Arc<AppCtx>) -> Result<Vec<LatencyResult>, String> {
    let ctx = ctx.clone();
    let profiles = ctx.data.lock().unwrap().profiles.clone();
    let settings = ctx.data.lock().unwrap().settings.clone();
    let bin = tunnel::find_singbox(&ctx, &settings).ok_or("sing-box.exe was not found. Set its path in Settings.")?;
    let gate = Arc::new(tokio::sync::Semaphore::new(4));
    let mut handles = Vec::with_capacity(profiles.len());
    for p in profiles {
        let c = ctx.clone();
        let bin = bin.clone();
        let gate = gate.clone();
        handles.push(tokio::spawn(async move {
            let _permit = gate.acquire_owned().await.ok();
            let id = p.id.clone();
            match tunnel::relay_delay(&p, &bin, &c.dirs.runtime).await {
                Ok(ms) => LatencyResult { profile_id: id, latency_ms: Some(ms), error: None },
                Err(e) => LatencyResult { profile_id: id, latency_ms: None, error: Some(e) },
            }
        }));
    }
    let mut out = Vec::new();
    for h in handles {
        if let Ok(r) = h.await {
            out.push(r);
        }
    }
    Ok(out)
}

pub async fn save_rules(ctx: Ctx<'_>, rules: Vec<CustomRule>) -> Result<Vec<CustomRule>, String> {
    let ctx = ctx.clone();
    let normalized: Vec<CustomRule> = rules
        .into_iter()
        .enumerate()
        .map(|(i, r)| routing::normalize_rule(r).map_err(|e| format!("Rule {}: {e}", i + 1)))
        .collect::<Result<_, _>>()?;
    {
        let mut d = ctx.data.lock().unwrap();
        d.rules = normalized.clone();
    }
    ctx.save().map_err(save_err)?;
    Ok(normalized)
}

pub async fn export_rules(ctx: Ctx<'_>) -> Result<String, String> {
    let rules = ctx.data.lock().unwrap().rules.clone();
    routing::export_rules(&rules)
}

pub async fn import_rules(ctx: Ctx<'_>, text: String) -> Result<usize, String> {
    let ctx = ctx.clone();
    let imported = routing::import_rules(&text)?;
    let n = imported.len();
    {
        let mut d = ctx.data.lock().unwrap();
        d.rules.extend(imported);
    }
    ctx.save().map_err(save_err)?;
    Ok(n)
}

pub async fn save_settings(ctx: Ctx<'_>, app: AppHandle, settings: Settings) -> Result<Settings, String> {
    let ctx = ctx.clone();
    validate_settings(&settings)?;
    if !settings.geoip_url.trim().starts_with("http") || !settings.geosite_url.trim().starts_with("http") {
        return Err("Dataset URLs must start with http:// or https://".into());
    }
    let (old_ks, old_autostart, old_language) = {
        let d = ctx.data.lock().unwrap();
        (d.settings.kill_switch, d.settings.autostart, d.settings.language.clone())
    };
    // Save first, so the UI gets its answer at once. The slow PowerShell steps run in the
    // background; if one fails, the setting is reverted and the user is told why.
    {
        let mut d = ctx.data.lock().unwrap();
        d.settings = settings.clone();
    }
    ctx.save().map_err(save_err)?;

    if old_autostart != settings.autostart {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let on = settings.autostart;
        let c = ctx.clone();
        let a = app.clone();
        tokio::spawn(async move {
            let res = tokio::task::spawn_blocking(move || crate::system::set_autostart(on, &exe)).await;
            let failure = match res {
                Ok(Ok(())) => None,
                Ok(Err(e)) => Some(e),
                Err(e) => Some(e.to_string()),
            };
            if let Some(msg) = failure {
                {
                    let mut d = c.data.lock().unwrap();
                    d.settings.autostart = !on;
                }
                let _ = c.save();
                let _ = a.emit("settings-effect", format!("Start with Windows: {msg}"));
                let _ = a.emit("profiles-changed", ());
            }
        });
    }

    // Kill switch applies at once while a tunnel is up, otherwise at the next connect.
    if old_ks != settings.kill_switch && ctx.tunnel.snapshot().state == "connected" {
        let c = ctx.clone();
        let a = app.clone();
        let turn_on = settings.kill_switch;
        let bin = tunnel::find_singbox(&ctx, &settings);
        tokio::spawn(async move {
            if turn_on {
                if let Some(bin) = bin {
                    tunnel::enable_kill_switch_for(&c, &a, bin).await;
                }
            } else {
                tunnel::disable_kill_switch_now(&c, &a).await;
            }
            let _ = a.emit("profiles-changed", ());
        });
    }
    if old_language != settings.language {
        let _ = app.emit("profiles-changed", ());
    }
    Ok(settings)
}

/// Lifts the kill-switch block now (used when the tunnel died and the user wants internet back).
pub async fn unlock_network(ctx: Ctx<'_>, app: AppHandle) -> Result<(), String> {
    let ctx = ctx.clone();
    if ctx.tunnel.snapshot().state == "connected" || ctx.tunnel.snapshot().state == "starting" {
        return Err("Disconnect first, then unlock".into());
    }
    tunnel::disable_kill_switch_now(&ctx, &app).await;
    Ok(())
}

/// Tests every profile's relay delay and makes the fastest working one active.
pub async fn select_best_profile(ctx: Ctx<'_>) -> Result<LatencyResult, String> {
    let ctx = ctx.clone();
    let state = ctx.tunnel.snapshot().state;
    if state == "connected" || state == "starting" {
        return Err("Disconnect before choosing the best configuration".into());
    }
    let results = test_all_profiles_inner(&ctx).await?;
    let best = results
        .iter()
        .filter(|r| r.latency_ms.is_some())
        .min_by_key(|r| r.latency_ms.unwrap_or(u64::MAX))
        .cloned()
        .ok_or("No configuration responded through its proxy")?;
    {
        let mut d = ctx.data.lock().unwrap();
        d.active_profile_id = Some(best.profile_id.clone());
    }
    ctx.save().map_err(save_err)?;
    Ok(best)
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current: String,
    pub latest: String,
    pub url: String,
    pub update_available: bool,
    /// Download address of the Windows installer attached to the release, if any.
    pub installer_url: Option<String>,
}

fn parse_version(v: &str) -> Vec<u64> {
    v.trim_start_matches('v')
        .split('.')
        .map(|p| p.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap_or(0))
        .collect()
}

/// Asks the GitHub releases API for the newest release of this project.
pub async fn check_update(ctx: Ctx<'_>) -> Result<UpdateInfo, String> {
    let ctx = ctx.clone();
    let resp = ctx
        .http
        .get("https://api.github.com/repos/lonemad13/LoneShield/releases/latest")
        .header("Accept", "application/vnd.github+json")
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| format!("Update check failed: {}", e.without_url()))?;
    if !resp.status().is_success() {
        return Err(format!("Update check failed: HTTP {}", resp.status().as_u16()));
    }
    let v: serde_json::Value = resp.json().await.map_err(|_| "Unexpected answer from GitHub".to_string())?;
    let tag = v.get("tag_name").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let url = v.get("html_url").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let installer_url = v
        .get("assets")
        .and_then(|a| a.as_array())
        .and_then(|assets| {
            assets.iter().find_map(|a| {
                let name = a.get("name").and_then(|n| n.as_str()).unwrap_or("");
                if name.ends_with("_x64-setup.exe") {
                    a.get("browser_download_url").and_then(|u| u.as_str()).map(str::to_string)
                } else {
                    None
                }
            })
        });
    if tag.is_empty() {
        return Err("No release information found".into());
    }
    let current = env!("CARGO_PKG_VERSION").to_string();
    let newer = parse_version(&tag) > parse_version(&current);
    Ok(UpdateInfo {
        current,
        latest: tag.trim_start_matches('v').to_string(),
        url,
        update_available: newer,
        installer_url,
    })
}

pub async fn update_datasets(ctx: Ctx<'_>, app: AppHandle) -> Result<DatasetStatus, String> {
    let ctx = ctx.clone();
    let settings = ctx.data.lock().unwrap().settings.clone();
    let result = ctx.datasets.update(&ctx.http, &settings).await;
    match &result {
        Ok(_) => ctx.logs.push(crate::logs::system("Iranian rule-sets updated", "info")),
        Err(e) => ctx.logs.push(crate::logs::system(format!("Dataset update failed; keeping the current rule-set: {e}"), "error")),
    };
    let _ = app.emit("logs-changed", ());
    result?;
    Ok(ctx.datasets.status())
}

pub async fn connect(ctx: Ctx<'_>, app: AppHandle) -> Result<TunnelStatus, String> {
    let ctx = ctx.clone();
    tunnel::connect(ctx, app).await
}

pub async fn disconnect(ctx: Ctx<'_>, app: AppHandle) -> Result<TunnelStatus, String> {
    let ctx = ctx.clone();
    let status = tunnel::disconnect(ctx.clone(), app).await?;
    cleanup_removed_profiles(&ctx);
    Ok(status)
}

/// Public IP as seen from the internet. Requested by this process, so it follows the same route
/// as any other application (through the tunnel when connected).
pub async fn get_public_ip(ctx: Ctx<'_>) -> Result<String, String> {
    let ctx = ctx.clone();
    let resp = ctx
        .http
        .get("https://api.ipify.org")
        .query(&[("format", "text")])
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await
        .map_err(|e| format!("Public IP lookup failed: {}", e.without_url()))?;
    let text = resp.text().await.map_err(|_| "Public IP lookup failed".to_string())?;
    let ip = text.trim();
    ip.parse::<std::net::IpAddr>().map_err(|_| "Public IP service returned an unexpected answer".to_string())?;
    Ok(ip.to_string())
}

pub async fn get_logs(ctx: Ctx<'_>, route: Option<String>, kind: Option<String>, limit: Option<usize>) -> Result<Vec<LogEntry>, String> {
    Ok(ctx.logs.list(route.as_deref(), kind.as_deref(), limit.unwrap_or(500)))
}

pub async fn clear_logs(ctx: Ctx<'_>, app: AppHandle) -> Result<(), String> {
    ctx.logs.clear();
    let _ = app.emit("logs-changed", ());
    Ok(())
}

/// Runs `sing-box version` on the configured binary so the user can confirm the path works.
pub async fn check_singbox(ctx: Ctx<'_>) -> Result<String, String> {
    let ctx = ctx.clone();
    let settings = ctx.data.lock().unwrap().settings.clone();
    let bin = tunnel::find_singbox(&ctx, &settings).ok_or("sing-box.exe was not found at the configured path")?;
    let mut cmd = tokio::process::Command::new(&bin);
    cmd.arg("version").stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        #[allow(unused_imports)]
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = tokio::time::timeout(std::time::Duration::from_secs(10), cmd.output())
        .await
        .map_err(|_| "sing-box version timed out".to_string())?
        .map_err(|e| format!("Could not run sing-box: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let first = text.lines().next().unwrap_or("").trim().to_string();
    if !out.status.success() || first.is_empty() {
        return Err("The file at this path did not respond like sing-box".into());
    }
    Ok(first)
}

const RELEASE_DOWNLOADS: &str = "https://github.com/lonemad13/LoneShield/releases/download/";

/// Bytes downloaded so far and the expected total (0 while unknown), for a progress bar.
#[derive(Default)]
pub struct DownloadProgress {
    pub done: std::sync::atomic::AtomicU64,
    pub total: std::sync::atomic::AtomicU64,
    /// Set once the installer has started; LoneShield is about to be closed by it.
    pub installing: std::sync::atomic::AtomicBool,
}

/// Downloads the release installer, checks it, disconnects, and runs it silently into the folder
/// LoneShield is installed in. The installer closes LoneShield; a detached command starts it again.
pub async fn install_update(
    ctx: &Arc<AppCtx>,
    app: AppHandle,
    installer_url: String,
    progress: Arc<DownloadProgress>,
) -> Result<(), String> {
    use std::sync::atomic::Ordering;
    if !installer_url.starts_with(RELEASE_DOWNLOADS) {
        return Err("Refusing to download an installer from outside the LoneShield releases".into());
    }
    let mut resp = ctx
        .http
        .get(&installer_url)
        .timeout(std::time::Duration::from_secs(600))
        .send()
        .await
        .map_err(|e| format!("Download failed: {}", e.without_url()))?;
    if !resp.status().is_success() {
        return Err(format!("Download failed: HTTP {}", resp.status().as_u16()));
    }
    progress.done.store(0, Ordering::SeqCst);
    progress.total.store(resp.content_length().unwrap_or(0), Ordering::SeqCst);
    let mut bytes: Vec<u8> = Vec::with_capacity(resp.content_length().unwrap_or(0) as usize);
    while let Some(chunk) = resp.chunk().await.map_err(|e| format!("Download failed: {}", e.without_url()))? {
        bytes.extend_from_slice(&chunk);
        progress.done.store(bytes.len() as u64, Ordering::SeqCst);
        if bytes.len() > 200_000_000 {
            return Err("The download is larger than expected".into());
        }
    }
    if bytes.len() < 1_000_000 || !bytes.starts_with(b"MZ") {
        return Err("The downloaded file is not a Windows installer".into());
    }
    let dir = std::env::temp_dir().join("LoneShield-update");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let setup = dir.join("LoneShield-setup.exe");
    std::fs::write(&setup, &bytes).map_err(|e| format!("Cannot save the installer: {e}"))?;

    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = std::path::PathBuf::from(crate::system::plain_path(&exe));
    let install_dir = exe.parent().ok_or("Cannot find the install folder")?.to_path_buf();

    // Leave the network as it was before the installer stops LoneShield.
    let state = ctx.tunnel.snapshot().state;
    if state == "connected" || state == "starting" || state == "error" {
        let _ = tunnel::disconnect(ctx.clone(), app).await;
    }

    // NSIS wants /D last and unquoted. `start /wait` runs the installer, then LoneShield restarts.
    let line = format!(
        "/C start \"\" /wait \"{}\" /S /D={} & start \"\" \"{}\"",
        setup.display(),
        install_dir.display(),
        exe.display()
    );
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new("cmd")
        .raw_arg(line)
        .creation_flags(DETACHED_PROCESS | CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Cannot start the installer: {e}"))?;
    progress.installing.store(true, Ordering::SeqCst);
    Ok(())
}
