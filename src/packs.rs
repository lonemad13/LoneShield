//! Rule packs: named, versioned collections of rules. Installed packs feed the same routing
//! engine as your own rules (`Persisted::effective_rules`), after them.
//!
//! Files are validated before anything changes: structure, every rule, size limits, duplicates
//! and conflicts. Updates show what changes and keep the previous version for rollback. Packs
//! come only from built-in examples, local files, or HTTPS sources the user added, and a source
//! index pins each pack file by SHA-256.

use crate::model::{new_id, now_ms, CustomRule, PackSource, Persisted, RouteAction, RuleKind, RulePack};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const FORMAT: u32 = 1;
const MAX_FILE: usize = 2 * 1024 * 1024;
const MAX_RULES: usize = 5000;
pub const CATEGORIES: [&str; 9] = ["Development", "Gaming", "AI Services", "Social Media", "Streaming", "Messaging", "Cloud Services", "Productivity", "Custom"];

/// A shared pack file. Local choices (enabled, server, history) are not part of it.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PackFile {
    pub loneshield_rule_pack: u32,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub created: Option<String>,
    #[serde(default)]
    pub updated: Option<String>,
    pub rules: Vec<PackRule>,
    #[serde(default)]
    pub dependencies: Vec<String>,
}

/// A rule in a shared file: Direct or Proxy only. Which server carries a pack's Proxy rules is
/// chosen on each computer.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PackRule {
    pub kind: RuleKind,
    pub value: String,
    pub action: RouteAction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct IndexEntry {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub description: String,
    pub url: String,
    pub sha256: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct IndexFile {
    pub loneshield_pack_index: u32,
    pub packs: Vec<IndexEntry>,
}

/// What installing or updating a pack would do.
#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub id: String,
    pub name: String,
    pub version: String,
    pub installed_version: Option<String>,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub changed: Vec<String>,
    /// Rules already present (in your rules or another pack); they are kept once.
    pub duplicates: Vec<String>,
    /// Rules that disagree with your rules or another pack.
    pub conflicts: Vec<String>,
    pub missing_dependencies: Vec<String>,
}

fn rule_key(r: &CustomRule) -> (RuleKind, String, Option<String>) {
    (r.kind, r.value.to_ascii_lowercase(), r.program.clone())
}

fn describe(r: &CustomRule) -> String {
    let scope = r.program.as_ref().map(|p| format!(" in {p}")).unwrap_or_default();
    format!("{} {}{scope} → {}", match r.kind {
        RuleKind::Domain => "name",
        RuleKind::DomainSuffix => "suffix",
        RuleKind::Ip => "address",
        RuleKind::Cidr => "range",
        RuleKind::ProcessName => "program",
    }, r.value, if r.action == RouteAction::Direct { "Direct" } else { "Proxy" })
}

fn semver(v: &str) -> Vec<u64> {
    v.trim_start_matches('v').split('.').map(|p| p.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap_or(0)).collect()
}

pub fn newer(a: &str, b: &str) -> bool {
    semver(a) > semver(b)
}

/// Validates a pack file and turns it into an installable pack (not yet installed).
pub fn parse(text: &str) -> Result<RulePack, String> {
    if text.len() > MAX_FILE {
        return Err("The file is larger than 2 MB".into());
    }
    let file: PackFile = serde_json::from_str(text.trim()).map_err(|e| format!("This is not a LoneShield rule pack: {e}"))?;
    from_file(file)
}

