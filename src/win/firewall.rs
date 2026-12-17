//! Idempotent Windows Defender Firewall Kill Switch.
//! Preserves original outbound defaults in `killswitch.json` and NEVER overwrites an already-saved
//! baseline so repeated enables can never permanently lock out internet access.

use crate::win::{plain_path, ps_quote, run_ps};
use serde::{Deserialize, Serialize};
use std::path::Path;

const KS_PREFIX: &str = "LoneShield-KillSwitch";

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
    if !state_file.exists() {
        let profiles = read_firewall_defaults()?;
        let baseline = FirewallBaseline { profiles };
        let body = serde_json::to_vec_pretty(&baseline).map_err(|e| e.to_string())?;
        if let Some(dir) = state_file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        std::fs::write(state_file, body)
            .map_err(|e| format!("Failed to persist kill switch baseline: {e}"))?;
    }

    let sb = plain_path(singbox_exe);
    let ls = plain_path(loneshield_exe);
    let script = format!(
        "$ErrorActionPreference = 'Stop'; \
         Get-NetFirewallRule -DisplayName '{KS_PREFIX}*' -ErrorAction SilentlyContinue | Remove-NetFirewallRule; \
         New-NetFirewallRule -DisplayName '{KS_PREFIX}-TUN' -Direction Outbound -InterfaceAlias {tun} -Action Allow -Profile Any | Out-Null; \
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

/// Restores saved outbound firewall defaults and removes all LoneShield kill switch rules.
pub fn disable_kill_switch(state_file: &Path) -> Result<(), String> {
    let mut restore_cmds = Vec::new();
    if let Ok(bytes) = std::fs::read(state_file) {
        if let Ok(baseline) = serde_json::from_slice::<FirewallBaseline>(&bytes) {
            for p in baseline.profiles {
                if matches!(p.name.as_str(), "Domain" | "Private" | "Public")
                    && matches!(p.outbound.as_str(), "Allow" | "Block" | "NotConfigured")
                {
                    restore_cmds.push(format!(
                        "Set-NetFirewallProfile -Name '{}' -DefaultOutboundAction {}",
                        p.name, p.outbound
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
        "{}; Get-NetFirewallRule -DisplayName '{KS_PREFIX}*' -ErrorAction SilentlyContinue | Remove-NetFirewallRule",
        restore_cmds.join("; ")
    );
    run_ps(&script)?;
    let _ = std::fs::remove_file(state_file);
    Ok(())
}
