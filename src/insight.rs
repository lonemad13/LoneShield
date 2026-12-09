//! The work behind the network insight pages, and its background jobs: which network this PC is
//! on (and the profile chosen for it), a light Internet Reality Check every few minutes, DNS
//! resolver tests, benchmarks and the ISP lookup. Each step records what it found on the network
//! timeline.

use crate::ctx::AppCtx;
use crate::health::{HealthReport, HealthStatus};
use crate::shim::{AppHandle, Emitter};
use crate::timeline::{Cat, Level};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

/// How often the light health check runs.
const HEALTH_EVERY: Duration = Duration::from_secs(10 * 60);
/// Timeline events older than this are dropped.
const TIMELINE_DAYS: u32 = 30;

fn connected(ctx: &AppCtx) -> bool {
    ctx.tunnel.snapshot().state == "connected"
}

fn net_key(ctx: &AppCtx) -> Option<String> {
    ctx.network.lock().unwrap().as_ref().map(|n| n.key.clone())
}

/// The name the user gave the network with `key`.
pub fn network_name(ctx: &AppCtx, key: &str) -> String {
    ctx.data.lock().unwrap().networks.iter().find(|n| n.key == key).map(|n| n.name.clone()).unwrap_or_else(|| "Unknown network".into())
}

/// Reads the current network and, if it changed, remembers it, stamps the timeline and switches
/// to the profile chosen for it.
async fn on_network(ctx: &Arc<AppCtx>, app: &AppHandle) {
    let id = tokio::task::spawn_blocking(crate::netid::current).await.ok().flatten();
    let before = ctx.network.lock().unwrap().clone();
    if before.as_ref().map(|b| &b.key) == id.as_ref().map(|i| &i.key) {
        // Same network: keep the fresher details (link speed, IPv6).
        *ctx.network.lock().unwrap() = id;
        return;
    }
    *ctx.network.lock().unwrap() = id.clone();
    *ctx.timeline.current_net.lock().unwrap() = id.as_ref().map(|i| i.key.clone());
    // The provider found by a lookup belongs to the network it was made on.
    *ctx.isp.lock().unwrap() = None;
    let Some(id) = id else {
        if before.is_some() {
            ctx.timeline.warn(Cat::Network, "This PC lost its network connection");
        }
        return;
    };
    let (profile, new) = {
        let mut d = ctx.data.lock().unwrap();
        crate::netid::remember(&mut d.networks, &id)
    };
    let _ = ctx.save();
    let text = if new {
        format!("Joined a new network: {} ({}, {})", profile.name, id.connection_type(), profile.kind.label())
    } else {
        format!("Joined {} ({})", profile.name, id.connection_type())
    };
    ctx.timeline.add(Cat::Network, Level::Info, text, profile.isp.clone(), Some(format!("adapter {}, gateway {}", id.adapter, id.gateway)));
    // The profile chosen for this network.
    if let Some(pid) = profile.usage_profile.clone() {
        let active = ctx.data.lock().unwrap().active_usage_profile.clone();
        if active.as_deref() != Some(pid.as_str()) {
            match crate::features::activate_profile(ctx, app.clone(), pid, true).await {
                Ok(r) => ctx.timeline.add(Cat::Profile, Level::Info, format!("Switched to profile \"{}\" for {}", r.name, profile.name), None, None),
                Err(e) => ctx.timeline.add(Cat::Profile, Level::Warning, format!("Could not switch to the profile chosen for {}: {e}", profile.name), None, None),
            }
            let _ = app.emit("profiles-changed", ());
        }
    }
    let _ = app.emit("network-changed", ());
}

/// Follows network changes as Windows reports them (no polling).
pub async fn network_watch(ctx: Arc<AppCtx>, app: AppHandle) {
    on_network(&ctx, &app).await;
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<()>();
    crate::netid::watch_changes(move || {
        let _ = tx.send(());
    });
    while rx.recv().await.is_some() {
        // A change arrives as a burst (addresses, routes, the tunnel's own adapter): settle first.
        tokio::time::sleep(Duration::from_secs(4)).await;
        while rx.try_recv().is_ok() {}
        on_network(&ctx, &app).await;
    }
}

/// Runs a Reality Check, keeps it, and records a status change on the timeline.
pub async fn reality_check(ctx: &Arc<AppCtx>, full: bool) -> HealthReport {
    let mut r = crate::health::check(full, connected(ctx)).await;
    r.net = net_key(ctx);
    let previous = ctx.health.last.lock().unwrap().as_ref().map(|p| p.status).or_else(|| ctx.health.points.lock().unwrap().back().map(|p| p.status));
    ctx.health.record(&r);
    let level = match r.status {
        HealthStatus::Offline | HealthStatus::Critical => Level::Error,
        HealthStatus::Unstable | HealthStatus::Degraded => Level::Warning,
        _ => Level::Info,
    };
    if full || previous != Some(r.status) {
        let what = if previous.is_some() && previous != Some(r.status) && !full {
            format!("Internet health changed to {}: {}", r.status.label(), r.diagnosis)
        } else {
            format!("Internet health {}: {}", r.status.label(), r.diagnosis)
        };
        ctx.timeline.add(Cat::Health, level, what, None, Some(r.path.clone()));
    }
    r
}

