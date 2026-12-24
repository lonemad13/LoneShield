//! Native Windows OS helpers: token elevation, admin-only ACL & reparse-point guards,
//! safe HTTP redirect policy, kernel-Mutex single-instance guard, sub-millisecond Win32 IP Helper
//! interface/DNS/LAN resolution and IPv4+IPv6 route cleanup, native process verification,
//! working-set trimming, Unicode-safe PowerShell helper, and WM_ENDSESSION shutdown listener.

pub mod autostart;
pub mod firewall;
pub mod proxy;
pub mod updater;

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, LocalFree, ERROR_ALREADY_EXISTS, ERROR_BUFFER_OVERFLOW,
    ERROR_SUCCESS, HANDLE, HLOCAL, HWND, LPARAM, LRESULT, NO_ERROR, WPARAM,
};
use windows::Win32::NetworkManagement::IpHelper::{
    DeleteIpForwardEntry2, FreeMibTable, GetAdaptersAddresses, GetIpForwardTable2,
    GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_MULTICAST, IP_ADAPTER_ADDRESSES_LH, MIB_IPFORWARD_TABLE2,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::{
    setsockopt, AF_INET, AF_INET6, AF_UNSPEC, IPPROTO_IP, IP_UNICAST_IF, SOCKADDR, SOCKADDR_IN,
    SOCKET,
};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
    ConvertStringSidToSidW, GetNamedSecurityInfoW, SetSecurityInfo, SDDL_REVISION_1,
    SE_FILE_OBJECT,
};
use windows::Win32::Security::{
    AclSizeInformation, EqualSid, GetAce, GetAclInformation, GetSecurityDescriptorDacl,
    GetSecurityDescriptorOwner, GetTokenInformation, IsWellKnownSid, TokenElevation, TokenUser,
    WinBuiltinAdministratorsSid, WinCreatorOwnerSid, WinLocalSystemSid, ACCESS_ALLOWED_ACE,
    ACE_HEADER, ACL, ACL_SIZE_INFORMATION, DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION,
    PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES,
    TOKEN_ELEVATION, TOKEN_QUERY, TOKEN_USER,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, GetFileAttributesW, GetFileInformationByHandle, MoveFileExW,
    BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE,
    FILE_SHARE_READ, FILE_SHARE_WRITE, INVALID_FILE_ATTRIBUTES, MOVEFILE_REPLACE_EXISTING,
    MOVEFILE_WRITE_THROUGH, OPEN_EXISTING, READ_CONTROL, WRITE_DAC, WRITE_OWNER,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::ProcessStatus::K32EmptyWorkingSet;
use windows::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
use windows::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::{FOLDERID_ProgramData, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
use windows::Win32::UI::WindowsAndMessaging::{
    ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW, DispatchMessageW, FindWindowW,
    GetMessageW, MessageBoxW, PostMessageW, RegisterClassW, TranslateMessage, MB_ICONERROR, MB_OK,
    MSG, MSGFLT_ALLOW, WINDOW_EX_STYLE, WM_APP, WM_ENDSESSION, WM_QUERYENDSESSION, WNDCLASSW,
    WS_OVERLAPPED,
};

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const WM_LONESHIELD_ACTIVATE: u32 = WM_APP + 1;

/// Protected admin-only owner + DACL: Owner = Builtin Administrators (`BA`), Full Control ONLY to
/// SYSTEM (`SY`) and Builtin Administrators (`BA`).
const ADMIN_ONLY_SDDL: &str = "O:BAD:PAI(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)";
const TRUSTED_INSTALLER_SID: &str = "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";
const ACCESS_ALLOWED_ACE_TYPE: u32 = 0;
const INHERIT_ONLY_ACE_FLAG: u8 = 0x08;

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Creates a `Command` that never flashes a console window on Windows.
pub fn hidden_command<S: AsRef<std::ffi::OsStr>>(program: S) -> Command {
    let mut cmd = Command::new(program);
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

/// Safely quotes a string as a PowerShell literal immune to BOTH ASCII `'` and PowerShell 5.1
/// Unicode smart single-quote delimiters (`U+2018`, `U+2019`, `U+201A`, `U+201B`).
#[allow(dead_code)]
pub fn ps_quote(s: &str) -> String {
    let has_unicode_quote = s
        .chars()
        .any(|c| matches!(c, '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}'));
    if !has_unicode_quote {
        return format!("'{}'", s.replace('\'', "''"));
    }
    let mut parts: Vec<String> = Vec::new();
    let mut chunk = String::new();
    for ch in s.chars() {
        if matches!(ch, '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}') {
            if !chunk.is_empty() {
                parts.push(format!("'{}'", chunk.replace('\'', "''")));
                chunk.clear();
            }
            parts.push(format!("[char]0x{:04X}", ch as u32));
        } else {
            chunk.push(ch);
        }
    }
    if !chunk.is_empty() {
        parts.push(format!("'{}'", chunk.replace('\'', "''")));
    }
    if parts.is_empty() {
        "''".to_string()
    } else {
        format!("({})", parts.join(" + "))
    }
}

/// Strips extended-length `\\?\` prefix so Windows Firewall and Task Scheduler accept the path.
pub fn plain_path(p: &Path) -> String {
    let s = p.to_string_lossy();
    s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
}

/// Returns the authentic Windows system directory via `GetSystemWindowsDirectoryW` (never trusting
/// mutable environment variables like `SystemRoot`).
pub fn windows_dir() -> PathBuf {
    let mut buf = [0u16; 260];
    let len = unsafe { GetSystemWindowsDirectoryW(Some(&mut buf)) } as usize;
    if len > 0 && len < buf.len() {
        PathBuf::from(String::from_utf16_lossy(&buf[..len]))
    } else {
        PathBuf::from(r"C:\Windows")
    }
}

/// Returns the authentic system ProgramData folder via `SHGetKnownFolderPath(FOLDERID_ProgramData)`
/// (immune to user-controlled `ProgramData` environment variable spoofing).
pub fn program_data_dir() -> PathBuf {
    unsafe {
        if let Ok(pwstr) = SHGetKnownFolderPath(&FOLDERID_ProgramData, KF_FLAG_DEFAULT, None) {
            let s = pwstr_to_string(pwstr);
            CoTaskMemFree(Some(pwstr.0 as *const core::ffi::c_void));
            if !s.is_empty() {
                return PathBuf::from(s);
            }
        }
    }
    PathBuf::from(r"C:\ProgramData")
}

/// Returns the full absolute path to `<Windows>\System32\WindowsPowerShell\v1.0\powershell.exe`
/// so elevated processes never rely on relative PATH or mutable `SystemRoot` lookup.
pub fn powershell_exe() -> PathBuf {
    windows_dir()
        .join("System32")
        .join("WindowsPowerShell")
        .join("v1.0")
        .join("powershell.exe")
}

/// Returns the full absolute path to `<Windows>\System32\taskkill.exe`.
pub fn taskkill_exe() -> PathBuf {
    windows_dir().join("System32").join("taskkill.exe")
}

/// Runs a PowerShell snippet silently with `NoProfile`, forced UTF-8 output encoding, and
/// explicit environment variables so dynamic paths never enter the PowerShell parser.
pub fn run_ps_with_env(script: &str, envs: &[(&str, &str)]) -> Result<String, String> {
    let wrapped = format!(
        "[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); \
         $OutputEncoding = [Console]::OutputEncoding; \
         {script}"
    );
    let mut cmd = hidden_command(powershell_exe());
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-Command",
        &wrapped,
    ]);
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let out = cmd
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

/// Runs a PowerShell snippet silently with `NoProfile` and forced UTF-8 output encoding.
#[allow(dead_code)]
pub fn run_ps(script: &str) -> Result<String, String> {
    run_ps_with_env(script, &[])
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

/// Returns the current process token user's SID string (e.g. `S-1-5-21-...`).
pub fn current_user_sid_string() -> Option<String> {
    process_user_sid_string(unsafe { GetCurrentProcess() })
}

pub(crate) fn process_user_sid_string(process_handle: HANDLE) -> Option<String> {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(process_handle, TOKEN_QUERY, &mut token).is_err() {
            return None;
        }
        let mut needed = 0u32;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut needed);
        if needed == 0 || needed > 65536 {
            let _ = CloseHandle(token);
            return None;
        }
        let mut buf = vec![0u64; (needed as usize).div_ceil(8)];
        let ok = GetTokenInformation(
            token,
            TokenUser,
            Some(buf.as_mut_ptr() as *mut core::ffi::c_void),
            needed,
            &mut needed,
        )
        .is_ok();
        let _ = CloseHandle(token);
        if !ok {
            return None;
        }
        let tu = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut sid_str = PWSTR::null();
        if ConvertSidToStringSidW(tu.User.Sid, &mut sid_str).is_err() || sid_str.0.is_null() {
            return None;
        }
        let out = pwstr_to_string(sid_str);
        let _ = LocalFree(HLOCAL(sid_str.0 as *mut core::ffi::c_void));
        (!out.is_empty()).then_some(out)
    }
}

/// Returns true if `path` exists and has `FILE_ATTRIBUTE_REPARSE_POINT` (NTFS junction or symlink).
pub fn is_reparse_point(path: &Path) -> bool {
    let w = to_wide(&plain_path(path));
    let attrs = unsafe { GetFileAttributesW(PCWSTR(w.as_ptr())) };
    attrs != INVALID_FILE_ATTRIBUTES && (attrs & FILE_ATTRIBUTE_REPARSE_POINT.0) != 0
}

/// Atomically replaces `dst` with `src` using `MoveFileExW(MOVEFILE_REPLACE_EXISTING | WRITE_THROUGH)`
/// so existing files (such as backups or encrypted state) are never deleted before replacement succeeds.
pub fn atomic_replace_file(src: &Path, dst: &Path) -> Result<(), String> {
    let w_src = to_wide(&src.to_string_lossy());
    let w_dst = to_wide(&dst.to_string_lossy());
    unsafe {
        MoveFileExW(
            PCWSTR(w_src.as_ptr()),
            PCWSTR(w_dst.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    }
    .map_err(|e| format!("Atomic replace failed ({} -> {}): {e}", src.display(), dst.display()))
}

/// Ensures `dir` exists without traversing any reparse points (including dangling junctions) and
/// applies a protected admin-only Owner (`BA`) + DACL (`SY`/`BA` Full Control only) when elevated.
pub fn ensure_admin_only_dir(dir: &Path) -> Result<(), String> {
    // Reject reparse points anywhere along the path (without `exists()`, catching dangling junctions too!).
    let mut cur = PathBuf::new();
    for comp in dir.components() {
        cur.push(comp);
        if is_reparse_point(&cur) {
            return Err(format!(
                "Refusing to use symlink/junction directory: {}",
                cur.display()
            ));
        }
    }
    std::fs::create_dir_all(dir)
        .map_err(|e| format!("Failed to create directory {}: {e}", dir.display()))?;
    if is_reparse_point(dir) {
        return Err(format!(
            "Refusing to use symlink/junction directory: {}",
            dir.display()
        ));
    }
    if is_elevated() {
        apply_admin_only_dacl(dir)?;
    }
    Ok(())
}

fn apply_admin_only_dacl(path: &Path) -> Result<(), String> {
    unsafe {
        let sddl = to_wide(ADMIN_ONLY_SDDL);
        let mut sd = PSECURITY_DESCRIPTOR::default();
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR(sddl.as_ptr()),
            SDDL_REVISION_1,
            &mut sd,
            None,
        )
        .map_err(|e| format!("Failed to build admin security descriptor: {e}"))?;

        struct LocalSdGuard(PSECURITY_DESCRIPTOR);
        impl Drop for LocalSdGuard {
            fn drop(&mut self) {
                if !self.0 .0.is_null() {
                    unsafe {
                        let _ = LocalFree(HLOCAL(self.0 .0));
                    }
                }
            }
        }
        let _sd_guard = LocalSdGuard(sd);

        let mut dacl_present = windows::Win32::Foundation::BOOL(0);
        let mut dacl_ptr: *mut ACL = std::ptr::null_mut();
        let mut dacl_defaulted = windows::Win32::Foundation::BOOL(0);
        let got_dacl = GetSecurityDescriptorDacl(
            sd,
            &mut dacl_present,
            &mut dacl_ptr,
            &mut dacl_defaulted,
        )
        .is_ok();

        let mut owner_sid = PSID::default();
        let mut owner_defaulted = windows::Win32::Foundation::BOOL(0);
        let got_owner = GetSecurityDescriptorOwner(sd, &mut owner_sid, &mut owner_defaulted).is_ok();

        if !got_dacl || !dacl_present.as_bool() || dacl_ptr.is_null() || !got_owner || owner_sid.0.is_null() {
            return Err("Admin security descriptor lacked Owner or DACL".into());
        }

        // Open handle with FILE_FLAG_OPEN_REPARSE_POINT so we verify and set security on the
        // exact directory object without ever following an attacker-planted junction.
        // CRITICAL: `SetSecurityInfo(..., PROTECTED_DACL_SECURITY_INFORMATION, ...)` requires
        // `READ_CONTROL` and `FILE_LIST_DIRECTORY` (in addition to `WRITE_DAC | WRITE_OWNER`) to
        // read the existing descriptor and propagate inheritable ACEs — omitting them causes
        // `ERROR_ACCESS_DENIED (5)` even when elevated!
        let w_path = to_wide(&plain_path(path));
        let desired_access =
            (FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES | READ_CONTROL | WRITE_DAC | WRITE_OWNER).0;
        let handle = CreateFileW(
            PCWSTR(w_path.as_ptr()),
            desired_access,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            None,
        )
        .map_err(|e| format!("CreateFileW failed on {}: {e}", path.display()))?;

        struct HandleGuard(HANDLE);
        impl Drop for HandleGuard {
            fn drop(&mut self) {
                if !self.0.is_invalid() && !self.0 .0.is_null() {
                    unsafe {
                        let _ = CloseHandle(self.0);
                    }
                }
            }
        }
        let _h_guard = HandleGuard(handle);

        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        if GetFileInformationByHandle(handle, &mut info).is_ok()
            && (info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0) != 0
        {
            return Err(format!(
                "Refusing to apply ACL to reparse point: {}",
                path.display()
            ));
        }

        let err = SetSecurityInfo(
            handle,
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION
                | DACL_SECURITY_INFORMATION
                | PROTECTED_DACL_SECURITY_INFORMATION,
            owner_sid,
            PSID::default(),
            Some(dacl_ptr),
            None,
        );
        if err == ERROR_SUCCESS {
            return Ok(());
        }
        // Fallback if token cannot reassign Owner without SeRestorePrivilege while Owner is
        // already a privileged SID (Administrators/SYSTEM/TrustedInstaller): still enforce DACL!
        let dacl_err = SetSecurityInfo(
            handle,
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            PSID::default(),
            PSID::default(),
            Some(dacl_ptr),
            None,
        );
        if dacl_err == ERROR_SUCCESS && security_is_admin_only(path, false) {
            Ok(())
        } else {
            Err(format!(
                "SetSecurityInfo failed on {}: owner+dacl={err:?}, dacl={dacl_err:?}",
                path.display()
            ))
        }
    }
}

/// Verifies that `path` AND its entire ancestor chain up to the volume root contain ZERO reparse
/// points, have privileged NTFS Owners (`Administrators`, `SYSTEM`, or `TrustedInstaller`), and
/// grant no non-admin write/delete/ACL-takeover access on `path`, its parent, or any ancestor
/// (closing parent-rename, NTFS-owner `WRITE_DAC`, and dangling-junction Local EoP vectors).
pub fn is_path_admin_protected(path: &Path) -> bool {
    if is_reparse_point(path) || !security_is_admin_only(path, false) {
        return false;
    }
    let mut cur = path.parent();
    let mut is_immediate_parent = true;
    while let Some(dir) = cur {
        if is_reparse_point(dir) {
            return false;
        }
        // Immediate parent must deny ALL non-admin write/create/delete rights (so non-admins
        // cannot swap files inside the directory); higher ancestors (like `C:\ProgramData` or
        // `C:\`) must be admin-owned and deny non-admin DELETE/DELETE_CHILD/WRITE_DAC/WRITE_OWNER
        // so non-admins cannot delete or rename protected child directories.
        if !security_is_admin_only(dir, !is_immediate_parent) {
            return false;
        }
        is_immediate_parent = false;
        cur = dir.parent();
    }
    true
}

fn security_is_admin_only(path: &Path, ancestor_mode: bool) -> bool {
    // Full write/modify/delete/ACL-takeover mask for target file & its direct parent directory:
    // FILE_WRITE_DATA (0x2) | FILE_APPEND_DATA (0x4) | FILE_WRITE_EA (0x10) |
    // FILE_DELETE_CHILD (0x40) | FILE_WRITE_ATTRIBUTES (0x100) |
    // DELETE (0x10000) | WRITE_DAC (0x40000) | WRITE_OWNER (0x80000) |
    // GENERIC_WRITE (0x40000000) | GENERIC_ALL (0x10000000)
    const FULL_WRITE_MASK: u32 =
        0x0000_0002 | 0x0000_0004 | 0x0000_0010 | 0x0000_0040 | 0x0000_0100 | 0x0001_0000
            | 0x0004_0000 | 0x0008_0000 | 0x1000_0000 | 0x4000_0000;
    // Higher ancestors (e.g. C:\ProgramData, C:\) legitimately allow Users to create new sibling
    // subdirs (FILE_APPEND_DATA), so forbid any right that could delete/rename/take over an
    // existing admin-owned child directory:
    // FILE_DELETE_CHILD (0x40) | DELETE (0x10000) | WRITE_DAC (0x40000) | WRITE_OWNER (0x80000) | GENERIC_ALL (0x10000000)
    const ANCESTOR_DANGER_MASK: u32 =
        0x0000_0040 | 0x0001_0000 | 0x0004_0000 | 0x0008_0000 | 0x1000_0000;

    let check_mask = if ancestor_mode {
        ANCESTOR_DANGER_MASK
    } else {
        FULL_WRITE_MASK
    };

    unsafe {
        let w_path = to_wide(&plain_path(path));
        let mut owner: PSID = PSID::default();
        let mut dacl: *mut ACL = std::ptr::null_mut();
        let mut sd = PSECURITY_DESCRIPTOR::default();
        let err = GetNamedSecurityInfoW(
            PCWSTR(w_path.as_ptr()),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            Some(&mut owner),
            None,
            Some(&mut dacl),
            None,
            &mut sd,
        );
        if err != ERROR_SUCCESS || sd.0.is_null() {
            return false;
        }
        // NULL DACL or missing Owner -> insecure!
        if dacl.is_null() || owner.0.is_null() {
            let _ = LocalFree(HLOCAL(sd.0));
            return false;
        }

        let mut ti_sid = PSID::default();
        let ti_w = to_wide(TRUSTED_INSTALLER_SID);
        let _ = ConvertStringSidToSidW(PCWSTR(ti_w.as_ptr()), &mut ti_sid);

        let is_privileged_sid = |sid: PSID| -> bool {
            IsWellKnownSid(sid, WinBuiltinAdministratorsSid).as_bool()
                || IsWellKnownSid(sid, WinLocalSystemSid).as_bool()
                || (!ti_sid.0.is_null() && EqualSid(sid, ti_sid).is_ok())
        };

        // NTFS Owner always has implicit WRITE_DAC / READ_CONTROL — reject any non-admin owner!
        let mut safe = is_privileged_sid(owner);

        if safe {
            let mut size_info = ACL_SIZE_INFORMATION::default();
            if GetAclInformation(
                dacl,
                &mut size_info as *mut ACL_SIZE_INFORMATION as *mut core::ffi::c_void,
                core::mem::size_of::<ACL_SIZE_INFORMATION>() as u32,
                AclSizeInformation,
            )
            .is_ok()
            {
                for i in 0..size_info.AceCount {
                    let mut ace_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
                    if GetAce(dacl, i, &mut ace_ptr).is_err() || ace_ptr.is_null() {
                        safe = false;
                        break;
                    }
                    let header = &*(ace_ptr as *const ACE_HEADER);
                    if header.AceType as u32 == ACCESS_ALLOWED_ACE_TYPE {
                        // Inherit-only ACEs do not apply directly to this object itself, only future children.
                        if (header.AceFlags & INHERIT_ONLY_ACE_FLAG) != 0 {
                            continue;
                        }
                        let allow = &*(ace_ptr as *const ACCESS_ALLOWED_ACE);
                        if (allow.Mask & check_mask) != 0 {
                            let sid =
                                PSID(&allow.SidStart as *const u32 as *mut core::ffi::c_void);
                            let privileged = is_privileged_sid(sid)
                                || (ancestor_mode
                                    && IsWellKnownSid(sid, WinCreatorOwnerSid).as_bool());
                            if !privileged {
                                safe = false;
                                break;
                            }
                        }
                    }
                }
            } else {
                safe = false;
            }
        }

        if !ti_sid.0.is_null() {
            let _ = LocalFree(HLOCAL(ti_sid.0));
        }
        let _ = LocalFree(HLOCAL(sd.0));
        safe
    }
}

/// Checks whether a redirect target host/IP is unsafe (loopback, link-local, RFC1918/ULA,
/// IPv6 site-local, NAT64 `64:ff9b::/96`, or unspecified).
pub fn is_unsafe_redirect_host(host: &str) -> bool {
    let h = host
        .trim()
        .trim_matches(['[', ']'])
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if h.is_empty() || h == "localhost" || h.ends_with(".localhost") || h.ends_with(".local") {
        return true;
    }
    if let Ok(ip) = h.parse::<IpAddr>() {
        return match ip {
            IpAddr::V4(v4) => {
                let oct = v4.octets();
                v4.is_loopback()
                    || v4.is_private()
                    || v4.is_link_local()
                    || v4.is_unspecified()
                    || v4.is_broadcast()
                    || v4.is_multicast()
                    || oct[0] == 0
                    || (oct[0] == 100 && (oct[1] & 0xC0) == 64)
            }
            IpAddr::V6(v6) => {
                if let Some(v4) = v6.to_ipv4_mapped() {
                    return is_unsafe_redirect_host(&v4.to_string());
                }
                let seg = v6.segments();
                v6.is_loopback()
                    || v6.is_unspecified()
                    || v6.is_multicast()
                    || (seg[0] & 0xfe00) == 0xfc00
                    || (seg[0] & 0xffc0) == 0xfe80
                    || (seg[0] & 0xffc0) == 0xfec0
                    || (seg[0] == 0x0064
                        && seg[1] == 0xff9b
                        && seg[2] == 0
                        && seg[3] == 0
                        && seg[4] == 0
                        && seg[5] == 0)
            }
        };
    }
    false
}

/// Builds a `reqwest::redirect::Policy` blocking HTTPS->HTTP downgrades, SSRF to loopback/LAN/
/// link-local addresses, and excessive redirect hops. When `github_only` is true, permits ONLY
/// HTTPS redirects to `github.com` and `*.githubusercontent.com`.
pub fn safe_redirect_policy(github_only: bool) -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() >= 5 {
            return attempt.error("Too many HTTP redirects");
        }
        let next = attempt.url();
        let next_scheme = next.scheme();
        if next_scheme != "https" && next_scheme != "http" {
            return attempt.error("Refusing redirect to non-HTTP(S) scheme");
        }
        if github_only && next_scheme != "https" {
            return attempt.error("Refusing non-HTTPS update redirect");
        }
        if attempt.previous().iter().any(|prev| prev.scheme() == "https") && next_scheme != "https"
        {
            return attempt.error("Refusing HTTPS-to-HTTP redirect downgrade");
        }
        let Some(host) = next.host_str() else {
            return attempt.error("Refusing redirect without host");
        };
        if is_unsafe_redirect_host(host) {
            return attempt.error("Refusing redirect to local/private network address");
        }
        if github_only {
            let hl = host.to_ascii_lowercase();
            let ok = hl == "github.com"
                || hl == "api.github.com"
                || hl == "objects.githubusercontent.com"
                || hl == "release-assets.githubusercontent.com"
                || hl.ends_with(".githubusercontent.com");
            if !ok {
                return attempt.error("Refusing update redirect to untrusted host");
            }
        }
        attempt.follow()
    })
}

