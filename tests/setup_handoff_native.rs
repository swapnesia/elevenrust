//! Exercises the real installed-image handoff against a copied, harmless test harness.
//! No real installer, registry, user workspace, or interactive input is involved.
#![cfg(windows)]
#[allow(dead_code)]
#[path = "../src/update/manifest.rs"]
mod manifest;
#[path = "../src/update/installed_handoff.rs"]
mod installed_handoff;

use std::{
    fs,
    io,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Foundation::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::*,
};

const RELATIVE: &str = r"WinRust\WinRust.exe";
const TEST_ARGUMENTS: &str = "private_child --exact --ignored --nocapture";
const DESKTOP_ACCESS: u32 = 0x0002 | 0x0001 | 0x0080 | 0x0040;

#[link(name = "user32")]
unsafe extern "system" {
    fn CreateDesktopW(name: *const u16, device: *const u16, mode: *const std::ffi::c_void, flags: u32, access: u32, sa: *const std::ffi::c_void) -> isize;
    fn OpenDesktopW(name: *const u16, flags: u32, inherit: i32, access: u32) -> isize;
    fn SetThreadDesktop(h: isize) -> i32;
    fn GetThreadDesktop(id: u32) -> isize;
    fn CloseDesktop(h: isize) -> i32;
}

struct RestoreDesktop { prior: isize, owned: isize }
impl Drop for RestoreDesktop {
    fn drop(&mut self) {
        unsafe { SetThreadDesktop(self.prior); CloseDesktop(self.owned); }
    }
}
fn desk(name: &str, create: bool) -> RestoreDesktop {
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    let name = wide(name);
    unsafe {
        let prior = GetThreadDesktop(GetCurrentThreadId());
        let owned = if create {
            CreateDesktopW(name.as_ptr(), null(), null(), 0, DESKTOP_ACCESS, null())
        } else {
            OpenDesktopW(name.as_ptr(), 0, 0, DESKTOP_ACCESS)
        };
        assert_ne!(owned, 0, "cannot open private desktop: {}", io::Error::last_os_error());
        assert_ne!(SetThreadDesktop(owned), 0, "cannot enter private desktop: {}", io::Error::last_os_error());
        RestoreDesktop { prior, owned }
    }
}
fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let id = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let p = std::env::temp_dir().join(format!("ElevenRustHandoff-{}-{id}", std::process::id()));
        fs::create_dir(&p).unwrap();
        fs::create_dir(p.join("WinRust")).unwrap();
        fs::copy(std::env::current_exe().unwrap(), p.join(RELATIVE)).unwrap();
        Self(p)
    }
    fn file(&self, name: &str) -> PathBuf { self.0.join(name) }
    fn digest(&self) -> String { manifest::sha256_hex(&fs::read(self.file(RELATIVE)).unwrap()) }
    fn desktop_name(&self) -> &str { self.0.file_name().and_then(|name| name.to_str()).unwrap() }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::write(self.file("stop"), []);
        let until = Instant::now() + Duration::from_secs(3);
        loop {
            if fs::remove_dir_all(&self.0).is_ok() || Instant::now() > until { break }
            thread::sleep(Duration::from_millis(30));
        }
    }
}

struct Hidden(HWND);
impl Hidden {
    fn new() -> Self {
        unsafe {
            let cls = wide("WinRust");
            let instance = GetModuleHandleW(null());
            let wc = WNDCLASSW { hInstance: instance, lpszClassName: cls.as_ptr(), lpfnWndProc: Some(DefWindowProcW), ..std::mem::zeroed() };
            assert_ne!(RegisterClassW(&wc), 0);
            let h = CreateWindowExW(WS_EX_NOACTIVATE, cls.as_ptr(), wide("ElevenRust test, hidden").as_ptr(),
                WS_POPUP, 0, 0, 10, 10, null_mut(), null_mut(), instance, null());
            assert!(!h.is_null());
            assert_eq!(IsWindowVisible(h), 0);
            Self(h)
        }
    }
}
impl Drop for Hidden { fn drop(&mut self) { unsafe { DestroyWindow(self.0); UnregisterClassW(wide("WinRust").as_ptr(), GetModuleHandleW(null())); } } }