pub fn from_file(file: PackFile) -> Result<RulePack, String> {
    if file.loneshield_rule_pack != FORMAT {
        return Err(format!("Rule pack format {} is not supported (this LoneShield reads format {FORMAT})", file.loneshield_rule_pack));
    }
    let id_ok = (3..=64).contains(&file.id.len()) && file.id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || ".-_".contains(c));
    if !id_ok {
        return Err("The pack id must be 3–64 characters of a–z, 0–9, '.', '-' or '_'".into());
    }
    if file.name.trim().is_empty() || file.name.len() > 80 {
        return Err("The pack needs a name of at most 80 characters".into());
    }
    if semver(&file.version).iter().all(|n| *n == 0) && !file.version.starts_with('0') {
        return Err(format!("\"{}\" is not a version number", file.version));
    }
    if file.rules.is_empty() || file.rules.len() > MAX_RULES {
        return Err(format!("A pack must have between 1 and {MAX_RULES} rules"));
    }
    let mut rules: Vec<CustomRule> = Vec::new();
    for (n, r) in file.rules.into_iter().enumerate() {
        let rule = crate::routing::normalize_rule(CustomRule { id: String::new(), kind: r.kind, value: r.value, action: r.action, enabled: true, program: r.program, via: None })
            .map_err(|e| format!("Rule {}: {e}", n + 1))?;
        if !rules.iter().any(|x| rule_key(x) == rule_key(&rule)) {
            rules.push(rule);
        }
    }
    Ok(RulePack {
        id: file.id,
        name: file.name.trim().to_string(),
        description: file.description.chars().take(500).collect(),
        version: file.version,
        author: file.author.chars().take(80).collect(),
        category: if file.category.trim().is_empty() { "Custom".into() } else { file.category.chars().take(40).collect() },
        created: file.created,
        updated: file.updated,
        rules,
        dependencies: file.dependencies.into_iter().take(20).collect(),
        enabled: true,
        via: None,
        source: None,
        previous: None,
        installed_at: now_ms(),
    })
}

pub fn to_file(p: &RulePack) -> PackFile {
    PackFile {
        loneshield_rule_pack: FORMAT,
        id: p.id.clone(),
        name: p.name.clone(),
        description: p.description.clone(),
        version: p.version.clone(),
        author: p.author.clone(),
        category: p.category.clone(),
        created: p.created.clone(),
        updated: p.updated.clone(),
        rules: p.rules.iter().map(|r| PackRule { kind: r.kind, value: r.value.clone(), action: r.action, program: r.program.clone() }).collect(),
        dependencies: p.dependencies.clone(),
    }
}

pub fn export(p: &RulePack) -> Result<String, String> {
    serde_json::to_string_pretty(&to_file(p)).map_err(|e| e.to_string())
}

/// What installing `pack` would change, against the current state.
pub fn preview(d: &Persisted, pack: &RulePack) -> Preview {
    let installed = d.rule_packs.iter().find(|p| p.id == pack.id);
    let mut pv = Preview { id: pack.id.clone(), name: pack.name.clone(), version: pack.version.clone(), installed_version: installed.map(|p| p.version.clone()), ..Default::default() };
    match installed {
        Some(old) => {
            for r in &pack.rules {
                match old.rules.iter().find(|o| rule_key(o) == rule_key(r)) {
                    None => pv.added.push(describe(r)),
                    Some(o) if o.action != r.action => pv.changed.push(format!("{} (was {})", describe(r), if o.action == RouteAction::Direct { "Direct" } else { "Proxy" })),
                    _ => {}
                }
            }
            for o in &old.rules {
                if !pack.rules.iter().any(|r| rule_key(r) == rule_key(o)) {
                    pv.removed.push(describe(o));
                }
            }
        }
        None => pv.added = pack.rules.iter().map(describe).collect(),
    }
    let others: Vec<(String, &CustomRule)> = d
        .rules
        .iter()
        .map(|r| ("your rules".to_string(), r))
        .chain(d.rule_packs.iter().filter(|p| p.id != pack.id && p.enabled).flat_map(|p| p.rules.iter().map(move |r| (format!("pack {}", p.name), r))))
        .collect();
    for r in &pack.rules {
        for (from, o) in &others {
            if rule_key(o) == rule_key(r) {
                if o.action == r.action {
                    pv.duplicates.push(format!("{} (also in {from})", describe(r)));
                } else {
                    pv.conflicts.push(format!("{} — {from} sends it {}{}", describe(r), if o.action == RouteAction::Direct { "Direct" } else { "through the proxy" }, if from == "your rules" { "; your rule comes first and wins" } else { "" }));
                }
            }
        }
    }
    pv.missing_dependencies = pack.dependencies.iter().filter(|dep| !d.rule_packs.iter().any(|p| &&p.id == dep)).cloned().collect();
    pv
}

