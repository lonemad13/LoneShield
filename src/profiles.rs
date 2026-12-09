//! LoneShield Profiles: named usage scenarios (General, Gaming, Development, Privacy, Custom), each
//! with its own server, mode, rules, DNS and connection behaviour.
//!
//! The active profile always mirrors the live configuration: every save copies the live values
//! into it (`sync_active`), so nothing a user changes is lost when they switch away. Activating a
//! profile copies its values into the live configuration, then reads them back to confirm they
//! were applied.

use crate::model::{
    new_id, now_ms, CustomRule, DnsProxyType, Mode, Persisted, ProfileKind, RouteAction, RuleKind, RulePriority, Settings,
    UsageProfile,
};
use serde::{Deserialize, Serialize};

/// Code hosts and package registries that refuse Iranian addresses. The Development profile pins
/// them to the proxy ahead of the Iranian lists, so a CDN edge inside Iran never sends them direct.
pub const DEV_HOSTS: [&str; 16] = [
    "github.com",
    "githubusercontent.com",
    "githubassets.com",
    "ghcr.io",
    "gitlab.com",
    "npmjs.org",
    "npmjs.com",
    "yarnpkg.com",
    "pypi.org",
    "pythonhosted.org",
    "crates.io",
    "docker.io",
    "docker.com",
    "go.dev",
    "golang.org",
    "maven.org",
];

pub fn description(kind: ProfileKind) -> &'static str {
    match kind {
        ProfileKind::General => "Everyday use: system-wide tunnel, Iranian sites direct, balanced DNS.",
        ProfileKind::Gaming => "Gaming sessions: your games bypass LoneShield; servers are judged by stability, jitter and loss.",
        ProfileKind::Development => "Code hosts and package registries (GitHub, npm, PyPI, Docker Hub…) always go through the proxy.",
        ProfileKind::Privacy => "Kill switch on, encrypted DNS through the proxy, IPv6 off, quieter core logs.",
        ProfileKind::Custom => "Your own configuration, without predefined choices.",
    }
}

/// Copies the live configuration into a profile (server, mode, rules, DNS, behaviour).
pub fn capture(d: &Persisted, p: &mut UsageProfile) {
    let s = &d.settings;
    p.server_id = d.active_profile_id.clone();
    p.mode = s.mode;
    p.games = s.games.clone();
    p.proxy_port = s.proxy_port;
    p.rules = d.rules.clone();
    p.rule_priority = s.rule_priority.clone();
    p.direct_dns = s.direct_dns.clone();
    p.proxy_dns = s.proxy_dns.clone();
    p.proxy_dns_type = s.proxy_dns_type.clone();
    p.ipv6 = s.ipv6;
    p.kill_switch = s.kill_switch;
    p.mtu = s.mtu;
    p.auto_switch_server = s.auto_switch_server;
    p.auto_reconnect = s.auto_reconnect;
    p.dns_private = s.dns_private;
    p.enabled_packs = Some(d.rule_packs.iter().filter(|x| x.enabled).map(|x| x.id.clone()).collect());
}

/// Turns the profile's rule packs on and the others off (profiles from before packs keep the
/// current state).
pub fn apply_packs(d: &mut Persisted, p: &UsageProfile) {
    if let Some(list) = &p.enabled_packs {
        for pack in d.rule_packs.iter_mut() {
            pack.enabled = list.contains(&pack.id);
        }
    }
}

/// The live settings with a profile's values in place; everything else (hotkeys, updates, the
/// sing-box path…) stays as it is.
pub fn settings_for(base: &Settings, p: &UsageProfile) -> Settings {
    Settings {
        mode: p.mode,
        games: p.games.clone(),
        proxy_port: p.proxy_port,
        rule_priority: p.rule_priority.clone(),
        direct_dns: p.direct_dns.clone(),
        proxy_dns: p.proxy_dns.clone(),
        proxy_dns_type: p.proxy_dns_type.clone(),
        ipv6: p.ipv6,
        kill_switch: p.kill_switch,
        mtu: p.mtu,
        auto_switch_server: p.auto_switch_server,
        auto_reconnect: p.auto_reconnect,
        dns_private: p.dns_private,
        ..base.clone()
    }
}

/// Writes the live configuration into the active profile. Called before every save.
pub fn sync_active(d: &mut Persisted) {
    let Some(id) = d.active_usage_profile.clone() else { return };
    let Some(i) = d.usage_profiles.iter().position(|p| p.id == id) else {
        d.active_usage_profile = None;
        return;
    };
    let mut p = d.usage_profiles[i].clone();
    capture(d, &mut p);
    d.usage_profiles[i] = p;
}

