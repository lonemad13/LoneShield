//! Built-in one-click routing rule packs (AdBlock, AI Tools, Developer Tools, Gaming Stores)
//! plus a fast deterministic Route Tester for evaluating any domain, IP, or app.

use crate::state::{RoutingMode, RoutingRule, RuleAction, RuleKind, RulePriority};
use std::net::IpAddr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuiltinPack {
    pub id: &'static str,
    pub name_key: &'static str,
    pub desc_key: &'static str,
    pub action: RuleAction,
    pub suffixes: &'static [&'static str],
}

pub const BUILTIN_PACKS: &[BuiltinPack] = &[
    BuiltinPack {
        id: "adblock",
        name_key: "pack-adblock-name",
        desc_key: "pack-adblock-desc",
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
    },
    BuiltinPack {
        id: "ai",
        name_key: "pack-ai-name",
        desc_key: "pack-ai-desc",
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
    },
    BuiltinPack {
        id: "dev",
        name_key: "pack-dev-name",
        desc_key: "pack-dev-desc",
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
    },
    BuiltinPack {
        id: "gaming_stores",
        name_key: "pack-gaming-name",
        desc_key: "pack-gaming-desc",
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
    },
];

/// Expands enabled built-in packs into concrete `RoutingRule` items after user custom rules.
pub fn expand_effective_rules(user_rules: &[RoutingRule], enabled_packs: &[String]) -> Vec<RoutingRule> {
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
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouteTestResult {
    pub action: RuleAction,
    pub matched_by: String,
}

/// Deterministic fast route simulator mirroring `singbox::compile_tunnel_config` precedence.
pub fn evaluate_route(
    query: &str,
    process: Option<&str>,
    routing_mode: RoutingMode,
    rule_priority: RulePriority,
    user_rules: &[RoutingRule],
    enabled_packs: &[String],
    games: &[String],
) -> RouteTestResult {
    let cleaned = query
        .trim()
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .split('/')
        .next()
        .unwrap_or("")
        .split(':')
        .next()
        .unwrap_or("")
        .trim_matches('.')
        .to_ascii_lowercase();
    let proc_lower = process
        .map(|p| p.trim().to_ascii_lowercase())
        .filter(|p| !p.is_empty());

    // 1. Gaming bypass
    if let Some(p) = &proc_lower {
        if games.iter().any(|g| g.eq_ignore_ascii_case(p)) {
            return RouteTestResult {
                action: RuleAction::Direct,
                matched_by: format!("Gaming bypass ({p})"),
            };
        }
    }

    // 2. Private IP literal
    let parsed_ip = cleaned.parse::<IpAddr>().ok();
    if let Some(ip) = parsed_ip {
        if is_private_ip(ip) {
            return RouteTestResult {
                action: RuleAction::Direct,
                matched_by: "Private / LAN IP".into(),
            };
        }
    }

    let effective = expand_effective_rules(user_rules, enabled_packs);

    if routing_mode == RoutingMode::Global {
        if let Some(hit) = match_rules(&effective, &cleaned, parsed_ip, proc_lower.as_deref(), true)
        {
            return hit;
        }
        return RouteTestResult {
            action: RuleAction::Proxy,
            matched_by: "Global mode default".into(),
        };
    }

    let check_iran = || -> Option<RouteTestResult> {
        if cleaned == "ir" || cleaned.ends_with(".ir") {
            return Some(RouteTestResult {
                action: RuleAction::Direct,
                matched_by: "Iranian .ir domain".into(),
            });
        }
        None
    };

    match rule_priority {
        RulePriority::BeforeIran => {
            if let Some(hit) =
                match_rules(&effective, &cleaned, parsed_ip, proc_lower.as_deref(), false)
            {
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
            if let Some(hit) =
                match_rules(&effective, &cleaned, parsed_ip, proc_lower.as_deref(), false)
            {
                return hit;
            }
        }
    }

    RouteTestResult {
        action: RuleAction::Proxy,
        matched_by: "Smart default (international -> Proxy; Iranian GeoSite/GeoIP checked at runtime)".into(),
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
            RuleKind::Ip => ip.is_some_and(|addr| addr.to_string() == r.value),
            RuleKind::Cidr => ip.is_some_and(|addr| ip_in_cidr(addr, &r.value)),
            RuleKind::ProcessName => process.is_some_and(|p| p.eq_ignore_ascii_case(&r.value)),
        };
        if matched {
            let origin = if let Some(rest) = r.id.strip_prefix("pack:") {
                let pack_id = rest.split(':').next().unwrap_or("pack");
                format!("Rule pack ({pack_id}): {}", r.value)
            } else {
                format!("Custom rule: {}", r.value)
            };
            return Some(RouteTestResult {
                action: r.action,
                matched_by: origin,
            });
        }
    }
    None
}

fn is_private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_private() || v4.is_loopback() || v4.is_link_local() || v4.is_broadcast()
        }
        IpAddr::V6(v6) => v6.is_loopback() || v6.is_unspecified() || ((v6.segments()[0] & 0xfe00) == 0xfc00),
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
            let mask = if prefix == 0 { 0 } else { !0u128 << (128 - prefix) };
            (u128::from(a) & mask) == (u128::from(n) & mask)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_tester_evaluates_packs_and_priority() {
        let res_ad = evaluate_route(
            "https://ads.doubleclick.net/track",
            None,
            RoutingMode::Smart,
            RulePriority::AfterIran,
            &[],
            &["adblock".into()],
            &[],
        );
        assert_eq!(res_ad.action, RuleAction::Block);

        let res_ir = evaluate_route(
            "digikala.com",
            None,
            RoutingMode::Smart,
            RulePriority::AfterIran,
            &[],
            &[],
            &[],
        );
        assert_eq!(res_ir.action, RuleAction::Proxy); // non-.ir resolved at runtime via geosite-ir

        let res_ir_tld = evaluate_route(
            "snapp.ir",
            None,
            RoutingMode::Smart,
            RulePriority::AfterIran,
            &[],
            &[],
            &[],
        );
        assert_eq!(res_ir_tld.action, RuleAction::Direct);

        let res_ai = evaluate_route(
            "api.openai.com",
            None,
            RoutingMode::Smart,
            RulePriority::AfterIran,
            &[],
            &["ai".into()],
            &[],
        );
        assert_eq!(res_ai.action, RuleAction::Proxy);
        assert!(res_ai.matched_by.contains("ai"));
    }
}
