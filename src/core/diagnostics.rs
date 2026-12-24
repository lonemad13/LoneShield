//! Fast 5-check Quick Diagnostics & DNS Leak / Poisoning detector.
//! Uses proxy-aware HTTP clients in Proxy mode, resolves real physical DNS/interface
//! for active server probes, and returns structured details for clean EN/FA localization.

use crate::core::datasets::DatasetStatus;
use crate::core::probe::{measure_relay_delay, measure_socks5_http_rtt};
use crate::core::singbox::{PROBE_AUTH_USER, TUN_ADAPTER_NAME};
use crate::core::{ConnectionState, TunnelSnapshot};
use crate::state::{
    now_ms, AppPaths, AppSettings, ServerNode, TunnelMode, AUTO_DNS, FALLBACK_DIRECT_DNS,
};
use crate::platform::{
    can_use_tun, firewall, resolve_physical_dns, resolve_physical_interface, safe_redirect_policy,
};
use std::net::IpAddr;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckStatus {
    Pass,
    Warn,
    Fail,
    Skipped,
}

/// Structured check detail so the UI renders clean English & Persian messages without
/// embedding untranslated English sentences in backend code.
#[derive(Clone, Debug)]
pub enum DiagnosticDetail {
    Http {
        code: u16,
        ms: u64,
    },
    Error(String),
    DnsPoisoned {
        ips: String,
    },
    DnsTimeout,
    DnsPartial {
        ip: String,
        exit_ip: Option<String>,
    },
    DnsClean {
        ip: String,
        exit_ip: Option<String>,
    },
    DnsProxyRemote {
        exit_ip: Option<String>,
    },
    ActiveTunnel {
        server_name: String,
        auto_select: bool,
        urltest_count: usize,
        ms: u64,
    },
    ActiveTunnelPending {
        server_name: String,
        auto_select: bool,
        urltest_count: usize,
    },
    NoActiveServer,
    SingBoxMissing,
    ServerProbeOk {
        name: String,
        protocol: String,
        ms: u64,
    },
    ServerProbeErr {
        name: String,
        err: String,
    },
    SystemSummary {
        has_core: bool,
        datasets_ready: bool,
        admin: bool,
        kill_switch: bool,
    },
}

#[derive(Clone, Debug)]
pub struct DiagnosticCheck {
    pub id: &'static str,
    pub status: CheckStatus,
    pub latency_ms: Option<u64>,
    pub detail: DiagnosticDetail,
}

#[derive(Clone, Debug, Default)]
pub struct DiagnosticsReport {
    pub ran_at_ms: u64,
    pub public_ip: Option<String>,
    pub public_ip_country: Option<String>,
    pub checks: Vec<DiagnosticCheck>,
}

/// Returns true if an IP resolved for a public global domain (`google.com` / `youtube.com`)
/// is a known sinkhole, loopback, unspecified, link-local, or private RFC1918/ULA address.
pub fn is_dns_sinkhole_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let oct = v4.octets();
            v4.is_unspecified()
                || v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_multicast()
                || (oct[0] == 100 && (oct[1] & 0xC0) == 64)
        }
        IpAddr::V6(v6) => {
            let seg = v6.segments();
            v6.is_unspecified()
                || v6.is_loopback()
                || v6.is_multicast()
                || (seg[0] & 0xfe00) == 0xfc00
                || (seg[0] & 0xffc0) == 0xfe80
        }
    }
}

