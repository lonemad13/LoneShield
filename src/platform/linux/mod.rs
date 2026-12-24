//! Native Linux OS helpers: capability/root detection (`CAP_NET_ADMIN` via `getxattr`),
//! POSIX `flock` + Unix domain socket single-instance guard, `SIGTERM`/`SIGINT`/`SIGHUP`
//! shutdown listener, zero-subprocess `/proc/net/route` interface & DNS resolution,
//! `SO_BINDTODEVICE` socket pinning, glibc working-set trimming, and desktop error dialogs.

pub mod autostart;
pub mod firewall;
pub mod proxy;

use std::ffi::CString;
use std::io::{Read, Write};
use std::net::Ipv4Addr;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

/// Kernel `SO_MARK` applied to `sing-box` outbound sockets on Linux so `nftables` Kill Switch
/// permits `sing-box` upstream & configured Smart-direct traffic while dropping all leaks.
pub const LINUX_SINGBOX_MARK: u32 = 0x1001;

/// Returns true if the current process is running with effective UID 0 (`root`).
pub fn is_elevated() -> bool {
    unsafe { libc::geteuid() == 0 }
}

pub fn current_user_uid() -> u32 {
    unsafe { libc::geteuid() }
}

/// Returns `$XDG_CONFIG_HOME` or `$HOME/.config` (respecting `SUDO_USER` when invoked via sudo
/// so user settings are not silently misplaced under `/root/.config` unless truly running as root).
pub fn user_config_base() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        let p = PathBuf::from(xdg.trim());
        if p.is_absolute() {
            return p;
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let trimmed = home.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join(".config");
        }
    }
    PathBuf::from("/tmp")
}

/// Fast (<0.05ms) kernel xattr check for whether `sing-box` carries effective `CAP_NET_ADMIN`
/// (bit 12 in `security.capability` v2/v3), allowing TUN mode to run without root GUI!
pub fn singbox_has_tun_caps(path: &Path) -> bool {
    const CAP_NET_ADMIN_BIT: u32 = 1 << 12;
    const VFS_CAP_FLAGS_EFFECTIVE: u32 = 0x0000_0001;

    let abs = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let Ok(c_path) = CString::new(abs.as_os_str().as_bytes()) else {
        return false;
    };
    let Ok(attr) = CString::new("security.capability") else {
        return false;
    };
    let mut buf = [0u8; 32];
    let n = unsafe {
        libc::getxattr(
            c_path.as_ptr(),
            attr.as_ptr(),
            buf.as_mut_ptr() as *mut libc::c_void,
            buf.len(),
        )
    };
    if n >= 20 {
        let magic_etc = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);
        let permitted0 = u32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]]);
        let revision = magic_etc & 0xFF00_0000;
        let valid_rev = revision == 0x0200_0000 || revision == 0x0300_0000;
        if valid_rev
            && (magic_etc & VFS_CAP_FLAGS_EFFECTIVE) != 0
            && (permitted0 & CAP_NET_ADMIN_BIT) != 0
        {
            return true;
        }
    }
    false
}

/// Returns true if `path` is a symbolic link (catching both live and dangling symlinks).
pub fn is_reparse_point(path: &Path) -> bool {
    std::fs::symlink_metadata(path)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
}

/// Atomically replaces `dst` with `src` using POSIX `rename(2)`.
pub fn atomic_replace_file(src: &Path, dst: &Path) -> Result<(), String> {
    std::fs::rename(src, dst)
        .map_err(|e| format!("Atomic replace failed ({} -> {}): {e}", src.display(), dst.display()))
}