/// Installs or updates. An update keeps the local choices (on/off, server) and the old version
/// for rollback. Never touches your own rules.
pub fn install(d: &mut Persisted, mut pack: RulePack, source: Option<String>) {
    pack.source = source.or(pack.source);
    if let Some(i) = d.rule_packs.iter().position(|p| p.id == pack.id) {
        let mut old = d.rule_packs[i].clone();
        pack.enabled = old.enabled;
        pack.via = old.via.clone();
        pack.source = pack.source.or(old.source.clone());
        old.previous = None;
        pack.previous = Some(Box::new(old));
        pack.installed_at = now_ms();
        d.rule_packs[i] = pack;
    } else {
        pack.installed_at = now_ms();
        d.rule_packs.push(pack);
    }
}

pub fn rollback(d: &mut Persisted, id: &str) -> Result<String, String> {
    let i = d.rule_packs.iter().position(|p| p.id == id).ok_or("Pack not found")?;
    let current = d.rule_packs[i].clone();
    let mut prev = *current.previous.clone().ok_or("There is no earlier version to go back to")?;
    prev.enabled = current.enabled;
    prev.via = current.via.clone();
    let mut cur = current.clone();
    cur.previous = None;
    prev.previous = Some(Box::new(cur));
    let v = prev.version.clone();
    d.rule_packs[i] = prev;
    Ok(v)
}

/// Makes a pack from some of your rules. With `move_rules` they leave your own list, so they are
/// not kept twice.
pub fn from_user_rules(d: &mut Persisted, rule_ids: &[String], name: &str, description: &str, category: &str, move_rules: bool) -> Result<String, String> {
    let rules: Vec<CustomRule> = d.rules.iter().filter(|r| rule_ids.contains(&r.id)).cloned().map(|mut r| {
        r.via = None;
        r
    }).collect();
    if rules.is_empty() {
        return Err("Choose at least one rule".into());
    }
    if name.trim().is_empty() {
        return Err("Give the pack a name".into());
    }
    let slug: String = name.trim().to_ascii_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let mut id = format!("custom.{}", slug.trim_matches('-'));
    id.truncate(56);
    if d.rule_packs.iter().any(|p| p.id == id) {
        id = format!("{id}-{}", &new_id()[..6]);
    }
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let pack = RulePack {
        id: id.clone(),
        name: name.trim().to_string(),
        description: description.trim().to_string(),
        version: "1.0.0".into(),
        author: String::new(),
        category: if category.is_empty() { "Custom".into() } else { category.into() },
        created: Some(today.clone()),
        updated: Some(today),
        rules,
        dependencies: Vec::new(),
        enabled: true,
        via: None,
        source: None,
        previous: None,
        installed_at: now_ms(),
    };
    // Validate like any import.
    parse(&export(&pack)?)?;
    if move_rules {
        d.rules.retain(|r| !rule_ids.contains(&r.id));
    }
    d.rule_packs.push(pack);
    Ok(id)
}

// ------------------------------------------------------------------ sources

pub fn validate_source_url(url: &str) -> Result<String, String> {
    let u = url::Url::parse(url.trim()).map_err(|_| "Not a valid address".to_string())?;
    if u.scheme() != "https" {
        return Err("Rule pack sources must use https://".into());
    }
    Ok(u.to_string())
}

async fn fetch(http: &reqwest::Client, url: &str, max: usize) -> Result<Vec<u8>, String> {
    let mut resp = http.get(url).timeout(std::time::Duration::from_secs(20)).send().await.map_err(|e| format!("Download failed: {}", e.without_url()))?;
    if !resp.status().is_success() {
        return Err(format!("The source answered HTTP {}", resp.status().as_u16()));
    }
    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| format!("Download failed: {}", e.without_url()))? {
        body.extend_from_slice(&chunk);
        if body.len() > max {
            return Err("The download is larger than allowed".into());
        }
    }
    Ok(body)
}

pub async fn fetch_index(http: &reqwest::Client, src: &PackSource) -> Result<Vec<IndexEntry>, String> {
    validate_source_url(&src.url)?;
    let body = fetch(http, &src.url, 1024 * 1024).await?;
    let idx: IndexFile = serde_json::from_slice(&body).map_err(|_| "The source is not a LoneShield rule pack index".to_string())?;
    if idx.loneshield_pack_index != 1 {
        return Err("The source uses an index format this LoneShield does not read".into());
    }
    Ok(idx.packs.into_iter().take(500).collect())
}

