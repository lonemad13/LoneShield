//! Pure sing-box configuration generator (targets the sing-box 1.14 schema).
//! No I/O happens here: the caller supplies dataset paths, the Clash API port and secret.
//!
//! Route order (first match wins):
//!   sniff → hijack DNS → private IPs → [user rules if BeforeIran] → Iranian domains →
//!   Iranian IPs → [user rules if AfterIran] → final = proxy

use crate::model::{CustomRule, DnsProxyType, GroupStrategy, Mode, Profile, Protocol, RouteAction, RoutingMode, RuleKind, RulePriority, ServerGroup, Settings, Tls, Transport, Via};
use std::collections::HashMap;
use serde_json::{json, Map, Value};
use std::net::IpAddr;

pub const TUN_NAME: &str = "LoneShield";
pub const PROXY_TAG: &str = "proxy";
pub const DIRECT_TAG: &str = "direct";
pub const DNS_DIRECT: &str = "dns-direct";
pub const DNS_PROXY: &str = "dns-proxy";
pub const RULESET_GEOIP_IR: &str = "geoip-ir";
pub const RULESET_GEOSITE_IR: &str = "geosite-ir";
/// IPv6 is switched off for everyone until filtered sites work with it: the saved `ipv6`
/// setting is ignored, the tunnel gets no IPv6 address and DNS answers IPv4 only.
pub const IPV6_SUPPORTED: bool = false;

pub struct GenInput<'a> {
    pub profile: &'a Profile,
    pub settings: &'a Settings,
    /// The engine's rules (your rules, then enabled packs): `Persisted::effective_rules`.
    pub rules: &'a [CustomRule],
    /// Every server, for rules and groups that name one.
    pub servers: &'a [Profile],
    pub groups: &'a [ServerGroup],
    pub geoip_path: &'a str,
    pub geosite_path: &'a str,
    pub cache_path: &'a str,
    pub clash_port: u16,
    pub clash_secret: &'a str,
}

/// Prefix of the outbound tag of a server other than the active one.
pub const SERVER_PREFIX: &str = "srv-";
/// Prefix of a group's selector tag.
pub const GROUP_PREFIX: &str = "grp-";
/// The automatic selector over all servers.
pub const AUTO_TAG: &str = "grp-auto";

/// Why a route rule is in the configuration, so a decision can be explained.
#[derive(Clone, Debug, PartialEq)]
pub enum RuleSource {
    Games,
    Sniff,
    HijackDns,
    Private,
    IranSuffix,
    IranDomains,
    IranIps,
    /// Index into `GenInput::rules`.
    Rule(usize),
}

/// A group selector in the configuration.
#[derive(Clone, Debug, PartialEq)]
pub struct GroupOut {
    pub tag: String,
    /// `None` for the automatic group.
    pub group_id: Option<String>,
    pub name: String,
    pub strategy: GroupStrategy,
    /// Member outbound tags, highest priority first.
    pub members: Vec<String>,
    pub default: String,
}

/// What the generator did, beside the configuration itself.
#[derive(Clone, Debug, Default)]
pub struct Trace {
    /// One entry per `route.rules` element, same order.
    pub rules: Vec<RuleSource>,
    /// Outbound tag → server id (the active server is `PROXY_TAG`).
    pub servers: HashMap<String, String>,
    pub groups: Vec<GroupOut>,
    /// Rules that could not use the server they name (removed, invalid, disabled group); they
    /// use the active server instead.
    pub warnings: Vec<String>,
}

pub fn build_config(i: &GenInput) -> Result<Value, String> {
    build_config_traced(i).map(|(v, _)| v)
}

fn server_tag(active: &Profile, id: &str) -> String {
    if id == active.id {
        PROXY_TAG.to_string()
    } else {
        format!("{SERVER_PREFIX}{id}")
    }
}

/// Outbounds for servers and groups the rules use, and the tag each rule's target maps to.
struct Targets {
    outbounds: Vec<Value>,
    trace_servers: HashMap<String, String>,
    groups: Vec<GroupOut>,
    warnings: Vec<String>,
    hosts: Vec<String>,
}

impl Targets {
    fn new(i: &GenInput) -> Targets {
        let mut t = Targets { outbounds: Vec::new(), trace_servers: HashMap::new(), groups: Vec::new(), warnings: Vec::new(), hosts: Vec::new() };
        if i.settings.routing_mode != RoutingMode::Direct {
            t.trace_servers.insert(PROXY_TAG.to_string(), i.profile.id.clone());
        }
        t
    }

    /// Adds the server's outbound once; `None` when it does not exist or is not valid.
    fn server(&mut self, i: &GenInput, id: &str) -> Option<String> {
        let tag = server_tag(i.profile, id);
        if self.trace_servers.contains_key(&tag) {
            return Some(tag);
        }
        let p = i.servers.iter().find(|p| p.id == id)?;
        if p.validate().is_err() {
            return None;
        }
        let mut o = proxy_outbound(p);
        o["tag"] = json!(tag);
        self.outbounds.push(o);
        self.hosts.push(p.server.clone());
        self.trace_servers.insert(tag.clone(), id.to_string());
        Some(tag)
    }

