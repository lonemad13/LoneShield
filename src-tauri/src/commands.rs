//! Tauri command surface. Each command is a thin wrapper over the modules; no command returns
//! placeholder data.

use crate::datasets::DatasetStatus;
use crate::logs::LogEntry;
use crate::model::{new_id, now_ms, CustomRule, Persisted, Profile, Settings, Subscription};
use crate::parse::{self, ImportReport};
use crate::routing;
use crate::singbox_config::validate_settings;
use crate::tunnel::{self, TunnelStatus};
use crate::{netwin, AppCtx};
use serde::Serialize;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};

type Ctx<'a> = State<'a, Arc<AppCtx>>;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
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
    pub errors: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LatencyResult {
    pub profile_id: String,
    pub latency_ms: Option<u64>,
    pub error: Option<String>,
}

fn summarize(report: &ImportReport) -> ImportSummary {
    ImportSummary {
        added: report.profiles.len(),
        errors: report.errors.clone(),
    }
}

fn save_err(e: String) -> String {
    format!("Could not save: {e}")
}

#[tauri::command]
pub async fn get_snapshot(ctx: Ctx<'_>) -> Result<Snapshot, String> {
    let ctx = ctx.inner().clone();
    let elevated = tokio::task::spawn_blocking(netwin::is_elevated).await.unwrap_or(false);
    let singbox_path = {
        let settings = ctx.data.lock().unwrap().settings.clone();
        tunnel::find_singbox(&ctx, &settings).map(|p| p.to_string_lossy().into_owned())
    };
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
    })
}

/// Parses pasted links or JSON and adds every valid profile. Invalid entries are reported, not
/// silently dropped. The first imported profile becomes active when none is selected.
#[tauri::command]
pub async fn import_profiles(ctx: Ctx<'_>, text: String) -> Result<ImportSummary, String> {
    let ctx = ctx.inner().clone();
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

#[tauri::command]
pub async fn add_subscription(ctx: Ctx<'_>, name: String, url: String) -> Result<ImportSummary, String> {
    let ctx = ctx.inner().clone();
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("Subscription name is required".into());
    }
    let sub_id = new_id();
    let body = parse::fetch_subscription(&ctx.http, &url).await;
    let (profiles, summary, last_error) = match body {
        Ok(text) => {
            let report = parse::parse_import_text(&text, Some(&sub_id));
            let s = summarize(&report);
            let err = if report.profiles.is_empty() { Some("No supported configuration in subscription".to_string()) } else { None };
            (report.profiles, s, err)
        }
        Err(e) => (Vec::new(), ImportSummary { added: 0, errors: vec![e.clone()] }, Some(e)),
    };
    if profiles.is_empty() {
        // Nothing usable: report the error and do not create a subscription record.
        return Ok(summary);
    }
    {
        let mut d = ctx.data.lock().unwrap();
        d.subscriptions.push(Subscription {
            id: sub_id.clone(),
            name,
            url: url.trim().to_string(),
            last_updated: Some(now_ms()),
            profile_count: profiles.len(),
            last_error,
        });
        if d.active_profile_id.is_none() {
            d.active_profile_id = profiles.first().map(|p| p.id.clone());
        }
        d.profiles.extend(profiles);
    }
    ctx.save().map_err(save_err)?;
    Ok(summary)
}

/// Re-downloads a subscription. The old profiles are replaced only when the new download parses
/// successfully; a failed refresh keeps the existing profiles and records the error.
#[tauri::command]
pub async fn refresh_subscription(ctx: Ctx<'_>, id: String) -> Result<ImportSummary, String> {
    let ctx = ctx.inner().clone();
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
    let summary = match fetched {
        Ok(text) => {
            let report = parse::parse_import_text(&text, Some(&id));
            if report.profiles.is_empty() {
                let msg = "Subscription contained no supported configuration; kept existing profiles".to_string();
                set_sub_error(&mut d, &id, Some(msg.clone()));
                ImportSummary { added: 0, errors: vec![msg] }
            } else {
                let removed_ids: Vec<String> = d.profiles.iter().filter(|p| p.subscription_id.as_deref() == Some(&id)).map(|p| p.id.clone()).collect();
                d.profiles.retain(|p| p.subscription_id.as_deref() != Some(&id));
                if let Some(active) = &d.active_profile_id {
                    if removed_ids.contains(active) {
                        d.active_profile_id = None;
                    }
                }
                let count = report.profiles.len();
                let s = summarize(&report);
                d.profiles.extend(report.profiles);
                if d.active_profile_id.is_none() {
                    d.active_profile_id = d.profiles.iter().find(|p| p.subscription_id.as_deref() == Some(&id)).map(|p| p.id.clone());
                }
                if let Some(sub) = d.subscriptions.iter_mut().find(|s| s.id == id) {
                    sub.last_updated = Some(now_ms());
                    sub.profile_count = count;
                    sub.last_error = None;
                }
                s
            }
        }
        Err(e) => {
            set_sub_error(&mut d, &id, Some(e.clone()));
            ImportSummary { added: 0, errors: vec![e] }
        }
    };
    drop(d);
    ctx.save().map_err(save_err)?;
    Ok(summary)
}

fn set_sub_error(d: &mut Persisted, id: &str, err: Option<String>) {
    if let Some(sub) = d.subscriptions.iter_mut().find(|s| s.id == id) {
        sub.last_error = err;
    }
}

