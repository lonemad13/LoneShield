//! Fast 5-check Quick Diagnostics & DNS Leak / Poisoning detector.

use crate::core::datasets::DatasetStatus;
use crate::core::probe::measure_relay_delay;
use crate::core::{ConnectionState, TunnelSnapshot};
use crate::state::{now_ms, AppPaths, AppSettings, ServerNode, AUTO_DNS, FALLBACK_DIRECT_DNS};
use crate::win::{firewall, is_elevated};
use std::net::IpAddr;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckStatus {
    Pass,
    Warn,
    Fail,
    Skipped,
}

#[derive(Clone, Debug)]
pub struct DiagnosticCheck {
    pub id: &'static str,
    pub status: CheckStatus,
    pub latency_ms: Option<u64>,
    pub detail: String,
}

#[derive(Clone, Debug, Default)]
pub struct DiagnosticsReport {
    #[allow(dead_code)]
    pub ran_at_ms: u64,
    pub public_ip: Option<String>,
    pub checks: Vec<DiagnosticCheck>,
}

/// Returns true if an IP falls inside Iran's known DNS sinkhole subnet `10.10.34.0/24`.
pub fn is_dns_sinkhole_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let oct = v4.octets();
            oct[0] == 10 && oct[1] == 10 && oct[2] == 34
        }
        IpAddr::V6(_) => false,
    }
}

pub async fn run_quick_diagnostics(
    paths: AppPaths,
    datasets: DatasetStatus,
    settings: AppSettings,
    active_server: Option<ServerNode>,
    snapshot: TunnelSnapshot,
) -> DiagnosticsReport {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(6))
        .user_agent(format!("LoneShield/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .unwrap_or_default();

    let (domestic, international, (dns_check, public_ip), active_srv, system_core) = tokio::join!(
        check_http(&client, "domestic", "https://www.aparat.com"),
        check_http(&client, "international", "https://www.gstatic.com/generate_204"),
        check_dns_and_exit_ip(&client),
        check_active_server(&paths, &settings, active_server, &snapshot),
        check_system_core(&paths, &datasets, &settings),
    );

    DiagnosticsReport {
        ran_at_ms: now_ms(),
        public_ip,
        checks: vec![domestic, international, dns_check, active_srv, system_core],
    }
}

async fn check_http(
    client: &reqwest::Client,
    id: &'static str,
    url: &str,
) -> DiagnosticCheck {
    let started = Instant::now();
    match client.get(url).send().await {
        Ok(resp) => {
            let ms = started.elapsed().as_millis() as u64;
            let code = resp.status().as_u16();
            if resp.status().is_success() || resp.status().is_redirection() {
                DiagnosticCheck {
                    id,
                    status: CheckStatus::Pass,
                    latency_ms: Some(ms),
                    detail: format!("HTTP {code} ({ms} ms)"),
                }
            } else {
                DiagnosticCheck {
                    id,
                    status: CheckStatus::Warn,
                    latency_ms: Some(ms),
                    detail: format!("HTTP {code} ({ms} ms)"),
                }
            }
        }
        Err(e) => DiagnosticCheck {
            id,
            status: CheckStatus::Fail,
            latency_ms: None,
            detail: compact_err(&e.to_string()),
        },
    }
}

async fn check_dns_and_exit_ip(client: &reqwest::Client) -> (DiagnosticCheck, Option<String>) {
    let started = Instant::now();
    let mut poisoned = false;
    let mut resolved_ips: Vec<String> = Vec::new();

    for host in ["www.google.com:443", "www.youtube.com:443"] {
        if let Ok(Ok(addrs)) = tokio::time::timeout(
            Duration::from_secs(4),
            tokio::net::lookup_host(host),
        )
        .await
        {
            for sa in addrs.take(2) {
                let ip = sa.ip();
                if is_dns_sinkhole_ip(ip) {
                    poisoned = true;
                }
                let s = ip.to_string();
                if !resolved_ips.contains(&s) {
                    resolved_ips.push(s);
                }
            }
        }
    }
    let ms = started.elapsed().as_millis() as u64;

    let public_ip = match client
        .get("https://api.ipify.org")
        .timeout(Duration::from_secs(5))
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => r
            .text()
            .await
            .ok()
            .map(|t| t.trim().to_string())
            .filter(|t| t.parse::<IpAddr>().is_ok()),
        _ => None,
    };

    let check = if poisoned {
        DiagnosticCheck {
            id: "dns_integrity",
            status: CheckStatus::Fail,
            latency_ms: Some(ms),
            detail: format!(
                "ISP DNS poisoning detected (10.10.34.x): {}",
                resolved_ips.join(", ")
            ),
        }
    } else if resolved_ips.is_empty() {
        DiagnosticCheck {
            id: "dns_integrity",
            status: CheckStatus::Fail,
            latency_ms: None,
            detail: "DNS resolution timed out for google.com / youtube.com".into(),
        }
    } else {
        let exit_str = public_ip
            .as_deref()
            .map(|ip| format!(" | Exit IP: {ip}"))
            .unwrap_or_default();
        DiagnosticCheck {
            id: "dns_integrity",
            status: CheckStatus::Pass,
            latency_ms: Some(ms),
            detail: format!("Clean DNS ({}){exit_str}", resolved_ips.first().cloned().unwrap_or_default()),
        }
    };

    (check, public_ip)
}

