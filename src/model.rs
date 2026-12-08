//! Canonical data models shared by the parsers, the sing-box generator and the UI.

use serde::{Deserialize, Serialize};
use std::net::IpAddr;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    Vless,
    Vmess,
    Trojan,
    Shadowsocks,
}

impl Protocol {
    pub fn as_str(&self) -> &'static str {
        match self {
            Protocol::Vless => "vless",
            Protocol::Vmess => "vmess",
            Protocol::Trojan => "trojan",
            Protocol::Shadowsocks => "shadowsocks",
        }
    }
}

/// Transport layer. `kind` is one of: "" / "tcp", "ws", "grpc", "httpupgrade", "http".
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Transport {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default)]
    pub service_name: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Reality {
    pub public_key: String,
    #[serde(default)]
    pub short_id: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Tls {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub server_name: Option<String>,
    #[serde(default)]
    pub insecure: bool,
    #[serde(default)]
    pub alpn: Vec<String>,
    #[serde(default)]
    pub fingerprint: Option<String>,
    #[serde(default)]
    pub reality: Option<Reality>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub protocol: Protocol,
    pub server: String,
    pub port: u16,
    #[serde(default)]
    pub uuid: Option<String>,
    #[serde(default)]
    pub flow: Option<String>,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub method: Option<String>,
    #[serde(default)]
    pub transport: Transport,
    #[serde(default)]
    pub tls: Tls,
    #[serde(default)]
    pub subscription_id: Option<String>,
    #[serde(default)]
    pub created_at: u64,
}

impl Profile {
    /// Structural validation. Anything that passes here is still checked by `sing-box check`
    /// before the tunnel starts.
    pub fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("Name is required".into());
        }
        validate_host(&self.server)?;
        if self.port == 0 {
            return Err("Port must be between 1 and 65535".into());
        }
        match self.protocol {
            Protocol::Vless | Protocol::Vmess => {
                let uuid = self.uuid.as_deref().unwrap_or("");
                if !is_uuid(uuid) {
                    return Err("UUID is not valid".into());
                }
            }
            Protocol::Trojan => {
                if self.password.as_deref().unwrap_or("").is_empty() {
                    return Err("Trojan password is required".into());
                }
            }
            Protocol::Shadowsocks => {
                if self.password.as_deref().unwrap_or("").is_empty() {
                    return Err("Shadowsocks password is required".into());
                }
                if self.method.as_deref().unwrap_or("").is_empty() {
                    return Err("Shadowsocks cipher is required".into());
                }
            }
        }
        if let Some(reality) = &self.tls.reality {
            if reality.public_key.trim().is_empty() {
                return Err("REALITY public key is required".into());
            }
        }
        match self.transport.kind.as_str() {
            "" | "tcp" | "ws" | "grpc" | "httpupgrade" | "http" => {}
            other => return Err(format!("Unsupported transport: {other}")),
        }
        Ok(())
    }
}

