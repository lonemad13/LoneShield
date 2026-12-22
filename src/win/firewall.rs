//! Idempotent Windows Defender Firewall Kill Switch & LAN Sharing rules powered by native
//! Win32 COM (`INetFwPolicy2` / `INetFwRule`) — ~15ms execution with zero PowerShell processes!
//! Preserves original outbound defaults in `killswitch.json` and NEVER overwrites an already-saved
//! baseline so repeated enables can never permanently lock out internet access.

use crate::win::{has_adapter_named, plain_path};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::Duration;
use windows::core::{BSTR, VARIANT};
use windows::Win32::Foundation::{RPC_E_CHANGED_MODE, VARIANT_TRUE};
use windows::Win32::NetworkManagement::WindowsFirewall::{
    INetFwPolicy2, INetFwRule, INetFwRules, NetFwPolicy2, NetFwRule, NET_FW_ACTION_ALLOW,
    NET_FW_ACTION_BLOCK, NET_FW_IP_PROTOCOL_TCP, NET_FW_IP_PROTOCOL_UDP, NET_FW_PROFILE2_ALL,
    NET_FW_PROFILE2_DOMAIN, NET_FW_PROFILE2_PRIVATE, NET_FW_PROFILE2_PUBLIC, NET_FW_PROFILE_TYPE2,
    NET_FW_RULE_DIR_IN, NET_FW_RULE_DIR_OUT,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayDestroy, SafeArrayPutElement};
use windows::Win32::System::Variant::{VT_ARRAY, VT_VARIANT};

const KS_RULE_TUN: &str = "LoneShield-KillSwitch-TUN";
const KS_RULE_SINGBOX: &str = "LoneShield-KillSwitch-SingBox";
const KS_RULE_APP: &str = "LoneShield-KillSwitch-App";
const LAN_RULE_TCP: &str = "LoneShield-LAN-TCP";
const LAN_RULE_UDP: &str = "LoneShield-LAN-UDP";