async fn check_active_server(
    paths: &AppPaths,
    settings: &AppSettings,
    active_server: Option<ServerNode>,
    snapshot: &TunnelSnapshot,
) -> DiagnosticCheck {
    if snapshot.state == ConnectionState::Connected {
        if let Some(ms) = snapshot.latency_ms {
            return DiagnosticCheck {
                id: "active_server",
                status: CheckStatus::Pass,
                latency_ms: Some(ms),
                detail: format!("{} — active tunnel ({ms} ms)", snapshot.server_name),
            };
        }
    }

    let Some(node) = active_server else {
        return DiagnosticCheck {
            id: "active_server",
            status: CheckStatus::Skipped,
            latency_ms: None,
            detail: "No active server selected".into(),
        };
    };

    let Some(singbox) = paths.find_singbox(&settings.singbox_path) else {
        return DiagnosticCheck {
            id: "active_server",
            status: CheckStatus::Fail,
            latency_ms: None,
            detail: "sing-box.exe not found".into(),
        };
    };

    let direct_dns = if settings.direct_dns.eq_ignore_ascii_case(AUTO_DNS) {
        FALLBACK_DIRECT_DNS.to_string()
    } else {
        settings.direct_dns.clone()
    };

    match measure_relay_delay(
        &singbox,
        &paths.runtime_dir,
        &node,
        &direct_dns,
        settings.tls_fragment_default,
    )
    .await
    {
        Ok(ms) => DiagnosticCheck {
            id: "active_server",
            status: CheckStatus::Pass,
            latency_ms: Some(ms),
            detail: format!("{} ({}) — {ms} ms", node.name, node.protocol.protocol_label()),
        },
        Err(e) => DiagnosticCheck {
            id: "active_server",
            status: CheckStatus::Fail,
            latency_ms: None,
            detail: format!("{} — {}", node.name, compact_err(&e)),
        },
    }
}

async fn check_system_core(
    paths: &AppPaths,
    ds: &DatasetStatus,
    settings: &AppSettings,
) -> DiagnosticCheck {
    let has_core = paths.find_singbox(&settings.singbox_path).is_some();
    let admin = is_elevated();
    let ks = firewall::is_active(&paths.killswitch_file());

    let mut notes = Vec::new();
    notes.push(if has_core {
        "sing-box: OK"
    } else {
        "sing-box: MISSING"
    });
    notes.push(if ds.ready {
        "Iran GeoIP/GeoSite: OK"
    } else {
        "Iran GeoIP/GeoSite: missing"
    });
    notes.push(if admin {
        "Admin: Yes"
    } else {
        "Admin: No (Proxy mode only)"
    });
    if ks {
        notes.push("Kill Switch: Engaged");
    }

    let status = if !has_core {
        CheckStatus::Fail
    } else if !ds.ready || (settings.tunnel_mode.uses_tun() && !admin) {
        CheckStatus::Warn
    } else {
        CheckStatus::Pass
    };

    DiagnosticCheck {
        id: "system_core",
        status,
        latency_ms: None,
        detail: notes.join(" · "),
    }
}

fn compact_err(s: &str) -> String {
    let clean = s.lines().next().unwrap_or(s).trim();
    if clean.len() > 140 {
        let mut end = 140;
        while end > 0 && !clean.is_char_boundary(end) {
            end -= 1;
        }
        format!("{}…", &clean[..end])
    } else {
        clean.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sinkhole_ip_detector_catches_iran_dns_poisoning() {
        assert!(is_dns_sinkhole_ip("10.10.34.35".parse().unwrap()));
        assert!(is_dns_sinkhole_ip("10.10.34.36".parse().unwrap()));
        assert!(!is_dns_sinkhole_ip("142.250.185.46".parse().unwrap()));
        assert!(!is_dns_sinkhole_ip("1.1.1.1".parse().unwrap()));
    }
}
