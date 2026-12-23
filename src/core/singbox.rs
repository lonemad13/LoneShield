//! Pure sing-box 1.14 configuration compiler (zero I/O, fully unit-tested).
//! Supports all 7 protocols, modern transports (with honest rejection of unsupported XHTTP),
//! TLS/REALITY/Fragment, TUN/Gaming/Proxy modes, IPv6 leak blocking, native `urltest`
//! auto-selection, LAN mixed inbound, built-in rule packs, and anti-poisoning split DNS.

use crate::core::datasets::ResolvedDatasets;
use crate::state::packs::expand_effective_rules;
use crate::state::{
    AppSettings, AppSplitMode, DnsProtocol, ProtocolConfig, RoutingMode, RoutingRule, RuleAction,
    RuleKind, RulePriority, ServerNode, TlsConfig, TransportConfig, TunnelMode,
};
use serde_json::{json, Map, Value};
use std::net::IpAddr;

pub const TUN_ADAPTER_NAME: &str = "LoneShield";
pub const OUTBOUND_DIRECT: &str = "direct";
pub const OUTBOUND_PROXY: &str = "proxy";
pub const INBOUND_PROBE: &str = "probe-in";
pub const PROBE_AUTH_USER: &str = "probe";
const DNS_DIRECT: &str = "dns-direct";
const DNS_PROXY: &str = "dns-proxy";
pub const MAX_URLTEST_NODES: usize = 32;

pub struct CompileInput<'a> {
    pub node: Option<&'a ServerNode>,
    pub all_nodes: &'a [ServerNode],
    pub settings: &'a AppSettings,
    pub rules: &'a [RoutingRule],
    pub datasets: Option<&'a ResolvedDatasets>,
    pub resolved_direct_dns: &'a str,
    pub clash_api_port: u16,
    pub clash_api_secret: &'a str,
    pub probe_port: Option<u16>,
}

/// Escapes an executable basename into a case-insensitive Windows `process_path_regex`
/// matching both full paths (`C:\...\Discord.exe`) and bare names (`Discord.exe`).
pub fn process_path_regex(exe: &str) -> String {
    let trimmed = exe.trim();
    let mut escaped = String::with_capacity(trimmed.len() + 16);
    for ch in trimmed.chars() {
        match ch {
            '\\' | '.' | '+' | '*' | '?' | '(' | ')' | '|' | '[' | ']' | '{' | '}' | '^' | '$' => {
                escaped.push('\\');
                escaped.push(ch);
            }
            _ => escaped.push(ch),
        }
    }
    format!("(?i)(?:^|[\\\\/]){escaped}$")
}

/// Normalizes a VLESS `flow` value for sing-box 1.14 compatibility.
/// Vision flow is only valid on TCP + TLS/REALITY; `-udp443` suffix is normalized away.
pub fn normalize_vless_flow(
    flow: Option<&str>,
    transport: &TransportConfig,
    tls: &TlsConfig,
) -> Result<Option<String>, String> {
    let Some(raw) = flow.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if !matches!(transport, TransportConfig::Tcp) || !tls.enabled {
        return Ok(None);
    }
    let lower = raw.to_ascii_lowercase();
    match lower.as_str() {
        "xtls-rprx-vision" | "xtls-rprx-vision-udp443" => Ok(Some("xtls-rprx-vision".into())),
        _ => Err(format!("Unsupported VLESS flow for sing-box: {raw}")),
    }
}

/// Normalizes a WireGuard local address (accepting bare IPs and validating CIDR prefix bounds).
pub fn normalize_wg_cidr(raw: &str) -> Result<String, String> {
    let s = raw.trim();
    if s.is_empty() {
        return Err("WireGuard local address is empty".into());
    }
    if let Some((ip_part, prefix_part)) = s.split_once('/') {
        let ip: IpAddr = ip_part
            .trim()
            .parse()
            .map_err(|_| format!("Invalid WireGuard local IP: {s}"))?;
        let prefix: u8 = prefix_part
            .trim()
            .parse()
            .map_err(|_| format!("Invalid WireGuard CIDR prefix: {s}"))?;
        let max = match ip {
            IpAddr::V4(_) => 32,
            IpAddr::V6(_) => 128,
        };
        if prefix > max {
            return Err(format!("WireGuard CIDR prefix out of range: {s}"));
        }
        Ok(format!("{ip}/{prefix}"))
    } else {
        let ip: IpAddr = s
            .parse()
            .map_err(|_| format!("Invalid WireGuard local address: {s}"))?;
        Ok(match ip {
            IpAddr::V4(v4) => format!("{v4}/32"),
            IpAddr::V6(v6) => format!("{v6}/128"),
        })
    }
}

/// Parses and validates the user's `proxy_dns` setting (strips optional URL schemes/paths).
pub fn parse_proxy_dns(raw: &str, proto: DnsProtocol) -> Result<(String, u16, String), String> {
    let mut s = raw.trim();
    if s.is_empty() {
        return Err("Proxy DNS address cannot be empty".into());
    }
    for prefix in ["https://", "http://", "tls://", "udp://", "tcp://"] {
        if let Some(rest) = s
            .get(..prefix.len())
            .filter(|p| p.eq_ignore_ascii_case(prefix))
            .map(|_| &s[prefix.len()..])
        {
            s = rest;
            break;
        }
    }
    let (host_port, path) = match s.find('/') {
        Some(idx) => {
            let p = s[idx..].trim();
            (
                &s[..idx],
                if p.is_empty() || p == "/" {
                    "/dns-query".to_string()
                } else {
                    p.to_string()
                },
            )
        }
        None => (s, "/dns-query".to_string()),
    };

    let default_port = match proto {
        DnsProtocol::Udp => 53,
        DnsProtocol::Tls => 853,
        DnsProtocol::Https => 443,
    };

    let (host, port) = if let Some(rest) = host_port.strip_prefix('[') {
        let end = rest
            .find(']')
            .ok_or_else(|| format!("Invalid bracketed IPv6 DNS address: {raw}"))?;
        let h = &rest[..end];
        let tail = &rest[end + 1..];
        let p = if let Some(ps) = tail.strip_prefix(':') {
            ps.parse::<u16>()
                .ok()
                .filter(|&v| v > 0)
                .ok_or_else(|| format!("Invalid DNS port in: {raw}"))?
        } else if tail.is_empty() {
            default_port
        } else {
            return Err(format!("Invalid DNS address: {raw}"));
        };
        (h.trim().to_string(), p)
    } else if host_port.parse::<IpAddr>().is_ok() {
        (host_port.trim().to_string(), default_port)
    } else if let Some((h, ps)) = host_port.rsplit_once(':') {
        if !h.contains(':') {
            let p = ps
                .parse::<u16>()
                .ok()
                .filter(|&v| v > 0)
                .ok_or_else(|| format!("Invalid DNS port in: {raw}"))?;
            (h.trim().to_string(), p)
        } else {
            return Err(format!("Invalid DNS address: {raw}"));
        }
    } else {
        (host_port.trim().to_string(), default_port)
    };

    if host.is_empty()
        || host
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '?' | '#' | '@' | '\\'))
    {
        return Err(format!("Invalid Proxy DNS host: {raw}"));
    }
    if host.parse::<IpAddr>().is_err()
        && !host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
    {
        return Err(format!("Invalid Proxy DNS host: {raw}"));
    }

    Ok((host, port, path))
}

/// Validates a node for sing-box 1.14 compatibility (rejecting Xray-only transports and invalid fields).
pub fn validate_node_for_singbox(node: &ServerNode) -> Result<(), String> {
    node.validate()?;
    if matches!(node.transport, TransportConfig::Xhttp { .. }) {
        return Err(
            "Xray XHTTP (SplitHTTP) transport is not supported by sing-box yet. Use WebSocket, gRPC, HTTPUpgrade, or REALITY TCP."
                .into(),
        );
    }
    match &node.protocol {
        ProtocolConfig::Vless { flow, .. } => {
            normalize_vless_flow(flow.as_deref(), &node.transport, &node.tls)?;
        }
        ProtocolConfig::WireGuard {
            local_addresses,
            reserved,
            ..
        } => {
            if local_addresses.is_empty() {
                return Err("WireGuard requires at least one local address".into());
            }
            for addr in local_addresses {
                normalize_wg_cidr(addr)?;
            }
            if let Some(res) = reserved {
                if res.len() != 3 {
                    return Err("WireGuard reserved field must contain exactly 3 bytes".into());
                }
            }
        }
        _ => {}
    }
    Ok(())
}