    fn group(&mut self, i: &GenInput, id: &str) -> Option<String> {
        let tag = format!("{GROUP_PREFIX}{id}");
        if self.groups.iter().any(|g| g.tag == tag) {
            return Some(tag);
        }
        let g = i.groups.iter().find(|g| g.id == id && g.enabled)?;
        let members: Vec<String> = g.members.iter().filter_map(|m| self.server(i, m)).collect();
        if members.is_empty() {
            return None;
        }
        let preferred = g.preferred.as_ref().and_then(|p| i.servers.iter().find(|s| &s.id == p)).map(|s| server_tag(i.profile, &s.id));
        let default = preferred.filter(|p| members.contains(p)).unwrap_or_else(|| members[0].clone());
        self.groups.push(GroupOut { tag: tag.clone(), group_id: Some(id.to_string()), name: g.name.clone(), strategy: g.strategy, members, default });
        Some(tag)
    }

    fn auto(&mut self, i: &GenInput) -> Option<String> {
        if self.groups.iter().any(|g| g.tag == AUTO_TAG) {
            return Some(AUTO_TAG.to_string());
        }
        let ids: Vec<String> = i.servers.iter().map(|s| s.id.clone()).collect();
        let members: Vec<String> = ids.iter().filter_map(|id| self.server(i, id)).collect();
        if members.is_empty() {
            return None;
        }
        let default = if members.iter().any(|m| m == PROXY_TAG) { PROXY_TAG.to_string() } else { members[0].clone() };
        self.groups.push(GroupOut { tag: AUTO_TAG.into(), group_id: None, name: "Automatic".into(), strategy: GroupStrategy::Auto, members, default });
        Some(AUTO_TAG.to_string())
    }

    /// The outbound for a rule. A target that cannot be used falls back to the active server
    /// and is reported, so connecting never fails because a server was removed.
    fn for_rule(&mut self, i: &GenInput, r: &CustomRule) -> String {
        if r.action == RouteAction::Direct {
            return DIRECT_TAG.to_string();
        }
        let (tag, what) = match &r.via {
            None => return PROXY_TAG.to_string(),
            Some(Via::Server(id)) => (self.server(i, id), "its server was removed or is not valid"),
            Some(Via::Group(id)) => (self.group(i, id), "its server group was removed, is turned off or has no usable server"),
            Some(Via::Auto) => (self.auto(i), "there is no usable server for automatic selection"),
        };
        tag.unwrap_or_else(|| {
            self.warnings.push(format!("{} uses the active server: {what}", r.value));
            PROXY_TAG.to_string()
        })
    }
}

