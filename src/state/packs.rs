//! Built-in one-click routing rule packs (AdBlock, AI Tools, Developer Tools, Gaming Stores)
//! plus a fast deterministic Route Tester mirroring sing-box 1.14 rule precedence.

use crate::state::{
    AppSplitMode, RoutingMode, RoutingRule, RuleAction, RuleKind, RulePriority, TunnelMode,
};
use std::net::IpAddr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuiltinPack {
    pub id: &'static str,
    pub action: RuleAction,
    pub suffixes: &'static [&'static str],
    pub processes: &'static [&'static str],
}

impl BuiltinPack {
    pub fn item_count(&self) -> usize {
        self.suffixes.len() + self.processes.len()
    }
}

pub const BUILTIN_PACKS: &[BuiltinPack] = &[
    BuiltinPack {
        id: "iran_apps",
        action: RuleAction::Direct,
        suffixes: &[
            "eitaa.com",
            "bale.ai",
            "igap.net",
            "skyroom.online",
            "digikala.com",
            "aparat.com",
            "filimo.com",
            "telewebion.com",
            "torob.com",
            "varzesh3.com",
            "sheypoor.com",
            "arvancloud.com",
            "fidibo.com",
            "taaghche.com",
            "neshan.org",
            "digiato.com",
            "yasdl.com",
            "downloadha.com",
            "softgozar.com",
            "p30world.com",
            "sarzamindownload.com",
        ],
        #[cfg(windows)]
        processes: &[
            "eitaa.exe",
            "bale.exe",
            "rubika.exe",
            "soroushplus.exe",
            "soroush.exe",
            "igap.exe",
            "gap.exe",
            "shad.exe",
            "skyroom.exe",
            "aparat.exe",
            "filimo.exe",
            "namava.exe",
            "telewebion.exe",
            "digikala.exe",
            "snapp.exe",
            "tapsi.exe",
            "divar.exe",
            "sheypoor.exe",
            "nobitex.exe",
            "wallex.exe",
            "ramzinex.exe",
            "mofid.exe",
            "easytrader.exe",
            "blubank.exe",
        ],
        #[cfg(not(windows))]
        processes: &[
            "eitaa",
            "eitaa-desktop",
            "bale",
            "rubika",
            "soroushplus",
            "soroush",
            "igap",
            "gap",
            "shad",
            "skyroom",
            "aparat",
            "filimo",
            "namava",
            "telewebion",
            "digikala",
            "snapp",
            "tapsi",
            "divar",
            "sheypoor",
            "nobitex",
            "wallex",
            "ramzinex",
            "mofid",
            "easytrader",
            "blubank",
        ],
    },
    BuiltinPack {
        id: "adblock",
        action: RuleAction::Block,
        suffixes: &[
            "doubleclick.net",
            "googlesyndication.com",
            "googleadservices.com",
            "adservice.google.com",
            "pagead2.googlesyndication.com",
            "taboola.com",
            "outbrain.com",
            "adnxs.com",
            "adsrvr.org",
            "criteo.com",
            "yektanet.com",
            "sabavision.com",
            "tapsell.ir",
            "najva.com",
            "hotjar.com",
            "mixpanel.com",
        ],
        processes: &[],
    },
    BuiltinPack {
        id: "ai",
        action: RuleAction::Proxy,
        suffixes: &[
            "openai.com",
            "chatgpt.com",
            "oaistatic.com",
            "oaiusercontent.com",
            "anthropic.com",
            "claude.ai",
            "gemini.google.com",
            "aistudio.google.com",
            "generativelanguage.googleapis.com",
            "perplexity.ai",
            "x.ai",
            "grok.com",
            "cursor.sh",
            "cursor.com",
            "huggingface.co",
            "poe.com",
            "midjourney.com",
        ],
        processes: &[],
    },
    BuiltinPack {
        id: "dev",
        action: RuleAction::Proxy,
        suffixes: &[
            "github.com",
            "githubusercontent.com",
            "githubassets.com",
            "gitlab.com",
            "docker.io",
            "docker.com",
            "npmjs.org",
            "npmjs.com",
            "crates.io",
            "rust-lang.org",
            "pypi.org",
            "pythonhosted.org",
            "golang.org",
            "pkg.go.dev",
            "stackoverflow.com",
            "vercel.com",
            "cloudflare.com",
            "jetbrains.com",
        ],
        processes: &[],
    },
    BuiltinPack {
        id: "gaming_stores",
        action: RuleAction::Proxy,
        suffixes: &[
            "steampowered.com",
            "steamcommunity.com",
            "steamstatic.com",
            "epicgames.com",
            "unrealengine.com",
            "ea.com",
            "origin.com",
            "battle.net",
            "blizzard.com",
            "riotgames.com",
            "ubisoft.com",
            "playstation.com",
            "xboxlive.com",
        ],
        processes: &[],
    },
];