pub fn compile_tunnel_config(input: &CompileInput<'_>) -> Result<Value, String> {
    let settings = input.settings;

    if input.resolved_direct_dns.parse::<IpAddr>().is_err() {
        return Err(format!(
            "Direct DNS must be an IP address: {}",
            input.resolved_direct_dns
        ));
    }

    // 1. Inbounds
    let mut inbounds = Vec::new();
    match settings.tunnel_mode {
        TunnelMode::Vpn | TunnelMode::Gaming => {
            let mtu = settings.mtu.clamp(1280, 9000);
            let addresses = if settings.block_ipv6_leaks {
                json!(["172.19.0.1/30", "fdfe:dcba:9876::1/126"])
            } else {
                json!(["172.19.0.1/30"])
            };
            inbounds.push(json!({
                "type": "tun",
                "tag": "tun-in",
                "interface_name": TUN_ADAPTER_NAME,
                "address": addresses,
                "mtu": mtu,
                "auto_route": true,
                "strict_route": true,
                "stack": "mixed"
            }));
        }
        TunnelMode::Proxy => {
            inbounds.push(json!({
                "type": "mixed",
                "tag": "mixed-in",
                "listen": "127.0.0.1",
                "listen_port": settings.proxy_port
            }));
        }
    }

    // Optional LAN sharing mixed inbound (HTTP + SOCKS5 on 0.0.0.0:<lan_port>)
    if settings.lan_share {
        if settings.lan_port < 1024 {
            return Err("LAN sharing port must be between 1024 and 65535".into());
        }
        if settings.tunnel_mode == TunnelMode::Proxy && settings.lan_port == settings.proxy_port {
            return Err("LAN sharing port must differ from local proxy port".into());
        }
        let mut lan_in = Map::new();
        lan_in.insert("type".into(), json!("mixed"));
        lan_in.insert("tag".into(), json!("lan-in"));
        lan_in.insert("listen".into(), json!("0.0.0.0"));
        lan_in.insert("listen_port".into(), json!(settings.lan_port));
        if settings.lan_auth {
            let user = settings.lan_user.trim();
            if user.is_empty() || settings.lan_password.chars().count() < 6 {
                return Err(
                    "LAN authentication requires a username and a password of at least 6 characters"
                        .into(),
                );
            }
            lan_in.insert(
                "users".into(),
                json!([{
                    "username": user,
                    "password": settings.lan_password
                }]),
            );
        }
        inbounds.push(Value::Object(lan_in));
    }

    // Optional loopback-only authenticated SOCKS5 inbound for true keep-alive 1-RTT latency checks.
    if let Some(p_port) = input.probe_port {
        inbounds.push(json!({
            "type": "socks",
            "tag": INBOUND_PROBE,
            "listen": "127.0.0.1",
            "listen_port": p_port,
            "users": [{
                "username": PROBE_AUTH_USER,
                "password": input.clash_api_secret
            }]
        }));
    }

    // 2. Outbounds & Endpoints (single node OR native sing-box urltest auto-select)
    let mut outbounds = vec![json!({
        "type": "direct",
        "tag": OUTBOUND_DIRECT
    })];
    let mut endpoints = Vec::new();
    let mut bootstrap_domains: Vec<String> = Vec::new();

    let push_bootstrap_host = |host: &str, list: &mut Vec<String>| {
        if host.parse::<IpAddr>().is_err() {
            let lower = host.trim().to_ascii_lowercase();
            if !lower.is_empty() && !list.contains(&lower) {
                list.push(lower);
            }
        }
    };

    if settings.auto_select_fastest {
        let candidates: Vec<&ServerNode> = input
            .all_nodes
            .iter()
            .filter(|n| validate_node_for_singbox(n).is_ok())
            .take(MAX_URLTEST_NODES)
            .collect();

        if candidates.is_empty() {
            return Err("Add at least one valid server before connecting".into());
        }

        if candidates.len() == 1 {
            let n = candidates[0];
            push_bootstrap_host(&n.server, &mut bootstrap_domains);
            emit_node_outbound(
                n,
                OUTBOUND_PROXY,
                settings.tls_fragment_default,
                &mut outbounds,
                &mut endpoints,
            )?;
        } else {
            let mut member_tags = Vec::with_capacity(candidates.len());
            for (idx, n) in candidates.iter().enumerate() {
                let tag = format!("srv-{idx}");
                push_bootstrap_host(&n.server, &mut bootstrap_domains);
                emit_node_outbound(
                    n,
                    &tag,
                    settings.tls_fragment_default,
                    &mut outbounds,
                    &mut endpoints,
                )?;
                member_tags.push(tag);
            }
            let test_url = if settings.ping_test_url.trim().is_empty() {
                crate::state::DEFAULT_PING_URL
            } else {
                settings.ping_test_url.trim()
            };
            outbounds.push(json!({
                "type": "urltest",
                "tag": OUTBOUND_PROXY,
                "outbounds": member_tags,
                "url": test_url,
                "interval": "3m",
                "tolerance": 50,
                "interrupt_exist_connections": false
            }));
        }
    } else {
        let n = input
            .node
            .ok_or_else(|| "Select a proxy server before connecting".to_string())?;
        validate_node_for_singbox(n)?;
        push_bootstrap_host(&n.server, &mut bootstrap_domains);
        emit_node_outbound(
            n,
            OUTBOUND_PROXY,
            settings.tls_fragment_default,
            &mut outbounds,
            &mut endpoints,
        )?;
    }

    // Expand user rules + enabled built-in packs once for DNS & Route compilation.
    let effective_rules = expand_effective_rules(input.rules, &settings.enabled_packs);

    // 3. DNS Servers & Rules
    let (proxy_dns_host, proxy_dns_port, proxy_dns_path) =
        parse_proxy_dns(&settings.proxy_dns, settings.proxy_dns_protocol)?;
    let proxy_dns_is_host = proxy_dns_host.parse::<IpAddr>().is_err();
    if proxy_dns_is_host {
        push_bootstrap_host(&proxy_dns_host, &mut bootstrap_domains);
    }

    let mut proxy_dns_map = Map::new();
    proxy_dns_map.insert("tag".into(), json!(DNS_PROXY));
    proxy_dns_map.insert("server".into(), json!(proxy_dns_host));
    proxy_dns_map.insert("detour".into(), json!(OUTBOUND_PROXY));
    if proxy_dns_is_host {
        proxy_dns_map.insert("domain_resolver".into(), json!(DNS_DIRECT));
    }
    match settings.proxy_dns_protocol {
        DnsProtocol::Udp => {
            proxy_dns_map.insert("type".into(), json!("udp"));
            if proxy_dns_port != 53 {
                proxy_dns_map.insert("server_port".into(), json!(proxy_dns_port));
            }
        }
        DnsProtocol::Tls => {
            proxy_dns_map.insert("type".into(), json!("tls"));
            proxy_dns_map.insert("server_port".into(), json!(proxy_dns_port));
        }
        DnsProtocol::Https => {
            proxy_dns_map.insert("type".into(), json!("https"));
            proxy_dns_map.insert("server_port".into(), json!(proxy_dns_port));
            proxy_dns_map.insert("path".into(), json!(proxy_dns_path));
        }
    }
    let proxy_dns_obj = Value::Object(proxy_dns_map);

    let dns_servers = vec![
        json!({
            "tag": DNS_DIRECT,
            "type": "udp",
            "server": input.resolved_direct_dns
        }),
        proxy_dns_obj,
    ];

    let mut dns_rules = Vec::new();
    // Bootstrap all proxy server & DoH/DoT hostnames over direct DNS to avoid recursion loop.
    if !bootstrap_domains.is_empty() {
        dns_rules.push(json!({
            "domain": bootstrap_domains,
            "action": "route",
            "server": DNS_DIRECT
        }));
    }

    // Gaming mode: route game DNS queries directly through DNS_DIRECT so TUN hijack-dns
    // resolves them locally instead of blackholing or proxying game server lookups.
    let game_regexes: Vec<String> = if settings.tunnel_mode == TunnelMode::Gaming {
        let mut list: Vec<String> = settings
            .games
            .iter()
            .map(|g| g.trim())
            .filter(|g| !g.is_empty())
            .map(process_path_regex)
            .collect();
        list.sort();
        list.dedup();
        list
    } else {
        Vec::new()
    };
    if !game_regexes.is_empty() {
        dns_rules.push(json!({
            "process_path_regex": game_regexes,
            "action": "route",
            "server": DNS_DIRECT
        }));
    }

    let dns_strategy = if settings.block_ipv6_leaks {
        "ipv4_only"
    } else {
        "prefer_ipv4"
    };

    let split_app_regexes: Vec<String> =
        if settings.app_split_mode == AppSplitMode::OnlySelected {
            let mut list: Vec<String> = settings
                .split_tunnel_apps
                .iter()
                .map(|a| a.trim())
                .filter(|a| !a.is_empty())
                .map(process_path_regex)
                .collect();
            list.sort();
            list.dedup();
            list
        } else {
            Vec::new()
        };
    let split_whitelist_active = !split_app_regexes.is_empty();

    if settings.routing_mode == RoutingMode::Smart {
        let dns_lists = collect_dns_rule_lists(&effective_rules);

        // If user rules have priority BEFORE Iran, route explicit Proxy overrides to dns-proxy first!
        if settings.rule_priority == RulePriority::BeforeIran {
            if !dns_lists.proxy_domains.is_empty() || !dns_lists.proxy_suffixes.is_empty() {
                let mut rule = Map::new();
                rule.insert("action".into(), json!("route"));
                rule.insert("server".into(), json!(DNS_PROXY));
                if !dns_lists.proxy_domains.is_empty() {
                    rule.insert("domain".into(), json!(dns_lists.proxy_domains));
                }
                if !dns_lists.proxy_suffixes.is_empty() {
                    rule.insert("domain_suffix".into(), json!(dns_lists.proxy_suffixes));
                }
                dns_rules.push(Value::Object(rule));
            }
            if !dns_lists.proxy_process_regexes.is_empty() {
                dns_rules.push(json!({
                    "process_path_regex": dns_lists.proxy_process_regexes,
                    "action": "route",
                    "server": DNS_PROXY
                }));
            }
        }

        // Direct processes (e.g., Iranian desktop apps pack or user Always-Direct apps) resolve via local DNS
        if !dns_lists.direct_process_regexes.is_empty() {
            dns_rules.push(json!({
                "process_path_regex": dns_lists.direct_process_regexes,
                "action": "route",
                "server": DNS_DIRECT
            }));
        }

        // Iranian domains -> direct DNS
        let mut ir_suffixes = vec!["ir".to_string()];
        ir_suffixes.extend(dns_lists.direct_suffixes);
        ir_suffixes.sort_by_key(|s| (s != "ir", s.clone()));
        ir_suffixes.dedup();

        let mut direct_rule = Map::new();
        direct_rule.insert("action".into(), json!("route"));
        direct_rule.insert("server".into(), json!(DNS_DIRECT));
        direct_rule.insert("domain_suffix".into(), json!(ir_suffixes));
        if !dns_lists.direct_domains.is_empty() {
            direct_rule.insert("domain".into(), json!(dns_lists.direct_domains));
        }
        dns_rules.push(Value::Object(direct_rule));

        if input.datasets.is_some() {
            dns_rules.push(json!({
                "rule_set": ["geosite-ir"],
                "action": "route",
                "server": DNS_DIRECT
            }));
            // Optional non-private smart GeoIP evaluation (sing-box 1.14).
            // Disabled by default (`dns_private == true`) to prevent ISP DNS poisoning of foreign domains.
            if !settings.dns_private {
                dns_rules.push(json!({
                    "query_type": ["A"],
                    "action": "evaluate",
                    "server": DNS_DIRECT
                }));
                dns_rules.push(json!({
                    "match_response": true,
                    "rule_set": ["geoip-ir"],
                    "action": "respond"
                }));
            }
        }
    }

    // In Whitelist Split Tunneling mode, ONLY selected apps (and LAN share clients) use remote DNS;
    // every unselected Windows process falls through to `dns-direct`.
    if split_whitelist_active {
        dns_rules.push(json!({
            "process_path_regex": split_app_regexes,
            "action": "route",
            "server": DNS_PROXY
        }));
        if settings.lan_share {
            dns_rules.push(json!({
                "inbound": ["lan-in"],
                "action": "route",
                "server": DNS_PROXY
            }));
        }
    }
    let dns_final = if split_whitelist_active {
        DNS_DIRECT
    } else {
        DNS_PROXY
    };

    // 4. Route Rules
    let mut route_rules = Vec::new();

    // Protocol sniffer MUST run first so DNS packets are identified accurately.
    route_rules.push(json!({ "action": "sniff" }));

    // DNS hijack in TUN modes MUST precede game process bypass so DNS packets addressed to
    // the TUN peer (172.19.0.2:53) are hijacked & answered via dns-direct rather than blackholed!
    if settings.tunnel_mode.uses_tun() {
        route_rules.push(json!({
            "protocol": "dns",
            "action": "hijack-dns"
        }));
    }

    // Gaming mode: bypass selected games directly using case-insensitive path regex.
    if !game_regexes.is_empty() {
        route_rules.push(json!({
            "process_path_regex": game_regexes,
            "outbound": OUTBOUND_DIRECT
        }));
    }

    // Private/LAN IPs always direct
    route_rules.push(json!({
        "ip_is_private": true,
        "outbound": OUTBOUND_DIRECT
    }));

    // Block public IPv6 in TUN mode so native ISP IPv6 never leaks around IPv4-only proxies
    if settings.tunnel_mode.uses_tun() && settings.block_ipv6_leaks {
        route_rules.push(json!({
            "ip_version": 6,
            "action": "reject"
        }));
    }

    // Internal loopback latency probe always goes directly through the active proxy outbound.
    if input.probe_port.is_some() {
        route_rules.push(json!({
            "inbound": [INBOUND_PROBE],
            "outbound": OUTBOUND_PROXY
        }));
    }

    let mut domain_inbounds: Vec<&str> = Vec::new();
    if settings.tunnel_mode == TunnelMode::Proxy {
        domain_inbounds.push("mixed-in");
    }
    if settings.lan_share {
        domain_inbounds.push("lan-in");
    }

    let mut rule_sets = Vec::new();
    match settings.routing_mode {
        RoutingMode::Smart => {
            let mut ir_entries = vec![json!({
                "domain_suffix": ["ir"],
                "outbound": OUTBOUND_DIRECT
            })];
            if let Some(ds) = input.datasets {
                rule_sets.push(json!({
                    "tag": "geosite-ir",
                    "type": "local",
                    "format": "binary",
                    "path": ds.geosite_path.to_string_lossy()
                }));
                rule_sets.push(json!({
                    "tag": "geoip-ir",
                    "type": "local",
                    "format": "binary",
                    "path": ds.geoip_path.to_string_lossy()
                }));
                ir_entries.push(json!({
                    "rule_set": ["geosite-ir"],
                    "outbound": OUTBOUND_DIRECT
                }));
                // For Proxy & LAN inbounds (which receive domain names without destination IPs),
                // resolve unknown non-.ir domains before checking `geoip-ir` so Iran-hosted .com/.net
                // sites & mobile apps bypass the tunnel even outside TUN mode!
                if !domain_inbounds.is_empty() {
                    ir_entries.push(json!({
                        "inbound": domain_inbounds,
                        "action": "resolve",
                        "strategy": dns_strategy
                    }));
                }
                ir_entries.push(json!({
                    "rule_set": ["geoip-ir"],
                    "outbound": OUTBOUND_DIRECT
                }));
            }

            match settings.rule_priority {
                RulePriority::AfterIran => {
                    // Explicit Block rules (such as Iranian ad trackers in AdBlock pack)
                    // still take effect even when Iranian domains default to Direct!
                    let block_entries: Vec<Value> = effective_rules
                        .iter()
                        .filter(|r| r.enabled && r.action == RuleAction::Block)
                        .map(custom_rule_to_json)
                        .collect();
                    let route_entries: Vec<Value> = effective_rules
                        .iter()
                        .filter(|r| r.enabled && r.action != RuleAction::Block)
                        .map(custom_rule_to_json)
                        .collect();
                    route_rules.extend(block_entries);
                    route_rules.extend(ir_entries);
                    route_rules.extend(route_entries);
                }
                RulePriority::BeforeIran => {
                    let user_entries = build_custom_route_rules(&effective_rules);
                    route_rules.extend(user_entries);
                    route_rules.extend(ir_entries);
                }
            }
        }
        RoutingMode::Global => {
            // Apply explicit Block rules (including AdBlock pack) in Global mode; everything else goes to proxy.
            for r in effective_rules
                .iter()
                .filter(|r| r.enabled && r.action == RuleAction::Block)
            {
                route_rules.push(custom_rule_to_json(r));
            }
        }
    }

    if split_whitelist_active {
        route_rules.push(json!({
            "process_path_regex": split_app_regexes,
            "outbound": OUTBOUND_PROXY
        }));
        if settings.lan_share {
            route_rules.push(json!({
                "inbound": ["lan-in"],
                "outbound": OUTBOUND_PROXY
            }));
        }
    }

    let route_final = if split_whitelist_active {
        OUTBOUND_DIRECT
    } else {
        OUTBOUND_PROXY
    };

    let mut route_obj = json!({
        "auto_detect_interface": true,
        "find_process": true,
        "default_domain_resolver": DNS_DIRECT,
        "rules": route_rules,
        "final": route_final
    });
    if !rule_sets.is_empty() {
        route_obj["rule_set"] = Value::Array(rule_sets);
    }

    let mut root = json!({
        "log": {
            "level": settings.log_level,
            "timestamp": true
        },
        "dns": {
            "servers": dns_servers,
            "rules": dns_rules,
            "final": dns_final,
            "strategy": dns_strategy
        },
        "inbounds": inbounds,
        "outbounds": outbounds,
        "route": route_obj,
        "experimental": {
            "cache_file": {
                "enabled": true
            },
            "clash_api": {
                "external_controller": format!("127.0.0.1:{}", input.clash_api_port),
                "secret": input.clash_api_secret
            }
        }
    });

    if !endpoints.is_empty() {
        root["endpoints"] = Value::Array(endpoints);
    }

    Ok(root)
}

