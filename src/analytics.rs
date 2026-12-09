//! Per-app traffic analytics, from what the tunnel monitor already measures each second (bytes
//! per connection, attributed to a program by sing-box). Nothing extra is polled or sent.
//!
//! Storage is bounded: the last 60 minutes per minute (memory only), the last 7 days per hour and
//! `retention_days` per day (on disk, written at most every five minutes and when the session
//! ends). Only program names and byte counts are kept, never destinations.

use crate::model::{now_ms, AnalyticsSettings};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Mutex;

const FILE: &str = "analytics.json";
const HOUR: u64 = 3_600_000;
const MINUTE: u64 = 60_000;
const KEEP_HOURS: u64 = 7 * 24;
const SAVE_EVERY_MS: u64 = 5 * MINUTE;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Counters {
    pub up_direct: u64,
    pub down_direct: u64,
    pub up_proxy: u64,
    pub down_proxy: u64,
    /// Highest one-second rates seen, bytes/s.
    pub peak_down: u64,
    pub peak_up: u64,
    /// Seconds with traffic, for average rates.
    pub active_secs: u32,
}

impl Counters {
    pub fn up(&self) -> u64 {
        self.up_direct + self.up_proxy
    }
    pub fn down(&self) -> u64 {
        self.down_direct + self.down_proxy
    }
    pub fn total(&self) -> u64 {
        self.up() + self.down()
    }
    fn add(&mut self, o: &Counters) {
        self.up_direct += o.up_direct;
        self.down_direct += o.down_direct;
        self.up_proxy += o.up_proxy;
        self.down_proxy += o.down_proxy;
        self.peak_down = self.peak_down.max(o.peak_down);
        self.peak_up = self.peak_up.max(o.peak_up);
        self.active_secs += o.active_secs;
    }
}

/// One second of one program: bytes up/down, split by route.
#[derive(Clone, Copy, Debug, Default)]
pub struct Tick {
    pub up_direct: u64,
    pub down_direct: u64,
    pub up_proxy: u64,
    pub down_proxy: u64,
}

type Buckets = BTreeMap<u64, HashMap<String, Counters>>;

#[derive(Serialize, Deserialize, Default)]
struct Body {
    hours: Buckets,
    /// Key: local midnight in ms.
    days: Buckets,
}

#[derive(Default)]
struct Inner {
    minutes: VecDeque<(u64, HashMap<String, Counters>)>,
    hours: Buckets,
    days: Buckets,
    dirty: bool,
    saved_at: u64,
    /// Alerts already sent: (kind, app, day or hour).
    alerted: HashMap<(String, String), u64>,
    /// Last 30 seconds of download per app, for spike detection.
    recent: HashMap<String, VecDeque<u64>>,
}

pub struct Analytics {
    path: PathBuf,
    inner: Mutex<Inner>,
}

pub fn local_midnight(ms: u64) -> u64 {
    use chrono::TimeZone;
    chrono::Local
        .timestamp_millis_opt(ms as i64)
        .single()
        .and_then(|t| t.date_naive().and_hms_opt(0, 0, 0))
        .and_then(|t| t.and_local_timezone(chrono::Local).earliest())
        .map(|t| t.timestamp_millis() as u64)
        .unwrap_or(ms - ms % (24 * HOUR))
}

/// A usage alert to send.
#[derive(Debug, Clone, PartialEq)]
pub struct Alert {
    pub title: String,
    pub body: String,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct AppTotal {
    pub app: String,
    pub c: Counters,
}

impl Analytics {
    pub fn load(dir: &std::path::Path) -> Analytics {
        let path = dir.join(FILE);
        let body: Body = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Analytics { path, inner: Mutex::new(Inner { hours: body.hours, days: body.days, saved_at: now_ms(), ..Default::default() }) }
    }

    pub fn empty() -> Analytics {
        Analytics { path: PathBuf::new(), inner: Mutex::new(Inner::default()) }
    }

