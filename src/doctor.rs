//! LoneShield Doctor: turns diagnostic results, the tunnel state and Intelligence data into problems
//! a person can understand, with the impact, a severity and safe repairs. Repairs that interrupt
//! the connection or change settings are confirmed in the UI first; after a repair the relevant
//! checks run again, and the problem counts as resolved only if they pass.

use crate::diagnostics::{Report, Status};
use crate::model::now_ms;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;

const FILE: &str = "doctor.json";
const MAX_RECORDS: usize = 200;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Low,
    Medium,
    High,
    Critical,
}

impl Severity {
    pub fn label(self) -> &'static str {
        match self {
            Severity::Low => "Low",
            Severity::Medium => "Medium",
            Severity::High => "High",
            Severity::Critical => "Critical",
        }
    }
}

/// A repair LoneShield can perform.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case", tag = "type", content = "arg")]
pub enum Fix {
    /// Disconnect (if needed) and connect again with the same settings.
    RestartTunnel,
    /// Make a server active and connect through it (reconnecting if connected).
    SwitchServer(String),
    /// Measure every server so a working one can be recommended.
    AnalyzeServers,
    /// Download the Iranian rule-sets again.
    UpdateDatasets,
    /// Put the DNS resolvers back to LoneShield's defaults.
    ResetDns,
    /// Remove routes left on the LoneShield adapter (only while disconnected).
    RemoveStaleRoutes,
    /// Lift a kill-switch block left behind (only while disconnected).
    UnlockNetwork,
    /// Use Proxy mode (no system-wide tunnel), for conflicts with other VPNs.
    UseProxyMode,
    /// Run user rules before the Iranian lists, so rules for .ir names apply.
    RulesBeforeIran,
    /// Fetch a subscription again.
    RefreshSubscription(String),
    /// Reconnect once by itself after an unexpected drop.
    EnableAutoReconnect,
}

