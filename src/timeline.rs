//! Network timeline: one chronological history of what happened to the connection, recorded by
//! every part of LoneShield (tunnel, networks, health checks, DNS, groups, profiles, benchmarks,
//! diagnostics, repairs). Bounded by count, age and file size; written in batches.

use crate::model::now_ms;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Mutex;

const FILE: &str = "timeline.json";
const MAX_EVENTS: usize = 5000;
const SAVE_EVERY_MS: u64 = 60_000;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Cat {
    Connection,
    Network,
    Health,
    Dns,
    Server,
    Profile,
    Benchmark,
    Diagnostics,
    Recovery,
    Sharing,
    Usage,
}

impl Cat {
    pub const ALL: [Cat; 11] = [Cat::Connection, Cat::Network, Cat::Health, Cat::Dns, Cat::Server, Cat::Profile, Cat::Benchmark, Cat::Diagnostics, Cat::Recovery, Cat::Sharing, Cat::Usage];

    pub fn label(self) -> &'static str {
        match self {
            Cat::Connection => "Connection",
            Cat::Network => "Network",
            Cat::Health => "Internet health",
            Cat::Dns => "DNS",
            Cat::Server => "Servers",
            Cat::Profile => "Profiles",
            Cat::Benchmark => "Benchmarks",
            Cat::Diagnostics => "Diagnostics",
            Cat::Recovery => "Recovery",
            Cat::Sharing => "LAN sharing",
            Cat::Usage => "Data usage",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Info,
    Warning,
    Error,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub ts: u64,
    pub cat: Cat,
    pub level: Level,
    pub text: String,
    /// Network key at the time (see `netid`), if known.
    #[serde(default)]
    pub net: Option<String>,
    /// Server or program it concerns, if any.
    #[serde(default)]
    pub subject: Option<String>,
    /// Extra details (may hold addresses or names; left out of exports on request).
    #[serde(default)]
    pub detail: Option<String>,
}

#[derive(Default)]
struct Inner {
    events: VecDeque<Event>,
    dirty: bool,
    saved_at: u64,
}

pub struct Timeline {
    path: PathBuf,
    inner: Mutex<Inner>,
    /// Network key stamped on new events.
    pub current_net: Mutex<Option<String>>,
}

impl Timeline {
    pub fn load(dir: &std::path::Path) -> Timeline {
        let path = dir.join(FILE);
        let events: VecDeque<Event> = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Timeline { path, inner: Mutex::new(Inner { events, dirty: false, saved_at: now_ms() }), current_net: Mutex::new(None) }
    }

    pub fn empty() -> Timeline {
        Timeline { path: PathBuf::new(), inner: Mutex::new(Inner::default()), current_net: Mutex::new(None) }
    }

    pub fn add(&self, cat: Cat, level: Level, text: impl Into<String>, subject: Option<String>, detail: Option<String>) {
        let net = self.current_net.lock().unwrap().clone();
        let mut g = self.inner.lock().unwrap();
        g.events.push_back(Event { ts: now_ms(), cat, level, text: text.into(), net, subject, detail });
        while g.events.len() > MAX_EVENTS {
            g.events.pop_front();
        }
        g.dirty = true;
        let due = now_ms().saturating_sub(g.saved_at) >= SAVE_EVERY_MS || level == Level::Error;
        drop(g);
        if due {
            self.flush();
        }
    }

    pub fn info(&self, cat: Cat, text: impl Into<String>) {
        self.add(cat, Level::Info, text, None, None);
    }

    pub fn warn(&self, cat: Cat, text: impl Into<String>) {
        self.add(cat, Level::Warning, text, None, None);
    }

    pub fn error(&self, cat: Cat, text: impl Into<String>) {
        self.add(cat, Level::Error, text, None, None);
    }

    /// Drops events older than `days` and writes the file if anything changed.
    pub fn prune(&self, days: u32) {
        let cutoff = now_ms().saturating_sub(days.max(1) as u64 * 86_400_000);
        let mut g = self.inner.lock().unwrap();
        let before = g.events.len();
        g.events.retain(|e| e.ts >= cutoff);
        if g.events.len() != before {
            g.dirty = true;
        }
    }

    pub fn flush(&self) {
        if self.path.as_os_str().is_empty() {
            return;
        }
        let body = {
            let mut g = self.inner.lock().unwrap();
            if !g.dirty {
                return;
            }
            g.dirty = false;
            g.saved_at = now_ms();
            serde_json::to_vec(&g.events)
        };
        if let Ok(b) = body {
            let tmp = self.path.with_extension("tmp");
            if std::fs::write(&tmp, b).is_ok() {
                let _ = std::fs::rename(&tmp, &self.path);
            }
        }
    }