#[test]
fn pins_only_the_expected_ordinary_executable() {
    use std::os::windows::fs::OpenOptionsExt;
    let f = Fixture::new();
    let relative = Path::new(RELATIVE);
    let digest = f.digest();
    assert!(installed_handoff::lock_verified_image(&f.0, relative, &"0".repeat(64)).is_err());
    assert!(installed_handoff::lock_verified_image(&f.0, Path::new(r"WinRust\missing.exe"), &digest).is_err());
    assert!(installed_handoff::lock_verified_image(&f.0, &f.file(RELATIVE), &digest).is_err());
    let image = installed_handoff::lock_verified_image(&f.0, relative, &digest).unwrap();
    assert_eq!(image.path(), f.file(RELATIVE));
    assert!(fs::OpenOptions::new().write(true).share_mode(7).open(image.path()).is_err(), "verified bytes can be modified while open");
    assert!(fs::rename(image.path(), f.file(r"WinRust\renamed.exe")).is_err(), "verified name is replaceable while open");
    drop(image);
    let name = f.file(RELATIVE);
    let mut data = fs::read(&name).unwrap();
    data[512] ^= 1;
    fs::write(&name, data).unwrap();
    assert!(installed_handoff::lock_verified_image(&f.0, relative, &digest).is_err(), "tampered on-disk attachment must not run");
}

#[test]
#[ignore = "opt-in ShellExecuteEx on a private desktop; launches only its own copied test binary"]
fn verified_handoff_ignores_an_old_window_and_requires_the_spawned_child() {
    let f = Fixture::new();
    let _desktop = desk(f.desktop_name(), true);
    let old = Hidden::new(); // a ready window in the old process must not be accepted
    assert_ne!(unsafe { SetPropW(old.0, wide(installed_handoff::READY_PROPERTY).as_ptr(), 1usize as HANDLE) }, 0);
    let image = installed_handoff::lock_verified_image(&f.0, Path::new(RELATIVE), &f.digest()).unwrap();
    fs::write(f.file("mode"), "exit").unwrap();
    let start = Instant::now();
    assert!(installed_handoff::open_when_ready(&image, TEST_ARGUMENTS, old.0).is_err(), "preexisting window cannot authorize closing its old launcher");
    assert!(start.elapsed() < Duration::from_secs(10));
    assert_ne!(unsafe { IsWindow(old.0) }, 0);
    assert!(!f.file("ready").exists());

    fs::write(f.file("mode"), "ready").unwrap();
    let start = Instant::now();
    installed_handoff::open_when_ready(&image, TEST_ARGUMENTS, old.0).unwrap();
    let child: u32 = fs::read_to_string(f.file("ready")).unwrap().parse().unwrap();
    assert_ne!(child, std::process::id());
    assert!(start.elapsed() < Duration::from_secs(10));
    assert_ne!(unsafe { IsWindow(old.0) }, 0, "readiness is not permission to terminate the caller");
    fs::write(f.file("stop"), []).unwrap();
    let until = Instant::now() + Duration::from_secs(3);
    while !f.file("done").is_file() {
        assert!(Instant::now() < until, "the private helper did not exit");
        thread::sleep(Duration::from_millis(15));
    }
}

#[test]
#[ignore = "helper for verified_handoff_ignores_an_old_window_and_requires_the_spawned_child"]
fn private_child() {
    let exe = std::env::current_exe().unwrap();
    if exe.file_name().and_then(|n| n.to_str()) != Some("WinRust.exe") { return; }
    let root = exe.parent().unwrap().parent().unwrap();
    assert_eq!(root.parent(), Some(std::env::temp_dir().as_path()));
    let id = root.file_name().and_then(|n| n.to_str()).unwrap();
    assert!(id.starts_with("ElevenRustHandoff-"));
    let mode = fs::read_to_string(root.join("mode")).unwrap();
    if mode == "exit" { return; }
    assert_eq!(mode, "ready");
    let _desktop = desk(id, false);
    // The fixture announces its PID before creating the real hidden window. A correct parent
    // returns only after EnumWindows identifies that window's PID (not merely this file).
    fs::write(root.join("ready"), std::process::id().to_string()).unwrap();
    thread::sleep(Duration::from_millis(80));
    let hidden = Hidden::new();
    assert_ne!(unsafe { SetPropW(hidden.0, wide(installed_handoff::READY_PROPERTY).as_ptr(), 1usize as HANDLE) }, 0);
    let until = Instant::now() + Duration::from_secs(10);
    while !root.join("stop").exists() && Instant::now() < until { thread::sleep(Duration::from_millis(15)); }
    drop(hidden);
    fs::write(root.join("done"), []).unwrap();
}