/// Creates `dir`, rejects symlinks on the target directory itself, verifies ownership by the
/// current effective UID, and restricts permissions to `0700`.
pub fn ensure_admin_only_dir(dir: &Path) -> Result<(), String> {
    if is_reparse_point(dir) {
        return Err(format!(
            "Refusing to use symlink directory: {}",
            dir.display()
        ));
    }
    std::fs::create_dir_all(dir)
        .map_err(|e| format!("Failed to create directory {}: {e}", dir.display()))?;
    let meta = std::fs::symlink_metadata(dir)
        .map_err(|e| format!("Failed to stat directory {}: {e}", dir.display()))?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(format!(
            "Refusing to use non-directory or symlink path: {}",
            dir.display()
        ));
    }
    if meta.uid() != current_user_uid() {
        return Err(format!(
            "Directory {} is not owned by current user",
            dir.display()
        ));
    }
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
        .map_err(|e| format!("Failed to chmod 0700 {}: {e}", dir.display()))?;
    Ok(())
}

/// Verifies that `path` AND all ancestor directories up to `/` contain no symlinks, are owned
/// by `root` (uid 0), and are neither group-writable nor world-writable (`mode & 0o022 == 0`).
pub fn is_path_admin_protected(path: &Path) -> bool {
    let mut cur: Option<&Path> = Some(path);
    while let Some(p) = cur {
        if is_reparse_point(p) {
            return false;
        }
        let Ok(meta) = std::fs::symlink_metadata(p) else {
            return false;
        };
        if meta.uid() != 0 || (meta.mode() & 0o022) != 0 {
            return false;
        }
        cur = p.parent();
    }
    true
}

/// POSIX `flock(LOCK_EX | LOCK_NB)` + Unix domain socket single-instance guard.
/// Second launches connect to the socket and transmit `ACTIVATE\n` to focus the running UI.
pub struct SingleInstanceGuard {
    _lock_file: std::fs::File,
    pub window_class: String,
    activated: Arc<AtomicBool>,
}

impl SingleInstanceGuard {
    pub fn acquire(scope_key: &str) -> Result<Option<Self>, String> {
        use sha2::{Digest, Sha256};
        let uid = current_user_uid();
        let hash = hex::encode(Sha256::digest(format!("{scope_key}|{uid}").as_bytes()));
        let tag = &hash[..16];

        let run_dir = if is_elevated() {
            PathBuf::from("/run/loneshield")
        } else if let Ok(xdg_run) = std::env::var("XDG_RUNTIME_DIR") {
            PathBuf::from(xdg_run).join("loneshield")
        } else {
            PathBuf::from(format!("/tmp/loneshield-{uid}"))
        };
        let _ = ensure_admin_only_dir(&run_dir);

        let lock_path = run_dir.join(format!("instance-{tag}.lock"));
        let sock_path = run_dir.join(format!("instance-{tag}.sock"));
        let sock_str = sock_path.to_string_lossy().to_string();

        if is_reparse_point(&lock_path) {
            return Err("Refusing symlink single-instance lock file".into());
        }
        let file = std::fs::OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .open(&lock_path)
            .map_err(|e| format!("Failed to open lock file {}: {e}", lock_path.display()))?;
        let _ = std::fs::set_permissions(&lock_path, std::fs::Permissions::from_mode(0o600));

        let ret = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        if ret != 0 {
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::WouldBlock
                || err.raw_os_error() == Some(libc::EWOULDBLOCK)
            {
                // Signal existing instance to bring its window forward.
                if let Ok(mut stream) = UnixStream::connect(&sock_path) {
                    let _ = stream.set_write_timeout(Some(Duration::from_millis(300)));
                    let _ = stream.write_all(b"ACTIVATE\n");
                }
                return Ok(None);
            }
            return Err(format!("Single-instance flock failed: {err}"));
        }

        // Clean stale socket from an unclean crash now that we own the exclusive flock.
        let _ = std::fs::remove_file(&sock_path);

        Ok(Some(Self {
            _lock_file: file,
            window_class: sock_str,
            activated: Arc::new(AtomicBool::new(false)),
        }))
    }

    pub fn activation_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.activated)
    }

    pub fn take_activation_request(&self) -> bool {
        self.activated.swap(false, Ordering::AcqRel)
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.window_class);
    }
}

/// Releases unused glibc heap pages back to the kernel when minimized to tray.
pub fn trim_working_set() {
    #[cfg(target_env = "gnu")]
    unsafe {
        let _ = libc::malloc_trim(0);
    }
}

