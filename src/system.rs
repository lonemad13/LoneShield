//! Windows system features: the opt-in kill switch and "start with Windows".
//!
//! Both use PowerShell cmdlets instead of `netsh`, because `netsh` output is localised and its
//! text changes with the Windows language. The kill switch records the original firewall profile
//! defaults before it changes anything, so disabling it restores exactly what was there.

use crate::netwin::hidden_command;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const KS_PREFIX: &str = "LoneShield-KS";
/// Firewall rule letting devices on the local network reach the LAN sharing port.
pub const LAN_RULE: &str = "LoneShield-LAN";

/// Opens `port` (TCP and UDP) to devices on the local subnet only, on every network profile
/// (Windows often calls a home network "Public").
pub fn allow_lan_port(port: u16) -> Result<(), String> {
    run_ps(&format!(
        "$ErrorActionPreference = 'Stop'; \
         Get-NetFirewallRule -DisplayName '{LAN_RULE}*' -ErrorAction SilentlyContinue | Remove-NetFirewallRule; \
         New-NetFirewallRule -DisplayName '{LAN_RULE}-tcp' -Direction Inbound -Protocol TCP -LocalPort {port} -RemoteAddress LocalSubnet -Action Allow -Profile Any | Out-Null; \
         New-NetFirewallRule -DisplayName '{LAN_RULE}-udp' -Direction Inbound -Protocol UDP -LocalPort {port} -RemoteAddress LocalSubnet -Action Allow -Profile Any | Out-Null"
    ))
    .map(|_| ())
}

pub fn remove_lan_rule() {
    let _ = run_ps(&format!("Get-NetFirewallRule -DisplayName '{LAN_RULE}*' -ErrorAction SilentlyContinue | Remove-NetFirewallRule"));
}
pub const AUTOSTART_TASK: &str = "LoneShield-Autostart";

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SavedProfile {
    pub name: String,
    /// The DefaultOutboundAction value before the kill switch changed it ("Allow", "Block", ...).
    pub outbound: String,
}

/// Stored in the runtime folder while the kill switch is active. Its presence means the firewall
/// default was changed by us and must be restored.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct KillSwitchFile {
    pub profiles: Vec<SavedProfile>,
}

fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// Runs a PowerShell script with no window and returns stdout, or stderr as the error.
pub fn run_ps(script: &str) -> Result<String, String> {
    let out = hidden_command("powershell")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script])
        .output()
        .map_err(|e| format!("Could not run PowerShell: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if err.is_empty() { "PowerShell command failed".into() } else { err })
    }
}

fn read_firewall_defaults() -> Result<Vec<SavedProfile>, String> {
    let json = run_ps(
        "Get-NetFirewallProfile | ForEach-Object { [pscustomobject]@{ Name = [string]$_.Name; Outbound = [string]$_.DefaultOutboundAction } } | ConvertTo-Json -Compress",
    )?;
    if json.is_empty() {
        return Err("No firewall profiles were found".into());
    }
    let v: serde_json::Value = serde_json::from_str(&json).map_err(|_| "Unexpected firewall profile output".to_string())?;
    let items: Vec<serde_json::Value> = if v.is_array() {
        v.as_array().cloned().unwrap_or_default()
    } else {
        vec![v]
    };
    let mut out = Vec::new();
    for item in items {
        let name = item.get("Name").and_then(|x| x.as_str()).unwrap_or("").to_string();
        let outbound = item.get("Outbound").and_then(|x| x.as_str()).unwrap_or("").to_string();
        if !name.is_empty() && !outbound.is_empty() {
            out.push(SavedProfile { name, outbound });
        }
    }
    if out.is_empty() {
        return Err("Could not read firewall profile defaults".into());
    }
    Ok(out)
}

