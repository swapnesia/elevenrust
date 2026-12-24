//! One Settings window per interactive Windows session. Background flags are handled before this module is called.
use super::{PAGE_KEYS, start_page, wide};
use std::{ptr::null, sync::OnceLock, time::{Duration, Instant}};
use windows_sys::Win32::{Foundation::*, System::Threading::CreateMutexW, UI::WindowsAndMessaging::*};

const LOCK: &str = r"Local\ElevenRust.Settings.Ui.v1";
pub(super) const CLASS: &str = "WinRustSettings";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Request { Focus, Home, Page(usize) }

impl Request {
    pub(super) fn from_wire(value: usize) -> Option<Self> {
        match value {
            0 => Some(Self::Focus),
            1 => Some(Self::Home),
            page if page - 2 < PAGE_KEYS.len() => Some(Self::Page(page - 2)),
            _ => None,
        }
    }
    pub(super) fn wire(self) -> usize {
        match self { Self::Focus => 0, Self::Home => 1, Self::Page(page) => page + 2 }
    }
}

pub(super) fn request(args: &[String]) -> Request {
    let first = args.get(1).map(String::as_str).unwrap_or_default();
    let arg = if first == "--page" { args.get(2).map(String::as_str).unwrap_or_default() }
        else { first.strip_prefix("--page=").unwrap_or(first) }.trim();
    if arg.eq_ignore_ascii_case("ms-settings:") { return Request::Home; }
    if arg.starts_with('-') { return Request::Focus; }
    start_page(Some(arg)).map_or(Request::Focus, Request::Page)
}

pub(super) fn message() -> u32 {
    static ID: OnceLock<u32> = OnceLock::new();
    *ID.get_or_init(|| unsafe { RegisterWindowMessageW(wide("ElevenRust.Settings.Activate.v1").as_ptr()) })
}

pub(super) struct Claim(HANDLE);
impl Drop for Claim {
    fn drop(&mut self) { unsafe { CloseHandle(self.0); } }
}

/// The kernel creates exactly one named object. No process needs to wait on the owner's thread,
/// and a crash/exit automatically releases the ownership held by the last handle.
fn try_claim(name: &[u16]) -> Option<Claim> {
    unsafe {
        let h = CreateMutexW(null(), 0, name.as_ptr());
        let error = GetLastError();
        if h.is_null() { return None; }
        let claim = Claim(h);
        if error == ERROR_ALREADY_EXISTS { None } else { Some(claim) }
    }
}

fn claim_or_activate(lock: &[u16], class: &[u16], msg: u32, req: Request, timeout: Duration) -> Option<Claim> {
    let until = Instant::now() + timeout;
    loop {
        if let Some(claim) = try_claim(lock) { return Some(claim); }
        // Startup may still be reading pages/COM. A second invocation waits for the message target,
        // never opening another window while the first process retains ownership.
        unsafe {
            let mut pid = 0;
            let hwnd = FindWindowW(class.as_ptr(), null());
            if msg != 0 && !hwnd.is_null() && GetWindowThreadProcessId(hwnd, &mut pid) != 0 {
                AllowSetForegroundWindow(pid);
                if PostMessageW(hwnd, msg, req.wire(), 0) == 0 {
                    // Respect the Windows message filter. At mixed integrity, focus may be
                    // refused and no navigation is sent, but no second window is created.
                    SetForegroundWindow(hwnd);
                }
                return None;
            }
        }
        if Instant::now() >= until { return None; }
        std::thread::sleep(Duration::from_millis(45));
    }
}

pub(super) fn enter(req: Request) -> Option<Claim> {
    claim_or_activate(&wide(LOCK), &wide(CLASS), message(), req, Duration::from_secs(12))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::null_mut;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;

    unsafe extern "system" fn fixture(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
    }

    #[test]
    fn single_instance_waits_for_hidden_fixture_and_posts_the_requested_page() {
        let id = format!("ElevenRust.Settings.Test.{}", std::process::id());
        let lock = wide(&format!("Local\\{id}"));
        let class = wide(&id);
        let primary = try_claim(&lock).expect("fixture startup claim");
        assert!(try_claim(&lock).is_none(), "kernel claim cannot be won twice");
        let msg = message();
        assert_ne!(msg, 0);
        let (lock_copy, class_copy) = (lock.clone(), class.clone());
        let join = std::thread::spawn(move || {
            claim_or_activate(&lock_copy, &class_copy, msg, Request::Page(3), Duration::from_secs(3)).is_none()
        });
        // Simulate the real process spending time in slow COM before its window exists.
        std::thread::sleep(Duration::from_millis(100));
        unsafe {
            let inst = GetModuleHandleW(null());
            let wc = WNDCLASSW { lpfnWndProc: Some(fixture), hInstance: inst, lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
            assert_ne!(RegisterClassW(&wc), 0);
            let hwnd = CreateWindowExW(0, class.as_ptr(), null(), 0, 0, 0, 0, 0, null_mut(), null_mut(), inst, null());
            assert!(!hwnd.is_null());
            assert!(join.join().unwrap());
            let mut posted: MSG = std::mem::zeroed();
            let got = PeekMessageW(&mut posted, hwnd, msg, msg, PM_REMOVE);
            DestroyWindow(hwnd);
            UnregisterClassW(class.as_ptr(), inst);
            assert_ne!(got, 0, "the second activation was delivered");
            assert_eq!(Request::from_wire(posted.wParam), Some(Request::Page(3)));
        }
        drop(primary);
        assert!(try_claim(&lock).is_some(), "an exit must release the claim");
    }
}