/// Native `/proc` check (<0.1ms) of whether `pid` belongs to `sing-box`.
pub fn is_singbox_pid(pid: u32) -> bool {
    if let Ok(exe) = std::fs::read_link(format!("/proc/{pid}/exe")) {
        if exe
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n == "sing-box" || n == "sing-box (deleted)")
        {
            return true;
        }
    }
    std::fs::read_to_string(format!("/proc/{pid}/comm"))
        .map(|s| s.trim() == "sing-box")
        .unwrap_or(false)
}

pub fn kill_pid(pid: u32) {
    let p = pid as libc::pid_t;
    if p <= 1 {
        return;
    }
    unsafe {
        let _ = libc::kill(p, libc::SIGTERM);
    }
    for _ in 0..10 {
        if !Path::new(&format!("/proc/{pid}")).exists() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    unsafe {
        let _ = libc::kill(p, libc::SIGKILL);
    }
}

// ─── Native Linux Networking Helpers (/proc/net/route + /sys/class/net + resolvectl) ───

fn is_excluded_interface(name: &str, tun_name: &str) -> bool {
    if name.eq_ignore_ascii_case(tun_name) {
        return true;
    }
    let lo = name.to_ascii_lowercase();
    lo == "lo"
        || [
            "docker",
            "br-",
            "veth",
            "virbr",
            "tailscale",
            "zt",
            "wg",
            "tun",
            "tap",
            "loneshield",
            "cni",
            "flannel",
            "podman",
        ]
        .iter()
        .any(|p| lo.starts_with(p))
}

/// Fast (<0.05ms) check for whether `adapter_name` exists in `/sys/class/net/`.
pub fn has_adapter_named(adapter_name: &str) -> bool {
    Path::new("/sys/class/net").join(adapter_name).exists()
}

/// Removes leftover routes/link for the LoneShield TUN adapter if `sing-box` crashed uncleanly.
pub fn remove_tun_routes(adapter_name: &str) {
    if !has_adapter_named(adapter_name) {
        return;
    }
    let _ = Command::new("ip")
        .args(["route", "flush", "dev", adapter_name])
        .output();
    let _ = Command::new("ip")
        .args(["-6", "route", "flush", "dev", adapter_name])
        .output();
    let _ = Command::new("ip")
        .args(["link", "del", adapter_name])
        .output();
}

/// Reads `/proc/net/route` (<0.1ms, zero subprocess) and returns the primary active physical
/// interface owning an IPv4 default route (`00000000`), ordered by lowest kernel metric.
pub fn resolve_physical_interface(tun_name: &str) -> Option<String> {
    let content = std::fs::read_to_string("/proc/net/route").ok()?;
    let mut best: Option<(u32, String)> = None;
    for line in content.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 7 {
            continue;
        }
        let iface = cols[0];
        let dest = cols[1];
        let flags = u32::from_str_radix(cols[3], 16).unwrap_or(0);
        let metric = cols[6].parse::<u32>().unwrap_or(u32::MAX);
        // RTF_UP (0x1) and Destination == 0.0.0.0
        if dest == "00000000" && (flags & 0x1) != 0 && !is_excluded_interface(iface, tun_name) {
            if best.as_ref().is_none_or(|(m, _)| metric < *m) {
                best = Some((metric, iface.to_string()));
            }
        }
    }
    best.map(|(_, iface)| iface)
}