/// The configuration and how it was made (see [`Trace`]).
pub fn build_config_traced(i: &GenInput) -> Result<(Value, Trace), String> {
    let s = i.settings;
    if s.routing_mode != RoutingMode::Direct {
        i.profile.validate()?;
    }
    validate_settings(s)?;
    if !matches!(s.log_level.as_str(), "trace" | "debug" | "info" | "warn" | "error" | "fatal" | "panic") {
        return Err("Invalid log level".into());
    }

    // Outbounds of the servers and groups the rules use.
    let mut targets = Targets::new(i);
    let enabled: Vec<(usize, &CustomRule)> = i.rules.iter().enumerate().filter(|(_, r)| r.enabled).collect();
    let rule_tags: Vec<String> = match s.routing_mode {
        RoutingMode::Direct => vec![DIRECT_TAG.to_string(); enabled.len()],
        RoutingMode::ViaServer => vec![PROXY_TAG.to_string(); enabled.len()],
        RoutingMode::Smart => enabled.iter().map(|(_, r)| targets.for_rule(i, r)).collect(),
    };

    let mut dns_rules = Vec::new();
    // Proxy servers' own hostnames must be resolved directly, otherwise resolving a tunnel
    // endpoint would itself go through the tunnel.
    let mut hosts: Vec<String> = std::iter::once(i.profile.server.clone()).chain(targets.hosts.iter().cloned()).filter(|h| !h.is_empty() && h.parse::<IpAddr>().is_err()).map(|h| h.to_lowercase()).collect();
    hosts.sort();
    hosts.dedup();
    if !hosts.is_empty() {
        dns_rules.push(json!({
            "domain": hosts,
            "action": "route",
            "server": DNS_DIRECT
        }));
    }
    if s.routing_mode == RoutingMode::Smart {
        dns_rules.push(json!({
            "rule_set": [RULESET_GEOSITE_IR],
            "action": "route",
            "server": DNS_DIRECT
        }));
    }
    // Every .ir name, and the user's own "direct" sites, resolve directly too: they must keep
    // working when the proxy is slow or down, and Iranian CDNs answer with Iranian edges.
    let mut direct_domains: Vec<String> = Vec::new();
    let mut direct_suffixes: Vec<String> = if s.routing_mode == RoutingMode::Smart { vec!["ir".to_string()] } else { Vec::new() };
    for r in i.rules.iter().filter(|r| s.routing_mode == RoutingMode::Smart && r.enabled && r.action == RouteAction::Direct && r.program.is_none()) {
        match r.kind {
            RuleKind::Domain => direct_domains.push(r.value.trim().to_lowercase()),
            RuleKind::DomainSuffix => direct_suffixes.push(r.value.trim().trim_start_matches('.').to_lowercase()),
            _ => {}
        }
    }
    direct_suffixes.sort_by_key(|suffix| (suffix != "ir", suffix.clone()));
    direct_suffixes.dedup();
    if !direct_suffixes.is_empty() || !direct_domains.is_empty() {
        let mut names = json!({ "action": "route", "server": DNS_DIRECT });
        if !direct_suffixes.is_empty() {
            names["domain_suffix"] = json!(direct_suffixes);
        }
        if !direct_domains.is_empty() {
            names["domain"] = json!(direct_domains);
        }
        dns_rules.push(names);
    }
    // Smart routing checks direct A answers for Iranian destinations. Other names stay on the
    // proxy resolver; Private DNS skips this ISP-side check entirely.
    if s.routing_mode == RoutingMode::Smart && !s.dns_private {
        dns_rules.push(json!({ "query_type": ["A"], "action": "evaluate", "server": DNS_DIRECT }));
        dns_rules.push(json!({ "match_response": true, "rule_set": [RULESET_GEOIP_IR], "action": "respond" }));
    }

    let ipv6 = IPV6_SUPPORTED && s.ipv6;
    let dns = json!({
        "servers": dns_servers(s),
        "rules": dns_rules,
        "final": if s.routing_mode == RoutingMode::Direct { DNS_DIRECT } else { DNS_PROXY },
        "strategy": if ipv6 { "prefer_ipv4" } else { "ipv4_only" }
    });

    let mut addresses = vec!["172.19.0.1/30".to_string()];
    if ipv6 {
        addresses.push("fdfe:dcba:9876::1/126".to_string());
    }
    let tun = json!({
        "type": "tun",
        "tag": "tun-in",
        "interface_name": TUN_NAME,
        "address": addresses,
        "mtu": s.mtu,
        "auto_route": true,
        "strict_route": true,
        "stack": "mixed"
    });

    let iran_rules = if s.routing_mode == RoutingMode::Smart { vec![
        // Every .ir name goes direct even when the rule-set does not list it: Iranian sites often
        // refuse visitors from foreign addresses, so sending one through the proxy breaks it.
        (json!({ "domain_suffix": ["ir"], "outbound": DIRECT_TAG }), RuleSource::IranSuffix),
        (json!({ "rule_set": [RULESET_GEOSITE_IR], "outbound": DIRECT_TAG }), RuleSource::IranDomains),
        (json!({ "rule_set": [RULESET_GEOIP_IR], "outbound": DIRECT_TAG }), RuleSource::IranIps),
    ] } else { Vec::new() };
    let custom_rules: Vec<(Value, RuleSource)> = enabled
        .iter()
        .zip(&rule_tags)
        .map(|((n, r), tag)| custom_rule_json(r, tag).map(|v| (v, RuleSource::Rule(*n))))
        .collect::<Result<_, _>>()?;

    let mut route_rules: Vec<(Value, RuleSource)> = Vec::new();
    // Gaming mode: listed games go out unchanged, before sniffing and DNS capture, so a game
    // booster or gaming DNS the user relies on keeps working.
    if s.mode == Mode::Gaming {
        let games: Vec<String> = s.games.iter().filter_map(|g| crate::model::program_name(g).ok()).collect();
        if !games.is_empty() {
            route_rules.push((json!({ "process_name": games, "outbound": DIRECT_TAG }), RuleSource::Games));
        }
    }
    route_rules.push((json!({ "action": "sniff" }), RuleSource::Sniff));
    if s.mode.uses_tun() {
        route_rules.push((json!({ "protocol": "dns", "action": "hijack-dns" }), RuleSource::HijackDns));
    }
    route_rules.push((json!({ "ip_is_private": true, "outbound": DIRECT_TAG }), RuleSource::Private));
    match s.rule_priority {
        RulePriority::AfterIran => {
            route_rules.extend(iran_rules);
            route_rules.extend(custom_rules);
        }
        RulePriority::BeforeIran => {
            route_rules.extend(custom_rules);
            route_rules.extend(iran_rules);
        }
    }
    let (route_rules, sources): (Vec<Value>, Vec<RuleSource>) = route_rules.into_iter().unzip();

    let mut outbounds = if s.routing_mode == RoutingMode::Direct { Vec::new() } else { vec![proxy_outbound(i.profile)] };
    outbounds.extend(targets.outbounds.iter().cloned());
    for g in &targets.groups {
        // A selector: LoneShield's group controller picks the member (failover, automatic or fixed)
        // through the Clash API. Switching closes connections on the old member so apps
        // reconnect through the new one.
        outbounds.push(json!({
            "type": "selector",
            "tag": g.tag,
            "outbounds": g.members,
            "default": g.default,
            "interrupt_exist_connections": true
        }));
    }
    outbounds.push(json!({ "type": "direct", "tag": DIRECT_TAG }));

    let mut route = json!({
        "auto_detect_interface": true,
        "find_process": true,
        "default_domain_resolver": DNS_DIRECT,
        "rules": route_rules,
        "final": if s.routing_mode == RoutingMode::Direct { DIRECT_TAG } else { PROXY_TAG }
    });
    if s.routing_mode == RoutingMode::Smart {
        route["rule_set"] = json!([
            { "type": "local", "tag": RULESET_GEOIP_IR, "format": "binary", "path": i.geoip_path },
            { "type": "local", "tag": RULESET_GEOSITE_IR, "format": "binary", "path": i.geosite_path }
        ]);
    }

    let config = json!({
        "log": { "level": s.log_level, "timestamp": true },
        "dns": dns,
        "inbounds": inbounds(s, tun),
        "outbounds": outbounds,
        "route": route,
        "experimental": {
            "cache_file": { "enabled": true, "path": i.cache_path },
            "clash_api": {
                "external_controller": format!("127.0.0.1:{}", i.clash_port),
                "secret": i.clash_secret
            }
        }
    });
    let trace = Trace { rules: sources, servers: targets.trace_servers, groups: targets.groups, warnings: targets.warnings };
    Ok((config, trace))
}

