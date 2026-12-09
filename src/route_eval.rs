//! Evaluates a request against the exact `route` section LoneShield hands to sing-box, with
//! sing-box's matching rules: within one rule the destination items (`domain`, `domain_suffix`,
//! `ip_cidr`, `ip_is_private`, `rule_set`) match if any of them does, and every other item
//! (`process_name`, `protocol`) must match too; the first matching rule decides, otherwise
//! `final`. Rule-set membership is answered by the sing-box binary itself.
//!
//! The simulator, the rule inspector and conflict detection all use this, on the configuration
//! `singbox_config::build_config_traced` produces for a real connect: there is no second set of
//! routing rules.

use crate::singbox_config::{RuleSource, Trace, DIRECT_TAG, PROXY_TAG};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::Mutex;

#[derive(Clone, Debug, Default, Serialize, serde::Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    /// Exe name ("chrome.exe").
    pub process: Option<String>,
    pub domain: Option<String>,
    pub ip: Option<IpAddr>,
    pub port: u16,
    pub udp: bool,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum StepStatus {
    /// This rule decided the route.
    Decided,
    /// It matched but only acts (sniff), evaluation goes on.
    Applied,
    NotMatched,
    /// Could match, but needs information the request does not have (the IP a name
    /// resolves to); treated as not matching, and the decision is marked as estimated.
    Depends,
    /// After the deciding rule.
    NotReached,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub index: usize,
    pub source: String,
    /// Index into the engine rules (user and pack rules), when it is one.
    pub rule: Option<usize>,
    pub label: String,
    pub status: StepStatus,
    pub reason: String,
    /// Outbound tag it sends to, if it routes.
    pub outbound: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Decision {
    pub outbound: String,
    /// The step that decided, `None` when the final outbound applied.
    pub decided_by: Option<usize>,
    pub steps: Vec<Step>,
    /// Facts that only real traffic settles (sniffed names, resolved addresses).
    pub runtime: Vec<String>,
    pub estimated: bool,
}

/// Answers "does rule-set `tag` contain `query`".
pub trait RuleSets {
    fn matches(&self, tag: &str, query: &str) -> Result<bool, String>;
}

fn source_label(s: &RuleSource) -> (&'static str, Option<usize>) {
    match s {
        RuleSource::Games => ("Gaming mode: your games", None),
        RuleSource::Sniff => ("Read the site name (sniffing)", None),
        RuleSource::HijackDns => ("Capture DNS queries", None),
        RuleSource::Private => ("Private and local addresses", None),
        RuleSource::IranSuffix => ("Every .ir name", None),
        RuleSource::IranDomains => ("Iranian domains (rule-set)", None),
        RuleSource::IranIps => ("Iranian IP ranges (rule-set)", None),
        RuleSource::Rule(n) => ("Rule", Some(*n)),
    }
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_ascii_lowercase())).collect()).unwrap_or_default()
}

pub fn suffix_match(host: &str, suffix: &str) -> bool {
    let s = suffix.trim_start_matches('.');
    host == s || host.ends_with(&format!(".{s}"))
}

pub fn cidr_contains(cidr: &str, ip: &IpAddr) -> bool {
    let Some((net, len)) = cidr.split_once('/') else { return cidr.parse::<IpAddr>().map(|n| &n == ip).unwrap_or(false) };
    let (Ok(net), Ok(len)) = (net.parse::<IpAddr>(), len.parse::<u32>()) else { return false };
    match (net, ip) {
        (IpAddr::V4(n), IpAddr::V4(a)) if len <= 32 => {
            let mask = if len == 0 { 0 } else { u32::MAX << (32 - len) };
            (u32::from(n) & mask) == (u32::from(*a) & mask)
        }
        (IpAddr::V6(n), IpAddr::V6(a)) if len <= 128 => {
            let mask = if len == 0 { 0 } else { u128::MAX << (128 - len) };
            (u128::from(n) & mask) == (u128::from(*a) & mask)
        }
        _ => false,
    }
}

/// sing-box's `ip_is_private`: private, loopback, link-local, unique-local and CGNAT ranges.
pub fn is_private(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => v.is_private() || v.is_loopback() || v.is_link_local() || v.is_unspecified() || cidr_contains("100.64.0.0/10", ip),
        IpAddr::V6(v) => v.is_loopback() || v.is_unspecified() || (v.segments()[0] & 0xfe00) == 0xfc00 || (v.segments()[0] & 0xffc0) == 0xfe80,
    }
}

