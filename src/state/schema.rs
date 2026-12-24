//! Canonical domain types for LoneShield configuration, servers, subscriptions, and routing.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::net::IpAddr;

pub const STATE_SCHEMA_VERSION: u32 = 1;
pub const AUTO_DNS: &str = "auto";
pub const FALLBACK_DIRECT_DNS: &str = "217.218.155.155";
pub const DEFAULT_PING_URL: &str = "http://cp.cloudflare.com/generate_204";
pub const LEGACY_META_GEOIP_URL: &str =
    "https://raw.githubusercontent.com/MetaCubeX/meta-rules-dat/sing/geo/geoip/ir.srs";
pub const LEGACY_META_GEOSITE_URL: &str =
    "https://raw.githubusercontent.com/MetaCubeX/meta-rules-dat/sing/geo/geosite/category-ir.srs";
pub const DEFAULT_GEOIP_URL: &str =
    "https://raw.githubusercontent.com/Chocolate4U/Iran-sing-box-rules/rule-set/geoip-ir.srs";
pub const DEFAULT_GEOSITE_URL: &str =
    "https://raw.githubusercontent.com/Chocolate4U/Iran-sing-box-rules/rule-set/geosite-ir.srs";

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn now_secs() -> u64 {
    now_ms() / 1000
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Generates a 10-character unambiguous alphanumeric password for LAN sharing.
pub fn generate_lan_password() -> String {
    use rand::Rng;
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghjkmnpqrstuvwxyz23456789";
    let mut rng = rand::thread_rng();
    (0..10)
        .map(|_| ALPHABET[rng.gen_range(0..ALPHABET.len())] as char)
        .collect()
}

/// Normalizes an executable name or path (e.g. `C:\Games\Valorant.EXE` or `/usr/bin/Firefox`)
/// into a canonical lowercase basename (`valorant.exe` on Windows, `firefox` on Linux).
pub fn normalize_program_name(input: &str) -> Result<String, String> {
    let name = input
        .trim()
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    #[cfg(windows)]
    {
        if name.len() <= 4
            || name.len() > 255
            || !name.ends_with(".exe")
            || name.starts_with('.')
            || name
                .chars()
                .any(|c| c.is_control() || matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        {
            return Err("Enter a valid Windows executable name such as chrome.exe".into());
        }
        Ok(name)
    }
    #[cfg(not(windows))]
    {
        if name.is_empty()
            || name.len() > 255
            || name.starts_with('.')
            || name.chars().any(|c| {
                c.is_control()
                    || c.is_whitespace()
                    || matches!(
                        c,
                        ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\'' | ';' | '$' | '`'
                    )
            })
        {
            return Err("Enter a valid executable name such as firefox or google-chrome".into());
        }
        Ok(name)
    }
}

/// Accepts an IPv4/IPv6 literal or a valid RFC 1123 DNS hostname.
pub fn validate_host(host: &str) -> Result<(), String> {
    let h = host.trim();
    if h.is_empty() {
        return Err("Server address is required".into());
    }
    if h.parse::<IpAddr>().is_ok() {
        return Ok(());
    }
    let valid = h.len() <= 253
        && h.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                && !label.starts_with('-')
                && !label.ends_with('-')
        });
    if valid {
        Ok(())
    } else {
        Err(format!("Invalid host or IP address: {h}"))
    }
}