/// The light check every few minutes, and the timeline's upkeep.
pub async fn health_monitor(ctx: Arc<AppCtx>, app: AppHandle) {
    tokio::time::sleep(Duration::from_secs(45)).await;
    loop {
        ctx.timeline.prune(TIMELINE_DAYS);
        // Not while a connection is being set up: its tests would measure the change itself.
        let state = ctx.tunnel.snapshot().state;
        if state != "starting" && state != "stopping" {
            reality_check(&ctx, false).await;
            let _ = app.emit("health-changed", ());
        }
        ctx.timeline.flush();
        tokio::time::sleep(HEALTH_EVERY).await;
    }
}

/// What a resolver test run did.
pub struct DnsRun {
    pub results: Vec<crate::dnsintel::Health>,
    /// Direct resolvers left untested because a tunnel is up.
    pub skipped: usize,
}

/// Tests every enabled resolver the way LoneShield uses it, keeps the results and notes changes on
/// the timeline. Proxy resolvers are asked through the active server (as the tunnel asks them).
/// Direct ones are asked straight from this PC, which is impossible while a tunnel is up: it
/// keeps DNS from leaving any other way (strict route), so they are then skipped.
pub async fn test_resolvers(ctx: &Arc<AppCtx>) -> DnsRun {
    let (resolvers, settings, server) = {
        let d = ctx.data.lock().unwrap();
        let server = d.active_profile_id.as_ref().and_then(|id| d.profiles.iter().find(|p| &p.id == id).cloned());
        (d.settings.dns_resolvers.iter().filter(|r| r.enabled).cloned().collect::<Vec<crate::dnsintel::Resolver>>(), d.settings.clone(), server)
    };
    let tunnel_up = tokio::task::spawn_blocking(|| crate::netwin::adapter_exists(crate::singbox_config::TUN_NAME)).await.unwrap_or(false);
    let bin = crate::tunnel::find_singbox(ctx, &settings);
    let run = |list: Vec<crate::dnsintel::Resolver>, via: Option<u16>, path: String| async move {
        let mut set = tokio::task::JoinSet::new();
        for r in list {
            let path = path.clone();
            set.spawn(async move {
                let mut h = crate::dnsintel::test(&r, via).await;
                h.path = path;
                h
            });
        }
        let mut out = Vec::new();
        while let Some(Ok(h)) = set.join_next().await {
            out.push(h);
        }
        Ok::<_, String>(out)
    };
    let (proxied, direct): (Vec<_>, Vec<_>) = resolvers.iter().cloned().partition(|r| r.proxy && !r.direct);
    let mut out = Vec::new();
    // Through the active server, in its own short-lived core.
    if !proxied.is_empty() {
        match (&server, &bin) {
            (Some(p), Some(bin)) => {
                let label = format!("through {}", p.name);
                let list = proxied.clone();
                match crate::tunnel::with_test_core(p, bin, &ctx.dirs.runtime, true, move |_, _, inbound| run(list, inbound, label)).await {
                    Ok(v) => out.extend(v),
                    Err(e) => out.extend(proxied.iter().map(|r| crate::dnsintel::Health { id: r.id.clone(), ts: crate::model::now_ms(), error: Some(format!("The server's test core did not start: {e}")), path: "through the server".into(), ..Default::default() })),
                }
            }
            _ if !tunnel_up => out.extend(run(proxied.clone(), None, "direct (no server chosen)".into()).await.unwrap_or_default()),
            _ => {}
        }
    }
    let mut skipped = 0;
    if tunnel_up {
        skipped = direct.len();
    } else if !direct.is_empty() {
        out.extend(run(direct, None, "direct".into()).await.unwrap_or_default());
    }
    let before = ctx.dns_health.lock().unwrap().clone();
    let name = |id: &str| resolvers.iter().find(|r| r.id == id).map(|r| r.name.clone()).unwrap_or_else(|| id.to_string());
    for h in &out {
        let was = before.iter().find(|b| b.id == h.id);
        if !h.reachable() && was.map(|w| w.reachable()).unwrap_or(true) {
            ctx.timeline.add(Cat::Dns, Level::Warning, format!("DNS resolver {} does not answer", name(&h.id)), None, h.error.clone());
        } else if h.reachable() && was.map(|w| !w.reachable()).unwrap_or(false) {
            ctx.timeline.add(Cat::Dns, Level::Info, format!("DNS resolver {} answers again", name(&h.id)), None, None);
        }
        if h.filtered && !was.map(|w| w.filtered).unwrap_or(false) {
            ctx.timeline.add(Cat::Dns, Level::Warning, format!("DNS resolver {} answers blocked sites with the filter's address", name(&h.id)), None, None);
        }
    }
    let ok = out.iter().filter(|h| h.reachable()).count();
    if !out.is_empty() {
        ctx.timeline.add(Cat::Dns, Level::Info, format!("Tested {} DNS resolvers: {ok} answered", out.len()), None, None);
    }
    // Results of resolvers that were removed are dropped.
    let known: Vec<String> = ctx.data.lock().unwrap().settings.dns_resolvers.iter().map(|r| r.id.clone()).collect();
    {
        let mut g = ctx.dns_health.lock().unwrap();
        g.retain(|x| !out.iter().any(|h| h.id == x.id));
        g.extend(out.iter().cloned());
        g.retain(|x| known.contains(&x.id));
        if let Ok(b) = serde_json::to_vec(&*g) {
            let _ = std::fs::write(ctx.dirs.app_data.join("dnshealth.json"), b);
        }
    }
    DnsRun { results: out, skipped }
}