/// Native Win32 kernel-Mutex single-instance guard (zero Named Pipe squatting / zero
/// `ImpersonateNamedPipeClient` EoP surface). Second launches signal the running instance's
/// hidden control window via `PostMessageW(WM_LONESHIELD_ACTIVATE)`.
pub struct SingleInstanceGuard {
    handle: HANDLE,
    pub window_class: String,
    activated: Arc<AtomicBool>,
}

unsafe impl Send for SingleInstanceGuard {}
unsafe impl Sync for SingleInstanceGuard {}

impl SingleInstanceGuard {
    pub fn acquire(scope_key: &str) -> Result<Option<Self>, String> {
        use sha2::{Digest, Sha256};
        let sid = current_user_sid_string().unwrap_or_else(|| "default".into());
        let hash = hex::encode(Sha256::digest(
            format!("{scope_key}|{sid}").as_bytes(),
        ));
        let tag = &hash[..16];
        let window_class = format!("LoneShieldCtrl_{tag}");
        let mutex_name = if is_elevated() {
            format!(r"Global\LoneShield-SingleInstance-{tag}")
        } else {
            format!(r"Local\LoneShield-SingleInstance-{tag}")
        };
        let w_name = to_wide(&mutex_name);

        unsafe {
            let mut sd = PSECURITY_DESCRIPTOR::default();
            let mut sa = SECURITY_ATTRIBUTES::default();
            let sa_ptr = if is_elevated() {
                let sddl = to_wide("D:P(A;;GA;;;SY)(A;;GA;;;BA)");
                if ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    PCWSTR(sddl.as_ptr()),
                    SDDL_REVISION_1,
                    &mut sd,
                    None,
                )
                .is_ok()
                {
                    sa.nLength = core::mem::size_of::<SECURITY_ATTRIBUTES>() as u32;
                    sa.lpSecurityDescriptor = sd.0;
                    sa.bInheritHandle = windows::Win32::Foundation::BOOL(0);
                    Some(&sa as *const SECURITY_ATTRIBUTES)
                } else {
                    None
                }
            } else {
                None
            };

            let handle_res = CreateMutexW(sa_ptr, false, PCWSTR(w_name.as_ptr()));
            let last_err = GetLastError();
            if !sd.0.is_null() {
                let _ = LocalFree(HLOCAL(sd.0));
            }
            let handle = handle_res
                .map_err(|e| format!("Failed to create single-instance mutex: {e}"))?;

            if last_err == ERROR_ALREADY_EXISTS {
                let _ = CloseHandle(handle);
                // Ask the running instance to show & focus its window via hidden control HWND.
                let w_class = to_wide(&window_class);
                if let Ok(hwnd) = FindWindowW(PCWSTR(w_class.as_ptr()), PCWSTR::null()) {
                    if !hwnd.0.is_null() {
                        let _ = PostMessageW(hwnd, WM_LONESHIELD_ACTIVATE, WPARAM(0), LPARAM(0));
                    }
                }
                return Ok(None);
            }

            Ok(Some(Self {
                handle,
                window_class,
                activated: Arc::new(AtomicBool::new(false)),
            }))
        }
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
        if !self.handle.is_invalid() && !self.handle.0.is_null() {
            unsafe {
                let _ = CloseHandle(self.handle);
            }
        }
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
    luid: u64,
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

fn enumerate_adapters(family: u32) -> Vec<NativeAdapter> {
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST;
    let mut buf_len = 16 * 1024u32;
    // Use Vec<u64> for guaranteed 8-byte alignment required by `IP_ADAPTER_ADDRESSES_LH`.
    let mut buf: Vec<u64> = vec![0u64; (buf_len as usize).div_ceil(8)];
    let mut succeeded = false;

    for _ in 0..4 {
        let ret = unsafe {
            GetAdaptersAddresses(
                family,
                flags,
                None,
                Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
                &mut buf_len,
            )
        };
        if ret == ERROR_SUCCESS.0 {
            succeeded = true;
            break;
        }
        if ret == ERROR_BUFFER_OVERFLOW.0 && buf_len > 0 && buf_len <= 4 * 1024 * 1024 {
            buf.resize((buf_len as usize).div_ceil(8), 0);
        } else {
            return Vec::new();
        }
    }
    if !succeeded || buf_len == 0 {
        return Vec::new();
    }

    let mut out = Vec::new();
    let mut cur = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
    while !cur.is_null() {
        unsafe {
            let a = &*cur;
            let if_index = a.Anonymous1.Anonymous.IfIndex;
            let luid = a.Luid.Value;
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
                luid,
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

fn enumerate_ipv4_adapters() -> Vec<NativeAdapter> {
    enumerate_adapters(AF_INET.0 as u32)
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
    enumerate_adapters(AF_UNSPEC.0 as u32)
        .iter()
        .any(|a| a.friendly_name.eq_ignore_ascii_case(adapter_name))
}

/// Returns the 64-bit `NET_LUID` value of the named network adapter (used by WFP Kill Switch).
pub fn adapter_luid_by_name(adapter_name: &str) -> Option<u64> {
    enumerate_adapters(AF_UNSPEC.0 as u32)
        .into_iter()
        .find(|a| a.friendly_name.eq_ignore_ascii_case(adapter_name) && a.luid != 0)
        .map(|a| a.luid)
}

/// Native Win32 route cleanup (<1ms): removes BOTH IPv4 and IPv6 routes attached to the named
/// LoneShield TUN adapter by matching its 64-bit `NET_LUID` (reliable across both IPv4 & IPv6).
pub fn remove_tun_routes(adapter_name: &str) {
    let adapters = enumerate_adapters(AF_UNSPEC.0 as u32);
    let Some(target_luid) = adapters
        .iter()
        .find(|a| a.friendly_name.eq_ignore_ascii_case(adapter_name) && a.luid != 0)
        .map(|a| a.luid)
    else {
        return;
    };

    for family in [AF_INET, AF_INET6] {
        let mut table_ptr: *mut MIB_IPFORWARD_TABLE2 = std::ptr::null_mut();
        let err = unsafe { GetIpForwardTable2(family, &mut table_ptr) };
        if err != NO_ERROR || table_ptr.is_null() {
            continue;
        }
        let _guard = MibTableGuard(table_ptr);

        unsafe {
            let count = (*table_ptr).NumEntries as usize;
            let rows = std::slice::from_raw_parts((*table_ptr).Table.as_ptr(), count);
            for row in rows {
                if row.InterfaceLuid.Value == target_luid {
                    let _ = DeleteIpForwardEntry2(row);
                }
            }
        }
    }
}

/// Returns the IPv4 interface index of the primary active physical/PPPoE adapter (excluding TUN
/// and virtual adapters) so `IP_UNICAST_IF` sockets can bypass the active TUN interface.
pub fn resolve_physical_if_index(tun_name: &str) -> Option<u32> {
    let adapters = enumerate_ipv4_adapters();
    ranked_default_route_ifindices(&adapters, tun_name)
        .into_iter()
        .next()
}

/// Pins an IPv4 Windows socket handle to `if_index` via `IP_UNICAST_IF` (network byte order)
/// so direct TCPing measurements bypass an active LoneShield TUN interface.
pub fn pin_socket_v4_to_if_index(raw_socket: u64, if_index: u32) -> bool {
    let net_order = if_index.to_be_bytes();
    unsafe {
        setsockopt(
            SOCKET(raw_socket as usize),
            IPPROTO_IP.0,
            IP_UNICAST_IF,
            Some(&net_order),
        ) == 0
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

/// Spawns a lightweight hidden top-level Win32 message window thread that listens for:
/// 1. `WM_ENDSESSION` (`wParam != 0`) so confirmed Windows shutdown/logoff cleanly disengages
///    the Kill Switch, restores WinINET proxy settings, and stops `sing-box` without breaking
///    aborted shutdowns (`WM_QUERYENDSESSION` only replies `TRUE` without tearing down VPN!).
/// 2. `WM_LONESHIELD_ACTIVATE` from second launches to restore/focus the main UI window safely.
pub fn spawn_shutdown_listener(
    window_class: String,
    on_shutdown: impl Fn() + Send + Sync + 'static,
    on_activate: impl Fn() + Send + Sync + 'static,
) {
    static SHUTDOWN_CB: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
    static ACTIVATE_CB: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
    static FIRED: AtomicBool = AtomicBool::new(false);

    if SHUTDOWN_CB.set(Box::new(on_shutdown)).is_err() {
        return;
    }
    let _ = ACTIVATE_CB.set(Box::new(on_activate));

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_QUERYENDSESSION {
            // Do NOT tear down the tunnel on query — the user or another app may cancel shutdown!
            return LRESULT(1);
        }
        if msg == WM_ENDSESSION {
            if wparam.0 != 0 && !FIRED.swap(true, Ordering::SeqCst) {
                if let Some(cb) = SHUTDOWN_CB.get() {
                    cb();
                }
            }
            return LRESULT(0);
        }
        if msg == WM_LONESHIELD_ACTIVATE {
            if let Some(cb) = ACTIVATE_CB.get() {
                cb();
            }
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<()>(1);
    let _ = std::thread::Builder::new()
        .name("loneshield-shutdown".into())
        .spawn(move || unsafe {
            let class_name: Vec<u16> = to_wide(&window_class);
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
            let Ok(hwnd) = hwnd else {
                let _ = ready_tx.send(());
                return;
            };
            // Allow Medium-integrity second launches to wake an elevated LoneShield window (UIPI).
            let _ = ChangeWindowMessageFilterEx(hwnd, WM_LONESHIELD_ACTIVATE, MSGFLT_ALLOW, None);
            let _ = ready_tx.send(());
            let mut msg = MSG::default();
            loop {
                // `GetMessageW` returns 0 on WM_QUIT and -1 on error — check `<= 0` to avoid infinite spin!
                let ret = GetMessageW(&mut msg, None, 0, 0).0;
                if ret <= 0 {
                    break;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        });
    let _ = ready_rx.recv_timeout(Duration::from_millis(200));
}

/// Shows a native Win32 error dialog so fatal startup failures in `windows_subsystem = "windows"`
/// release builds are always visible to the user instead of exiting silently.
pub fn show_fatal_error_dialog(title: &str, message: &str) {
    let w_title = to_wide(title);
    let w_msg = to_wide(message);
    unsafe {
        let _ = MessageBoxW(
            HWND::default(),
            PCWSTR(w_msg.as_ptr()),
            PCWSTR(w_title.as_ptr()),
            MB_OK | MB_ICONERROR,
        );
    }
}

/// Shared timeout helper for safe external HTTP clients.
#[allow(dead_code)]
pub fn default_http_timeout() -> Duration {
    Duration::from_secs(30)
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

    #[test]
    fn ps_quote_neutralizes_ascii_and_unicode_single_quotes() {
        assert_eq!(ps_quote("C:\\O'Neil\\app.exe"), "'C:\\O''Neil\\app.exe'");
        let tricky = "C:\\Users\\a\u{2019};calc.exe\\x";
        let q = ps_quote(tricky);
        assert!(!q.contains('\u{2019}'));
        assert!(q.contains("[char]0x2019"));
    }

    #[test]
    fn unsafe_redirect_host_blocks_loopback_private_and_link_local() {
        assert!(is_unsafe_redirect_host("localhost"));
        assert!(is_unsafe_redirect_host("localhost."));
        assert!(is_unsafe_redirect_host("foo.localhost."));
        assert!(is_unsafe_redirect_host("127.0.0.1"));
        assert!(is_unsafe_redirect_host("169.254.169.254"));
        assert!(is_unsafe_redirect_host("192.168.1.1"));
        assert!(is_unsafe_redirect_host("10.0.0.1"));
        assert!(is_unsafe_redirect_host("::1"));
        assert!(is_unsafe_redirect_host("::ffff:127.0.0.1"));
        assert!(is_unsafe_redirect_host("fec0::1"));
        assert!(is_unsafe_redirect_host("64:ff9b::127.0.0.1"));
        assert!(!is_unsafe_redirect_host("github.com"));
        assert!(!is_unsafe_redirect_host("1.1.1.1"));
    }

    #[test]
    fn admin_protection_and_protected_dacl_handle_work_on_windows() {
        // Real Windows system binaries must pass ancestor + owner + DACL verification,
        // while user-writable temp directories must be rejected.
        let sys_exe = windows_dir().join("System32").join("cmd.exe");
        assert!(
            is_path_admin_protected(&sys_exe),
            "expected {} to be admin-protected",
            sys_exe.display()
        );
        let tmp = std::env::temp_dir().join(format!("ls-acl-test-{}", crate::state::new_id()));
        std::fs::create_dir_all(&tmp).unwrap();
        assert!(!is_path_admin_protected(&tmp));

        // Regression test: opening directory with READ_CONTROL | FILE_LIST_DIRECTORY | WRITE_DAC
        // must allow `SetSecurityInfo(..., PROTECTED_DACL_SECURITY_INFORMATION)` without ACCESS_DENIED (5).
        unsafe {
            let sddl = to_wide("D:PAI(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;FA;;;OW)");
            let mut sd = PSECURITY_DESCRIPTOR::default();
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                PCWSTR(sddl.as_ptr()),
                SDDL_REVISION_1,
                &mut sd,
                None,
            )
            .unwrap();
            let mut present = windows::Win32::Foundation::BOOL(0);
            let mut dacl: *mut ACL = std::ptr::null_mut();
            let mut def = windows::Win32::Foundation::BOOL(0);
            GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut def).unwrap();
            let w_path = to_wide(&plain_path(&tmp));
            let h = CreateFileW(
                PCWSTR(w_path.as_ptr()),
                (FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES | READ_CONTROL | WRITE_DAC).0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
                None,
            )
            .unwrap();
            let err = SetSecurityInfo(
                h,
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                PSID::default(),
                PSID::default(),
                Some(dacl),
                None,
            );
            let _ = CloseHandle(h);
            let _ = LocalFree(HLOCAL(sd.0));
            assert_eq!(err, ERROR_SUCCESS, "SetSecurityInfo must succeed (got {err:?})");
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn single_instance_guard_blocks_duplicate_launch_in_same_scope() {
        let scope = format!("loneshield-test-scope-{}", crate::state::new_id());
        let first = SingleInstanceGuard::acquire(&scope).unwrap();
        assert!(first.is_some());
        let second = SingleInstanceGuard::acquire(&scope).unwrap();
        assert!(second.is_none());
        drop(first);
        let third = SingleInstanceGuard::acquire(&scope).unwrap();
        assert!(third.is_some());
    }
}