fn profile_from(d: &Persisted, kind: ProfileKind, name: &str) -> UsageProfile {
    let mut p = UsageProfile {
        id: new_id(),
        name: name.into(),
        description: description(kind).into(),
        kind,
        builtin: true,
        server_id: None,
        mode: Mode::Vpn,
        games: Vec::new(),
        proxy_port: 10808,
        rules: Vec::new(),
        rule_priority: RulePriority::AfterIran,
        direct_dns: String::new(),
        proxy_dns: String::new(),
        proxy_dns_type: DnsProxyType::Tls,
        ipv6: false,
        kill_switch: false,
        mtu: 9000,
        auto_switch_server: false,
        auto_reconnect: false,
        dns_private: false,
        enabled_packs: None,
        created_at: now_ms(),
        last_used: None,
    };
    capture(d, &mut p);
    apply_preset(&mut p);
    p
}

/// The predefined choices of a built-in kind, on top of the values the profile already has.
pub fn apply_preset(p: &mut UsageProfile) {
    let defaults = Settings::default();
    match p.kind {
        ProfileKind::General => {
            if p.mode == Mode::Gaming {
                p.mode = Mode::Vpn;
            }
        }
        ProfileKind::Gaming => {
            p.mode = Mode::Gaming;
            p.auto_reconnect = true;
        }
        ProfileKind::Development => {
            p.mode = Mode::Vpn;
            p.rule_priority = RulePriority::BeforeIran;
            for host in DEV_HOSTS {
                let exists = p.rules.iter().any(|r| r.program.is_none() && r.value.eq_ignore_ascii_case(host));
                if !exists {
                    p.rules.push(CustomRule {
                        id: new_id(),
                        kind: RuleKind::DomainSuffix,
                        value: host.to_string(),
                        action: RouteAction::Proxy,
                        enabled: true,
                        program: None,
                        via: None,
                    });
                }
            }
        }
        ProfileKind::Privacy => {
            p.mode = Mode::Vpn;
            p.kill_switch = true;
            p.dns_private = true;
            p.proxy_dns_type = DnsProxyType::Tls;
            if p.proxy_dns.trim().is_empty() {
                p.proxy_dns = defaults.proxy_dns.clone();
            }
            p.ipv6 = false;
        }
        ProfileKind::Custom => {}
    }
    if p.direct_dns.trim().is_empty() {
        p.direct_dns = defaults.direct_dns;
    }
    if p.proxy_dns.trim().is_empty() {
        p.proxy_dns = defaults.proxy_dns;
    }
}

/// First start with profiles: General takes the current configuration unchanged and becomes
/// active, so nothing the user had set changes. The others start from it with their presets.
pub fn seed(d: &mut Persisted) -> bool {
    if !d.usage_profiles.is_empty() {
        return false;
    }
    let mut general = profile_from(d, ProfileKind::General, "General");
    // General is exactly what the user has now, preset or not.
    capture(d, &mut general);
    general.last_used = Some(now_ms());
    let gaming = profile_from(d, ProfileKind::Gaming, "Gaming");
    let dev = profile_from(d, ProfileKind::Development, "Development");
    let privacy = profile_from(d, ProfileKind::Privacy, "Privacy");
    let mut custom = profile_from(d, ProfileKind::Custom, "Custom");
    custom.builtin = true;
    d.active_usage_profile = Some(general.id.clone());
    d.default_usage_profile = Some(general.id.clone());
    d.usage_profiles = vec![general, gaming, dev, privacy, custom];
    true
}

/// Things that differ between a profile and the live configuration after it was applied.
pub fn verify_applied(d: &Persisted, p: &UsageProfile) -> Vec<String> {
    let s = &d.settings;
    let mut out = Vec::new();
    if p.server_id.is_some() && d.active_profile_id != p.server_id {
        out.push("server".to_string());
    }
    let checks: [(&str, bool); 10] = [
        ("mode", s.mode == p.mode),
        ("games", s.games == p.games),
        ("proxy port", s.proxy_port == p.proxy_port),
        ("rules", d.rules == p.rules),
        ("rule order", s.rule_priority == p.rule_priority),
        ("direct DNS", s.direct_dns == p.direct_dns),
        ("proxy DNS", s.proxy_dns == p.proxy_dns && s.proxy_dns_type == p.proxy_dns_type),
        ("kill switch", s.kill_switch == p.kill_switch),
        ("MTU", s.mtu == p.mtu),
        ("IPv6", s.ipv6 == p.ipv6),
    ];
    for (name, ok) in checks {
        if !ok {
            out.push(name.to_string());
        }
    }
    if let Some(list) = &p.enabled_packs {
        if d.rule_packs.iter().any(|x| x.enabled != list.contains(&x.id)) {
            out.push("rule packs".to_string());
        }
    }
    out
}

/// A profile file for sharing. Server credentials are never included: only the server's name,
/// so the importing LoneShield can match one of its own servers.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileFile {
    pub loneshield_profile: u32,
    pub profile: UsageProfile,
    #[serde(default)]
    pub server_name: Option<String>,
}

