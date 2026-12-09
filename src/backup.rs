//! Encrypted backups (`.loneshieldbackup`).
//!
//! Layout: `RXBACKUP` · u32 header length (LE) · header JSON · ciphertext.
//! The header holds only what is safe to read without the password: format and LoneShield version,
//! creation time, the categories inside, and the KDF and cipher parameters. The configuration is
//! encrypted with XChaCha20-Poly1305 under a key derived from the password with Argon2id (unique
//! random salt and nonce per file); the header is authenticated as associated data, so changing
//! either part makes decryption fail before anything is restored. The password is never stored.

use crate::model::{now_ms, Persisted, Settings};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::Engine as _;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use zeroize::Zeroizing;

pub const MAGIC: &[u8; 8] = b"RXBACKUP";
pub const FORMAT: u32 = 1;
pub const EXTENSION: &str = "loneshieldbackup";
const KDF_M_KIB: u32 = 64 * 1024;
const KDF_T: u32 = 3;
const KDF_P: u32 = 1;
const MAX_FILE: usize = 64 * 1024 * 1024;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Servers,
    Subscriptions,
    Rules,
    Profiles,
    Groups,
    Dns,
    Apps,
    Packs,
    Preferences,
    Shortcuts,
}

impl Category {
    pub const ALL: [Category; 10] = [Category::Servers, Category::Subscriptions, Category::Rules, Category::Profiles, Category::Groups, Category::Dns, Category::Apps, Category::Packs, Category::Preferences, Category::Shortcuts];

