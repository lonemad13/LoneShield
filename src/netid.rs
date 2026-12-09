//! ISP intelligence: which network this PC is on (a stable local key per network), what kind it
//! looks like, its provider when the user allows a lookup, and change notifications from Windows
//! (no polling).
//!
//! Identification is local: the network name Windows shows, the router's hardware address and
//! the adapter. A public-IP lookup (to learn the provider and ASN) is made only when the user
//! turned it on, only while LoneShield is disconnected (otherwise it would show the proxy), and its
//! result stays on this computer.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum NetKind {
    Home,
    Mobile,
    Office,
    Public,
    #[default]
    Custom,
}

impl NetKind {
    pub const ALL: [NetKind; 5] = [NetKind::Home, NetKind::Mobile, NetKind::Office, NetKind::Public, NetKind::Custom];

    pub fn label(self) -> &'static str {
        match self {
            NetKind::Home => "Home broadband",
            NetKind::Mobile => "Mobile data",
            NetKind::Office => "Office network",
            NetKind::Public => "Public Wi-Fi",
            NetKind::Custom => "Other",
        }
    }
}

/// What Windows says about the network carrying the default route.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Identity {
    pub key: String,
    /// Network name (Wi-Fi SSID or "Network 2").
    pub name: String,
    pub adapter: String,
    pub description: String,
    /// "802.11", "802.3", "Wireless WAN"…
    pub media: String,
    pub link_speed: String,
    /// Public | Private | DomainAuthenticated
    pub category: String,
    pub gateway: String,
    pub ipv6: bool,
    /// This PC's IPv4 address on the network.
    #[serde(default)]
    pub ip: String,
}

impl Identity {
    pub fn connection_type(&self) -> &'static str {
        let m = self.media.to_ascii_lowercase();
        if m.contains("wireless wan") {
            "Mobile broadband"
        } else if m.contains("802.11") {
            if matches!(self.gateway.as_str(), "172.20.10.1" | "192.168.43.1" | "192.168.137.1") {
                "Wi-Fi (phone hotspot, by its router address)"
            } else {
                "Wi-Fi"
            }
        } else if m.contains("802.3") {
            "Ethernet"
        } else if m.is_empty() {
            "Unknown"
        } else {
            "Other"
        }
    }

    /// A first guess at the kind; the user can change it.
    pub fn guess_kind(&self) -> NetKind {
        if self.connection_type().contains("hotspot") || self.media.to_ascii_lowercase().contains("wireless wan") {
            NetKind::Mobile
        } else if self.category == "DomainAuthenticated" {
            NetKind::Office
        } else if self.category == "Public" && self.media.contains("802.11") {
            NetKind::Public
        } else if self.category == "Private" {
            NetKind::Home
        } else {
            NetKind::Custom
        }
    }
}

/// A network LoneShield has seen, with the user's choices for it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NetworkProfile {
    pub key: String,
    /// Shown name; starts as Windows' network name.
    pub name: String,
    #[serde(default)]
    pub kind: NetKind,
    /// Provider, from a lookup the user allowed or typed in.
    #[serde(default)]
    pub isp: Option<String>,
    #[serde(default)]
    pub asn: Option<String>,
    #[serde(default)]
    pub isp_from_lookup: bool,
    #[serde(default)]
    pub first_seen: u64,
    #[serde(default)]
    pub last_seen: u64,
    /// LoneShield profile to switch to when this network appears.
    #[serde(default)]
    pub usage_profile: Option<String>,
    #[serde(default)]
    pub identity: Identity,
}

const SCRIPT: &str = r#"$ErrorActionPreference='SilentlyContinue';
$r = Get-NetRoute -DestinationPrefix '0.0.0.0/0' | Where-Object { $_.InterfaceAlias -ne 'LoneShield' -and $_.NextHop -ne '0.0.0.0' } | Sort-Object { $_.RouteMetric + $_.InterfaceMetric } | Select-Object -First 1;
if ($r) {
  $a = Get-NetAdapter -InterfaceIndex $r.InterfaceIndex; $c = Get-NetConnectionProfile -InterfaceIndex $r.InterfaceIndex | Select-Object -First 1;
  $n = Get-NetNeighbor -IPAddress $r.NextHop | Select-Object -First 1;
  $ip = (Get-NetIPAddress -InterfaceIndex $r.InterfaceIndex -AddressFamily IPv4 | Select-Object -First 1).IPAddress;
  $v6 = @(Get-NetIPAddress -InterfaceIndex $r.InterfaceIndex -AddressFamily IPv6 | Where-Object { $_.IPAddress -like '2*' -or $_.IPAddress -like '3*' }).Count;
  [pscustomobject]@{ Alias=[string]$a.Name; Desc=[string]$a.InterfaceDescription; Media=[string]$a.PhysicalMediaType; Speed=[string]$a.LinkSpeed; Name=[string]$c.Name; Category=[string]$c.NetworkCategory; Gateway=[string]$r.NextHop; Mac=[string]$n.LinkLayerAddress; V6=$v6; Ip=[string]$ip } | ConvertTo-Json -Compress
}"#;