/// Downloads a pack named by an index entry and checks it against the entry's SHA-256.
pub async fn fetch_pack(http: &reqwest::Client, entry: &IndexEntry) -> Result<RulePack, String> {
    validate_source_url(&entry.url)?;
    let body = fetch(http, &entry.url, MAX_FILE).await?;
    let digest = hex::encode(Sha256::digest(&body));
    if !digest.eq_ignore_ascii_case(entry.sha256.trim()) {
        return Err("The downloaded pack does not match the checksum its source lists; it was not installed".into());
    }
    let pack = parse(&String::from_utf8_lossy(&body))?;
    if pack.id != entry.id {
        return Err("The downloaded pack has a different id than its source lists".into());
    }
    Ok(pack)
}

// ------------------------------------------------------------------ built-in examples

fn pack(id: &str, name: &str, category: &str, description: &str, proxy: &[&str], direct: &[&str]) -> RulePack {
    let rules = proxy
        .iter()
        .map(|v| (v, RouteAction::Proxy))
        .chain(direct.iter().map(|v| (v, RouteAction::Direct)))
        .map(|(v, a)| CustomRule { id: format!("{id}:{v}"), kind: if v.ends_with(".exe") { RuleKind::ProcessName } else { RuleKind::DomainSuffix }, value: v.to_string(), action: a, enabled: true, program: None, via: None })
        .collect();
    RulePack {
        id: id.into(),
        name: name.into(),
        description: description.into(),
        version: "1.0.0".into(),
        author: "LoneShield".into(),
        category: category.into(),
        created: Some("2026-12-09".into()),
        updated: Some("2026-12-09".into()),
        rules,
        dependencies: Vec::new(),
        enabled: true,
        via: None,
        source: Some("builtin".into()),
        previous: None,
        installed_at: 0,
    }
}

