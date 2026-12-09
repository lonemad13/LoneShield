//! Windows notifications (toasts). LoneShield registers its own AppUserModelID under HKCU so the
//! toast shows "LoneShield" and its icon without a Start-menu shortcut. Toasts are shown from one
//! worker thread with WinRT initialised; when Windows refuses, the failure is logged once.

use std::sync::mpsc::{channel, Sender};
use std::sync::{Mutex, OnceLock};
use windows::core::HSTRING;
use windows::Data::Xml::Dom::XmlDocument;
use windows::Win32::System::Registry::{RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ};
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};

pub const AUMID: &str = "LoneShield.Desktop";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Connected,
    Interrupted,
    ProfileSwitched,
    ServerChanged,
    Recovery,
    /// Data usage alerts.
    Usage,
}

struct Toast {
    title: String,
    body: String,
}

static SENDER: OnceLock<Mutex<Sender<Toast>>> = OnceLock::new();
static FAILURE: OnceLock<Mutex<Option<String>>> = OnceLock::new();

fn reg_set(key: HKEY, name: &str, value: &str) {
    let wide: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = unsafe { std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2) };
    unsafe {
        let _ = RegSetValueExW(key, &HSTRING::from(name), 0, REG_SZ, Some(bytes));
    }
}

/// Registers the AppUserModelID with a display name and icon. Safe to repeat.
fn register(icon: Option<&std::path::Path>) {
    unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(AUMID));
        let mut key = HKEY::default();
        let path = HSTRING::from(format!("Software\\Classes\\AppUserModelId\\{AUMID}"));
        if RegCreateKeyExW(HKEY_CURRENT_USER, &path, 0, None, REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut key, None).is_ok() {
            reg_set(key, "DisplayName", "LoneShield");
            if let Some(icon) = icon {
                reg_set(key, "IconUri", &icon.to_string_lossy());
            }
            let _ = RegCloseKey(key);
        }
    }
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn show(t: &Toast) -> windows::core::Result<()> {
    let xml = format!(
        "<toast><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text></binding></visual></toast>",
        escape(&t.title),
        escape(&t.body)
    );
    let doc = XmlDocument::new()?;
    doc.LoadXml(&HSTRING::from(xml))?;
    let toast = ToastNotification::CreateToastNotification(&doc)?;
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(AUMID))?.Show(&toast)
}

/// Starts the notification thread. `icon` is a PNG file shown in the toast.
pub fn init(icon: Option<std::path::PathBuf>) {
    if SENDER.get().is_some() {
        return;
    }
    let (tx, rx) = channel::<Toast>();
    let _ = SENDER.set(Mutex::new(tx));
    let _ = FAILURE.set(Mutex::new(None));
    let _ = std::thread::Builder::new().name("loneshield-notify".into()).spawn(move || {
        unsafe {
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
        }
        register(icon.as_deref());
        while let Ok(t) = rx.recv() {
            if let Err(e) = show(&t) {
                if let Some(f) = FAILURE.get() {
                    *f.lock().unwrap() = Some(e.message().to_string());
                }
            }
        }
    });
}

/// Shows a notification if `enabled`. Returns immediately.
pub fn send(enabled: bool, title: impl Into<String>, body: impl Into<String>) {
    if !enabled {
        return;
    }
    if let Some(tx) = SENDER.get() {
        let _ = tx.lock().unwrap().send(Toast { title: title.into(), body: body.into() });
    }
}

/// The last error Windows gave for a notification, once.
pub fn take_failure() -> Option<String> {
    FAILURE.get().and_then(|f| f.lock().unwrap().take())
}

/// Whether the user wants this kind of notification.
pub fn wanted(n: &crate::model::Notifications, kind: Kind) -> bool {
    match kind {
        Kind::Connected => n.connected,
        Kind::Interrupted => n.interrupted,
        Kind::ProfileSwitched => n.profile_switched,
        Kind::ServerChanged => n.server_changed,
        Kind::Recovery => n.recovery,
        Kind::Usage => n.usage,
    }
}

/// Sends `kind` if the saved settings allow it.
pub fn event(ctx: &crate::AppCtx, kind: Kind, title: impl Into<String>, body: impl Into<String>) {
    let on = wanted(&ctx.data.lock().unwrap().settings.notifications, kind);
    send(on, title, body);
}