#[tauri::command]
pub async fn remove_subscription(ctx: Ctx<'_>, id: String) -> Result<(), String> {
    let ctx = ctx.inner().clone();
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

#[tauri::command]
pub async fn update_profile(ctx: Ctx<'_>, profile: Profile) -> Result<(), String> {
    let ctx = ctx.inner().clone();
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

#[tauri::command]
pub async fn delete_profile(ctx: Ctx<'_>, id: String) -> Result<(), String> {
    let ctx = ctx.inner().clone();
    let state = ctx.tunnel.snapshot();
    {
        let mut d = ctx.data.lock().unwrap();
        if d.active_profile_id.as_deref() == Some(&id) && (state.state == "connected" || state.state == "starting") {
            return Err("Disconnect before deleting the active configuration".into());
        }
        d.profiles.retain(|p| p.id != id);
        if d.active_profile_id.as_deref() == Some(&id) {
            d.active_profile_id = None;
        }
    }
    ctx.save().map_err(save_err)
}

#[tauri::command]
pub async fn set_active_profile(ctx: Ctx<'_>, id: Option<String>) -> Result<(), String> {
    let ctx = ctx.inner().clone();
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

/// Latency of one profile. While the tunnel runs, the only honest measurement is the one sing-box
/// makes through the active outbound, so other profiles cannot be measured then.
#[tauri::command]
pub async fn test_profile(ctx: Ctx<'_>, id: String) -> Result<u64, String> {
    let ctx = ctx.inner().clone();
    let profile = ctx.data.lock().unwrap().profiles.iter().find(|p| p.id == id).cloned().ok_or("Profile not found")?;
    let state = ctx.tunnel.snapshot();
    let running = state.state == "connected";
    if running && state.profile_id.as_deref() == Some(&profile.id) {
        return state.latency_ms.ok_or_else(|| state.latency_error.unwrap_or_else(|| "Waiting for the first measurement".into()));
    }
    if running {
        return Err("Disconnect to test other configurations; the tunnel carries all traffic".into());
    }
    tunnel::tcp_latency(&profile.server, profile.port).await
}

#[tauri::command]
pub async fn test_all_profiles(ctx: Ctx<'_>) -> Result<Vec<LatencyResult>, String> {
    let ctx = ctx.inner().clone();
    let profiles = ctx.data.lock().unwrap().profiles.clone();
    let mut handles = Vec::with_capacity(profiles.len());
    for p in profiles {
        let c = ctx.clone();
        handles.push(tokio::spawn(async move {
            let id = p.id.clone();
            let res = {
                let state = c.tunnel.snapshot();
                if state.state == "connected" {
                    if state.profile_id.as_deref() == Some(&id) {
                        state.latency_ms.ok_or_else(|| "Waiting for the first measurement".to_string())
                    } else {
                        Err("Disconnect to test other configurations".to_string())
                    }
                } else {
                    tunnel::tcp_latency(&p.server, p.port).await
                }
            };
            match res {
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

#[tauri::command]
pub async fn save_rules(ctx: Ctx<'_>, rules: Vec<CustomRule>) -> Result<Vec<CustomRule>, String> {
    let ctx = ctx.inner().clone();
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

#[tauri::command]
pub async fn export_rules(ctx: Ctx<'_>) -> Result<String, String> {
    let rules = ctx.data.lock().unwrap().rules.clone();
    routing::export_rules(&rules)
}

#[tauri::command]
pub async fn import_rules(ctx: Ctx<'_>, text: String) -> Result<usize, String> {
    let ctx = ctx.inner().clone();
    let imported = routing::import_rules(&text)?;
    let n = imported.len();
    {
        let mut d = ctx.data.lock().unwrap();
        d.rules.extend(imported);
    }
    ctx.save().map_err(save_err)?;
    Ok(n)
}

#[tauri::command]
pub async fn save_settings(ctx: Ctx<'_>, settings: Settings) -> Result<Settings, String> {
    let ctx = ctx.inner().clone();
    validate_settings(&settings)?;
    if !settings.geoip_url.trim().starts_with("http") || !settings.geosite_url.trim().starts_with("http") {
        return Err("Dataset URLs must start with http:// or https://".into());
    }
    {
        let mut d = ctx.data.lock().unwrap();
        d.settings = settings.clone();
    }
    ctx.save().map_err(save_err)?;
    Ok(settings)
}

#[tauri::command]
pub async fn update_datasets(ctx: Ctx<'_>, app: AppHandle) -> Result<DatasetStatus, String> {
    let ctx = ctx.inner().clone();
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

#[tauri::command]
pub async fn connect(ctx: Ctx<'_>, app: AppHandle) -> Result<TunnelStatus, String> {
    let ctx = ctx.inner().clone();
    tunnel::connect(ctx, app).await
}

#[tauri::command]
pub async fn disconnect(ctx: Ctx<'_>, app: AppHandle) -> Result<TunnelStatus, String> {
    let ctx = ctx.inner().clone();
    tunnel::disconnect(ctx, app).await
}

/// Public IP as seen from the internet. Requested by this process, so it follows the same route
/// as any other application (through the tunnel when connected).
#[tauri::command]
pub async fn get_public_ip(ctx: Ctx<'_>) -> Result<String, String> {
    let ctx = ctx.inner().clone();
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

#[tauri::command]
pub async fn get_logs(ctx: Ctx<'_>, route: Option<String>, kind: Option<String>, limit: Option<usize>) -> Result<Vec<LogEntry>, String> {
    Ok(ctx.logs.list(route.as_deref(), kind.as_deref(), limit.unwrap_or(500)))
}

#[tauri::command]
pub async fn clear_logs(ctx: Ctx<'_>, app: AppHandle) -> Result<(), String> {
    ctx.logs.clear();
    let _ = app.emit("logs-changed", ());
    Ok(())
}

/// Runs `sing-box version` on the configured binary so the user can confirm the path works.
#[tauri::command]
pub async fn check_singbox(ctx: Ctx<'_>) -> Result<String, String> {
    let ctx = ctx.inner().clone();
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
