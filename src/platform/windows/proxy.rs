//! Windows WinINET System Proxy management for Proxy Mode.
//! Uses `INTERNET_OPTION_PER_CONNECTION_OPTION` to keep `Connections\DefaultConnectionSettings`
//! atomically in sync with registry values, prevents baseline poisoning (`127.0.0.1`), recovers
//! stuck proxies even if `sysproxy.json` is missing, and syncs interactive user hives on OTS-UAC.

use crate::platform::{atomic_replace_file, current_user_sid_string, process_user_sid_string};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Mutex;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Networking::WinInet::{
    InternetQueryOptionW, InternetSetOptionW, INTERNET_OPTION_PER_CONNECTION_OPTION,
    INTERNET_OPTION_REFRESH, INTERNET_OPTION_SETTINGS_CHANGED, INTERNET_PER_CONN_AUTOCONFIG_URL,
    INTERNET_PER_CONN_FLAGS, INTERNET_PER_CONN_OPTIONW, INTERNET_PER_CONN_OPTIONW_0,
    INTERNET_PER_CONN_OPTION_LISTW, INTERNET_PER_CONN_PROXY_BYPASS,
    INTERNET_PER_CONN_PROXY_SERVER, PROXY_TYPE_AUTO_DETECT, PROXY_TYPE_AUTO_PROXY_URL,
    PROXY_TYPE_DIRECT, PROXY_TYPE_PROXY,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, HKEY_USERS, KEY_READ, KEY_WRITE, REG_DWORD, REG_SAM_FLAGS, REG_SZ,
};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId};

const INET_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";
const BYPASS_LIST: &str = "localhost;127.*;10.*;172.16.*;172.17.*;172.18.*;172.19.*;172.20.*;172.21.*;172.22.*;172.23.*;172.24.*;172.25.*;172.26.*;172.27.*;172.28.*;172.29.*;172.30.*;172.31.*;192.168.*;*.local;<local>";

/// Serializes all WinINET proxy mutations (connect, disconnect, WM_ENDSESSION shutdown, unlock).
static PROXY_OP_LOCK: Mutex<()> = Mutex::new(());

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
struct SavedWinInet {
    proxy_enable: Option<u32>,
    proxy_server: Option<String>,
    proxy_override: Option<String>,
    #[serde(default)]
    auto_config_url: Option<String>,
    #[serde(default)]
    auto_detect: Option<bool>,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Detects the interactive desktop shell (`explorer.exe`) user SID when running under
/// Over-The-Shoulder UAC (standard user elevating with a different admin account).
fn interactive_other_user_sid() -> Option<String> {
    let cur_sid = current_user_sid_string()?;
    unsafe {
        let shell_hwnd = GetShellWindow();
        if shell_hwnd.0.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(shell_hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let shell_sid = process_user_sid_string(handle);
        let _ = CloseHandle(handle);
        shell_sid.filter(|s| !s.eq_ignore_ascii_case(&cur_sid))
    }
}

fn open_inet_key_in(root: HKEY, subkey_str: &str, access: REG_SAM_FLAGS) -> Result<HKEY, String> {
    let subkey = wide(subkey_str);
    let mut hkey = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR(subkey.as_ptr()),
            0,
            access,
            &mut hkey,
        )
    };
    if status.is_ok() {
        Ok(hkey)
    } else {
        Err(format!("Unable to open WinINET registry key: {status:?}"))
    }
}

fn open_primary_inet_key(access: REG_SAM_FLAGS) -> Result<(HKEY, bool), String> {
    if let Some(shell_sid) = interactive_other_user_sid() {
        let path = format!(r"{shell_sid}\{INET_SUBKEY}");
        if let Ok(hkey) = open_inet_key_in(HKEY_USERS, &path, access) {
            return Ok((hkey, true));
        }
    }
    Ok((open_inet_key_in(HKEY_CURRENT_USER, INET_SUBKEY, access)?, false))
}

fn read_dword(hkey: HKEY, name: &str) -> Option<u32> {
    let wname = wide(name);
    let mut val = 0u32;
    let mut size = core::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(wname.as_ptr()),
            None,
            None,
            Some(&mut val as *mut u32 as *mut u8),
            Some(&mut size),
        )
    };
    status.is_ok().then_some(val)
}