/// Blocks outbound traffic except: the TUN adapter (so every program can reach the tunnel), the
/// sing-box process (so it can reach the proxy server over the physical NIC), and LoneShield itself.
/// The original defaults are written to `state_file` first; on any failure they are restored.
pub fn enable_kill_switch(state_file: &Path, singbox: &Path, loneshield_exe: &Path, tun: &str) -> Result<(), String> {
    let saved = read_firewall_defaults()?;
    let singbox_plain = plain_path(singbox);
    let loneshield_plain = plain_path(loneshield_exe);
    let file = KillSwitchFile { profiles: saved };
    let body = serde_json::to_vec_pretty(&file).map_err(|e| e.to_string())?;
    std::fs::write(state_file, body).map_err(|e| format!("Cannot save kill-switch state: {e}"))?;

    let script = format!(
        "$ErrorActionPreference = 'Stop'; \
         Get-NetFirewallRule -DisplayName '{KS_PREFIX}*' -ErrorAction SilentlyContinue | Remove-NetFirewallRule; \
         New-NetFirewallRule -DisplayName '{KS_PREFIX}-tun' -Direction Outbound -InterfaceAlias {tun} -Action Allow -Profile Any | Out-Null; \
         New-NetFirewallRule -DisplayName '{KS_PREFIX}-singbox' -Direction Outbound -Program {sb} -Action Allow -Profile Any | Out-Null; \
         New-NetFirewallRule -DisplayName '{KS_PREFIX}-loneshield' -Direction Outbound -Program {rx} -Action Allow -Profile Any | Out-Null; \
         Set-NetFirewallProfile -Profile Domain,Private,Public -DefaultOutboundAction Block",
        tun = ps_quote(tun),
        sb = ps_quote(&singbox_plain),
        rx = ps_quote(&loneshield_plain),
    );
    if let Err(e) = run_ps(&script) {
        let _ = disable_kill_switch(state_file);
        return Err(format!("{e} (sing-box: {singbox_plain}, LoneShield: {loneshield_plain})"));
    }
    Ok(())
}

/// Restores the saved firewall defaults and removes the kill-switch rules. Safe to call when the
/// kill switch is not active (it then only removes leftover rules, if any).
pub fn disable_kill_switch(state_file: &Path) -> Result<(), String> {
    let saved: Option<KillSwitchFile> = std::fs::read(state_file)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok());
    let mut script = String::from("$ErrorActionPreference = 'Continue'; ");
    script.push_str(&format!(
        "Get-NetFirewallRule -DisplayName '{KS_PREFIX}*' -ErrorAction SilentlyContinue | Remove-NetFirewallRule; "
    ));
    if let Some(file) = &saved {
        for p in &file.profiles {
            script.push_str(&format!(
                "Set-NetFirewallProfile -Name {} -DefaultOutboundAction {} -ErrorAction Continue; ",
                ps_quote(&p.name),
                ps_quote(&p.outbound)
            ));
        }
    }
    let result = run_ps(&script);
    if result.is_ok() || saved.is_none() {
        let _ = std::fs::remove_file(state_file);
    }
    result.map(|_| ())
}

pub fn kill_switch_active(state_file: &Path) -> bool {
    state_file.exists()
}

/// Creates or removes the logon task. The task runs elevated (RunLevel Highest), so the app
/// starts without a UAC prompt, and it starts minimised to the tray.
pub fn set_autostart(enabled: bool, exe: &Path) -> Result<(), String> {
    let script = if enabled {
        format!(
            "$ErrorActionPreference = 'Stop'; \
             $a = New-ScheduledTaskAction -Execute {exe} -Argument '--minimized'; \
             $t = New-ScheduledTaskTrigger -AtLogOn -User $env:USERNAME; \
             $p = New-ScheduledTaskPrincipal -UserId $env:USERNAME -LogonType Interactive -RunLevel Highest; \
             $s = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero); \
             Register-ScheduledTask -TaskName '{AUTOSTART_TASK}' -Action $a -Trigger $t -Principal $p -Settings $s -Force | Out-Null",
            exe = ps_quote(&exe.to_string_lossy())
        )
    } else {
        format!("Unregister-ScheduledTask -TaskName '{AUTOSTART_TASK}' -Confirm:$false -ErrorAction SilentlyContinue")
    };
    run_ps(&script).map(|_| ())
}