    /// Adds one second of traffic. Returns alerts to send (rarely non-empty).
    pub fn add_second(&self, per_app: &HashMap<String, Tick>, settings: &AnalyticsSettings, now: u64) -> Vec<Alert> {
        if !settings.enabled || per_app.is_empty() {
            return Vec::new();
        }
        let mut g = self.inner.lock().unwrap();
        let minute = now - now % MINUTE;
        let hour = now - now % HOUR;
        let day = local_midnight(now);
        if g.minutes.back().map(|(m, _)| *m != minute).unwrap_or(true) {
            g.minutes.push_back((minute, HashMap::new()));
            while g.minutes.len() > 60 {
                g.minutes.pop_front();
            }
        }
        for (app, t) in per_app {
            if t.up_direct + t.down_direct + t.up_proxy + t.down_proxy == 0 {
                continue;
            }
            let c = Counters {
                up_direct: t.up_direct,
                down_direct: t.down_direct,
                up_proxy: t.up_proxy,
                down_proxy: t.down_proxy,
                peak_down: t.down_direct + t.down_proxy,
                peak_up: t.up_direct + t.up_proxy,
                active_secs: 1,
            };
            if let Some((_, m)) = g.minutes.back_mut() {
                m.entry(app.clone()).or_default().add(&c);
            }
            g.hours.entry(hour).or_default().entry(app.clone()).or_default().add(&c);
            g.days.entry(day).or_default().entry(app.clone()).or_default().add(&c);
        }
        g.dirty = true;
        // Bounded history.
        let oldest_hour = hour.saturating_sub(KEEP_HOURS * HOUR);
        while g.hours.keys().next().map(|k| *k < oldest_hour).unwrap_or(false) {
            let k = *g.hours.keys().next().unwrap();
            g.hours.remove(&k);
        }
        let oldest_day = day.saturating_sub(settings.retention_days.max(1) as u64 * 24 * HOUR);
        while g.days.keys().next().map(|k| *k < oldest_day).unwrap_or(false) {
            let k = *g.days.keys().next().unwrap();
            g.days.remove(&k);
        }
        self.alerts(&mut g, per_app, settings, now, day)
    }

    fn alerts(&self, g: &mut Inner, per_app: &HashMap<String, Tick>, s: &AnalyticsSettings, now: u64, day: u64) -> Vec<Alert> {
        let mut out = Vec::new();
        let mb = |b: u64| b as f64 / 1_048_576.0;
        let today = g.days.get(&day).cloned().unwrap_or_default();
        if s.app_daily_mb > 0 {
            for (app, c) in &today {
                let key = ("app".to_string(), app.clone());
                if mb(c.total()) >= s.app_daily_mb as f64 && g.alerted.get(&key) != Some(&day) {
                    g.alerted.insert(key, day);
                    out.push(Alert { title: format!("{app} used {:.0} MB today", mb(c.total())), body: format!("Your alert is set at {} MB per program per day.", s.app_daily_mb) });
                }
            }
        }
        if s.total_daily_mb > 0 {
            let total: u64 = today.values().map(|c| c.total()).sum();
            let key = ("total".to_string(), String::new());
            if mb(total) >= s.total_daily_mb as f64 && g.alerted.get(&key) != Some(&day) {
                g.alerted.insert(key, day);
                out.push(Alert { title: format!("{:.0} MB used today", mb(total)), body: format!("Your daily alert is set at {} MB.", s.total_daily_mb) });
            }
        }
        if s.spike_alerts {
            // Typical rate: the app's average over the last 7 days of hours in which it was active.
            for (app, t) in per_app {
                let q = g.recent.entry(app.clone()).or_default();
                q.push_back(t.down_direct + t.down_proxy);
                while q.len() > 30 {
                    q.pop_front();
                }
            }
            g.recent.retain(|app, _| per_app.contains_key(app));
            let hour = now - now % HOUR;
            let spikes: Vec<(String, u64)> = g
                .recent
                .iter()
                .filter(|(_, q)| q.len() == 30)
                .map(|(app, q)| (app.clone(), q.iter().sum::<u64>() / 30))
                .collect();
            for (app, avg_now) in spikes {
                let (bytes, secs) = g.hours.values().filter_map(|h| h.get(&app)).fold((0u64, 0u64), |(b, s), c| (b + c.down(), s + c.active_secs as u64));
                if secs < 600 {
                    continue; // not enough history to call anything unusual
                }
                let typical = bytes / secs.max(1);
                let key = ("spike".to_string(), app.clone());
                if avg_now >= 1_048_576 && avg_now >= typical.saturating_mul(5) && g.alerted.get(&key) != Some(&hour) {
                    g.alerted.insert(key, hour);
                    out.push(Alert { title: format!("{app} is using much more bandwidth than usual"), body: format!("{:.1} MB/s for 30 seconds; it usually averages {:.2} MB/s.", mb(avg_now), mb(typical)) });
                }
            }
        }
        out
    }

