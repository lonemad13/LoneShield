//! LoneShield Intelligence: measurements per server, a quality score that depends on the usage
//! scenario, recommendations and insights.
//!
//! Every number here comes from a real measurement:
//! - probe rounds: requests through the server (a relay test, or the live tunnel's own probe),
//!   giving latency, jitter and loss (the share of requests that got no answer);
//! - speed tests: a real download and upload through the server, run only when asked;
//! - observed speeds: the peak download speed the live tunnel carried, once a minute;
//! - session events: connects, failed starts and unexpected drops.
//!
//! A server without enough recent data gets no score. Nothing is estimated or filled in.

use crate::model::{now_ms, ProfileKind};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Mutex;

const FILE: &str = "intelligence.json";
const KEEP_MS: u64 = 7 * 24 * 3600 * 1000;
const MAX_ROUNDS: usize = 600;
const MAX_SPEEDS: usize = 300;
const MAX_EVENTS: usize = 300;
/// Data older than this does not count toward a score.
pub const FRESH_MS: u64 = 6 * 3600 * 1000;
const HOUR: u64 = 3600 * 1000;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// A relay test (Servers page, Intelligence analysis, Diagnostics).
    Test,
    /// The running tunnel's own latency probe.
    Live,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ProbeRound {
    pub ts: u64,
    pub source: Source,
    pub attempts: u32,
    /// Latency of each answered request, in milliseconds.
    pub latencies: Vec<u32>,
}

