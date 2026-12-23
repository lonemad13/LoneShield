//! Native Windows OS helpers: token elevation, sub-millisecond Win32 IP Helper interface/DNS/LAN
//! resolution and route cleanup, native process verification, working-set trimming, UTF-8
//! PowerShell helper (cold paths only), and WM_ENDSESSION shutdown listener.

pub mod autostart;
pub mod firewall;
pub mod proxy;
pub mod updater;

use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::core::PWSTR;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS, HANDLE, NO_ERROR,
};
use windows::Win32::NetworkManagement::IpHelper::{
    DeleteIpForwardEntry2, FreeMibTable, GetAdaptersAddresses, GetIpForwardTable2,
    GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_MULTICAST, IP_ADAPTER_ADDRESSES_LH, MIB_IPFORWARD_TABLE2,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR, SOCKADDR_IN};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::ProcessStatus::K32EmptyWorkingSet;
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Creates a `Command` that never flashes a console window on Windows.
pub fn hidden_command<S: AsRef<std::ffi::OsStr>>(program: S) -> Command {
    let mut cmd = Command::new(program);
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

/// Safely quotes a string as a PowerShell single-quoted literal.
pub fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// Strips extended-length `\\?\` prefix so Windows Firewall and Task Scheduler accept the path.
pub fn plain_path(p: &Path) -> String {
    let s = p.to_string_lossy();
    s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
}

/// Returns the full absolute path to `%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe`
/// so elevated processes never rely on relative PATH lookup.
pub fn powershell_exe() -> PathBuf {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    PathBuf::from(root)
        .join("System32")
        .join("WindowsPowerShell")
        .join("v1.0")
        .join("powershell.exe")
}

/// Returns the full absolute path to `%SystemRoot%\System32\taskkill.exe`.
pub fn taskkill_exe() -> PathBuf {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    PathBuf::from(root).join("System32").join("taskkill.exe")
}

/// Runs a PowerShell snippet silently with `NoProfile` and forced UTF-8 output encoding.
/// Used only on cold/rare paths (Task Scheduler autostart, self-updater relaunch).
pub fn run_ps(script: &str) -> Result<String, String> {
    let wrapped = format!(
        "[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); \
         $OutputEncoding = [Console]::OutputEncoding; \
         {script}"
    );
    let out = hidden_command(powershell_exe())
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &wrapped,
        ])
        .output()
        .map_err(|e| format!("Failed to invoke PowerShell: {e}"))?;

    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let msg = if !stderr.is_empty() { stderr } else { stdout };
        Err(if msg.is_empty() {
            format!("PowerShell exited with {}", out.status)
        } else {
            msg
        })
    }
}

/// Native Win32 administrator elevation check using `TokenElevation`.
pub fn is_elevated() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut size = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elevation as *mut TOKEN_ELEVATION as *mut core::ffi::c_void),
            core::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut size,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && elevation.TokenIsElevated != 0
    }
}

/// Hints Windows to trim unused pages from this process's working set (e.g. when hidden to tray).
pub fn trim_working_set() {
    unsafe {
        let _ = K32EmptyWorkingSet(GetCurrentProcess());
    }
}

/// Native Win32 verification (<0.1ms, zero child process) of whether `pid` belongs to `sing-box.exe`.
pub fn is_singbox_pid(pid: u32) -> bool {
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if !ok || len == 0 {
            return false;
        }
        let path_str = String::from_utf16_lossy(&buf[..len as usize]);
        Path::new(&path_str)
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case("sing-box.exe"))
    }
}

pub fn kill_pid(pid: u32) {
    let _ = hidden_command(taskkill_exe())
        .args(["/PID", &pid.to_string(), "/F", "/T"])
        .output();
}

// ─── Native Win32 IP Helper (<1ms, zero PowerShell, full Ethernet/Wi-Fi/Cellular/PPPoE support) ───

#[derive(Clone, Debug)]
struct NativeAdapter {
    if_index: u32,
    friendly_name: String,
    is_up: bool,
    ipv4_metric: u32,
    unicast_v4: Vec<Ipv4Addr>,
    dns_v4: Vec<Ipv4Addr>,
}

