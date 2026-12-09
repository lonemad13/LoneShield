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
    /// For a Proxy rule: which server carries it. `None` is the active (default) server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via: Option<Via>,
}

/// The server a Proxy rule uses.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case", tag = "type", content = "id")]
pub enum Via {
    /// One server (`Profile::id`).
    Server(String),
    /// A server group (`ServerGroup::id`): failover, automatic or fixed, as the group says.
    Group(String),
    /// Automatic selection among all servers, by measured quality.
    Auto,
}

/// How a group picks its active member.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum GroupStrategy {
    /// The first healthy member in priority order; back to a higher one once it is healthy again.
    #[default]
    Failover,
    /// The member with the best measured quality, switching only for a clear, lasting gain.
    Auto,
    /// Always the preferred member.
    Fixed,
}

impl GroupStrategy {
    pub fn label(self) -> &'static str {
        match self {
            GroupStrategy::Failover => "Failover",
            GroupStrategy::Auto => "Automatic",
            GroupStrategy::Fixed => "Fixed priority",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ServerGroup {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Server ids, highest priority first.
    pub members: Vec<String>,
    #[serde(default)]
    pub strategy: GroupStrategy,
    /// Used first (and always, with Fixed). Defaults to the first member.
    #[serde(default)]
    pub preferred: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Seconds between health checks of the members while connected.
    #[serde(default = "default_check_secs")]
    pub check_secs: u32,
    /// Failed checks in a row before the active member is left.
    #[serde(default = "default_fail_threshold")]
    pub fail_threshold: u32,
    /// Good checks in a row before switching back to a higher-priority member.
    #[serde(default = "default_recover_threshold")]
    pub recover_threshold: u32,
}

fn default_check_secs() -> u32 {
    60
}
fn default_fail_threshold() -> u32 {
    3
}
fn default_recover_threshold() -> u32 {
    3
}

/// A collection of rules installed as one unit.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RulePack {
    /// Unique, stable identifier, e.g. "loneshield.development".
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
    pub rules: Vec<CustomRule>,
    #[serde(default)]
    pub dependencies: Vec<String>,
    /// Local choices, never part of a shared file.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Which server carries this pack's Proxy rules (local choice).
    #[serde(default)]
    pub via: Option<Via>,
    /// Where updates come from: a source id, or "builtin".
    #[serde(default)]
    pub source: Option<String>,
    /// The version before the last update, for rollback.
    #[serde(default)]
    pub previous: Option<Box<RulePack>>,
    #[serde(default)]
    pub installed_at: u64,
}

/// A trusted place to get rule packs: an HTTPS URL of an index file.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PackSource {
    pub id: String,
    pub name: String,
    pub url: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub last_refreshed: Option<u64>,
    #[serde(default)]
    pub last_error: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
#[serde(default)]
pub struct AnalyticsSettings {
    pub enabled: bool,
    /// Days of daily per-app history kept.
    pub retention_days: u32,
    /// Notify when one app uses more than this many MB in a day (0 = off).
    pub app_daily_mb: u64,
    /// Notify when all traffic in a day exceeds this many MB (0 = off).
    pub total_daily_mb: u64,
    /// Notify when an app suddenly uses far more bandwidth than usual.
    pub spike_alerts: bool,
}

impl Default for AnalyticsSettings {
    fn default() -> Self {
        AnalyticsSettings { enabled: true, retention_days: 30, app_daily_mb: 0, total_daily_mb: 0, spike_alerts: false }
    }
}

/// An upload limit for one program, enforced by a Windows QoS policy.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BandwidthLimit {
    /// Exe name, e.g. "chrome.exe".
    pub program: String,
    /// Kilobits per second.
    pub upload_kbps: u32,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
#[serde(default)]
pub struct BackupSettings {
    pub auto: bool,
    /// Days between automatic backups.
    pub every_days: u32,
    /// Automatic backups kept; older ones are deleted.
    pub keep: u32,
    /// Folder for automatic backups (empty: "LoneShield Backups" in Documents).
    pub folder: String,
    /// Also back up before a restore, a rule pack update or deleting a profile.
    pub before_changes: bool,
    /// The key derived from the backup password, protected with DPAPI (base64). The password
    /// itself is never stored.
    pub key: Option<String>,
    /// Salt the key was derived with (base64).
    pub salt: Option<String>,
    pub last_auto: Option<u64>,
}

fn default_true() -> bool {
    true
}

fn default_failed_checks() -> u32 {
    3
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
    /// Like Vpn, but the listed games bypass LoneShield completely (no sniffing, no DNS capture).
    Gaming,
    /// No TUN: a local SOCKS5/HTTP proxy with the same routing, for apps set up to use it.
    Proxy,
}

impl Mode {
    pub fn uses_tun(self) -> bool {
        !matches!(self, Mode::Proxy)
    }
}

/// How much of LoneShield's feature set the main interface exposes.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InterfaceMode {
    /// Connection, server selection and essential settings only.
    #[default]
    Simple,
    /// Full navigation and all diagnostics, routing and monitoring tools.
    Advanced,
}