/// Builds a lightweight no-TUN sing-box config for isolated latency & speed probes.
/// When `physical_interface` is provided (e.g. while TUN is active), pins `default_interface`
/// so probe traffic bypasses the active/dead TUN interface directly out the physical NIC.
pub fn compile_probe_config(
    node: &ServerNode,
    direct_dns: &str,
    clash_port: u16,
    mixed_port: u16,
    secret: &str,
    tls_fragment_default: bool,
    physical_interface: Option<&str>,
) -> Result<Value, String> {
    validate_node_for_singbox(node)?;
    let dns_ip = if direct_dns.parse::<IpAddr>().is_ok() {
        direct_dns
    } else {
        crate::state::FALLBACK_DIRECT_DNS
    };

    let mut outbounds = vec![json!({ "type": "direct", "tag": OUTBOUND_DIRECT })];
    let mut endpoints = Vec::new();
    emit_node_outbound(
        node,
        OUTBOUND_PROXY,
        tls_fragment_default,
        &mut outbounds,
        &mut endpoints,
    )?;

    let mut route = Map::new();
    if let Some(iface) = physical_interface.map(str::trim).filter(|s| !s.is_empty()) {
        route.insert("default_interface".into(), json!(iface));
    } else {
        route.insert("auto_detect_interface".into(), json!(true));
    }
    route.insert("default_domain_resolver".into(), json!(DNS_DIRECT));
    route.insert("final".into(), json!(OUTBOUND_PROXY));

    let mut root = json!({
        "log": { "level": "error" },
        "dns": {
            "servers": [
                { "tag": DNS_DIRECT, "type": "udp", "server": dns_ip }
            ],
            "final": DNS_DIRECT,
            "strategy": "ipv4_only"
        },
        "inbounds": [
            {
                "type": "mixed",
                "tag": "probe-in",
                "listen": "127.0.0.1",
                "listen_port": mixed_port
            }
        ],
        "outbounds": outbounds,
        "route": Value::Object(route),
        "experimental": {
            "clash_api": {
                "external_controller": format!("127.0.0.1:{clash_port}"),
                "secret": secret
            }
        }
    });
    if !endpoints.is_empty() {
        root["endpoints"] = Value::Array(endpoints);
    }
    Ok(root)
}