    pub fn label(self) -> &'static str {
        match self {
            Category::Servers => "Servers and their credentials",
            Category::Subscriptions => "Subscriptions",
            Category::Rules => "Routing rules",
            Category::Profiles => "Profiles",
            Category::Groups => "Server groups",
            Category::Dns => "DNS settings",
            Category::Apps => "Games and per-app limits",
            Category::Packs => "Rule packs and sources",
            Category::Preferences => "Preferences",
            Category::Shortcuts => "Shortcuts, quick actions and notifications",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Category::Servers => "servers",
            Category::Subscriptions => "subscriptions",
            Category::Rules => "rules",
            Category::Profiles => "profiles",
            Category::Groups => "groups",
            Category::Dns => "dns",
            Category::Apps => "apps",
            Category::Packs => "packs",
            Category::Preferences => "preferences",
            Category::Shortcuts => "shortcuts",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Kdf {
    pub alg: String,
    pub m_kib: u32,
    pub t: u32,
    pub p: u32,
    pub salt: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Header {
    pub format: u32,
    pub app_version: String,
    pub created: u64,
    pub categories: Vec<Category>,
    pub kdf: Kdf,
    pub cipher: String,
    pub nonce: String,
    /// "manual" | "automatic" | "before-change"
    #[serde(default)]
    pub kind: String,
}

fn b64(b: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(b)
}

fn unb64(s: &str) -> Result<Vec<u8>, String> {
    base64::engine::general_purpose::STANDARD.decode(s).map_err(|_| "The backup header is damaged".to_string())
}

/// Derives the 32-byte key. Takes about a second on purpose.
pub fn derive_key(password: &str, salt: &[u8], m_kib: u32, t: u32, p: u32) -> Result<Zeroizing<[u8; 32]>, String> {
    if !(8 * 1024..=1024 * 1024).contains(&m_kib) || !(1..=10).contains(&t) || !(1..=8).contains(&p) {
        return Err("The backup asks for key settings LoneShield does not accept".into());
    }
    let params = Params::new(m_kib, t, p, Some(32)).map_err(|e| e.to_string())?;
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params).hash_password_into(password.as_bytes(), salt, key.as_mut()).map_err(|e| e.to_string())?;
    Ok(key)
}

pub fn new_salt() -> [u8; 16] {
    rand::random()
}

pub fn check_password(p: &str) -> Result<(), String> {
    if p.chars().count() < 8 {
        return Err("Use a password of at least 8 characters".into());
    }
    Ok(())
}

/// The selected parts of the configuration. Machine-specific settings (the sing-box path,
/// start with Windows, the automatic backup key) are never included.
pub fn collect(d: &Persisted, cats: &[Category]) -> Value {
    let s = &d.settings;
    let mut data = serde_json::Map::new();
    for c in cats {
        let v = match c {
            Category::Servers => json!({ "profiles": d.profiles, "active": d.active_profile_id, "recent": d.recent_servers }),
            Category::Subscriptions => json!(d.subscriptions),
            Category::Rules => json!(d.rules),
            Category::Profiles => json!({ "list": d.usage_profiles, "active": d.active_usage_profile, "default": d.default_usage_profile }),
            Category::Groups => json!(d.server_groups),
            Category::Dns => json!({ "directDns": s.direct_dns, "proxyDns": s.proxy_dns, "proxyDnsType": s.proxy_dns_type, "ipv6": s.ipv6, "rulePriority": s.rule_priority }),
            Category::Apps => json!({ "games": s.games, "bandwidthLimits": s.bandwidth_limits }),
            Category::Packs => json!({ "packs": d.rule_packs, "sources": d.pack_sources }),
            Category::Preferences => json!({
                "interfaceMode": s.interface_mode, "mode": s.mode, "killSwitch": s.kill_switch, "logLevel": s.log_level, "mtu": s.mtu, "proxyPort": s.proxy_port,
                "autoUpdate": s.auto_update, "autoUpdateDatasets": s.auto_update_datasets, "geoipUrl": s.geoip_url, "geositeUrl": s.geosite_url,
                "language": s.language, "maskDestinations": s.mask_destinations, "autoSwitchServer": s.auto_switch_server, "autoReconnect": s.auto_reconnect,
                "analytics": s.analytics
            }),
            Category::Shortcuts => json!({ "hotkeys": s.hotkeys, "quickActions": s.quick_actions, "notifications": s.notifications }),
        };
        data.insert(c.key().to_string(), v);
    }
    json!({ "format": FORMAT, "data": data })
}

/// Encrypts a backup with a key derived from `password`.
pub fn create(d: &Persisted, cats: &[Category], password: &str, kind: &str) -> Result<Vec<u8>, String> {
    check_password(password)?;
    let salt = new_salt();
    let key = derive_key(password, &salt, KDF_M_KIB, KDF_T, KDF_P)?;
    seal(d, cats, &key, &salt, kind)
}

/// Encrypts with an already derived key and its salt (automatic backups).
pub fn seal(d: &Persisted, cats: &[Category], key: &[u8; 32], salt: &[u8], kind: &str) -> Result<Vec<u8>, String> {
    if cats.is_empty() {
        return Err("Choose at least one thing to back up".into());
    }
    let nonce: [u8; 24] = rand::random();
    let header = Header {
        format: FORMAT,
        app_version: env!("CARGO_PKG_VERSION").into(),
        created: now_ms(),
        categories: cats.to_vec(),
        kdf: Kdf { alg: "argon2id".into(), m_kib: KDF_M_KIB, t: KDF_T, p: KDF_P, salt: b64(salt) },
        cipher: "xchacha20poly1305".into(),
        nonce: b64(&nonce),
        kind: kind.into(),
    };
    let header_bytes = serde_json::to_vec(&header).map_err(|e| e.to_string())?;
    let plain = Zeroizing::new(serde_json::to_vec(&collect(d, cats)).map_err(|e| e.to_string())?);
    let mut aad = MAGIC.to_vec();
    aad.extend_from_slice(&header_bytes);
    let cipher = XChaCha20Poly1305::new(key.into());
    let sealed = cipher.encrypt(XNonce::from_slice(&nonce), Payload { msg: &plain, aad: &aad }).map_err(|_| "Encryption failed".to_string())?;
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&(header_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&header_bytes);
    out.extend_from_slice(&sealed);
    Ok(out)
}

/// Reads the header only (no password needed).
pub fn read_header(bytes: &[u8]) -> Result<(Header, usize), String> {
    if bytes.len() > MAX_FILE {
        return Err("The file is too large to be a LoneShield backup".into());
    }
    if bytes.len() < 12 || &bytes[..8] != MAGIC {
        return Err("This is not a LoneShield backup".into());
    }
    let len = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
    if len > 64 * 1024 || bytes.len() < 12 + len + 16 {
        return Err("The backup is damaged".into());
    }
    let header: Header = serde_json::from_slice(&bytes[12..12 + len]).map_err(|_| "The backup header is damaged".to_string())?;
    if header.format > FORMAT {
        return Err(format!("This backup was made by a newer LoneShield ({}); update LoneShield to restore it", header.app_version));
    }
    if header.kdf.alg != "argon2id" || header.cipher != "xchacha20poly1305" {
        return Err("The backup uses encryption this LoneShield does not support".into());
    }
    Ok((header, 12 + len))
}

/// Verifies and decrypts. A wrong password and a changed file both fail here, before anything
/// is restored.
pub fn open(bytes: &[u8], password: &str) -> Result<(Header, Value), String> {
    let (header, _) = read_header(bytes)?;
    let salt = unb64(&header.kdf.salt)?;
    let key = derive_key(password, &salt, header.kdf.m_kib, header.kdf.t, header.kdf.p)?;
    open_with_key(bytes, &key)
}

pub fn open_with_key(bytes: &[u8], key: &[u8; 32]) -> Result<(Header, Value), String> {
    let (header, at) = read_header(bytes)?;
    let nonce = unb64(&header.nonce)?;
    if nonce.len() != 24 {
        return Err("The backup header is damaged".into());
    }
    let aad = &bytes[..at];
    let mut full_aad = MAGIC.to_vec();
    full_aad.extend_from_slice(&aad[12..]);
    let plain = Zeroizing::new(
        XChaCha20Poly1305::new(key.into())
            .decrypt(XNonce::from_slice(&nonce), Payload { msg: &bytes[at..], aad: &full_aad })
            .map_err(|_| "The password is wrong, or the backup was changed or damaged".to_string())?,
    );
    let v: Value = serde_json::from_slice(&plain).map_err(|_| "The backup content is damaged".to_string())?;
    Ok((header, v))
}

/// How a restore treats things that exist on both sides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Keep what is here; add what is new from the backup.
    Merge,
    /// Selected categories become exactly what the backup has.
    Replace,
}

#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub result: Persisted,
    /// What will change, per category, in words.
    pub changes: Vec<String>,
    /// Things that exist on both sides, and how they are handled.
    pub conflicts: Vec<String>,
    /// What could not be restored and why.
    pub skipped: Vec<String>,
    /// Machine-specific settings that are not migrated.
    pub notes: Vec<String>,
}