pub async fn run_quick_diagnostics(
    paths: AppPaths,
    datasets: DatasetStatus,
    settings: AppSettings,
    active_server: Option<ServerNode>,
    snapshot: TunnelSnapshot,
    probe_proxy: Option<(u16, String)>,
) -> DiagnosticsReport {
    let ua = format!("LoneShield/{}", env!("CARGO_PKG_VERSION"));
    let direct_client = reqwest::Client::builder()
        .no_proxy()
        .redirect(safe_redirect_policy(false))
        .timeout(Duration::from_secs(6))
        .user_agent(&ua)
        .build()
        .unwrap_or_default();

    let connected = snapshot.state == ConnectionState::Connected;
    let proxy_mode_connected = connected && snapshot.tunnel_mode == TunnelMode::Proxy;
    let tun_whitelist_connected = connected && snapshot.split_whitelist_active;

    // Bug fix (TECH-02): In TUN + OnlySelected (Whitelist) mode, `loneshield.exe` is NOT in
    // `split_tunnel_apps`. Route international & exit-IP diagnostic checks through our internal
    // authenticated loopback `probe-in` mixed proxy so Diagnostics reflects the real VPN tunnel!
    let intl_proxy_url = if tun_whitelist_connected {
        probe_proxy
            .as_ref()
            .map(|(port, secret)| {
                format!("http://{PROBE_AUTH_USER}:{secret}@127.0.0.1:{port}")
            })
    } else if proxy_mode_connected {
        let active_port = snapshot.active_proxy_port.unwrap_or(settings.proxy_port);
        Some(format!("http://127.0.0.1:{active_port}"))
    } else {
        None
    };

    let intl_client = intl_proxy_url
        .and_then(|url| reqwest::Proxy::all(url).ok())
        .and_then(|p| {
            reqwest::Client::builder()
                .proxy(p)
                .redirect(safe_redirect_policy(false))
                .timeout(Duration::from_secs(6))
                .user_agent(&ua)
                .build()
                .ok()
        })
        .unwrap_or_else(|| direct_client.clone());

    let (domestic, international, (dns_check, public_ip, public_ip_country), active_srv, system_core) =
        tokio::join!(
            check_http(&direct_client, "domestic", "https://www.aparat.com"),
            check_http(
                &intl_client,
                "international",
                "https://www.gstatic.com/generate_204"
            ),
            check_dns_and_exit_ip(&intl_client, proxy_mode_connected),
            check_active_server(
                &paths,
                &settings,
                active_server,
                &snapshot,
                probe_proxy.as_ref()
            ),
            check_system_core(&paths, &datasets, &settings),
        );

    DiagnosticsReport {
        ran_at_ms: now_ms(),
        public_ip,
        public_ip_country,
        checks: vec![domestic, international, dns_check, active_srv, system_core],
    }
}

async fn check_http(client: &reqwest::Client, id: &'static str, url: &str) -> DiagnosticCheck {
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
                    detail: DiagnosticDetail::Http { code, ms },
                }
            } else {
                DiagnosticCheck {
                    id,
                    status: CheckStatus::Warn,
                    latency_ms: Some(ms),
                    detail: DiagnosticDetail::Http { code, ms },
                }
            }
        }
        Err(e) => DiagnosticCheck {
            id,
            status: CheckStatus::Fail,
            latency_ms: None,
            detail: DiagnosticDetail::Error(compact_err(&e.to_string())),
        },
    }
}