/// Evaluates `req` against the route section of `config`.
pub fn evaluate(config: &Value, trace: &Trace, req: &Request, sets: &dyn RuleSets) -> Decision {
    let rules = config["route"]["rules"].as_array().cloned().unwrap_or_default();
    let fin = config["route"]["final"].as_str().unwrap_or(PROXY_TAG).to_string();
    let host = req.domain.as_ref().map(|d| d.trim().trim_end_matches('.').to_ascii_lowercase()).filter(|d| !d.is_empty());
    let process = req.process.as_ref().map(|p| p.to_ascii_lowercase());
    let mut steps = Vec::new();
    let mut decided: Option<(usize, String)> = None;
    let mut estimated = false;
    let mut runtime = Vec::new();
    if host.is_some() && req.ip.is_none() {
        runtime.push("Only the name is known: rules that look at the address are estimated. Resolve the name to check them.".into());
    }
    if host.is_some() && req.ip.is_some() {
        runtime.push("In real traffic the name comes from sniffing (TLS, HTTP or QUIC); a connection that sends no name is matched by its address only.".into());
    }
    for (i, r) in rules.iter().enumerate() {
        let src = trace.rules.get(i).cloned().unwrap_or(RuleSource::Sniff);
        let (label, rule_idx) = source_label(&src);
        let outbound = r.get("outbound").and_then(|o| o.as_str()).map(str::to_string);
        if decided.is_some() {
            steps.push(Step { index: i, source: label.into(), rule: rule_idx, label: describe(r), status: StepStatus::NotReached, reason: "An earlier rule already decided".into(), outbound });
            continue;
        }
        if r.get("action").and_then(|a| a.as_str()) == Some("sniff") {
            steps.push(Step { index: i, source: label.into(), rule: rule_idx, label: describe(r), status: StepStatus::Applied, reason: "The site name is read from the first bytes of the connection".into(), outbound: None });
            continue;
        }
        let (status, reason) = match_rule(r, &host, req, &process, sets);
        if status == StepStatus::Depends {
            estimated = true;
        }
        let is_route = outbound.is_some() || r.get("action").and_then(|a| a.as_str()) == Some("hijack-dns");
        let status = if status == StepStatus::Decided && !is_route { StepStatus::Applied } else { status };
        if status == StepStatus::Decided {
            let tag = outbound.clone().unwrap_or_else(|| "dns".into());
            decided = Some((i, tag));
        }
        steps.push(Step { index: i, source: label.into(), rule: rule_idx, label: describe(r), status, reason, outbound });
    }
    let (decided_by, outbound) = match decided {
        Some((i, t)) => (Some(i), t),
        None => (None, fin),
    };
    Decision { outbound, decided_by, steps, runtime, estimated }
}

