//! Linux XDG Desktop Autostart (`~/.config/autostart/loneshield.desktop`) and running /
//! installed application discovery (via `/proc` and freedesktop `.desktop` entries) for Gaming
//! bypass and visual Split Tunneling.

use crate::platform::{is_reparse_point, user_config_base, RunningApp};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn autostart_desktop_path() -> PathBuf {
    user_config_base().join("autostart").join("loneshield.desktop")
}

/// Enables or disables XDG desktop autostart cleanly (works without root privileges!).
pub fn set_autostart(enabled: bool, exe_path: &Path) -> Result<(), String> {
    let desktop_file = autostart_desktop_path();
    if is_reparse_point(&desktop_file) {
        return Err("Refusing to modify symlink autostart entry".into());
    }
    if enabled {
        let exec_path = std::env::var_os("APPIMAGE")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                std::fs::canonicalize(exe_path).unwrap_or_else(|_| exe_path.to_path_buf())
            });
        let exec_str = exec_path.to_string_lossy();
        let escaped_exec = exec_str.replace('\\', "\\\\").replace('"', "\\\"");
        if let Some(parent) = desktop_file.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create autostart directory: {e}"))?;
        }
        let content = format!(
            "[Desktop Entry]\n\
             Type=Application\n\
             Name=LoneShield\n\
             Comment=Smart Proxy Manager\n\
             Exec=\"{escaped_exec}\" --minimized\n\
             Icon=loneshield\n\
             Terminal=false\n\
             X-GNOME-Autostart-enabled=true\n"
        );
        std::fs::write(&desktop_file, content)
            .map_err(|e| format!("Failed to write autostart desktop entry: {e}"))?;
    } else if desktop_file.exists() {
        std::fs::remove_file(&desktop_file)
            .map_err(|e| format!("Failed to remove autostart desktop entry: {e}"))?;
    }
    Ok(())
}

/// Enumerates active user desktop processes from `/proc` (excluding kernel threads and system daemons).
pub fn running_programs() -> Vec<RunningApp> {
    let my_uid = crate::platform::current_user_uid();
    let mut found: BTreeMap<String, String> = BTreeMap::new();
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(pid_str) = name.to_str() else {
            continue;
        };
        if !pid_str.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let proc_dir = entry.path();
        if let Ok(meta) = std::fs::metadata(&proc_dir) {
            use std::os::unix::fs::MetadataExt;
            if meta.uid() != my_uid {
                continue;
            }
        }
        let exe_name = std::fs::read_link(proc_dir.join("exe"))
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
            .or_else(|| {
                std::fs::read_to_string(proc_dir.join("comm"))
                    .ok()
                    .map(|s| s.trim().to_string())
            });
        let Some(raw) = exe_name else {
            continue;
        };
        let clean = raw
            .trim()
            .trim_end_matches(" (deleted)")
            .to_ascii_lowercase();
        if clean.is_empty()
            || matches!(
                clean.as_str(),
                "loneshield"
                    | "sing-box"
                    | "systemd"
                    | "dbus-daemon"
                    | "dbus-broker"
                    | "bash"
                    | "zsh"
                    | "sh"
                    | "fish"
                    | "gnome-shell"
                    | "plasmashell"
                    | "kwin_wayland"
                    | "kwin_x11"
                    | "xorg"
                    | "xwayland"
                    | "pipewire"
                    | "wireplumber"
                    | "pulseaudio"
                    | "gvfsd"
                    | "xdg-desktop-portal"
                    | "at-spi-bus-launcher"
            )
        {
            continue;
        }
        found.entry(clean.clone()).or_insert(clean);
    }
    found
        .into_iter()
        .map(|(exe, title)| RunningApp { exe, title })
        .collect()
}

/// Curated popular Linux desktop apps (with bilingual EN + FA aliases so Persian search hits!).
const COMMON_LINUX_APPS: &[(&str, &str, &str)] = &[
    ("firefox", "Mozilla Firefox", "فایرفاکس"),
    ("chrome", "Google Chrome", "کروم"),
    ("chromium", "Chromium", "کرومیوم"),
    ("brave", "Brave Browser", "بریو"),
    ("vivaldi-bin", "Vivaldi", "ویوالدی"),
    ("opera", "Opera", "اپرا"),
    ("telegram-desktop", "Telegram Desktop", "تلگرام"),
    ("discord", "Discord", "دیسکورد"),
    ("slack", "Slack", "اسلک"),
    ("spotify", "Spotify", "اسپاتیفای"),
    ("code", "Visual Studio Code", "وی‌اس کد"),
    ("cursor", "Cursor", "کرسر"),
    ("steam", "Steam", "استیم"),
    ("lutris", "Lutris", "لوتریس"),
    ("heroic", "Heroic Games", "هیرویک"),
    ("qbittorrent", "qBittorrent", "تورنت"),
    ("eitaa", "Eitaa", "ایتا"),
    ("bale", "Bale", "بله"),
    ("rubika", "Rubika", "روبیکا"),
    ("shad", "Shad", "شاد"),
    ("soroushplus", "Soroush+", "سروش"),
];

fn scan_desktop_entries(map: &mut BTreeMap<String, String>) {
    let mut dirs = vec![
        PathBuf::from("/usr/share/applications"),
        PathBuf::from("/usr/local/share/applications"),
        PathBuf::from("/var/lib/flatpak/exports/share/applications"),
    ];
    if let Ok(home) = std::env::var("HOME") {
        dirs.push(PathBuf::from(&home).join(".local/share/applications"));
        dirs.push(PathBuf::from(&home).join(".local/share/flatpak/exports/share/applications"));
    }
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let mut in_main = false;
            let mut name: Option<String> = None;
            let mut exec_bin: Option<String> = None;
            let mut no_display = false;
            for line in text.lines() {
                let l = line.trim();
                if l.starts_with('[') {
                    in_main = l == "[Desktop Entry]";
                    continue;
                }
                if !in_main {
                    continue;
                }
                if l.eq_ignore_ascii_case("NoDisplay=true") || l.eq_ignore_ascii_case("Hidden=true")
                {
                    no_display = true;
                } else if let Some(val) = l.strip_prefix("Name=").filter(|_| name.is_none()) {
                    name = Some(val.trim().to_string());
                } else if let Some(raw) = l.strip_prefix("Exec=").filter(|_| exec_bin.is_none()) {
                    let raw = raw.trim();
                    let first = raw
                        .split_whitespace()
                        .find(|t| !t.contains('=') && *t != "env")
                        .unwrap_or("")
                        .trim_matches(['"', '\'']);
                    if let Some(base) = first.rsplit('/').next() {
                        let lo = base.to_ascii_lowercase();
                        if !lo.is_empty() && lo != "loneshield" && lo != "sh" && lo != "bash" {
                            exec_bin = Some(lo);
                        }
                    }
                }
            }
            if !no_display {
                if let (Some(bin), Some(label)) = (exec_bin, name) {
                    map.entry(bin).or_insert(label);
                }
            }
        }
    }
}

/// Returns live running + installed `.desktop` + curated Linux apps with EN/FA search labels.
pub fn discover_split_tunnel_apps() -> Vec<RunningApp> {
    let mut map: BTreeMap<String, String> = BTreeMap::new();
    for app in running_programs() {
        map.entry(app.exe).or_insert(app.title);
    }
    scan_desktop_entries(&mut map);
    for &(exe, en_label, fa_alias) in COMMON_LINUX_APPS {
        let curated = format!("{en_label} ({fa_alias})");
        match map.get_mut(exe) {
            Some(existing) => {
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
