//! Pure sing-box 1.14 configuration compiler (zero I/O, fully unit-tested).
//! Supports all 7 protocols, modern transports, TLS/REALITY/Fragment, TUN/Gaming/Proxy modes,
//! Iranian smart split-routing, and anti-poisoning split DNS that respects BeforeIran overrides.

use crate::core::datasets::ResolvedDatasets;
use crate::state::{
    AppSettings, DnsProtocol, ProtocolConfig, RoutingMode, RoutingRule, RuleAction, RuleKind,
    RulePriority, ServerNode, TlsConfig, TransportConfig, TunnelMode,
};
use serde_json::{json, Map, Value};
use std::net::IpAddr;

pub const TUN_ADAPTER_NAME: &str = "LoneShield";
pub const OUTBOUND_DIRECT: &str = "direct";
pub const OUTBOUND_PROXY: &str = "proxy";
const DNS_DIRECT: &str = "dns-direct";
const DNS_PROXY: &str = "dns-proxy";

pub struct CompileInput<'a> {
    pub node: Option<&'a ServerNode>,
    pub settings: &'a AppSettings,
    pub rules: &'a [RoutingRule],
    pub datasets: Option<&'a ResolvedDatasets>,
    pub resolved_direct_dns: &'a str,
    pub clash_api_port: u16,
    pub clash_api_secret: &'a str,
}

