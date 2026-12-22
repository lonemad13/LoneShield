//! Dual-ring logbook keeping critical system/core logs isolated from high-volume connection logs
//! so connection churn can never evict error diagnostics.

use std::collections::VecDeque;
use std::sync::Mutex;

const MAX_SYSTEM_LOGS: usize = 500;
const MAX_CONN_LOGS: usize = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogKind {
    Connection,
    System,
    Core,
}

#[derive(Clone, Debug)]
pub struct LogEntry {
    pub id: String,
    pub timestamp_ms: u64,
    pub kind: LogKind,
    pub level: String,
    pub route: String,
    pub target: String,
    pub protocol: String,
    pub process: String,
    pub duration_ms: Option<u64>,
    pub message: String,
}

pub struct Logbook {
    system: Mutex<VecDeque<LogEntry>>,
    connections: Mutex<VecDeque<LogEntry>>,
}

impl Default for Logbook {
    fn default() -> Self {
        Self {
            system: Mutex::new(VecDeque::with_capacity(64)),
            connections: Mutex::new(VecDeque::with_capacity(128)),
        }
    }
}

impl Logbook {
    pub fn push_system(&self, level: &str, message: impl Into<String>) {
        self.push_entry(LogEntry {
            id: crate::state::new_id(),
            timestamp_ms: crate::state::now_ms(),
            kind: LogKind::System,
            level: level.to_string(),
            route: String::new(),
            target: String::new(),
            protocol: String::new(),
            process: String::new(),
            duration_ms: None,
            message: message.into(),
        });
    }

    pub fn push_core(&self, level: &str, message: impl Into<String>) {
        self.push_entry(LogEntry {
            id: crate::state::new_id(),
            timestamp_ms: crate::state::now_ms(),
            kind: LogKind::Core,
            level: level.to_string(),
            route: String::new(),
            target: String::new(),
            protocol: String::new(),
            process: String::new(),
            duration_ms: None,
            message: message.into(),
        });
    }

    pub fn push_connection(&self, entry: LogEntry) {
        self.push_entry(entry);
    }

    pub fn close_connection(&self, conn_id: &str, duration_ms: u64) {
        let mut guard = self.connections.lock().unwrap_or_else(|e| e.into_inner());
        for entry in guard.iter_mut().rev().take(400) {
            if entry.id == conn_id {
                entry.duration_ms = Some(duration_ms);
                break;
            }
        }
    }

    fn push_entry(&self, entry: LogEntry) {
        match entry.kind {
            LogKind::Connection => {
                let mut g = self.connections.lock().unwrap_or_else(|e| e.into_inner());
                if g.len() >= MAX_CONN_LOGS {
                    g.pop_front();
                }
                g.push_back(entry);
            }
            LogKind::System | LogKind::Core => {
                let mut g = self.system.lock().unwrap_or_else(|e| e.into_inner());
                if g.len() >= MAX_SYSTEM_LOGS {
                    g.pop_front();
                }
                g.push_back(entry);
            }
        }
    }

    pub fn snapshot(&self, kind_filter: Option<LogKind>, route_filter: Option<&str>) -> Vec<LogEntry> {
        let mut out = Vec::new();
        let effective_route = match kind_filter {
            Some(LogKind::System | LogKind::Core) => None,
            _ => route_filter,
        };
        if kind_filter.is_none() || kind_filter == Some(LogKind::Connection) {
            let g = self.connections.lock().unwrap_or_else(|e| e.into_inner());
            for e in g.iter() {
                if effective_route.is_none_or(|rf| e.route.eq_ignore_ascii_case(rf)) {
                    out.push(e.clone());
                }
            }
        }
        if kind_filter != Some(LogKind::Connection) {
            let g = self.system.lock().unwrap_or_else(|e| e.into_inner());
            for e in g.iter() {
                if kind_filter.is_none_or(|kf| e.kind == kf) && effective_route.is_none() {
                    out.push(e.clone());
                }
            }
        }
        out.sort_by_key(|e| std::cmp::Reverse(e.timestamp_ms));
        out
    }

    pub fn len(&self) -> usize {
        let s = self.system.lock().unwrap_or_else(|e| e.into_inner()).len();
        let c = self
            .connections
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .len();
        s.saturating_add(c)
    }

    pub fn clear(&self) {
        self.system.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.connections
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }
}
