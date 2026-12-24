//! Cross-platform OS abstraction layer for Windows and Linux.
//! Shared security primitives (SSRF-safe redirect policy, SHA-256 verified auto-updater) live here,
//! while native Win32/WFP/WinINET/DPAPI and Linux/nftables/GSettings/procfs backends live in
//! `windows/` and `linux/`.

pub mod updater;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

use std::net::IpAddr;
use std::path::Path;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunningApp {
    pub exe: String,
    pub title: String,
}

/// Platform-neutral handle for pinning direct TCPing sockets to the physical NIC while TUN is active.
#[derive(Clone, Debug)]
pub enum PhysicalBind {
    #[cfg(windows)]
    IfIndex(u32),
    #[cfg(target_os = "linux")]
    InterfaceName(String),
}

pub fn resolve_physical_bind(tun_name: &str) -> Option<PhysicalBind> {
    #[cfg(windows)]
    {
        resolve_physical_if_index(tun_name).map(PhysicalBind::IfIndex)
    }
    #[cfg(target_os = "linux")]
    {
        resolve_physical_interface(tun_name).map(PhysicalBind::InterfaceName)
    }
}

pub fn pin_tcp_socket_v4(sock: &tokio::net::TcpSocket, bind: &PhysicalBind) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawSocket;
        let PhysicalBind::IfIndex(if_idx) = bind;
        pin_socket_v4_to_if_index(sock.as_raw_socket(), *if_idx)
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::fd::AsRawFd;
        let PhysicalBind::InterfaceName(iface) = bind;
        pin_socket_to_interface(sock.as_raw_fd(), iface)
    }
}

/// Platform binary filename for the bundled `sing-box` core.
pub const fn singbox_binary_name() -> &'static str {
    #[cfg(windows)]
    {
        "sing-box.exe"
    }
    #[cfg(not(windows))]
    {
        "sing-box"
    }
}

/// Platform TUN interface name (Linux `IFNAMSIZ` convention is lowercase <= 15 chars).
pub const fn tun_adapter_name() -> &'static str {
    #[cfg(windows)]
    {
        "LoneShield"
    }
    #[cfg(not(windows))]
    {
        "loneshield0"
    }
}

/// Applies platform-specific process spawning options (e.g. `CREATE_NO_WINDOW` on Windows).
pub fn configure_tokio_command(cmd: &mut tokio::process::Command) {
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = cmd;
    }
}

/// Returns true if the current environment can configure desktop autostart without failing permissions.
pub fn can_autostart() -> bool {
    #[cfg(windows)]
    {
        is_elevated()
    }
    #[cfg(target_os = "linux")]
    {
        true
    }
}

/// Returns true if the current environment can launch TUN mode (Administrator on Windows,
/// or root / `cap_net_admin` capability on `sing-box` on Linux).
pub fn can_use_tun(singbox_exe: Option<&Path>) -> bool {
    #[cfg(windows)]
    {
        let _ = singbox_exe;
        is_elevated()
    }
    #[cfg(target_os = "linux")]
    {
        is_elevated() || singbox_exe.is_some_and(linux::singbox_has_tun_caps)
    }
}

/// Returns true if the Kill Switch firewall can be engaged (Administrator on Windows,
/// or root / `pkexec` + `nft`/`iptables` on Linux).
pub fn can_use_kill_switch() -> bool {
    #[cfg(windows)]
    {
        is_elevated()
    }
    #[cfg(target_os = "linux")]
    {
        firewall::is_supported()
    }
}