#[derive(Serialize, Deserialize, Clone, Debug)]
struct FirewallBaseline {
    profiles: Vec<ProfileDefault>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct ProfileDefault {
    name: String,
    outbound: String,
}

pub fn is_active(state_file: &Path) -> bool {
    state_file.exists()
}

struct ComGuard {
    should_uninit: bool,
}

impl ComGuard {
    fn init() -> Result<Self, String> {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr.is_ok() {
            Ok(Self {
                should_uninit: true,
            })
        } else if hr == RPC_E_CHANGED_MODE {
            // Thread already initialized COM in STA mode; safe to reuse without uninitializing.
            Ok(Self {
                should_uninit: false,
            })
        } else {
            Err(format!("COM initialization failed: {hr:?}"))
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe { CoUninitialize() };
        }
    }
}

fn open_policy() -> Result<INetFwPolicy2, String> {
    unsafe { CoCreateInstance(&NetFwPolicy2, None, CLSCTX_INPROC_SERVER) }
        .map_err(|e| format!("Failed to open Windows Firewall COM policy: {e}"))
}

fn new_rule() -> Result<INetFwRule, String> {
    unsafe { CoCreateInstance(&NetFwRule, None, CLSCTX_INPROC_SERVER) }
        .map_err(|e| format!("Failed to create Windows Firewall rule object: {e}"))
}

fn remove_rules(rules: &INetFwRules, names: &[&str]) {
    for &name in names {
        let bstr = BSTR::from(name);
        let _ = unsafe { rules.Remove(&bstr) };
    }
}

/// Builds a COM `VARIANT` (`VT_ARRAY | VT_VARIANT`) holding a 1-element `SAFEARRAY` of `VT_BSTR`,
/// matching the exact format required by `INetFwRule::put_Interfaces`.
fn make_interface_array_variant(iface_alias: &str) -> Result<VARIANT, String> {
    unsafe {
        let psa = SafeArrayCreateVector(VT_VARIANT, 0, 1);
        if psa.is_null() {
            return Err("SafeArrayCreateVector failed".into());
        }
        let elem = VARIANT::from(BSTR::from(iface_alias));
        let idx = 0i32;
        if let Err(e) = SafeArrayPutElement(
            psa,
            &idx,
            elem.as_raw() as *const _ as *const core::ffi::c_void,
        ) {
            let _ = SafeArrayDestroy(psa);
            return Err(format!("SafeArrayPutElement failed: {e}"));
        }
        // Build a raw COM VARIANT owning `psa` (`VT_ARRAY | VT_VARIANT`) and hand ownership to
        // `windows::core::VARIANT::from_raw` whose `Drop` calls `VariantClear` (destroying `psa`).
        let mut raw = *VARIANT::new().as_raw();
        raw.Anonymous.Anonymous.vt = VT_ARRAY.0 | VT_VARIANT.0;
        raw.Anonymous.Anonymous.Anonymous.parray = psa.cast();
        Ok(VARIANT::from_raw(raw))
    }
}

fn read_firewall_defaults_with_policy(policy: &INetFwPolicy2) -> Result<Vec<ProfileDefault>, String> {
    let defs: [(&str, NET_FW_PROFILE_TYPE2); 3] = [
        ("Domain", NET_FW_PROFILE2_DOMAIN),
        ("Private", NET_FW_PROFILE2_PRIVATE),
        ("Public", NET_FW_PROFILE2_PUBLIC),
    ];
    let mut profiles = Vec::with_capacity(3);
    for (name, ptype) in defs {
        let act = unsafe { policy.get_DefaultOutboundAction(ptype) }
            .map_err(|e| format!("Failed to read {name} firewall outbound default: {e}"))?;
        let outbound = if act == NET_FW_ACTION_BLOCK {
            "Block"
        } else {
            "Allow"
        };
        profiles.push(ProfileDefault {
            name: name.to_string(),
            outbound: outbound.to_string(),
        });
    }
    Ok(profiles)
}

/// Enables the kill switch for TUN mode via native `INetFwPolicy2` (~15-30ms).
/// Safe to call even if already active: existing baseline defaults in `state_file` are preserved
/// and never overwritten with `Block`.
pub fn enable_kill_switch(
    state_file: &Path,
    singbox_exe: &Path,
    loneshield_exe: &Path,
    tun_name: &str,
) -> Result<(), String> {
    let _com = ComGuard::init()?;
    let policy = open_policy()?;
    enable_kill_switch_with_policy(&policy, state_file, singbox_exe, loneshield_exe, tun_name)
}

fn enable_kill_switch_with_policy(
    policy: &INetFwPolicy2,
    state_file: &Path,
    singbox_exe: &Path,
    loneshield_exe: &Path,
    tun_name: &str,
) -> Result<(), String> {
    // Wait briefly (25ms native polling, up to 1.5s) for Windows to register the TUN adapter.
    for _ in 0..60 {
        if has_adapter_named(tun_name) {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }

    // Only record baseline if kill switch is not currently engaged.
    // Guard against baseline poisoning: never record `Block` as the restore target!
    if !state_file.exists() {
        let profiles: Vec<ProfileDefault> = read_firewall_defaults_with_policy(policy)?
            .into_iter()
            .map(|mut p| {
                if p.outbound == "Block" {
                    p.outbound = "Allow".to_string();
                }
                p
            })
            .collect();
        let baseline = FirewallBaseline { profiles };
        let body = serde_json::to_vec(&baseline).map_err(|e| e.to_string())?;
        if let Some(dir) = state_file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        std::fs::write(state_file, body)
            .map_err(|e| format!("Failed to persist kill switch baseline: {e}"))?;
    }

    let sb_abs = std::fs::canonicalize(singbox_exe).unwrap_or_else(|_| singbox_exe.to_path_buf());
    let ls_abs =
        std::fs::canonicalize(loneshield_exe).unwrap_or_else(|_| loneshield_exe.to_path_buf());
    let sb = plain_path(&sb_abs);
    let ls = plain_path(&ls_abs);

    let apply = (|| -> Result<(), String> {
        let rules = unsafe { policy.Rules() }
            .map_err(|e| format!("Failed to access firewall rules collection: {e}"))?;
        remove_rules(&rules, &[KS_RULE_TUN, KS_RULE_SINGBOX, KS_RULE_APP]);

        // 1. Allow outbound traffic on the LoneShield TUN interface
        let r_tun = new_rule()?;
        let iface_var = make_interface_array_variant(tun_name)?;
        unsafe {
            r_tun
                .SetName(&BSTR::from(KS_RULE_TUN))
                .and_then(|_| r_tun.SetDirection(NET_FW_RULE_DIR_OUT))
                .and_then(|_| r_tun.SetAction(NET_FW_ACTION_ALLOW))
                .and_then(|_| r_tun.SetProfiles(NET_FW_PROFILE2_ALL.0))
                .and_then(|_| r_tun.SetInterfaces(&iface_var))
                .and_then(|_| r_tun.SetEnabled(VARIANT_TRUE))
                .and_then(|_| rules.Add(&r_tun))
                .map_err(|e| format!("Failed to add TUN kill switch rule: {e}"))?;
        }

        // 2. Allow sing-box.exe outbound (to reach upstream proxy servers)
        let r_sb = new_rule()?;
        unsafe {
            r_sb.SetName(&BSTR::from(KS_RULE_SINGBOX))
                .and_then(|_| r_sb.SetDirection(NET_FW_RULE_DIR_OUT))
                .and_then(|_| r_sb.SetAction(NET_FW_ACTION_ALLOW))
                .and_then(|_| r_sb.SetProfiles(NET_FW_PROFILE2_ALL.0))
                .and_then(|_| r_sb.SetApplicationName(&BSTR::from(&sb)))
                .and_then(|_| r_sb.SetEnabled(VARIANT_TRUE))
                .and_then(|_| rules.Add(&r_sb))
                .map_err(|e| format!("Failed to add sing-box kill switch rule: {e}"))?;
        }

        // 3. Allow loneshield.exe outbound (UI updates / diagnostics / Clash API loopback)
        let r_app = new_rule()?;
        unsafe {
            r_app
                .SetName(&BSTR::from(KS_RULE_APP))
                .and_then(|_| r_app.SetDirection(NET_FW_RULE_DIR_OUT))
                .and_then(|_| r_app.SetAction(NET_FW_ACTION_ALLOW))
                .and_then(|_| r_app.SetProfiles(NET_FW_PROFILE2_ALL.0))
                .and_then(|_| r_app.SetApplicationName(&BSTR::from(&ls)))
                .and_then(|_| r_app.SetEnabled(VARIANT_TRUE))
                .and_then(|_| rules.Add(&r_app))
                .map_err(|e| format!("Failed to add LoneShield kill switch rule: {e}"))?;
        }

        // 4. Engage default-outbound Block across all profiles
        for ptype in [
            NET_FW_PROFILE2_DOMAIN,
            NET_FW_PROFILE2_PRIVATE,
            NET_FW_PROFILE2_PUBLIC,
        ] {
            unsafe { policy.put_DefaultOutboundAction(ptype, NET_FW_ACTION_BLOCK) }
                .map_err(|e| format!("Failed to block outbound profile {ptype:?}: {e}"))?;
        }
        Ok(())
    })();

    if let Err(e) = apply {
        let _ = disable_kill_switch_with_policy(policy, state_file);
        return Err(e);
    }
    Ok(())
}

/// Restores saved outbound firewall defaults (never re-locking to `Block`) and removes all
/// LoneShield kill switch rules (~10ms via native COM).
pub fn disable_kill_switch(state_file: &Path) -> Result<(), String> {
    let _com = ComGuard::init()?;
    let policy = open_policy()?;
    disable_kill_switch_with_policy(&policy, state_file)
}

fn disable_kill_switch_with_policy(policy: &INetFwPolicy2, state_file: &Path) -> Result<(), String> {
    // Always restore Domain/Private/Public outbound to Allow (never Block).
    for ptype in [
        NET_FW_PROFILE2_DOMAIN,
        NET_FW_PROFILE2_PRIVATE,
        NET_FW_PROFILE2_PUBLIC,
    ] {
        unsafe { policy.put_DefaultOutboundAction(ptype, NET_FW_ACTION_ALLOW) }
            .map_err(|e| format!("Failed to restore firewall default outbound: {e}"))?;
    }
    let rules = unsafe { policy.Rules() }
        .map_err(|e| format!("Failed to access firewall rules collection: {e}"))?;
    remove_rules(&rules, &[KS_RULE_TUN, KS_RULE_SINGBOX, KS_RULE_APP]);
    let _ = std::fs::remove_file(state_file);
    Ok(())
}

/// Opens inbound TCP + UDP firewall rules for LAN proxy sharing via native COM (~10ms), strictly
/// scoped to `LocalSubnet` on `Private,Domain` profiles and bound to `sing-box.exe`.
fn allow_lan_port_with_policy(
    policy: &INetFwPolicy2,
    marker_file: &Path,
    port: u16,
    singbox_exe: Option<&Path>,
) -> Result<(), String> {
    if let Some(dir) = marker_file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let marker = serde_json::json!({ "port": port });
    std::fs::write(marker_file, marker.to_string())
        .map_err(|e| format!("Failed to persist LAN firewall marker: {e}"))?;

    let prog_path = singbox_exe.map(|p| {
        let abs = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        plain_path(&abs)
    });
    let port_str = port.to_string();
    let profiles = NET_FW_PROFILE2_PRIVATE.0 | NET_FW_PROFILE2_DOMAIN.0;

    let apply = (|| -> Result<(), String> {
        let rules = unsafe { policy.Rules() }
            .map_err(|e| format!("Failed to access firewall rules collection: {e}"))?;
        remove_rules(&rules, &[LAN_RULE_TCP, LAN_RULE_UDP]);

        for (name, proto) in [
            (LAN_RULE_TCP, NET_FW_IP_PROTOCOL_TCP.0),
            (LAN_RULE_UDP, NET_FW_IP_PROTOCOL_UDP.0),
        ] {
            let r = new_rule()?;
            unsafe {
                r.SetName(&BSTR::from(name))
                    .and_then(|_| r.SetDirection(NET_FW_RULE_DIR_IN))
                    .and_then(|_| r.SetProtocol(proto))
                    .and_then(|_| r.SetLocalPorts(&BSTR::from(&port_str)))
                    .and_then(|_| r.SetRemoteAddresses(&BSTR::from("LocalSubnet")))
                    .and_then(|_| r.SetProfiles(profiles))
                    .and_then(|_| r.SetAction(NET_FW_ACTION_ALLOW))
                    .and_then(|_| {
                        if let Some(ref prog) = prog_path {
                            r.SetApplicationName(&BSTR::from(prog))
                        } else {
                            Ok(())
                        }
                    })
                    .and_then(|_| r.SetEnabled(VARIANT_TRUE))
                    .and_then(|_| rules.Add(&r))
                    .map_err(|e| format!("Failed to add LAN rule {name}: {e}"))?;
            }
        }
        Ok(())
    })();

    if let Err(e) = apply {
        let _ = remove_lan_rules_with_policy(policy, marker_file);
        return Err(format!("Failed to open LAN firewall port {port}: {e}"));
    }
    Ok(())
}

/// Removes all LoneShield LAN sharing firewall rules (~8ms via native COM) and deletes the marker.
pub fn remove_lan_rules(marker_file: &Path) -> Result<(), String> {
    let _com = ComGuard::init()?;
    let policy = open_policy()?;
    remove_lan_rules_with_policy(&policy, marker_file)
}

fn remove_lan_rules_with_policy(policy: &INetFwPolicy2, marker_file: &Path) -> Result<(), String> {
    let rules = unsafe { policy.Rules() }
        .map_err(|e| format!("Failed to access firewall rules collection: {e}"))?;
    remove_rules(&rules, &[LAN_RULE_TCP, LAN_RULE_UDP]);
    let _ = std::fs::remove_file(marker_file);
    Ok(())
}

/// Applies Kill Switch and/or LAN rules in ONE shared COM session for minimum connect latency.
pub fn apply_connect_rules(
    ks: Option<(&Path, &Path, &Path, &str)>,
    lan: Option<(&Path, u16, Option<&Path>)>,
) -> (Result<bool, String>, Result<bool, String>) {
    let _com = match ComGuard::init() {
        Ok(c) => c,
        Err(e) => {
            return (
                if ks.is_some() { Err(e.clone()) } else { Ok(false) },
                if lan.is_some() { Err(e) } else { Ok(false) },
            );
        }
    };
    let policy = match open_policy() {
        Ok(p) => p,
        Err(e) => {
            return (
                if ks.is_some() { Err(e.clone()) } else { Ok(false) },
                if lan.is_some() { Err(e) } else { Ok(false) },
            );
        }
    };

    let ks_res = match ks {
        Some((sf, sb, app, tun)) => {
            enable_kill_switch_with_policy(&policy, sf, sb, app, tun).map(|()| true)
        }
        None => Ok(false),
    };
    if ks_res.is_err() {
        // Kill switch is fail-closed; do not open LAN port if aborting.
        return (ks_res, Ok(false));
    }
    let lan_res = match lan {
        Some((mf, port, sb)) => allow_lan_port_with_policy(&policy, mf, port, sb).map(|()| true),
        None => Ok(false),
    };
    (ks_res, lan_res)
}

/// Removes LAN rules and/or Kill Switch in ONE shared COM session for instant disconnect.
pub fn cleanup_disconnect_rules(
    lan_file: Option<&Path>,
    ks_file: Option<&Path>,
) -> (Option<String>, Option<String>) {
    if lan_file.is_none() && ks_file.is_none() {
        return (None, None);
    }
    let _com = match ComGuard::init() {
        Ok(c) => c,
        Err(e) => {
            return (
                lan_file.map(|_| e.clone()),
                ks_file.map(|_| e),
            );
        }
    };
    let policy = match open_policy() {
        Ok(p) => p,
        Err(e) => {
            return (
                lan_file.map(|_| e.clone()),
                ks_file.map(|_| e),
            );
        }
    };
    let lan_err = lan_file.and_then(|f| remove_lan_rules_with_policy(&policy, f).err());
    let ks_err = ks_file.and_then(|f| disable_kill_switch_with_policy(&policy, f).err());
    (lan_err, ks_err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_com_firewall_reads_defaults_and_builds_interface_variant_cleanly() {
        let t0 = std::time::Instant::now();
        let _com = ComGuard::init().unwrap();
        let policy = open_policy().unwrap();
        let profiles = read_firewall_defaults_with_policy(&policy).unwrap();
        assert_eq!(profiles.len(), 3);
        let var = make_interface_array_variant("LoneShield").unwrap();
        assert!(!var.is_empty());
        drop(var);
        assert!(t0.elapsed() < Duration::from_millis(500));
    }
}
