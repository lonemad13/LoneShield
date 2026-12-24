//! Linux Desktop System Proxy management for Proxy Mode.
//! Supports GNOME / Cinnamon / MATE (`gsettings org.gnome.system.proxy`) and
//! KDE Plasma 5 & 6 (`kwriteconfig6` / `kwriteconfig5` + `dbus-send` KIO reload),
//! saving & restoring exact user baselines in `sysproxy.json` with loopback poisoning guards.

use crate::platform::atomic_replace_file;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::Command;
use std::sync::Mutex;

static PROXY_OP_LOCK: Mutex<()> = Mutex::new(());

const GNOME_IGNORE_HOSTS: &str = "['localhost', '127.0.0.0/8', '::1', '10.0.0.0/8', '172.16.0.0/12', '192.168.0.0/16', '*.local']";
const KDE_NO_PROXY: &str = "localhost,127.0.0.0/8,::1,10.0.0.0/8,172.16.0.0/12,192.168.0.0/16,.local";

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
struct SavedLinuxProxy {
    backend: String,
    gnome_mode: Option<String>,
    gnome_http_host: Option<String>,
    gnome_http_port: Option<String>,
    gnome_https_host: Option<String>,
    gnome_https_port: Option<String>,
    gnome_socks_host: Option<String>,
    gnome_socks_port: Option<String>,
    gnome_ignore_hosts: Option<String>,
    kde_proxy_type: Option<String>,
    kde_http_proxy: Option<String>,
    kde_https_proxy: Option<String>,
    kde_socks_proxy: Option<String>,
    kde_no_proxy: Option<String>,
}