/// Minimal config used only to measure relay delay: one proxy outbound, no inbound and no TUN,
/// so it needs no administrator rights. `auto_detect_interface` keeps its sockets on the physical
/// NIC, which also makes the measurement valid while the main tunnel is running.
pub fn build_test_config(profile: &Profile, clash_port: u16, clash_secret: &str, cache_path: &str, inbound_port: Option<u16>) -> Result<Value, String> {
    profile.validate()?;
    // A speed test needs a local port to send its requests through; a delay test needs none.
    let inbounds: Vec<Value> = inbound_port
        .map(|p| vec![json!({ "type": "mixed", "tag": "test-in", "listen": "127.0.0.1", "listen_port": p })])
        .unwrap_or_default();
    Ok(json!({
        "log": { "level": "error" },
        "inbounds": inbounds,
        "outbounds": [proxy_outbound(profile), { "type": "direct", "tag": DIRECT_TAG }],
        "route": {
            "auto_detect_interface": true,
            "final": PROXY_TAG
        },
        "experimental": {
            "cache_file": { "enabled": false, "path": cache_path },
            "clash_api": {
                "external_controller": format!("127.0.0.1:{clash_port}"),
                "secret": clash_secret
            }
        }
    }))
}

pub const LAN_TAG: &str = "lan-in";

/// The TUN (or, in Proxy mode, the local port) and, with LAN sharing, a port other devices on
/// the network use. Route rules do not look at the inbound, so shared traffic is split the same
/// way.
fn inbounds(s: &Settings, tun: Value) -> Vec<Value> {
    let mut v = vec![if s.mode.uses_tun() {
        tun
    } else {
        // Proxy mode: SOCKS5 and HTTP on one local port, no system-wide capture.
        json!({ "type": "mixed", "tag": "mixed-in", "listen": "127.0.0.1", "listen_port": s.proxy_port })
    }];
    if s.lan_share {
        let mut lan = json!({ "type": "mixed", "tag": LAN_TAG, "listen": "0.0.0.0", "listen_port": s.lan_port });
        if s.lan_auth {
            lan["users"] = json!([{ "username": s.lan_user, "password": s.lan_password }]);
        }
        v.push(lan);
    }
    v
}

pub fn validate_settings(s: &Settings) -> Result<(), String> {
    if s.direct_dns.trim() != crate::model::AUTO_DNS {
        s.direct_dns
            .parse::<IpAddr>()
            .map_err(|_| "Direct DNS must be an IP address or \"auto\"".to_string())?;
    }
    s.proxy_dns
        .parse::<IpAddr>()
        .map_err(|_| "Proxy DNS must be an IP address".to_string())?;
    if s.proxy_port == 0 {
        return Err("Proxy port must be between 1 and 65535".into());
    }
    if !(1280..=9000).contains(&s.mtu) {
        return Err("MTU must be between 1280 and 9000".into());
    }
    if s.lan_share {
        if s.lan_port == 0 || (s.lan_port == s.proxy_port && !s.mode.uses_tun()) {
            return Err("Choose a LAN sharing port other than the proxy port".into());
        }
        if s.lan_auth && (s.lan_user.trim().is_empty() || s.lan_password.len() < 6) {
            return Err("LAN sharing needs a user name and a password of at least 6 characters".into());
        }
    }
    Ok(())
}