/// Example packs that ship with LoneShield. Nothing is installed until the user chooses to.
pub fn builtin() -> Vec<RulePack> {
    vec![
        pack("loneshield.development", "Development", "Development", "Code hosts, package registries and developer tools that refuse Iranian addresses, through the proxy.", &crate::profiles::DEV_HOSTS, &[]),
        pack("loneshield.ai", "AI Services", "AI Services", "AI assistants and APIs through the proxy.", &["openai.com", "chatgpt.com", "oaistatic.com", "oaiusercontent.com", "anthropic.com", "claude.ai", "gemini.google.com", "aistudio.google.com", "generativelanguage.googleapis.com", "perplexity.ai", "huggingface.co", "mistral.ai", "midjourney.com", "deepseek.com", "x.ai", "grok.com"], &[]),
        pack("loneshield.social", "Social Media", "Social Media", "Social networks and their media servers through the proxy.", &["instagram.com", "cdninstagram.com", "facebook.com", "fbcdn.net", "x.com", "twitter.com", "twimg.com", "reddit.com", "redd.it", "redditmedia.com", "tiktok.com", "tiktokcdn.com", "linkedin.com", "licdn.com", "pinterest.com", "threads.net"], &[]),
        pack("loneshield.streaming", "Streaming", "Streaming", "Video and music streaming through the proxy.", &["youtube.com", "googlevideo.com", "ytimg.com", "youtu.be", "netflix.com", "nflxvideo.net", "nflximg.net", "spotify.com", "scdn.co", "spotifycdn.com", "twitch.tv", "ttvnw.net", "soundcloud.com", "sndcdn.com", "vimeo.com", "disneyplus.com"], &[]),
        pack("loneshield.messaging", "Messaging", "Messaging", "Messengers through the proxy.", &["telegram.org", "t.me", "telegram.me", "telesco.pe", "whatsapp.com", "whatsapp.net", "discord.com", "discord.gg", "discordapp.com", "discordapp.net", "signal.org", "telegram.exe", "discord.exe"], &[]),
        pack("loneshield.cloud", "Cloud Services", "Cloud Services", "Cloud storage and consoles through the proxy.", &["dropbox.com", "dropboxusercontent.com", "drive.google.com", "docs.google.com", "onedrive.live.com", "console.aws.amazon.com", "console.cloud.google.com", "portal.azure.com", "mega.nz", "icloud.com"], &[]),
        pack("loneshield.productivity", "Productivity", "Productivity", "Work tools through the proxy.", &["notion.so", "notion.com", "slack.com", "slack-edge.com", "figma.com", "zoom.us", "atlassian.net", "atlassian.com", "trello.com", "miro.com", "canva.com", "grammarly.com"], &[]),
        pack("loneshield.gaming", "Game launchers", "Gaming", "Game stores and launchers that block Iranian addresses, through the proxy.", &["epicgames.com", "unrealengine.com", "riotgames.com", "leagueoflegends.com", "battle.net", "blizzard.com", "ea.com", "ubisoft.com", "xbox.com", "playstation.com"], &[]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_packs_are_valid_and_round_trip() {
        for p in builtin() {
            let text = export(&p).unwrap();
            let back = parse(&text).unwrap();
            assert_eq!(back.rules.len(), p.rules.len(), "{}", p.id);
            assert!(back.via.is_none() && back.previous.is_none());
        }
    }

    #[test]
    fn invalid_files_are_refused() {
        assert!(parse("{}").is_err());
        let mut f = to_file(&builtin()[0]);
        f.rules[0].value = "not a domain!".into();
        assert!(parse(&serde_json::to_string(&f).unwrap()).unwrap_err().starts_with("Rule 1"));
        let mut f = to_file(&builtin()[0]);
        f.id = "Bad Id".into();
        assert!(parse(&serde_json::to_string(&f).unwrap()).is_err());
        let mut f = to_file(&builtin()[0]);
        f.loneshield_rule_pack = 9;
        assert!(parse(&serde_json::to_string(&f).unwrap()).is_err());
    }

    #[test]
    fn update_shows_changes_and_rolls_back() {
        let mut d = Persisted::default();
        d.rules.push(CustomRule { id: "u".into(), kind: RuleKind::DomainSuffix, value: "github.com".into(), action: RouteAction::Direct, enabled: true, program: None, via: None });
        let v1 = builtin().remove(0);
        let pv = preview(&d, &v1);
        assert!(pv.conflicts.iter().any(|c| c.contains("github.com")), "{pv:?}");
        install(&mut d, v1.clone(), None);
        d.rule_packs[0].enabled = false;
        let mut v2 = v1.clone();
        v2.version = "1.1.0".into();
        v2.rules.retain(|r| r.value != "gitlab.com");
        v2.rules.push(CustomRule { id: String::new(), kind: RuleKind::DomainSuffix, value: "bitbucket.org".into(), action: RouteAction::Proxy, enabled: true, program: None, via: None });
        let pv = preview(&d, &v2);
        assert_eq!(pv.added.len(), 1);
        assert_eq!(pv.removed.len(), 1);
        install(&mut d, v2, None);
        assert_eq!(d.rule_packs[0].version, "1.1.0");
        assert!(!d.rule_packs[0].enabled, "local on/off survives an update");
        assert_eq!(d.rules.len(), 1, "your rules are never touched");
        assert_eq!(rollback(&mut d, "loneshield.development").unwrap(), "1.0.0");
        assert!(newer("1.10.0", "1.9.3"));
    }

    #[test]
    fn engine_rules_include_enabled_packs_after_yours() {
        let mut d = Persisted::default();
        d.rules.push(CustomRule { id: "u".into(), kind: RuleKind::DomainSuffix, value: "openai.com".into(), action: RouteAction::Direct, enabled: true, program: None, via: None });
        install(&mut d, builtin().remove(1), None);
        let eff = d.effective_rules();
        assert_eq!(eff[0].0.value, "openai.com");
        assert_eq!(eff[0].1, crate::model::RuleOrigin::User);
        assert!(eff.len() > 1);
        d.rule_packs[0].enabled = false;
        assert_eq!(d.effective_rules().len(), 1);
    }

    #[test]
    fn packs_from_your_rules() {
        let mut d = Persisted::default();
        d.rules.push(CustomRule { id: "a".into(), kind: RuleKind::DomainSuffix, value: "a.com".into(), action: RouteAction::Proxy, enabled: true, program: None, via: None });
        let id = from_user_rules(&mut d, &["a".into()], "My sites", "", "Custom", true).unwrap();
        assert!(d.rules.is_empty());
        assert_eq!(d.rule_packs[0].id, id);
        assert!(validate_source_url("http://x.com/i.json").is_err());
    }
}
