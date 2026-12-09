//! Windows integration. LoneShield changes only what belongs to its own TUN adapter
//! (the legacy Windows adapter name is "LoneShield").
//! Physical adapters, default routes, system DNS and firewall settings are never modified.

use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn hidden_command(program: &str) -> Command {
    let mut c = Command::new(program);
    c.creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    c
}

/// `net session` succeeds only from an elevated process.
pub fn is_elevated() -> bool {
    hidden_command("net")
        .arg("session")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// True when `pid` is a running sing-box.exe. Used before killing a process left by a previous
/// session, so an unrelated process that reused the PID is never touched.
pub fn is_singbox_pid(pid: u32) -> bool {
    let out = hidden_command("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])
        .output();
    match out {
        Ok(o) => {
            let text = String::from_utf8_lossy(&o.stdout).to_ascii_lowercase();
            text.contains("\"sing-box.exe\"")
        }
        Err(_) => false,
    }
}

pub fn kill_pid(pid: u32) -> bool {
    hidden_command("taskkill")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Removes only the routes that point at the LoneShield adapter. Safe to call when the adapter
/// does not exist (it then matches nothing).
pub fn remove_tun_routes(adapter: &str) -> Result<usize, String> {
    let script = format!(
        "$r = Get-NetRoute -InterfaceAlias '{adapter}' -ErrorAction SilentlyContinue; \
         $n = 0; foreach ($x in $r) {{ try {{ Remove-NetRoute -InputObject $x -Confirm:$false -ErrorAction Stop; $n++ }} catch {{}} }}; \
         Write-Output $n"
    );
    let out = hidden_command("powershell")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &script])
        .output()
        .map_err(|e| format!("Could not run PowerShell: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    Ok(text.trim().parse::<usize>().unwrap_or(0))
}

/// Verified by the sing-box process itself at spawn time; here we only check the adapter exists.
pub fn adapter_exists(adapter: &str) -> bool {
    let script = format!(
        "if (Get-NetAdapter -Name '{adapter}' -ErrorAction SilentlyContinue) {{ Write-Output 1 }} else {{ Write-Output 0 }}"
    );
    hidden_command("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "1")
        .unwrap_or(false)
}