/// Builds ONE shared no-TUN sing-box config containing all valid `nodes` as distinct
/// `srv-{idx}` outbounds routed by `auth_user` on a single authenticated loopback `mixed` inbound.
/// Eliminates multi-process Windows Defender spawn storms and shares DNS cache across the batch!
/// Returns `(config_json, Vec<(server_id, outbound_tag)>)` for every valid node included.
pub fn compile_batch_probe_config(
    nodes: &[ServerNode],
    direct_dns: &str,
    clash_port: u16,
    mixed_port: u16,
    secret: &str,
    tls_fragment_default: bool,
    physical_interface: Option<&str>,
) -> Result<(Value, Vec<(String, String)>), String> {
    let dns_ip = if direct_dns.parse::<IpAddr>().is_ok() {
        direct_dns
    } else {
        crate::state::FALLBACK_DIRECT_DNS
    };

    let mut outbounds = vec![json!({ "type": "direct", "tag": OUTBOUND_DIRECT })];
    let mut endpoints = Vec::new();
    let mut users = Vec::new();
    let mut rules = Vec::new();
    let mut included: Vec<(String, String)> = Vec::new();

    for (idx, node) in nodes.iter().enumerate() {
        if validate_node_for_singbox(node).is_err() {
            continue;
        }
        let tag = format!("srv-{idx}");
        if emit_node_outbound(node, &tag, tls_fragment_default, &mut outbounds, &mut endpoints)
            .is_err()
        {
            continue;
        }
        users.push(json!({
            "username": tag,
            "password": secret
        }));
        rules.push(json!({
            "inbound": [INBOUND_PROBE],
            "auth_user": [tag],
            "outbound": tag
        }));
        included.push((node.id.clone(), tag));
    }

    if included.is_empty() {
        return Err("No valid servers available for batch probe".into());
    }

    let mut route = Map::new();
    if let Some(iface) = physical_interface.map(str::trim).filter(|s| !s.is_empty()) {
        route.insert("default_interface".into(), json!(iface));
    } else {
        route.insert("auto_detect_interface".into(), json!(true));
    }
    route.insert("default_domain_resolver".into(), json!(DNS_DIRECT));
    route.insert("rules".into(), Value::Array(rules));
    route.insert("final".into(), json!(OUTBOUND_DIRECT));

    let mut root = json!({
        "log": { "level": "error" },
        "dns": {
            "servers": [
                { "tag": DNS_DIRECT, "type": "udp", "server": dns_ip }
            ],
            "final": DNS_DIRECT,
            "strategy": "ipv4_only"
        },
        "inbounds": [
            {
                "type": "socks",
                "tag": INBOUND_PROBE,
                "listen": "127.0.0.1",
                "listen_port": mixed_port,
                "users": users
            }
        ],
        "outbounds": outbounds,
        "route": Value::Object(route),
        "experimental": {
            "clash_api": {
                "external_controller": format!("127.0.0.1:{clash_port}"),
                "secret": secret
            }
        }
    });
    if !endpoints.is_empty() {
        root["endpoints"] = Value::Array(endpoints);
    }
    Ok((root, included))
}

