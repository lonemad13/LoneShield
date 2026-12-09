//! Custom routing rules: validation, normalisation and JSON import/export.

use crate::model::{new_id, validate_host, CustomRule, RuleKind};
use serde::{Deserialize, Serialize};
use std::net::IpAddr;

#[derive(Serialize, Deserialize)]
struct RuleFile {
    version: u32,
    rules: Vec<CustomRule>,
}

pub fn normalize_rule(mut r: CustomRule) -> Result<CustomRule, String> {
    let value = r.value.trim().to_string();
    if value.is_empty() {
        return Err("Rule value is required".into());
    }
    r.value = match r.kind {
        RuleKind::Domain => {
            let v = value.to_lowercase();
            validate_host(&v)?;
            if v.parse::<IpAddr>().is_ok() {
                return Err("Use the IP address rule type for IP addresses".into());
            }
            v
        }
        RuleKind::DomainSuffix => {
            let v = value.trim_start_matches('.').to_lowercase();
            validate_host(&v)?;
            if v.parse::<IpAddr>().is_ok() {
                return Err("Domain suffix cannot be an IP address".into());
            }
            v
        }
        RuleKind::Ip => {
            let ip: IpAddr = value.parse().map_err(|_| "Not a valid IP address".to_string())?;
            ip.to_string()
        }
        RuleKind::ProcessName => {
            let v = value.trim().to_string();
            if v.len() > 255 || v.contains(['\\', '/', ':', '*']) || !v.to_ascii_lowercase().ends_with(".exe") {
                return Err("Enter a program file name such as chrome.exe".into());
            }
            v.to_ascii_lowercase()
        }
        RuleKind::Cidr => {
            let (addr, prefix) = value.split_once('/').ok_or("CIDR must look like 10.0.0.0/8")?;
            let ip: IpAddr = addr.trim().parse().map_err(|_| "Not a valid network address".to_string())?;
            let prefix: u8 = prefix.trim().parse().map_err(|_| "Prefix length is not a number".to_string())?;
            let max = if ip.is_ipv4() { 32 } else { 128 };
            if prefix > max {
                return Err(format!("Prefix length must be 0-{max}"));
            }
            format!("{ip}/{prefix}")
        }
    };
    if let Some(p) = r.program.take().filter(|p| !p.trim().is_empty()) {
        r.program = Some(crate::model::program_name(&p)?);
    }
    if r.id.is_empty() {
        r.id = new_id();
    }
    Ok(r)
}

pub fn export_rules(rules: &[CustomRule]) -> Result<String, String> {
    let file = RuleFile { version: 1, rules: rules.to_vec() };
    serde_json::to_string_pretty(&file).map_err(|e| e.to_string())
}

/// Accepts `{ "version": 1, "rules": [...] }` or a bare array of rules. Every rule is validated;
/// the first invalid rule aborts the import so the user never gets a partial, silent result.
pub fn import_rules(text: &str) -> Result<Vec<CustomRule>, String> {
    let value: serde_json::Value = serde_json::from_str(text).map_err(|_| "Invalid JSON document".to_string())?;
    let raw: Vec<CustomRule> = if value.is_array() {
        serde_json::from_value(value).map_err(|e| format!("Invalid rule list: {e}"))?
    } else {
        let f: RuleFile = serde_json::from_value(value).map_err(|e| format!("Invalid rule file: {e}"))?;
        if f.version != 1 {
            return Err(format!("Unsupported rule file version {}", f.version));
        }
        f.rules
    };
    let mut out = Vec::with_capacity(raw.len());
    for (i, r) in raw.into_iter().enumerate() {
        let n = normalize_rule(r).map_err(|e| format!("Rule {}: {e}", i + 1))?;
        out.push(CustomRule { id: new_id(), ..n });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::RouteAction;

    fn r(kind: RuleKind, value: &str) -> CustomRule {
        CustomRule { id: String::new(), kind, value: value.into(), action: RouteAction::Direct, enabled: true, program: None, via: None }
    }

    #[test]
    fn normalises_each_kind() {
        assert_eq!(normalize_rule(r(RuleKind::Domain, " Example.COM ")).unwrap().value, "example.com");
        assert_eq!(normalize_rule(r(RuleKind::DomainSuffix, ".corp.test")).unwrap().value, "corp.test");
        assert_eq!(normalize_rule(r(RuleKind::Cidr, "10.1.2.3/8")).unwrap().value, "10.1.2.3/8");
        assert!(normalize_rule(r(RuleKind::Cidr, "10.0.0.0/33")).is_err());
        assert!(normalize_rule(r(RuleKind::Domain, "8.8.8.8")).is_err());
        assert!(normalize_rule(r(RuleKind::Ip, "not-ip")).is_err());
    }

    #[test]
    fn import_export_round_trip() {
        let rules = vec![normalize_rule(r(RuleKind::Domain, "a.example")).unwrap()];
        let text = export_rules(&rules).unwrap();
        let back = import_rules(&text).unwrap();
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].value, "a.example");
        assert!(import_rules("[{\"kind\":\"domain\",\"value\":\"\",\"action\":\"DIRECT\"}]").is_err());
    }
}
