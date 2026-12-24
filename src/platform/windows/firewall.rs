//! Kernel-level Windows Filtering Platform (WFP) Kill Switch + idempotent Windows Defender
//! Firewall LAN sharing & legacy Kill Switch cleanup.
//!
//! Why WFP for Kill Switch:
//! - Windows Defender Firewall `DefaultOutboundAction = Block` is bypassed by pre-existing
//!   outbound Allow rules (Core Networking DNS, Edge, Chrome, Discord, Steam, UWP apps) and
//!   fails silently when Windows Firewall is disabled or GPO-locked.
//! - A dedicated high-weight WFP sublayer (`FWPM_SESSION_FLAG_DYNAMIC`) enforces strict kernel
//!   outbound filtering (permitting ONLY loopback, `sing-box.exe`, the LoneShield TUN LUID, and
//!   DHCP) — overriding all Windows Firewall Allow rules and working even if Defender Firewall is
//!   off, while automatically cleaning up if LoneShield is forcibly terminated or Windows reboots.

use crate::platform::{adapter_luid_by_name, has_adapter_named, plain_path};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;
use windows::core::{BSTR, GUID, PCWSTR, PWSTR, VARIANT};
use windows::Win32::Foundation::{HANDLE, RPC_E_CHANGED_MODE, VARIANT_FALSE, VARIANT_TRUE};
use windows::Win32::NetworkManagement::WindowsFilteringPlatform::{
    FwpmEngineClose0, FwpmEngineOpen0, FwpmFilterAdd0, FwpmFreeMemory0, FwpmGetAppIdFromFileName0,
    FwpmSubLayerAdd0, FwpmTransactionAbort0, FwpmTransactionBegin0, FwpmTransactionCommit0,
    FWPM_ACTION0, FWPM_CONDITION_ALE_APP_ID, FWPM_CONDITION_FLAGS,
    FWPM_CONDITION_IP_LOCAL_INTERFACE, FWPM_CONDITION_IP_LOCAL_PORT, FWPM_CONDITION_IP_PROTOCOL,
    FWPM_CONDITION_IP_REMOTE_ADDRESS, FWPM_CONDITION_IP_REMOTE_PORT, FWPM_DISPLAY_DATA0,
    FWPM_FILTER0, FWPM_FILTER_CONDITION0, FWPM_LAYER_ALE_AUTH_CONNECT_V4,
    FWPM_LAYER_ALE_AUTH_CONNECT_V6, FWPM_SESSION0, FWPM_SESSION_FLAG_DYNAMIC, FWPM_SUBLAYER0,
    FWP_ACTION_BLOCK, FWP_ACTION_PERMIT, FWP_BYTE_BLOB, FWP_BYTE_BLOB_TYPE,
    FWP_CONDITION_FLAG_IS_LOOPBACK, FWP_CONDITION_VALUE0, FWP_CONDITION_VALUE0_0,
    FWP_MATCH_EQUAL, FWP_MATCH_FLAGS_ALL_SET, FWP_UINT16, FWP_UINT32, FWP_UINT64, FWP_UINT8,
    FWP_V4_ADDR_AND_MASK, FWP_V4_ADDR_MASK, FWP_VALUE0, FWP_VALUE0_0,
};
use windows::Win32::NetworkManagement::WindowsFirewall::{
    INetFwPolicy2, INetFwRule, INetFwRules, NetFwPolicy2, NetFwRule, NET_FW_ACTION_ALLOW,
    NET_FW_ACTION_BLOCK, NET_FW_IP_PROTOCOL_TCP, NET_FW_IP_PROTOCOL_UDP, NET_FW_PROFILE2_DOMAIN,
    NET_FW_PROFILE2_PRIVATE, NET_FW_PROFILE2_PUBLIC, NET_FW_PROFILE_TYPE2, NET_FW_RULE_DIR_IN,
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

const RPC_C_AUTHN_WINNT: u32 = 10;

struct WfpSession(HANDLE);
unsafe impl Send for WfpSession {}

impl Drop for WfpSession {
    fn drop(&mut self) {
        if !self.0 .0.is_null() {
            unsafe {
                let _ = FwpmEngineClose0(self.0);
            }
        }
    }
}

static ACTIVE_WFP_KS: Mutex<Option<WfpSession>> = Mutex::new(None);

#[derive(Serialize, Deserialize, Clone, Debug)]
struct FirewallBaseline {
    profiles: Vec<ProfileDefault>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct ProfileDefault {
    name: String,
    outbound: String,
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn is_wfp_active() -> bool {
    ACTIVE_WFP_KS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_some()
}

/// Returns true if EITHER the kernel WFP Kill Switch is active, the marker file exists, OR any
/// leftover legacy `LoneShield-KillSwitch-*` Windows Firewall rule is present (even if `killswitch.json` was deleted).
pub fn is_active(state_file: &Path) -> bool {
    if is_wfp_active() || state_file.exists() {
        return true;
    }
    has_legacy_ks_rules()
}

/// Inspects Windows Defender Firewall for any leftover `LoneShield-KillSwitch-*` rules.
pub fn has_legacy_ks_rules() -> bool {
    let Ok(_com) = ComGuard::init() else {
        return false;
    };
    let Ok(policy) = open_policy() else {
        return false;
    };
    let Ok(rules) = (unsafe { policy.Rules() }) else {
        return false;
    };
    [KS_RULE_TUN, KS_RULE_SINGBOX, KS_RULE_APP]
        .iter()
        .any(|name| unsafe { rules.Item(&BSTR::from(*name)) }.is_ok())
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

/// Removes ALL rules matching each name (looping so duplicate COM rules are never left behind).
fn remove_rules(rules: &INetFwRules, names: &[&str]) {
    for &name in names {
        let bstr = BSTR::from(name);
        for _ in 0..32 {
            if unsafe { rules.Item(&bstr) }.is_err() {
                break;
            }
            if unsafe { rules.Remove(&bstr) }.is_err() {
                break;
            }
        }
    }
}

/// Builds a COM `VARIANT` (`VT_ARRAY | VT_VARIANT`) holding a 1-element `SAFEARRAY` of `VT_BSTR`.
#[allow(dead_code)]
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
        let mut raw = *VARIANT::new().as_raw();
        raw.Anonymous.Anonymous.vt = VT_ARRAY.0 | VT_VARIANT.0;
        raw.Anonymous.Anonymous.Anonymous.parray = psa.cast();
        Ok(VARIANT::from_raw(raw))
    }
}

#[cfg(test)]
fn read_firewall_defaults_with_policy(
    policy: &INetFwPolicy2,
) -> Result<Vec<ProfileDefault>, String> {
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

/// Helper to add a WFP filter in our dedicated per-session dynamic sublayer.
unsafe fn add_wfp_filter(
    engine: HANDLE,
    sublayer_key: GUID,
    name: &str,
    layer: GUID,
    action_type: windows::Win32::NetworkManagement::WindowsFilteringPlatform::FWP_ACTION_TYPE,
    weight_val: u8,
    conditions: &mut [FWPM_FILTER_CONDITION0],
) -> Result<(), String> {
    let mut w_name = to_wide(name);
    let mut filter = FWPM_FILTER0 {
        displayData: FWPM_DISPLAY_DATA0 {
            name: PWSTR(w_name.as_mut_ptr()),
            description: PWSTR::null(),
        },
        layerKey: layer,
        subLayerKey: sublayer_key,
        weight: FWP_VALUE0 {
            r#type: FWP_UINT8,
            Anonymous: FWP_VALUE0_0 { uint8: weight_val },
        },
        numFilterConditions: conditions.len() as u32,
        filterCondition: if conditions.is_empty() {
            std::ptr::null_mut()
        } else {
            conditions.as_mut_ptr()
        },
        action: FWPM_ACTION0 {
            r#type: action_type,
            ..Default::default()
        },
        ..Default::default()
    };
    let status = FwpmFilterAdd0(engine, &filter, None, None);
    if status != 0 {
        return Err(format!("FwpmFilterAdd0 ({name}) failed: 0x{status:08X}"));
    }
    let _ = &mut filter;
    Ok(())
}

/// Engages the kernel-level WFP Kill Switch for TUN mode atomically inside a WFP transaction.
/// Uses a unique per-session sublayer GUID so overlapping reconnect sessions never collide with
/// `FWP_E_ALREADY_EXISTS`, eliminating leak gaps across server switches.
/// Permits ONLY:
/// 1. Loopback (`127.0.0.0/8` and `::1`, so Clash API & internal probe keep working),
/// 2. `sing-box.exe` (upstream proxy & configured Smart-mode direct egress),
/// 3. LoneShield TUN interface LUID (all app traffic entering the TUN),
/// 4. IPv4 DHCP (`UDP local:68 -> remote:67` scoped strictly to broadcast/RFC1918/link-local).
///
/// Blocks ALL other IPv4 & IPv6 outbound connections (overriding pre-existing Windows Firewall Allow rules).
fn engage_wfp_kill_switch(singbox_exe: &Path, tun_luid: u64) -> Result<WfpSession, String> {
    unsafe {
        let mut session_name = to_wide("LoneShield Kill Switch");
        let session = FWPM_SESSION0 {
            displayData: FWPM_DISPLAY_DATA0 {
                name: PWSTR(session_name.as_mut_ptr()),
                description: PWSTR::null(),
            },
            flags: FWPM_SESSION_FLAG_DYNAMIC,
            ..Default::default()
        };
        let mut engine = HANDLE::default();
        let status = FwpmEngineOpen0(
            PCWSTR::null(),
            RPC_C_AUTHN_WINNT,
            None,
            Some(&session),
            &mut engine,
        );
        if status != 0 || engine.0.is_null() {
            return Err(format!("FwpmEngineOpen0 failed: 0x{status:08X}"));
        }
        let guard = WfpSession(engine);

        // Resolve canonical WFP AppId blob for sing-box.exe before starting the kernel transaction.
        let sb_abs =
            std::fs::canonicalize(singbox_exe).unwrap_or_else(|_| singbox_exe.to_path_buf());
        let sb_w = to_wide(&plain_path(&sb_abs));
        let mut app_id_ptr: *mut FWP_BYTE_BLOB = std::ptr::null_mut();
        let app_status = FwpmGetAppIdFromFileName0(PCWSTR(sb_w.as_ptr()), &mut app_id_ptr);
        if app_status != 0 || app_id_ptr.is_null() {
            return Err(format!(
                "FwpmGetAppIdFromFileName0 failed for {}: 0x{app_status:08X}",
                sb_abs.display()
            ));
        }
        struct AppIdGuard(*mut FWP_BYTE_BLOB);
        impl Drop for AppIdGuard {
            fn drop(&mut self) {
                if !self.0.is_null() {
                    unsafe {
                        FwpmFreeMemory0(&mut (self.0 as *mut core::ffi::c_void));
                    }
                }
            }
        }
        let _app_guard = AppIdGuard(app_id_ptr);

        // Install sublayer + all Permit/Block filters atomically so packets never see partial rules.
        let txn_status = FwpmTransactionBegin0(engine, 0);
        if txn_status != 0 {
            return Err(format!("FwpmTransactionBegin0 failed: 0x{txn_status:08X}"));
        }
        struct WfpTxnGuard {
            engine: HANDLE,
            committed: bool,
        }
        impl Drop for WfpTxnGuard {
            fn drop(&mut self) {
                if !self.committed {
                    unsafe {
                        let _ = FwpmTransactionAbort0(self.engine);
                    }
                }
            }
        }
        let mut txn = WfpTxnGuard {
            engine,
            committed: false,
        };

        // Fresh dynamic sublayer GUID per session allows seamless zero-gap overlap on reconnect.
        let sublayer_key = GUID::from_u128(uuid::Uuid::new_v4().as_u128());
        let mut sl_name = to_wide("LoneShield Kill Switch Sublayer");
        let sublayer = FWPM_SUBLAYER0 {
            subLayerKey: sublayer_key,
            displayData: FWPM_DISPLAY_DATA0 {
                name: PWSTR(sl_name.as_mut_ptr()),
                description: PWSTR::null(),
            },
            weight: u16::MAX,
            ..Default::default()
        };
        let sl_status = FwpmSubLayerAdd0(engine, &sublayer, None);
        if sl_status != 0 {
            return Err(format!("FwpmSubLayerAdd0 failed: 0x{sl_status:08X}"));
        }

        let mut luid_copy = tun_luid;

        // Permit IPv4 DHCP discovery/renewal ONLY on local broadcast + RFC1918 + link-local subnets
        // (`UDP local:68 -> remote:67`), blocking any public-internet UDP/67 tunnel bypass.
        let dhcp_targets: [(&str, u32, u32); 5] = [
            ("Broadcast", 0xFFFF_FFFF, 0xFFFF_FFFF),
            ("RFC1918-10", 0x0A00_0000, 0xFF00_0000),
            ("RFC1918-172", 0xAC10_0000, 0xFFF0_0000),
            ("RFC1918-192", 0xC0A8_0000, 0xFFFF_0000),
            ("LinkLocal", 0xA9FE_0000, 0xFFFF_0000),
        ];
        for (label, addr, mask) in dhcp_targets {
            let mut v4_mask = FWP_V4_ADDR_AND_MASK { addr, mask };
            let mut cond_dhcp = [
                FWPM_FILTER_CONDITION0 {
                    fieldKey: FWPM_CONDITION_IP_PROTOCOL,
                    matchType: FWP_MATCH_EQUAL,
                    conditionValue: FWP_CONDITION_VALUE0 {
                        r#type: FWP_UINT8,
                        Anonymous: FWP_CONDITION_VALUE0_0 { uint8: 17 }, // IPPROTO_UDP
                    },
                },
                FWPM_FILTER_CONDITION0 {
                    fieldKey: FWPM_CONDITION_IP_LOCAL_PORT,
                    matchType: FWP_MATCH_EQUAL,
                    conditionValue: FWP_CONDITION_VALUE0 {
                        r#type: FWP_UINT16,
                        Anonymous: FWP_CONDITION_VALUE0_0 { uint16: 68 },
                    },
                },
                FWPM_FILTER_CONDITION0 {
                    fieldKey: FWPM_CONDITION_IP_REMOTE_PORT,
                    matchType: FWP_MATCH_EQUAL,
                    conditionValue: FWP_CONDITION_VALUE0 {
                        r#type: FWP_UINT16,
                        Anonymous: FWP_CONDITION_VALUE0_0 { uint16: 67 },
                    },
                },
                FWPM_FILTER_CONDITION0 {
                    fieldKey: FWPM_CONDITION_IP_REMOTE_ADDRESS,
                    matchType: FWP_MATCH_EQUAL,
                    conditionValue: FWP_CONDITION_VALUE0 {
                        r#type: FWP_V4_ADDR_MASK,
                        Anonymous: FWP_CONDITION_VALUE0_0 {
                            v4AddrMask: &mut v4_mask,
                        },
                    },
                },
            ];
            add_wfp_filter(
                engine,
                sublayer_key,
                &format!("LoneShield KS Permit DHCP {label}"),
                FWPM_LAYER_ALE_AUTH_CONNECT_V4,
                FWP_ACTION_PERMIT,
                13,
                &mut cond_dhcp,
            )?;
        }

        for (tag, layer) in [
            ("v4", FWPM_LAYER_ALE_AUTH_CONNECT_V4),
            ("v6", FWPM_LAYER_ALE_AUTH_CONNECT_V6),
        ] {
            // 1. Permit loopback (127.0.0.0/8, ::1)
            let mut cond_loopback = [FWPM_FILTER_CONDITION0 {
                fieldKey: FWPM_CONDITION_FLAGS,
                matchType: FWP_MATCH_FLAGS_ALL_SET,
                conditionValue: FWP_CONDITION_VALUE0 {
                    r#type: FWP_UINT32,
                    Anonymous: FWP_CONDITION_VALUE0_0 {
                        uint32: FWP_CONDITION_FLAG_IS_LOOPBACK,
                    },
                },
            }];
            add_wfp_filter(
                engine,
                sublayer_key,
                &format!("LoneShield KS Permit Loopback {tag}"),
                layer,
                FWP_ACTION_PERMIT,
                15,
                &mut cond_loopback,
            )?;

            // 2. Permit traffic leaving over the LoneShield TUN interface LUID
            let mut cond_tun = [FWPM_FILTER_CONDITION0 {
                fieldKey: FWPM_CONDITION_IP_LOCAL_INTERFACE,
                matchType: FWP_MATCH_EQUAL,
                conditionValue: FWP_CONDITION_VALUE0 {
                    r#type: FWP_UINT64,
                    Anonymous: FWP_CONDITION_VALUE0_0 {
                        uint64: &mut luid_copy,
                    },
                },
            }];
            add_wfp_filter(
                engine,
                sublayer_key,
                &format!("LoneShield KS Permit TUN {tag}"),
                layer,
                FWP_ACTION_PERMIT,
                14,
                &mut cond_tun,
            )?;

            // 3. Permit sing-box.exe outbound (upstream proxy + configured Smart direct)
            let mut cond_sb = [FWPM_FILTER_CONDITION0 {
                fieldKey: FWPM_CONDITION_ALE_APP_ID,
                matchType: FWP_MATCH_EQUAL,
                conditionValue: FWP_CONDITION_VALUE0 {
                    r#type: FWP_BYTE_BLOB_TYPE,
                    Anonymous: FWP_CONDITION_VALUE0_0 {
                        byteBlob: app_id_ptr,
                    },
                },
            }];
            add_wfp_filter(
                engine,
                sublayer_key,
                &format!("LoneShield KS Permit sing-box {tag}"),
                layer,
                FWP_ACTION_PERMIT,
                14,
                &mut cond_sb,
            )?;

            // 4. Catch-all BLOCK for everything else (overrides all Windows Firewall Allow rules!)
            add_wfp_filter(
                engine,
                sublayer_key,
                &format!("LoneShield KS Block Outbound {tag}"),
                layer,
                FWP_ACTION_BLOCK,
                1,
                &mut [],
            )?;
        }

        let commit_status = FwpmTransactionCommit0(engine);
        if commit_status != 0 {
            return Err(format!(
                "FwpmTransactionCommit0 failed: 0x{commit_status:08X}"
            ));
        }
        txn.committed = true;

        Ok(guard)
    }
}

/// Enables the kernel WFP Kill Switch for TUN mode (~5-15ms).
/// Replaces any previous WFP session cleanly and clears stale legacy Windows Firewall KS rules.
pub fn enable_kill_switch(
    state_file: &Path,
    singbox_exe: &Path,
    _loneshield_exe: &Path,
    tun_name: &str,
) -> Result<(), String> {
    // Wait briefly (25ms native polling, up to 2.0s) for Windows to register the TUN adapter & LUID.
    let mut tun_luid = None;
    for _ in 0..80 {
        if let Some(luid) = adapter_luid_by_name(tun_name) {
            tun_luid = Some(luid);
            break;
        }
        if has_adapter_named(tun_name) {
            // Adapter exists; retry once more for LUID population.
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let Some(luid) = tun_luid else {
        return Err(format!(
            "TUN adapter '{tun_name}' interface LUID was not ready for Kill Switch"
        ));
    };

    // Clean ONLY genuine legacy Windows Firewall KS rules/baselines (never touch Defender
    // Firewall defaults when `killswitch.json` is merely a WFP marker!).
    if state_file_has_legacy_baseline(state_file) || has_legacy_ks_rules() {
        if let Ok(_com) = ComGuard::init() {
            if let Ok(policy) = open_policy() {
                let _ = cleanup_legacy_ks_with_policy(&policy, state_file);
            }
        }
    }

    // Engage new WFP session BEFORE dropping any previous one so there is zero leak gap on reconnect!
    let new_session = engage_wfp_kill_switch(singbox_exe, luid)?;
    {
        let mut slot = ACTIVE_WFP_KS.lock().unwrap_or_else(|e| e.into_inner());
        *slot = Some(new_session);
    }

    // Write lightweight marker file so external diagnostics/cleanup know WFP KS is engaged.
    if let Some(dir) = state_file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let marker = serde_json::json!({ "engine": "wfp", "tun": tun_name });
    let _ = std::fs::write(state_file, marker.to_string());
    Ok(())
}

/// Disengages the active WFP Kill Switch AND performs best-effort restoration of any legacy
/// Windows Defender Firewall defaults / rules across all 3 profiles (never aborting on GPO-locked Domain).
pub fn disable_kill_switch(state_file: &Path) -> Result<(), String> {
    {
        let mut slot = ACTIVE_WFP_KS.lock().unwrap_or_else(|e| e.into_inner());
        *slot = None;
    }

    let mut legacy_err = None;
    if has_legacy_ks_rules() || state_file_has_legacy_baseline(state_file) {
        match ComGuard::init().and_then(|_com| {
            let policy = open_policy()?;
            cleanup_legacy_ks_with_policy(&policy, state_file)
        }) {
            Ok(()) => {}
            Err(e) => legacy_err = Some(e),
        }
    }
    let _ = std::fs::remove_file(state_file);

    match legacy_err {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

fn state_file_has_legacy_baseline(state_file: &Path) -> bool {
    std::fs::read(state_file)
        .ok()
        .and_then(|b| serde_json::from_slice::<FirewallBaseline>(&b).ok())
        .is_some()
}

fn cleanup_legacy_ks_with_policy(
    policy: &INetFwPolicy2,
    state_file: &Path,
) -> Result<(), String> {
    // Respect pre-existing user baseline if saved in legacy `killswitch.json`; default to Allow if missing.
    let saved_baseline = std::fs::read(state_file)
        .ok()
        .and_then(|b| serde_json::from_slice::<FirewallBaseline>(&b).ok());

    let defs: [(&str, NET_FW_PROFILE_TYPE2); 3] = [
        ("Domain", NET_FW_PROFILE2_DOMAIN),
        ("Private", NET_FW_PROFILE2_PRIVATE),
        ("Public", NET_FW_PROFILE2_PUBLIC),
    ];
    let mut profile_errors = Vec::new();
    for (name, ptype) in defs {
        let target_action = saved_baseline
            .as_ref()
            .and_then(|b| b.profiles.iter().find(|p| p.name.eq_ignore_ascii_case(name)))
            .map(|p| {
                if p.outbound.eq_ignore_ascii_case("Block") {
                    NET_FW_ACTION_BLOCK
                } else {
                    NET_FW_ACTION_ALLOW
                }
            })
            .unwrap_or(NET_FW_ACTION_ALLOW);
        if let Err(e) = unsafe { policy.put_DefaultOutboundAction(ptype, target_action) } {
            // Do NOT early-return: continue unlocking Private & Public even if Domain is GPO-locked!
            profile_errors.push(format!("{name}: {e}"));
        }
    }
    if let Ok(rules) = unsafe { policy.Rules() } {
        remove_rules(&rules, &[KS_RULE_TUN, KS_RULE_SINGBOX, KS_RULE_APP]);
    }
    if profile_errors.len() == 3 {
        Err(format!(
            "Failed to restore firewall defaults: {}",
            profile_errors.join("; ")
        ))
    } else {
        Ok(())
    }
}

/// Checks if Windows Defender Firewall is enabled on at least one active profile (for LAN rules).
fn is_defender_firewall_enabled(policy: &INetFwPolicy2) -> bool {
    for ptype in [
        NET_FW_PROFILE2_PRIVATE,
        NET_FW_PROFILE2_DOMAIN,
        NET_FW_PROFILE2_PUBLIC,
    ] {
        if let Ok(enabled) = unsafe { policy.get_FirewallEnabled(ptype) } {
            if enabled != VARIANT_FALSE {
                return true;
            }
        }
    }
    false
}

/// Opens inbound TCP + UDP firewall rules for LAN proxy sharing via native COM (~10ms), strictly
/// scoped to `LocalSubnet` on `Private,Domain` profiles and bound to `sing-box.exe`.
fn allow_lan_port_with_policy(
    policy: &INetFwPolicy2,
    marker_file: &Path,
    port: u16,
    singbox_exe: Option<&Path>,
) -> Result<(), String> {
    if !is_defender_firewall_enabled(policy) {
        // Windows Firewall is disabled; LAN port is already reachable without adding rules.
        return Ok(());
    }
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

/// Applies Kill Switch (WFP) and/or LAN rules (COM) for minimum connect latency.
pub fn apply_connect_rules(
    ks: Option<(&Path, &Path, &Path, &str)>,
    lan: Option<(&Path, u16, Option<&Path>)>,
) -> (Result<bool, String>, Result<bool, String>) {
    let ks_res = match ks {
        Some((sf, sb, app, tun)) => enable_kill_switch(sf, sb, app, tun).map(|()| true),
        None => Ok(false),
    };
    if ks_res.is_err() {
        // Kill switch is fail-closed; do not open LAN port if aborting.
        return (ks_res, Ok(false));
    }
    let lan_res = match lan {
        Some((mf, port, sb)) => match ComGuard::init().and_then(|_com| {
            let policy = open_policy()?;
            allow_lan_port_with_policy(&policy, mf, port, sb)
        }) {
            Ok(()) => Ok(true),
            Err(e) => Err(e),
        },
        None => Ok(false),
    };
    (ks_res, lan_res)
}

/// Removes LAN rules and/or Kill Switch for instant disconnect.
pub fn cleanup_disconnect_rules(
    lan_file: Option<&Path>,
    ks_file: Option<&Path>,
) -> (Option<String>, Option<String>) {
    let lan_err = lan_file.and_then(|f| remove_lan_rules(f).err());
    let ks_err = ks_file.and_then(|f| disable_kill_switch(f).err());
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