/// One rule: `Decided` when it matches, else why not.
fn match_rule(r: &Value, host: &Option<String>, req: &Request, process: &Option<String>, sets: &dyn RuleSets) -> (StepStatus, String) {
    // Non-address conditions must all hold.
    if let Some(p) = r.get("protocol").and_then(|p| p.as_str()) {
        let dns = req.port == 53;
        if !(p == "dns" && dns) {
            return (StepStatus::NotMatched, format!("Only {p} traffic"));
        }
    }
    if let Some(list) = r.get("process_name") {
        let names = strings(list);
        match process {
            Some(p) if names.contains(p) => {}
            Some(p) => return (StepStatus::NotMatched, format!("Program is {p}, the rule is for {}", names.join(", "))),
            None => return (StepStatus::NotMatched, format!("Only for {}; no program given", names.join(", "))),
        }
    }
    // Destination conditions: any one matching is enough.
    let mut address_items = 0;
    let mut depends = false;
    let mut why = Vec::new();
    if let Some(list) = r.get("domain") {
        address_items += 1;
        let names = strings(list);
        if let Some(h) = host {
            if names.contains(h) {
                return (StepStatus::Decided, format!("{h} is listed"));
            }
        }
        why.push("name not listed".to_string());
    }
    if let Some(list) = r.get("domain_suffix") {
        address_items += 1;
        let sufs = strings(list);
        if let Some(h) = host {
            if let Some(s) = sufs.iter().find(|s| suffix_match(h, s)) {
                return (StepStatus::Decided, format!("{h} ends with {s}"));
            }
        }
        why.push("name does not end with a listed suffix".to_string());
    }
    if let Some(list) = r.get("ip_cidr") {
        address_items += 1;
        let cidrs = strings(list);
        match &req.ip {
            Some(ip) => {
                if let Some(c) = cidrs.iter().find(|c| cidr_contains(c, ip)) {
                    return (StepStatus::Decided, format!("{ip} is in {c}"));
                }
                why.push(format!("{ip} is in none of the ranges"));
            }
            None => depends = true,
        }
    }
    if r.get("ip_is_private").and_then(|v| v.as_bool()) == Some(true) {
        address_items += 1;
        match &req.ip {
            Some(ip) if is_private(ip) => return (StepStatus::Decided, format!("{ip} is a private address")),
            Some(ip) => why.push(format!("{ip} is public")),
            None => depends = true,
        }
    }
    if let Some(list) = r.get("rule_set") {
        address_items += 1;
        for tag in strings(list) {
            let ip_set = tag.contains("geoip");
            let query = if ip_set { req.ip.map(|i| i.to_string()) } else { host.clone() };
            match query {
                Some(q) => match sets.matches(&tag, &q) {
                    Ok(true) => return (StepStatus::Decided, format!("{q} is in the {tag} list")),
                    Ok(false) => why.push(format!("{q} is not in {tag}")),
                    Err(e) => {
                        depends = true;
                        why.push(format!("{tag} could not be checked: {e}"));
                    }
                },
                None if ip_set => depends = true,
                None => why.push("no name to look up".into()),
            }
        }
    }
    if address_items == 0 {
        // Conditions above held and there is no destination condition.
        return (StepStatus::Decided, "Every condition holds".into());
    }
    if depends {
        return (StepStatus::Depends, "Depends on the address the name resolves to".into());
    }
    (StepStatus::NotMatched, why.join("; "))
}

/// A short human form of a rule's conditions.
pub fn describe(r: &Value) -> String {
    let mut parts = Vec::new();
    let take = |k: &str| strings(&r[k]);
    if let Some(p) = r.get("process_name") {
        parts.push(format!("program {}", strings(p).join(", ")));
    }
    for (k, label) in [("domain", "name"), ("domain_suffix", "name ends with"), ("ip_cidr", "address in"), ("rule_set", "list")] {
        let v = take(k);
        if !v.is_empty() {
            let shown: Vec<String> = v.iter().take(4).cloned().collect();
            parts.push(format!("{label} {}{}", shown.join(", "), if v.len() > 4 { format!(" (+{})", v.len() - 4) } else { String::new() }));
        }
    }
    if r.get("ip_is_private").is_some() {
        parts.push("private address".into());
    }
    if let Some(p) = r.get("protocol").and_then(|p| p.as_str()) {
        parts.push(format!("protocol {p}"));
    }
    if parts.is_empty() {
        "all traffic".into()
    } else {
        parts.join(" and ")
    }
}

/// Rule-set lookups through `sing-box rule-set match`, cached (bounded) per file and query.
pub struct SingBoxSets {
    bin: PathBuf,
    files: HashMap<String, PathBuf>,
}

static CACHE: Mutex<Option<HashMap<(String, String), bool>>> = Mutex::new(None);
const CACHE_MAX: usize = 4096;

impl SingBoxSets {
    /// From the `route.rule_set` section of a generated configuration.
    pub fn from_config(bin: PathBuf, config: &Value) -> SingBoxSets {
        let files = config["route"]["rule_set"]
            .as_array()
            .map(|a| a.iter().filter_map(|r| Some((r["tag"].as_str()?.to_string(), PathBuf::from(r["path"].as_str()?)))).collect())
            .unwrap_or_default();
        SingBoxSets { bin, files }
    }
}

impl RuleSets for SingBoxSets {
    fn matches(&self, tag: &str, query: &str) -> Result<bool, String> {
        let file = self.files.get(tag).ok_or_else(|| format!("{tag} is not in the configuration"))?;
        // The file's change time is in the key, so an updated rule-set is asked again.
        let stamp = std::fs::metadata(file).and_then(|m| m.modified()).map(|t| format!("{t:?}")).unwrap_or_default();
        let key = (format!("{}|{stamp}", file.display()), query.to_ascii_lowercase());
        if let Some(v) = CACHE.lock().unwrap().as_ref().and_then(|c| c.get(&key)) {
            return Ok(*v);
        }
        let out = crate::netwin::hidden_command(&self.bin.to_string_lossy())
            .args(["rule-set", "match", "-f", "binary"])
            .arg(file)
            .arg(query)
            .output()
            .map_err(|e| format!("could not run sing-box: {e}"))?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("sing-box failed").to_string());
        }
        // sing-box prints "match rules.[n]: …" for a hit, on stderr (its log stream), and
        // nothing for a miss; both streams are read so a future change of stream is harmless.
        let hit = String::from_utf8_lossy(&out.stderr).contains("match rules") || String::from_utf8_lossy(&out.stdout).contains("match rules");
        let mut g = CACHE.lock().unwrap();
        let c = g.get_or_insert_with(HashMap::new);
        if c.len() >= CACHE_MAX {
            c.clear();
        }
        c.insert(key, hit);
        Ok(hit)
    }
}