async fn check_dns_and_exit_ip(
    intl_client: &reqwest::Client,
    proxy_mode_connected: bool,
) -> (DiagnosticCheck, Option<String>, Option<String>) {
    let started = Instant::now();
    let mut poisoned_ips: Vec<String> = Vec::new();
    let mut resolved_ips: Vec<String> = Vec::new();
    let mut failed_hosts = 0usize;
    let hosts = ["www.google.com:443", "www.youtube.com:443"];

    for host in hosts {
        match tokio::time::timeout(Duration::from_secs(4), tokio::net::lookup_host(host)).await {
            Ok(Ok(addrs)) => {
                let mut got_any = false;
                for sa in addrs {
                    got_any = true;
                    let ip = sa.ip();
                    let s = ip.to_string();
                    if is_dns_sinkhole_ip(ip) && !poisoned_ips.contains(&s) {
                        poisoned_ips.push(s.clone());
                    }
                    if !resolved_ips.contains(&s) {
                        resolved_ips.push(s);
                    }
                }
                if !got_any {
                    failed_hosts += 1;
                }
            }
            _ => {
                failed_hosts += 1;
            }
        }
    }
    let ms = started.elapsed().as_millis() as u64;

    // Fetch BOTH exit IP and ISO country code so Diagnostics never leaves Home's flag stale (UI-19).
    let (mut public_ip, mut public_ip_country) = (None, None);
    if let Ok(resp) = intl_client
        .get("https://api.country.is/")
        .timeout(Duration::from_secs(4))
        .send()
        .await
    {
        if resp.status().is_success() {
            if let Ok(val) = resp.json::<serde_json::Value>().await {
                if let Some(ip) = val
                    .get("ip")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| s.parse::<IpAddr>().is_ok())
                {
                    public_ip = Some(ip.to_string());
                    public_ip_country = val
                        .get("country")
                        .and_then(|v| v.as_str())
                        .map(|c| c.trim().to_ascii_uppercase())
                        .filter(|c| c.len() == 2 && c.bytes().all(|b| b.is_ascii_alphabetic()));
                }
            }
        }
    }
    if public_ip.is_none() {
        public_ip = match intl_client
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
    }

    let check = if !poisoned_ips.is_empty() {
        // Only in Proxy mode does OS `lookup_host` legitimately hit the local ISP resolver while
        // proxied browsers resolve remotely through sing-box. In TUN mode (including OnlySelected),
        // poisoned OS DNS is a real leak/failure and must be flagged!
        if proxy_mode_connected && public_ip.is_some() {
            DiagnosticCheck {
                id: "dns_integrity",
                status: CheckStatus::Pass,
                latency_ms: Some(ms),
                detail: DiagnosticDetail::DnsProxyRemote {
                    exit_ip: public_ip.clone(),
                },
            }
        } else {
            DiagnosticCheck {
                id: "dns_integrity",
                status: CheckStatus::Fail,
                latency_ms: Some(ms),
                detail: DiagnosticDetail::DnsPoisoned {
                    ips: poisoned_ips.join(", "),
                },
            }
        }
    } else if resolved_ips.is_empty() {
        if proxy_mode_connected && public_ip.is_some() {
            DiagnosticCheck {
                id: "dns_integrity",
                status: CheckStatus::Pass,
                latency_ms: Some(ms),
                detail: DiagnosticDetail::DnsProxyRemote {
                    exit_ip: public_ip.clone(),
                },
            }
        } else {
            DiagnosticCheck {
                id: "dns_integrity",
                status: CheckStatus::Fail,
                latency_ms: None,
                detail: DiagnosticDetail::DnsTimeout,
            }
        }
    } else if failed_hosts > 0 {
        if proxy_mode_connected && public_ip.is_some() {
            DiagnosticCheck {
                id: "dns_integrity",
                status: CheckStatus::Pass,
                latency_ms: Some(ms),
                detail: DiagnosticDetail::DnsProxyRemote {
                    exit_ip: public_ip.clone(),
                },
            }
        } else {
            DiagnosticCheck {
                id: "dns_integrity",
                status: CheckStatus::Warn,
                latency_ms: Some(ms),
                detail: DiagnosticDetail::DnsPartial {
                    ip: resolved_ips.first().cloned().unwrap_or_default(),
                    exit_ip: public_ip.clone(),
                },
            }
        }
    } else {
        DiagnosticCheck {
            id: "dns_integrity",
            status: CheckStatus::Pass,
            latency_ms: Some(ms),
            detail: DiagnosticDetail::DnsClean {
                ip: resolved_ips.first().cloned().unwrap_or_default(),
                exit_ip: public_ip.clone(),
            },
        }
    };

    (check, public_ip, public_ip_country)
}

