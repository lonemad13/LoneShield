//! Global keyboard shortcuts. A dedicated thread owns a message queue and registers each
//! shortcut with `RegisterHotKey`; Windows posts `WM_HOTKEY` there even while LoneShield is in the
//! tray. A shortcut that another program already holds fails to register, and that failure is
//! reported to the user as a conflict.

use crate::model::{Hotkey, QuickAction};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN};
use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, PeekMessageW, PostThreadMessageW, MSG, PM_NOREMOVE, WM_APP, WM_HOTKEY};

const WM_RELOAD: u32 = WM_APP + 7;

/// Registration result of one shortcut, for the Settings page.
#[derive(Clone, Debug, PartialEq)]
pub struct HotkeyState {
    pub action: QuickAction,
    pub keys: String,
    /// `Ok` when registered; otherwise why not (conflict, bad keys, disabled).
    pub result: Result<(), String>,
}

pub struct Hotkeys {
    thread: AtomicU32,
    wanted: Mutex<Vec<Hotkey>>,
    pub states: Arc<Mutex<Vec<HotkeyState>>>,
}

/// Modifiers and virtual-key code of shortcut text such as "ctrl-alt-r" or "mod-shift-f5".
pub fn parse(keys: &str) -> Result<(HOT_KEY_MODIFIERS, u32), String> {
    let text = keys.trim().to_ascii_lowercase();
    if text.is_empty() {
        return Err("No keys set".into());
    }
    let parts: Vec<&str> = text.split('-').filter(|p| !p.is_empty()).collect();
    let (key, mods_list) = parts.split_last().ok_or("No keys set")?;
    let mut mods = HOT_KEY_MODIFIERS(0);
    for m in mods_list {
        mods |= match *m {
            "mod" | "ctrl" | "control" => MOD_CONTROL,
            "alt" => MOD_ALT,
            "shift" => MOD_SHIFT,
            "win" | "cmd" | "super" => MOD_WIN,
            other => return Err(format!("Unknown modifier \"{other}\"")),
        };
    }
    if mods.0 == 0 || mods == MOD_SHIFT {
        return Err("Add Ctrl, Alt or Win, so the shortcut does not take over normal typing".into());
    }
    let vk = match *key {
        k if k.len() == 1 && k.chars().all(|c| c.is_ascii_alphanumeric()) => k.to_ascii_uppercase().as_bytes()[0] as u32,
        k if k.starts_with('f') && k[1..].parse::<u32>().map(|n| (1..=24).contains(&n)).unwrap_or(false) => 0x6F + k[1..].parse::<u32>().unwrap(),
        "space" => 0x20,
        "enter" | "return" => 0x0D,
        "tab" => 0x09,
        "home" => 0x24,
        "end" => 0x23,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "insert" => 0x2D,
        "delete" => 0x2E,
        "up" => 0x26,
        "down" => 0x28,
        "left" => 0x25,
        "right" => 0x27,
        other => return Err(format!("\"{other}\" cannot be used in a global shortcut")),
    };
    Ok((mods, vk))
}

