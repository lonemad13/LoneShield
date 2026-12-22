//! Idempotent Windows Defender Firewall Kill Switch.
//! Preserves original outbound defaults in `killswitch.json` and NEVER overwrites an already-saved
//! baseline so repeated enables can never permanently lock out internet access.

use crate::win::{plain_path, ps_quote, run_ps};
use serde::{Deserialize, Serialize};
use std::path::Path;

const KS_PREFIX: &str = "LoneShield-KillSwitch";
const LAN_PREFIX: &str = "LoneShield-LAN";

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

fn read_firewall_defaults() -> Result<Vec<ProfileDefault>, String> {
    let script = "Get-NetFirewallProfile | ForEach-Object { \"$($_.Name)=$($_.DefaultOutboundAction)\" }";
    let out = run_ps(script)?;
    let mut profiles = Vec::new();
    for line in out.lines() {
        if let Some((name, outbound)) = line.trim().split_once('=') {
            let n = name.trim();
            let o = outbound.trim();
            if matches!(n, "Domain" | "Private" | "Public")
                && matches!(o, "Allow" | "Block" | "NotConfigured")
            {
                profiles.push(ProfileDefault {
                    name: n.to_string(),
                    outbound: o.to_string(),
                });
            }
        }
    }
    if profiles.is_empty() {
        return Err("Unable to read Windows Firewall outbound defaults".into());
    }
    Ok(profiles)
}

/// Enables the kill switch for TUN mode. Safe to call even if already active: existing baseline
/// defaults in `state_file` are preserved and never overwritten with `Block`.
pub fn enable_kill_switch(
    state_file: &Path,
    singbox_exe: &Path,
    loneshield_exe: &Path,
    tun_name: &str,
) -> Result<(), String> {
    // Only record baseline if kill switch is not currently engaged.
    // Guard against baseline poisoning: if profiles were already left on `Block` from a prior
    // unclean state, never record `Block` as the restore target!
    if !state_file.exists() {
        let profiles: Vec<ProfileDefault> = read_firewall_defaults()?
            .into_iter()
            .map(|mut p| {
                if p.outbound == "Block" {
                    p.outbound = "Allow".to_string();
                }
                p
            })
            .collect();
        let baseline = FirewallBaseline { profiles };
        let body = serde_json::to_vec_pretty(&baseline).map_err(|e| e.to_string())?;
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
    let script = format!(
        "$ErrorActionPreference = 'Stop'; \
         $tunAlias = {tun}; \
         for ($i = 0; $i -lt 10; $i++) {{ \
           $ad = Get-NetAdapter -Name $tunAlias -ErrorAction SilentlyContinue; \
           if ($ad) {{ break }}; \
           Start-Sleep -Milliseconds 200; \
         }}; \
         Get-NetFirewallRule -DisplayName '{KS_PREFIX}*' -ErrorAction SilentlyContinue | Remove-NetFirewallRule; \
         New-NetFirewallRule -DisplayName '{KS_PREFIX}-TUN' -Direction Outbound -InterfaceAlias $tunAlias -Action Allow -Profile Any | Out-Null; \
         New-NetFirewallRule -DisplayName '{KS_PREFIX}-SingBox' -Direction Outbound -Program {sb} -Action Allow -Profile Any | Out-Null; \
         New-NetFirewallRule -DisplayName '{KS_PREFIX}-App' -Direction Outbound -Program {ls} -Action Allow -Profile Any | Out-Null; \
         Set-NetFirewallProfile -Profile Domain,Private,Public -DefaultOutboundAction Block",
        tun = ps_quote(tun_name),
        sb = ps_quote(&sb),
        ls = ps_quote(&ls),
    );

    if let Err(e) = run_ps(&script) {
        let _ = disable_kill_switch(state_file);
        return Err(format!("Failed to apply kill switch rules: {e}"));
    }
    Ok(())
}

/// Restores saved outbound firewall defaults (never re-locking to `Block`) and removes all
/// LoneShield kill switch rules.
pub fn disable_kill_switch(state_file: &Path) -> Result<(), String> {
    let mut restore_cmds = Vec::new();
    if let Ok(bytes) = std::fs::read(state_file) {
        if let Ok(baseline) = serde_json::from_slice::<FirewallBaseline>(&bytes) {
            for p in baseline.profiles {
                if matches!(p.name.as_str(), "Domain" | "Private" | "Public") {
                    let safe_action = match p.outbound.as_str() {
                        "NotConfigured" => "NotConfigured",
                        _ => "Allow",
                    };
                    restore_cmds.push(format!(
                        "Set-NetFirewallProfile -Name '{}' -DefaultOutboundAction {}",
                        p.name, safe_action
                    ));
                }
            }
        }
    }
    if restore_cmds.is_empty() {
        restore_cmds.push(
            "Set-NetFirewallProfile -Profile Domain,Private,Public -DefaultOutboundAction Allow"
                .to_string(),
        );
    }

    let script = format!(
        "$ErrorActionPreference = 'Stop'; {}; Get-NetFirewallRule -DisplayName '{KS_PREFIX}*' -ErrorAction SilentlyContinue | Remove-NetFirewallRule",
        restore_cmds.join("; ")
    );
    run_ps(&script)?;
    let _ = std::fs::remove_file(state_file);
    Ok(())
}

/// Opens inbound TCP + UDP firewall rules for LAN proxy sharing, strictly scoped to `LocalSubnet`
/// on `Private,Domain` profiles (never exposed on untrusted Public Wi-Fi) and bound to `sing-box.exe`.
pub fn allow_lan_port(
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

    let prog_arg = match singbox_exe {
        Some(p) => {
            let abs = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
            format!(" -Program {}", ps_quote(&plain_path(&abs)))
        }
        None => String::new(),
    };

    let script = format!(
        "$ErrorActionPreference = 'Stop'; \
         Get-NetFirewallRule -DisplayName '{LAN_PREFIX}*' -ErrorAction SilentlyContinue | Remove-NetFirewallRule; \
         New-NetFirewallRule -DisplayName '{LAN_PREFIX}-TCP' -Direction Inbound -Protocol TCP -LocalPort {port} -RemoteAddress LocalSubnet{prog_arg} -Action Allow -Profile Private,Domain | Out-Null; \
         New-NetFirewallRule -DisplayName '{LAN_PREFIX}-UDP' -Direction Inbound -Protocol UDP -LocalPort {port} -RemoteAddress LocalSubnet{prog_arg} -Action Allow -Profile Private,Domain | Out-Null",
    );
    if let Err(e) = run_ps(&script) {
        let _ = remove_lan_rules(marker_file);
        return Err(format!("Failed to open LAN firewall port {port}: {e}"));
    }
    Ok(())
}

/// Removes all LoneShield LAN sharing firewall rules and deletes the marker file only on success.
pub fn remove_lan_rules(marker_file: &Path) -> Result<(), String> {
    let script = format!(
        "$ErrorActionPreference = 'Stop'; \
         $rules = Get-NetFirewallRule -DisplayName '{LAN_PREFIX}*' -ErrorAction SilentlyContinue; \
         if ($rules) {{ $rules | Remove-NetFirewallRule }}"
    );
    run_ps(&script)?;
    let _ = std::fs::remove_file(marker_file);
    Ok(())
}