fn emit_node_outbound(
    node: &ServerNode,
    tag: &str,
    tls_fragment_default: bool,
    outbounds: &mut Vec<Value>,
    endpoints: &mut Vec<Value>,
) -> Result<(), String> {
    match &node.protocol {
        ProtocolConfig::WireGuard { .. } => {
            endpoints.push(build_wireguard_endpoint(node, tag)?);
        }
        _ => {
            outbounds.push(build_proxy_outbound(node, tag, tls_fragment_default)?);
        }
    }
    Ok(())
}

#[derive(Default)]
struct DnsRuleLists {
    direct_domains: Vec<String>,
    direct_suffixes: Vec<String>,
    direct_process_regexes: Vec<String>,
    proxy_domains: Vec<String>,
    proxy_suffixes: Vec<String>,
    proxy_process_regexes: Vec<String>,
}

fn collect_dns_rule_lists(rules: &[RoutingRule]) -> DnsRuleLists {
    let mut out = DnsRuleLists::default();
    for r in rules.iter().filter(|r| r.enabled && r.program.is_none()) {
        match (r.action, r.kind) {
            (RuleAction::Direct, RuleKind::Domain) => out.direct_domains.push(r.value.clone()),
            (RuleAction::Direct, RuleKind::DomainSuffix) => {
                out.direct_suffixes.push(r.value.clone());
            }
            (RuleAction::Direct, RuleKind::ProcessName) => {
                out.direct_process_regexes.push(process_path_regex(&r.value));
            }
            (RuleAction::Proxy, RuleKind::Domain) => out.proxy_domains.push(r.value.clone()),
            (RuleAction::Proxy, RuleKind::DomainSuffix) => {
                out.proxy_suffixes.push(r.value.clone());
            }
            (RuleAction::Proxy, RuleKind::ProcessName) => {
                out.proxy_process_regexes.push(process_path_regex(&r.value));
            }
            _ => {}
        }
    }
    for list in [
        &mut out.direct_domains,
        &mut out.direct_suffixes,
        &mut out.direct_process_regexes,
        &mut out.proxy_domains,
        &mut out.proxy_suffixes,
        &mut out.proxy_process_regexes,
    ] {
        list.sort();
        list.dedup();
    }
    out
}

fn build_custom_route_rules(rules: &[RoutingRule]) -> Vec<Value> {
    rules
        .iter()
        .filter(|r| r.enabled)
        .map(custom_rule_to_json)
        .collect()
}

fn custom_rule_to_json(rule: &RoutingRule) -> Value {
    let mut obj = Map::new();
    match rule.kind {
        RuleKind::Domain => {
            obj.insert("domain".into(), json!([rule.value]));
        }
        RuleKind::DomainSuffix => {
            obj.insert("domain_suffix".into(), json!([rule.value]));
        }
        RuleKind::Ip => {
            let cidr = if rule.value.contains(':') {
                format!("{}/128", rule.value)
            } else {
                format!("{}/32", rule.value)
            };
            obj.insert("ip_cidr".into(), json!([cidr]));
        }
        RuleKind::Cidr => {
            obj.insert("ip_cidr".into(), json!([rule.value]));
        }
        RuleKind::ProcessName => {
            obj.insert(
                "process_path_regex".into(),
                json!([process_path_regex(&rule.value)]),
            );
        }
    }
    if rule.kind != RuleKind::ProcessName {
        if let Some(prog) = &rule.program {
            obj.insert(
                "process_path_regex".into(),
                json!([process_path_regex(prog)]),
            );
        }
    }
    match rule.action {
        RuleAction::Direct => {
            obj.insert("outbound".into(), json!(OUTBOUND_DIRECT));
        }
        RuleAction::Proxy => {
            obj.insert("outbound".into(), json!(OUTBOUND_PROXY));
        }
        RuleAction::Block => {
            obj.insert("action".into(), json!("reject"));
        }
    }
    Value::Object(obj)
}

fn build_tls_object(
    tls: &TlsConfig,
    server: &str,
    tls_fragment_default: bool,
    is_quic: bool,
) -> Option<Value> {
    if !tls.enabled {
        return None;
    }
    let mut obj = Map::new();
    obj.insert("enabled".into(), json!(true));
    if let Some(sni) = &tls.server_name {
        if !sni.trim().is_empty() {
            obj.insert("server_name".into(), json!(sni));
        }
    } else if server.parse::<IpAddr>().is_err() {
        obj.insert("server_name".into(), json!(server));
    }
    if tls.insecure {
        obj.insert("insecure".into(), json!(true));
    }
    if !tls.alpn.is_empty() && (is_quic || tls.reality.is_none()) {
        obj.insert("alpn".into(), json!(tls.alpn));
    }
    // sing-quic (Hysteria2 & TUIC) explicitly rejects uTLS, REALITY, and TCP TLS Fragment.
    if !is_quic {
        if let Some(fp) = &tls.fingerprint {
            if !fp.trim().is_empty() {
                obj.insert(
                    "utls".into(),
                    json!({
                        "enabled": true,
                        "fingerprint": fp
                    }),
                );
            }
        }
        if let Some(reality) = &tls.reality {
            let mut r = Map::new();
            r.insert("enabled".into(), json!(true));
            r.insert("public_key".into(), json!(reality.public_key));
            if let Some(sid) = &reality.short_id {
                if !sid.trim().is_empty() {
                    r.insert("short_id".into(), json!(sid));
                }
            }
            obj.insert("reality".into(), Value::Object(r));
        } else if let Some(frag) = &tls.fragment {
            if frag.enabled {
                obj.insert("fragment".into(), json!(true));
                if let Some(delay) = &frag.fallback_delay {
                    obj.insert("fragment_fallback_delay".into(), json!(delay));
                }
            }
        } else if tls_fragment_default {
            obj.insert("fragment".into(), json!(true));
        }
    }
    Some(Value::Object(obj))
}

fn build_transport_object(transport: &TransportConfig) -> Result<Option<Value>, String> {
    match transport {
        TransportConfig::Tcp => Ok(None),
        TransportConfig::Ws {
            path,
            host,
            max_early_data,
            early_data_header_name,
        } => {
            let mut obj = Map::new();
            obj.insert("type".into(), json!("ws"));
            if let Some(p) = path {
                obj.insert("path".into(), json!(p));
            }
            if let Some(h) = host {
                obj.insert("headers".into(), json!({ "Host": h }));
            }
            if let Some(ed) = max_early_data {
                obj.insert("max_early_data".into(), json!(ed));
            }
            if let Some(hdr) = early_data_header_name {
                obj.insert("early_data_header_name".into(), json!(hdr));
            }
            Ok(Some(Value::Object(obj)))
        }
        TransportConfig::Grpc { service_name } => {
            let mut obj = Map::new();
            obj.insert("type".into(), json!("grpc"));
            if let Some(sn) = service_name {
                obj.insert("service_name".into(), json!(sn));
            }
            Ok(Some(Value::Object(obj)))
        }
        TransportConfig::HttpUpgrade { path, host } => {
            let mut obj = Map::new();
            obj.insert("type".into(), json!("httpupgrade"));
            if let Some(p) = path {
                obj.insert("path".into(), json!(p));
            }
            if let Some(h) = host {
                obj.insert("host".into(), json!(h));
            }
            Ok(Some(Value::Object(obj)))
        }
        TransportConfig::Http { path, host } => {
            let mut obj = Map::new();
            obj.insert("type".into(), json!("http"));
            if let Some(p) = path {
                obj.insert("path".into(), json!(p));
            }
            if let Some(h) = host {
                obj.insert("host".into(), json!([h]));
            }
            Ok(Some(Value::Object(obj)))
        }
        TransportConfig::Xhttp { .. } => Err(
            "Xray XHTTP (SplitHTTP) transport is not supported by sing-box yet. Use WebSocket, gRPC, HTTPUpgrade, or REALITY TCP."
                .into(),
        ),
    }
}

