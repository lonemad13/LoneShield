//! Server groups at run time. Each group is a sing-box `selector`; this controller (one task per
//! connected session, only when the configuration has groups) checks the members through the
//! running core and picks the active one:
//!
//! - Failover: the first healthy member in priority order. The active member is left only after
//!   `fail_threshold` failed checks in a row; a higher-priority member is taken back only after
//!   `recover_threshold` good checks in a row.
//! - Automatic: the member with the best Intelligence score for the active profile's scenario,
//!   switching only when another is clearly better (10 points) on two checks in a row, or the
//!   active one fails.
//! - Fixed: never switches; members are still checked so their health shows.
//!
//! Every group waits at least a minute between switches and holds still after six switches in
//! an hour, so a flapping network cannot make it loop. The task ends with the session.

use crate::model::{now_ms, GroupStrategy};
use crate::notify::{self, Kind};
use crate::shim::AppHandle;
use crate::singbox_config::GroupOut;
use crate::tunnel::{clash_get, local_client, LATENCY_URL};
use crate::AppCtx;
use serde::Serialize;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::watch;

const TICK: Duration = Duration::from_secs(5);
const MIN_GAP_MS: u64 = 60_000;
const MAX_SWITCHES_PER_HOUR: usize = 6;
/// Members checked in one round (the automatic group may hold every server).
const MAX_PROBES: usize = 6;
const AUTO_MARGIN: u32 = 10;

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct MemberLive {
    pub tag: String,
    pub server_id: String,
    pub last_ms: Option<u32>,
    pub checked_at: Option<u64>,
    pub ok_streak: u32,
    pub fail_streak: u32,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct GroupLive {
    pub tag: String,
    pub group_id: Option<String>,
    pub name: String,
    pub strategy: GroupStrategy,
    pub members: Vec<MemberLive>,
    /// Member tag selected now.
    pub active: String,
    pub switches: Vec<u64>,
    /// Set while switching is paused (too many switches).
    pub held: Option<String>,
    pub last_round: u64,
    better_rounds: u32,
    rotation: usize,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct GroupEvent {
    pub ts: u64,
    pub group: String,
    pub from: String,
    pub to: String,
    pub reason: String,
    pub ok: bool,
}

#[derive(Default)]
pub struct Groups {
    live: Mutex<Vec<GroupLive>>,
    events: Mutex<VecDeque<GroupEvent>>,
}

impl Groups {
    pub fn clear(&self) {
        self.live.lock().unwrap().clear();
    }

    pub fn snapshot(&self) -> Vec<GroupLive> {
        self.live.lock().unwrap().clone()
    }

    pub fn events(&self) -> Vec<GroupEvent> {
        self.events.lock().unwrap().iter().rev().cloned().collect()
    }

    fn push_event(&self, e: GroupEvent) {
        let mut g = self.events.lock().unwrap();
        g.push_back(e);
        while g.len() > 100 {
            g.pop_front();
        }
    }

    /// The member a group uses now, for the simulator and the dashboard.
    pub fn active_of(&self, tag: &str) -> Option<String> {
        self.live.lock().unwrap().iter().find(|g| g.tag == tag).map(|g| g.active.clone())
    }
}

/// The member to use next, or `None` to stay. Pure, so the rules above are unit-tested.
pub fn decide(g: &GroupLive, fail_threshold: u32, recover_threshold: u32, scores: &dyn Fn(&str) -> Option<u32>) -> Option<(String, String)> {
    let active = g.members.iter().find(|m| m.tag == g.active)?;
    let healthy = |m: &MemberLive| m.last_ms.is_some() && m.fail_streak == 0;
    match g.strategy {
        GroupStrategy::Fixed => None,
        GroupStrategy::Failover => {
            if active.fail_streak >= fail_threshold {
                let next = g.members.iter().find(|m| m.tag != g.active && healthy(m))?;
                return Some((next.tag.clone(), format!("{} failed {} checks in a row", g.active, active.fail_streak)));
            }
            // Back to a higher-priority member that has been healthy long enough.
            let pos = g.members.iter().position(|m| m.tag == g.active)?;
            let higher = g.members[..pos].iter().find(|m| m.ok_streak >= recover_threshold)?;
            Some((higher.tag.clone(), "a higher-priority server is healthy again".into()))
        }
        GroupStrategy::Auto => {
            let failing = active.fail_streak >= fail_threshold;
            let best = g
                .members
                .iter()
                .filter(|m| m.tag != g.active && healthy(m))
                .filter_map(|m| scores(&m.server_id).map(|s| (m, s)))
                .max_by_key(|(_, s)| *s)?;
            if failing {
                return Some((best.0.tag.clone(), format!("{} stopped answering", g.active)));
            }
            let current = scores(&active.server_id).unwrap_or(0);
            (best.1 >= current + AUTO_MARGIN && g.better_rounds + 1 >= 2).then(|| (best.0.tag.clone(), format!("score {} against {current}", best.1)))
        }
    }
}

async fn clash_put(port: u16, secret: &str, path: &str, body: serde_json::Value) -> Result<(), String> {
    let resp = local_client()
        .put(format!("http://127.0.0.1:{port}{path}"))
        .bearer_auth(secret)
        .json(&body)
        .send()
        .await
        .map_err(|_| "Clash API unreachable".to_string())?;
    if resp.status().is_success() {
        Ok(())
    } else {
        Err(format!("Clash API returned HTTP {}", resp.status().as_u16()))
    }
}

fn live_from(out: &GroupOut, trace: &crate::singbox_config::Trace) -> GroupLive {
    GroupLive {
        tag: out.tag.clone(),
        group_id: out.group_id.clone(),
        name: out.name.clone(),
        strategy: out.strategy,
        members: out.members.iter().map(|t| MemberLive { tag: t.clone(), server_id: trace.servers.get(t).cloned().unwrap_or_default(), ..Default::default() }).collect(),
        active: out.default.clone(),
        switches: Vec::new(),
        held: None,
        last_round: 0,
        better_rounds: 0,
        rotation: 0,
    }
}

pub async fn controller(ctx: Arc<AppCtx>, app: AppHandle, port: u16, secret: String, mut stop: watch::Receiver<bool>) {
    let Some(trace) = ctx.tunnel.trace.lock().unwrap().clone() else { return };
    let settings_of = |ctx: &AppCtx, id: &Option<String>| {
        id.as_ref()
            .and_then(|id| ctx.data.lock().unwrap().server_groups.iter().find(|g| &g.id == id).map(|g| (g.check_secs.max(30) as u64, g.fail_threshold.max(1), g.recover_threshold.max(1))))
            .unwrap_or((120, 3, 3))
    };
    {
        let mut live: Vec<GroupLive> = trace.groups.iter().map(|g| live_from(g, &trace)).collect();
        let client = local_client();
        for g in live.iter_mut() {
            if let Ok(v) = clash_get(&client, port, &secret, &format!("/proxies/{}", g.tag)).await {
                if let Some(now) = v.get("now").and_then(|x| x.as_str()) {
                    g.active = now.to_string();
                }
            }
        }
        *ctx.groups.live.lock().unwrap() = live;
    }
    let client = local_client();
    loop {
        tokio::select! {
            changed = stop.changed() => {
                if changed.is_err() || *stop.borrow() {
                    break;
                }
            }
            _ = tokio::time::sleep(TICK) => {}
        }
        if *stop.borrow() || ctx.tunnel.snapshot().state != "connected" {
            break;
        }
        let groups = ctx.groups.snapshot();
        for g in groups {
            let (interval, fail_t, recover_t) = settings_of(&ctx, &g.group_id);
            let now = now_ms();
            if now.saturating_sub(g.last_round) < interval * 1000 {
                continue;
            }
            // Members to check this round: the active one, then in priority order with
            // rotation so a long list is covered over several rounds.
            let mut picks: Vec<String> = vec![g.active.clone()];
            let others: Vec<&MemberLive> = g.members.iter().filter(|m| m.tag != g.active).collect();
            for k in 0..others.len().min(MAX_PROBES - 1) {
                picks.push(others[(g.rotation + k) % others.len()].tag.clone());
            }
            let mut set = tokio::task::JoinSet::new();
            for tag in picks {
                let (client, secret) = (client.clone(), secret.clone());
                set.spawn(async move {
                    let path = format!("/proxies/{tag}/delay?url={LATENCY_URL}&timeout=4000");
                    let ms = clash_get(&client, port, &secret, &path).await.ok().and_then(|v| v.get("delay").and_then(|d| d.as_u64())).map(|d| d as u32);
                    (tag, ms)
                });
            }
            let mut results = Vec::new();
            while let Some(r) = set.join_next().await {
                if let Ok(r) = r {
                    results.push(r);
                }
            }
            // Update the shared state, then decide on a copy.
            let auto_failover = ctx.data.lock().unwrap().settings.auto_failover;
            let decided = {
                let mut all = ctx.groups.live.lock().unwrap();
                let Some(live) = all.iter_mut().find(|x| x.tag == g.tag) else { continue };
                live.last_round = now;
                live.rotation = live.rotation.wrapping_add(MAX_PROBES - 1);
                for (tag, ms) in &results {
                    if let Some(m) = live.members.iter_mut().find(|m| &m.tag == tag) {
                        m.last_ms = *ms;
                        m.checked_at = Some(now);
                        if ms.is_some() {
                            m.ok_streak += 1;
                            m.fail_streak = 0;
                        } else {
                            m.fail_streak += 1;
                            m.ok_streak = 0;
                        }
                        if !m.server_id.is_empty() {
                            ctx.intel.record_round(&m.server_id, crate::intel::Source::Test, 1, ms.map(|v| vec![v]).unwrap_or_default());
                        }
                    }
                }
                live.switches.retain(|t| now.saturating_sub(*t) < 3_600_000);
                let scenario = ctx.scenario();
                let ids: Vec<String> = live.members.iter().map(|m| m.server_id.clone()).collect();
                let scores = ctx.intel.scores(&ids, scenario);
                let score_of = |id: &str| scores.iter().find(|s| s.server_id == id).and_then(|s| s.score);
                let choice = decide(live, fail_t, recover_t, &score_of);
                // Automatic groups need two rounds in a row of a clearly better member.
                if live.strategy == GroupStrategy::Auto {
                    let active_failing = live.members.iter().any(|m| m.tag == live.active && m.fail_streak >= fail_t);
                    if choice.is_some() && !active_failing {
                        live.better_rounds += 1;
                    } else {
                        live.better_rounds = 0;
                    }
                }
                let too_soon = live.switches.last().map(|t| now.saturating_sub(*t) < MIN_GAP_MS).unwrap_or(false);
                if live.switches.len() >= MAX_SWITCHES_PER_HOUR {
                    if choice.is_some() && live.held.is_none() {
                        live.held = Some("Switching paused: the group changed server six times in the last hour".into());
                    }
                    None
                } else {
                    live.held = None;
                    choice.filter(|_| auto_failover && !too_soon).map(|c| (c, live.active.clone(), live.name.clone()))
                }
            };
            let Some(((to, reason), from, name)) = decided else { continue };
            let result = clash_put(port, &secret, &format!("/proxies/{}", g.tag), serde_json::json!({ "name": to })).await;
            // Read back what the core uses now.
            let now_tag = clash_get(&client, port, &secret, &format!("/proxies/{}", g.tag)).await.ok().and_then(|v| v.get("now").and_then(|x| x.as_str()).map(str::to_string));
            let ok = result.is_ok() && now_tag.as_deref() == Some(to.as_str());
            let label = |tag: &str| trace.servers.get(tag).map(|id| ctx.server_name(id)).unwrap_or_else(|| tag.to_string());
            {
                let mut all = ctx.groups.live.lock().unwrap();
                if let Some(live) = all.iter_mut().find(|x| x.tag == g.tag) {
                    if let Some(t) = &now_tag {
                        live.active = t.clone();
                    }
                    if ok {
                        live.switches.push(now_ms());
                        live.better_rounds = 0;
                    }
                }
            }
            let (from_name, to_name) = (label(&from), label(&to));
            ctx.groups.push_event(GroupEvent { ts: now_ms(), group: name.clone(), from: from_name.clone(), to: to_name.clone(), reason: reason.clone(), ok });
            let text = if ok {
                format!("{name}: switched from {from_name} to {to_name} ({reason})")
            } else {
                format!("{name}: could not switch from {from_name} to {to_name}: {}", result.err().unwrap_or_else(|| "the core kept the old server".into()))
            };
            ctx.logs.push(crate::logs::system(text.clone(), if ok { "info" } else { "error" }));
            ctx.timeline.add(crate::timeline::Cat::Server, if ok { crate::timeline::Level::Info } else { crate::timeline::Level::Warning }, text.clone(), Some(name.clone()), None);
            if ok {
                notify::event(&ctx, Kind::ServerChanged, format!("{name}: now {to_name}"), reason);
            }
            let _ = crate::shim::Emitter::emit(&app, "logs-changed", ());
        }
    }
    ctx.groups.clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(strategy: GroupStrategy, members: &[(&str, Option<u32>, u32, u32)], active: &str) -> GroupLive {
        GroupLive {
            tag: "grp-x".into(),
            group_id: Some("x".into()),
            name: "X".into(),
            strategy,
            members: members.iter().map(|(t, ms, ok, fail)| MemberLive { tag: t.to_string(), server_id: t.to_string(), last_ms: *ms, checked_at: Some(1), ok_streak: *ok, fail_streak: *fail }).collect(),
            active: active.into(),
            switches: vec![],
            held: None,
            last_round: 0,
            better_rounds: 0,
            rotation: 0,
        }
    }

    #[test]
    fn failover_waits_for_the_threshold_and_returns_after_recovery() {
        let none = |_: &str| None;
        // Two failures: stay.
        let g = group(GroupStrategy::Failover, &[("a", None, 0, 2), ("b", Some(100), 3, 0)], "a");
        assert_eq!(decide(&g, 3, 3, &none), None);
        // Three: go to the next healthy one.
        let g = group(GroupStrategy::Failover, &[("a", None, 0, 3), ("b", Some(100), 3, 0)], "a");
        assert_eq!(decide(&g, 3, 3, &none).unwrap().0, "b");
        // Primary healthy for two checks: not yet back.
        let g = group(GroupStrategy::Failover, &[("a", Some(90), 2, 0), ("b", Some(100), 9, 0)], "b");
        assert_eq!(decide(&g, 3, 3, &none), None);
        let g = group(GroupStrategy::Failover, &[("a", Some(90), 3, 0), ("b", Some(100), 9, 0)], "b");
        assert_eq!(decide(&g, 3, 3, &none).unwrap().0, "a");
        // Nowhere healthy to go: stay.
        let g = group(GroupStrategy::Failover, &[("a", None, 0, 5), ("b", None, 0, 5)], "a");
        assert_eq!(decide(&g, 3, 3, &none), None);
    }

    #[test]
    fn automatic_needs_a_clear_lasting_gain_and_fixed_never_moves() {
        let scores = |id: &str| Some(if id == "a" { 70 } else { 75 });
        let g = group(GroupStrategy::Auto, &[("a", Some(100), 5, 0), ("b", Some(90), 5, 0)], "a");
        assert_eq!(decide(&g, 3, 3, &scores), None, "5 points is not a clear gain");
        let scores = |id: &str| Some(if id == "a" { 60 } else { 85 });
        let mut g = group(GroupStrategy::Auto, &[("a", Some(100), 5, 0), ("b", Some(90), 5, 0)], "a");
        assert_eq!(decide(&g, 3, 3, &scores), None, "needs a second round");
        g.better_rounds = 1;
        assert_eq!(decide(&g, 3, 3, &scores).unwrap().0, "b");
        let g = group(GroupStrategy::Fixed, &[("a", None, 0, 9), ("b", Some(90), 5, 0)], "a");
        assert_eq!(decide(&g, 3, 3, &scores), None);
    }
}