/// Human form: "Ctrl + Alt + R".
pub fn display(keys: &str) -> String {
    keys.split('-')
        .filter(|p| !p.is_empty())
        .map(|p| match p.to_ascii_lowercase().as_str() {
            "mod" | "ctrl" => "Ctrl".to_string(),
            "alt" => "Alt".to_string(),
            "shift" => "Shift".to_string(),
            "win" | "cmd" | "super" => "Win".to_string(),
            k if k.len() == 1 => k.to_ascii_uppercase(),
            k => {
                let mut c = k.chars();
                c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
            }
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

/// Shortcuts set twice inside LoneShield.
pub fn duplicates(list: &[Hotkey]) -> Vec<String> {
    let mut seen: Vec<(HOT_KEY_MODIFIERS, u32)> = Vec::new();
    let mut out = Vec::new();
    for h in list.iter().filter(|h| h.enabled) {
        if let Ok(k) = parse(&h.keys) {
            if seen.contains(&k) {
                out.push(h.keys.clone());
            }
            seen.push(k);
        }
    }
    out
}

impl Hotkeys {
    /// Starts the hotkey thread. `fire` is called on that thread with the action pressed.
    pub fn start(initial: Vec<Hotkey>, fire: impl Fn(QuickAction) + Send + 'static) -> Arc<Hotkeys> {
        let hk = Arc::new(Hotkeys { thread: AtomicU32::new(0), wanted: Mutex::new(initial), states: Arc::new(Mutex::new(Vec::new())) });
        let me = hk.clone();
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("loneshield-hotkeys".into())
            .spawn(move || {
                let mut msg = MSG::default();
                unsafe {
                    // Creates this thread's message queue before anyone posts to it.
                    let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
                    me.thread.store(GetCurrentThreadId(), Ordering::SeqCst);
                }
                let _ = ready_tx.send(());
                let mut registered: Vec<(i32, QuickAction)> = me.register_all(&[]);
                loop {
                    let got = unsafe { GetMessageW(&mut msg, None, 0, 0) };
                    if !got.as_bool() {
                        break;
                    }
                    match msg.message {
                        WM_HOTKEY => {
                            let id = msg.wParam.0 as i32;
                            if let Some((_, action)) = registered.iter().find(|(i, _)| *i == id) {
                                fire(*action);
                            }
                        }
                        WM_RELOAD => registered = me.register_all(&registered),
                        _ => {}
                    }
                }
            })
            .ok();
        let _ = ready_rx.recv_timeout(std::time::Duration::from_secs(2));
        hk
    }

    /// Runs on the hotkey thread: drops the old registrations and registers the wanted list.
    fn register_all(&self, old: &[(i32, QuickAction)]) -> Vec<(i32, QuickAction)> {
        for (id, _) in old {
            unsafe {
                let _ = UnregisterHotKey(None, *id);
            }
        }
        let wanted = self.wanted.lock().unwrap().clone();
        let dups = duplicates(&wanted);
        let mut states = Vec::new();
        let mut out = Vec::new();
        let mut seen_dup = Vec::new();
        for (n, h) in wanted.iter().enumerate() {
            let result = if !h.enabled {
                Err("Off".to_string())
            } else if dups.contains(&h.keys) && seen_dup.contains(&h.keys) {
                Err("Already used by another LoneShield shortcut".to_string())
            } else {
                if dups.contains(&h.keys) {
                    seen_dup.push(h.keys.clone());
                }
                match parse(&h.keys) {
                    Err(e) => Err(e),
                    Ok((mods, vk)) => {
                        let id = 0x5100 + n as i32;
                        match unsafe { RegisterHotKey(None, id, mods | MOD_NOREPEAT, vk) } {
                            Ok(()) => {
                                out.push((id, h.action));
                                Ok(())
                            }
                            Err(_) => Err("Taken by another program".to_string()),
                        }
                    }
                }
            };
            states.push(HotkeyState { action: h.action, keys: h.keys.clone(), result });
        }
        *self.states.lock().unwrap() = states;
        out
    }

    /// Replaces the shortcuts. The new states are available shortly after.
    pub fn reload(&self, list: Vec<Hotkey>) {
        *self.wanted.lock().unwrap() = list;
        let thread = self.thread.load(Ordering::SeqCst);
        if thread != 0 {
            unsafe {
                let _ = PostThreadMessageW(thread, WM_RELOAD, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn states(&self) -> Vec<HotkeyState> {
        self.states.lock().unwrap().clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_parse() {
        assert_eq!(parse("ctrl-alt-r").unwrap(), (MOD_CONTROL | MOD_ALT, 'R' as u32));
        assert_eq!(parse("mod-shift-f5").unwrap(), (MOD_CONTROL | MOD_SHIFT, 0x74));
        assert_eq!(parse("win-1").unwrap().1, '1' as u32);
        assert!(parse("r").is_err(), "a single key would steal typing");
        assert!(parse("shift-r").is_err());
        assert!(parse("ctrl-hyper-r").is_err());
        assert_eq!(display("mod-alt-pageup"), "Ctrl + Alt + Pageup");
    }

    #[test]
    fn duplicates_are_found() {
        let h = |k: &str| Hotkey { action: QuickAction::ShowWindow, keys: k.into(), enabled: true };
        assert_eq!(duplicates(&[h("ctrl-alt-r"), h("mod-alt-r")]), vec!["mod-alt-r".to_string()]);
        assert!(duplicates(&[h("ctrl-alt-r"), h("ctrl-alt-q")]).is_empty());
    }
}

#[cfg(test)]
mod live {
    use super::*;

    /// Registers a real global shortcut through the hotkey thread and reads its state back.
    #[test]
    #[ignore = "touches the real Windows hotkey table"]
    fn registers_with_windows() {
        let hk = Hotkeys::start(vec![Hotkey { action: QuickAction::ShowWindow, keys: "ctrl-alt-shift-f11".into(), enabled: true }], |_| {});
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert_eq!(hk.states()[0].result, Ok(()));
        // The same keys from a second thread are taken now: reported as a conflict.
        let other = Hotkeys::start(vec![Hotkey { action: QuickAction::ShowWindow, keys: "ctrl-alt-shift-f11".into(), enabled: true }], |_| {});
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert_eq!(other.states()[0].result, Err("Taken by another program".to_string()));
        hk.reload(vec![]);
        other.reload(vec![]);
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}