fn build_proxy_outbound(
    node: &ServerNode,
    tag: &str,
    tls_fragment_default: bool,
) -> Result<Value, String> {
    let mut obj = Map::new();
    obj.insert("tag".into(), json!(tag));
    obj.insert("server".into(), json!(node.server));
    obj.insert("server_port".into(), json!(node.port));

    match &node.protocol {
        ProtocolConfig::Vless {
            uuid,
            flow,
            packet_encoding,
        } => {
            obj.insert("type".into(), json!("vless"));
            obj.insert("uuid".into(), json!(uuid));
            if let Some(norm_flow) =
                normalize_vless_flow(flow.as_deref(), &node.transport, &node.tls)?
            {
                obj.insert("flow".into(), json!(norm_flow));
            }
            if let Some(pe) = packet_encoding {
                if !pe.trim().is_empty() {
                    obj.insert("packet_encoding".into(), json!(pe));
                }
            }
            if let Some(tr) = build_transport_object(&node.transport)? {
                obj.insert("transport".into(), tr);
            }
            if let Some(tls) = build_tls_object(&node.tls, &node.server, tls_fragment_default, false)
            {
                obj.insert("tls".into(), tls);
            }
        }
        ProtocolConfig::Vmess {
            uuid,
            security,
            alter_id,
        } => {
            obj.insert("type".into(), json!("vmess"));
            obj.insert("uuid".into(), json!(uuid));
            obj.insert("security".into(), json!(security));
            obj.insert("alter_id".into(), json!(alter_id));
            if let Some(tr) = build_transport_object(&node.transport)? {
                obj.insert("transport".into(), tr);
            }
            if let Some(tls) = build_tls_object(&node.tls, &node.server, tls_fragment_default, false)
            {
                obj.insert("tls".into(), tls);
            }
        }
        ProtocolConfig::Trojan { password } => {
            obj.insert("type".into(), json!("trojan"));
            obj.insert("password".into(), json!(password));
            if let Some(tr) = build_transport_object(&node.transport)? {
                obj.insert("transport".into(), tr);
            }
            if let Some(tls) = build_tls_object(&node.tls, &node.server, tls_fragment_default, false)
            {
                obj.insert("tls".into(), tls);
            }
        }
        ProtocolConfig::Shadowsocks {
            method,
            password,
            udp_over_tcp,
        } => {
            obj.insert("type".into(), json!("shadowsocks"));
            obj.insert("method".into(), json!(method));
            obj.insert("password".into(), json!(password));
            if *udp_over_tcp {
                obj.insert("udp_over_tcp".into(), json!(true));
            }
        }
        ProtocolConfig::Hysteria2 {
            password,
            obfs_type,
            obfs_password,
            up_mbps,
            down_mbps,
        } => {
            obj.insert("type".into(), json!("hysteria2"));
            obj.insert("password".into(), json!(password));
            if let Some(up) = up_mbps {
                obj.insert("up_mbps".into(), json!(up));
            }
            if let Some(down) = down_mbps {
                obj.insert("down_mbps".into(), json!(down));
            }
            if let (Some(ot), Some(op)) = (obfs_type, obfs_password) {
                obj.insert(
                    "obfs".into(),
                    json!({
                        "type": ot,
                        "password": op
                    }),
                );
            }
            if let Some(tls) = build_tls_object(&node.tls, &node.server, false, true) {
                obj.insert("tls".into(), tls);
            }
        }
        ProtocolConfig::Tuic {
            uuid,
            password,
            congestion_control,
            udp_relay_mode,
        } => {
            obj.insert("type".into(), json!("tuic"));
            obj.insert("uuid".into(), json!(uuid));
            obj.insert("password".into(), json!(password));
            if let Some(cc) = congestion_control {
                obj.insert("congestion_control".into(), json!(cc));
            }
            if let Some(urm) = udp_relay_mode {
                obj.insert("udp_relay_mode".into(), json!(urm));
            }
            if let Some(tls) = build_tls_object(&node.tls, &node.server, false, true) {
                obj.insert("tls".into(), tls);
            }
        }
        ProtocolConfig::WireGuard { .. } => {
            // WireGuard is emitted in `endpoints` on sing-box 1.11+.
        }
    }

    Ok(Value::Object(obj))
}