impl ProbeRound {
    pub fn failures(&self) -> u32 {
        self.attempts.saturating_sub(self.latencies.len() as u32)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SpeedSample {
    pub ts: u64,
    pub source: Source,
    /// Bytes per second.
    pub down: Option<u64>,
    pub up: Option<u64>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    Connected,
    FailedStart,
    Dropped,
    Disconnected,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SessionEvent {
    pub ts: u64,
    pub kind: EventKind,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct ServerRecord {
    pub rounds: VecDeque<ProbeRound>,
    pub speeds: VecDeque<SpeedSample>,
    pub events: VecDeque<SessionEvent>,
}

#[derive(Serialize, Deserialize, Default)]
struct FileBody {
    servers: HashMap<String, ServerRecord>,
}

pub struct Intel {
    path: PathBuf,
    servers: Mutex<HashMap<String, ServerRecord>>,
}

/// The scenario a score is computed for.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Scenario {
    Browsing,
    Gaming,
    Downloading,
    Development,
    Privacy,
}

impl Scenario {
    pub const ALL: [Scenario; 5] = [Scenario::Browsing, Scenario::Gaming, Scenario::Downloading, Scenario::Development, Scenario::Privacy];

    pub fn for_profile(kind: ProfileKind) -> Scenario {
        match kind {
            ProfileKind::Gaming => Scenario::Gaming,
            ProfileKind::Development => Scenario::Development,
            ProfileKind::Privacy => Scenario::Privacy,
            ProfileKind::General | ProfileKind::Custom => Scenario::Browsing,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Scenario::Browsing => "Browsing",
            Scenario::Gaming => "Gaming",
            Scenario::Downloading => "Downloading",
            Scenario::Development => "Development",
            Scenario::Privacy => "Privacy",
        }
    }

    /// What matters, in plain words, for the UI.
    pub fn focus(self) -> &'static str {
        match self {
            Scenario::Browsing => "overall responsiveness and reliability",
            Scenario::Gaming => "steady latency, low jitter and no loss",
            Scenario::Downloading => "download speed and stability",
            Scenario::Development => "reliable access with few failed requests",
            Scenario::Privacy => "a connection that stays up",
        }
    }

    /// Weights of latency, jitter, loss, reliability and download speed.
    fn weights(self) -> [f32; 5] {
        match self {
            Scenario::Browsing => [0.35, 0.10, 0.25, 0.20, 0.10],
            Scenario::Gaming => [0.25, 0.30, 0.30, 0.15, 0.00],
            Scenario::Downloading => [0.10, 0.05, 0.20, 0.20, 0.45],
            Scenario::Development => [0.15, 0.05, 0.30, 0.40, 0.10],
            Scenario::Privacy => [0.20, 0.05, 0.30, 0.45, 0.00],
        }
    }
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Confidence {
    Low,
    Medium,
    High,
}

/// Measured figures of one server over the fresh window. `None` means not measured.
#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Metrics {
    pub samples: u32,
    pub attempts: u32,
    pub median_ms: Option<u32>,
    pub jitter_ms: Option<u32>,
    /// 0.0–1.0: requests that got no answer.
    pub loss: Option<f32>,
    /// 0.0–1.0: sessions in the last 7 days that did not fail to start or drop.
    pub reliability: Option<f32>,
    pub sessions: u32,
    pub drops: u32,
    /// Best measured download, bytes/s (speed test) and peak observed while connected.
    pub download: Option<u64>,
    pub upload: Option<u64>,
    pub observed_down: Option<u64>,
    pub last_measured: Option<u64>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Score {
    pub server_id: String,
    pub metrics: Metrics,
    /// 0–100, or `None` without enough fresh data.
    pub score: Option<u32>,
    pub confidence: Confidence,
    /// Why the score is what it is, from the measurements.
    pub notes: Vec<String>,
}

fn median(v: &mut [u32]) -> Option<u32> {
    if v.is_empty() {
        return None;
    }
    v.sort_unstable();
    let n = v.len();
    Some(if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2 })
}

/// Mean absolute difference between consecutive latencies, in time order.
fn jitter(ordered: &[u32]) -> Option<u32> {
    if ordered.len() < 3 {
        return None;
    }
    let sum: u64 = ordered.windows(2).map(|w| (w[0] as i64 - w[1] as i64).unsigned_abs()).sum();
    Some((sum / (ordered.len() as u64 - 1)) as u32)
}

pub fn metrics(rec: &ServerRecord, now: u64) -> Metrics {
    let fresh: Vec<&ProbeRound> = rec.rounds.iter().filter(|r| now.saturating_sub(r.ts) <= FRESH_MS).collect();
    let mut all: Vec<u32> = fresh.iter().flat_map(|r| r.latencies.iter().copied()).collect();
    let ordered = all.clone();
    let attempts: u32 = fresh.iter().map(|r| r.attempts).sum();
    let answered = all.len() as u32;
    let week: Vec<&SessionEvent> = rec.events.iter().filter(|e| now.saturating_sub(e.ts) <= KEEP_MS).collect();
    let sessions = week.iter().filter(|e| matches!(e.kind, EventKind::Connected | EventKind::FailedStart)).count() as u32;
    let bad = week.iter().filter(|e| matches!(e.kind, EventKind::FailedStart | EventKind::Dropped)).count() as u32;
    let drops = week.iter().filter(|e| e.kind == EventKind::Dropped).count() as u32;
    let tests: Vec<&SpeedSample> = rec.speeds.iter().filter(|s| s.source == Source::Test && now.saturating_sub(s.ts) <= 24 * HOUR).collect();
    Metrics {
        samples: answered,
        attempts,
        median_ms: median(&mut all),
        jitter_ms: jitter(&ordered),
        loss: (attempts > 0).then(|| (attempts - answered) as f32 / attempts as f32),
        reliability: (sessions > 0).then(|| (1.0 - bad as f32 / sessions as f32).clamp(0.0, 1.0)),
        sessions,
        drops,
        download: tests.iter().filter_map(|s| s.down).max(),
        upload: tests.iter().filter_map(|s| s.up).max(),
        observed_down: rec
            .speeds
            .iter()
            .filter(|s| s.source == Source::Live && now.saturating_sub(s.ts) <= 24 * HOUR)
            .filter_map(|s| s.down)
            .max(),
        last_measured: rec.rounds.back().map(|r| r.ts).into_iter().chain(rec.speeds.back().map(|s| s.ts)).max(),
    }
}

/// Score of one server for a scenario. Components are 0–1; components without data are left
/// out and the remaining weights are scaled up, and the confidence says how much was measured.
pub fn score(server_id: &str, rec: &ServerRecord, scenario: Scenario, now: u64) -> Score {
    let m = metrics(rec, now);
    let mut notes = Vec::new();
    if m.attempts < 3 || m.samples == 0 {
        if m.attempts > 0 && m.samples == 0 {
            notes.push(format!("No answer to the last {} requests", m.attempts));
            return Score { server_id: server_id.into(), score: Some(0), confidence: Confidence::Low, metrics: m, notes };
        }
        notes.push("Not enough recent measurements".into());
        return Score { server_id: server_id.into(), score: None, confidence: Confidence::Low, metrics: m, notes };
    }
    let w = scenario.weights();
    let lat = m.median_ms.map(|ms| (1.0 - (ms as f32 - 60.0) / 740.0).clamp(0.0, 1.0));
    let jit = m.jitter_ms.map(|j| (1.0 - j as f32 / 120.0).clamp(0.0, 1.0));
    let loss = m.loss.map(|l| (1.0 - l * 4.0).clamp(0.0, 1.0));
    let rel = m.reliability;
    // 50 Mbit/s or more is full marks; log scale so 5 Mbit/s is still half.
    let dl = m.download.map(|b| {
        let mbps = (b as f32 * 8.0 / 1e6).max(0.01);
        ((mbps.ln() - 0.5f32.ln()) / (50f32.ln() - 0.5f32.ln())).clamp(0.0, 1.0)
    });
    let parts = [lat, jit, loss, rel, dl];
    let (mut sum, mut weight) = (0.0f32, 0.0f32);
    for (part, wt) in parts.iter().zip(w) {
        if let Some(v) = part {
            sum += v * wt;
            weight += wt;
        }
    }
    let value = if weight > 0.0 { (sum / weight * 100.0).round() as u32 } else { 0 };

    if let (Some(l), Some(j)) = (m.median_ms, m.jitter_ms) {
        if j * 3 > l && j > 40 {
            notes.push(format!("Latency swings a lot ({j} ms jitter on {l} ms)"));
        }
    }
    if let Some(loss) = m.loss.filter(|l| *l >= 0.1) {
        notes.push(format!("{:.0}% of test requests got no answer", loss * 100.0));
    }
    if m.drops > 0 {
        notes.push(format!("Dropped {} time{} in the last 7 days", m.drops, if m.drops == 1 { "" } else { "s" }));
    }
    if w[4] > 0.2 && dl.is_none() {
        notes.push("No speed test yet: run one to rank it for downloads".into());
    }
    let confidence = if m.attempts >= 15 && m.sessions > 0 {
        Confidence::High
    } else if m.attempts >= 5 {
        Confidence::Medium
    } else {
        Confidence::Low
    };
    Score { server_id: server_id.into(), metrics: m, score: Some(value), confidence, notes }
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Insight {
    /// "warning" | "info" | "good"
    pub tone: &'static str,
    pub text: String,
    /// The measurements behind it.
    pub evidence: String,
}

/// A point in the history chart: one hour of one server.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct HourPoint {
    pub hour_start: u64,
    pub median_ms: Option<u32>,
    pub loss: Option<f32>,
    pub attempts: u32,
}

impl Intel {
    pub fn load(dir: &std::path::Path) -> Intel {
        let path = dir.join(FILE);
        let servers = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<FileBody>(&b).ok())
            .map(|f| f.servers)
            .unwrap_or_default();
        Intel { path, servers: Mutex::new(servers) }
    }

    /// In-memory only, for tests and screenshots.
    pub fn empty() -> Intel {
        Intel { path: PathBuf::new(), servers: Mutex::new(HashMap::new()) }
    }

    pub fn save(&self) {
        if self.path.as_os_str().is_empty() {
            return;
        }
        let body = {
            let g = self.servers.lock().unwrap();
            serde_json::to_vec(&FileBody { servers: g.clone() })
        };
        if let Ok(body) = body {
            let tmp = self.path.with_extension("tmp");
            if std::fs::write(&tmp, body).is_ok() {
                let _ = std::fs::rename(&tmp, &self.path);
            }
        }
    }

    fn with<R>(&self, id: &str, f: impl FnOnce(&mut ServerRecord) -> R) -> R {
        let mut g = self.servers.lock().unwrap();
        let rec = g.entry(id.to_string()).or_default();
        let r = f(rec);
        let now = now_ms();
        rec.rounds.retain(|x| now.saturating_sub(x.ts) <= KEEP_MS);
        rec.speeds.retain(|x| now.saturating_sub(x.ts) <= KEEP_MS);
        rec.events.retain(|x| now.saturating_sub(x.ts) <= KEEP_MS);
        while rec.rounds.len() > MAX_ROUNDS {
            rec.rounds.pop_front();
        }
        while rec.speeds.len() > MAX_SPEEDS {
            rec.speeds.pop_front();
        }
        while rec.events.len() > MAX_EVENTS {
            rec.events.pop_front();
        }
        r
    }

    pub fn record_round(&self, id: &str, source: Source, attempts: u32, latencies: Vec<u32>) {
        if attempts == 0 {
            return;
        }
        self.with(id, |r| r.rounds.push_back(ProbeRound { ts: now_ms(), source, attempts, latencies }));
    }

    pub fn record_speed(&self, id: &str, source: Source, down: Option<u64>, up: Option<u64>) {
        if down.is_none() && up.is_none() {
            return;
        }
        self.with(id, |r| r.speeds.push_back(SpeedSample { ts: now_ms(), source, down, up }));
    }

    pub fn record_event(&self, id: &str, kind: EventKind) {
        self.with(id, |r| r.events.push_back(SessionEvent { ts: now_ms(), kind }));
        self.save();
    }

    pub fn record(&self, id: &str) -> ServerRecord {
        self.servers.lock().unwrap().get(id).cloned().unwrap_or_default()
    }

    /// Removes servers that no longer exist.
    pub fn prune(&self, known: &[String]) {
        self.servers.lock().unwrap().retain(|id, _| known.contains(id));
    }

    pub fn scores(&self, ids: &[String], scenario: Scenario) -> Vec<Score> {
        let now = now_ms();
        let g = self.servers.lock().unwrap();
        let empty = ServerRecord::default();
        let mut out: Vec<Score> = ids.iter().map(|id| score(id, g.get(id).unwrap_or(&empty), scenario, now)).collect();
        out.sort_by(|a, b| b.score.cmp(&a.score).then(b.confidence.cmp(&a.confidence)));
        out
    }

    /// The best server with fresh data and at least medium confidence.
    pub fn recommend(&self, ids: &[String], scenario: Scenario) -> Option<Score> {
        self.scores(ids, scenario)
            .into_iter()
            .find(|s| s.score.is_some() && s.confidence >= Confidence::Medium && s.score.unwrap_or(0) > 0)
    }

    /// Hourly median latency and loss of one server over the last `hours`.
    pub fn history(&self, id: &str, hours: u64) -> Vec<HourPoint> {
        let rec = self.record(id);
        let now = now_ms();
        let start = (now / HOUR - hours + 1) * HOUR;
        (0..hours)
            .map(|i| {
                let from = start + i * HOUR;
                let rounds: Vec<&ProbeRound> = rec.rounds.iter().filter(|r| r.ts >= from && r.ts < from + HOUR).collect();
                let mut lat: Vec<u32> = rounds.iter().flat_map(|r| r.latencies.iter().copied()).collect();
                let attempts: u32 = rounds.iter().map(|r| r.attempts).sum();
                HourPoint {
                    hour_start: from,
                    median_ms: median(&mut lat),
                    loss: (attempts > 0).then(|| rounds.iter().map(|r| r.failures()).sum::<u32>() as f32 / attempts as f32),
                    attempts,
                }
            })
            .collect()
    }

    /// Consecutive failed live probes of a server, newest first.
    pub fn live_failure_streak(&self, id: &str) -> u32 {
        let rec = self.record(id);
        rec.rounds.iter().rev().filter(|r| r.source == Source::Live).take_while(|r| r.latencies.is_empty()).count() as u32
    }

    /// Observations backed by the measurements. `active` is the server in use (connected or
    /// selected), `previous` the one used before it.
    pub fn insights(&self, ids: &[String], active: Option<&str>, previous: Option<&str>, scenario: Scenario, names: &dyn Fn(&str) -> String) -> Vec<Insight> {
        let now = now_ms();
        let mut out = Vec::new();
        let Some(active) = active else {
            return out;
        };
        let rec = self.record(active);
        let name = names(active);

        // 1. Recent trend of the live probe: last 30 minutes against the 2 hours before.
        let live: Vec<&ProbeRound> = rec.rounds.iter().filter(|r| r.source == Source::Live).collect();
        let recent: Vec<&&ProbeRound> = live.iter().filter(|r| now.saturating_sub(r.ts) <= HOUR / 2).collect();
        let before: Vec<&&ProbeRound> = live.iter().filter(|r| (HOUR / 2..=HOUR * 5 / 2).contains(&now.saturating_sub(r.ts))).collect();
        let stats = |rounds: &[&&ProbeRound]| {
            let mut lat: Vec<u32> = rounds.iter().flat_map(|r| r.latencies.iter().copied()).collect();
            let attempts: u32 = rounds.iter().map(|r| r.attempts).sum();
            let failed: u32 = rounds.iter().map(|r| r.failures()).sum();
            (median(&mut lat), attempts, failed)
        };
        let (r_med, r_att, r_fail) = stats(&recent);
        let (b_med, b_att, _) = stats(&before);
        if r_att >= 4 && b_att >= 4 {
            if let (Some(r), Some(b)) = (r_med, b_med) {
                if r >= b + 40 && r * 10 >= b * 13 {
                    out.push(Insight {
                        tone: "warning",
                        text: format!("{name} has become slower over the last 30 minutes."),
                        evidence: format!("Median latency {r} ms now, {b} ms in the two hours before ({r_att} and {b_att} probes)."),
                    });
                }
            }
        }
        if r_att >= 4 && r_fail * 5 >= r_att {
            out.push(Insight {
                tone: "warning",
                text: format!("{name} has become less stable over the last 30 minutes."),
                evidence: format!("{r_fail} of {r_att} probes through it got no answer."),
            });
        }

        // 2. Interruptions today.
        let midnight = chrono::Local::now()
            .date_naive()
            .and_hms_opt(0, 0, 0)
            .and_then(|t| t.and_local_timezone(chrono::Local).single())
            .map(|t| t.timestamp_millis() as u64)
            .unwrap_or(now - 24 * HOUR);
        let drops_today: usize = {
            let g = self.servers.lock().unwrap();
            g.values().flat_map(|r| r.events.iter()).filter(|e| e.kind == EventKind::Dropped && e.ts >= midnight).count()
        };
        if drops_today >= 2 {
            out.push(Insight {
                tone: "warning",
                text: "Your connection has been interrupted repeatedly today.".into(),
                evidence: format!("{drops_today} unexpected drops since midnight."),
            });
        }

        // 3. A better server for this scenario.
        let scores = self.scores(ids, scenario);
        let mine = scores.iter().find(|s| s.server_id == active);
        if let Some(best) = scores.iter().find(|s| s.score.is_some() && s.confidence >= Confidence::Medium) {
            if best.server_id != active {
                let best_v = best.score.unwrap_or(0);
                match mine.and_then(|m| m.score) {
                    Some(v) if best_v >= v + 10 => out.push(Insight {
                        tone: "info",
                        text: format!("{} currently offers better {} quality.", names(&best.server_id), scenario.label().to_lowercase()),
                        evidence: format!("Score {best_v} against {v} for {name}, from measurements in the last 6 hours."),
                    }),
                    None if mine.map(|m| m.metrics.attempts).unwrap_or(0) > 0 && mine.map(|m| m.metrics.samples).unwrap_or(0) == 0 => out.push(Insight {
                        tone: "warning",
                        text: format!("{name} is not answering; {} is.", names(&best.server_id)),
                        evidence: format!("{} scored {best_v}.", names(&best.server_id)),
                    }),
                    _ => {}
                }
            }
        }

        // 4. Compared with the previous server.
        if let Some(prev) = previous.filter(|p| *p != active) {
            let p = scores.iter().find(|s| s.server_id == prev).and_then(|s| s.score.map(|v| (v, s.confidence)));
            let m = mine.and_then(|s| s.score.map(|v| (v, s.confidence)));
            if let (Some((pv, pc)), Some((mv, mc))) = (p, m) {
                if pc >= Confidence::Medium && mc >= Confidence::Medium && mv >= pv + 8 {
                    out.push(Insight {
                        tone: "good",
                        text: format!("{name} is performing better for {} than {}.", scenario.label().to_lowercase(), names(prev)),
                        evidence: format!("Score {mv} against {pv}."),
                    });
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(rounds: &[(u32, &[u32])]) -> ServerRecord {
        let now = now_ms();
        let mut r = ServerRecord::default();
        for (i, (attempts, lat)) in rounds.iter().enumerate() {
            r.rounds.push_back(ProbeRound { ts: now - 1000 * (rounds.len() - i) as u64, source: Source::Test, attempts: *attempts, latencies: lat.to_vec() });
        }
        r
    }

    #[test]
    fn stable_server_beats_fast_but_unstable_one_for_gaming() {
        let fast_unstable = rec(&[(5, &[40, 220, 35, 260]), (5, &[45, 300, 50])]);
        let steady = rec(&[(5, &[110, 115, 112, 118, 111]), (5, &[113, 116, 110, 114, 112])]);
        let now = now_ms();
        let a = score("a", &fast_unstable, Scenario::Gaming, now);
        let b = score("b", &steady, Scenario::Gaming, now);
        assert!(a.metrics.median_ms.unwrap() < b.metrics.median_ms.unwrap(), "the unstable one is faster on median");
        assert!(b.score.unwrap() > a.score.unwrap(), "steady {:?} must beat unstable {:?}", b.score, a.score);
    }

    #[test]
    fn no_score_without_data_and_zero_when_nothing_answers() {
        let now = now_ms();
        assert_eq!(score("x", &ServerRecord::default(), Scenario::Browsing, now).score, None);
        let dead = rec(&[(5, &[])]);
        assert_eq!(score("x", &dead, Scenario::Browsing, now).score, Some(0));
    }

    #[test]
    fn stale_measurements_do_not_count() {
        let mut r = rec(&[(5, &[100, 100, 100, 100, 100])]);
        r.rounds[0].ts = now_ms() - FRESH_MS - 1000;
        assert_eq!(score("x", &r, Scenario::Browsing, now_ms()).score, None);
    }

    #[test]
    fn insights_need_evidence() {
        let intel = Intel::empty();
        let ids = vec!["a".to_string(), "b".to_string()];
        let names = |id: &str| id.to_uppercase();
        assert!(intel.insights(&ids, Some("a"), None, Scenario::Browsing, &names).is_empty());
        intel.record_round("a", Source::Test, 5, vec![400, 420, 410, 405, 415]);
        intel.record_round("b", Source::Test, 5, vec![90, 95, 92, 91, 93]);
        let found = intel.insights(&ids, Some("a"), None, Scenario::Browsing, &names);
        assert!(found.iter().any(|i| i.text.contains("B currently offers better")), "{found:?}");
    }
}