pub fn is_uuid(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    let lens = [8, 4, 4, 4, 12];
    parts.len() == 5
        && parts
            .iter()
            .zip(lens)
            .all(|(p, l)| p.len() == l && p.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Accepts an IP literal or a DNS hostname (no spaces, no scheme, no path).
pub fn validate_host(host: &str) -> Result<(), String> {
    let h = host.trim();
    if h.is_empty() {
        return Err("Server address is required".into());
    }
    if h.parse::<IpAddr>().is_ok() {
        return Ok(());
    }
    let ok = h.len() <= 253
        && h.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                && !label.starts_with('-')
                && !label.ends_with('-')
        });
    if ok {
        Ok(())
    } else {
        Err(format!("Server address is not a valid host or IP: {h}"))
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RuleKind {
    Domain,
    DomainSuffix,
    Ip,
    Cidr,
    /// Executable file name, e.g. "chrome.exe". Matched by sing-box `process_name`.
    ProcessName,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "UPPERCASE")]
pub enum RouteAction {
    Direct,
    Proxy,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CustomRule {
    #[serde(default)]
    pub id: String,
    pub kind: RuleKind,
    pub value: String,
    pub action: RouteAction,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// When set, the rule only applies to this program (exe name), e.g. one site in a browser.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<String>,
}

fn default_true() -> bool {
    true
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum RulePriority {
    /// User rules are evaluated after the Iranian domain and IP rules (default).
    AfterIran,
    /// User rules are evaluated before the Iranian domain and IP rules.
    BeforeIran,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// System-wide TUN; Iranian destinations direct, the rest through the proxy.
    #[default]
    Vpn,
    /// Like Vpn, but the listed games bypass RouteX completely (no sniffing, no DNS capture).
    Gaming,
    /// No TUN: a local SOCKS5/HTTP proxy with the same routing, for apps set up to use it.
    Proxy,
}

impl Mode {
    pub fn uses_tun(self) -> bool {
        !matches!(self, Mode::Proxy)
    }
}

/// Normalises a program name such as "Game.exe" or a full path to "game.exe".
pub fn program_name(input: &str) -> Result<String, String> {
    let name = input.trim().rsplit(['\\', '/']).next().unwrap_or("").trim().to_ascii_lowercase();
    if name.is_empty() || name.len() > 255 || !name.ends_with(".exe") || name.contains([':', '*']) {
        return Err("Enter a program file name such as game.exe".into());
    }
    Ok(name)
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum DnsProxyType {
    Udp,
    Tls,
}

/// `Settings::direct_dns` value that means "the network's own DNS".
pub const AUTO_DNS: &str = "auto";
/// The default before 0.4.4. It is a resolver outside Iran: Iranian authoritative servers that
/// answer only Iranian resolvers give it SERVFAIL, so those sites did not open.
pub const OLD_DEFAULT_DIRECT_DNS: &str = "223.5.5.5";
/// Used when "auto" finds no usable network DNS: Iran's national resolver (TCI).
pub const FALLBACK_DIRECT_DNS: &str = "217.218.155.155";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
#[serde(default)]
pub struct Settings {
    /// Absolute path to sing-box.exe. Empty means the app-data default location.
    #[serde(default)]
    pub singbox_path: String,
    /// Resolver for Iranian domains (reached on the physical NIC): an IP address, or "auto" for
    /// the network's own DNS (router or ISP), which is inside Iran and can resolve names whose
    /// DNS servers answer only Iranian resolvers.
    pub direct_dns: String,
    /// IP of the resolver used for all other domains (reached through the proxy).
    pub proxy_dns: String,
    pub proxy_dns_type: DnsProxyType,
    pub ipv6: bool,
    pub rule_priority: RulePriority,
    pub geoip_url: String,
    pub geosite_url: String,
    pub auto_update_datasets: bool,
    pub log_level: String,
    pub mtu: u32,
    /// Block non-tunnel outbound traffic while connected (restored on disconnect or next start).
    pub kill_switch: bool,
    /// Start with Windows (scheduled task, elevated, minimised to tray).
    pub autostart: bool,
    /// UI language: "fa" or "en".
    pub language: String,
    /// How traffic is captured: system-wide TUN (VPN, Gaming) or a local proxy only.
    pub mode: Mode,
    /// Gaming mode: programs (exe names) that bypass RouteX completely.
    pub games: Vec<String>,
    /// Proxy mode: local SOCKS5 and HTTP port on 127.0.0.1.
    pub proxy_port: u16,
    /// Download and install new releases at startup (only while disconnected).
    pub auto_update: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            singbox_path: String::new(),
            direct_dns: AUTO_DNS.into(),
            proxy_dns: "1.1.1.1".into(),
            proxy_dns_type: DnsProxyType::Tls,
            ipv6: false,
            rule_priority: RulePriority::AfterIran,
            geoip_url: "https://raw.githubusercontent.com/MetaCubeX/meta-rules-dat/sing/geo/geoip/ir.srs".into(),
            geosite_url: "https://raw.githubusercontent.com/MetaCubeX/meta-rules-dat/sing/geo/geosite/category-ir.srs".into(),
            auto_update_datasets: true,
            log_level: "info".into(),
            mtu: 9000,
            kill_switch: false,
            autostart: false,
            language: "en".into(),
            mode: Mode::Vpn,
            games: Vec::new(),
            proxy_port: 10808,
            auto_update: false,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Subscription {
    pub id: String,
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub last_updated: Option<u64>,
    #[serde(default)]
    pub profile_count: usize,
    #[serde(default)]
    pub last_error: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Persisted {
    #[serde(default)]
    pub profiles: Vec<Profile>,
    #[serde(default)]
    pub subscriptions: Vec<Subscription>,
    #[serde(default)]
    pub rules: Vec<CustomRule>,
    #[serde(default)]
    pub settings: Settings,
    #[serde(default)]
    pub active_profile_id: Option<String>,
    /// Traffic per local day, kept for the last 60 days.
    #[serde(default)]
    pub traffic_history: Vec<DayTraffic>,
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn new_id() -> String {
    let bytes: [u8; 16] = rand::random();
    hex::encode(bytes)
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DayTraffic {
    /// Local date, "YYYY-MM-DD".
    pub day: String,
    pub direct_up: u64,
    pub direct_down: u64,
    pub proxy_up: u64,
    pub proxy_down: u64,
}