/// Benchmarks a server (`None`: the plain connection) and keeps the result.
pub async fn benchmark(ctx: &Arc<AppCtx>, server: Option<String>, plan: crate::bench::Plan, cancel: Arc<AtomicBool>) -> crate::bench::Result_ {
    let (profile, settings) = {
        let d = ctx.data.lock().unwrap();
        (server.as_ref().and_then(|id| d.profiles.iter().find(|p| &p.id == id).cloned()), d.settings.clone())
    };
    let bin = crate::tunnel::find_singbox(ctx, &settings);
    let mut r = crate::bench::run(profile.as_ref(), bin.as_deref(), &ctx.dirs.runtime, &plan, cancel).await;
    r.net = net_key(ctx);
    let mbps = |b: Option<u64>| b.map(|x| format!("{:.1} Mbit/s", x as f64 * 8.0 / 1e6)).unwrap_or_else(|| "—".into());
    let (level, text) = match &r.error {
        Some(e) => (Level::Warning, format!("Benchmark of {} failed: {e}", r.server_name)),
        None => (
            Level::Info,
            format!(
                "{} of {}: latency {}, download {}{}",
                plan.mode.label(),
                r.server_name,
                r.latency_ms.map(|l| format!("{l} ms")).unwrap_or_else(|| "—".into()),
                mbps(r.sustained_down.or(r.initial_down)),
                if r.cancelled { " (stopped early)" } else { "" }
            ),
        ),
    };
    ctx.timeline.add(Cat::Benchmark, level, text, Some(r.server_name.clone()), None);
    ctx.bench.add(r.clone());
    r
}

/// Looks up the public IP's provider, only while disconnected (connected, it would show the
/// server's), and remembers the provider for the current network.
pub async fn lookup_isp(ctx: &Arc<AppCtx>) -> Result<crate::netid::IspInfo, String> {
    if ctx.tunnel.snapshot().state != "disconnected" && ctx.tunnel.snapshot().state != "error" {
        return Err("Disconnect first: while connected, the lookup would see your server, not your provider".into());
    }
    let info = crate::netid::lookup_isp(&ctx.http).await?;
    *ctx.isp.lock().unwrap() = Some(info.clone());
    if let Some(key) = net_key(ctx) {
        let name = {
            let mut d = ctx.data.lock().unwrap();
            d.networks.iter_mut().find(|n| n.key == key).map(|n| {
                n.isp = Some(info.org.clone());
                n.asn = info.asn.clone();
                n.isp_from_lookup = true;
                n.name.clone()
            })
        };
        let _ = ctx.save();
        if let Some(name) = name {
            ctx.timeline.add(Cat::Network, Level::Info, format!("Provider of {name}: {}", info.org), info.asn.clone(), None);
        }
    }
    Ok(info)
}

/// Changes the user's choices for a known network.
pub fn update_network(ctx: &AppCtx, key: &str, change: impl FnOnce(&mut crate::netid::NetworkProfile)) -> Result<(), String> {
    {
        let mut d = ctx.data.lock().unwrap();
        let n = d.networks.iter_mut().find(|n| n.key == key).ok_or("This network is no longer known")?;
        change(n);
    }
    ctx.save()
}

pub fn forget_network(ctx: &AppCtx, key: &str) -> Result<(), String> {
    ctx.data.lock().unwrap().networks.retain(|n| n.key != key);
    ctx.save()
}
