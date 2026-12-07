//! One LoneShield at a time. A second launch asks the running one to show its window, then exits,
//! so there is never a second tray icon or a second tunnel.

use windows::core::w;
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE, INFINITE,
};

/// Held for the life of the process; the mutex is released when it is dropped.
pub struct InstanceGuard(HANDLE);

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// Returns `None` when another LoneShield is already running in this session.
pub fn acquire() -> Option<InstanceGuard> {
    unsafe {
        let handle = CreateMutexW(None, true, w!(r"Local\LoneShield-instance")).ok()?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(handle);
            return None;
        }
        Some(InstanceGuard(handle))
    }
}

/// Asks the running LoneShield to show its window.
pub fn signal_running() {
    unsafe {
        if let Ok(event) = OpenEventW(EVENT_MODIFY_STATE, false, w!(r"Local\LoneShield-show")) {
            let _ = SetEvent(event);
            let _ = CloseHandle(event);
        }
    }
}

/// Calls `on_show` each time a second launch asks this instance to show itself.
pub fn listen(on_show: impl Fn() + Send + 'static) {
    std::thread::spawn(move || unsafe {
        let Ok(event) = CreateEventW(None, false, false, w!(r"Local\LoneShield-show")) else { return };
        while WaitForSingleObject(event, INFINITE) == WAIT_OBJECT_0 {
            on_show();
        }
    });
}