pub fn compile_tunnel_config(input: &CompileInput<'_>) -> Result<Value, String> {
    let settings = input.settings;
    let is_direct_mode = settings.routing_mode == RoutingMode::Direct;

    let node = if is_direct_mode {
        None
    } else {
        let n = input
            .node
            .ok_or_else(|| "Select a proxy server before connecting".to_string())?;
        n.validate()?;
        Some(n)
    };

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
            inbounds.push(json!({
                "type": "tun",
                "tag": "tun-in",
                "interface_name": TUN_ADAPTER_NAME,
                "address": ["172.19.0.1/30"],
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

    // 2. Outbounds & Endpoints
    let mut outbounds = vec![json!({
        "type": "direct",
        "tag": OUTBOUND_DIRECT
    })];
    let mut endpoints = Vec::new();

    if let Some(n) = node {
        match &n.protocol {
            ProtocolConfig::WireGuard { .. } => {
                endpoints.push(build_wireguard_endpoint(n, OUTBOUND_PROXY));
            }
            _ => {
                outbounds.push(build_proxy_outbound(
                    n,
                    OUTBOUND_PROXY,
                    settings.tls_fragment_default,
                ));
            }
        }
    }

    // 3. DNS Servers & Rules
    let mut dns_servers = vec![json!({
        "tag": DNS_DIRECT,
        "type": "udp",
        "server": input.resolved_direct_dns
    })];

    if !is_direct_mode {
        let proxy_dns = settings.proxy_dns.trim();
        let server_obj = match settings.proxy_dns_protocol {
            DnsProtocol::Udp => json!({
                "tag": DNS_PROXY,
                "type": "udp",
                "server": proxy_dns,
                "detour": OUTBOUND_PROXY
            }),
            DnsProtocol::Tls => json!({
                "tag": DNS_PROXY,
                "type": "tls",
                "server": proxy_dns,
                "server_port": 853,
                "detour": OUTBOUND_PROXY
            }),
            DnsProtocol::Https => json!({
                "tag": DNS_PROXY,
                "type": "https",
                "server": proxy_dns,
                "server_port": 443,
                "path": "/dns-query",
                "detour": OUTBOUND_PROXY
            }),
        };
        dns_servers.push(server_obj);
    }

    let mut dns_rules = Vec::new();
    // Bootstrap proxy server hostname over direct DNS to avoid recursion loop.
    if let Some(n) = node {
        if n.server.parse::<IpAddr>().is_err() {
            dns_rules.push(json!({
                "domain": [n.server.to_ascii_lowercase()],
                "action": "route",
                "server": DNS_DIRECT
            }));
        }
    }

    if settings.routing_mode == RoutingMode::Smart {
        let (user_direct_domains, user_direct_suffixes, user_proxy_domains, user_proxy_suffixes) =
            collect_dns_rule_lists(input.rules);

        // If user rules have priority BEFORE Iran, route explicit Proxy domain overrides to dns-proxy first!
        if settings.rule_priority == RulePriority::BeforeIran
            && (!user_proxy_domains.is_empty() || !user_proxy_suffixes.is_empty())
        {
            let mut rule = Map::new();
            rule.insert("action".into(), json!("route"));
            rule.insert("server".into(), json!(DNS_PROXY));
            if !user_proxy_domains.is_empty() {
                rule.insert("domain".into(), json!(user_proxy_domains));
            }
            if !user_proxy_suffixes.is_empty() {
                rule.insert("domain_suffix".into(), json!(user_proxy_suffixes));
            }
            dns_rules.push(Value::Object(rule));
        }

        // Iranian domains -> direct DNS
        let mut ir_suffixes = vec!["ir".to_string()];
        ir_suffixes.extend(user_direct_suffixes);
        ir_suffixes.sort_by_key(|s| (s != "ir", s.clone()));
        ir_suffixes.dedup();

        let mut direct_rule = Map::new();
        direct_rule.insert("action".into(), json!("route"));
        direct_rule.insert("server".into(), json!(DNS_DIRECT));
        direct_rule.insert("domain_suffix".into(), json!(ir_suffixes));
        if !user_direct_domains.is_empty() {
            direct_rule.insert("domain".into(), json!(user_direct_domains));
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

    let dns_final = if is_direct_mode {
        DNS_DIRECT
    } else {
        DNS_PROXY
    };

    // 4. Route Rules
    let mut route_rules = Vec::new();

    // Gaming mode: bypass selected games BEFORE sniffing and DNS hijack so game boosters/DNS stay untouched.
    if settings.tunnel_mode == TunnelMode::Gaming && !settings.games.is_empty() {
        route_rules.push(json!({
            "process_name": settings.games,
            "outbound": OUTBOUND_DIRECT
        }));
    }

    // Protocol sniffer
    route_rules.push(json!({ "action": "sniff" }));

    // DNS hijack in TUN modes
    if settings.tunnel_mode.uses_tun() {
        route_rules.push(json!({
            "protocol": "dns",
            "action": "hijack-dns"
        }));
    }

    // Private/LAN IPs always direct
    route_rules.push(json!({
        "ip_is_private": true,
        "outbound": OUTBOUND_DIRECT
    }));

    let mut rule_sets = Vec::new();
    match settings.routing_mode {
        RoutingMode::Smart => {
            let user_entries = build_custom_route_rules(input.rules);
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
                ir_entries.push(json!({
                    "rule_set": ["geoip-ir"],
                    "outbound": OUTBOUND_DIRECT
                }));
            }

            match settings.rule_priority {
                RulePriority::AfterIran => {
                    route_rules.extend(ir_entries);
                    route_rules.extend(user_entries);
                }
                RulePriority::BeforeIran => {
                    route_rules.extend(user_entries);
                    route_rules.extend(ir_entries);
                }
            }
        }
        RoutingMode::Global => {
            // Only apply explicit Block rules in Global mode; everything else goes to proxy.
            for r in input.rules.iter().filter(|r| r.enabled && r.action == RuleAction::Block) {
                route_rules.push(custom_rule_to_json(r));
            }
        }
        RoutingMode::Direct => {
            // Direct mode sends everything directly; only honor explicit Block rules.
            for r in input.rules.iter().filter(|r| r.enabled && r.action == RuleAction::Block) {
                route_rules.push(custom_rule_to_json(r));
            }
        }
    }

    let final_outbound = if is_direct_mode {
        OUTBOUND_DIRECT
    } else {
        OUTBOUND_PROXY
    };

    let mut route_obj = json!({
        "auto_detect_interface": true,
        "find_process": true,
        "default_domain_resolver": DNS_DIRECT,
        "rules": route_rules,
        "final": final_outbound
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
            "strategy": "ipv4_only"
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
/// Includes `dns` + `default_domain_resolver` so hostname-based nodes resolve reliably on 1.14.
pub fn compile_probe_config(
    node: &ServerNode,
    direct_dns: &str,
    clash_port: u16,
    mixed_port: u16,
    secret: &str,
    tls_fragment_default: bool,
) -> Result<Value, String> {
    node.validate()?;
    let dns_ip = if direct_dns.parse::<IpAddr>().is_ok() {
        direct_dns
    } else {
        crate::state::FALLBACK_DIRECT_DNS
    };

    let mut outbounds = vec![json!({ "type": "direct", "tag": OUTBOUND_DIRECT })];
    let mut endpoints = Vec::new();
    match &node.protocol {
        ProtocolConfig::WireGuard { .. } => {
            endpoints.push(build_wireguard_endpoint(node, OUTBOUND_PROXY));
        }
        _ => {
            outbounds.push(build_proxy_outbound(
                node,
                OUTBOUND_PROXY,
                tls_fragment_default,
            ));
        }
    }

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
        "route": {
            "auto_detect_interface": true,
            "default_domain_resolver": DNS_DIRECT,
            "final": OUTBOUND_PROXY
        },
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

fn collect_dns_rule_lists(
    rules: &[RoutingRule],
) -> (Vec<String>, Vec<String>, Vec<String>, Vec<String>) {
    let mut d_dom = Vec::new();
    let mut d_suf = Vec::new();
    let mut p_dom = Vec::new();
    let mut p_suf = Vec::new();
    for r in rules.iter().filter(|r| r.enabled && r.program.is_none()) {
        match (r.action, r.kind) {
            (RuleAction::Direct, RuleKind::Domain) => d_dom.push(r.value.clone()),
            (RuleAction::Direct, RuleKind::DomainSuffix) => d_suf.push(r.value.clone()),
            (RuleAction::Proxy, RuleKind::Domain) => p_dom.push(r.value.clone()),
            (RuleAction::Proxy, RuleKind::DomainSuffix) => p_suf.push(r.value.clone()),
            _ => {}
        }
    }
    for list in [&mut d_dom, &mut d_suf, &mut p_dom, &mut p_suf] {
        list.sort();
        list.dedup();
    }
    (d_dom, d_suf, p_dom, p_suf)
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
            obj.insert("process_name".into(), json!([rule.value]));
        }
    }
    if rule.kind != RuleKind::ProcessName {
        if let Some(prog) = &rule.program {
            obj.insert("process_name".into(), json!([prog]));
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

fn build_tls_object(tls: &TlsConfig, server: &str, tls_fragment_default: bool) -> Option<Value> {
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
    if !tls.alpn.is_empty() && tls.reality.is_none() {
        obj.insert("alpn".into(), json!(tls.alpn));
    }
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
    Some(Value::Object(obj))
}

fn build_transport_object(transport: &TransportConfig) -> Option<Value> {
    match transport {
        TransportConfig::Tcp => None,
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
            Some(Value::Object(obj))
        }
        TransportConfig::Grpc { service_name } => {
            let mut obj = Map::new();
            obj.insert("type".into(), json!("grpc"));
            if let Some(sn) = service_name {
                obj.insert("service_name".into(), json!(sn));
            }
            Some(Value::Object(obj))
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
            Some(Value::Object(obj))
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
            Some(Value::Object(obj))
        }
        TransportConfig::Xhttp { path, host, mode } => {
            let mut obj = Map::new();
            obj.insert("type".into(), json!("httpupgrade"));
            if let Some(p) = path {
                obj.insert("path".into(), json!(p));
            }
            if let Some(h) = host {
                obj.insert("host".into(), json!(h));
            }
            let _ = mode;
            Some(Value::Object(obj))
        }
    }
}

fn build_proxy_outbound(node: &ServerNode, tag: &str, tls_fragment_default: bool) -> Value {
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
            if let Some(f) = flow {
                if !f.trim().is_empty() {
                    obj.insert("flow".into(), json!(f));
                }
            }
            if let Some(pe) = packet_encoding {
                if !pe.trim().is_empty() {
                    obj.insert("packet_encoding".into(), json!(pe));
                }
            }
            if let Some(tr) = build_transport_object(&node.transport) {
                obj.insert("transport".into(), tr);
            }
            if let Some(tls) = build_tls_object(&node.tls, &node.server, tls_fragment_default) {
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
            if let Some(tr) = build_transport_object(&node.transport) {
                obj.insert("transport".into(), tr);
            }
            if let Some(tls) = build_tls_object(&node.tls, &node.server, tls_fragment_default) {
                obj.insert("tls".into(), tls);
            }
        }
        ProtocolConfig::Trojan { password } => {
            obj.insert("type".into(), json!("trojan"));
            obj.insert("password".into(), json!(password));
            if let Some(tr) = build_transport_object(&node.transport) {
                obj.insert("transport".into(), tr);
            }
            if let Some(tls) = build_tls_object(&node.tls, &node.server, tls_fragment_default) {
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
            if let Some(tls) = build_tls_object(&node.tls, &node.server, false) {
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
            if let Some(tls) = build_tls_object(&node.tls, &node.server, false) {
                obj.insert("tls".into(), tls);
            }
        }
        ProtocolConfig::WireGuard { .. } => {
            // WireGuard is emitted in `endpoints` on sing-box 1.11+.
        }
    }

    Value::Object(obj)
}

fn build_wireguard_endpoint(node: &ServerNode, tag: &str) -> Value {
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
    obj.insert("address".into(), json!(local_addresses));
    obj.insert("private_key".into(), json!(private_key));
    obj.insert("mtu".into(), json!(mtu.unwrap_or(1408)));
    obj.insert("peers".into(), json!([Value::Object(peer)]));
    Value::Object(obj)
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
        let mut settings = AppSettings::default();
        settings.rule_priority = RulePriority::BeforeIran;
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
            settings: &settings,
            rules: &rules,
            datasets: Some(&ds),
            resolved_direct_dns: "217.218.155.155",
            clash_api_port: 19090,
            clash_api_secret: "secret",
        })
        .unwrap();

        let dns_rules = cfg["dns"]["rules"].as_array().unwrap();
        // Rule 0: proxy server bootstrap, Rule 1: special.ir -> dns-proxy BEFORE ir suffix!
        assert_eq!(dns_rules[1]["server"], DNS_PROXY);
        assert_eq!(dns_rules[1]["domain"][0], "special.ir");
        assert_eq!(dns_rules[2]["server"], DNS_DIRECT);
        assert_eq!(dns_rules[2]["domain_suffix"][0], "ir");
    }

    #[test]
    fn gaming_mode_bypasses_games_before_sniff() {
        let node = parse_uri("hy2://pw123@hy.example.com:443?sni=hy.example.com#HY", None).unwrap();
        let mut settings = AppSettings::default();
        settings.tunnel_mode = TunnelMode::Gaming;
        settings.games = vec!["valorant.exe".into()];
        let cfg = compile_tunnel_config(&CompileInput {
            node: Some(&node),
            settings: &settings,
            rules: &[],
            datasets: None,
            resolved_direct_dns: "217.218.155.155",
            clash_api_port: 19090,
            clash_api_secret: "secret",
        })
        .unwrap();
        let route_rules = cfg["route"]["rules"].as_array().unwrap();
        assert_eq!(route_rules[0]["process_name"][0], "valorant.exe");
        assert_eq!(route_rules[0]["outbound"], OUTBOUND_DIRECT);
        assert_eq!(route_rules[1]["action"], "sniff");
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
            settings: &settings,
            rules: &[],
            datasets: None,
            resolved_direct_dns: "217.218.155.155",
            clash_api_port: 19090,
            clash_api_secret: "secret",
        })
        .unwrap();
        assert_eq!(cfg["endpoints"][0]["type"], "wireguard");
        assert_eq!(cfg["endpoints"][0]["tag"], OUTBOUND_PROXY);
        assert_eq!(cfg["outbounds"].as_array().unwrap().len(), 1); // only "direct"
    }
}
