//! Bounded in-memory connection and system log. Credentials are never stored here: sing-box
//! lines are redacted before they reach `push`.

use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::Mutex;

const CAPACITY: usize = 5000;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    pub id: u64,
    pub ts: u64,
    /// "connection" | "system" | "singbox"
    pub kind: String,
    pub host: String,
    /// "DIRECT" | "PROXY" | "" for entries without a route
    pub route: String,
    pub protocol: String,
    /// "active" | "closed" | "info" | "error"
    pub status: String,
    pub duration_ms: Option<u64>,
    pub message: String,
}

#[derive(Default)]
struct Inner {
    next_id: u64,
    entries: VecDeque<LogEntry>,
}

#[derive(Default)]
pub struct LogStore {
    inner: Mutex<Inner>,
}

impl LogStore {
    /// Adds an entry, assigns its id and returns the id.
    pub fn push(&self, mut e: LogEntry) -> u64 {
        let mut g = self.inner.lock().unwrap();
        g.next_id += 1;
        e.id = g.next_id;
        let id = e.id;
        g.entries.push_back(e);
        while g.entries.len() > CAPACITY {
            g.entries.pop_front();
        }
        id
    }

    pub fn update<F: FnOnce(&mut LogEntry)>(&self, id: u64, f: F) {
        let mut g = self.inner.lock().unwrap();
        if let Some(e) = g.entries.iter_mut().rev().find(|e| e.id == id) {
            f(e);
        }
    }

    /// Newest first. `route` filters on DIRECT / PROXY when given; `kind` filters on the kind.
    pub fn list(&self, route: Option<&str>, kind: Option<&str>, limit: usize) -> Vec<LogEntry> {
        let g = self.inner.lock().unwrap();
        g.entries
            .iter()
            .rev()
            .filter(|e| route.map(|r| e.route == r).unwrap_or(true))
            .filter(|e| kind.map(|k| e.kind == k).unwrap_or(true))
            .take(limit.min(CAPACITY))
            .cloned()
            .collect()
    }

    pub fn clear(&self) {
        self.inner.lock().unwrap().entries.clear();
    }
}

pub fn system(message: impl Into<String>, status: &str) -> LogEntry {
    LogEntry {
        id: 0,
        ts: crate::model::now_ms(),
        kind: "system".into(),
        host: String::new(),
        route: String::new(),
        protocol: String::new(),
        status: status.into(),
        duration_ms: None,
        message: message.into(),
    }
}