/// Expands enabled built-in packs into concrete `RoutingRule` items after user custom rules.
pub fn expand_effective_rules(
    user_rules: &[RoutingRule],
    enabled_packs: &[String],
) -> Vec<RoutingRule> {
    let mut out: Vec<RoutingRule> = user_rules.to_vec();
    for pack in BUILTIN_PACKS {
        if enabled_packs.iter().any(|id| id == pack.id) {
            for &suffix in pack.suffixes {
                out.push(RoutingRule {
                    id: format!("pack:{}:{}", pack.id, suffix),
                    kind: RuleKind::DomainSuffix,
                    value: suffix.to_string(),
                    action: pack.action,
                    enabled: true,
                    program: None,
                });
            }
            for &proc_name in pack.processes {
                out.push(RoutingRule {
                    id: format!("pack:{}:{}", pack.id, proc_name),
                    kind: RuleKind::ProcessName,
                    value: proc_name.to_string(),
                    action: pack.action,
                    enabled: true,
                    program: None,
                });
            }
        }
    }
    out
}

/// Structured match reason for clean English/Persian UI localization.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RouteMatchReason {
    GamingBypass(String),
    PrivateIp,
    Ipv6LeakBlock,
    PackRule { pack_id: String, value: String },
    CustomRule(String),
    IranTld,
    SplitTunnelProxy(String),
    SplitTunnelBypass,
    GlobalDefault,
    SmartDefault,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouteTestResult {
    pub action: RuleAction,
    pub reason: RouteMatchReason,
}

/// Extracts a clean lowercase hostname or canonical IP (stripping any scheme, `user:pass@`,
/// optional `:port`, and unwrapping IPv4-mapped IPv6 like `::ffff:192.168.1.1`).
fn extract_query_host(query: &str) -> String {
    let lower = query.trim().to_ascii_lowercase();
    let no_scheme = match lower.split_once("://") {
        Some((_, rest)) => rest,
        None => lower.as_str(),
    };
    let raw_authority = no_scheme.split(['/', '?', '#']).next().unwrap_or("");
    let authority = match raw_authority.rsplit_once('@') {
        Some((_, h)) => h,
        None => raw_authority,
    };

    let candidate = if let Some(rest) = authority.strip_prefix('[') {
        if let Some(end) = rest.find(']') {
            rest[..end].trim()
        } else {
            authority
        }
    } else if authority.parse::<IpAddr>().is_ok() {
        authority
    } else {
        match authority.rsplit_once(':') {
            Some((h, port)) if !h.contains(':') && port.chars().all(|c| c.is_ascii_digit()) => h,
            _ => authority,
        }
    };

    if let Ok(ip) = candidate.parse::<IpAddr>() {
        return canonicalize_ip(ip).to_string();
    }
    candidate.trim_matches('.').to_string()
}

fn canonicalize_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => IpAddr::V4(v4),
            None => IpAddr::V6(v6),
        },
        other => other,
    }
}