fn is_excluded_adapter(alias: &str, tun_name: &str) -> bool {
    if alias.eq_ignore_ascii_case(tun_name) {
        return true;
    }
    let lower = alias.to_ascii_lowercase();
    [
        "loopback",
        "vethernet",
        "wsl",
        "docker",
        "tailscale",
        "zerotier",
        "wintun",
        "npcap",
    ]
    .iter()
    .any(|prefix| lower.starts_with(prefix))
}

unsafe fn pwstr_to_string(ptr: PWSTR) -> String {
    if ptr.0.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    while *ptr.0.add(len) != 0 {
        len += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(ptr.0, len))
}

unsafe fn sockaddr_to_ipv4(sa: *const SOCKADDR) -> Option<Ipv4Addr> {
    if sa.is_null() || (*sa).sa_family != AF_INET {
        return None;
    }
    let sin = &*(sa as *const SOCKADDR_IN);
    Some(Ipv4Addr::from(sin.sin_addr.S_un.S_addr.to_ne_bytes()))
}

fn enumerate_ipv4_adapters() -> Vec<NativeAdapter> {
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST;
    let mut buf_len = 16 * 1024u32;
    let mut buf: Vec<u8> = vec![0u8; buf_len as usize];

    for _ in 0..3 {
        let ret = unsafe {
            GetAdaptersAddresses(
                AF_INET.0 as u32,
                flags,
                None,
                Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
                &mut buf_len,
            )
        };
        if ret == ERROR_SUCCESS.0 {
            break;
        }
        if ret == ERROR_BUFFER_OVERFLOW.0 && buf_len > 0 && buf_len <= 4 * 1024 * 1024 {
            buf.resize(buf_len as usize, 0);
        } else {
            return Vec::new();
        }
    }

    let mut out = Vec::new();
    let mut cur = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
    while !cur.is_null() {
        unsafe {
            let a = &*cur;
            let if_index = a.Anonymous1.Anonymous.IfIndex;
            let friendly_name = pwstr_to_string(a.FriendlyName);
            let is_up = a.OperStatus == IfOperStatusUp;
            let ipv4_metric = a.Ipv4Metric;

            let mut unicast_v4 = Vec::new();
            let mut u = a.FirstUnicastAddress;
            while !u.is_null() {
                if let Some(ip) = sockaddr_to_ipv4((*u).Address.lpSockaddr) {
                    unicast_v4.push(ip);
                }
                u = (*u).Next;
            }

            let mut dns_v4 = Vec::new();
            let mut d = a.FirstDnsServerAddress;
            while !d.is_null() {
                if let Some(ip) = sockaddr_to_ipv4((*d).Address.lpSockaddr) {
                    dns_v4.push(ip);
                }
                d = (*d).Next;
            }

            out.push(NativeAdapter {
                if_index,
                friendly_name,
                is_up,
                ipv4_metric,
                unicast_v4,
                dns_v4,
            });
            cur = a.Next;
        }
    }
    out
}

struct MibTableGuard(*mut MIB_IPFORWARD_TABLE2);
impl Drop for MibTableGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { FreeMibTable(self.0 as *const core::ffi::c_void) };
        }
    }
}

/// Returns active physical/PPPoE adapter indices that own an IPv4 default route (`0.0.0.0/0`),
/// ordered by combined Windows effective metric (`RouteMetric + InterfaceMetric`).
fn ranked_default_route_ifindices(adapters: &[NativeAdapter], tun_name: &str) -> Vec<u32> {
    let metrics: HashMap<u32, u32> = adapters
        .iter()
        .filter(|a| a.is_up && a.if_index != 0 && !is_excluded_adapter(&a.friendly_name, tun_name))
        .map(|a| (a.if_index, a.ipv4_metric))
        .collect();
    if metrics.is_empty() {
        return Vec::new();
    }

    let mut table_ptr: *mut MIB_IPFORWARD_TABLE2 = std::ptr::null_mut();
    let err = unsafe { GetIpForwardTable2(AF_INET, &mut table_ptr) };
    if err != NO_ERROR || table_ptr.is_null() {
        return Vec::new();
    }
    let _guard = MibTableGuard(table_ptr);

    let mut candidates: Vec<(u32, u32)> = Vec::new();
    unsafe {
        let count = (*table_ptr).NumEntries as usize;
        let rows = std::slice::from_raw_parts((*table_ptr).Table.as_ptr(), count);
        for row in rows {
            if row.DestinationPrefix.PrefixLength == 0 {
                if let Some(&iface_metric) = metrics.get(&row.InterfaceIndex) {
                    let effective = row.Metric.saturating_add(iface_metric);
                    candidates.push((effective, row.InterfaceIndex));
                }
            }
        }
    }
    candidates.sort_unstable();
    let mut ranked = Vec::with_capacity(candidates.len());
    for (_, idx) in candidates {
        if !ranked.contains(&idx) {
            ranked.push(idx);
        }
    }
    ranked
}