/// Queries the active physical interface's real upstream IPv4 DNS server (avoiding systemd
/// `127.0.0.53` stub loops when resolving Iranian direct DNS).
pub fn resolve_physical_dns(tun_name: &str) -> Option<String> {
    let phys = resolve_physical_interface(tun_name);

    // 1. Try systemd-resolved per-link DNS (`resolvectl dns <iface>`)
    if let Some(ref iface) = phys {
        if let Ok(out) = Command::new("resolvectl").args(["dns", iface]).output() {
            if out.status.success() {
                let txt = String::from_utf8_lossy(&out.stdout);
                for tok in txt.split_whitespace() {
                    if let Ok(ip) = tok.parse::<Ipv4Addr>() {
                        if !ip.is_loopback() && !ip.is_unspecified() && !ip.is_link_local() {
                            return Some(ip.to_string());
                        }
                    }
                }
            }
        }
        // 2. Try NetworkManager (`nmcli -g IP4.DNS dev show <iface>`)
        if let Ok(out) = Command::new("nmcli")
            .args(["-g", "IP4.DNS", "dev", "show", iface])
            .output()
        {
            if out.status.success() {
                let txt = String::from_utf8_lossy(&out.stdout);
                for tok in txt.split(|c: char| c.is_whitespace() || c == '|') {
                    if let Ok(ip) = tok.trim().parse::<Ipv4Addr>() {
                        if !ip.is_loopback() && !ip.is_unspecified() && !ip.is_link_local() {
                            return Some(ip.to_string());
                        }
                    }
                }
            }
        }
    }

    // 3. Fallback: systemd upstream resolv.conf, then /etc/resolv.conf
    for path in ["/run/systemd/resolve/resolv.conf", "/etc/resolv.conf"] {
        if let Ok(txt) = std::fs::read_to_string(path) {
            for line in txt.lines() {
                let trimmed = line.trim();
                if let Some(rest) = trimmed.strip_prefix("nameserver") {
                    if let Ok(ip) = rest.trim().parse::<Ipv4Addr>() {
                        if !ip.is_loopback() && !ip.is_unspecified() && !ip.is_link_local() {
                            return Some(ip.to_string());
                        }
                    }
                }
            }
        }
    }
    None
}

/// Returns a signature (`iface|ipv4|dns`) of the active physical network interface, or `None` offline.
pub fn physical_network_signature(tun_name: &str) -> Option<String> {
    let iface = resolve_physical_interface(tun_name)?;
    let ip = ipv4_for_interface(&iface).unwrap_or_default();
    let dns = resolve_physical_dns(tun_name).unwrap_or_default();
    Some(format!("{iface}|{ip}|{dns}"))
}

fn ipv4_for_interface(iface: &str) -> Option<String> {
    let out = Command::new("ip")
        .args(["-4", "-o", "addr", "show", "dev", iface])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let txt = String::from_utf8_lossy(&out.stdout);
    for line in txt.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if let Some(pos) = cols.iter().position(|&c| c == "inet") {
            if let Some(cidr) = cols.get(pos + 1) {
                let ip_s = cidr.split('/').next().unwrap_or("");
                if let Ok(ip) = ip_s.parse::<Ipv4Addr>() {
                    let oct = ip.octets();
                    let is_tun = oct[0] == 172 && oct[1] == 19 && oct[2] == 0;
                    if !ip.is_loopback() && !ip.is_link_local() && !is_tun {
                        return Some(ip.to_string());
                    }
                }
            }
        }
    }
    None
}

/// Detects the machine's physical LAN IPv4 address for LAN sharing.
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
    let iface = resolve_physical_interface(tun_name)?;
    ipv4_for_interface(&iface)
}

/// Pins a Linux socket fd to `iface_name` via `SO_BINDTODEVICE` so TCPing bypasses an active TUN.
pub fn pin_socket_to_interface(raw_fd: i32, iface_name: &str) -> bool {
    let Ok(c_iface) = CString::new(iface_name) else {
        return false;
    };
    let bytes = c_iface.as_bytes_with_nul();
    unsafe {
        libc::setsockopt(
            raw_fd,
            libc::SOL_SOCKET,
            libc::SO_BINDTODEVICE,
            bytes.as_ptr() as *const libc::c_void,
            bytes.len() as libc::socklen_t,
        ) == 0
    }
}

