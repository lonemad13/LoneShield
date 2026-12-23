//! Windows elevated startup scheduled task and visible application enumeration (for Gaming mode).

use crate::win::{plain_path, ps_quote, run_ps};
use std::collections::BTreeMap;
use std::path::Path;
use windows::core::PWSTR;
use windows::Win32::Foundation::{BOOL, CloseHandle, HWND, LPARAM};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
};

const TASK_NAME: &str = "LoneShield-Autostart";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunningApp {
    pub exe: String,
    pub title: String,
}

pub fn set_autostart(enabled: bool, exe_path: &Path) -> Result<(), String> {
    if !crate::win::is_elevated() {
        return Err("Administrator privileges are required to change Windows autostart".into());
    }
    if enabled {
        let abs = std::fs::canonicalize(exe_path).unwrap_or_else(|_| exe_path.to_path_buf());
        let exe = plain_path(&abs);
        // Quote the executable path explicitly in Task Scheduler to eliminate CWE-428 unquoted-path hazards.
        let quoted_exe = format!("\"{exe}\"");
        let script = format!(
            "$ErrorActionPreference = 'Stop'; \
             $id = [System.Security.Principal.WindowsIdentity]::GetCurrent(); \
             $user = $id.Name; \
             $action = New-ScheduledTaskAction -Execute {exe} -Argument '--minimized'; \
             $trigger = New-ScheduledTaskTrigger -AtLogOn -User $user; \
             $principal = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Highest; \
             $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero); \
             Register-ScheduledTask -TaskName '{TASK_NAME}' -Action $action -Trigger $trigger -Principal $principal -Settings $settings -Force | Out-Null",
            exe = ps_quote(&quoted_exe),
        );
        run_ps(&script)?;
    } else {
        let script = format!(
            "$ErrorActionPreference = 'Stop'; \
             $t = Get-ScheduledTask -TaskName '{TASK_NAME}' -ErrorAction SilentlyContinue; \
             if ($t) {{ Unregister-ScheduledTask -TaskName '{TASK_NAME}' -Confirm:$false }}"
        );
        run_ps(&script)?;
    }
    Ok(())
}

/// Enumerates visible top-level desktop windows and returns unique `(exe, window_title)` entries.
pub fn running_programs() -> Vec<RunningApp> {
    let mut found: BTreeMap<String, String> = BTreeMap::new();

    unsafe extern "system" fn callback(hwnd: HWND, lparam: LPARAM) -> BOOL {
        if !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return BOOL(1);
        }
        let mut title_buf = vec![0u16; (len as usize) + 1];
        let copied = GetWindowTextW(hwnd, &mut title_buf);
        if copied <= 0 {
            return BOOL(1);
        }
        let title = String::from_utf16_lossy(&title_buf[..copied as usize]).trim().to_string();
        if title.is_empty() {
            return BOOL(1);
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return BOOL(1);
        }
        if let Ok(proc_handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            let mut path_buf = vec![0u16; 1024];
            let mut path_len = path_buf.len() as u32;
            let ok = QueryFullProcessImageNameW(
                proc_handle,
                PROCESS_NAME_WIN32,
                PWSTR(path_buf.as_mut_ptr()),
                &mut path_len,
            )
            .is_ok();
            let _ = CloseHandle(proc_handle);
            if ok && path_len > 0 {
                let full = String::from_utf16_lossy(&path_buf[..path_len as usize]);
                if let Some(exe) = full.rsplit(['\\', '/']).next() {
                    let lower = exe.to_ascii_lowercase();
                    if lower.ends_with(".exe")
                        && !matches!(
                            lower.as_str(),
                            "loneshield.exe"
                                | "explorer.exe"
                                | "textinputhost.exe"
                                | "applicationframehost.exe"
                                | "shellexperiencehost.exe"
                                | "searchhost.exe"
                        )
                    {
                        let map = &mut *(lparam.0 as *mut BTreeMap<String, String>);
                        map.entry(lower).or_insert(title);
                    }
                }
            }
        }
        BOOL(1)
    }

    unsafe {
        let ptr = &mut found as *mut BTreeMap<String, String> as isize;
        let _ = EnumWindows(Some(callback), LPARAM(ptr));
    }

    found
        .into_iter()
        .map(|(exe, title)| RunningApp { exe, title })
        .collect()
}

/// Curated popular desktop executables merged after live visible apps in the Split Tunneling
/// picker so users can toggle browsers, messengers, dev tools, and launchers even when closed.
const COMMON_DESKTOP_APPS: &[(&str, &str)] = &[
    ("chrome.exe", "Google Chrome"),
    ("msedge.exe", "Microsoft Edge"),
    ("firefox.exe", "Mozilla Firefox"),
    ("brave.exe", "Brave Browser"),
    ("opera.exe", "Opera"),
    ("vivaldi.exe", "Vivaldi"),
    ("telegram.exe", "Telegram Desktop"),
    ("discord.exe", "Discord"),
    ("whatsapp.exe", "WhatsApp"),
    ("slack.exe", "Slack"),
    ("spotify.exe", "Spotify"),
    ("code.exe", "Visual Studio Code"),
    ("cursor.exe", "Cursor"),
    ("windsurf.exe", "Windsurf"),
    ("steam.exe", "Steam"),
    ("epicgameslauncher.exe", "Epic Games Launcher"),
    ("battle.net.exe", "Battle.net"),
    ("idman.exe", "Internet Download Manager"),
    ("qbittorrent.exe", "qBittorrent"),
    ("eitaa.exe", "Eitaa (ایتا)"),
    ("bale.exe", "Bale (بله)"),
    ("rubika.exe", "Rubika (روبیکا)"),
    ("shad.exe", "Shad (شاد)"),
];

/// Returns live running Windows apps merged with curated popular desktop apps (deduplicated by `.exe`).
pub fn discover_split_tunnel_apps() -> Vec<RunningApp> {
    let mut map: BTreeMap<String, String> = BTreeMap::new();
    for app in running_programs() {
        map.entry(app.exe).or_insert(app.title);
    }
    for &(exe, label) in COMMON_DESKTOP_APPS {
        map.entry(exe.to_string())
            .or_insert_with(|| label.to_string());
    }
    map.into_iter()
        .map(|(exe, title)| RunningApp { exe, title })
        .collect()
}