/// Fast (<0.3ms) native check for whether a Windows network interface with `adapter_name` exists.
pub fn has_adapter_named(adapter_name: &str) -> bool {
    enumerate_ipv4_adapters()
        .iter()
        .any(|a| a.friendly_name.eq_ignore_ascii_case(adapter_name))
}

/// Native Win32 route cleanup (<1ms): removes only IPv4 routes attached to the named LoneShield
/// TUN adapter (returns instantly if the adapter was already destroyed on sing-box exit).
pub fn remove_tun_routes(adapter_name: &str) {
    let adapters = enumerate_ipv4_adapters();
    let Some(target_idx) = adapters
        .iter()
        .find(|a| a.friendly_name.eq_ignore_ascii_case(adapter_name))
        .map(|a| a.if_index)
    else {
        return;
    };

    let mut table_ptr: *mut MIB_IPFORWARD_TABLE2 = std::ptr::null_mut();
    let err = unsafe { GetIpForwardTable2(AF_INET, &mut table_ptr) };
    if err != NO_ERROR || table_ptr.is_null() {
        return;
    }
    let _guard = MibTableGuard(table_ptr);

    unsafe {
        let count = (*table_ptr).NumEntries as usize;
        let rows = std::slice::from_raw_parts((*table_ptr).Table.as_ptr(), count);
        for row in rows {
            if row.InterfaceIndex == target_idx {
                let _ = DeleteIpForwardEntry2(row);
            }
        }
    }
}

/// Returns the active physical/PPPoE default-route interface alias (excluding the TUN adapter
/// and virtual switches like WSL/Hyper-V/Docker), sorted by combined Windows effective metric.
/// Uses native Win32 IP Helper APIs (<0.5ms, zero PowerShell).
pub fn resolve_physical_interface(tun_name: &str) -> Option<String> {
    let adapters = enumerate_ipv4_adapters();
    let ranked = ranked_default_route_ifindices(&adapters, tun_name);
    for idx in ranked {
        if let Some(a) = adapters.iter().find(|a| a.if_index == idx) {
            if !a.friendly_name.is_empty() {
                return Some(a.friendly_name.clone());
            }
        }
    }
    None
}

/// Queries the active physical/PPPoE default-route interfaces' IPv4 DNS servers (ignoring TUN
/// and virtual adapters). Works on Ethernet, Wi-Fi, Cellular, and Windows PPPoE/RAS links in <0.5ms.
pub fn resolve_physical_dns(tun_name: &str) -> Option<String> {
    let adapters = enumerate_ipv4_adapters();
    let ranked = ranked_default_route_ifindices(&adapters, tun_name);
    for idx in ranked {
        if let Some(a) = adapters.iter().find(|a| a.if_index == idx) {
            for &ip in &a.dns_v4 {
                if !ip.is_loopback() && !ip.is_unspecified() && !ip.is_link_local() {
                    return Some(ip.to_string());
                }
            }
        }
    }
    None
}

/// Fast (<0.4ms) native Win32 signature of the primary active physical network adapter
/// (`interface|ipv4|dns`, excluding the LoneShield TUN adapter). Returns `None` when offline.
pub fn physical_network_signature(tun_name: &str) -> Option<String> {
    let adapters = enumerate_ipv4_adapters();
    let ranked = ranked_default_route_ifindices(&adapters, tun_name);
    let idx = ranked.into_iter().next()?;
    let adapter = adapters.iter().find(|a| a.if_index == idx)?;
    let ip = adapter
        .unicast_v4
        .iter()
        .find(|ip| !ip.is_loopback() && !ip.is_unspecified() && !ip.is_link_local())
        .map(ToString::to_string)
        .unwrap_or_default();
    let dns = adapter
        .dns_v4
        .iter()
        .find(|ip| !ip.is_loopback() && !ip.is_unspecified() && !ip.is_link_local())
        .map(ToString::to_string)
        .unwrap_or_default();
    Some(format!("{}|{}|{}", adapter.friendly_name, ip, dns))
}