/// Checks whether a redirect target host/IP is unsafe (loopback, link-local, RFC1918/ULA,
/// IPv6 site-local, NAT64 `64:ff9b::/96`, or unspecified).
pub fn is_unsafe_redirect_host(host: &str) -> bool {
    let h = host
        .trim()
        .trim_matches(['[', ']'])
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if h.is_empty() || h == "localhost" || h.ends_with(".localhost") || h.ends_with(".local") {
        return true;
    }
    if let Ok(ip) = h.parse::<IpAddr>() {
        return match ip {
            IpAddr::V4(v4) => {
                let oct = v4.octets();
                v4.is_loopback()
                    || v4.is_private()
                    || v4.is_link_local()
                    || v4.is_unspecified()
                    || v4.is_broadcast()
                    || v4.is_multicast()
                    || oct[0] == 0
                    || (oct[0] == 100 && (oct[1] & 0xC0) == 64)
            }
            IpAddr::V6(v6) => {
                if let Some(v4) = v6.to_ipv4_mapped() {
                    return is_unsafe_redirect_host(&v4.to_string());
                }
                let seg = v6.segments();
                v6.is_loopback()
                    || v6.is_unspecified()
                    || v6.is_multicast()
                    || (seg[0] & 0xfe00) == 0xfc00
                    || (seg[0] & 0xffc0) == 0xfe80
                    || (seg[0] & 0xffc0) == 0xfec0
                    || (seg[0] == 0x0064
                        && seg[1] == 0xff9b
                        && seg[2] == 0
                        && seg[3] == 0
                        && seg[4] == 0
                        && seg[5] == 0)
            }
        };
    }
    false
}

/// Builds a `reqwest::redirect::Policy` blocking HTTPS->HTTP downgrades, SSRF to loopback/LAN/
/// link-local addresses, and excessive redirect hops. When `github_only` is true, permits ONLY
/// HTTPS redirects to `github.com` and `*.githubusercontent.com`.
pub fn safe_redirect_policy(github_only: bool) -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() >= 5 {
            return attempt.error("Too many HTTP redirects");
        }
        let next = attempt.url();
        let next_scheme = next.scheme();
        if next_scheme != "https" && next_scheme != "http" {
            return attempt.error("Refusing redirect to non-HTTP(S) scheme");
        }
        if github_only && next_scheme != "https" {
            return attempt.error("Refusing non-HTTPS update redirect");
        }
        if attempt.previous().iter().any(|prev| prev.scheme() == "https") && next_scheme != "https"
        {
            return attempt.error("Refusing HTTPS-to-HTTP redirect downgrade");
        }
        let Some(host) = next.host_str() else {
            return attempt.error("Refusing redirect without host");
        };
        if is_unsafe_redirect_host(host) {
            return attempt.error("Refusing redirect to local/private network address");
        }
        if github_only {
            let hl = host.to_ascii_lowercase();
            let ok = hl == "github.com"
                || hl == "api.github.com"
                || hl == "objects.githubusercontent.com"
                || hl == "release-assets.githubusercontent.com"
                || hl.ends_with(".githubusercontent.com");
            if !ok {
                return attempt.error("Refusing update redirect to untrusted host");
            }
        }
        attempt.follow()
    })
}

/// Shared timeout helper for safe external HTTP clients.
#[allow(dead_code)]
pub fn default_http_timeout() -> Duration {
    Duration::from_secs(30)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsafe_redirect_host_blocks_loopback_private_and_link_local() {
        assert!(is_unsafe_redirect_host("localhost"));
        assert!(is_unsafe_redirect_host("localhost."));
        assert!(is_unsafe_redirect_host("foo.localhost."));
        assert!(is_unsafe_redirect_host("127.0.0.1"));
        assert!(is_unsafe_redirect_host("169.254.169.254"));
        assert!(is_unsafe_redirect_host("192.168.1.1"));
        assert!(is_unsafe_redirect_host("10.0.0.1"));
        assert!(is_unsafe_redirect_host("::1"));
        assert!(is_unsafe_redirect_host("::ffff:127.0.0.1"));
        assert!(is_unsafe_redirect_host("fec0::1"));
        assert!(is_unsafe_redirect_host("64:ff9b::127.0.0.1"));
        assert!(!is_unsafe_redirect_host("github.com"));
        assert!(!is_unsafe_redirect_host("1.1.1.1"));
    }
}
