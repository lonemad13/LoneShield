//! Native Windows OS helpers: token elevation, UTF-8 PowerShell execution, process checks,
//! physical interface/DNS/LAN IP resolution, and TUN route cleanup.

pub mod autostart;
pub mod firewall;
pub mod proxy;
pub mod updater;

use std::net::Ipv4Addr;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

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

/// Verifies whether `pid` belongs to a running `sing-box` process before killing an orphan.
pub fn is_singbox_pid(pid: u32) -> bool {
    let script = format!("(Get-Process -Id {pid} -ErrorAction SilentlyContinue).ProcessName");
    run_ps(&script)
        .map(|name| name.eq_ignore_ascii_case("sing-box"))
        .unwrap_or(false)
}

pub fn kill_pid(pid: u32) {
    let _ = hidden_command(taskkill_exe())
        .args(["/PID", &pid.to_string(), "/F", "/T"])
        .output();
}

/// Removes only routes attached to the named LoneShield TUN adapter (never touches physical NICs).
pub fn remove_tun_routes(adapter_name: &str) {
    let script = format!(
        "$a = Get-NetAdapter -Name {name} -ErrorAction SilentlyContinue; \
         if ($a) {{ Get-NetRoute -InterfaceIndex $a.ifIndex -ErrorAction SilentlyContinue | Remove-NetRoute -Confirm:$false -ErrorAction SilentlyContinue }}",
        name = ps_quote(adapter_name),
    );
    let _ = run_ps(&script);
}

/// Returns the active physical/PPPoE default-route interface alias (excluding the TUN adapter
/// and virtual switches like WSL/Hyper-V/Docker), properly sorting by combined Windows effective
/// metric (`RouteMetric + InterfaceMetric`). Uses `Get-NetIPInterface` so Windows PPPoE/RAS
/// dial-up adapters (which are omitted from `Get-NetAdapter`) are detected reliably.
pub fn resolve_physical_interface(tun_name: &str) -> Option<String> {
    let script = format!(
        "$ifaces = @(Get-NetIPInterface -AddressFamily IPv4 -ConnectionState Connected -ErrorAction SilentlyContinue | \
           Where-Object {{ $_.InterfaceAlias -ne {tun} -and $_.InterfaceAlias -notmatch '^(Loopback|vEthernet|WSL|Docker|Tailscale|ZeroTier|Wintun)' }}); \
         if ($ifaces.Count -eq 0) {{ exit 0 }}; \
         $ids = @($ifaces | ForEach-Object {{ $_.ifIndex }}); \
         $r = Get-NetRoute -DestinationPrefix '0.0.0.0/0' -AddressFamily IPv4 -ErrorAction SilentlyContinue | \
           Where-Object {{ $ids -contains $_.InterfaceIndex }} | \
           Sort-Object -Property @{{ Expression = {{ $_.RouteMetric + $_.InterfaceMetric }} }} | \
           Select-Object -First 1; \
         if ($r) {{ ($ifaces | Where-Object {{ $_.ifIndex -eq $r.InterfaceIndex }} | Select-Object -First 1).InterfaceAlias }}",
        tun = ps_quote(tun_name),
    );
    run_ps(&script)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Queries the active physical/PPPoE default-route interfaces' IPv4 DNS servers (ignoring TUN
/// and virtual adapters). Works on Ethernet, Wi-Fi, Cellular, and Windows PPPoE/RAS links.
pub fn resolve_physical_dns(tun_name: &str) -> Option<String> {
    let script = format!(
        "$ifaces = @(Get-NetIPInterface -AddressFamily IPv4 -ConnectionState Connected -ErrorAction SilentlyContinue | \
           Where-Object {{ $_.InterfaceAlias -ne {tun} -and $_.InterfaceAlias -notmatch '^(Loopback|vEthernet|WSL|Docker|Tailscale|ZeroTier|Wintun)' }}); \
         if ($ifaces.Count -eq 0) {{ exit 0 }}; \
         $ids = @($ifaces | ForEach-Object {{ $_.ifIndex }}); \
         $routes = Get-NetRoute -DestinationPrefix '0.0.0.0/0' -AddressFamily IPv4 -ErrorAction SilentlyContinue | \
           Where-Object {{ $ids -contains $_.InterfaceIndex }} | \
           Sort-Object -Property @{{ Expression = {{ $_.RouteMetric + $_.InterfaceMetric }} }}; \
         foreach ($r in $routes) {{ \
           (Get-DnsClientServerAddress -InterfaceIndex $r.InterfaceIndex -AddressFamily IPv4 -ErrorAction SilentlyContinue).ServerAddresses \
         }}",
        tun = ps_quote(tun_name),
    );
    let out = run_ps(&script).ok()?;
    for line in out.lines() {
        let candidate = line.trim();
        if let Ok(ip) = candidate.parse::<Ipv4Addr>() {
            if !ip.is_loopback() && !ip.is_unspecified() && !ip.is_link_local() {
                return Some(ip.to_string());
            }
        }
    }
    None
}

/// Detects the machine's physical LAN IPv4 address (e.g. `192.168.1.42`) for LAN sharing.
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

    // Query connected IPv4 interfaces (including PPPoE) sorted by effective metric, excluding virtual NICs.
    let script = format!(
        "$ifaces = @(Get-NetIPInterface -AddressFamily IPv4 -ConnectionState Connected -ErrorAction SilentlyContinue | \
           Where-Object {{ $_.InterfaceAlias -ne {tun} -and $_.InterfaceAlias -notmatch '^(Loopback|vEthernet|WSL|Docker|Tailscale|ZeroTier|Wintun)' }}); \
         if ($ifaces.Count -eq 0) {{ exit 0 }}; \
         $ids = @($ifaces | ForEach-Object {{ $_.ifIndex }}); \
         $routes = Get-NetRoute -DestinationPrefix '0.0.0.0/0' -AddressFamily IPv4 -ErrorAction SilentlyContinue | \
           Where-Object {{ $ids -contains $_.InterfaceIndex }} | \
           Sort-Object -Property @{{ Expression = {{ $_.RouteMetric + $_.InterfaceMetric }} }}; \
         foreach ($r in $routes) {{ \
           Get-NetIPAddress -InterfaceIndex $r.InterfaceIndex -AddressFamily IPv4 -AddressState Preferred -ErrorAction SilentlyContinue | \
             Where-Object {{ $_.IPAddress -notlike '127.*' -and $_.IPAddress -notlike '169.254.*' -and $_.IPAddress -notlike '172.19.0.*' }} | \
             Select-Object -ExpandProperty IPAddress \
         }}",
        tun = ps_quote(tun_name),
    );
    let out = run_ps(&script).ok()?;
    let mut fallback = None;
    for line in out.lines() {
        if let Ok(ip) = line.trim().parse::<Ipv4Addr>() {
            if ip.is_private() {
                return Some(ip.to_string());
            }
            if fallback.is_none() && !ip.is_loopback() && !ip.is_link_local() {
                fallback = Some(ip.to_string());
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
        match msg {
            WM_QUERYENDSESSION => LRESULT(1),
            WM_ENDSESSION => {
                if wparam.0 != 0 && !FIRED.swap(true, Ordering::SeqCst) {
                    if let Some(cb) = CALLBACK.get() {
                        cb();
                    }
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    let _ = std::thread::Builder::new()
        .name("ls-shutdown-watch".into())
        .spawn(|| unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let class_name: Vec<u16> = "LoneShieldShutdownWatch\0".encode_utf16().collect();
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