/// How destinations are routed when a tunnel is active.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RoutingMode {
    /// Iranian destinations direct; other destinations use the selected server.
    #[default]
    Smart,
    /// All public destinations use the selected server.
    ViaServer,
    /// No destinations use the proxy server.
    Direct,
}

/// How often subscriptions are refreshed while LoneShield is running.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SubscriptionInterval {
    ThirtyMinutes,
    OneHour,
    ThreeHours,
    #[default]
    SixHours,
    TwelveHours,
    TwentyFourHours,
    Off,
}

impl SubscriptionInterval {
    pub fn seconds(self) -> Option<u64> {
        match self {
            SubscriptionInterval::ThirtyMinutes => Some(30 * 60),
            SubscriptionInterval::OneHour => Some(60 * 60),
            SubscriptionInterval::ThreeHours => Some(3 * 60 * 60),
            SubscriptionInterval::SixHours => Some(6 * 60 * 60),
            SubscriptionInterval::TwelveHours => Some(12 * 60 * 60),
            SubscriptionInterval::TwentyFourHours => Some(24 * 60 * 60),
            SubscriptionInterval::Off => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SubscriptionInterval::ThirtyMinutes => "30 minutes",
            SubscriptionInterval::OneHour => "1 hour",
            SubscriptionInterval::ThreeHours => "3 hours",
            SubscriptionInterval::SixHours => "6 hours",
            SubscriptionInterval::TwelveHours => "12 hours",
            SubscriptionInterval::TwentyFourHours => "24 hours",
            SubscriptionInterval::Off => "Off",
        }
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
    /// Interface density. Old settings files start in the simpler view.
    #[serde(default)]
    pub interface_mode: InterfaceMode,
    /// How destinations use the proxy server.
    #[serde(default)]
    pub routing_mode: RoutingMode,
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
    /// Automatically switch to the fastest reachable profile when the active relay fails.
    #[serde(default = "default_true")]
    pub auto_failover: bool,
    /// Consecutive failed relay checks before automatic failover.
    #[serde(default = "default_failed_checks")]
    pub failed_checks_before_switching: u32,
    /// How traffic is captured: system-wide TUN (VPN, Gaming) or a local proxy only.
    pub mode: Mode,
    /// Gaming mode: programs (exe names) that bypass LoneShield completely.
    pub games: Vec<String>,
    /// Proxy mode: local SOCKS5 and HTTP port on 127.0.0.1.
    pub proxy_port: u16,
    /// Download and install new releases at startup (only while disconnected).
    pub auto_update: bool,
    /// Subscription refresh cadence; `Off` disables scheduled refreshes.
    #[serde(default)]
    pub subscription_refresh_interval: SubscriptionInterval,
    /// Keep the app running in the system tray when its window is closed.
    #[serde(default = "default_true")]
    pub minimize_to_tray: bool,
    /// Global keyboard shortcuts (work while LoneShield is in the background).
    pub hotkeys: Vec<Hotkey>,
    /// Actions offered in the Quick Actions palette and the tray menu.
    pub quick_actions: Vec<QuickAction>,
    /// Which events show a Windows notification.
    pub notifications: Notifications,
    /// The floating bubble: shown, its opacity (percent) while the pointer is elsewhere, and
    /// where it was left on the screen.
    pub bubble: bool,
    pub bubble_opacity: u8,
    pub bubble_pos: Option<(f32, f32)>,
    /// Intelligence: when the connected server stops answering, reconnect through the
    /// recommended server (only one with fresh measurements). Off unless the user turns it on.
    pub auto_switch_server: bool,
    /// Doctor: after an unexpected drop, reconnect once on the same server.
    pub auto_reconnect: bool,
    /// Live Network Map: show only the registrable part of destination names.
    pub mask_destinations: bool,
    pub analytics: AnalyticsSettings,
    pub bandwidth_limits: Vec<BandwidthLimit>,
    pub backup: BackupSettings,
    /// DNS resolvers you keep and test (Smart DNS).
    pub dns_resolvers: Vec<crate::dnsintel::Resolver>,
    /// With direct DNS on "auto": use the best tested Iranian resolver instead of the router's.
    pub dns_auto_direct: bool,
    /// Never ask the direct (ISP) resolver about non-Iranian names. More private; Iranian
    /// services on non-.ir domains may then get foreign addresses.
    pub dns_private: bool,
    /// LAN sharing: other devices on this network use LoneShield through `lan_port`.
    pub lan_share: bool,
    pub lan_port: u16,
    /// Ask devices for `lan_user` / `lan_password` (phones' Wi-Fi proxy settings cannot send one).
    pub lan_auth: bool,
    pub lan_user: String,
    pub lan_password: String,
    /// Sidebar sections left open.
    pub nav_open: Vec<String>,
    /// Pages pinned at the top of the sidebar.
    pub nav_pins: Vec<String>,
}

/// What a quick action, hotkey or tray entry does.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum QuickAction {
    ToggleConnection,
    ShowWindow,
    OpenQuickActions,
    NextProfile,
    ToggleGamingMode,
    ToggleProxyMode,
    OpenServers,
    UseRecommendedServer,
    RunDoctor,
    RunDiagnostics,
    OpenNetworkMap,
    MiniMode,
    FloatingBubble,
}