fn build_wireguard_endpoint(node: &ServerNode, tag: &str) -> Result<Value, String> {
    let ProtocolConfig::WireGuard {
        private_key,
        peer_public_key,
        pre_shared_key,
        local_addresses,
        reserved,
        mtu,
    } = &node.protocol
    else {
        unreachable!()
    };

    let norm_addrs: Vec<String> = local_addresses
        .iter()
        .map(|a| normalize_wg_cidr(a))
        .collect::<Result<_, _>>()?;

    let mut peer = Map::new();
    peer.insert("address".into(), json!(node.server));
    peer.insert("port".into(), json!(node.port));
    peer.insert("public_key".into(), json!(peer_public_key));
    peer.insert("allowed_ips".into(), json!(["0.0.0.0/0", "::/0"]));
    if let Some(psk) = pre_shared_key {
        peer.insert("pre_shared_key".into(), json!(psk));
    }
    if let Some(res) = reserved {
        peer.insert("reserved".into(), json!(res));
    }

    let mut obj = Map::new();
    obj.insert("type".into(), json!("wireguard"));
    obj.insert("tag".into(), json!(tag));
    obj.insert("address".into(), json!(norm_addrs));
    obj.insert("private_key".into(), json!(private_key));
    obj.insert("mtu".into(), json!(mtu.unwrap_or(1408)));
    obj.insert("peers".into(), json!([Value::Object(peer)]));
    Ok(Value::Object(obj))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::uri::parse_uri;
    use std::path::PathBuf;

    #[test]
    fn smart_mode_respects_before_iran_proxy_dns_override() {
        let node = parse_uri(
            "vless://11111111-2222-3333-4444-555555555555@proxy.example.com:443?security=tls&sni=proxy.example.com#Test",
            None,
        )
        .unwrap();
        let settings = AppSettings {
            rule_priority: RulePriority::BeforeIran,
            ..Default::default()
        };
        let rules = vec![RoutingRule {
            id: "r1".into(),
            kind: RuleKind::Domain,
            value: "special.ir".into(),
            action: RuleAction::Proxy,
            enabled: true,
            program: None,
        }];
        let ds = ResolvedDatasets {
            geoip_path: PathBuf::from("geoip-ir.srs"),
            geosite_path: PathBuf::from("geosite-ir.srs"),
        };
        let cfg = compile_tunnel_config(&CompileInput {
            node: Some(&node),
            all_nodes: std::slice::from_ref(&node),
            settings: &settings,
            rules: &rules,
            datasets: Some(&ds),
            resolved_direct_dns: "217.218.155.155",
            clash_api_port: 19090,
            clash_api_secret: "secret",
            probe_port: None,
        })
        .unwrap();

        let dns_rules = cfg["dns"]["rules"].as_array().unwrap();
        // special.ir -> dns-proxy must precede the Iranian direct DNS suffix rule!
        let proxy_idx = dns_rules
            .iter()
            .position(|r| r["server"] == DNS_PROXY && r["domain"] == json!(["special.ir"]))
            .expect("special.ir proxy DNS override");
        let ir_idx = dns_rules
            .iter()
            .position(|r| {
                r["server"] == DNS_DIRECT
                    && r["domain_suffix"]
                        .as_array()
                        .is_some_and(|arr| arr.first() == Some(&json!("ir")))
            })
            .expect("Iranian .ir direct DNS rule");
        assert!(proxy_idx < ir_idx);
    }

    #[test]
    fn gaming_mode_hijacks_dns_first_and_uses_case_insensitive_regex() {
        let node = parse_uri("hy2://pw123@hy.example.com:443?sni=hy.example.com#HY", None).unwrap();
        let settings = AppSettings {
            tunnel_mode: TunnelMode::Gaming,
            games: vec!["valorant.exe".into()],
            ..Default::default()
        };
        let cfg = compile_tunnel_config(&CompileInput {
            node: Some(&node),
            all_nodes: std::slice::from_ref(&node),
            settings: &settings,
            rules: &[],
            datasets: None,
            resolved_direct_dns: "217.218.155.155",
            clash_api_port: 19090,
            clash_api_secret: "secret",
            probe_port: None,
        })
        .unwrap();
        let route_rules = cfg["route"]["rules"].as_array().unwrap();
        assert_eq!(route_rules[0]["action"], "sniff");
        assert_eq!(route_rules[1]["action"], "hijack-dns");
        assert_eq!(
            route_rules[2]["process_path_regex"][0],
            r"(?i)(?:^|[\\/])valorant\.exe$"
        );
        assert_eq!(route_rules[2]["outbound"], OUTBOUND_DIRECT);
        // DNS rules also route game queries to DNS_DIRECT
        let dns_rules = cfg["dns"]["rules"].as_array().unwrap();
        assert!(dns_rules.iter().any(|r| {
            r["server"] == DNS_DIRECT
                && r["process_path_regex"][0] == r"(?i)(?:^|[\\/])valorant\.exe$"
        }));
    }

    #[test]
    fn quic_protocols_never_emit_utls_or_fragment() {
        let mut node =
            parse_uri("hy2://pw123@hy.example.com:443?sni=hy.example.com#HY", None).unwrap();
        node.tls.fingerprint = Some("chrome".into());
        let settings = AppSettings {
            tls_fragment_default: true,
            ..Default::default()
        };
        let cfg = compile_tunnel_config(&CompileInput {
            node: Some(&node),
            all_nodes: std::slice::from_ref(&node),
            settings: &settings,
            rules: &[],
            datasets: None,
            resolved_direct_dns: "217.218.155.155",
            clash_api_port: 19090,
            clash_api_secret: "secret",
            probe_port: None,
        })
        .unwrap();
        let proxy_out = cfg["outbounds"]
            .as_array()
            .unwrap()
            .iter()
            .find(|o| o["tag"] == OUTBOUND_PROXY)
            .unwrap();
        assert!(proxy_out["tls"].get("utls").is_none());
        assert!(proxy_out["tls"].get("fragment").is_none());
    }

    #[test]
    fn vless_flow_normalized_and_stripped_on_ws() {
        let mut node = parse_uri(
            "vless://11111111-2222-3333-4444-555555555555@p.example.com:443?security=tls&flow=xtls-rprx-vision-udp443#V",
            None,
        )
        .unwrap();
        let settings = AppSettings::default();
        let cfg = compile_tunnel_config(&CompileInput {
            node: Some(&node),
            all_nodes: std::slice::from_ref(&node),
            settings: &settings,
            rules: &[],
            datasets: None,
            resolved_direct_dns: "217.218.155.155",
            clash_api_port: 19090,
            clash_api_secret: "secret",
            probe_port: None,
        })
        .unwrap();
        let out = &cfg["outbounds"][1];
        assert_eq!(out["flow"], "xtls-rprx-vision");

        node.transport = TransportConfig::Ws {
            path: Some("/ws".into()),
            host: None,
            max_early_data: None,
            early_data_header_name: None,
        };
        let cfg2 = compile_tunnel_config(&CompileInput {
            node: Some(&node),
            all_nodes: std::slice::from_ref(&node),
            settings: &settings,
            rules: &[],
            datasets: None,
            resolved_direct_dns: "217.218.155.155",
            clash_api_port: 19090,
            clash_api_secret: "secret",
            probe_port: None,
        })
        .unwrap();
        assert!(cfg2["outbounds"][1].get("flow").is_none());
    }

    #[test]
    fn hostname_proxy_dns_gets_domain_resolver_and_bootstrap() {
        let node = parse_uri(
            "wg://privkey@198.51.100.1:51820?publickey=pubkey&address=10.0.0.2#WG",
            None,
        )
        .unwrap();
        let settings = AppSettings {
            proxy_dns: "https://cloudflare-dns.com/dns-query".into(),
            proxy_dns_protocol: DnsProtocol::Https,
            ..Default::default()
        };
        let cfg = compile_tunnel_config(&CompileInput {
            node: Some(&node),
            all_nodes: std::slice::from_ref(&node),
            settings: &settings,
            rules: &[],
            datasets: None,
            resolved_direct_dns: "217.218.155.155",
            clash_api_port: 19090,
            clash_api_secret: "secret",
            probe_port: None,
        })
        .unwrap();
        assert_eq!(cfg["endpoints"][0]["address"][0], "10.0.0.2/32");
        assert_eq!(cfg["dns"]["servers"][1]["server"], "cloudflare-dns.com");
        assert_eq!(cfg["dns"]["servers"][1]["domain_resolver"], DNS_DIRECT);
        assert_eq!(cfg["dns"]["rules"][0]["domain"][0], "cloudflare-dns.com");
    }

    #[test]
    fn after_iran_still_blocks_iranian_ad_trackers() {
        let node = parse_uri("hy2://pw1@a.example.com:443?sni=a.example.com#A", None).unwrap();
        let settings = AppSettings {
            rule_priority: RulePriority::AfterIran,
            enabled_packs: vec!["adblock".into()],
            ..Default::default()
        };
        let cfg = compile_tunnel_config(&CompileInput {
            node: Some(&node),
            all_nodes: std::slice::from_ref(&node),
            settings: &settings,
            rules: &[],
            datasets: None,
            resolved_direct_dns: "217.218.155.155",
            clash_api_port: 19090,
            clash_api_secret: "secret",
            probe_port: None,
        })
        .unwrap();
        let rules = cfg["route"]["rules"].as_array().unwrap();
        let tapsell_idx = rules
            .iter()
            .position(|r| r["domain_suffix"] == json!(["tapsell.ir"]) && r["action"] == "reject")
            .expect("tapsell.ir block rule");
        let ir_idx = rules
            .iter()
            .position(|r| r["domain_suffix"] == json!(["ir"]) && r["outbound"] == OUTBOUND_DIRECT)
            .expect(".ir direct rule");
        assert!(tapsell_idx < ir_idx);
    }

    #[test]
    fn probe_config_pins_physical_interface_when_provided() {
        let node = parse_uri("hy2://pw1@a.example.com:443?sni=a.example.com#A", None).unwrap();
        let cfg = compile_probe_config(
            &node,
            "217.218.155.155",
            19090,
            19091,
            "sec",
            false,
            Some("Ethernet"),
        )
        .unwrap();
        assert_eq!(cfg["route"]["default_interface"], "Ethernet");
        assert!(cfg["route"].get("auto_detect_interface").is_none());
    }

    #[test]
    fn wireguard_emits_endpoint_not_outbound() {
        let node = parse_uri(
            "wg://privkey@198.51.100.1:51820?publickey=pubkey&address=10.0.0.2/32#WG",
            None,
        )
        .unwrap();
        let settings = AppSettings::default();
        let cfg = compile_tunnel_config(&CompileInput {
            node: Some(&node),
            all_nodes: std::slice::from_ref(&node),
            settings: &settings,
            rules: &[],
            datasets: None,
            resolved_direct_dns: "217.218.155.155",
            clash_api_port: 19090,
            clash_api_secret: "secret",
            probe_port: None,
        })
        .unwrap();
        assert_eq!(cfg["endpoints"][0]["type"], "wireguard");
        assert_eq!(cfg["endpoints"][0]["tag"], OUTBOUND_PROXY);
        assert_eq!(cfg["outbounds"].as_array().unwrap().len(), 1); // only "direct"
    }

    #[test]
    fn urltest_emits_multi_server_outbound_and_bootstrap_dns() {
        let n1 = parse_uri("hy2://pw1@a.example.com:443?sni=a.example.com#A", None).unwrap();
        let n2 = parse_uri("trojan://pw2@b.example.com:443?sni=b.example.com#B", None).unwrap();
        let settings = AppSettings {
            auto_select_fastest: true,
            ..Default::default()
        };
        let cfg = compile_tunnel_config(&CompileInput {
            node: None,
            all_nodes: &[n1, n2],
            settings: &settings,
            rules: &[],
            datasets: None,
            resolved_direct_dns: "217.218.155.155",
            clash_api_port: 19090,
            clash_api_secret: "secret",
            probe_port: None,
        })
        .unwrap();

        let outbounds = cfg["outbounds"].as_array().unwrap();
        let urltest = outbounds
            .iter()
            .find(|o| o["tag"] == OUTBOUND_PROXY)
            .unwrap();
        assert_eq!(urltest["type"], "urltest");
        assert_eq!(urltest["outbounds"], json!(["srv-0", "srv-1"]));
        let bootstrap = &cfg["dns"]["rules"][0]["domain"];
        assert_eq!(bootstrap, &json!(["a.example.com", "b.example.com"]));
    }

    #[test]
    fn tun_ipv6_leak_block_and_lan_inbound_and_packs() {
        let n1 = parse_uri("hy2://pw1@a.example.com:443?sni=a.example.com#A", None).unwrap();
        let settings = AppSettings {
            block_ipv6_leaks: true,
            lan_share: true,
            lan_port: 10809,
            lan_auth: true,
            lan_user: "ls".into(),
            lan_password: "Secret123".into(),
            enabled_packs: vec!["adblock".into()],
            ..Default::default()
        };

        let cfg = compile_tunnel_config(&CompileInput {
            node: Some(&n1),
            all_nodes: std::slice::from_ref(&n1),
            settings: &settings,
            rules: &[],
            datasets: None,
            resolved_direct_dns: "217.218.155.155",
            clash_api_port: 19090,
            clash_api_secret: "secret",
            probe_port: None,
        })
        .unwrap();

        let inbounds = cfg["inbounds"].as_array().unwrap();
        assert_eq!(inbounds[0]["address"].as_array().unwrap().len(), 2);
        assert_eq!(inbounds[1]["tag"], "lan-in");
        assert_eq!(inbounds[1]["listen"], "0.0.0.0");
        assert_eq!(inbounds[1]["users"][0]["username"], "ls");

        let route_rules = cfg["route"]["rules"].as_array().unwrap();
        assert!(route_rules
            .iter()
            .any(|r| r["ip_version"] == 6 && r["action"] == "reject"));
        assert!(route_rules
            .iter()
            .any(|r| r["domain_suffix"] == json!(["doubleclick.net"]) && r["action"] == "reject"));
    }

    #[test]
    fn xhttp_transport_returns_honest_error() {
        let node = parse_uri(
            "vless://11111111-2222-3333-4444-555555555555@x.example.com:443?type=xhttp&security=tls#XH",
            None,
        )
        .unwrap();
        let settings = AppSettings::default();
        let err = compile_tunnel_config(&CompileInput {
            node: Some(&node),
            all_nodes: std::slice::from_ref(&node),
            settings: &settings,
            rules: &[],
            datasets: None,
            resolved_direct_dns: "217.218.155.155",
            clash_api_port: 19090,
            clash_api_secret: "secret",
            probe_port: None,
        })
        .unwrap_err();
        assert!(err.contains("XHTTP"));
    }

    #[test]
    fn batch_probe_config_routes_each_server_by_auth_user() {
        let n1 = parse_uri("hy2://pw1@a.example.com:443?sni=a.example.com#A", None).unwrap();
        let n2 = parse_uri("trojan://pw2@b.example.com:443?sni=b.example.com#B", None).unwrap();
        let bad = parse_uri(
            "vless://11111111-2222-3333-4444-555555555555@x.example.com:443?type=xhttp&security=tls#XH",
            None,
        )
        .unwrap();
        let (cfg, included) = compile_batch_probe_config(
            &[n1.clone(), bad, n2.clone()],
            "217.218.155.155",
            19090,
            19091,
            "sec",
            false,
            Some("Ethernet"),
        )
        .unwrap();
        assert_eq!(included.len(), 2);
        assert_eq!(included[0].0, n1.id);
        assert_eq!(included[1].0, n2.id);
        assert_eq!(cfg["route"]["default_interface"], "Ethernet");
        assert_eq!(cfg["inbounds"][0]["users"].as_array().unwrap().len(), 2);
        assert_eq!(cfg["route"]["rules"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn proxy_and_lan_resolve_before_geoip_ir_and_iran_apps_bypass_dns_and_route() {
        let node = parse_uri("hy2://pw1@a.example.com:443?sni=a.example.com#A", None).unwrap();
        let ds = ResolvedDatasets {
            geoip_path: std::path::PathBuf::from("geoip-ir.srs"),
            geosite_path: std::path::PathBuf::from("geosite-ir.srs"),
        };
        let settings = AppSettings {
            tunnel_mode: TunnelMode::Proxy,
            lan_share: true,
            lan_auth: false,
            routing_mode: RoutingMode::Smart,
            enabled_packs: vec!["iran_apps".into()],
            ..Default::default()
        };
        let cfg = compile_tunnel_config(&CompileInput {
            node: Some(&node),
            all_nodes: std::slice::from_ref(&node),
            settings: &settings,
            rules: &[],
            datasets: Some(&ds),
            resolved_direct_dns: "217.218.155.155",
            clash_api_port: 19090,
            clash_api_secret: "secret",
            probe_port: None,
        })
        .unwrap();

        let route_rules = cfg["route"]["rules"].as_array().unwrap();
        let geosite_idx = route_rules
            .iter()
            .position(|r| r["rule_set"] == json!(["geosite-ir"]) && r["outbound"] == OUTBOUND_DIRECT)
            .expect("geosite-ir direct rule");
        let resolve_idx = route_rules
            .iter()
            .position(|r| r["action"] == "resolve" && r["inbound"] == json!(["mixed-in", "lan-in"]))
            .expect("resolve action for proxy/lan inbounds");
        let geoip_idx = route_rules
            .iter()
            .position(|r| r["rule_set"] == json!(["geoip-ir"]) && r["outbound"] == OUTBOUND_DIRECT)
            .expect("geoip-ir direct rule");
        assert!(geosite_idx < resolve_idx && resolve_idx < geoip_idx);

        // Iranian desktop apps pack must emit both DNS direct process rule AND route direct process rule
        let dns_rules = cfg["dns"]["rules"].as_array().unwrap();
        assert!(dns_rules.iter().any(|r| {
            r["server"] == DNS_DIRECT
                && r["process_path_regex"]
                    .as_array()
                    .is_some_and(|arr| arr.iter().any(|v| v.as_str().unwrap_or("").contains("eitaa")))
        }));
        assert!(route_rules.iter().any(|r| {
            r["outbound"] == OUTBOUND_DIRECT
                && r["process_path_regex"]
                    .as_array()
                    .is_some_and(|arr| arr.iter().any(|v| v.as_str().unwrap_or("").contains("eitaa")))
        }));
    }

    #[test]
    fn split_tunnel_whitelist_routes_only_selected_apps_and_dns_through_proxy() {
        let node = parse_uri("hy2://pw1@a.example.com:443?sni=a.example.com#A", None).unwrap();
        let settings = AppSettings {
            routing_mode: RoutingMode::Smart,
            app_split_mode: AppSplitMode::OnlySelected,
            split_tunnel_apps: vec!["chrome.exe".into(), "telegram.exe".into()],
            ..Default::default()
        };
        let cfg = compile_tunnel_config(&CompileInput {
            node: Some(&node),
            all_nodes: std::slice::from_ref(&node),
            settings: &settings,
            rules: &[],
            datasets: None,
            resolved_direct_dns: "217.218.155.155",
            clash_api_port: 19090,
            clash_api_secret: "secret",
            probe_port: Some(19092),
        })
        .unwrap();

        assert_eq!(cfg["route"]["final"], OUTBOUND_DIRECT);
        assert_eq!(cfg["dns"]["final"], DNS_DIRECT);
        let route_rules = cfg["route"]["rules"].as_array().unwrap();
        assert!(route_rules.iter().any(|r| {
            r["outbound"] == OUTBOUND_PROXY
                && r["process_path_regex"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|v| v.as_str().unwrap_or("").contains("chrome")))
        }));
        let dns_rules = cfg["dns"]["rules"].as_array().unwrap();
        assert!(dns_rules.iter().any(|r| {
            r["server"] == DNS_PROXY
                && r["process_path_regex"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|v| v.as_str().unwrap_or("").contains("telegram")))
        }));
    }
}