fn cmd_exists(bin: &str) -> bool {
    Command::new("which")
        .arg(bin)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn gsettings_get(schema: &str, key: &str) -> Option<String> {
    let out = Command::new("gsettings")
        .args(["get", schema, key])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn gsettings_set(schema: &str, key: &str, val: &str) -> Result<(), String> {
    let out = Command::new("gsettings")
        .args(["set", schema, key, val])
        .output()
        .map_err(|e| format!("gsettings failed: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

fn kde_tools() -> Option<(&'static str, &'static str)> {
    if cmd_exists("kwriteconfig6") && cmd_exists("kreadconfig6") {
        Some(("kreadconfig6", "kwriteconfig6"))
    } else if cmd_exists("kwriteconfig5") && cmd_exists("kreadconfig5") {
        Some(("kreadconfig5", "kwriteconfig5"))
    } else {
        None
    }
}

fn kde_read(reader: &str, key: &str) -> Option<String> {
    let out = Command::new(reader)
        .args(["--file", "kioslaverc", "--group", "Proxy Settings", "--key", key])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn kde_write(writer: &str, key: &str, val: &str) -> Result<(), String> {
    let out = Command::new(writer)
        .args([
            "--file",
            "kioslaverc",
            "--group",
            "Proxy Settings",
            "--key",
            key,
            val,
        ])
        .output()
        .map_err(|e| format!("{writer} failed: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

fn kde_notify_reparse() {
    let _ = Command::new("dbus-send")
        .args([
            "--type=signal",
            "/KIO/Scheduler",
            "org.kde.KIO.Scheduler.reparseSlaveConfiguration",
            "string:",
        ])
        .output();
}

fn detect_desktop() -> &'static str {
    let desk = std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .to_ascii_lowercase();
    if desk.contains("kde") || desk.contains("plasma") {
        if kde_tools().is_some() {
            return "kde";
        }
    }
    if cmd_exists("gsettings") && gsettings_get("org.gnome.system.proxy", "mode").is_some() {
        return "gnome";
    }
    if kde_tools().is_some() {
        return "kde";
    }
    "none"
}

fn strip_single_quotes(s: &str) -> &str {
    s.trim().trim_matches('\'')
}

pub fn enable_system_proxy(state_file: &Path, port: u16) -> Result<(), String> {
    let _guard = PROXY_OP_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let backend = detect_desktop();
    if backend == "none" {
        // Headless/tiling WM without GNOME/KDE proxy store: succeed gracefully; apps use 127.0.0.1:<port>.
        return Ok(());
    }

    if !state_file.exists() {
        let mut saved = SavedLinuxProxy {
            backend: backend.to_string(),
            ..Default::default()
        };
        if backend == "gnome" {
            let mode = gsettings_get("org.gnome.system.proxy", "mode");
            let host = gsettings_get("org.gnome.system.proxy.http", "host");
            // Guard against baseline poisoning if LoneShield crashed previously.
            let poisoned = mode.as_deref().map(strip_single_quotes) == Some("manual")
                && host.as_deref().map(strip_single_quotes) == Some("127.0.0.1");
            saved.gnome_mode = if poisoned {
                Some("'none'".to_string())
            } else {
                mode
            };
            saved.gnome_http_host = host;
            saved.gnome_http_port = gsettings_get("org.gnome.system.proxy.http", "port");
            saved.gnome_https_host = gsettings_get("org.gnome.system.proxy.https", "host");
            saved.gnome_https_port = gsettings_get("org.gnome.system.proxy.https", "port");
            saved.gnome_socks_host = gsettings_get("org.gnome.system.proxy.socks", "host");
            saved.gnome_socks_port = gsettings_get("org.gnome.system.proxy.socks", "port");
            saved.gnome_ignore_hosts = gsettings_get("org.gnome.system.proxy", "ignore-hosts");
        } else if backend == "kde" {
            if let Some((reader, _)) = kde_tools() {
                let ptype = kde_read(reader, "ProxyType");
                let h = kde_read(reader, "httpProxy");
                let poisoned = ptype.as_deref() == Some("1")
                    && h.as_deref().is_some_and(|v| v.contains("127.0.0.1"));
                saved.kde_proxy_type = if poisoned { Some("0".to_string()) } else { ptype };
                saved.kde_http_proxy = h;
                saved.kde_https_proxy = kde_read(reader, "httpsProxy");
                saved.kde_socks_proxy = kde_read(reader, "socksProxy");
                saved.kde_no_proxy = kde_read(reader, "NoProxyFor");
            }
        }
        if let Some(dir) = state_file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let body = serde_json::to_vec_pretty(&saved).map_err(|e| e.to_string())?;
        let tmp = state_file.with_extension(format!("tmp-{}", crate::state::new_id()));
        std::fs::write(&tmp, body)
            .map_err(|e| format!("Failed to save system proxy baseline: {e}"))?;
        atomic_replace_file(&tmp, state_file).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            e
        })?;
    }

    let port_str = port.to_string();
    if backend == "gnome" {
        gsettings_set("org.gnome.system.proxy.http", "host", "'127.0.0.1'")?;
        gsettings_set("org.gnome.system.proxy.http", "port", &port_str)?;
        gsettings_set("org.gnome.system.proxy.https", "host", "'127.0.0.1'")?;
        gsettings_set("org.gnome.system.proxy.https", "port", &port_str)?;
        gsettings_set("org.gnome.system.proxy.socks", "host", "'127.0.0.1'")?;
        gsettings_set("org.gnome.system.proxy.socks", "port", &port_str)?;
        let _ = gsettings_set("org.gnome.system.proxy", "ignore-hosts", GNOME_IGNORE_HOSTS);
        gsettings_set("org.gnome.system.proxy", "mode", "'manual'")?;
    } else if backend == "kde" {
        if let Some((_, writer)) = kde_tools() {
            kde_write(writer, "ProxyType", "1")?;
            kde_write(writer, "httpProxy", &format!("http://127.0.0.1 {port}"))?;
            kde_write(writer, "httpsProxy", &format!("http://127.0.0.1 {port}"))?;
            kde_write(writer, "socksProxy", &format!("socks://127.0.0.1 {port}"))?;
            kde_write(writer, "NoProxyFor", KDE_NO_PROXY)?;
            kde_notify_reparse();
        }
    }
    Ok(())
}

pub fn restore_system_proxy(state_file: &Path) -> Result<(), String> {
    let _guard = PROXY_OP_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if !state_file.exists() {
        // Markerless recovery: clear only if unmistakable LoneShield 127.0.0.1 manual proxy.
        let backend = detect_desktop();
        if backend == "gnome" {
            let mode = gsettings_get("org.gnome.system.proxy", "mode");
            let host = gsettings_get("org.gnome.system.proxy.http", "host");
            let ig = gsettings_get("org.gnome.system.proxy", "ignore-hosts");
            if mode.as_deref().map(strip_single_quotes) == Some("manual")
                && host.as_deref().map(strip_single_quotes) == Some("127.0.0.1")
                && ig.as_deref() == Some(GNOME_IGNORE_HOSTS)
            {
                let _ = gsettings_set("org.gnome.system.proxy", "mode", "'none'");
            }
        } else if backend == "kde" {
            if let Some((reader, writer)) = kde_tools() {
                let ptype = kde_read(reader, "ProxyType");
                let h = kde_read(reader, "httpProxy");
                let np = kde_read(reader, "NoProxyFor");
                if ptype.as_deref() == Some("1")
                    && h.as_deref().is_some_and(|v| v.starts_with("http://127.0.0.1 "))
                    && np.as_deref() == Some(KDE_NO_PROXY)
                {
                    let _ = kde_write(writer, "ProxyType", "0");
                    kde_notify_reparse();
                }
            }
        }
        return Ok(());
    }

    let raw = std::fs::read(state_file)
        .map_err(|e| format!("Failed to read saved system proxy baseline: {e}"))?;
    let saved: SavedLinuxProxy = serde_json::from_slice(&raw)
        .map_err(|e| format!("Corrupt system proxy baseline JSON: {e}"))?;

    if saved.backend == "gnome" && cmd_exists("gsettings") {
        let mode = saved.gnome_mode.as_deref().unwrap_or("'none'");
        let _ = gsettings_set("org.gnome.system.proxy", "mode", mode);
        if let Some(v) = &saved.gnome_http_host {
            let _ = gsettings_set("org.gnome.system.proxy.http", "host", v);
        }
        if let Some(v) = &saved.gnome_http_port {
            let _ = gsettings_set("org.gnome.system.proxy.http", "port", v);
        }
        if let Some(v) = &saved.gnome_https_host {
            let _ = gsettings_set("org.gnome.system.proxy.https", "host", v);
        }
        if let Some(v) = &saved.gnome_https_port {
            let _ = gsettings_set("org.gnome.system.proxy.https", "port", v);
        }
        if let Some(v) = &saved.gnome_socks_host {
            let _ = gsettings_set("org.gnome.system.proxy.socks", "host", v);
        }
        if let Some(v) = &saved.gnome_socks_port {
            let _ = gsettings_set("org.gnome.system.proxy.socks", "port", v);
        }
        if let Some(v) = &saved.gnome_ignore_hosts {
            let _ = gsettings_set("org.gnome.system.proxy", "ignore-hosts", v);
        }
    } else if saved.backend == "kde" {
        if let Some((_, writer)) = kde_tools() {
            let _ = kde_write(
                writer,
                "ProxyType",
                saved.kde_proxy_type.as_deref().unwrap_or("0"),
            );
            if let Some(v) = &saved.kde_http_proxy {
                let _ = kde_write(writer, "httpProxy", v);
            }
            if let Some(v) = &saved.kde_https_proxy {
                let _ = kde_write(writer, "httpsProxy", v);
            }
            if let Some(v) = &saved.kde_socks_proxy {
                let _ = kde_write(writer, "socksProxy", v);
            }
            if let Some(v) = &saved.kde_no_proxy {
                let _ = kde_write(writer, "NoProxyFor", v);
            }
            kde_notify_reparse();
        }
    }
    let _ = std::fs::remove_file(state_file);
    Ok(())
}