pub fn parse_identity(json: &str) -> Option<Identity> {
    let v: serde_json::Value = serde_json::from_str(json.trim()).ok()?;
    let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    let name = s("Name");
    let alias = s("Alias");
    let mac = s("Mac");
    if alias.is_empty() {
        return None;
    }
    // The router's hardware address tells two networks with the same name apart.
    let digest = Sha256::digest(format!("{}|{}|{}", name, mac.to_ascii_lowercase(), alias).as_bytes());
    Some(Identity {
        key: hex::encode(&digest[..8]),
        name: if name.is_empty() { alias.clone() } else { name },
        adapter: alias,
        description: s("Desc"),
        media: s("Media"),
        link_speed: s("Speed"),
        category: s("Category"),
        gateway: s("Gateway"),
        ipv6: v.get("V6").and_then(|x| x.as_u64()).unwrap_or(0) > 0,
        ip: s("Ip"),
    })
}

/// Reads the current network (a PowerShell call: run on change, not on a timer).
pub fn current() -> Option<Identity> {
    crate::system::run_ps(SCRIPT).ok().and_then(|j| parse_identity(&j))
}

/// Calls `on_change` (from a background thread) whenever Windows reports an address or route
/// change. The two waiting threads live as long as LoneShield.
pub fn watch_changes(on_change: impl Fn() + Send + Sync + 'static) {
    use windows::Win32::NetworkManagement::IpHelper::{NotifyAddrChange, NotifyRouteChange};
    let f = std::sync::Arc::new(on_change);
    let a = f.clone();
    let _ = std::thread::Builder::new().name("loneshield-addr-watch".into()).spawn(move || loop {
        // Synchronous form: returns when an IPv4 address changes.
        let r = unsafe { NotifyAddrChange(std::ptr::null_mut(), std::ptr::null()) };
        if r != 0 {
            std::thread::sleep(std::time::Duration::from_secs(30));
        }
        a();
    });
    let _ = std::thread::Builder::new().name("loneshield-route-watch".into()).spawn(move || loop {
        let r = unsafe { NotifyRouteChange(std::ptr::null_mut(), std::ptr::null()) };
        if r != 0 {
            std::thread::sleep(std::time::Duration::from_secs(30));
        }
        f();
    });
}

#[derive(Clone, Debug, Default)]
pub struct IspInfo {
    pub ip: String,
    pub org: String,
    pub asn: Option<String>,
    pub country: String,
}

/// Public IP and provider from ipinfo.io. Only called after the user allowed it.
pub async fn lookup_isp(http: &reqwest::Client) -> Result<IspInfo, String> {
    let v: serde_json::Value = http
        .get("https://ipinfo.io/json")
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await
        .map_err(|e| format!("Lookup failed: {}", e.without_url()))?
        .json()
        .await
        .map_err(|_| "Unexpected answer from ipinfo.io".to_string())?;
    let org = v.get("org").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let (asn, name) = match org.split_once(' ') {
        Some((a, n)) if a.starts_with("AS") => (Some(a.to_string()), n.to_string()),
        _ => (None, org.clone()),
    };
    Ok(IspInfo { ip: v.get("ip").and_then(|x| x.as_str()).unwrap_or("").into(), org: name, asn, country: v.get("country").and_then(|x| x.as_str()).unwrap_or("").into() })
}

/// Updates the list of known networks with the current one; returns its profile and whether it
/// is new.
pub fn remember(list: &mut Vec<NetworkProfile>, id: &Identity) -> (NetworkProfile, bool) {
    let now = crate::model::now_ms();
    if let Some(p) = list.iter_mut().find(|p| p.key == id.key) {
        p.last_seen = now;
        p.identity = id.clone();
        return (p.clone(), false);
    }
    let p = NetworkProfile { key: id.key.clone(), name: id.name.clone(), kind: id.guess_kind(), isp: None, asn: None, isp_from_lookup: false, first_seen: now, last_seen: now, usage_profile: None, identity: id.clone() };
    list.push(p.clone());
    if list.len() > 50 {
        list.sort_by_key(|p| std::cmp::Reverse(p.last_seen));
        list.truncate(50);
    }
    (p, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_is_stable_and_kinds_are_guessed() {
        let j = r#"{"Alias":"Wi-Fi","Desc":"Intel","Media":"Native 802.11","Speed":"866.7 Mbps","Name":"HomeNet","Category":"Private","Gateway":"192.168.1.1","Mac":"AA-BB-CC-00-11-22","V6":0}"#;
        let a = parse_identity(j).unwrap();
        let b = parse_identity(j).unwrap();
        assert_eq!(a.key, b.key);
        assert_eq!(a.guess_kind(), NetKind::Home);
        assert_eq!(a.connection_type(), "Wi-Fi");
        let other = parse_identity(&j.replace("AA-BB", "AA-BC")).unwrap();
        assert_ne!(a.key, other.key, "same name, different router");
        let hotspot = parse_identity(&j.replace("192.168.1.1", "172.20.10.1")).unwrap();
        assert_eq!(hotspot.guess_kind(), NetKind::Mobile);
        let mut list = Vec::new();
        assert!(remember(&mut list, &a).1);
        assert!(!remember(&mut list, &a).1);
        assert!(parse_identity("").is_none());
    }
}