impl QuickAction {
    pub const ALL: [QuickAction; 13] = [
        QuickAction::ToggleConnection,
        QuickAction::ShowWindow,
        QuickAction::OpenQuickActions,
        QuickAction::NextProfile,
        QuickAction::ToggleGamingMode,
        QuickAction::ToggleProxyMode,
        QuickAction::OpenServers,
        QuickAction::UseRecommendedServer,
        QuickAction::RunDoctor,
        QuickAction::RunDiagnostics,
        QuickAction::OpenNetworkMap,
        QuickAction::MiniMode,
        QuickAction::FloatingBubble,
    ];

    pub fn label(self) -> &'static str {
        match self {
            QuickAction::ToggleConnection => "Connect / Disconnect",
            QuickAction::ShowWindow => "Open LoneShield",
            QuickAction::OpenQuickActions => "Open Quick Actions",
            QuickAction::NextProfile => "Switch to the next profile",
            QuickAction::ToggleGamingMode => "Turn Gaming mode on or off",
            QuickAction::ToggleProxyMode => "Turn Proxy mode on or off",
            QuickAction::OpenServers => "Choose a server",
            QuickAction::UseRecommendedServer => "Use the recommended server",
            QuickAction::RunDoctor => "Run LoneShield Doctor",
            QuickAction::RunDiagnostics => "Run network diagnostics",
            QuickAction::OpenNetworkMap => "Open the Live Network Map",
            QuickAction::MiniMode => "Open mini mode",
            QuickAction::FloatingBubble => "Show or hide the floating bubble",
        }
    }
}