/// The outbound in words: Direct, the active server, a server, or a group and its member now.
pub fn outbound_label(tag: &str, trace: &Trace, names: &dyn Fn(&str) -> String, group_member: &dyn Fn(&str) -> Option<String>) -> String {
    if tag == DIRECT_TAG {
        return "Direct".into();
    }
    if tag == "dns" {
        return "LoneShield's DNS".into();
    }
    if let Some(id) = trace.servers.get(tag) {
        return if tag == PROXY_TAG { format!("{} (active server)", names(id)) } else { names(id) };
    }
    if let Some(g) = trace.groups.iter().find(|g| g.tag == tag) {
        let member = group_member(tag).unwrap_or_else(|| g.default.clone());
        let server = trace.servers.get(&member).map(|id| names(id)).unwrap_or(member);
        return format!("{} group → {server}", g.name);
    }
    tag.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CustomRule, Mode, Profile, RouteAction, RuleKind, ServerGroup, Settings, Via};
    use crate::singbox_config::{build_config_traced, GenInput};

    struct Fake;
    impl RuleSets for Fake {
        fn matches(&self, tag: &str, q: &str) -> Result<bool, String> {
            Ok(match tag {
                "geosite-ir" => q.ends_with("digikala.com"),
                "geoip-ir" => q.starts_with("185.37."),
                _ => false,
            })
        }
    }

    fn server(id: &str, name: &str) -> Profile {
        let mut p = crate::parse::parse_link("trojan://secret@uk.example.net:443?sni=uk.example.net#UK").unwrap();
        p.id = id.into();
        p.name = name.into();
        p
    }

    fn rule(kind: RuleKind, value: &str, action: RouteAction, via: Option<Via>, program: Option<&str>) -> CustomRule {
        CustomRule { id: value.into(), kind, value: value.into(), action, enabled: true, program: program.map(str::to_string), via }
    }

    fn gen(rules: &[CustomRule], settings: &Settings) -> (Value, Trace) {
        let servers = vec![server("a", "Germany"), server("b", "Finland"), server("c", "Netherlands")];
        let groups = vec![ServerGroup {
            id: "g".into(),
            name: "Gaming".into(),
            description: String::new(),
            members: vec!["b".into(), "c".into()],
            strategy: crate::model::GroupStrategy::Failover,
            preferred: None,
            enabled: true,
            check_secs: 60,
            fail_threshold: 3,
            recover_threshold: 3,
        }];
        build_config_traced(&GenInput { profile: &servers[0], settings, rules, servers: &servers, groups: &groups, geoip_path: "g", geosite_path: "s", cache_path: "c", clash_port: 1, clash_secret: "x" }).unwrap()
    }

    fn req(process: Option<&str>, domain: Option<&str>, ip: Option<&str>) -> Request {
        Request { process: process.map(str::to_string), domain: domain.map(str::to_string), ip: ip.map(|i| i.parse().unwrap()), port: 443, udp: false }
    }

    #[test]
    fn decisions_follow_the_generated_order() {
        let rules = vec![
            rule(RuleKind::DomainSuffix, "github.com", RouteAction::Proxy, Some(Via::Server("b".into())), None),
            rule(RuleKind::ProcessName, "steam.exe", RouteAction::Proxy, Some(Via::Group("g".into())), None),
            rule(RuleKind::DomainSuffix, "youtube.com", RouteAction::Direct, None, Some("chrome.exe")),
        ];
        let (cfg, trace) = gen(&rules, &Settings::default());
        let d = evaluate(&cfg, &trace, &req(Some("chrome.exe"), Some("api.github.com"), Some("140.82.112.5")), &Fake);
        assert_eq!(d.outbound, "srv-b");
        assert_eq!(trace.rules[d.decided_by.unwrap()], RuleSource::Rule(0));
        // Iranian names go direct before user rules (default order).
        let d = evaluate(&cfg, &trace, &req(None, Some("www.digikala.com"), None), &Fake);
        assert_eq!(d.outbound, DIRECT_TAG);
        assert_eq!(trace.rules[d.decided_by.unwrap()], RuleSource::IranDomains);
        // A .ir name not in the list still goes direct.
        let d = evaluate(&cfg, &trace, &req(None, Some("ganj.irandoc.ac.ir"), None), &Fake);
        assert_eq!(trace.rules[d.decided_by.unwrap()], RuleSource::IranSuffix);
        // Program rule into a group.
        let d = evaluate(&cfg, &trace, &req(Some("steam.exe"), Some("store.steampowered.com"), Some("23.1.2.3")), &Fake);
        assert_eq!(d.outbound, "grp-g");
        // Site-in-program rule only for that program.
        let d = evaluate(&cfg, &trace, &req(Some("firefox.exe"), Some("www.youtube.com"), Some("142.250.1.1")), &Fake);
        assert_eq!(d.outbound, PROXY_TAG);
        assert!(d.decided_by.is_none(), "falls through to final");
        let d = evaluate(&cfg, &trace, &req(Some("chrome.exe"), Some("www.youtube.com"), Some("142.250.1.1")), &Fake);
        assert_eq!(d.outbound, DIRECT_TAG);
    }

    #[test]
    fn address_rules_without_an_address_are_estimated() {
        let (cfg, trace) = gen(&[], &Settings::default());
        let d = evaluate(&cfg, &trace, &req(None, Some("example.com"), None), &Fake);
        assert!(d.estimated);
        assert!(d.steps.iter().any(|s| s.status == StepStatus::Depends));
        let d = evaluate(&cfg, &trace, &req(None, Some("example.com"), Some("185.37.55.10")), &Fake);
        assert!(!d.estimated);
        assert_eq!(d.outbound, DIRECT_TAG, "Iranian address");
        let d = evaluate(&cfg, &trace, &req(None, None, Some("192.168.1.5")), &Fake);
        assert_eq!(trace.rules[d.decided_by.unwrap()], RuleSource::Private);
    }

    #[test]
    fn gaming_and_before_iran_orders() {
        let mut s = Settings { mode: Mode::Gaming, games: vec!["cs2.exe".into()], ..Settings::default() };
        let rules = vec![rule(RuleKind::DomainSuffix, "digikala.com", RouteAction::Proxy, None, None)];
        let (cfg, trace) = gen(&rules, &s);
        let d = evaluate(&cfg, &trace, &req(Some("cs2.exe"), Some("x.com"), Some("1.1.1.1")), &Fake);
        assert_eq!(trace.rules[d.decided_by.unwrap()], RuleSource::Games);
        // After Iran (default) the Iranian list wins; before Iran the user rule does.
        let d = evaluate(&cfg, &trace, &req(None, Some("www.digikala.com"), Some("1.1.1.1")), &Fake);
        assert_eq!(d.outbound, DIRECT_TAG);
        s.rule_priority = crate::model::RulePriority::BeforeIran;
        let (cfg, trace) = gen(&rules, &s);
        let d = evaluate(&cfg, &trace, &req(None, Some("www.digikala.com"), Some("1.1.1.1")), &Fake);
        assert_eq!(d.outbound, PROXY_TAG);
    }

    #[test]
    fn removed_targets_fall_back_and_are_reported() {
        let rules = vec![rule(RuleKind::Domain, "a.com", RouteAction::Proxy, Some(Via::Server("gone".into())), None)];
        let (cfg, trace) = gen(&rules, &Settings::default());
        assert_eq!(trace.warnings.len(), 1);
        let d = evaluate(&cfg, &trace, &req(None, Some("a.com"), Some("1.1.1.1")), &Fake);
        assert_eq!(d.outbound, PROXY_TAG);
    }

    #[test]
    fn cidr_math() {
        let ip: IpAddr = "10.1.2.3".parse().unwrap();
        assert!(cidr_contains("10.0.0.0/8", &ip));
        assert!(!cidr_contains("10.1.3.0/24", &ip));
        assert!(cidr_contains("0.0.0.0/0", &ip));
        assert!(suffix_match("a.b.ir", "ir"));
        assert!(!suffix_match("abir", "ir"));
    }
}