pub fn autostart_enabled() -> bool {
    run_ps(&format!(
        "if (Get-ScheduledTask -TaskName '{AUTOSTART_TASK}' -ErrorAction SilentlyContinue) {{ '1' }} else {{ '0' }}"
    ))
    .map(|s| s.trim() == "1")
    .unwrap_or(false)
}


/// Windows path as a plain string: strips the `\?\` extended-length prefix some APIs return.
pub fn plain_path(p: &Path) -> String {
    let s = p.to_string_lossy().into_owned();
    s.strip_prefix(r"\\?\").map(|x| x.to_string()).unwrap_or(s)
}

/// Programs with a visible window, as lower-case exe names, sorted. Used to pick games in
/// Gaming mode; background services are left out so the list stays short.
pub fn running_programs() -> Vec<String> {
    let script = "Get-Process | Where-Object { $_.MainWindowHandle -ne 0 -and $_.ProcessName } | ForEach-Object { $_.ProcessName + '.exe' }";
    let mut names: Vec<String> = run_ps(script)
        .unwrap_or_default()
        .lines()
        .map(|l| l.trim().to_ascii_lowercase())
        .filter(|l| !l.is_empty() && l.ends_with(".exe"))
        .filter(|l| !matches!(l.as_str(), "loneshield.exe" | "explorer.exe" | "applicationframehost.exe" | "textinputhost.exe" | "searchhost.exe" | "shellexperiencehost.exe" | "startmenuexperiencehost.exe"))
        .collect();
    names.sort();
    names.dedup();
    names
}

/// Prefix of LoneShield's QoS policies (upload limits).
pub const QOS_PREFIX: &str = "LoneShield-BW-";

/// Applies upload limits as Windows QoS policies in the active store (not kept across a
/// reboot; LoneShield applies them again at start). Removes LoneShield policies no longer wanted, then
/// reads back which policies Windows holds. Returns (program, limit in kbit/s) of each one in
/// effect. Windows can only throttle what a program sends: there is no download limit.
pub fn apply_bandwidth_limits(limits: &[crate::model::BandwidthLimit]) -> Result<Vec<(String, u64)>, String> {
    let mut script = format!("$ErrorActionPreference = 'Stop'; Get-NetQosPolicy -PolicyStore ActiveStore -ErrorAction SilentlyContinue | Where-Object {{ $_.Name -like '{QOS_PREFIX}*' }} | Remove-NetQosPolicy -PolicyStore ActiveStore -Confirm:$false; ");
    for l in limits.iter().filter(|l| l.enabled && l.upload_kbps > 0) {
        let exe = crate::model::program_name(&l.program)?;
        script.push_str(&format!(
            "New-NetQosPolicy -Name {} -AppPathNameMatchCondition {} -ThrottleRateActionBitsPerSecond {} -PolicyStore ActiveStore | Out-Null; ",
            ps_quote(&format!("{QOS_PREFIX}{exe}")),
            ps_quote(&exe),
            l.upload_kbps as u64 * 1000
        ));
    }
    run_ps(&script)?;
    read_bandwidth_limits()
}

/// LoneShield QoS policies Windows holds now: (program, kbit/s).
pub fn read_bandwidth_limits() -> Result<Vec<(String, u64)>, String> {
    let json = run_ps(&format!(
        "@(Get-NetQosPolicy -PolicyStore ActiveStore -ErrorAction SilentlyContinue | Where-Object {{ $_.Name -like '{QOS_PREFIX}*' }} | ForEach-Object {{ [pscustomobject]@{{ App = [string]$_.AppPathName; Bps = [uint64]$_.ThrottleRateAction }} }}) | ConvertTo-Json -Compress"
    ))?;
    if json.trim().is_empty() {
        return Ok(Vec::new());
    }
    let v: serde_json::Value = serde_json::from_str(&json).map_err(|_| "Unexpected QoS policy output".to_string())?;
    let items = if v.is_array() { v.as_array().cloned().unwrap_or_default() } else { vec![v] };
    Ok(items
        .iter()
        .filter_map(|i| Some((i.get("App")?.as_str()?.to_ascii_lowercase(), i.get("Bps")?.as_u64()? / 1000)))
        .collect())
}
