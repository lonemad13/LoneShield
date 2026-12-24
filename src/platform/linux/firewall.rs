//! Kernel-level Linux `nftables` Kill Switch & `LocalSubnet`-scoped LAN sharing firewall.
//!
//! Uses dedicated atomic `inet` tables (`loneshield_ks` and `loneshield_lan`) loaded in a single
//! kernel transaction via `nft -f -`:
//! - Permits ONLY loopback (`lo`), the LoneShield TUN interface (`loneshield0`), `sing-box`
//!   outbound sockets tagged with `SO_MARK` (`0x1001`), and IPv4 DHCP (`udp sport 68 dport 67`
//!   strictly on broadcast / RFC1918 / link-local).
//! - Drops all other IPv4 & IPv6 outbound traffic at the kernel netfilter output hook.
//! - Uses `pkexec` automatically when the desktop GUI runs unprivileged, or direct `nft` as root.

use crate::platform::{has_adapter_named, is_elevated, LINUX_SINGBOX_MARK};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

const KS_TABLE: &str = "loneshield_ks";
const LAN_TABLE: &str = "loneshield_lan";

fn find_binary(name: &str) -> Option<String> {
    for dir in ["/usr/sbin", "/sbin", "/usr/bin", "/bin"] {
        let p = Path::new(dir).join(name);
        if p.is_file() {
            return Some(p.to_string_lossy().to_string());
        }
    }
    None
}

pub fn is_supported() -> bool {
    let has_nft = find_binary("nft").is_some();
    has_nft && (is_elevated() || find_binary("pkexec").is_some())
}

fn run_nft_script(script: &str) -> Result<(), String> {
    let nft = find_binary("nft")
        .ok_or_else(|| "nftables (`nft`) is required for Linux Kill Switch / LAN firewall".to_string())?;

    let mut cmd = if is_elevated() {
        let mut c = Command::new(&nft);
        c.args(["-f", "-"]);
        c
    } else {
        let pkexec = find_binary("pkexec")
            .ok_or_else(|| "Root privileges or `pkexec` required to configure nftables".to_string())?;
        let mut c = Command::new(pkexec);
        c.args([&nft, "-f", "-"]);
        c
    };

    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to invoke nftables: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(script.as_bytes())
            .map_err(|e| format!("Failed to send nftables ruleset: {e}"))?;
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("nftables wait failed: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if err.is_empty() {
            format!("nft exited with {}", out.status)
        } else {
            err
        })
    }
}

fn table_exists(table: &str) -> bool {
    let Some(nft) = find_binary("nft") else {
        return false;
    };
    if !is_elevated() {
        return false;
    }
    Command::new(nft)
        .args(["list", "table", "inet", table])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Returns true if the Kill Switch marker file exists OR the `inet loneshield_ks` table is active.
pub fn is_active(state_file: &Path) -> bool {
    state_file.exists() || table_exists(KS_TABLE)
}

fn sanitize_ifname(name: &str) -> Result<String, String> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.len() > 15
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    {
        return Err(format!("Invalid TUN interface name for nftables: {name}"));
    }
    Ok(trimmed.to_string())
}

fn build_ks_nft_script(tun_name: &str) -> String {
    format!(
        "add table inet {KS_TABLE}\n\
         flush table inet {KS_TABLE}\n\
         table inet {KS_TABLE} {{\n\
           chain output {{\n\
             type filter hook output priority 0; policy drop;\n\
             oifname \"lo\" accept\n\
             oifname \"{tun_name}\" accept\n\
             meta mark 0x{mark:x} accept\n\
             udp sport 68 udp dport 67 ip daddr {{ 255.255.255.255, 10.0.0.0/8, 172.16.0.0/12, 192.168.0.0/16, 169.254.0.0/16 }} accept\n\
           }}\n\
         }}\n",
        mark = LINUX_SINGBOX_MARK
    )
}

fn build_lan_nft_script(port: u16) -> String {
    format!(
        "add table inet {LAN_TABLE}\n\
         flush table inet {LAN_TABLE}\n\
         table inet {LAN_TABLE} {{\n\
           chain input {{\n\
             type filter hook input priority 0; policy accept;\n\
             ip saddr {{ 10.0.0.0/8, 172.16.0.0/12, 192.168.0.0/16, 169.254.0.0/16 }} tcp dport {port} accept\n\
             ip saddr {{ 10.0.0.0/8, 172.16.0.0/12, 192.168.0.0/16, 169.254.0.0/16 }} udp dport {port} accept\n\
           }}\n\
         }}\n"
    )
}

