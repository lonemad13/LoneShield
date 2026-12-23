//! Windows elevated startup scheduled task (with admin-ACL enforcement and env-var parameter
//! passing) and visible application enumeration (for Gaming mode & Split Tunneling).

use crate::win::{is_path_admin_protected, plain_path, run_ps_with_env};
use std::collections::BTreeMap;
use std::path::Path;
use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM};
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
        // Security (SEC-10): Refuse registering a `-RunLevel Highest` scheduled task for a binary
        // residing in a user-writable directory (such as Downloads/Desktop), preventing silent EoP.
        if !is_path_admin_protected(&abs) {
            return Err(
                "For security, elevated Windows autostart requires LoneShield to be installed in an administrator-protected folder (e.g. C:\\Program Files\\LoneShield)."
                    .into(),
            );
        }
        let exe = plain_path(&abs);
        // Quote the executable path explicitly in Task Scheduler (CWE-428) and pass via env var
        // so NO path characters (quotes, Unicode quotes, `$`, backticks) ever touch PowerShell syntax.
        let quoted_exe = format!("\"{exe}\"");
        let script = format!(
            "$ErrorActionPreference = 'Stop'; \
             $id = [System.Security.Principal.WindowsIdentity]::GetCurrent(); \
             $user = $id.Name; \
             $action = New-ScheduledTaskAction -Execute $env:LONESHIELD_AUTOSTART_EXE -Argument '--minimized'; \
             $trigger = New-ScheduledTaskTrigger -AtLogOn -User $user; \
             $principal = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Highest; \
             $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero); \
             Register-ScheduledTask -TaskName '{TASK_NAME}' -Action $action -Trigger $trigger -Principal $principal -Settings $settings -Force | Out-Null",
        );
        run_ps_with_env(&script, &[("LONESHIELD_AUTOSTART_EXE", &quoted_exe)])?;
    } else {
        let script = format!(
            "$ErrorActionPreference = 'Stop'; \
             $t = Get-ScheduledTask -TaskName '{TASK_NAME}' -ErrorAction SilentlyContinue; \
             if ($t) {{ Unregister-ScheduledTask -TaskName '{TASK_NAME}' -Confirm:$false }}"
        );
        run_ps_with_env(&script, &[])?;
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
        let title = String::from_utf16_lossy(&title_buf[..copied as usize])
            .trim()
            .to_string();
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

/// Curated popular desktop executables (with bilingual EN + FA labels so Persian search works
/// for Chrome, Telegram, Eitaa, Bale, Rubika, etc., whether closed or currently running).
const COMMON_DESKTOP_APPS: &[(&str, &str, &str)] = &[
    ("chrome.exe", "Google Chrome", "کروم"),
    ("msedge.exe", "Microsoft Edge", "اج"),
    ("firefox.exe", "Mozilla Firefox", "فایرفاکس"),
    ("brave.exe", "Brave Browser", "بریو"),
    ("opera.exe", "Opera", "اپرا"),
    ("vivaldi.exe", "Vivaldi", "ویوالدی"),
    ("telegram.exe", "Telegram Desktop", "تلگرام"),
    ("discord.exe", "Discord", "دیسکورد"),
    ("whatsapp.exe", "WhatsApp", "واتساپ"),
    ("slack.exe", "Slack", "اسلک"),
    ("spotify.exe", "Spotify", "اسپاتیفای"),
    ("code.exe", "Visual Studio Code", "وی‌اس کد"),
    ("cursor.exe", "Cursor", "کرسر"),
    ("windsurf.exe", "Windsurf", "ویندسرف"),
    ("steam.exe", "Steam", "استیم"),
    ("epicgameslauncher.exe", "Epic Games Launcher", "اپیک گیمز"),
    ("battle.net.exe", "Battle.net", "بتل‌نت"),
    ("idman.exe", "Internet Download Manager", "آی‌دی‌ام"),
    ("qbittorrent.exe", "qBittorrent", "تورنت"),
    ("eitaa.exe", "Eitaa", "ایتا"),
    ("bale.exe", "Bale", "بله"),
    ("rubika.exe", "Rubika", "روبیکا"),
    ("shad.exe", "Shad", "شاد"),
    ("soroushplus.exe", "Soroush+", "سروش"),
    ("igap.exe", "iGap", "آی‌گپ"),
];

/// Returns live running Windows apps merged with curated popular desktop apps (deduplicated by `.exe`),
/// preserving bilingual Persian search aliases even when those apps are currently open.
pub fn discover_split_tunnel_apps() -> Vec<RunningApp> {
    let mut map: BTreeMap<String, String> = BTreeMap::new();
    for app in running_programs() {
        map.entry(app.exe).or_insert(app.title);
    }
    for &(exe, en_label, fa_alias) in COMMON_DESKTOP_APPS {
        let curated = format!("{en_label} ({fa_alias})");
        match map.get_mut(exe) {
            Some(existing) => {
                // Keep live window title, but append Persian alias if missing so Persian search hits!
                if !existing.contains(fa_alias) {
                    existing.push_str(&format!(" ({fa_alias})"));
                }
            }
            None => {
                map.insert(exe.to_string(), curated);
            }
        }
    }
    map.into_iter()
        .map(|(exe, title)| RunningApp { exe, title })
        .collect()
}