pub fn export(d: &Persisted, id: &str) -> Result<String, String> {
    let mut p = d.usage_profiles.iter().find(|p| p.id == id).cloned().ok_or("Profile not found")?;
    let server_name = p
        .server_id
        .as_ref()
        .and_then(|sid| d.profiles.iter().find(|s| &s.id == sid))
        .map(|s| s.name.clone());
    p.server_id = None;
    p.last_used = None;
    serde_json::to_string_pretty(&ProfileFile { loneshield_profile: 1, profile: p, server_name }).map_err(|e| e.to_string())
}

/// Parses a profile file. It gets a new id, is never built-in, and uses the server with the same
/// name if this LoneShield has one. Rules and DNS are validated like the user's own.
pub fn import(d: &Persisted, text: &str) -> Result<(UsageProfile, Option<String>), String> {
    let file: ProfileFile = serde_json::from_str(text.trim()).map_err(|_| "This is not a LoneShield profile file".to_string())?;
    if file.loneshield_profile != 1 {
        return Err("This profile file is from a newer LoneShield".into());
    }
    let mut p = file.profile;
    p.id = new_id();
    p.builtin = false;
    p.created_at = now_ms();
    p.last_used = None;
    p.name = p.name.trim().chars().take(60).collect();
    if p.name.is_empty() {
        p.name = "Imported profile".into();
    }
    p.rules = p
        .rules
        .into_iter()
        .map(|mut r| {
            r.id = String::new();
            crate::routing::normalize_rule(r)
        })
        .collect::<Result<_, _>>()?;
    crate::singbox_config::validate_settings(&settings_for(&d.settings, &p))?;
    let mut note = None;
    p.server_id = match &file.server_name {
        Some(name) => match d.profiles.iter().find(|s| &s.name == name) {
            Some(s) => Some(s.id.clone()),
            None => {
                note = Some(format!("No server named \"{name}\" here; the profile keeps the server you choose"));
                None
            }
        },
        None => None,
    };
    if d.usage_profiles.iter().any(|x| x.name == p.name) {
        p.name = format!("{} (imported)", p.name);
    }
    Ok((p, note))
}

pub fn unique_name(d: &Persisted, base: &str) -> String {
    if !d.usage_profiles.iter().any(|p| p.name == base) {
        return base.to_string();
    }
    (2..).map(|n| format!("{base} {n}")).find(|n| !d.usage_profiles.iter().any(|p| &p.name == n)).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> Persisted {
        let mut d = Persisted::default();
        d.settings.direct_dns = "8.8.4.4".into();
        d.rules.push(CustomRule {
            id: "a".into(),
            kind: RuleKind::DomainSuffix,
            value: "aparat.com".into(),
            action: RouteAction::Direct,
            enabled: true,
            program: None,
            via: None,
        });
        d
    }

    #[test]
    fn seed_keeps_the_current_configuration_in_general() {
        let mut d = state();
        assert!(seed(&mut d));
        assert_eq!(d.usage_profiles.len(), 5);
        let general = &d.usage_profiles[0];
        assert_eq!(d.active_usage_profile.as_deref(), Some(general.id.as_str()));
        assert_eq!(general.direct_dns, "8.8.4.4");
        assert_eq!(general.rules, d.rules);
        assert!(verify_applied(&d, general).is_empty());
        assert!(!seed(&mut d), "seeding twice must not replace profiles");
    }

    #[test]
    fn presets_differ_where_they_should() {
        let mut d = state();
        seed(&mut d);
        let by = |k: ProfileKind| d.usage_profiles.iter().find(|p| p.kind == k).unwrap().clone();
        assert_eq!(by(ProfileKind::Gaming).mode, Mode::Gaming);
        assert!(by(ProfileKind::Privacy).kill_switch);
        let dev = by(ProfileKind::Development);
        assert_eq!(dev.rule_priority, RulePriority::BeforeIran);
        assert!(dev.rules.iter().any(|r| r.value == "github.com" && r.action == RouteAction::Proxy));
        // The user's own rule is kept in every preset.
        assert!(dev.rules.iter().any(|r| r.value == "aparat.com"));
    }

    #[test]
    fn sync_writes_live_changes_into_the_active_profile_only() {
        let mut d = state();
        seed(&mut d);
        let other = d.usage_profiles[1].clone();
        d.settings.proxy_dns = "9.9.9.9".into();
        sync_active(&mut d);
        assert_eq!(d.usage_profiles[0].proxy_dns, "9.9.9.9");
        assert_eq!(d.usage_profiles[1], other, "another profile must not change");
    }

    #[test]
    fn export_has_no_server_credentials_and_import_validates() {
        let mut d = state();
        seed(&mut d);
        let id = d.usage_profiles[2].id.clone();
        let text = export(&d, &id).unwrap();
        assert!(!text.contains("serverId\": \""), "server id must not be exported");
        let (p, _) = import(&d, &text).unwrap();
        assert_ne!(p.id, id);
        assert!(!p.builtin);
        let bad = text.replace("8.8.4.4", "not-an-ip");
        assert!(import(&d, &bad).is_err());
    }
}
