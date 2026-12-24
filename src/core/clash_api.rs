//! Async Clash-compatible API monitor for live speeds, per-app/per-site traffic breakdown,
//! connection logs, and decoupled non-blocking relay latency checks.

use crate::core::singbox::OUTBOUND_DIRECT;
use crate::service::logbook::{LogEntry, LogKind, Logbook};
use crate::state::now_ms;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

const MAX_TRACKED_APPS: usize = 60;
const MAX_HOSTS_PER_APP: usize = 32;
pub const DELAY_TEST_URL: &str = crate::state::DEFAULT_PING_URL;

#[derive(Clone, Debug, Default)]
pub struct HostStats {
    pub host: String,
    pub direct_bytes: u64,
    pub proxy_bytes: u64,
    #[allow(dead_code)]
    pub open_conns: usize,
}

#[derive(Clone, Debug, Default)]
pub struct AppStats {
    pub process: String,
    pub direct_bytes: u64,
    pub proxy_bytes: u64,
    pub open_conns: usize,
    pub hosts: Vec<HostStats>,
}

#[derive(Clone, Debug, Default)]
pub struct TrafficTick {
    pub up_speed_bps: u64,
    pub down_speed_bps: u64,
    pub direct_up_total: u64,
    pub direct_down_total: u64,
    pub proxy_up_total: u64,
    pub proxy_down_total: u64,
    pub delta_direct: (u64, u64),
    pub delta_proxy: (u64, u64),
    pub open_connections: usize,
    pub apps: Arc<Vec<AppStats>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClashConnectionsResp {
    #[serde(default)]
    upload_total: u64,
    #[serde(default)]
    download_total: u64,
    #[serde(default)]
    connections: Vec<ClashConn>,
}

#[derive(Deserialize)]
struct ClashConn {
    id: String,
    #[serde(default)]
    upload: u64,
    #[serde(default)]
    download: u64,
    #[serde(default)]
    chains: Vec<String>,
    #[serde(default)]
    metadata: ClashMeta,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct ClashMeta {
    #[serde(default)]
    network: String,
    #[serde(rename = "type", default)]
    conn_type: String,
    #[serde(default)]
    host: String,
    #[serde(rename = "destinationIP", alias = "destinationIp", default)]
    destination_ip: String,
    #[serde(default)]
    destination_port: String,
    #[serde(default)]
    process_path: String,
    #[serde(default)]
    process: String,
    #[serde(default)]
    inbound_name: String,
}

struct TrackedConn {
    started_at: Instant,
    last_up: u64,
    last_down: u64,
    is_direct: bool,
    process: String,
    host: String,
}

#[derive(Default)]
struct AppBucket {
    direct_bytes: u64,
    proxy_bytes: u64,
    hosts: HashMap<String, (u64, u64)>,
}

pub struct ClashMonitor {
    client: reqwest::Client,
    connections_url: String,
    auth_header: String,
    active: HashMap<String, TrackedConn>,
    apps: HashMap<String, AppBucket>,
    seen_buf: HashSet<String>,
    open_app_counts: HashMap<String, usize>,
    open_host_counts: HashMap<(String, String), usize>,
    cached_apps: Arc<Vec<AppStats>>,
    apps_dirty: bool,
    direct_up_total: u64,
    direct_down_total: u64,
    proxy_up_total: u64,
    proxy_down_total: u64,
    last_api_upload_total: u64,
    last_api_download_total: u64,
    last_tick: Instant,
}

impl ClashMonitor {
    pub fn new(port: u16, secret: String) -> Result<Self, String> {
        let client = reqwest::Client::builder()
            .no_proxy()
            .pool_max_idle_per_host(1)
            .timeout(Duration::from_secs(2))
            .build()
            .map_err(|e| format!("Failed to build Clash API client: {e}"))?;
        Ok(Self {
            client,
            connections_url: format!("http://127.0.0.1:{port}/connections"),
            auth_header: format!("Bearer {secret}"),
            active: HashMap::with_capacity(64),
            apps: HashMap::with_capacity(16),
            seen_buf: HashSet::with_capacity(64),
            open_app_counts: HashMap::with_capacity(16),
            open_host_counts: HashMap::with_capacity(32),
            cached_apps: Arc::new(Vec::new()),
            apps_dirty: false,
            direct_up_total: 0,
            direct_down_total: 0,
            proxy_up_total: 0,
            proxy_down_total: 0,
            last_api_upload_total: 0,
            last_api_download_total: 0,
            last_tick: Instant::now(),
        })
    }