/// A global shortcut, written as CPUI shortcut text: "ctrl-alt-r".
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Hotkey {
    pub action: QuickAction,
    pub keys: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
#[serde(default)]
pub struct Notifications {
    pub connected: bool,
    pub interrupted: bool,
    pub profile_switched: bool,
    pub server_changed: bool,
    pub recovery: bool,
    pub usage: bool,
}

impl Default for Notifications {
    fn default() -> Self {
        Notifications { connected: true, interrupted: true, profile_switched: true, server_changed: true, recovery: true, usage: true }
    }
}

pub fn default_hotkeys() -> Vec<Hotkey> {
    vec![
        Hotkey { action: QuickAction::ToggleConnection, keys: "ctrl-alt-r".into(), enabled: true },
        Hotkey { action: QuickAction::OpenQuickActions, keys: "ctrl-alt-q".into(), enabled: true },
        Hotkey { action: QuickAction::NextProfile, keys: "ctrl-alt-p".into(), enabled: true },
        Hotkey { action: QuickAction::MiniMode, keys: "ctrl-alt-m".into(), enabled: true },
        Hotkey { action: QuickAction::ShowWindow, keys: "ctrl-alt-o".into(), enabled: false },
    ]
}

pub fn default_quick_actions() -> Vec<QuickAction> {
    vec![
        QuickAction::ToggleConnection,
        QuickAction::NextProfile,
        QuickAction::UseRecommendedServer,
        QuickAction::ToggleGamingMode,
        QuickAction::RunDoctor,
        QuickAction::OpenNetworkMap,
        QuickAction::MiniMode,
    ]
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            interface_mode: InterfaceMode::Simple,
            routing_mode: RoutingMode::Smart,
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
            auto_failover: true,
            failed_checks_before_switching: 3,
            mode: Mode::Vpn,
            games: Vec::new(),
            proxy_port: 10808,
            auto_update: false,
            subscription_refresh_interval: SubscriptionInterval::SixHours,
            minimize_to_tray: true,
            hotkeys: default_hotkeys(),
            bubble: false,
            bubble_opacity: 45,
            bubble_pos: None,
            quick_actions: default_quick_actions(),
            notifications: Notifications::default(),
            auto_switch_server: false,
            auto_reconnect: false,
            mask_destinations: false,
            analytics: AnalyticsSettings::default(),
            bandwidth_limits: Vec::new(),
            backup: BackupSettings { every_days: 7, keep: 5, before_changes: true, ..Default::default() },
            dns_resolvers: crate::dnsintel::defaults(),
            dns_auto_direct: false,
            dns_private: false,
            lan_share: false,
            lan_port: 10809,
            lan_auth: true,
            lan_user: "loneshield".into(),
            lan_password: String::new(),
            nav_open: ["connection", "routing", "monitoring", "network", "health", "app"].iter().map(|s| s.to_string()).collect(),
            nav_pins: Vec::new(),
        }
    }
}

/// The usage scenario a profile was made for. Intelligence weighs servers by it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[serde(rename_all = "snake_case")]
pub enum ProfileKind {
    #[default]
    General,
    Gaming,
    Development,
    Privacy,
    Custom,
}

impl ProfileKind {
    pub fn label(self) -> &'static str {
        match self {
            ProfileKind::General => "General",
            ProfileKind::Gaming => "Gaming",
            ProfileKind::Development => "Development",
            ProfileKind::Privacy => "Privacy",
            ProfileKind::Custom => "Custom",
        }
    }
}

/// A LoneShield profile: one usage scenario with its own server, mode, rules, DNS and behaviour.
/// (Not to be confused with [`Profile`], which is one server configuration.)
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UsageProfile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub kind: ProfileKind,
    /// Built-in profiles can be edited and reset, not deleted.
    #[serde(default)]
    pub builtin: bool,
    /// Server (`Profile::id`) this profile connects through.
    #[serde(default)]
    pub server_id: Option<String>,
    #[serde(default)]
    pub mode: Mode,
    #[serde(default)]
    pub games: Vec<String>,
    #[serde(default = "default_proxy_port")]
    pub proxy_port: u16,
    #[serde(default)]
    pub rules: Vec<CustomRule>,
    #[serde(default = "default_priority")]
    pub rule_priority: RulePriority,
    #[serde(default = "default_direct_dns")]
    pub direct_dns: String,
    #[serde(default = "default_proxy_dns")]
    pub proxy_dns: String,
    #[serde(default = "default_dns_type")]
    pub proxy_dns_type: DnsProxyType,
    #[serde(default)]
    pub ipv6: bool,
    #[serde(default)]
    pub kill_switch: bool,
    #[serde(default = "default_mtu")]
    pub mtu: u32,
    #[serde(default)]
    pub auto_switch_server: bool,
    #[serde(default)]
    pub auto_reconnect: bool,
    /// Keep non-Iranian names away from the direct resolver.
    #[serde(default)]
    pub dns_private: bool,
    /// Rule packs enabled in this profile (`None`: profiles made before packs existed).
    #[serde(default)]
    pub enabled_packs: Option<Vec<String>>,
    #[serde(default)]
    pub created_at: u64,
    #[serde(default)]
    pub last_used: Option<u64>,
}