/// The direct resolver as an address. "auto" is resolved by the caller before the config is
/// built (`tunnel::resolve_direct_dns`); if it reaches here unresolved, the national resolver is used.
fn direct_dns_ip(v: &str) -> &str {
    if v.trim() == crate::model::AUTO_DNS {
        crate::model::FALLBACK_DIRECT_DNS
    } else {
        v
    }
}

fn dns_servers(s: &Settings) -> Value {
    let proxy = match s.proxy_dns_type {
        DnsProxyType::Udp if s.routing_mode == RoutingMode::Direct => json!({
            "type": "udp", "tag": DNS_PROXY, "server": s.proxy_dns
        }),
        DnsProxyType::Tls if s.routing_mode == RoutingMode::Direct => json!({
            "type": "tls", "tag": DNS_PROXY, "server": s.proxy_dns, "server_port": 853
        }),
        DnsProxyType::Udp => json!({
            "type": "udp", "tag": DNS_PROXY, "server": s.proxy_dns, "detour": PROXY_TAG
        }),
        DnsProxyType::Tls => json!({
            "type": "tls", "tag": DNS_PROXY, "server": s.proxy_dns, "server_port": 853, "detour": PROXY_TAG
        }),
    };
    json!([
        { "type": "udp", "tag": DNS_DIRECT, "server": direct_dns_ip(&s.direct_dns) },
        proxy
    ])
}

fn custom_rule_json(r: &CustomRule, outbound: &str) -> Result<Value, String> {
    let value = r.value.trim();
    let obj = match r.kind {
        RuleKind::Domain => json!({ "domain": [value.to_lowercase()] }),
        RuleKind::DomainSuffix => json!({ "domain_suffix": [value.trim_start_matches('.').to_lowercase()] }),
        RuleKind::Ip => {
            let ip: IpAddr = value.parse().map_err(|_| format!("Invalid IP address: {value}"))?;
            let prefix = if ip.is_ipv4() { 32 } else { 128 };
            json!({ "ip_cidr": [format!("{ip}/{prefix}")] })
        }
        RuleKind::Cidr => json!({ "ip_cidr": [value] }),
        RuleKind::ProcessName => json!({ "process_name": [value.to_ascii_lowercase()] }),
    };
    let mut obj = obj;
    let map = obj.as_object_mut().unwrap();
    if let Some(program) = r.program.as_ref().filter(|p| !p.is_empty()) {
        // Combined with the site above: sing-box matches both, so only this program is affected.
        map.insert("process_name".into(), json!([program.to_ascii_lowercase()]));
    }
    map.insert("outbound".into(), json!(outbound));
    Ok(obj)
}

pub fn proxy_outbound(p: &Profile) -> Value {
    let mut o = Map::new();
    o.insert("tag".into(), json!(PROXY_TAG));
    o.insert("type".into(), json!(p.protocol.as_str()));
    o.insert("server".into(), json!(p.server));
    o.insert("server_port".into(), json!(p.port));
    match p.protocol {
        Protocol::Vless => {
            o.insert("uuid".into(), json!(p.uuid.clone().unwrap_or_default()));
            if let Some(flow) = p.flow.as_ref().filter(|f| !f.is_empty()) {
                o.insert("flow".into(), json!(flow));
            }
        }
        Protocol::Vmess => {
            o.insert("uuid".into(), json!(p.uuid.clone().unwrap_or_default()));
            o.insert("security".into(), json!(p.method.clone().unwrap_or_else(|| "auto".into())));
        }
        Protocol::Trojan => {
            o.insert("password".into(), json!(p.password.clone().unwrap_or_default()));
        }
        Protocol::Shadowsocks => {
            o.insert("method".into(), json!(p.method.clone().unwrap_or_default()));
            o.insert("password".into(), json!(p.password.clone().unwrap_or_default()));
        }
    }
    if p.tls.enabled && p.protocol != Protocol::Shadowsocks {
        o.insert("tls".into(), tls_json(&p.tls, &p.server));
    }
    if p.protocol != Protocol::Shadowsocks {
        if let Some(t) = transport_json(&p.transport) {
            o.insert("transport".into(), t);
        }
    }
    Value::Object(o)
}