    pub async fn poll_once(
        &mut self,
        logbook: &Arc<Logbook>,
        build_app_list: bool,
    ) -> Result<TrafficTick, String> {
        let resp = self
            .client
            .get(&self.connections_url)
            .header(reqwest::header::AUTHORIZATION, &self.auth_header)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Err(format!("Clash API HTTP {}", resp.status()));
        }
        let body: ClashConnectionsResp = resp.json().await.map_err(|e| e.to_string())?;

        let elapsed = self.last_tick.elapsed().as_secs_f64().max(0.2);
        self.last_tick = Instant::now();

        self.seen_buf.clear();
        self.open_app_counts.clear();
        self.open_host_counts.clear();
        let mut delta_dir_up = 0u64;
        let mut delta_dir_down = 0u64;
        let mut delta_prx_up = 0u64;
        let mut delta_prx_down = 0u64;

        for c in body.connections {
            let process = extract_process(&c.metadata);
            let host = extract_host(&c.metadata);
            // Skip internal LoneShield background/diagnostic/probe traffic so it never clutters
            // Active Applications or Connection Logs (sing-box 1.14 reports `type: "mixed/probe-in"`).
            if c.metadata.conn_type.ends_with("/probe-in")
                || c.metadata.inbound_name.eq_ignore_ascii_case("probe-in")
                || ((process == "loneshield.exe" || process == "loneshield")
                    && matches!(
                        host.as_str(),
                        "cp.cloudflare.com"
                            | "www.gstatic.com"
                            | "www.google.com"
                            | "connectivitycheck.gstatic.com"
                            | "api.country.is"
                            | "api.ipify.org"
                            | "api.github.com"
                            | "raw.githubusercontent.com"
                    ))
            {
                continue;
            }
            self.seen_buf.insert(c.id.clone());
            let is_direct = c
                .chains
                .iter()
                .any(|ch| ch.eq_ignore_ascii_case(OUTBOUND_DIRECT));

            *self.open_app_counts.entry(process.clone()).or_insert(0) += 1;
            *self
                .open_host_counts
                .entry((process.clone(), host.clone()))
                .or_insert(0) += 1;

            let (du, dd) = match self.active.get_mut(&c.id) {
                Some(prev) => {
                    let du = c.upload.saturating_sub(prev.last_up);
                    let dd = c.download.saturating_sub(prev.last_down);
                    prev.last_up = c.upload;
                    prev.last_down = c.download;
                    (du, dd)
                }
                None => {
                    self.apps_dirty = true;
                    logbook.push_connection(LogEntry {
                        id: c.id.clone(),
                        timestamp_ms: now_ms(),
                        kind: LogKind::Connection,
                        level: "info".into(),
                        route: if is_direct {
                            "DIRECT".into()
                        } else {
                            "PROXY".into()
                        },
                        target: if c.metadata.destination_port.is_empty() {
                            host.clone()
                        } else {
                            format!("{host}:{}", c.metadata.destination_port)
                        },
                        protocol: c.metadata.network.to_ascii_uppercase(),
                        process: process.clone(),
                        duration_ms: None,
                        message: String::new(),
                    });
                    self.active.insert(
                        c.id.clone(),
                        TrackedConn {
                            started_at: Instant::now(),
                            last_up: c.upload,
                            last_down: c.download,
                            is_direct,
                            process: process.clone(),
                            host: host.clone(),
                        },
                    );
                    (c.upload, c.download)
                }
            };

            if is_direct {
                delta_dir_up = delta_dir_up.saturating_add(du);
                delta_dir_down = delta_dir_down.saturating_add(dd);
            } else {
                delta_prx_up = delta_prx_up.saturating_add(du);
                delta_prx_down = delta_prx_down.saturating_add(dd);
            }

            let delta_total = du.saturating_add(dd);
            if delta_total > 0 {
                self.apps_dirty = true;
            }
            if delta_total > 0 || self.apps.len() < MAX_TRACKED_APPS {
                if self.apps.len() >= MAX_TRACKED_APPS && !self.apps.contains_key(&process) {
                    evict_smallest_app(&mut self.apps);
                }
                let bucket = self.apps.entry(process).or_default();
                if is_direct {
                    bucket.direct_bytes = bucket.direct_bytes.saturating_add(delta_total);
                } else {
                    bucket.proxy_bytes = bucket.proxy_bytes.saturating_add(delta_total);
                }
                if bucket.hosts.len() < MAX_HOSTS_PER_APP || bucket.hosts.contains_key(&host) {
                    let entry = bucket.hosts.entry(host).or_insert((0, 0));
                    if is_direct {
                        entry.0 = entry.0.saturating_add(delta_total);
                    } else {
                        entry.1 = entry.1.saturating_add(delta_total);
                    }
                }
            }
        }