fn take<T: serde::de::DeserializeOwned>(v: &Value, what: &str, skipped: &mut Vec<String>) -> Option<T> {
    match serde_json::from_value(v.clone()) {
        Ok(x) => Some(x),
        Err(e) => {
            skipped.push(format!("{what}: not readable ({e})"));
            None
        }
    }
}

/// Builds the configuration a restore would produce, validating everything, without changing
/// the current one. `cats` limits what is restored to what the user picked.
pub fn plan(current: &Persisted, payload: &Value, cats: &[Category], mode: Mode) -> Plan {
    let mut p = Plan { result: current.clone(), ..Default::default() };
    let data = &payload["data"];
    let has = |c: Category| cats.contains(&c) && !data[c.key()].is_null();
    let r = &mut p.result;

    if has(Category::Servers) {
        let v = &data["servers"];
        if let Some(list) = take::<Vec<crate::model::Profile>>(&v["profiles"], "Servers", &mut p.skipped) {
            let (valid, bad): (Vec<_>, Vec<_>) = list.into_iter().partition(|s| s.validate().is_ok());
            for b in &bad {
                p.skipped.push(format!("Server \"{}\": its settings are not valid", b.name));
            }
            match mode {
                Mode::Replace => {
                    p.changes.push(format!("Servers: {} (replacing {})", valid.len(), r.profiles.len()));
                    r.profiles = valid;
                    r.active_profile_id = v["active"].as_str().map(str::to_string).filter(|id| r.profiles.iter().any(|s| &s.id == id));
                }
                Mode::Merge => {
                    let mut added = 0;
                    for s in valid {
                        if r.profiles.iter().any(|x| x.id == s.id) {
                            p.conflicts.push(format!("Server \"{}\" is already here; yours is kept", s.name));
                        } else {
                            r.profiles.push(s);
                            added += 1;
                        }
                    }
                    p.changes.push(format!("Servers: {added} added"));
                }
            }
        }
    }
    if has(Category::Subscriptions) {
        if let Some(list) = take::<Vec<crate::model::Subscription>>(&data["subscriptions"], "Subscriptions", &mut p.skipped) {
            match mode {
                Mode::Replace => {
                    p.changes.push(format!("Subscriptions: {}", list.len()));
                    r.subscriptions = list;
                }
                Mode::Merge => {
                    let before = r.subscriptions.len();
                    for s in list {
                        if r.subscriptions.iter().any(|x| x.id == s.id || x.url == s.url) {
                            p.conflicts.push(format!("Subscription \"{}\" is already here; yours is kept", s.name));
                        } else {
                            r.subscriptions.push(s);
                        }
                    }
                    p.changes.push(format!("Subscriptions: {} added", r.subscriptions.len() - before));
                }
            }
        }
    }
    if has(Category::Rules) {
        if let Some(list) = take::<Vec<crate::model::CustomRule>>(&data["rules"], "Rules", &mut p.skipped) {
            let mut ok = Vec::new();
            for (n, rule) in list.into_iter().enumerate() {
                match crate::routing::normalize_rule(rule) {
                    Ok(x) => ok.push(x),
                    Err(e) => p.skipped.push(format!("Rule {}: {e}", n + 1)),
                }
            }
            match mode {
                Mode::Replace => {
                    p.changes.push(format!("Rules: {} (replacing {})", ok.len(), r.rules.len()));
                    r.rules = ok;
                }
                Mode::Merge => {
                    let mut added = 0;
                    for x in ok {
                        if !r.rules.iter().any(|y| y.kind == x.kind && y.value == x.value && y.program == x.program) {
                            r.rules.push(x);
                            added += 1;
                        } else {
                            p.conflicts.push(format!("A rule for {} is already here; yours is kept", x.value));
                        }
                    }
                    p.changes.push(format!("Rules: {added} added"));
                }
            }
        }
    }
    if has(Category::Groups) {
        if let Some(list) = take::<Vec<crate::model::ServerGroup>>(&data["groups"], "Server groups", &mut p.skipped) {
            match mode {
                Mode::Replace => {
                    p.changes.push(format!("Server groups: {}", list.len()));
                    r.server_groups = list;
                }
                Mode::Merge => {
                    for g in list {
                        if r.server_groups.iter().any(|x| x.id == g.id) {
                            p.conflicts.push(format!("Group \"{}\" is already here; yours is kept", g.name));
                        } else {
                            r.server_groups.push(g);
                        }
                    }
                }
            }
        }
    }
    if has(Category::Packs) {
        let v = &data["packs"];
        if let Some(list) = take::<Vec<crate::model::RulePack>>(&v["packs"], "Rule packs", &mut p.skipped) {
            for pack in list {
                // Every pack is validated like an import.
                match crate::packs::export(&pack).and_then(|t| crate::packs::parse(&t)) {
                    Ok(_) => {
                        let exists = r.rule_packs.iter().position(|x| x.id == pack.id);
                        match (exists, mode) {
                            (Some(i), Mode::Replace) => r.rule_packs[i] = pack,
                            (Some(_), Mode::Merge) => p.conflicts.push(format!("Rule pack \"{}\" is already installed; yours is kept", pack.name)),
                            (None, _) => r.rule_packs.push(pack),
                        }
                    }
                    Err(e) => p.skipped.push(format!("Rule pack \"{}\": {e}", pack.name)),
                }
            }
            p.changes.push(format!("Rule packs: {} installed after restore", r.rule_packs.len()));
        }
        if let Some(list) = take::<Vec<crate::model::PackSource>>(&v["sources"], "Rule pack sources", &mut p.skipped) {
            for s in list {
                if crate::packs::validate_source_url(&s.url).is_ok() && !r.pack_sources.iter().any(|x| x.url == s.url) {
                    r.pack_sources.push(s);
                }
            }
        }
    }
    let mut settings: Settings = r.settings.clone();
    if has(Category::Dns) {
        let v = &data["dns"];
        let mut s2 = settings.clone();
        if let Some(x) = v["directDns"].as_str() {
            s2.direct_dns = x.into();
        }
        if let Some(x) = v["proxyDns"].as_str() {
            s2.proxy_dns = x.into();
        }
        if let Some(x) = take(&v["proxyDnsType"], "DNS transport", &mut p.skipped) {
            s2.proxy_dns_type = x;
        }
        if let Some(x) = v["ipv6"].as_bool() {
            s2.ipv6 = x;
        }
        if let Some(x) = take(&v["rulePriority"], "Rule order", &mut p.skipped) {
            s2.rule_priority = x;
        }
        match crate::singbox_config::validate_settings(&s2) {
            Ok(()) => {
                settings = s2;
                p.changes.push("DNS settings".into());
            }
            Err(e) => p.skipped.push(format!("DNS settings: {e}")),
        }
    }
    if has(Category::Apps) {
        let v = &data["apps"];
        if let Some(games) = take::<Vec<String>>(&v["games"], "Games", &mut p.skipped) {
            settings.games = games.into_iter().filter_map(|g| crate::model::program_name(&g).ok()).collect();
        }
        if let Some(l) = take(&v["bandwidthLimits"], "Upload limits", &mut p.skipped) {
            settings.bandwidth_limits = l;
        }
        p.changes.push("Games and per-app limits".into());
    }
    if has(Category::Preferences) {
        let v = &data["preferences"];
        let mut s2 = settings.clone();
        macro_rules! field {
            ($k:literal, $f:ident) => {
                if !v[$k].is_null() {
                    if let Some(x) = take(&v[$k], $k, &mut p.skipped) {
                        s2.$f = x;
                    }
                }
            };
        }
        field!("mode", mode);
        field!("interfaceMode", interface_mode);
        field!("killSwitch", kill_switch);
        field!("logLevel", log_level);
        field!("mtu", mtu);
        field!("proxyPort", proxy_port);
        field!("autoUpdate", auto_update);
        field!("autoUpdateDatasets", auto_update_datasets);
        field!("geoipUrl", geoip_url);
        field!("geositeUrl", geosite_url);
        field!("language", language);
        field!("maskDestinations", mask_destinations);
        field!("autoSwitchServer", auto_switch_server);
        field!("autoReconnect", auto_reconnect);
        field!("analytics", analytics);
        match crate::singbox_config::validate_settings(&s2) {
            Ok(()) => {
                settings = s2;
                p.changes.push("Preferences".into());
            }
            Err(e) => p.skipped.push(format!("Preferences: {e}")),
        }
    }
    if has(Category::Shortcuts) {
        let v = &data["shortcuts"];
        if let Some(x) = take(&v["hotkeys"], "Shortcuts", &mut p.skipped) {
            settings.hotkeys = x;
        }
        if let Some(x) = take(&v["quickActions"], "Quick actions", &mut p.skipped) {
            settings.quick_actions = x;
        }
        if let Some(x) = take(&v["notifications"], "Notifications", &mut p.skipped) {
            settings.notifications = x;
        }
        p.changes.push("Shortcuts, quick actions and notifications".into());
    }
    r.settings = settings;
    if has(Category::Profiles) {
        let v = &data["profiles"];
        if let Some(list) = take::<Vec<crate::model::UsageProfile>>(&v["list"], "Profiles", &mut p.skipped) {
            match mode {
                Mode::Replace => {
                    p.changes.push(format!("Profiles: {}", list.len()));
                    r.usage_profiles = list;
                    r.active_usage_profile = v["active"].as_str().map(str::to_string).filter(|id| r.usage_profiles.iter().any(|x| &x.id == id));
                    r.default_usage_profile = v["default"].as_str().map(str::to_string).filter(|id| r.usage_profiles.iter().any(|x| &x.id == id));
                }
                Mode::Merge => {
                    for u in list {
                        if r.usage_profiles.iter().any(|x| x.id == u.id || x.name == u.name) {
                            p.conflicts.push(format!("Profile \"{}\" is already here; yours is kept", u.name));
                        } else {
                            r.usage_profiles.push(u);
                        }
                    }
                }
            }
        }
    }
    // References that point nowhere after the restore are cleared, not left dangling.
    if let Some(a) = r.active_profile_id.clone() {
        if !r.profiles.iter().any(|s| s.id == a) {
            r.active_profile_id = r.profiles.first().map(|s| s.id.clone());
        }
    }
    let known: Vec<String> = r.profiles.iter().map(|s| s.id.clone()).collect();
    for g in r.server_groups.iter_mut() {
        let before = g.members.len();
        g.members.retain(|m| known.contains(m));
        if g.members.len() < before {
            p.notes.push(format!("Group \"{}\": {} member(s) not restored because their servers are not here", g.name, before - g.members.len()));
        }
    }
    p.notes.push("Not migrated (specific to each computer): the sing-box path, start with Windows and the automatic backup password.".into());
    p.notes.push("Saved credentials are protected again with this computer's Windows account when the restore is saved.".into());
    if r.settings.bandwidth_limits.iter().any(|l| l.enabled) {
        p.notes.push("Upload limits are applied again on this computer after the restore.".into());
    }
    p
}