fn tls_json(tls: &Tls, server: &str) -> Value {
    let mut t = Map::new();
    t.insert("enabled".into(), json!(true));
    let sni = tls
        .server_name
        .clone()
        .filter(|s| !s.is_empty())
        .or_else(|| if server.parse::<IpAddr>().is_err() { Some(server.to_string()) } else { None });
    if let Some(sni) = sni {
        t.insert("server_name".into(), json!(sni));
    }
    if tls.insecure {
        t.insert("insecure".into(), json!(true));
    }
    if !tls.alpn.is_empty() {
        t.insert("alpn".into(), json!(tls.alpn));
    }
    if tls.fingerprint.is_some() || tls.reality.is_some() {
        t.insert(
            "utls".into(),
            json!({ "enabled": true, "fingerprint": tls.fingerprint.clone().unwrap_or_else(|| "chrome".into()) }),
        );
    }
    if let Some(r) = &tls.reality {
        let mut reality = Map::new();
        reality.insert("enabled".into(), json!(true));
        reality.insert("public_key".into(), json!(r.public_key));
        if let Some(sid) = r.short_id.as_ref().filter(|s| !s.is_empty()) {
            reality.insert("short_id".into(), json!(sid));
        }
        t.insert("reality".into(), Value::Object(reality));
    }
    Value::Object(t)
}