    /// Writes to disk if something changed and enough time passed (or `force`).
    pub fn flush(&self, force: bool) {
        if self.path.as_os_str().is_empty() {
            return;
        }
        let body = {
            let mut g = self.inner.lock().unwrap();
            let now = now_ms();
            if !g.dirty || (!force && now.saturating_sub(g.saved_at) < SAVE_EVERY_MS) {
                return;
            }
            g.dirty = false;
            g.saved_at = now;
            serde_json::to_vec(&Body { hours: g.hours.clone(), days: g.days.clone() })
        };
        if let Ok(b) = body {
            let tmp = self.path.with_extension("tmp");
            if std::fs::write(&tmp, b).is_ok() {
                let _ = std::fs::rename(&tmp, &self.path);
            }
        }
    }

    pub fn clear(&self) {
        let mut g = self.inner.lock().unwrap();
        *g = Inner::default();
        if !self.path.as_os_str().is_empty() {
            let _ = std::fs::remove_file(&self.path);
        }
    }

    pub fn reset_app(&self, app: &str) {
        let mut g = self.inner.lock().unwrap();
        for (_, m) in g.minutes.iter_mut() {
            m.remove(app);
        }
        let inner = &mut *g;
        for m in inner.hours.values_mut().chain(inner.days.values_mut()) {
            m.remove(app);
        }
        g.dirty = true;
        drop(g);
        self.flush(true);
    }

    /// Totals per program from `from` (ms) on, busiest first. Uses minutes for the last hour,
    /// hours up to 7 days, days beyond.
    pub fn totals(&self, from: u64) -> Vec<AppTotal> {
        let g = self.inner.lock().unwrap();
        let now = now_ms();
        let mut acc: HashMap<String, Counters> = HashMap::new();
        let mut add = |m: &HashMap<String, Counters>| {
            for (app, c) in m {
                acc.entry(app.clone()).or_default().add(c);
            }
        };
        if now.saturating_sub(from) <= HOUR {
            for (t, m) in &g.minutes {
                if *t >= from - from % MINUTE {
                    add(m);
                }
            }
        } else if now.saturating_sub(from) <= KEEP_HOURS * HOUR {
            for (_, m) in g.hours.range(from - from % HOUR..) {
                add(m);
            }
        } else {
            for (_, m) in g.days.range(local_midnight(from)..) {
                add(m);
            }
        }
        let mut v: Vec<AppTotal> = acc.into_iter().map(|(app, c)| AppTotal { app, c }).collect();
        v.sort_by(|a, b| b.c.total().cmp(&a.c.total()));
        v
    }