impl Fix {
    /// Whether it interrupts the connection or changes settings (asks first).
    pub fn disruptive(&self) -> bool {
        !matches!(self, Fix::AnalyzeServers | Fix::UpdateDatasets | Fix::RefreshSubscription(_))
    }
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct FixOption {
    pub fix: Fix,
    pub label: String,
    /// What happens, said before it happens.
    pub what_happens: String,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Issue {
    /// Stable key, e.g. "dns.poisoned": the same problem found twice is one record.
    pub key: String,
    pub title: String,
    pub explanation: String,
    pub impact: String,
    pub severity: Severity,
    /// Manual steps when LoneShield cannot repair it itself.
    pub guidance: Option<String>,
    pub fixes: Vec<FixOption>,
    /// Checks that show it; they run again to verify a repair.
    pub checks: Vec<&'static str>,
    /// The measured facts behind it.
    pub evidence: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ActionRecord {
    pub ts: u64,
    pub label: String,
    pub ok: bool,
    pub outcome: String,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RecordStatus {
    Open,
    Resolved,
    Unresolved,
    Dismissed,
}

impl RecordStatus {
    pub fn label(self) -> &'static str {
        match self {
            RecordStatus::Open => "Open",
            RecordStatus::Resolved => "Resolved",
            RecordStatus::Unresolved => "Repair failed",
            RecordStatus::Dismissed => "Dismissed",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct HistoryRecord {
    pub id: String,
    pub key: String,
    pub title: String,
    pub description: String,
    pub severity: Severity,
    pub detected_at: u64,
    /// "scan" or "monitor".
    pub source: String,
    pub status: RecordStatus,
    pub resolved_at: Option<u64>,
    pub resolution: Option<String>,
    pub actions: Vec<ActionRecord>,
}

pub struct DoctorStore {
    path: PathBuf,
    records: Mutex<Vec<HistoryRecord>>,
}

impl DoctorStore {
    pub fn load(dir: &std::path::Path) -> DoctorStore {
        let path = dir.join(FILE);
        let records = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        DoctorStore { path, records: Mutex::new(records) }
    }

    pub fn empty() -> DoctorStore {
        DoctorStore { path: PathBuf::new(), records: Mutex::new(Vec::new()) }
    }

    fn save(&self, records: &[HistoryRecord]) {
        if self.path.as_os_str().is_empty() {
            return;
        }
        if let Ok(body) = serde_json::to_vec(records) {
            let tmp = self.path.with_extension("tmp");
            if std::fs::write(&tmp, body).is_ok() {
                let _ = std::fs::rename(&tmp, &self.path);
            }
        }
    }

    pub fn list(&self) -> Vec<HistoryRecord> {
        let mut v = self.records.lock().unwrap().clone();
        v.sort_by(|a, b| b.detected_at.cmp(&a.detected_at));
        v
    }

    pub fn open_keys(&self) -> Vec<String> {
        self.records.lock().unwrap().iter().filter(|r| r.status == RecordStatus::Open).map(|r| r.key.clone()).collect()
    }

    /// Opens a record for `issue`, or returns the id of the open one with the same key.
    pub fn report(&self, issue: &Issue, source: &str) -> String {
        let mut g = self.records.lock().unwrap();
        if let Some(r) = g.iter_mut().find(|r| r.key == issue.key && r.status == RecordStatus::Open) {
            r.severity = r.severity.max(issue.severity);
            return r.id.clone();
        }
        let id = crate::model::new_id();
        g.push(HistoryRecord {
            id: id.clone(),
            key: issue.key.clone(),
            title: issue.title.clone(),
            description: issue.explanation.clone(),
            severity: issue.severity,
            detected_at: now_ms(),
            source: source.into(),
            status: RecordStatus::Open,
            resolved_at: None,
            resolution: None,
            actions: Vec::new(),
        });
        let len = g.len();
        if len > MAX_RECORDS {
            g.drain(0..len - MAX_RECORDS);
        }
        self.save(&g);
        id
    }

    pub fn add_action(&self, key: &str, action: ActionRecord) {
        let mut g = self.records.lock().unwrap();
        if let Some(r) = g.iter_mut().rev().find(|r| r.key == key) {
            r.actions.push(action);
        }
        self.save(&g);
    }

    pub fn set_status(&self, key: &str, status: RecordStatus, resolution: impl Into<String>) {
        let mut g = self.records.lock().unwrap();
        if let Some(r) = g.iter_mut().rev().find(|r| r.key == key && matches!(r.status, RecordStatus::Open | RecordStatus::Unresolved)) {
            r.status = status;
            r.resolution = Some(resolution.into());
            if status == RecordStatus::Resolved {
                r.resolved_at = Some(now_ms());
            }
        }
        self.save(&g);
    }

    /// Open records whose problem a full scan no longer finds are resolved.
    pub fn resolve_missing(&self, found: &[String], scanned_keys: &dyn Fn(&str) -> bool) {
        let mut g = self.records.lock().unwrap();
        let mut changed = false;
        for r in g.iter_mut().filter(|r| matches!(r.status, RecordStatus::Open | RecordStatus::Unresolved)) {
            if !found.contains(&r.key) && scanned_keys(&r.key) {
                r.status = RecordStatus::Resolved;
                r.resolved_at = Some(now_ms());
                r.resolution = Some("No longer detected by a scan".into());
                changed = true;
            }
        }
        if changed {
            self.save(&g);
        }
    }

    pub fn clear(&self) {
        let mut g = self.records.lock().unwrap();
        g.retain(|r| r.status == RecordStatus::Open);
        self.save(&g);
    }
}

/// What the Doctor knows besides the scan.
pub struct Context<'a> {
    pub connected: bool,
    pub tunnel_error: Option<&'a str>,
    /// The recommended server (id, name), when Intelligence has one other than the active.
    pub recommended: Option<(String, String)>,
    pub active_server: Option<String>,
    pub failed_subscriptions: Vec<(String, String, String)>,
    pub auto_reconnect: bool,
    pub default_dns: bool,
    /// Insights from Intelligence that point at degradation.
    pub degradation: Vec<String>,
}

fn fix(f: Fix, label: &str, what: &str) -> FixOption {
    FixOption { fix: f, label: label.into(), what_happens: what.into() }
}

fn failed(r: &Report, id: &str) -> bool {
    r.get(id).map(|c| c.status == Status::Failed).unwrap_or(false)
}

fn warned(r: &Report, id: &str) -> bool {
    r.get(id).map(|c| c.status == Status::Warning).unwrap_or(false)
}

fn ev(r: &Report, id: &str) -> Vec<String> {
    r.get(id)
        .map(|c| vec![format!("{}: {}{}", c.name, c.result, if c.detail.is_empty() { String::new() } else { format!(" ({})", c.detail) })])
        .unwrap_or_default()
}

/// The problems a scan shows, most severe first.
pub fn analyze(r: &Report, cx: &Context<'_>) -> Vec<Issue> {
    let mut out: Vec<Issue> = Vec::new();
    let restart = || fix(Fix::RestartTunnel, "Restart the connection", "LoneShield disconnects and connects again with the same server and settings. Your connection drops for a few seconds.");
    let switch = |cx: &Context<'_>| {
        cx.recommended.as_ref().map(|(id, name)| {
            fix(
                Fix::SwitchServer(id.clone()),
                &format!("Switch to {name}"),
                &format!("LoneShield makes {name} the active server (recommended by Intelligence from recent measurements) and connects through it. A running connection is restarted."),
            )
        })
    };

    // Local network first: nothing else works without it.
    if failed(r, "net.adapter") || failed(r, "ip.v4") {
        out.push(Issue {
            key: "net.offline".into(),
            title: "This PC is not connected to a network".into(),
            explanation: "Windows reports no working network connection: no adapter is up, or it has no address.".into(),
            impact: "Nothing can reach the internet, with or without LoneShield.".into(),
            severity: Severity::Critical,
            guidance: Some("Connect to Wi-Fi or plug in the cable. If you are connected, turn Wi-Fi off and on, or restart the router.".into()),
            fixes: vec![],
            checks: vec!["net.adapter", "ip.v4"],
            evidence: [ev(r, "net.adapter"), ev(r, "ip.v4")].concat(),
        });
    } else if failed(r, "net.gateway") {
        out.push(Issue {
            key: "net.gateway".into(),
            title: "No route to the internet".into(),
            explanation: "Your network gives this PC no router to reach the internet through.".into(),
            impact: "Nothing can reach the internet.".into(),
            severity: Severity::Critical,
            guidance: Some("Reconnect to the network or restart the router.".into()),
            fixes: vec![],
            checks: vec!["net.gateway"],
            evidence: ev(r, "net.gateway"),
        });
    }

    if failed(r, "tun.killswitch") {
        out.push(Issue {
            key: "tun.killswitch".into(),
            title: "The kill switch is blocking your internet".into(),
            explanation: "LoneShield is disconnected, but the firewall block the kill switch sets is still in place.".into(),
            impact: "No app can reach the internet until the block is lifted.".into(),
            severity: Severity::Critical,
            guidance: None,
            fixes: vec![fix(Fix::UnlockNetwork, "Unlock the network", "LoneShield restores the Windows Firewall defaults it saved before blocking. The kill switch setting itself stays as it is.")],
            checks: vec!["tun.killswitch"],
            evidence: ev(r, "tun.killswitch"),
        });
    }

    if failed(r, "proxy.core") {
        out.push(Issue {
            key: "proxy.core".into(),
            title: "LoneShield's network core is missing or broken".into(),
            explanation: "sing-box, the core that carries your traffic, was not found or does not start.".into(),
            impact: "LoneShield cannot connect.".into(),
            severity: Severity::Critical,
            guidance: Some("Reinstall LoneShield (your servers and settings are kept), or set the path to sing-box.exe in Settings. If antivirus quarantined it, restore it.".into()),
            fixes: vec![],
            checks: vec!["proxy.core"],
            evidence: ev(r, "proxy.core"),
        });
    }

    if let Some(err) = cx.tunnel_error {
        let mut fixes = vec![restart()];
        fixes.extend(switch(cx));
        if !cx.auto_reconnect {
            fixes.push(fix(Fix::EnableAutoReconnect, "Reconnect automatically next time", "After an unexpected drop, LoneShield reconnects once on the same server by itself and tells you whether it worked. You can turn it off in Doctor."));
        }
        out.push(Issue {
            key: "tunnel.stopped".into(),
            title: "The connection stopped unexpectedly".into(),
            explanation: "The core stopped while you were connected. LoneShield restored your normal routes.".into(),
            impact: "Your traffic is no longer protected or routed; blocked sites will not open.".into(),
            severity: Severity::High,
            guidance: None,
            fixes,
            checks: vec!["proxy.session", "proxy.relay"],
            evidence: vec![err.to_string()],
        });
    }

    if failed(r, "tun.admin") {
        out.push(Issue {
            key: "tun.admin".into(),
            title: "LoneShield is not running as administrator".into(),
            explanation: "VPN and Gaming modes create a network adapter, which Windows allows only with administrator rights.".into(),
            impact: "LoneShield cannot connect in VPN or Gaming mode.".into(),
            severity: Severity::High,
            guidance: Some("Quit LoneShield and start it again, accepting the administrator prompt.".into()),
            fixes: vec![fix(Fix::UseProxyMode, "Use Proxy mode instead", "LoneShield switches to Proxy mode: no system-wide tunnel, only a local proxy at 127.0.0.1 for apps you set up. It does not need administrator rights.")],
            checks: vec!["tun.admin"],
            evidence: ev(r, "tun.admin"),
        });
    }

    if failed(r, "tun.adapter") || (cx.connected && failed(r, "tun.routes")) {
        out.push(Issue {
            key: "tun.broken".into(),
            title: "The tunnel adapter is not working".into(),
            explanation: "LoneShield is connected, but its network adapter or the routes into it are missing.".into(),
            impact: "Apps bypass LoneShield: blocked sites do not open and traffic is not routed as you set it.".into(),
            severity: Severity::High,
            guidance: None,
            fixes: vec![restart()],
            checks: vec!["tun.adapter", "tun.routes"],
            evidence: [ev(r, "tun.adapter"), ev(r, "tun.routes")].concat(),
        });
    } else if !cx.connected && failed(r, "tun.routes") {
        out.push(Issue {
            key: "tun.stale".into(),
            title: "Routes from an earlier session were left behind".into(),
            explanation: "Windows still has routes pointing at the LoneShield adapter although LoneShield is disconnected, usually after a crash.".into(),
            impact: "Some traffic may be sent nowhere, so some sites or apps may not connect.".into(),
            severity: Severity::Medium,
            guidance: None,
            fixes: vec![fix(Fix::RemoveStaleRoutes, "Remove the leftover routes", "LoneShield removes only the routes that point at its own adapter. Your other network settings are not touched.")],
            checks: vec!["tun.routes"],
            evidence: ev(r, "tun.routes"),
        });
    }

    if warned(r, "tun.conflicts") {
        out.push(Issue {
            key: "tun.conflicts".into(),
            title: "Another VPN is running".into(),
            explanation: "Another VPN or tunnel adapter is active. Two system-wide tunnels compete for the same traffic.".into(),
            impact: "Connections may fail, loop or take the wrong route.".into(),
            severity: Severity::Medium,
            guidance: Some("Close the other VPN app, or switch LoneShield to Proxy mode.".into()),
            fixes: vec![fix(Fix::UseProxyMode, "Use Proxy mode", "LoneShield switches to Proxy mode, which does not compete with other VPNs. Only apps you point at 127.0.0.1 use LoneShield. A running connection is restarted.")],
            checks: vec!["tun.conflicts"],
            evidence: ev(r, "tun.conflicts"),
        });
    }

    if failed(r, "dns.config") {
        out.push(Issue {
            key: "dns.config".into(),
            title: "DNS settings are not valid".into(),
            explanation: "One of LoneShield's DNS resolvers is not an IP address.".into(),
            impact: "LoneShield cannot connect with these settings.".into(),
            severity: Severity::High,
            guidance: None,
            fixes: vec![fix(Fix::ResetDns, "Use the default resolvers", "LoneShield sets the direct resolver to 223.5.5.5 and the proxy resolver to 1.1.1.1 over TLS. Changes apply on the next connect; a running connection is restarted.")],
            checks: vec!["dns.config"],
            evidence: ev(r, "dns.config"),
        });
    }
    if failed(r, "dns.proxy") {
        let mut fixes = vec![restart()];
        if !cx.default_dns {
            fixes.push(fix(Fix::ResetDns, "Use the default resolvers", "LoneShield sets the proxy resolver back to 1.1.1.1 over TLS and reconnects."));
        }
        out.push(Issue {
            key: "dns.poisoned".into(),
            title: "Blocked sites get the filter's address".into(),
            explanation: "While connected, names of foreign sites are answered with the filter's address instead of their real one.".into(),
            impact: "Blocked sites will not open even though you are connected.".into(),
            severity: Severity::High,
            guidance: None,
            fixes,
            checks: vec!["dns.proxy"],
            evidence: ev(r, "dns.proxy"),
        });
    }
    if failed(r, "dns.system") {
        let mut fixes = Vec::new();
        if cx.connected {
            fixes.push(restart());
        }
        out.push(Issue {
            key: "dns.down".into(),
            title: "Website names cannot be found".into(),
            explanation: if cx.connected { "DNS through LoneShield does not answer.".into() } else { "Your network's DNS does not answer.".into() },
            impact: "Sites do not open by name, even when the internet itself works.".into(),
            severity: Severity::High,
            guidance: (!cx.connected).then(|| "Restart the router, or set a public DNS (such as 1.1.1.1) in Windows network settings.".to_string()),
            fixes,
            checks: vec!["dns.system"],
            evidence: ev(r, "dns.system"),
        });
    }
    if failed(r, "dns.direct") {
        let mut fixes = Vec::new();
        if !cx.default_dns {
            fixes.push(fix(Fix::ResetDns, "Use the default resolvers", "LoneShield sets the direct resolver back to 223.5.5.5. Changes apply on the next connect; a running connection is restarted."));
        }
        out.push(Issue {
            key: "dns.direct".into(),
            title: "The resolver for Iranian sites does not answer".into(),
            explanation: "The DNS server LoneShield asks about Iranian sites did not respond.".into(),
            impact: "Iranian sites may not open while connected.".into(),
            severity: Severity::Medium,
            guidance: cx.default_dns.then(|| "The default resolver may be blocked on your network. Set another resolver in Settings › DNS.".to_string()),
            fixes,
            checks: vec!["dns.direct"],
            evidence: ev(r, "dns.direct"),
        });
    }

    if failed(r, "proxy.server") {
        out.push(Issue {
            key: "proxy.server".into(),
            title: if cx.active_server.is_none() { "No server is selected".into() } else { "The selected server's settings are not valid".into() },
            explanation: "LoneShield needs a valid server to connect through.".into(),
            impact: "LoneShield cannot connect.".into(),
            severity: Severity::High,
            guidance: Some("Choose or import a server on the Servers page.".into()),
            fixes: switch(cx).into_iter().collect(),
            checks: vec!["proxy.server"],
            evidence: ev(r, "proxy.server"),
        });
    } else if failed(r, "proxy.relay") || failed(r, "proxy.reach") {
        let mut fixes: Vec<FixOption> = switch(cx).into_iter().collect();
        fixes.push(fix(Fix::AnalyzeServers, "Test all servers", "LoneShield measures every server (five requests each) to find one that works. Your connection is not interrupted."));
        out.push(Issue {
            key: "proxy.unreachable".into(),
            title: "Your server is not responding".into(),
            explanation: "Requests through the selected server get no answer. The server may be down, blocked, or its subscription expired.".into(),
            impact: "Foreign sites will not open through this server.".into(),
            severity: Severity::High,
            guidance: Some("If every server fails, refresh your subscription or contact your provider.".into()),
            fixes,
            checks: vec!["proxy.reach", "proxy.relay"],
            evidence: [ev(r, "proxy.reach"), ev(r, "proxy.relay")].concat(),
        });
    } else if warned(r, "proxy.relay") || !cx.degradation.is_empty() {
        let mut fixes: Vec<FixOption> = switch(cx).into_iter().collect();
        fixes.push(fix(Fix::AnalyzeServers, "Compare all servers", "LoneShield measures every server so you can pick a steadier one. Your connection is not interrupted."));
        out.push(Issue {
            key: "proxy.unstable".into(),
            title: "Your server is unstable".into(),
            explanation: "Some requests through the server are lost, or its quality has dropped recently.".into(),
            impact: "Pages may stall, calls may break up and games may lag.".into(),
            severity: Severity::Medium,
            guidance: None,
            fixes,
            checks: vec!["proxy.relay"],
            evidence: [ev(r, "proxy.relay"), cx.degradation.clone()].concat(),
        });
    }

    if failed(r, "proxy.session") && cx.tunnel_error.is_none() {
        out.push(Issue {
            key: "proxy.session".into(),
            title: "The connection is stuck".into(),
            explanation: "LoneShield shows connected, but its core no longer responds.".into(),
            impact: "Traffic may stop flowing.".into(),
            severity: Severity::High,
            guidance: None,
            fixes: vec![restart()],
            checks: vec!["proxy.session"],
            evidence: ev(r, "proxy.session"),
        });
    }
    if failed(r, "proxy.interruptions") {
        let mut fixes: Vec<FixOption> = switch(cx).into_iter().collect();
        if !cx.auto_reconnect {
            fixes.push(fix(Fix::EnableAutoReconnect, "Reconnect automatically after a drop", "After an unexpected drop, LoneShield reconnects once on the same server by itself and tells you whether it worked."));
        }
        out.push(Issue {
            key: "proxy.drops".into(),
            title: "Your connection keeps dropping".into(),
            explanation: "The connection ended unexpectedly several times in the last day.".into(),
            impact: "Downloads, calls and games are interrupted.".into(),
            severity: Severity::Medium,
            guidance: None,
            fixes,
            checks: vec!["proxy.interruptions"],
            evidence: ev(r, "proxy.interruptions"),
        });
    }

    if failed(r, "route.dataset") || warned(r, "route.dataset") || failed(r, "route.live") {
        let missing = failed(r, "route.dataset");
        out.push(Issue {
            key: "route.dataset".into(),
            title: if missing { "The Iranian rule-set is missing".into() } else if failed(r, "route.live") { "Traffic is taking the wrong route".into() } else { "The Iranian rule-set is out of date".into() },
            explanation: "LoneShield uses a list of Iranian domains and addresses to decide what goes direct.".into(),
            impact: if missing { "LoneShield cannot connect.".into() } else { "Some Iranian sites may go through the proxy (slower), or foreign ones direct (blocked).".into() },
            severity: if missing { Severity::High } else { Severity::Low },
            guidance: None,
            fixes: vec![fix(Fix::UpdateDatasets, "Update the rule-set", "LoneShield downloads the latest Iranian lists and keeps the current ones as a fallback. A running connection uses them from the next connect.")],
            checks: vec!["route.dataset", "route.live"],
            evidence: [ev(r, "route.dataset"), ev(r, "route.live")].concat(),
        });
    }
    if failed(r, "route.rules") {
        out.push(Issue {
            key: "route.rules".into(),
            title: "Some of your rules are not valid".into(),
            explanation: "A custom rule has a value LoneShield cannot use.".into(),
            impact: "LoneShield refuses to connect until the rule is fixed.".into(),
            severity: Severity::High,
            guidance: Some("Open Rules and fix or remove the rules listed below.".into()),
            fixes: vec![],
            checks: vec!["route.rules"],
            evidence: ev(r, "route.rules"),
        });
    }
    if warned(r, "route.conflicts") {
        let shadowed = r.get("route.conflicts").map(|c| c.detail.contains("never applies")).unwrap_or(false);
        out.push(Issue {
            key: "route.conflicts".into(),
            title: "Some rules contradict each other".into(),
            explanation: "Two rules disagree, or a rule can never apply because an earlier one always wins.".into(),
            impact: "Traffic may not take the route you expect.".into(),
            severity: Severity::Low,
            guidance: Some("Open Rules and remove the duplicates listed below.".into()),
            fixes: if shadowed {
                vec![fix(Fix::RulesBeforeIran, "Run your rules first", "Your rules are checked before the Iranian lists, so a rule for a .ir site applies. Applies on the next connect; a running connection is restarted.")]
            } else {
                vec![]
            },
            checks: vec!["route.conflicts"],
            evidence: ev(r, "route.conflicts"),
        });
    }

    if warned(r, "ip.v6leak") {
        out.push(Issue {
            key: "ip.v6leak".into(),
            title: "IPv6 traffic goes around LoneShield".into(),
            explanation: "LoneShield's tunnel carries IPv4 only, and your network also has working IPv6.".into(),
            impact: "Apps that prefer IPv6 skip the tunnel: their traffic is not routed or protected by LoneShield.".into(),
            severity: Severity::Medium,
            guidance: Some("Turn off IPv6 for your network adapter in Windows (Network Connections › adapter › Properties › Internet Protocol Version 6), or turn on the kill switch.".into()),
            fixes: vec![],
            checks: vec!["ip.v6leak"],
            evidence: ev(r, "ip.v6leak"),
        });
    }

    if failed(r, "net.internet") && !cx.connected {
        out.push(Issue {
            key: "net.internet".into(),
            title: "The internet is not reachable".into(),
            explanation: "Even without LoneShield, well-known internet hosts do not answer.".into(),
            impact: "Nothing online works until your internet connection is back.".into(),
            severity: Severity::Critical,
            guidance: Some("Check your internet service: restart the router or contact your provider.".into()),
            fixes: vec![],
            checks: vec!["net.internet"],
            evidence: ev(r, "net.internet"),
        });
    } else if cx.connected && (failed(r, "net.internet") || failed(r, "net.https")) && !out.iter().any(|i| i.key.starts_with("proxy.") || i.key.starts_with("tun.") || i.key == "tunnel.stopped") {
        let mut fixes = vec![restart()];
        fixes.extend(switch(cx));
        out.push(Issue {
            key: "net.through_tunnel".into(),
            title: "Foreign sites do not load through LoneShield".into(),
            explanation: "LoneShield is connected, but test requests to foreign sites fail.".into(),
            impact: "Blocked sites do not open.".into(),
            severity: Severity::High,
            guidance: None,
            fixes,
            checks: vec!["net.internet", "net.https"],
            evidence: [ev(r, "net.internet"), ev(r, "net.https")].concat(),
        });
    }
    if failed(r, "net.iran") && !failed(r, "net.adapter") {
        out.push(Issue {
            key: "net.iran".into(),
            title: "Iranian sites do not load".into(),
            explanation: "An Iranian test site did not load. These go direct, outside the proxy.".into(),
            impact: "Iranian services may be unreachable.".into(),
            severity: Severity::Medium,
            guidance: Some("If foreign sites work, your local network may be blocking the direct route; try again later or restart the router.".into()),
            fixes: if cx.connected { vec![restart()] } else { vec![] },
            checks: vec!["net.iran"],
            evidence: ev(r, "net.iran"),
        });
    }

    for (id, name, err) in &cx.failed_subscriptions {
        out.push(Issue {
            key: format!("sub.{id}"),
            title: format!("Subscription \"{name}\" failed to update"),
            explanation: "The last refresh of this subscription failed; LoneShield kept its previous servers.".into(),
            impact: "Its servers may be outdated and stop working.".into(),
            severity: Severity::Low,
            guidance: None,
            fixes: vec![fix(Fix::RefreshSubscription(id.clone()), "Refresh it now", "LoneShield downloads the subscription again. The current servers are replaced only if the download works.")],
            checks: vec![],
            evidence: vec![err.clone()],
        });
    }

    out.sort_by(|a, b| b.severity.cmp(&a.severity));
    out
}

/// The Doctor keys a full scan covers (all but subscriptions and monitor-only problems).
pub fn scan_covers(key: &str) -> bool {
    !key.starts_with("sub.") && key != "monitor.unresponsive"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostics::{Category, CheckResult};
    use crate::model::Mode;

    fn report(checks: &[(&'static str, Status)]) -> Report {
        Report {
            started_at: 0,
            finished_at: 0,
            tunnel_state: "connected".into(),
            mode: Mode::Vpn,
            checks: checks
                .iter()
                .map(|(id, st)| CheckResult { id, category: Category::Proxy, name: "x", status: *st, result: String::new(), explanation: String::new(), detail: String::new(), duration_ms: None })
                .collect(),
        }
    }

    fn cx() -> Context<'static> {
        Context { connected: true, tunnel_error: None, recommended: Some(("b".into(), "Server B".into())), active_server: Some("a".into()), failed_subscriptions: vec![], auto_reconnect: false, default_dns: true, degradation: vec![] }
    }

    #[test]
    fn unreachable_server_offers_the_recommended_one() {
        let issues = analyze(&report(&[("proxy.relay", Status::Failed)]), &cx());
        let i = issues.iter().find(|i| i.key == "proxy.unreachable").expect("issue");
        assert!(i.fixes.iter().any(|f| f.fix == Fix::SwitchServer("b".into())));
        assert!(i.fixes.iter().all(|f| !f.what_happens.is_empty()));
    }

    #[test]
    fn healthy_scan_has_no_issues_and_severity_orders() {
        assert!(analyze(&report(&[("proxy.relay", Status::Passed), ("dns.system", Status::Passed)]), &cx()).is_empty());
        let issues = analyze(&report(&[("route.conflicts", Status::Warning), ("tun.killswitch", Status::Failed)]), &cx());
        assert_eq!(issues[0].key, "tun.killswitch");
    }

    #[test]
    fn history_merges_and_resolves() {
        let store = DoctorStore::empty();
        let issues = analyze(&report(&[("dns.proxy", Status::Failed)]), &cx());
        let a = store.report(&issues[0], "scan");
        let b = store.report(&issues[0], "scan");
        assert_eq!(a, b, "the same open problem is one record");
        store.resolve_missing(&[], &|k| scan_covers(k));
        assert_eq!(store.list()[0].status, RecordStatus::Resolved);
    }
}