/// Detects the machine's physical LAN IPv4 address (e.g. `192.168.1.42`) for LAN sharing in <0.5ms.
/// Avoids returning the LoneShield TUN subnet (`172.19.0.x`) or virtual adapters (WSL/Hyper-V/Docker).
pub fn local_lan_ipv4(tun_name: &str) -> Option<String> {
    if let Ok(sock) = std::net::UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("8.8.8.8:80").is_ok() {
            if let Ok(std::net::SocketAddr::V4(addr)) = sock.local_addr() {
                let ip = *addr.ip();
                let oct = ip.octets();
                let is_tun = oct[0] == 172 && oct[1] == 19 && oct[2] == 0;
                if ip.is_private() && !ip.is_loopback() && !ip.is_link_local() && !is_tun {
                    return Some(ip.to_string());
                }
            }
        }
    }

    let adapters = enumerate_ipv4_adapters();
    let ranked = ranked_default_route_ifindices(&adapters, tun_name);
    let mut fallback = None;
    for idx in ranked {
        if let Some(a) = adapters.iter().find(|a| a.if_index == idx) {
            for &ip in &a.unicast_v4 {
                let oct = ip.octets();
                let is_tun = oct[0] == 172 && oct[1] == 19 && oct[2] == 0;
                if ip.is_loopback() || ip.is_link_local() || is_tun {
                    continue;
                }
                if ip.is_private() {
                    return Some(ip.to_string());
                }
                if fallback.is_none() {
                    fallback = Some(ip.to_string());
                }
            }
        }
    }
    fallback
}

/// Spawns a lightweight hidden top-level Win32 message window thread that listens for
/// `WM_QUERYENDSESSION` / `WM_ENDSESSION` so Windows shutdown or logoff cleanly disengages
/// the Kill Switch, restores WinINET proxy settings, and stops `sing-box` before OS exit.
pub fn spawn_shutdown_listener(on_shutdown: impl Fn() + Send + Sync + 'static) {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::OnceLock;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW,
        TranslateMessage, MSG, WINDOW_EX_STYLE, WM_ENDSESSION, WM_QUERYENDSESSION, WNDCLASSW,
        WS_OVERLAPPED,
    };

    static CALLBACK: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
    static FIRED: AtomicBool = AtomicBool::new(false);

    if CALLBACK.set(Box::new(on_shutdown)).is_err() {
        return;
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_QUERYENDSESSION {
            if !FIRED.swap(true, Ordering::SeqCst) {
                if let Some(cb) = CALLBACK.get() {
                    cb();
                }
            }
            return LRESULT(1);
        }
        if msg == WM_ENDSESSION && wparam.0 != 0 {
            if !FIRED.swap(true, Ordering::SeqCst) {
                if let Some(cb) = CALLBACK.get() {
                    cb();
                }
            }
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    let _ = std::thread::Builder::new()
        .name("loneshield-shutdown".into())
        .spawn(|| unsafe {
            let class_name: Vec<u16> = "LoneShieldShutdownWindow\0".encode_utf16().collect();
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wnd_proc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(class_name.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(class_name.as_ptr()),
                PCWSTR(class_name.as_ptr()),
                WS_OVERLAPPED,
                0,
                0,
                0,
                0,
                None,
                None,
                hinst,
                None,
            );
            if hwnd.is_err() {
                return;
            }
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_ip_helper_resolves_fast_without_panicking() {
        let t0 = std::time::Instant::now();
        let _iface = resolve_physical_interface("LoneShield");
        let _dns = resolve_physical_dns("LoneShield");
        let _lan = local_lan_ipv4("LoneShield");
        let _is_sb = is_singbox_pid(std::process::id());
        assert!(!_is_sb);
        // Native IP Helper + OpenProcess must finish in well under 500ms (typically <5ms).
        assert!(t0.elapsed() < std::time::Duration::from_millis(500));
    }
}