/// Deterministic fast route simulator mirroring `singbox::compile_tunnel_config` precedence.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_route(
    query: &str,
    process: Option<&str>,
    tunnel_mode: TunnelMode,
    block_ipv6_leaks: bool,
    routing_mode: RoutingMode,
    rule_priority: RulePriority,
    user_rules: &[RoutingRule],
    enabled_packs: &[String],
    games: &[String],
    app_split_mode: AppSplitMode,
    split_tunnel_apps: &[String],
) -> RouteTestResult {
    let cleaned = extract_query_host(query);
    let proc_lower = process
        .and_then(|p| p.trim().rsplit(['\\', '/']).next())
        .map(|p| p.trim().to_ascii_lowercase())
        .filter(|p| !p.is_empty());

    // 1. Gaming bypass (only active when TunnelMode::Gaming is selected)
    if tunnel_mode == TunnelMode::Gaming {
        if let Some(p) = &proc_lower {
            if games.iter().any(|g| g.eq_ignore_ascii_case(p)) {
                return RouteTestResult {
                    action: RuleAction::Direct,
                    reason: RouteMatchReason::GamingBypass(p.clone()),
                };
            }
        }
    }

    // 2. Private / LAN IP literal
    let parsed_ip = cleaned.parse::<IpAddr>().ok().map(canonicalize_ip);
    if let Some(ip) = parsed_ip {
        if is_private_ip(ip) {
            return RouteTestResult {
                action: RuleAction::Direct,
                reason: RouteMatchReason::PrivateIp,
            };
        }
        // 3. Public IPv6 leak block in TUN modes
        if ip.is_ipv6() && tunnel_mode.uses_tun() && block_ipv6_leaks {
            return RouteTestResult {
                action: RuleAction::Block,
                reason: RouteMatchReason::Ipv6LeakBlock,
            };
        }
    }

    let effective = expand_effective_rules(user_rules, enabled_packs);
    let split_whitelist_active =
        app_split_mode == AppSplitMode::OnlySelected && !split_tunnel_apps.is_empty();
    let is_whitelisted_proc = proc_lower
        .as_deref()
        .is_some_and(|p| split_tunnel_apps.iter().any(|a| a.eq_ignore_ascii_case(p)));

    // Block rules (custom + AdBlock pack) always apply first across all modes.
    if let Some(hit) = match_rules(&effective, &cleaned, parsed_ip, proc_lower.as_deref(), true) {
        return hit;
    }

    // In Whitelist Split Tunneling mode (`OnlySelected`), non-whitelisted processes go DIRECT
    // immediately (so `ai`/`dev`/`gaming_stores` packs & unscoped Proxy rules never proxy unselected apps!).
    if split_whitelist_active && !is_whitelisted_proc {
        return RouteTestResult {
            action: RuleAction::Direct,
            reason: RouteMatchReason::SplitTunnelBypass,
        };
    }

    if routing_mode == RoutingMode::Global {
        // Honor explicit user custom rules (Direct/Proxy/Block) in Global mode (matching AllApps Split Tunneling).
        if let Some(hit) = match_rules(user_rules, &cleaned, parsed_ip, proc_lower.as_deref(), false)
        {
            return hit;
        }
        if split_whitelist_active {
            return RouteTestResult {
                action: RuleAction::Proxy,
                reason: RouteMatchReason::SplitTunnelProxy(
                    proc_lower.unwrap_or_default(),
                ),
            };
        }
        return RouteTestResult {
            action: RuleAction::Proxy,
            reason: RouteMatchReason::GlobalDefault,
        };
    }

    // In Smart + OnlySelected, ignore default `iran_apps` process rules for explicitly whitelisted apps!
    let effective_smart: Vec<RoutingRule> = if split_whitelist_active && is_whitelisted_proc {
        effective
            .into_iter()
            .filter(|r| {
                !(r.id.starts_with("pack:iran_apps:") && r.kind == RuleKind::ProcessName)
            })
            .collect()
    } else {
        effective
    };

    let check_iran = || -> Option<RouteTestResult> {
        if cleaned == "ir" || cleaned.ends_with(".ir") {
            return Some(RouteTestResult {
                action: RuleAction::Direct,
                reason: RouteMatchReason::IranTld,
            });
        }
        None
    };

    match rule_priority {
        RulePriority::BeforeIran => {
            if let Some(hit) = match_rules(
                &effective_smart,
                &cleaned,
                parsed_ip,
                proc_lower.as_deref(),
                false,
            ) {
                return hit;
            }
            if let Some(ir) = check_iran() {
                return ir;
            }
        }
        RulePriority::AfterIran => {
            if let Some(ir) = check_iran() {
                return ir;
            }
            if let Some(hit) = match_rules(
                &effective_smart,
                &cleaned,
                parsed_ip,
                proc_lower.as_deref(),
                false,
            ) {
                return hit;
            }
        }
    }

    if split_whitelist_active {
        return RouteTestResult {
            action: RuleAction::Proxy,
            reason: RouteMatchReason::SplitTunnelProxy(proc_lower.unwrap_or_default()),
        };
    }

    RouteTestResult {
        action: RuleAction::Proxy,
        reason: RouteMatchReason::SmartDefault,
    }
}