pub fn is_valid_uuid(s: &str) -> bool {
    uuid::Uuid::parse_str(s.trim()).is_ok()
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ProtocolConfig {
    Vless {
        uuid: String,
        #[serde(default)]
        flow: Option<String>,
        #[serde(default)]
        packet_encoding: Option<String>,
    },
    Vmess {
        uuid: String,
        #[serde(default = "default_vmess_security")]
        security: String,
        #[serde(default)]
        alter_id: u16,
    },
    Trojan {
        password: String,
    },
    Shadowsocks {
        method: String,
        password: String,
        #[serde(default)]
        udp_over_tcp: bool,
    },
    Hysteria2 {
        password: String,
        #[serde(default)]
        obfs_type: Option<String>,
        #[serde(default)]
        obfs_password: Option<String>,
        #[serde(default)]
        up_mbps: Option<u32>,
        #[serde(default)]
        down_mbps: Option<u32>,
    },
    Tuic {
        uuid: String,
        #[serde(default)]
        password: String,
        #[serde(default)]
        congestion_control: Option<String>,
        #[serde(default)]
        udp_relay_mode: Option<String>,
    },
    WireGuard {
        private_key: String,
        peer_public_key: String,
        #[serde(default)]
        pre_shared_key: Option<String>,
        #[serde(default)]
        local_addresses: Vec<String>,
        #[serde(default)]
        reserved: Option<Vec<u8>>,
        #[serde(default)]
        mtu: Option<u32>,
    },
}

fn default_vmess_security() -> String {
    "auto".to_string()
}

impl ProtocolConfig {
    pub fn protocol_label(&self) -> &'static str {
        match self {
            ProtocolConfig::Vless { .. } => "VLESS",
            ProtocolConfig::Vmess { .. } => "VMess",
            ProtocolConfig::Trojan { .. } => "Trojan",
            ProtocolConfig::Shadowsocks { .. } => "Shadowsocks",
            ProtocolConfig::Hysteria2 { .. } => "Hysteria2",
            ProtocolConfig::Tuic { .. } => "TUIC",
            ProtocolConfig::WireGuard { .. } => "WireGuard",
        }
    }

    #[allow(dead_code)]
    pub fn protocol_slug(&self) -> &'static str {
        match self {
            ProtocolConfig::Vless { .. } => "vless",
            ProtocolConfig::Vmess { .. } => "vmess",
            ProtocolConfig::Trojan { .. } => "trojan",
            ProtocolConfig::Shadowsocks { .. } => "shadowsocks",
            ProtocolConfig::Hysteria2 { .. } => "hysteria2",
            ProtocolConfig::Tuic { .. } => "tuic",
            ProtocolConfig::WireGuard { .. } => "wireguard",
        }
    }

    pub fn collect_secrets(&self, out: &mut Vec<String>) {
        match self {
            ProtocolConfig::Vless { uuid, .. } | ProtocolConfig::Vmess { uuid, .. } => {
                if !uuid.is_empty() {
                    out.push(uuid.clone());
                }
            }
            ProtocolConfig::Trojan { password } | ProtocolConfig::Shadowsocks { password, .. } => {
                if !password.is_empty() {
                    out.push(password.clone());
                }
            }
            ProtocolConfig::Hysteria2 {
                password,
                obfs_password,
                ..
            } => {
                if !password.is_empty() {
                    out.push(password.clone());
                }
                if let Some(p) = obfs_password {
                    if !p.is_empty() {
                        out.push(p.clone());
                    }
                }
            }
            ProtocolConfig::Tuic { uuid, password, .. } => {
                if !uuid.is_empty() {
                    out.push(uuid.clone());
                }
                if !password.is_empty() {
                    out.push(password.clone());
                }
            }
            ProtocolConfig::WireGuard {
                private_key,
                pre_shared_key,
                ..
            } => {
                if !private_key.is_empty() {
                    out.push(private_key.clone());
                }
                if let Some(psk) = pre_shared_key {
                    if !psk.is_empty() {
                        out.push(psk.clone());
                    }
                }
            }
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TransportConfig {
    #[default]
    Tcp,
    Ws {
        #[serde(default)]
        path: Option<String>,
        #[serde(default)]
        host: Option<String>,
        #[serde(default)]
        max_early_data: Option<u32>,
        #[serde(default)]
        early_data_header_name: Option<String>,
    },
    Grpc {
        #[serde(default)]
        service_name: Option<String>,
    },
    HttpUpgrade {
        #[serde(default)]
        path: Option<String>,
        #[serde(default)]
        host: Option<String>,
    },
    Http {
        #[serde(default)]
        path: Option<String>,
        #[serde(default)]
        host: Option<String>,
    },
    Xhttp {
        #[serde(default)]
        path: Option<String>,
        #[serde(default)]
        host: Option<String>,
        #[serde(default)]
        mode: Option<String>,
    },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RealityConfig {
    pub public_key: String,
    #[serde(default)]
    pub short_id: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TlsFragmentConfig {
    pub enabled: bool,
    #[serde(default)]
    pub fallback_delay: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TlsConfig {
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
    pub reality: Option<RealityConfig>,
    #[serde(default)]
    pub fragment: Option<TlsFragmentConfig>,
}

impl TlsConfig {
    pub fn collect_secrets(&self, out: &mut Vec<String>) {
        if let Some(r) = &self.reality {
            if !r.public_key.is_empty() {
                out.push(r.public_key.clone());
            }
            if let Some(sid) = &r.short_id {
                if !sid.is_empty() {
                    out.push(sid.clone());
                }
            }
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ServerNode {
    pub id: String,
    pub name: String,
    pub server: String,
    pub port: u16,
    pub protocol: ProtocolConfig,
    #[serde(default)]
    pub transport: TransportConfig,
    #[serde(default)]
    pub tls: TlsConfig,
    #[serde(default)]
    pub subscription_id: Option<String>,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub created_at: u64,
}

impl ServerNode {
    pub fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("Server name is required".into());
        }
        if self.server != self.server.trim() {
            return Err("Server address must not have leading or trailing whitespace".into());
        }
        validate_host(&self.server)?;
        if self.port == 0 {
            return Err("Server port must be between 1 and 65535".into());
        }
        match &self.protocol {
            ProtocolConfig::Vless { uuid, .. } | ProtocolConfig::Vmess { uuid, .. } => {
                if !is_valid_uuid(uuid) {
                    return Err("UUID is invalid".into());
                }
            }
            ProtocolConfig::Trojan { password } | ProtocolConfig::Hysteria2 { password, .. } => {
                if password.is_empty() {
                    return Err("Password is required".into());
                }
            }
            ProtocolConfig::Shadowsocks {
                method, password, ..
            } => {
                if method.trim().is_empty() {
                    return Err("Shadowsocks cipher method is required".into());
                }
                if password.is_empty() {
                    return Err("Shadowsocks password is required".into());
                }
            }
            ProtocolConfig::Tuic { uuid, .. } => {
                if !is_valid_uuid(uuid) {
                    return Err("TUIC UUID is invalid".into());
                }
            }
            ProtocolConfig::WireGuard {
                private_key,
                peer_public_key,
                local_addresses,
                reserved,
                ..
            } => {
                if private_key.trim().is_empty() || peer_public_key.trim().is_empty() {
                    return Err("WireGuard private key and peer public key are required".into());
                }
                if local_addresses.is_empty() {
                    return Err("WireGuard requires at least one local address CIDR".into());
                }
                for addr in local_addresses {
                    crate::core::singbox::normalize_wg_cidr(addr)?;
                }
                if let Some(res) = reserved {
                    if res.len() != 3 {
                        return Err("WireGuard reserved field must contain exactly 3 bytes".into());
                    }
                }
            }
        }
        if let Some(reality) = &self.tls.reality {
            if reality.public_key.trim().is_empty() {
                return Err("REALITY public key is required".into());
            }
        }
        Ok(())
    }

    /// Stable cryptographic fingerprint of endpoint + credentials + transport/TLS (ignores `id`,
    /// `name`, `subscription_id`, `created_at`) used to deduplicate servers across imports and
    /// subscription refreshes.
    pub fn identity_key(&self) -> String {
        let payload = serde_json::json!({
            "server": self.server.trim().to_ascii_lowercase(),
            "port": self.port,
            "protocol": &self.protocol,
            "transport": &self.transport,
            "tls": &self.tls,
        });
        let bytes = serde_json::to_vec(&payload).unwrap_or_default();
        hex::encode(Sha256::digest(bytes))
    }

    pub fn collect_secrets(&self, out: &mut Vec<String>) {
        self.protocol.collect_secrets(out);
        self.tls.collect_secrets(out);
    }

    pub fn address_display(&self) -> String {
        if self.server.contains(':') {
            format!("[{}]:{}", self.server, self.port)
        } else {
            format!("{}:{}", self.server, self.port)
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Subscription {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub auto_name: bool,
    #[serde(default = "default_true")]
    pub auto_update: bool,
    pub url: String,
    #[serde(default)]
    pub last_updated: Option<u64>,
    #[serde(default)]
    pub profile_count: usize,
    #[serde(default)]
    pub last_error: Option<String>,
    #[serde(default)]
    pub upload: Option<u64>,
    #[serde(default)]
    pub download: Option<u64>,
    #[serde(default)]
    pub total: Option<u64>,
    /// Unix timestamp in seconds.
    #[serde(default)]
    pub expire: Option<u64>,
    #[serde(default)]
    pub failed_updates: u32,
    /// Unix timestamp in ms before next automatic retry.
    #[serde(default)]
    pub retry_after: Option<u64>,
    /// Provider info/version/expiry notices extracted from subscription headers or placeholder nodes (e.g. `0:100`).
    #[serde(default)]
    pub info_notices: Vec<String>,
}

impl Subscription {
    pub fn used_bytes(&self) -> u64 {
        self.upload
            .unwrap_or(0)
            .saturating_add(self.download.unwrap_or(0))
    }

    pub fn is_expired(&self) -> bool {
        self.expire.is_some_and(|exp| {
            // Normalize 13-digit millisecond Unix timestamps sent by some panels to seconds.
            let exp_secs = if exp >= 10_000_000_000 { exp / 1000 } else { exp };
            exp_secs > 0 && exp_secs <= now_secs()
        })
    }

    pub fn is_low_data(&self) -> bool {
        self.total.is_some_and(|tot| {
            tot > 0 && (tot.saturating_sub(self.used_bytes()) as f64 / tot as f64) < 0.10
        })
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RuleKind {
    Domain,
    DomainSuffix,
    Ip,
    Cidr,
    ProcessName,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RuleAction {
    Direct,
    Proxy,
    Block,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RoutingRule {
    pub id: String,
    pub kind: RuleKind,
    pub value: String,
    pub action: RuleAction,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Optional executable scope (e.g., `chrome.exe`) for per-site rules inside a specific app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<String>,
}

impl RoutingRule {
    pub fn normalize(mut self) -> Result<Self, String> {
        if self.id.trim().is_empty() {
            self.id = new_id();
        }
        let raw = self.value.trim();
        if raw.is_empty() {
            return Err("Rule value cannot be empty".into());
        }
        self.value = match self.kind {
            RuleKind::Domain | RuleKind::DomainSuffix => {
                let lower = raw.to_ascii_lowercase();
                let no_scheme = match lower.split_once("://") {
                    Some((_, rest)) => rest,
                    None => lower.as_str(),
                };
                let authority = no_scheme
                    .split(['/', '?', '#'])
                    .next()
                    .unwrap_or("");
                let host_port = match authority.rsplit_once('@') {
                    Some((_, h)) => h,
                    None => authority,
                };
                if host_port.starts_with('[') || host_port.parse::<IpAddr>().is_ok() {
                    return Err(format!(
                        "Use IP rule kind for IP addresses instead of Domain: {raw}"
                    ));
                }
                let host_only = match host_port.rsplit_once(':') {
                    Some((h, port))
                        if !h.contains(':') && port.chars().all(|c| c.is_ascii_digit()) =>
                    {
                        h
                    }
                    _ => host_port,
                }
                .trim_matches('.');
                if host_only.parse::<IpAddr>().is_ok() {
                    return Err(format!(
                        "Use IP rule kind for IP addresses instead of Domain: {raw}"
                    ));
                }
                if host_only.is_empty()
                    || host_only.len() > 253
                    || !host_only
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
                    || host_only.contains("..")
                {
                    return Err(format!("Invalid domain rule: {raw}"));
                }
                host_only.to_string()
            }
            RuleKind::Ip => {
                let ip: IpAddr = raw
                    .parse()
                    .map_err(|_| format!("Invalid IP address: {raw}"))?;
                ip.to_string()
            }
            RuleKind::Cidr => {
                let (ip_part, prefix_part) = raw
                    .split_once('/')
                    .ok_or_else(|| format!("CIDR must include /prefix: {raw}"))?;
                let ip: IpAddr = ip_part
                    .parse()
                    .map_err(|_| format!("Invalid CIDR IP: {raw}"))?;
                let prefix: u8 = prefix_part
                    .parse()
                    .map_err(|_| format!("Invalid CIDR prefix: {raw}"))?;
                let max_prefix = if ip.is_ipv4() { 32 } else { 128 };
                if prefix > max_prefix {
                    return Err(format!("CIDR prefix out of range: {raw}"));
                }
                format!("{ip}/{prefix}")
            }
            RuleKind::ProcessName => normalize_program_name(raw)?,
        };

        // ProcessName rules cannot also carry a separate `program` scope.
        if self.kind == RuleKind::ProcessName {
            self.program = None;
        } else if let Some(prog) = self.program.take() {
            let trimmed = prog.trim();
            if !trimmed.is_empty() {
                self.program = Some(normalize_program_name(trimmed)?);
            }
        }
        Ok(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TunnelMode {
    #[default]
    Vpn,
    Gaming,
    Proxy,
}

impl TunnelMode {
    pub fn uses_tun(self) -> bool {
        !matches!(self, TunnelMode::Proxy)
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RoutingMode {
    /// Iranian domains/IPs direct; international traffic via selected proxy.
    #[default]
    #[serde(alias = "direct")]
    Smart,
    /// All public traffic via selected proxy.
    Global,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RulePriority {
    #[default]
    AfterIran,
    BeforeIran,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AppSplitMode {
    /// Normal mode: all apps follow Smart/Global routing with optional per-app overrides.
    #[default]
    AllApps,
    /// Whitelist mode: ONLY apps in `split_tunnel_apps` use the proxy tunnel; all other apps go Direct.
    OnlySelected,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InterfaceMode {
    #[default]
    Simple,
    Advanced,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DnsProtocol {
    Udp,
    #[default]
    Tls,
    Https,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RefreshInterval {
    Minutes30,
    Hours1,
    Hours3,
    #[default]
    Hours6,
    Hours12,
    Hours24,
    Off,
}

impl RefreshInterval {
    pub fn seconds(self) -> Option<u64> {
        match self {
            RefreshInterval::Minutes30 => Some(30 * 60),
            RefreshInterval::Hours1 => Some(60 * 60),
            RefreshInterval::Hours3 => Some(3 * 60 * 60),
            RefreshInterval::Hours6 => Some(6 * 60 * 60),
            RefreshInterval::Hours12 => Some(12 * 60 * 60),
            RefreshInterval::Hours24 => Some(24 * 60 * 60),
            RefreshInterval::Off => None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PingMode {
    /// Real end-to-end HTTP 204 delay through the proxy tunnel (v2rayN Real Delay / V2Box HTTP).
    #[default]
    RealDelay,
    /// Instant direct TCP handshake delay to server:port (v2rayN TCPing / V2Box TCP).
    Tcp,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    En,
    Fa,
}

impl Language {
    pub fn tag(self) -> &'static str {
        match self {
            Language::En => "en-US",
            Language::Fa => "fa-IR",
        }
    }

    pub fn is_rtl(self) -> bool {
        matches!(self, Language::Fa)
    }

    pub fn toggle(self) -> Self {
        match self {
            Language::En => Language::Fa,
            Language::Fa => Language::En,
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_false() -> bool {
    false
}

fn default_failover_threshold() -> u32 {
    3
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub language: Language,
    pub interface_mode: InterfaceMode,
    pub tunnel_mode: TunnelMode,
    pub routing_mode: RoutingMode,
    pub rule_priority: RulePriority,
    /// Custom path to `sing-box.exe`; empty uses bundled binary.
    pub singbox_path: String,
    /// IP literal or `"auto"` (uses the physical interface's local DNS for Iranian domains).
    pub direct_dns: String,
    /// Remote resolver IP or DoH host for international domains (sent through proxy).
    pub proxy_dns: String,
    pub proxy_dns_protocol: DnsProtocol,
    /// When true (recommended default), never leaks non-Iranian queries to the ISP DNS.
    pub dns_private: bool,
    pub geoip_url: String,
    pub geosite_url: String,
    pub auto_update_datasets: bool,
    pub log_level: String,
    pub mtu: u32,
    pub proxy_port: u16,
    /// Automatically configure Windows WinINET proxy while connected in Proxy mode.
    pub system_proxy: bool,
    /// Block outbound traffic outside the LoneShield TUN adapter while connected.
    pub kill_switch: bool,
    pub autostart: bool,
    pub minimize_to_tray: bool,
    pub auto_update: bool,
    /// Unified automatic failover when the active relay stops answering.
    #[serde(default = "default_true")]
    pub auto_failover: bool,
    #[serde(default = "default_failover_threshold")]
    pub failover_threshold: u32,
    pub subscription_refresh: RefreshInterval,
    /// Automatically refresh subscriptions and ping all servers when LoneShield opens.
    #[serde(default = "default_true")]
    pub auto_refresh_on_startup: bool,
    /// Automatically connect to the fastest server after startup refresh & ping complete.
    #[serde(default = "default_false")]
    pub auto_connect_on_startup: bool,
    /// Automatically reconnect the active tunnel when Windows wakes from sleep or switches networks.
    #[serde(default = "default_true")]
    pub auto_reconnect_on_network_change: bool,
    /// Per-app split tunneling mode (`all_apps` vs `only_selected` whitelist).
    #[serde(default)]
    pub app_split_mode: AppSplitMode,
    /// Lowercase `.exe` executables routed through the proxy when `app_split_mode == OnlySelected`.
    #[serde(default)]
    pub split_tunnel_apps: Vec<String>,
    /// Executables bypassed before sniffing/DNS hijack in Gaming mode.
    pub games: Vec<String>,
    /// Enable TLS fragmentation globally for TLS-based proxies if not explicitly configured on node.
    pub tls_fragment_default: bool,
    /// Automatically pick the lowest-latency valid server via native sing-box `urltest`.
    pub auto_select_fastest: bool,
    /// Enabled built-in rule pack IDs (`iran_apps`, `adblock`, `ai`, `dev`, `gaming_stores`).
    pub enabled_packs: Vec<String>,
    /// Tracks whether the one-time v3.2 default enablement of `iran_apps` has already run
    /// (so users who explicitly turn it off keep their preference across restarts).
    #[serde(default = "default_false")]
    pub iran_apps_default_applied: bool,
    /// Capture & reject IPv6 outbound traffic in TUN mode so native IPv6 cannot leak outside tunnel.
    pub block_ipv6_leaks: bool,
    /// Expose a local LAN mixed (HTTP + SOCKS5) proxy for phones/consoles on the same Wi-Fi.
    pub lan_share: bool,
    pub lan_port: u16,
    pub lan_auth: bool,
    pub lan_user: String,
    pub lan_password: String,
    /// Register global desktop shortcut `Ctrl+Alt+L` to toggle VPN connect/disconnect.
    pub global_hotkey_enabled: bool,
    /// Dark theme enabled by default; set false for Pearl Violet light theme.
    pub dark_mode: bool,
    /// Latency test method (`real_delay` HTTP 204 via proxy tunnel vs `tcp` direct TCPing).
    pub ping_mode: PingMode,
    /// HTTP 204 target URL used for Real Delay & urltest probes (default Cloudflare generate_204).
    pub ping_test_url: String,
}

impl AppSettings {
    /// Upgrades untouched legacy defaults from older LoneShield versions while strictly
    /// preserving any user-customized URLs or explicit pack opt-outs.
    pub fn migrate_legacy_defaults(&mut self) -> bool {
        let mut changed = false;
        if self
            .geoip_url
            .trim()
            .eq_ignore_ascii_case(LEGACY_META_GEOIP_URL)
        {
            self.geoip_url = DEFAULT_GEOIP_URL.to_string();
            changed = true;
        }
        if self
            .geosite_url
            .trim()
            .eq_ignore_ascii_case(LEGACY_META_GEOSITE_URL)
        {
            self.geosite_url = DEFAULT_GEOSITE_URL.to_string();
            changed = true;
        }
        if !self.iran_apps_default_applied {
            if !self.enabled_packs.iter().any(|p| p == "iran_apps") {
                self.enabled_packs.insert(0, "iran_apps".to_string());
            }
            self.iran_apps_default_applied = true;
            changed = true;
        }
        changed
    }

    /// Clamps numeric bounds and trims/normalizes all string & list settings.
    pub fn clamp_and_normalize(&mut self) {
        self.mtu = self.mtu.clamp(1280, 9000);
        self.proxy_port = self.proxy_port.max(1024);
        self.lan_port = self.lan_port.max(1024);
        self.failover_threshold = self.failover_threshold.clamp(1, 20);
        let trimmed_ping = self.ping_test_url.trim();
        if trimmed_ping.is_empty() {
            self.ping_test_url = DEFAULT_PING_URL.to_string();
        } else if trimmed_ping.len() != self.ping_test_url.len() {
            self.ping_test_url = trimmed_ping.to_string();
        }
        if self.geoip_url.trim().is_empty() {
            self.geoip_url = DEFAULT_GEOIP_URL.to_string();
        } else {
            self.geoip_url = self.geoip_url.trim().to_string();
        }
        if self.geosite_url.trim().is_empty() {
            self.geosite_url = DEFAULT_GEOSITE_URL.to_string();
        } else {
            self.geosite_url = self.geosite_url.trim().to_string();
        }
        let dd = self.direct_dns.trim();
        if dd.is_empty()
            || (!dd.eq_ignore_ascii_case(AUTO_DNS) && dd.parse::<IpAddr>().is_err())
        {
            self.direct_dns = AUTO_DNS.to_string();
        } else {
            self.direct_dns = dd.to_string();
        }
        if self.proxy_dns.trim().is_empty() {
            self.proxy_dns = "1.1.1.1".to_string();
        } else {
            self.proxy_dns = self.proxy_dns.trim().to_string();
        }
        if !matches!(
            self.log_level.trim().to_ascii_lowercase().as_str(),
            "trace" | "debug" | "info" | "warn" | "error" | "fatal" | "panic"
        ) {
            self.log_level = "info".to_string();
        } else {
            self.log_level = self.log_level.trim().to_ascii_lowercase();
        }
        let mut clean_games: Vec<String> = self
            .games
            .iter()
            .filter_map(|g| normalize_program_name(g).ok())
            .collect();
        clean_games.sort();
        clean_games.dedup();
        self.games = clean_games;

        let mut clean_split: Vec<String> = self
            .split_tunnel_apps
            .iter()
            .filter_map(|a| normalize_program_name(a).ok())
            .collect();
        clean_split.sort();
        clean_split.dedup();
        self.split_tunnel_apps = clean_split;
    }

    /// Returns a comparable signature of the active LAN sharing config, or `None` when disabled.
    pub fn lan_config_signature(&self) -> Option<String> {
        if !self.lan_share {
            return None;
        }
        Some(format!(
            "{}:{}:{}:{}",
            self.lan_port, self.lan_auth, self.lan_user, self.lan_password
        ))
    }
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            language: Language::En,
            interface_mode: InterfaceMode::Simple,
            tunnel_mode: TunnelMode::Vpn,
            routing_mode: RoutingMode::Smart,
            rule_priority: RulePriority::AfterIran,
            singbox_path: String::new(),
            direct_dns: AUTO_DNS.to_string(),
            proxy_dns: "1.1.1.1".to_string(),
            proxy_dns_protocol: DnsProtocol::Tls,
            dns_private: true,
            geoip_url: DEFAULT_GEOIP_URL.to_string(),
            geosite_url: DEFAULT_GEOSITE_URL.to_string(),
            auto_update_datasets: true,
            log_level: "info".to_string(),
            mtu: 9000,
            proxy_port: 10808,
            system_proxy: true,
            kill_switch: false,
            autostart: false,
            minimize_to_tray: true,
            auto_update: false,
            auto_failover: true,
            failover_threshold: 3,
            subscription_refresh: RefreshInterval::Hours6,
            auto_refresh_on_startup: true,
            auto_connect_on_startup: false,
            auto_reconnect_on_network_change: true,
            app_split_mode: AppSplitMode::AllApps,
            split_tunnel_apps: Vec::new(),
            games: Vec::new(),
            tls_fragment_default: false,
            auto_select_fastest: false,
            enabled_packs: vec!["iran_apps".to_string()],
            iran_apps_default_applied: true,
            block_ipv6_leaks: true,
            lan_share: false,
            lan_port: 10809,
            lan_auth: true,
            lan_user: "loneshield".to_string(),
            lan_password: String::new(),
            global_hotkey_enabled: true,
            dark_mode: true,
            ping_mode: PingMode::RealDelay,
            ping_test_url: DEFAULT_PING_URL.to_string(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DayTraffic {
    pub day: String,
    pub direct_up: u64,
    pub direct_down: u64,
    pub proxy_up: u64,
    pub proxy_down: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct PersistedState {
    pub version: u32,
    pub servers: Vec<ServerNode>,
    pub subscriptions: Vec<Subscription>,
    pub removed_server_ids: Vec<String>,
    pub rules: Vec<RoutingRule>,
    pub settings: AppSettings,
    pub active_server_id: Option<String>,
    pub traffic_history: Vec<DayTraffic>,
}

impl PersistedState {
    /// Sanitizes loaded or restored state: clamps settings, normalizes rules & app lists,
    /// trims/validates servers and subscription URLs, and repairs dangling active server pointers.
    pub fn sanitize(&mut self) {
        self.settings.clamp_and_normalize();
        self.servers.retain_mut(|s| {
            s.server = s.server.trim().to_string();
            s.name = s.name.trim().to_string();
            s.validate().is_ok()
        });
        self.subscriptions.retain_mut(|sub| {
            sub.url = sub.url.trim().to_string();
            url::Url::parse(&sub.url)
                .ok()
                .is_some_and(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some())
        });
        self.rules = std::mem::take(&mut self.rules)
            .into_iter()
            .filter_map(|r| r.normalize().ok())
            .collect();
        if let Some(active) = &self.active_server_id {
            if !self.servers.iter().any(|s| &s.id == active) {
                self.active_server_id = self.servers.first().map(|s| s.id.clone());
            }
        } else {
            self.active_server_id = self.servers.first().map(|s| s.id.clone());
        }
    }
}

impl Default for PersistedState {
    fn default() -> Self {
        Self {
            version: STATE_SCHEMA_VERSION,
            servers: Vec::new(),
            subscriptions: Vec::new(),
            removed_server_ids: Vec::new(),
            rules: Vec::new(),
            settings: AppSettings::default(),
            active_server_id: None,
            traffic_history: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn program_name_normalization() {
        assert_eq!(
            normalize_program_name(r"C:\Program Files\Google\Chrome.EXE").unwrap(),
            "chrome.exe"
        );
        #[cfg(windows)]
        assert!(normalize_program_name("not-an-exe").is_err());
        #[cfg(not(windows))]
        {
            assert_eq!(normalize_program_name("/usr/bin/Firefox").unwrap(), "firefox");
            assert!(normalize_program_name("bad name").is_err());
        }
        assert!(normalize_program_name("bad*name.exe").is_err());
    }

    #[test]
    fn rule_normalization_clears_program_for_process_rule() {
        let rule = RoutingRule {
            id: String::new(),
            kind: RuleKind::ProcessName,
            value: "Discord.EXE".into(),
            action: RuleAction::Proxy,
            enabled: true,
            program: Some("chrome.exe".into()),
        }
        .normalize()
        .unwrap();
        assert_eq!(rule.value, "discord.exe");
        assert!(rule.program.is_none());
        assert!(!rule.id.is_empty());
    }

    #[test]
    fn server_identity_ignores_name_and_id() {
        let a = ServerNode {
            id: "1".into(),
            name: "Alpha".into(),
            server: "Example.COM".into(),
            port: 443,
            protocol: ProtocolConfig::Trojan {
                password: "secret".into(),
            },
            transport: TransportConfig::Tcp,
            tls: TlsConfig {
                enabled: true,
                server_name: Some("example.com".into()),
                ..Default::default()
            },
            subscription_id: None,
            favorite: false,
            created_at: 100,
        };
        let mut b = a.clone();
        b.id = "2".into();
        b.name = "Beta".into();
        b.server = "example.com".into();
        b.created_at = 200;
        assert_eq!(a.identity_key(), b.identity_key());
    }

    #[test]
    fn legacy_direct_routing_mode_deserializes_to_smart() {
        let mode: RoutingMode = serde_json::from_str("\"direct\"").unwrap();
        assert_eq!(mode, RoutingMode::Smart);
        let pw = generate_lan_password();
        assert_eq!(pw.len(), 10);
        assert!(pw.chars().all(|c| c.is_ascii_alphanumeric()));
    }

    #[test]
    fn legacy_settings_migrate_to_chocolate4u_and_enable_iran_apps_once() {
        let legacy_json = serde_json::json!({
            "geoipUrl": LEGACY_META_GEOIP_URL,
            "geositeUrl": LEGACY_META_GEOSITE_URL,
            "enabledPacks": ["adblock"]
        });
        let mut s: AppSettings = serde_json::from_value(legacy_json).unwrap();
        assert!(!s.iran_apps_default_applied);
        assert!(s.migrate_legacy_defaults());
        assert_eq!(s.geoip_url, DEFAULT_GEOIP_URL);
        assert_eq!(s.geosite_url, DEFAULT_GEOSITE_URL);
        assert!(s.enabled_packs.iter().any(|p| p == "iran_apps"));
        assert!(s.enabled_packs.iter().any(|p| p == "adblock"));
        assert!(s.iran_apps_default_applied);

        // User explicitly disables iran_apps -> subsequent migrations must NOT re-enable it.
        s.enabled_packs.retain(|p| p != "iran_apps");
        assert!(!s.migrate_legacy_defaults());
        assert!(!s.enabled_packs.iter().any(|p| p == "iran_apps"));

        // Custom dataset URLs must never be overwritten.
        let custom_json = serde_json::json!({
            "geoipUrl": "https://example.com/my-geoip.srs",
            "geositeUrl": "https://example.com/my-geosite.srs",
            "iranAppsDefaultApplied": true,
            "enabledPacks": []
        });
        let mut custom: AppSettings = serde_json::from_value(custom_json).unwrap();
        assert!(!custom.migrate_legacy_defaults());
        assert_eq!(custom.geoip_url, "https://example.com/my-geoip.srs");
        assert_eq!(custom.geosite_url, "https://example.com/my-geosite.srs");
    }

    #[test]
    fn subscription_expire_handles_seconds_and_13_digit_milliseconds() {
        let past_sec = Subscription {
            expire: Some(1_600_000_000),
            ..Default::default()
        };
        assert!(past_sec.is_expired());
        let past_ms = Subscription {
            expire: Some(1_600_000_000_000),
            ..Default::default()
        };
        assert!(past_ms.is_expired());
        let future_ms = Subscription {
            expire: Some(4_102_444_800_000), // year 2100 in ms
            ..Default::default()
        };
        assert!(!future_ms.is_expired());
    }

    #[test]
    fn rule_normalization_handles_userinfo_ipv6_control_chars_and_settings_clamp() {
        let userinfo = RoutingRule {
            id: "u1".into(),
            kind: RuleKind::Domain,
            value: "https://user:secret@sub.example.com:8443/path?x=1".into(),
            action: RuleAction::Direct,
            enabled: true,
            program: None,
        }
        .normalize()
        .unwrap();
        assert_eq!(userinfo.value, "sub.example.com");

        let bare_userinfo = RoutingRule {
            id: "u2".into(),
            kind: RuleKind::DomainSuffix,
            value: "user:pass@example.org".into(),
            action: RuleAction::Proxy,
            enabled: true,
            program: None,
        }
        .normalize()
        .unwrap();
        assert_eq!(bare_userinfo.value, "example.org");

        // IPv6 literals must be rejected by Domain rules instead of truncating to "2001".
        let ipv6_in_domain = RoutingRule {
            id: "u3".into(),
            kind: RuleKind::Domain,
            value: "2001:db8::1".into(),
            action: RuleAction::Direct,
            enabled: true,
            program: None,
        };
        assert!(ipv6_in_domain.normalize().is_err());

        // Control chars in process names must be rejected.
        assert!(normalize_program_name("evil\napp.exe").is_err());
        assert!(normalize_program_name("evil\0app.exe").is_err());

        // Settings clamping fixes out-of-bounds persisted values.
        let mut s = AppSettings {
            mtu: 0,
            proxy_port: 80,
            lan_port: 0,
            failover_threshold: 99,
            direct_dns: "https://1.1.1.1/dns-query".into(),
            ..Default::default()
        };
        s.clamp_and_normalize();
        assert_eq!(s.mtu, 1280);
        assert_eq!(s.proxy_port, 1024);
        assert_eq!(s.lan_port, 1024);
        assert_eq!(s.failover_threshold, 20);
        assert_eq!(s.direct_dns, AUTO_DNS);
    }
}