async fn check_active_server(
    paths: &AppPaths,
    settings: &AppSettings,
    active_server: Option<ServerNode>,
    snapshot: &TunnelSnapshot,
    probe_proxy: Option<&(u16, String)>,
) -> DiagnosticCheck {
    if snapshot.state == ConnectionState::Connected {
        // Perform a LIVE end-to-end relay check through the running tunnel's `probe-in` inbound
        // instead of trusting a potentially stale cached `snapshot.latency_ms`.
        if let Some((port, secret)) = probe_proxy {
            return match measure_socks5_http_rtt(
                *port,
                Some((PROBE_AUTH_USER, secret.as_str())),
                &settings.ping_test_url,
            )
            .await
            {
                Ok(ms) => DiagnosticCheck {
                    id: "active_server",
                    status: CheckStatus::Pass,
                    latency_ms: Some(ms),
                    detail: DiagnosticDetail::ActiveTunnel {
                        server_name: snapshot.server_name.clone(),
                        auto_select: snapshot.auto_select_active,
                        urltest_count: snapshot.urltest_count,
                        ms,
                    },
                },
                Err(e) => DiagnosticCheck {
                    id: "active_server",
                    status: CheckStatus::Fail,
                    latency_ms: None,
                    detail: DiagnosticDetail::ServerProbeErr {
                        name: if snapshot.server_name.is_empty() {
                            "Auto".into()
                        } else {
                            snapshot.server_name.clone()
                        },
                        err: compact_err(&e),
                    },
                },
            };
        }
        if let Some(ms) = snapshot.latency_ms {
            return DiagnosticCheck {
                id: "active_server",
                status: CheckStatus::Pass,
                latency_ms: Some(ms),
                detail: DiagnosticDetail::ActiveTunnel {
                    server_name: snapshot.server_name.clone(),
                    auto_select: snapshot.auto_select_active,
                    urltest_count: snapshot.urltest_count,
                    ms,
                },
            };
        }
        if snapshot.auto_select_active {
            return DiagnosticCheck {
                id: "active_server",
                status: CheckStatus::Warn,
                latency_ms: None,
                detail: DiagnosticDetail::ActiveTunnelPending {
                    server_name: snapshot.server_name.clone(),
                    auto_select: true,
                    urltest_count: snapshot.urltest_count,
                },
            };
        }
    }

    let Some(node) = active_server else {
        return DiagnosticCheck {
            id: "active_server",
            status: CheckStatus::Skipped,
            latency_ms: None,
            detail: DiagnosticDetail::NoActiveServer,
        };
    };

    let Some(singbox) = paths.find_singbox(&settings.singbox_path) else {
        return DiagnosticCheck {
            id: "active_server",
            status: CheckStatus::Fail,
            latency_ms: None,
            detail: DiagnosticDetail::SingBoxMissing,
        };
    };

    let need_auto_dns = settings.direct_dns.trim().eq_ignore_ascii_case(AUTO_DNS);
    let tun_active = snapshot.state.is_active() && snapshot.tunnel_mode.uses_tun();
    let custom_dns = settings.direct_dns.trim().to_string();

    let (direct_dns, physical_iface) = tokio::task::spawn_blocking(move || {
        let dns = if need_auto_dns {
            resolve_physical_dns(TUN_ADAPTER_NAME)
                .unwrap_or_else(|| FALLBACK_DIRECT_DNS.to_string())
        } else {
            custom_dns
        };
        let iface = if tun_active {
            resolve_physical_interface(TUN_ADAPTER_NAME)
        } else {
            None
        };
        (dns, iface)
    })
    .await
    .unwrap_or_else(|_| (FALLBACK_DIRECT_DNS.to_string(), None));

    match measure_relay_delay(
        &singbox,
        &paths.runtime_dir,
        &node,
        &direct_dns,
        settings.tls_fragment_default,
        physical_iface.as_deref(),
        &settings.ping_test_url,
    )
    .await
    {
        Ok(ms) => DiagnosticCheck {
            id: "active_server",
            status: CheckStatus::Pass,
            latency_ms: Some(ms),
            detail: DiagnosticDetail::ServerProbeOk {
                name: node.name,
                protocol: node.protocol.protocol_label().to_string(),
                ms,
            },
        },
        Err(e) => DiagnosticCheck {
            id: "active_server",
            status: CheckStatus::Fail,
            latency_ms: None,
            detail: DiagnosticDetail::ServerProbeErr {
                name: node.name,
                err: compact_err(&e),
            },
        },
    }
}

async fn check_system_core(
    paths: &AppPaths,
    ds: &DatasetStatus,
    settings: &AppSettings,
) -> DiagnosticCheck {
    let core_exe = paths.find_singbox(&settings.singbox_path);
    let has_core = core_exe.is_some();
    let admin = can_use_tun(core_exe.as_deref());
    let ks_file = paths.killswitch_file();
    let ks = tokio::task::spawn_blocking(move || firewall::is_active(&ks_file))
        .await
        .unwrap_or(false);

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
        detail: DiagnosticDetail::SystemSummary {
            has_core,
            datasets_ready: ds.ready,
            admin,
            kill_switch: ks,
        },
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
    fn sinkhole_ip_detector_catches_iran_dns_poisoning_and_bogons() {
        assert!(is_dns_sinkhole_ip("10.10.34.35".parse().unwrap()));
        assert!(is_dns_sinkhole_ip("10.10.34.36".parse().unwrap()));
        assert!(is_dns_sinkhole_ip("0.0.0.0".parse().unwrap()));
        assert!(is_dns_sinkhole_ip("127.0.0.1".parse().unwrap()));
        assert!(is_dns_sinkhole_ip("::1".parse().unwrap()));
        assert!(is_dns_sinkhole_ip("::".parse().unwrap()));
        assert!(!is_dns_sinkhole_ip("142.250.185.46".parse().unwrap()));
        assert!(!is_dns_sinkhole_ip("1.1.1.1".parse().unwrap()));
    }
}