fn match_rules(
    rules: &[RoutingRule],
    host: &str,
    ip: Option<IpAddr>,
    process: Option<&str>,
    block_only: bool,
) -> Option<RouteTestResult> {
    for r in rules.iter().filter(|r| r.enabled) {
        if block_only && r.action != RuleAction::Block {
            continue;
        }
        if let Some(req_prog) = &r.program {
            if process.is_none_or(|p| !p.eq_ignore_ascii_case(req_prog)) {
                continue;
            }
        }
        let matched = match r.kind {
            RuleKind::Domain => !host.is_empty() && host.eq_ignore_ascii_case(&r.value),
            RuleKind::DomainSuffix => {
                !host.is_empty()
                    && (host.eq_ignore_ascii_case(&r.value)
                        || host.ends_with(&format!(".{}", r.value.to_ascii_lowercase())))
            }
            RuleKind::Ip => ip.is_some_and(|addr| {
                r.value
                    .parse::<IpAddr>()
                    .ok()
                    .map(canonicalize_ip)
                    .is_some_and(|rule_ip| rule_ip == addr)
            }),
            RuleKind::Cidr => ip.is_some_and(|addr| ip_in_cidr(addr, &r.value)),
            RuleKind::ProcessName => process.is_some_and(|p| p.eq_ignore_ascii_case(&r.value)),
        };
        if matched {
            let reason = if let Some(rest) = r.id.strip_prefix("pack:") {
                let pack_id = rest.split(':').next().unwrap_or("pack").to_string();
                RouteMatchReason::PackRule {
                    pack_id,
                    value: r.value.clone(),
                }
            } else {
                RouteMatchReason::CustomRule(r.value.clone())
            };
            return Some(RouteTestResult {
                action: r.action,
                reason,
            });
        }
    }
    None
}

fn is_private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let oct = v4.octets();
            v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_multicast()
                || oct[0] == 0
                || (oct[0] == 100 && (oct[1] & 0xC0) == 64)
        }
        IpAddr::V6(v6) => {
            let seg = v6.segments();
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (seg[0] & 0xfe00) == 0xfc00
                || (seg[0] & 0xffc0) == 0xfe80
        }
    }
}