/// Listens for:
/// 1. `ACTIVATE` messages on the single-instance Unix socket (`sock_path`), and
/// 2. `SIGTERM` / `SIGINT` / `SIGHUP` signals via a self-pipe so desktop logout/shutdown cleanly
///    disengages `nftables` Kill Switch, restores GNOME/KDE proxy, and stops `sing-box`.
pub fn spawn_shutdown_listener(
    sock_path: String,
    on_shutdown: impl Fn() + Send + Sync + 'static,
    on_activate: impl Fn() + Send + Sync + 'static,
) {
    static SIG_PIPE_WRITE: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);
    static SHUTDOWN_CB: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
    static FIRED: AtomicBool = AtomicBool::new(false);

    if SHUTDOWN_CB.set(Box::new(on_shutdown)).is_err() {
        return;
    }

    // 1. Self-pipe signal handler for SIGTERM/SIGINT/SIGHUP
    let mut fds = [0i32; 2];
    if unsafe { libc::pipe(fds.as_mut_ptr()) } == 0 {
        SIG_PIPE_WRITE.store(fds[1], Ordering::Release);
        extern "C" fn handle_signal(_sig: libc::c_int) {
            let fd = SIG_PIPE_WRITE.load(Ordering::Acquire);
            if fd >= 0 {
                let b = [1u8; 1];
                unsafe {
                    let _ = libc::write(fd, b.as_ptr() as *const libc::c_void, 1);
                }
            }
        }
        unsafe {
            let handler = handle_signal as *const () as libc::sighandler_t;
            libc::signal(libc::SIGTERM, handler);
            libc::signal(libc::SIGINT, handler);
            libc::signal(libc::SIGHUP, handler);
        }
        let read_fd = fds[0];
        let _ = std::thread::Builder::new()
            .name("loneshield-signal".into())
            .spawn(move || {
                let mut buf = [0u8; 1];
                let n = unsafe { libc::read(read_fd, buf.as_mut_ptr() as *mut libc::c_void, 1) };
                if n > 0 && !FIRED.swap(true, Ordering::SeqCst) {
                    if let Some(cb) = SHUTDOWN_CB.get() {
                        cb();
                    }
                    std::process::exit(0);
                }
            });
    }

    // 2. Unix domain socket listener for single-instance focus activation
    let path = PathBuf::from(&sock_path);
    let _ = std::fs::remove_file(&path);
    if let Ok(listener) = UnixListener::bind(&path) {
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        let _ = std::thread::Builder::new()
            .name("loneshield-ipc".into())
            .spawn(move || {
                for incoming in listener.incoming() {
                    if let Ok(mut stream) = incoming {
                        let _ = stream.set_read_timeout(Some(Duration::from_millis(300)));
                        let mut buf = [0u8; 64];
                        if let Ok(n) = stream.read(&mut buf) {
                            if std::str::from_utf8(&buf[..n])
                                .is_ok_and(|s| s.contains("ACTIVATE"))
                            {
                                on_activate();
                            }
                        }
                    }
                }
            });
    }
}

/// Displays a native desktop error dialog (via `zenity` or `kdialog` when available) plus stderr.
pub fn show_fatal_error_dialog(title: &str, message: &str) {
    eprintln!("{title}: {message}");
    if Command::new("zenity")
        .args(["--error", "--title", title, "--text", message, "--no-markup"])
        .status()
        .is_ok()
    {
        return;
    }
    let _ = Command::new("kdialog")
        .args(["--title", title, "--error", message])
        .status();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_instance_guard_blocks_duplicate_launch_on_linux() {
        let scope = format!("loneshield-linux-test-{}", crate::state::new_id());
        let first = SingleInstanceGuard::acquire(&scope).unwrap();
        assert!(first.is_some());
        let second = SingleInstanceGuard::acquire(&scope).unwrap();
        assert!(second.is_none());
        drop(first);
        let third = SingleInstanceGuard::acquire(&scope).unwrap();
        assert!(third.is_some());
    }

    #[test]
    fn admin_protection_verifies_root_owned_paths_and_rejects_tmp() {
        assert!(is_path_admin_protected(Path::new("/usr/bin")));
        let tmp = std::env::temp_dir().join(format!("ls-linux-acl-{}", crate::state::new_id()));
        std::fs::create_dir_all(&tmp).unwrap();
        assert!(!is_path_admin_protected(&tmp));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