    /// Newest first, filtered.
    pub fn query(&self, from: u64, to: u64, cats: &[Cat], min_level: Level, net: Option<&str>, text: &str) -> Vec<Event> {
        let q = text.trim().to_lowercase();
        let g = self.inner.lock().unwrap();
        g.events
            .iter()
            .rev()
            .filter(|e| e.ts >= from && e.ts <= to)
            .filter(|e| cats.is_empty() || cats.contains(&e.cat))
            .filter(|e| e.level >= min_level)
            .filter(|e| net.map(|n| e.net.as_deref() == Some(n)).unwrap_or(true))
            .filter(|e| q.is_empty() || e.text.to_lowercase().contains(&q) || e.subject.as_deref().map(|s| s.to_lowercase().contains(&q)).unwrap_or(false))
            .take(2000)
            .cloned()
            .collect()
    }

    pub fn clear(&self, cats: &[Cat]) {
        let mut g = self.inner.lock().unwrap();
        if cats.is_empty() {
            g.events.clear();
        } else {
            g.events.retain(|e| !cats.contains(&e.cat));
        }
        g.dirty = true;
        drop(g);
        self.flush();
    }

    pub fn len(&self) -> usize {
        self.inner.lock().unwrap().events.len()
    }
}

/// Groups events that happened within `window_ms` of the previous one, so problems that
/// occurred together are shown together. Only their timing is related: nothing is said about
/// cause.
pub fn clusters(events: &[Event], window_ms: u64) -> Vec<Vec<Event>> {
    let mut out: Vec<Vec<Event>> = Vec::new();
    let mut sorted: Vec<&Event> = events.iter().collect();
    sorted.sort_by_key(|e| e.ts);
    for e in sorted {
        match out.last_mut() {
            Some(c) if e.ts.saturating_sub(c.last().map(|x| x.ts).unwrap_or(0)) <= window_ms => c.push(e.clone()),
            _ => out.push(vec![e.clone()]),
        }
    }
    out.retain(|c| c.len() > 1 && c.iter().any(|e| e.level >= Level::Warning));
    out.reverse();
    out
}

/// Readable export. With `private`, details, subjects and network keys are left out.
pub fn export(events: &[Event], private: bool) -> String {
    let mut t = String::from("LoneShield network timeline\n=======================\n\n");
    for e in events {
        let time = chrono::DateTime::from_timestamp_millis(e.ts as i64).map(|d| d.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M:%S").to_string()).unwrap_or_default();
        t.push_str(&format!("{time}  [{}] {:?}: {}", e.cat.label(), e.level, e.text));
        if !private {
            if let Some(s) = &e.subject {
                t.push_str(&format!(" · {s}"));
            }
            if let Some(d) = &e.detail {
                t.push_str(&format!(" · {d}"));
            }
        }
        t.push('\n');
    }
    if private {
        crate::diagnostics::redact(&t, &[])
    } else {
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_filtered_and_clustered() {
        let tl = Timeline::empty();
        for i in 0..(MAX_EVENTS + 50) {
            tl.info(Cat::Health, format!("e{i}"));
        }
        assert_eq!(tl.len(), MAX_EVENTS);
        tl.warn(Cat::Dns, "DNS failed");
        tl.error(Cat::Connection, "Proxy lost");
        let dns = tl.query(0, u64::MAX, &[Cat::Dns], Level::Info, None, "");
        assert_eq!(dns.len(), 1);
        let warn = tl.query(0, u64::MAX, &[], Level::Warning, None, "");
        assert_eq!(warn.len(), 2);
        let all = tl.query(0, u64::MAX, &[Cat::Dns, Cat::Connection], Level::Info, None, "");
        assert_eq!(clusters(&all, 120_000).len(), 1);
        tl.clear(&[Cat::Health]);
        assert_eq!(tl.len(), 2);
        let ev = vec![Event { ts: 1, cat: Cat::Server, level: Level::Info, text: "x".into(), net: Some("n".into()), subject: Some("chrome.exe".into()), detail: Some("1.2.3.4".into()) }];
        assert!(!export(&ev, true).contains("chrome.exe"));
        assert!(export(&ev, false).contains("chrome.exe"));
    }
}