fn transport_json(t: &Transport) -> Option<Value> {
    match t.kind.as_str() {
        "ws" => {
            let mut v = json!({ "type": "ws", "path": t.path.clone().unwrap_or_else(|| "/".into()) });
            if let Some(host) = t.host.as_ref().filter(|h| !h.is_empty()) {
                v["headers"] = json!({ "Host": host });
            }
            Some(v)
        }
        "grpc" => Some(json!({ "type": "grpc", "service_name": t.service_name.clone().unwrap_or_default() })),
        "httpupgrade" => {
            let mut v = json!({ "type": "httpupgrade", "path": t.path.clone().unwrap_or_else(|| "/".into()) });
            if let Some(host) = t.host.as_ref().filter(|h| !h.is_empty()) {
                v["host"] = json!(host);
            }
            Some(v)
        }
        "http" => {
            let mut v = json!({ "type": "http", "path": t.path.clone().unwrap_or_else(|| "/".into()) });
            if let Some(host) = t.host.as_ref().filter(|h| !h.is_empty()) {
                v["host"] = json!([host]);
            }
            Some(v)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{new_id, Protocol, RoutingMode, Settings, Transport};

    fn sample_profile(server: &str) -> Profile {
        Profile {
            id: new_id(),
            name: "t".into(),
            protocol: Protocol::Vless,
            server: server.into(),
            port: 443,
            uuid: Some("11111111-2222-3333-4444-555555555555".into()),
            flow: None,
            password: None,
            method: None,
            transport: Transport { kind: "ws".into(), path: Some("/ws".into()), host: Some("h.example.com".into()), service_name: None },
            tls: Tls { enabled: true, server_name: Some("h.example.com".into()), ..Default::default() },
            subscription_id: None,
            created_at: 0,
        }
    }

    fn gen(profile: &Profile, settings: &Settings, rules: &[CustomRule]) -> Value {
        build_config(&GenInput {
            profile,
            settings,
            rules,
            servers: &[],
            groups: &[],
            geoip_path: "C:/x/geoip-ir.srs",
            geosite_path: "C:/x/geosite-ir.srs",
            cache_path: "C:/x/cache.db",
            clash_port: 19090,
            clash_secret: "s",
        })
        .unwrap()
    }

    fn rule(kind: RuleKind, value: &str, action: RouteAction) -> CustomRule {
        CustomRule { id: new_id(), kind, value: value.into(), action, enabled: true, program: None, via: None }
    }

    #[test]
    fn auto_direct_dns_is_valid_and_never_reaches_the_config_as_text() {
        let s = Settings::default();
        assert_eq!(s.direct_dns, crate::model::AUTO_DNS);
        assert!(validate_settings(&s).is_ok());
        let cfg = gen(&sample_profile("example.com"), &s, &[]);
        let direct = cfg["dns"]["servers"].as_array().unwrap().iter().find(|x| x["tag"] == DNS_DIRECT).unwrap().clone();
        assert!(direct["server"].as_str().unwrap().parse::<IpAddr>().is_ok());
    }

    #[test]
    fn default_order_puts_iran_before_custom_and_final_is_proxy() {
        let p = sample_profile("example.com");
        let rules = vec![rule(RuleKind::DomainSuffix, "corp.example", RouteAction::Direct)];
        let cfg = gen(&p, &Settings::default(), &rules);
        let r = cfg["route"]["rules"].as_array().unwrap();
        let idx = |pred: &dyn Fn(&Value) -> bool| r.iter().position(|x| pred(x)).unwrap();
        let private = idx(&|x| x.get("ip_is_private").is_some());
        let geosite = idx(&|x| x.get("rule_set").map(|v| v[0] == RULESET_GEOSITE_IR).unwrap_or(false));
        let custom = idx(&|x| x["domain_suffix"][0] == "corp.example");
        let ir = idx(&|x| x["domain_suffix"][0] == "ir");
        assert!(private < geosite && geosite < custom);
        assert!(private < ir && ir < custom, "every .ir name goes direct before the user's rules");
        assert_eq!(r[ir]["outbound"], DIRECT_TAG);
        assert_eq!(cfg["route"]["final"], PROXY_TAG);
    }

    #[test]
    fn before_iran_moves_custom_rules_first() {
        let p = sample_profile("example.com");
        let mut s = Settings::default();
        s.rule_priority = RulePriority::BeforeIran;
        let rules = vec![rule(RuleKind::Domain, "a.example", RouteAction::Proxy)];
        let cfg = gen(&p, &s, &rules);
        let r = cfg["route"]["rules"].as_array().unwrap();
        let custom = r.iter().position(|x| x.get("domain").is_some()).unwrap();
        let geosite = r.iter().position(|x| x.get("rule_set").is_some()).unwrap();
        assert!(custom < geosite);
    }

    #[test]
    fn routing_modes_change_the_generated_config() {
        let p = sample_profile("example.com");
        let direct_rule = vec![rule(RuleKind::Domain, "private.example", RouteAction::Direct)];

        let smart = gen(&p, &Settings::default(), &direct_rule);
        assert_eq!(smart["route"]["final"], PROXY_TAG);
        assert!(smart["route"]["rule_set"].as_array().is_some_and(|sets| !sets.is_empty()));
        assert!(smart["route"]["rules"].as_array().unwrap().iter().any(|r| r["domain"][0] == "private.example" && r["outbound"] == DIRECT_TAG));

        let mut via = Settings::default();
        via.routing_mode = RoutingMode::ViaServer;
        let via = gen(&p, &via, &direct_rule);
        assert_eq!(via["route"]["final"], PROXY_TAG);
        assert!(via["route"].get("rule_set").is_none());
        assert!(via["route"]["rules"].as_array().unwrap().iter().any(|r| r["domain"][0] == "private.example" && r["outbound"] == PROXY_TAG));

        let mut direct = Settings::default();
        direct.routing_mode = RoutingMode::Direct;
        let direct = gen(&p, &direct, &[]);
        assert_eq!(direct["route"]["final"], DIRECT_TAG);
        assert!(direct["route"].get("rule_set").is_none());
        assert_eq!(direct["dns"]["final"], DNS_DIRECT);
    }

    #[test]
    fn direct_mode_builds_without_a_server_profile() {
        let mut p = sample_profile("example.com");
        p.server.clear();
        let mut settings = Settings::default();
        settings.routing_mode = RoutingMode::Direct;
        let cfg = gen(&p, &settings, &[]);
        let outbounds = cfg["outbounds"].as_array().unwrap();
        assert_eq!(outbounds.len(), 1);
        assert_eq!(outbounds[0]["tag"], DIRECT_TAG);
        assert_eq!(cfg["route"]["final"], DIRECT_TAG);
    }

    #[test]
    fn hostname_server_resolved_directly() {
        let cfg = gen(&sample_profile("proxy.example.com"), &Settings::default(), &[]);
        let dns_rules = cfg["dns"]["rules"].as_array().unwrap();
        assert!(dns_rules.iter().any(|r| r["domain"][0] == "proxy.example.com" && r["server"] == DNS_DIRECT));
    }

    #[test]
    fn iranian_names_resolve_directly_and_others_try_direct_first() {
        let rules = vec![
            rule(RuleKind::DomainSuffix, "corp.example", RouteAction::Direct),
            rule(RuleKind::Domain, "a.example", RouteAction::Proxy),
        ];
        let cfg = gen(&sample_profile("1.2.3.4"), &Settings::default(), &rules);
        let d = cfg["dns"]["rules"].as_array().unwrap();
        let names = d.iter().find(|r| r.get("domain_suffix").is_some()).unwrap();
        assert_eq!(names["domain_suffix"], json!(["ir", "corp.example"]));
        assert_eq!(names["server"], DNS_DIRECT);
        assert!(names.get("domain").is_none(), "proxy rules must not resolve directly");
        let eval = d.iter().position(|r| r["action"] == "evaluate").unwrap();
        let respond = d.iter().position(|r| r["action"] == "respond").unwrap();
        assert_eq!(d[eval]["server"], DNS_DIRECT);
        assert_eq!(d[eval]["query_type"], json!(["A"]), "a filtered AAAA answer is Iranian space");
        assert_eq!(d[respond]["rule_set"][0], RULESET_GEOIP_IR);
        assert_eq!(d[respond]["match_response"], true);
        assert_eq!(respond, eval + 1);
        assert_eq!(cfg["dns"]["final"], DNS_PROXY);
    }

    #[test]
    fn ip_custom_rule_becomes_host_cidr() {
        let cfg = gen(&sample_profile("1.2.3.4"), &Settings::default(), &[rule(RuleKind::Ip, "8.8.8.8", RouteAction::Proxy)]);
        let r = cfg["route"]["rules"].as_array().unwrap();
        assert!(r.iter().any(|x| x["ip_cidr"][0] == "8.8.8.8/32" && x["outbound"] == PROXY_TAG));
    }

    #[test]
    fn disabled_rules_are_skipped_and_ipv4_only_drops_v6() {
        let mut s = Settings::default();
        s.ipv6 = false;
        let mut r = rule(RuleKind::Domain, "x.example", RouteAction::Direct);
        r.enabled = false;
        let cfg = gen(&sample_profile("1.2.3.4"), &s, &[r]);
        let rules = cfg["route"]["rules"].as_array().unwrap();
        assert!(!rules.iter().any(|x| x.get("domain").is_some()));
        assert_eq!(cfg["inbounds"][0]["address"].as_array().unwrap().len(), 1);
        assert_eq!(cfg["dns"]["strategy"], "ipv4_only");
    }

    #[test]
    fn ipv6_stays_off_even_when_saved_on() {
        let mut s = Settings::default();
        s.ipv6 = true;
        let cfg = gen(&sample_profile("1.2.3.4"), &s, &[]);
        assert_eq!(cfg["inbounds"][0]["address"].as_array().unwrap().len(), 1);
        assert_eq!(cfg["dns"]["strategy"], "ipv4_only");
    }

    #[test]
    fn invalid_dns_ip_is_rejected() {
        let mut s = Settings::default();
        s.direct_dns = "dns.example.com".into();
        let p = sample_profile("1.2.3.4");
        let res = build_config(&GenInput {
            profile: &p,
            settings: &s,
            rules: &[],
            servers: &[],
            groups: &[],
            geoip_path: "a",
            geosite_path: "b",
            cache_path: "c",
            clash_port: 1,
            clash_secret: "s",
        });
        assert!(res.is_err());
    }

    #[test]
    fn proxy_mode_opens_local_mixed_port_without_tun() {
        let mut s = Settings::default();
        s.mode = Mode::Proxy;
        let cfg = gen(&sample_profile("1.2.3.4"), &s, &[]);
        let inbound = &cfg["inbounds"][0];
        assert_eq!(inbound["type"], "mixed");
        assert_eq!(inbound["listen"], "127.0.0.1");
        assert_eq!(inbound["listen_port"], 10808);
        let rules = cfg["route"]["rules"].as_array().unwrap();
        assert!(!rules.iter().any(|r| r["action"] == "hijack-dns"));
        assert_eq!(cfg["route"]["final"], PROXY_TAG);
    }

    #[test]
    fn gaming_mode_sends_games_out_before_sniffing() {
        let mut s = Settings::default();
        s.mode = Mode::Gaming;
        s.games = vec!["C:\\Games\\Valorant.exe".into(), "cs2.exe".into()];
        let cfg = gen(&sample_profile("1.2.3.4"), &s, &[]);
        let rules = cfg["route"]["rules"].as_array().unwrap();
        assert_eq!(rules[0]["process_name"], json!(["valorant.exe", "cs2.exe"]));
        assert_eq!(rules[0]["outbound"], DIRECT_TAG);
        assert_eq!(rules[1]["action"], "sniff");
        assert_eq!(cfg["inbounds"][0]["type"], "tun");
    }

    #[test]
    fn program_scoped_rule_matches_site_and_program_together() {
        let mut r = rule(RuleKind::DomainSuffix, "youtube.com", RouteAction::Direct);
        r.program = Some("chrome.exe".into());
        let cfg = gen(&sample_profile("1.2.3.4"), &Settings::default(), &[r]);
        let rules = cfg["route"]["rules"].as_array().unwrap();
        let found = rules.iter().find(|x| x["domain_suffix"][0] == "youtube.com").unwrap();
        assert_eq!(found["process_name"], json!(["chrome.exe"]));
        assert_eq!(found["outbound"], DIRECT_TAG);
    }

    #[test]
    fn vpn_mode_ignores_the_game_list() {
        let mut s = Settings::default();
        s.games = vec!["cs2.exe".into()];
        let cfg = gen(&sample_profile("1.2.3.4"), &s, &[]);
        let rules = cfg["route"]["rules"].as_array().unwrap();
        assert!(!rules.iter().any(|r| r.get("process_name").is_some()));
        assert_eq!(rules[0]["action"], "sniff");
    }

    #[test]
    fn lan_sharing_adds_a_protected_port() {
        let mut s = Settings { lan_share: true, lan_port: 10809, lan_auth: true, lan_user: "loneshield".into(), lan_password: "secret12".into(), ..Default::default() };
        let v = inbounds(&s, json!({ "type": "tun", "tag": "tun-in" }));
        assert_eq!(v.len(), 2);
        assert_eq!(v[1]["listen"], "0.0.0.0");
        assert_eq!(v[1]["users"][0]["password"], "secret12");
        assert!(validate_settings(&s).is_ok());
        s.lan_password = "abc".into();
        assert!(validate_settings(&s).is_err(), "too short a password");
        s.lan_auth = false;
        assert!(inbounds(&s, json!({})).get(1).map(|i| i.get("users").is_none()).unwrap());
        s.lan_share = false;
        assert_eq!(inbounds(&s, json!({})).len(), 1);
    }

}