fn read_sz(hkey: HKEY, name: &str) -> Option<String> {
    let wname = wide(name);
    let mut size = 0u32;
    let first = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(wname.as_ptr()),
            None,
            None,
            None,
            Some(&mut size),
        )
    };
    if first.is_err() || size < 2 {
        return None;
    }
    let mut buf = vec![0u16; (size as usize).div_ceil(2)];
    let second = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(wname.as_ptr()),
            None,
            None,
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut size),
        )
    };
    if second.is_err() {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

fn write_dword(hkey: HKEY, name: &str, value: u32) -> Result<(), String> {
    let wname = wide(name);
    let bytes = value.to_le_bytes();
    let status = unsafe { RegSetValueExW(hkey, PCWSTR(wname.as_ptr()), 0, REG_DWORD, Some(&bytes)) };
    if status.is_ok() {
        Ok(())
    } else {
        Err(format!("Failed to write DWORD {name}: {status:?}"))
    }
}

fn write_sz(hkey: HKEY, name: &str, value: &str) -> Result<(), String> {
    let wname = wide(name);
    let wval = wide(value);
    let bytes = unsafe {
        std::slice::from_raw_parts(wval.as_ptr() as *const u8, wval.len() * 2)
    };
    let status = unsafe { RegSetValueExW(hkey, PCWSTR(wname.as_ptr()), 0, REG_SZ, Some(bytes)) };
    if status.is_ok() {
        Ok(())
    } else {
        Err(format!("Failed to write string {name}: {status:?}"))
    }
}

fn delete_value(hkey: HKEY, name: &str) {
    let wname = wide(name);
    let _ = unsafe { RegDeleteValueW(hkey, PCWSTR(wname.as_ptr())) };
}

/// Queries whether WPAD (`PROXY_TYPE_AUTO_DETECT`) is currently enabled in WinINET for HKCU.
fn query_wininet_auto_detect() -> Option<bool> {
    let mut opt = INTERNET_PER_CONN_OPTIONW {
        dwOption: INTERNET_PER_CONN_FLAGS,
        Value: INTERNET_PER_CONN_OPTIONW_0 { dwValue: 0 },
    };
    let mut list = INTERNET_PER_CONN_OPTION_LISTW {
        dwSize: core::mem::size_of::<INTERNET_PER_CONN_OPTION_LISTW>() as u32,
        pszConnection: PWSTR::null(),
        dwOptionCount: 1,
        dwOptionError: 0,
        pOptions: &mut opt,
    };
    let mut len = list.dwSize;
    let ok = unsafe {
        InternetQueryOptionW(
            None,
            INTERNET_OPTION_PER_CONNECTION_OPTION,
            Some(&mut list as *mut INTERNET_PER_CONN_OPTION_LISTW as *mut core::ffi::c_void),
            &mut len,
        )
        .is_ok()
    };
    if ok {
        Some((unsafe { opt.Value.dwValue } & PROXY_TYPE_AUTO_DETECT) != 0)
    } else {
        None
    }
}

fn notify_wininet_changed() {
    unsafe {
        let _ = InternetSetOptionW(None, INTERNET_OPTION_SETTINGS_CHANGED, None, 0);
        let _ = InternetSetOptionW(None, INTERNET_OPTION_REFRESH, None, 0);
    }
}

/// Applies proxy settings via WinINET `INTERNET_OPTION_PER_CONNECTION_OPTION` so BOTH legacy
/// registry keys AND the binary `Connections\DefaultConnectionSettings` blob stay in sync.
fn apply_wininet_per_connection(
    enabled: bool,
    server: Option<&str>,
    bypass: Option<&str>,
    pac_url: Option<&str>,
    auto_detect: bool,
) {
    let mut flags = PROXY_TYPE_DIRECT;
    if enabled && server.is_some_and(|s| !s.is_empty()) {
        flags |= PROXY_TYPE_PROXY;
    }
    if pac_url.is_some_and(|s| !s.is_empty()) {
        flags |= PROXY_TYPE_AUTO_PROXY_URL;
    }
    if auto_detect {
        flags |= PROXY_TYPE_AUTO_DETECT;
    }

    let mut w_server = wide(server.unwrap_or(""));
    let mut w_bypass = wide(bypass.unwrap_or(""));
    let mut w_pac = wide(pac_url.unwrap_or(""));

    let mut opts = [
        INTERNET_PER_CONN_OPTIONW {
            dwOption: INTERNET_PER_CONN_FLAGS,
            Value: INTERNET_PER_CONN_OPTIONW_0 { dwValue: flags },
        },
        INTERNET_PER_CONN_OPTIONW {
            dwOption: INTERNET_PER_CONN_PROXY_SERVER,
            Value: INTERNET_PER_CONN_OPTIONW_0 {
                pszValue: PWSTR(w_server.as_mut_ptr()),
            },
        },
        INTERNET_PER_CONN_OPTIONW {
            dwOption: INTERNET_PER_CONN_PROXY_BYPASS,
            Value: INTERNET_PER_CONN_OPTIONW_0 {
                pszValue: PWSTR(w_bypass.as_mut_ptr()),
            },
        },
        INTERNET_PER_CONN_OPTIONW {
            dwOption: INTERNET_PER_CONN_AUTOCONFIG_URL,
            Value: INTERNET_PER_CONN_OPTIONW_0 {
                pszValue: PWSTR(w_pac.as_mut_ptr()),
            },
        },
    ];

    let mut list = INTERNET_PER_CONN_OPTION_LISTW {
        dwSize: core::mem::size_of::<INTERNET_PER_CONN_OPTION_LISTW>() as u32,
        pszConnection: PWSTR::null(),
        dwOptionCount: opts.len() as u32,
        dwOptionError: 0,
        pOptions: opts.as_mut_ptr(),
    };

    unsafe {
        let _ = InternetSetOptionW(
            None,
            INTERNET_OPTION_PER_CONNECTION_OPTION,
            Some(&mut list as *mut INTERNET_PER_CONN_OPTION_LISTW as *const core::ffi::c_void),
            list.dwSize,
        );
    }
    notify_wininet_changed();
}

fn looks_like_loneshield_loopback_proxy(server: Option<&str>, override_list: Option<&str>) -> bool {
    let is_loopback = server.is_some_and(|s| {
        let lo = s.trim().to_ascii_lowercase();
        lo.starts_with("127.0.0.1:")
            || lo.starts_with("localhost:")
            || lo.starts_with("[::1]:")
            || lo.contains("=127.0.0.1:")
    });
    if !is_loopback {
        return false;
    }
    override_list.is_some_and(|o| o.trim() == BYPASS_LIST)
}

pub fn enable_system_proxy(state_file: &Path, port: u16) -> Result<(), String> {
    let _op_guard = PROXY_OP_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (hkey, is_other_hive) = open_primary_inet_key(KEY_READ | KEY_WRITE)?;
    let proxy_addr = format!("127.0.0.1:{port}");
    let res = (|| {
        if !state_file.exists() {
            let cur_enable = read_dword(hkey, "ProxyEnable");
            let cur_server = read_sz(hkey, "ProxyServer");
            let cur_override = read_sz(hkey, "ProxyOverride");
            let cur_pac = read_sz(hkey, "AutoConfigURL");
            let cur_auto_detect = if is_other_hive {
                None
            } else {
                query_wininet_auto_detect()
            };

            // Guard against baseline poisoning: if a previous LoneShield crash left 127.0.0.1
            // engaged in WinINET, record a clean disabled baseline instead of locking it in!
            let saved = if cur_enable == Some(1)
                && looks_like_loneshield_loopback_proxy(
                    cur_server.as_deref(),
                    cur_override.as_deref(),
                ) {
                SavedWinInet {
                    proxy_enable: Some(0),
                    proxy_server: None,
                    proxy_override: None,
                    auto_config_url: cur_pac,
                    auto_detect: cur_auto_detect,
                }
            } else {
                SavedWinInet {
                    proxy_enable: cur_enable,
                    proxy_server: cur_server,
                    proxy_override: cur_override,
                    auto_config_url: cur_pac,
                    auto_detect: cur_auto_detect,
                }
            };
            if let Some(dir) = state_file.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let body = serde_json::to_vec_pretty(&saved).map_err(|e| e.to_string())?;
            let tmp = state_file.with_extension(format!("tmp-{}", crate::state::new_id()));
            std::fs::write(&tmp, body)
                .map_err(|e| format!("Failed to save system proxy baseline: {e}"))?;
            atomic_replace_file(&tmp, state_file).map_err(|e| {
                let _ = std::fs::remove_file(&tmp);
                format!("Failed to commit system proxy baseline: {e}")
            })?;
        }
        delete_value(hkey, "AutoConfigURL");
        write_dword(hkey, "ProxyEnable", 1)?;
        write_sz(hkey, "ProxyServer", &proxy_addr)?;
        write_sz(hkey, "ProxyOverride", BYPASS_LIST)?;
        if !is_other_hive {
            apply_wininet_per_connection(true, Some(&proxy_addr), Some(BYPASS_LIST), None, false);
        } else {
            // Under OTS-UAC we edited `HKEY_USERS\<shell_sid>` directly; do NOT overwrite the
            // elevated admin account's separate HKCU profile via `InternetSetOptionW`!
            notify_wininet_changed();
        }
        Ok(())
    })();
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    res
}

pub fn restore_system_proxy(state_file: &Path) -> Result<(), String> {
    let _op_guard = PROXY_OP_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let has_marker = state_file.exists();
    let (hkey, is_other_hive) = open_primary_inet_key(KEY_READ | KEY_WRITE)?;
    let res = (|| {
        if !has_marker {
            // Recovery without `sysproxy.json`: only clear if registry unmistakably holds
            // LoneShield's own loopback proxy + bypass signature, preserving any PAC/WPAD config!
            let cur_enable = read_dword(hkey, "ProxyEnable");
            let cur_server = read_sz(hkey, "ProxyServer");
            let cur_override = read_sz(hkey, "ProxyOverride");
            if cur_enable == Some(1)
                && looks_like_loneshield_loopback_proxy(
                    cur_server.as_deref(),
                    cur_override.as_deref(),
                )
            {
                let cur_pac = read_sz(hkey, "AutoConfigURL");
                let cur_auto_detect = if is_other_hive {
                    false
                } else {
                    query_wininet_auto_detect().unwrap_or(false)
                };
                write_dword(hkey, "ProxyEnable", 0)?;
                delete_value(hkey, "ProxyServer");
                delete_value(hkey, "ProxyOverride");
                if !is_other_hive {
                    apply_wininet_per_connection(
                        false,
                        None,
                        None,
                        cur_pac.as_deref(),
                        cur_auto_detect,
                    );
                } else {
                    notify_wininet_changed();
                }
            }
            return Ok(());
        }

        // Fail safely if the saved baseline file is unreadable/corrupt instead of wiping corporate proxy settings!
        let raw_bytes = std::fs::read(state_file)
            .map_err(|e| format!("Failed to read saved system proxy baseline: {e}"))?;
        let mut saved: SavedWinInet = serde_json::from_slice(&raw_bytes)
            .map_err(|e| format!("Corrupt system proxy baseline JSON: {e}"))?;
        // Never restore a poisoned LoneShield loopback proxy baseline.
        if saved.proxy_enable == Some(1)
            && looks_like_loneshield_loopback_proxy(
                saved.proxy_server.as_deref(),
                saved.proxy_override.as_deref(),
            )
        {
            saved.proxy_enable = Some(0);
            saved.proxy_server = None;
            saved.proxy_override = None;
        }

        let enabled_val = saved.proxy_enable.unwrap_or(0);
        write_dword(hkey, "ProxyEnable", enabled_val)?;
        match &saved.proxy_server {
            Some(s) => write_sz(hkey, "ProxyServer", s)?,
            None => delete_value(hkey, "ProxyServer"),
        }
        match &saved.proxy_override {
            Some(o) => write_sz(hkey, "ProxyOverride", o)?,
            None => delete_value(hkey, "ProxyOverride"),
        }
        match &saved.auto_config_url {
            Some(pac) => write_sz(hkey, "AutoConfigURL", pac)?,
            None => delete_value(hkey, "AutoConfigURL"),
        }
        if !is_other_hive {
            apply_wininet_per_connection(
                enabled_val != 0,
                saved.proxy_server.as_deref(),
                saved.proxy_override.as_deref(),
                saved.auto_config_url.as_deref(),
                saved.auto_detect.unwrap_or(false),
            );
        } else {
            notify_wininet_changed();
        }
        Ok(())
    })();
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if res.is_ok() && has_marker {
        let _ = std::fs::remove_file(state_file);
    }
    res
}