    /// A time series of one program (or all with `None`): (bucket start, counters).
    pub fn series(&self, from: u64, app: Option<&str>) -> Vec<(u64, Counters)> {
        let g = self.inner.lock().unwrap();
        let now = now_ms();
        let pick = |m: &HashMap<String, Counters>| -> Counters {
            match app {
                Some(a) => m.get(a).copied().unwrap_or_default(),
                None => m.values().fold(Counters::default(), |mut x, c| {
                    x.add(c);
                    x
                }),
            }
        };
        if now.saturating_sub(from) <= HOUR {
            let start = from - from % MINUTE;
            (0..60).map(|i| start + i * MINUTE).filter(|t| *t <= now).map(|t| (t, g.minutes.iter().find(|(m, _)| *m == t).map(|(_, m)| pick(m)).unwrap_or_default())).collect()
        } else if now.saturating_sub(from) <= 48 * HOUR {
            let start = from - from % HOUR;
            let n = (now - start) / HOUR + 1;
            (0..n).map(|i| start + i * HOUR).map(|t| (t, g.hours.get(&t).map(pick).unwrap_or_default())).collect()
        } else {
            let mut out = Vec::new();
            let mut t = local_midnight(from);
            while t <= now {
                out.push((t, g.days.get(&t).map(pick).unwrap_or_default()));
                t = local_midnight(t + 26 * HOUR);
            }
            out
        }
    }

    /// Bytes per minute held in memory and buckets stored, for the performance page.
    pub fn footprint(&self) -> (usize, usize, usize) {
        let g = self.inner.lock().unwrap();
        (g.minutes.iter().map(|(_, m)| m.len()).sum(), g.hours.values().map(|m| m.len()).sum(), g.days.values().map(|m| m.len()).sum())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tick(down: u64) -> HashMap<String, Tick> {
        HashMap::from([("chrome.exe".to_string(), Tick { down_proxy: down, up_proxy: down / 10, ..Default::default() })])
    }

    #[test]
    fn seconds_add_up_in_every_resolution() {
        let a = Analytics::empty();
        let s = AnalyticsSettings::default();
        let now = now_ms();
        for i in 0..90 {
            a.add_second(&tick(1000), &s, now - 90_000 + i * 1000);
        }
        let total = a.totals(now - HOUR).into_iter().find(|t| t.app == "chrome.exe").unwrap();
        assert_eq!(total.c.down(), 90_000);
        assert_eq!(total.c.up(), 9_000);
        assert_eq!(total.c.peak_down, 1000);
        let day: u64 = a.totals(now - 3 * 24 * HOUR).iter().map(|t| t.c.down()).sum();
        assert_eq!(day, 90_000);
        let series: u64 = a.series(now - HOUR, Some("chrome.exe")).iter().map(|(_, c)| c.down()).sum();
        assert_eq!(series, 90_000);
    }

    #[test]
    fn memory_is_bounded() {
        let a = Analytics::empty();
        let s = AnalyticsSettings { retention_days: 2, ..Default::default() };
        let start = now_ms() - 10 * 24 * HOUR;
        // One sample every 10 minutes for 10 days.
        for i in 0..(10 * 24 * 6) {
            a.add_second(&tick(10), &s, start + i * 10 * MINUTE);
        }
        let (minutes, hours, days) = a.footprint();
        assert!(minutes <= 60);
        assert!(hours <= (KEEP_HOURS + 1) as usize, "{hours}");
        assert!(days <= 3, "{days}");
    }

    #[test]
    fn alerts_fire_once() {
        let a = Analytics::empty();
        let s = AnalyticsSettings { app_daily_mb: 1, ..Default::default() };
        let now = now_ms();
        assert_eq!(a.add_second(&tick(2 * 1_048_576), &s, now).len(), 1);
        assert!(a.add_second(&tick(2 * 1_048_576), &s, now + 1000).is_empty());
        let off = AnalyticsSettings { enabled: false, ..Default::default() };
        assert!(a.add_second(&tick(1), &off, now).is_empty());
    }
}