        // O(N) closed connection detection using reused HashSet buffer.
        let closed_ids: Vec<String> = self
            .active
            .keys()
            .filter(|id| !self.seen_buf.contains(*id))
            .cloned()
            .collect();
        if !closed_ids.is_empty() {
            self.apps_dirty = true;
        }
        for id in closed_ids {
            if let Some(done) = self.active.remove(&id) {
                let dur = done.started_at.elapsed().as_millis() as u64;
                logbook.close_connection(&id, dur);
                let _ = (done.is_direct, done.process, done.host);
            }
        }

        // Incorporate Clash API global uploadTotal/downloadTotal deltas so short-lived (<1s)
        // connections that opened and closed between polls are still counted in speed & totals.
        let api_up_delta = body.upload_total.saturating_sub(self.last_api_upload_total);
        let api_down_delta = body
            .download_total
            .saturating_sub(self.last_api_download_total);
        self.last_api_upload_total = self.last_api_upload_total.max(body.upload_total);
        self.last_api_download_total = self.last_api_download_total.max(body.download_total);

        let tracked_up = delta_dir_up.saturating_add(delta_prx_up);
        let tracked_down = delta_dir_down.saturating_add(delta_prx_down);
        let extra_up = api_up_delta.saturating_sub(tracked_up);
        let extra_down = api_down_delta.saturating_sub(tracked_down);
        if extra_up > 0 || extra_down > 0 {
            let direct_bias = delta_dir_up.saturating_add(delta_dir_down)
                > delta_prx_up.saturating_add(delta_prx_down);
            if direct_bias {
                delta_dir_up = delta_dir_up.saturating_add(extra_up);
                delta_dir_down = delta_dir_down.saturating_add(extra_down);
            } else {
                delta_prx_up = delta_prx_up.saturating_add(extra_up);
                delta_prx_down = delta_prx_down.saturating_add(extra_down);
            }
        }

        self.direct_up_total = self.direct_up_total.saturating_add(delta_dir_up);
        self.direct_down_total = self.direct_down_total.saturating_add(delta_dir_down);
        self.proxy_up_total = self.proxy_up_total.saturating_add(delta_prx_up);
        self.proxy_down_total = self.proxy_down_total.saturating_add(delta_prx_down);

        let total_up_delta = delta_dir_up.saturating_add(delta_prx_up);
        let total_down_delta = delta_dir_down.saturating_add(delta_prx_down);