/// Categories found in a decrypted payload, with a short count, for the preview.
pub fn summary(payload: &Value) -> Vec<(Category, String)> {
    let data = &payload["data"];
    Category::ALL
        .iter()
        .filter(|c| !data[c.key()].is_null())
        .map(|c| {
            let v = &data[c.key()];
            let n = match c {
                Category::Servers => format!("{} servers", v["profiles"].as_array().map(|a| a.len()).unwrap_or(0)),
                Category::Profiles => format!("{} profiles", v["list"].as_array().map(|a| a.len()).unwrap_or(0)),
                Category::Packs => format!("{} packs", v["packs"].as_array().map(|a| a.len()).unwrap_or(0)),
                _ => v.as_array().map(|a| format!("{} items", a.len())).unwrap_or_else(|| "included".into()),
            };
            (*c, n)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> Persisted {
        let mut d = Persisted::default();
        let mut s = crate::parse::parse_link("trojan://secretpass@uk.example.net:443?sni=uk.example.net#UK").unwrap();
        s.id = "s1".into();
        d.active_profile_id = Some("s1".into());
        d.profiles.push(s);
        d.settings.proxy_dns = "9.9.9.9".into();
        d
    }

    // Faster key settings are not allowed; the tests use the real ones.
    #[test]
    fn round_trip_and_tamper_detection() {
        let d = state();
        let file = create(&d, &Category::ALL, "correct horse", "manual").unwrap();
        assert!(!String::from_utf8_lossy(&file).contains("secretpass"), "credentials are encrypted");
        assert!(!String::from_utf8_lossy(&file).contains("uk.example.net"), "server addresses are encrypted");
        let (h, payload) = open(&file, "correct horse").unwrap();
        assert_eq!(h.categories.len(), 10);
        assert!(open(&file, "wrong password").is_err());
        // Changing the header (even the category list) breaks authentication.
        let mut bad = file.clone();
        let pos = bad.windows(7).position(|w| w == b"servers").unwrap();
        bad[pos] = b'S';
        assert!(open(&bad, "correct horse").is_err());
        let mut bad = file.clone();
        let last = bad.len() - 1;
        bad[last] ^= 1;
        assert!(open(&bad, "correct horse").is_err());
        // Restore into an empty LoneShield.
        let plan = plan(&Persisted::default(), &payload, &Category::ALL, Mode::Replace);
        assert_eq!(plan.result.profiles.len(), 1);
        assert_eq!(plan.result.active_profile_id.as_deref(), Some("s1"));
        assert_eq!(plan.result.settings.proxy_dns, "9.9.9.9");
        assert!(plan.skipped.is_empty(), "{:?}", plan.skipped);
        // Two backups of the same data differ (fresh salt and nonce).
        assert_ne!(create(&d, &[Category::Rules], "correct horse", "manual").unwrap()[12..], create(&d, &[Category::Rules], "correct horse", "manual").unwrap()[12..]);
    }

    #[test]
    fn merge_keeps_what_is_here_and_reports_it() {
        let d = state();
        let (_, payload) = open(&create(&d, &[Category::Servers], "correct horse", "manual").unwrap(), "correct horse").unwrap();
        let p = plan(&d, &payload, &[Category::Servers], Mode::Merge);
        assert_eq!(p.result.profiles.len(), 1);
        assert_eq!(p.conflicts.len(), 1);
        // A category not chosen is not touched.
        let p = plan(&Persisted::default(), &payload, &[Category::Rules], Mode::Replace);
        assert!(p.result.profiles.is_empty());
        assert!(check_password("short").is_err());
        assert!(read_header(b"not a backup").is_err());
    }
}