fn default_proxy_port() -> u16 {
    10808
}
fn default_priority() -> RulePriority {
    RulePriority::AfterIran
}
fn default_direct_dns() -> String {
    Settings::default().direct_dns
}
fn default_proxy_dns() -> String {
    Settings::default().proxy_dns
}
fn default_dns_type() -> DnsProxyType {
    DnsProxyType::Tls
}
fn default_mtu() -> u32 {
    9000
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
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
    /// Usage and expiry parsed from `subscription-userinfo`.
    #[serde(default)]
    pub upload: Option<u64>,
    #[serde(default)]
    pub download: Option<u64>,
    #[serde(default)]
    pub total: Option<u64>,
    /// Unix time in seconds, as supplied by the provider.
    #[serde(default)]
    pub expire: Option<u64>,
    /// Failed refresh attempts, used to back off without repeatedly hitting dead URLs.
    #[serde(default)]
    pub failed_updates: u32,
    #[serde(default)]
    pub retry_after: Option<u64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Persisted {
    #[serde(default)]
    pub profiles: Vec<Profile>,
    #[serde(default)]
    pub subscriptions: Vec<Subscription>,
    /// Subscription profiles removed by a provider but retained until the active tunnel stops.
    #[serde(default)]
    pub removed_profiles: Vec<String>,
    #[serde(default)]
    pub rules: Vec<CustomRule>,
    #[serde(default)]
    pub settings: Settings,
    #[serde(default)]
    pub active_profile_id: Option<String>,
    /// Traffic per local day, kept for the last 60 days.
    #[serde(default)]
    pub traffic_history: Vec<DayTraffic>,
    /// LoneShield profiles (usage scenarios). Seeded with the built-in ones on first start.
    #[serde(default)]
    pub usage_profiles: Vec<UsageProfile>,
    #[serde(default)]
    pub active_usage_profile: Option<String>,
    /// Applied at start-up, while disconnected.
    #[serde(default)]
    pub default_usage_profile: Option<String>,
    /// Servers connected through most recently, newest first (ids, at most eight).
    #[serde(default)]
    pub recent_servers: Vec<String>,
    #[serde(default)]
    pub server_groups: Vec<ServerGroup>,
    #[serde(default)]
    pub rule_packs: Vec<RulePack>,
    #[serde(default)]
    pub pack_sources: Vec<PackSource>,
    /// Networks this PC has been on (ISP intelligence).
    #[serde(default)]
    pub networks: Vec<crate::netid::NetworkProfile>,
}

impl Persisted {
    /// The rules the routing engine uses: your own rules, then the rules of enabled packs in
    /// install order, each pack's Proxy rules carried by the server the pack was set to use.
    /// A rule exactly equal to an earlier one is left out.
    pub fn effective_rules(&self) -> Vec<(CustomRule, RuleOrigin)> {
        let mut out: Vec<(CustomRule, RuleOrigin)> = self.rules.iter().cloned().map(|r| (r, RuleOrigin::User)).collect();
        for pack in self.rule_packs.iter().filter(|p| p.enabled) {
            for r in &pack.rules {
                let mut r = r.clone();
                if r.action == RouteAction::Proxy && r.via.is_none() {
                    r.via = pack.via.clone();
                }
                let dup = out.iter().any(|(x, _)| x.kind == r.kind && x.value.eq_ignore_ascii_case(&r.value) && x.program == r.program && x.action == r.action && x.via == r.via && x.enabled == r.enabled);
                if !dup {
                    out.push((r, RuleOrigin::Pack(pack.id.clone(), pack.name.clone())));
                }
            }
        }
        out
    }
}

/// Where an engine rule came from, for explanations.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub enum RuleOrigin {
    User,
    /// Pack id and name.
    Pack(String, String),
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