        if build_app_list && (self.apps_dirty || (self.cached_apps.is_empty() && !self.apps.is_empty())) {
            let mut app_list: Vec<AppStats> = self
                .apps
                .iter()
                .map(|(proc_name, b)| {
                    let mut hosts: Vec<HostStats> = b
                        .hosts
                        .iter()
                        .map(|(h, (d, p))| HostStats {
                            host: h.clone(),
                            direct_bytes: *d,
                            proxy_bytes: *p,
                            open_conns: self
                                .open_host_counts
                                .get(&(proc_name.clone(), h.clone()))
                                .copied()
                                .unwrap_or(0),
                        })
                        .collect();
                    hosts.sort_by(|a, b| {
                        (b.direct_bytes + b.proxy_bytes).cmp(&(a.direct_bytes + a.proxy_bytes))
                    });
                    hosts.truncate(20);
                    AppStats {
                        process: proc_name.clone(),
                        direct_bytes: b.direct_bytes,
                        proxy_bytes: b.proxy_bytes,
                        open_conns: self.open_app_counts.get(proc_name).copied().unwrap_or(0),
                        hosts,
                    }
                })
                .collect();
            app_list.sort_by(|a, b| {
                (b.direct_bytes + b.proxy_bytes)
                    .cmp(&(a.direct_bytes + a.proxy_bytes))
                    .then_with(|| b.open_conns.cmp(&a.open_conns))
            });
            app_list.truncate(25);
            self.cached_apps = Arc::new(app_list);
            self.apps_dirty = false;
        }

        Ok(TrafficTick {
            up_speed_bps: (total_up_delta as f64 / elapsed) as u64,
            down_speed_bps: (total_down_delta as f64 / elapsed) as u64,
            direct_up_total: self.direct_up_total,
            direct_down_total: self.direct_down_total,
            proxy_up_total: self.proxy_up_total,
            proxy_down_total: self.proxy_down_total,
            delta_direct: (delta_dir_up, delta_dir_down),
            delta_proxy: (delta_prx_up, delta_prx_down),
            open_connections: self.active.len(),
            apps: Arc::clone(&self.cached_apps),
        })
    }
}

fn evict_smallest_app(apps: &mut HashMap<String, AppBucket>) {
    if let Some(victim) = apps
        .iter()
        .min_by_key(|(_, b)| b.direct_bytes.saturating_add(b.proxy_bytes))
        .map(|(k, _)| k.clone())
    {
        apps.remove(&victim);
    }
}

fn extract_process(meta: &ClashMeta) -> String {
    let raw = if !meta.process.trim().is_empty() {
        meta.process.trim()
    } else if !meta.process_path.trim().is_empty() {
        meta.process_path
            .trim()
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or("")
    } else {
        ""
    };
    if raw.is_empty() {
        "system".to_string()
    } else {
        raw.to_ascii_lowercase()
    }
}

fn extract_host(meta: &ClashMeta) -> String {
    if !meta.host.trim().is_empty() {
        meta.host.trim().to_ascii_lowercase()
    } else if !meta.destination_ip.trim().is_empty() {
        meta.destination_ip.trim().to_string()
    } else {
        "unknown".to_string()
    }
}

/// Standalone non-blocking Clash delay probe reusing a single shared loopback HTTP client
/// with a 7-second HTTP timeout (> 5s probe timeout).
pub async fn probe_proxy_delay(
    port: u16,
    secret: &str,
    outbound_tag: &str,
    target_url: &str,
) -> Result<u64, String> {
    use std::sync::OnceLock;
    static SHARED_CLIENT: OnceLock<Result<reqwest::Client, String>> = OnceLock::new();

    let url = if target_url.trim().is_empty() {
        DELAY_TEST_URL
    } else {
        target_url.trim()
    };
    let client = SHARED_CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .no_proxy()
                .pool_max_idle_per_host(2)
                .timeout(Duration::from_secs(7))
                .build()
                .map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(Clone::clone)?;
    let resp = client
        .get(format!(
            "http://127.0.0.1:{port}/proxies/{outbound_tag}/delay"
        ))
        .query(&[("url", url), ("timeout", "5000")])
        .bearer_auth(secret)
        .send()
        .await
        .map_err(|e| format!("Delay probe failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Proxy unreachable (HTTP {})", resp.status()));
    }
    let val: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    val.get("delay")
        .and_then(|d| d.as_u64())
        .filter(|&ms| ms > 0)
        .ok_or_else(|| "No latency returned".to_string())
}