/// Atomically installs the kernel `nftables` Kill Switch table for `tun_name`.
pub fn enable_kill_switch(
    state_file: &Path,
    _singbox_exe: &Path,
    _loneshield_exe: &Path,
    tun_name: &str,
) -> Result<(), String> {
    let safe_tun = sanitize_ifname(tun_name)?;
    // Wait briefly (up to 2.0s) for sing-box to create the TUN device.
    let mut ready = false;
    for _ in 0..80 {
        if has_adapter_named(&safe_tun) {
            ready = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    if !ready {
        return Err(format!(
            "TUN interface '{safe_tun}' was not ready for Linux Kill Switch"
        ));
    }

    let script = build_ks_nft_script(&safe_tun);
    run_nft_script(&script)?;

    if let Some(dir) = state_file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let marker = serde_json::json!({ "engine": "nftables", "tun": safe_tun });
    let _ = std::fs::write(state_file, marker.to_string());
    Ok(())
}

/// Atomically removes the `inet loneshield_ks` nftables table and marker file.
pub fn disable_kill_switch(state_file: &Path) -> Result<(), String> {
    let script = format!("add table inet {KS_TABLE}\ndelete table inet {KS_TABLE}\n");
    let res = if state_file.exists() || table_exists(KS_TABLE) {
        run_nft_script(&script)
    } else {
        Ok(())
    };
    let _ = std::fs::remove_file(state_file);
    res
}

pub fn allow_lan_port(marker_file: &Path, port: u16) -> Result<(), String> {
    let script = build_lan_nft_script(port);
    run_nft_script(&script)?;
    if let Some(dir) = marker_file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let marker = serde_json::json!({ "engine": "nftables", "port": port });
    let _ = std::fs::write(marker_file, marker.to_string());
    Ok(())
}

pub fn remove_lan_rules(marker_file: &Path) -> Result<(), String> {
    let script = format!("add table inet {LAN_TABLE}\ndelete table inet {LAN_TABLE}\n");
    let res = if marker_file.exists() || table_exists(LAN_TABLE) {
        run_nft_script(&script)
    } else {
        Ok(())
    };
    let _ = std::fs::remove_file(marker_file);
    res
}

/// Applies Kill Switch and/or LAN nftables rules in one batch (minimizing pkexec prompts to 1!).
pub fn apply_connect_rules(
    ks: Option<(&Path, &Path, &Path, &str)>,
    lan: Option<(&Path, u16, Option<&Path>)>,
) -> (Result<bool, String>, Result<bool, String>) {
    match (ks, lan) {
        (Some((sf, _sb, _app, tun)), Some((mf, port, _))) => {
            // Combine BOTH tables into ONE single atomic `nft -f -` invocation (1 pkexec prompt!).
            let safe_tun = match sanitize_ifname(tun) {
                Ok(t) => t,
                Err(e) => return (Err(e), Ok(false)),
            };
            let mut ready = false;
            for _ in 0..80 {
                if has_adapter_named(&safe_tun) {
                    ready = true;
                    break;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            if !ready {
                return (
                    Err(format!("TUN interface '{safe_tun}' was not ready for Kill Switch")),
                    Ok(false),
                );
            }
            let combined = format!(
                "{}\n{}",
                build_ks_nft_script(&safe_tun),
                build_lan_nft_script(port)
            );
            match run_nft_script(&combined) {
                Ok(()) => {
                    if let Some(dir) = sf.parent() {
                        let _ = std::fs::create_dir_all(dir);
                    }
                    let _ = std::fs::write(
                        sf,
                        serde_json::json!({ "engine": "nftables", "tun": safe_tun }).to_string(),
                    );
                    if let Some(dir) = mf.parent() {
                        let _ = std::fs::create_dir_all(dir);
                    }
                    let _ = std::fs::write(
                        mf,
                        serde_json::json!({ "engine": "nftables", "port": port }).to_string(),
                    );
                    (Ok(true), Ok(true))
                }
                Err(e) => (Err(e), Ok(false)),
            }
        }
        (Some((sf, sb, app, tun)), None) => (enable_kill_switch(sf, sb, app, tun).map(|()| true), Ok(false)),
        (None, Some((mf, port, _))) => (Ok(false), allow_lan_port(mf, port).map(|()| true)),
        (None, None) => (Ok(false), Ok(false)),
    }
}

/// Removes LAN and/or Kill Switch nftables tables in ONE atomic invocation.
pub fn cleanup_disconnect_rules(
    lan_file: Option<&Path>,
    ks_file: Option<&Path>,
) -> (Option<String>, Option<String>) {
    let mut script = String::new();
    let do_lan = lan_file.is_some_and(|f| f.exists() || table_exists(LAN_TABLE));
    let do_ks = ks_file.is_some_and(|f| f.exists() || table_exists(KS_TABLE));
    if do_lan {
        script.push_str(&format!(
            "add table inet {LAN_TABLE}\ndelete table inet {LAN_TABLE}\n"
        ));
    }
    if do_ks {
        script.push_str(&format!(
            "add table inet {KS_TABLE}\ndelete table inet {KS_TABLE}\n"
        ));
    }
    let err = if !script.is_empty() {
        run_nft_script(&script).err()
    } else {
        None
    };
    if let Some(f) = lan_file {
        let _ = std::fs::remove_file(f);
    }
    if let Some(f) = ks_file {
        let _ = std::fs::remove_file(f);
    }
    (
        if do_lan { err.clone() } else { None },
        if do_ks { err } else { None },
    )
}