fn ip_in_cidr(ip: IpAddr, cidr: &str) -> bool {
    let Some((net_str, prefix_str)) = cidr.split_once('/') else {
        return false;
    };
    let Ok(prefix) = prefix_str.parse::<u32>() else {
        return false;
    };
    match (ip, net_str.parse::<IpAddr>()) {
        (IpAddr::V4(a), Ok(IpAddr::V4(n))) if prefix <= 32 => {
            let mask = if prefix == 0 { 0 } else { !0u32 << (32 - prefix) };
            (u32::from(a) & mask) == (u32::from(n) & mask)
        }
        (IpAddr::V6(a), Ok(IpAddr::V6(n))) if prefix <= 128 => {
            let mask = if prefix == 0 {
                0
            } else {
                !0u128 << (128 - prefix)
            };
            (u128::from(a) & mask) == (u128::from(n) & mask)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_tester_evaluates_packs_ipv6_gaming_and_priority() {
        let res_ad = evaluate_route(
            "HTTPS://ads.doubleclick.net/track?a=1",
            None,
            TunnelMode::Vpn,
            true,
            RoutingMode::Smart,
            RulePriority::AfterIran,
            &[],
            &["adblock".into()],
            &[],
            AppSplitMode::AllApps,
            &[],
        );
        assert_eq!(res_ad.action, RuleAction::Block);

        // Iranian ad tracker blocked even under AfterIran
        let res_ir_ad = evaluate_route(
            "api.tapsell.ir",
            None,
            TunnelMode::Vpn,
            true,
            RoutingMode::Smart,
            RulePriority::AfterIran,
            &[],
            &["adblock".into()],
            &[],
            AppSplitMode::AllApps,
            &[],
        );
        assert_eq!(res_ir_ad.action, RuleAction::Block);

        // Bare IPv6 public address blocked when block_ipv6_leaks is true in TUN mode
        let res_v6 = evaluate_route(
            "2606:4700:4700::1111",
            None,
            TunnelMode::Vpn,
            true,
            RoutingMode::Smart,
            RulePriority::AfterIran,
            &[],
            &[],
            &[],
            AppSplitMode::AllApps,
            &[],
        );
        assert_eq!(res_v6.action, RuleAction::Block);
        assert_eq!(res_v6.reason, RouteMatchReason::Ipv6LeakBlock);

        // Link-local IPv6 is Private -> Direct
        let res_ll = evaluate_route(
            "[fe80::1]:443",
            None,
            TunnelMode::Vpn,
            true,
            RoutingMode::Smart,
            RulePriority::AfterIran,
            &[],
            &[],
            &[],
            AppSplitMode::AllApps,
            &[],
        );
        assert_eq!(res_ll.action, RuleAction::Direct);
        assert_eq!(res_ll.reason, RouteMatchReason::PrivateIp);

        // Gaming bypass only applies in Gaming mode
        let res_game_vpn = evaluate_route(
            "match.riotgames.com",
            Some("valorant.exe"),
            TunnelMode::Vpn,
            true,
            RoutingMode::Smart,
            RulePriority::AfterIran,
            &[],
            &[],
            &["valorant.exe".into()],
            AppSplitMode::AllApps,
            &[],
        );
        assert_eq!(res_game_vpn.action, RuleAction::Proxy);

        let res_game = evaluate_route(
            "match.riotgames.com",
            Some("valorant.exe"),
            TunnelMode::Gaming,
            true,
            RoutingMode::Smart,
            RulePriority::AfterIran,
            &[],
            &[],
            &["valorant.exe".into()],
            AppSplitMode::AllApps,
            &[],
        );
        assert_eq!(res_game.action, RuleAction::Direct);
        assert_eq!(
            res_game.reason,
            RouteMatchReason::GamingBypass("valorant.exe".into())
        );

        let res_ir_tld = evaluate_route(
            "snapp.ir",
            None,
            TunnelMode::Vpn,
            true,
            RoutingMode::Smart,
            RulePriority::AfterIran,
            &[],
            &[],
            &[],
            AppSplitMode::AllApps,
            &[],
        );
        assert_eq!(res_ir_tld.action, RuleAction::Direct);
        assert_eq!(res_ir_tld.reason, RouteMatchReason::IranTld);

        // Iranian apps pack matches both non-.ir Iranian domains AND desktop process names
        let res_ir_com = evaluate_route(
            "www.digikala.com",
            None,
            TunnelMode::Vpn,
            true,
            RoutingMode::Smart,
            RulePriority::AfterIran,
            &[],
            &["iran_apps".into()],
            &[],
            AppSplitMode::AllApps,
            &[],
        );
        assert_eq!(res_ir_com.action, RuleAction::Direct);
        assert_eq!(
            res_ir_com.reason,
            RouteMatchReason::PackRule {
                pack_id: "iran_apps".into(),
                value: "digikala.com".into()
            }
        );

        #[cfg(windows)]
        let (eitaa_in, eitaa_out, eitaa_path) = (
            "Eitaa.exe",
            "eitaa.exe",
            r"C:\Program Files\Eitaa\Eitaa.exe",
        );
        #[cfg(not(windows))]
        let (eitaa_in, eitaa_out, eitaa_path) = ("Eitaa", "eitaa", "/usr/bin/Eitaa");

        let res_ir_proc = evaluate_route(
            "cdn.example.net",
            Some(eitaa_in),
            TunnelMode::Vpn,
            true,
            RoutingMode::Smart,
            RulePriority::AfterIran,
            &[],
            &["iran_apps".into()],
            &[],
            AppSplitMode::AllApps,
            &[],
        );
        assert_eq!(res_ir_proc.action, RuleAction::Direct);
        assert_eq!(
            res_ir_proc.reason,
            RouteMatchReason::PackRule {
                pack_id: "iran_apps".into(),
                value: eitaa_out.into()
            }
        );
        let _ = eitaa_path;

        // Per-App Split Tunneling Whitelist mode: selected app -> Proxy, other apps -> Direct!
        let split_apps = vec!["chrome.exe".into(), "telegram.exe".into()];
        let res_split_in = evaluate_route(
            "youtube.com",
            Some("chrome.exe"),
            TunnelMode::Vpn,
            true,
            RoutingMode::Smart,
            RulePriority::AfterIran,
            &[],
            &[],
            &[],
            AppSplitMode::OnlySelected,
            &split_apps,
        );
        assert_eq!(res_split_in.action, RuleAction::Proxy);
        assert_eq!(
            res_split_in.reason,
            RouteMatchReason::SplitTunnelProxy("chrome.exe".into())
        );

        let res_split_out = evaluate_route(
            "youtube.com",
            Some("steam.exe"),
            TunnelMode::Vpn,
            true,
            RoutingMode::Smart,
            RulePriority::AfterIran,
            &[],
            &[],
            &[],
            AppSplitMode::OnlySelected,
            &split_apps,
        );
        assert_eq!(res_split_out.action, RuleAction::Direct);
        assert_eq!(res_split_out.reason, RouteMatchReason::SplitTunnelBypass);
    }

    #[test]
    fn route_tester_matches_singbox_for_paths_ipv4_mapped_global_and_whitelist() {
        #[cfg(windows)]
        let (eitaa_path, eitaa_bin) = (r"C:\Program Files\Eitaa\Eitaa.exe", "eitaa.exe");
        #[cfg(not(windows))]
        let (eitaa_path, eitaa_bin) = ("/usr/bin/Eitaa", "eitaa");

        // Full path normalizes cleanly to basename for iran_apps pack
        let res_path = evaluate_route(
            "api.example.com",
            Some(eitaa_path),
            TunnelMode::Vpn,
            true,
            RoutingMode::Smart,
            RulePriority::AfterIran,
            &[],
            &["iran_apps".into()],
            &[],
            AppSplitMode::AllApps,
            &[],
        );
        assert_eq!(res_path.action, RuleAction::Direct);

        // IPv4-mapped IPv6 private address is recognized as PrivateIp (Direct), not blocked as IPv6
        let res_v4mapped = evaluate_route(
            "::ffff:192.168.1.1",
            None,
            TunnelMode::Vpn,
            true,
            RoutingMode::Smart,
            RulePriority::AfterIran,
            &[],
            &[],
            &[],
            AppSplitMode::AllApps,
            &[],
        );
        assert_eq!(res_v4mapped.action, RuleAction::Direct);
        assert_eq!(res_v4mapped.reason, RouteMatchReason::PrivateIp);

        // OnlySelected + ai pack: unselected app stays Direct; explicitly whitelisted eitaa goes Proxy!
        let wl = vec![eitaa_bin.into()];
        let res_unselected_ai = evaluate_route(
            "api.openai.com",
            Some("notepad.exe"),
            TunnelMode::Vpn,
            true,
            RoutingMode::Smart,
            RulePriority::AfterIran,
            &[],
            &["iran_apps".into(), "ai".into()],
            &[],
            AppSplitMode::OnlySelected,
            &wl,
        );
        assert_eq!(res_unselected_ai.action, RuleAction::Direct);
        assert_eq!(res_unselected_ai.reason, RouteMatchReason::SplitTunnelBypass);

        let res_whitelisted_eitaa = evaluate_route(
            "api.openai.com",
            Some(eitaa_bin),
            TunnelMode::Vpn,
            true,
            RoutingMode::Smart,
            RulePriority::AfterIran,
            &[],
            &["iran_apps".into(), "ai".into()],
            &[],
            AppSplitMode::OnlySelected,
            &wl,
        );
        assert_eq!(res_whitelisted_eitaa.action, RuleAction::Proxy);

        // Global mode still honors explicit user Direct rules
        let custom = vec![RoutingRule {
            id: "g1".into(),
            kind: RuleKind::DomainSuffix,
            value: "mybank.ir".into(),
            action: RuleAction::Direct,
            enabled: true,
            program: None,
        }];
        let res_global_direct = evaluate_route(
            "https://user:pw@portal.mybank.ir/login",
            None,
            TunnelMode::Vpn,
            true,
            RoutingMode::Global,
            RulePriority::AfterIran,
            &custom,
            &[],
            &[],
            AppSplitMode::AllApps,
            &[],
        );
        assert_eq!(res_global_direct.action, RuleAction::Direct);
    }
}
