//! Windows WinINET System Proxy management for Proxy Mode.
//! Saves the user's prior HKCU Internet Settings before applying `127.0.0.1:<port>` and restores
//! them cleanly on disconnect or crash recovery.

use serde::{Deserialize, Serialize};
use std::path::Path;
use windows::core::PCWSTR;
use windows::Win32::Networking::WinInet::{
    InternetSetOptionW, INTERNET_OPTION_REFRESH, INTERNET_OPTION_SETTINGS_CHANGED,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_DWORD, REG_SZ,
};

const INET_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";
const BYPASS_LIST: &str = "localhost;127.*;10.*;172.16.*;172.17.*;172.18.*;172.19.*;172.20.*;172.21.*;172.22.*;172.23.*;172.24.*;172.25.*;172.26.*;172.27.*;172.28.*;172.29.*;172.30.*;172.31.*;192.168.*;*.local;<local>";

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
struct SavedWinInet {
    proxy_enable: Option<u32>,
    proxy_server: Option<String>,
    proxy_override: Option<String>,
    #[serde(default)]
    auto_config_url: Option<String>,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn open_inet_key(access: windows::Win32::System::Registry::REG_SAM_FLAGS) -> Result<HKEY, String> {
    let subkey = wide(INET_SUBKEY);
    let mut hkey = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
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

fn notify_wininet() {
    unsafe {
        let _ = InternetSetOptionW(None, INTERNET_OPTION_SETTINGS_CHANGED, None, 0);
        let _ = InternetSetOptionW(None, INTERNET_OPTION_REFRESH, None, 0);
    }
}

pub fn enable_system_proxy(state_file: &Path, port: u16) -> Result<(), String> {
    let hkey = open_inet_key(KEY_READ | KEY_WRITE)?;
    let res = (|| {
        if !state_file.exists() {
            let saved = SavedWinInet {
                proxy_enable: read_dword(hkey, "ProxyEnable"),
                proxy_server: read_sz(hkey, "ProxyServer"),
                proxy_override: read_sz(hkey, "ProxyOverride"),
                auto_config_url: read_sz(hkey, "AutoConfigURL"),
            };
            if let Some(dir) = state_file.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let body = serde_json::to_vec_pretty(&saved).map_err(|e| e.to_string())?;
            std::fs::write(state_file, body)
                .map_err(|e| format!("Failed to save system proxy baseline: {e}"))?;
        }
        delete_value(hkey, "AutoConfigURL");
        write_dword(hkey, "ProxyEnable", 1)?;
        write_sz(hkey, "ProxyServer", &format!("127.0.0.1:{port}"))?;
        write_sz(hkey, "ProxyOverride", BYPASS_LIST)?;
        notify_wininet();
        Ok(())
    })();
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    res
}

pub fn restore_system_proxy(state_file: &Path) -> Result<(), String> {
    if !state_file.exists() {
        return Ok(());
    }
    let saved: SavedWinInet = std::fs::read(state_file)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();

    let hkey = open_inet_key(KEY_WRITE)?;
    let res = (|| {
        write_dword(hkey, "ProxyEnable", saved.proxy_enable.unwrap_or(0))?;
        match saved.proxy_server {
            Some(s) => write_sz(hkey, "ProxyServer", &s)?,
            None => delete_value(hkey, "ProxyServer"),
        }
        match saved.proxy_override {
            Some(o) => write_sz(hkey, "ProxyOverride", &o)?,
            None => delete_value(hkey, "ProxyOverride"),
        }
        match saved.auto_config_url {
            Some(pac) => write_sz(hkey, "AutoConfigURL", &pac)?,
            None => delete_value(hkey, "AutoConfigURL"),
        }
        notify_wininet();
        Ok(())
    })();
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if res.is_ok() {
        let _ = std::fs::remove_file(state_file);
    }
    res
}
