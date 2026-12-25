// The companion rust-search test receives this exact message and exercises input/paint.
// Never start a real taskbar, launch search or switch the active desktop for this probe.
use super::*;

#[test]
#[ignore = "opt-in check of the compact search button on a private Windows desktop"]
fn compact_magnifier_posts_search_hotkey() {
    use std::time::{SystemTime, UNIX_EPOCH};
    use windows_sys::Win32::System::{StationsAndDesktops::*, Threading::GetCurrentThreadId};
    const CHILD: &str = "ELEVENRUST_MAGNIFIER_FIXTURE";
    let Some(p) = std::env::var_os(CHILD) else {
        let id = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let p = std::env::temp_dir().join(format!("elevenrust-magnifier-{}-{id}", std::process::id()));
        std::fs::create_dir(&p).unwrap();
        let f = p.join("programs").join("rs-search");
        std::fs::create_dir_all(&f).unwrap();
        // A presence marker, never an executable. Assert our recipient is discoverable before dispatch.
        std::fs::write(f.join("rs-launcher.exe"), []).unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["search_button_test::compact_magnifier_posts_search_hotkey", "--exact", "--ignored", "--nocapture"])
            .env(CHILD, &p).env("APPDATA", p.join("roaming")).env("LOCALAPPDATA", p.join("local"))
            .env("ProgramFiles", p.join("programs")).env("ProgramData", p.join("machine"))
            .env_remove("WINRUST_STYLE").status().unwrap();
        std::fs::remove_dir_all(&p).unwrap();
        assert!(status.success(), "button fixture failed: {status}");
        return;
    };
    let p = PathBuf::from(p);
    assert_eq!(p.parent(), Some(std::env::temp_dir().as_path()));
    assert!(p.file_name().unwrap().to_string_lossy().starts_with("elevenrust-magnifier-"));
    // Windows may rebuild ProgramFiles at process startup. Set it only in this isolated child.
    unsafe { std::env::set_var("ProgramFiles", p.join("programs")); }
    assert_eq!(PathBuf::from(std::env::var_os("ProgramFiles").unwrap()), p.join("programs"));
    unsafe {
        let desk_name = wide(&format!("ElevenRustMagnifier-{}", std::process::id()));
        let original = GetThreadDesktop(GetCurrentThreadId());
        let desk = CreateDesktopW(desk_name.as_ptr(), null(), null(), 0, DESKTOP_CREATEWINDOW | DESKTOP_READOBJECTS | DESKTOP_WRITEOBJECTS | DESKTOP_ENUMERATE, null());
        assert!(!desk.is_null(), "private desktop required");
        assert_ne!(SetThreadDesktop(desk), 0);
        windows_sys::Win32::UI::Input::Ime::ImmDisableIME(GetCurrentThreadId());
        let hi = GetModuleHandleW(null());
        let cls = wide("rs_launcher");
        let wc = WNDCLASSW { lpszClassName: cls.as_ptr(), lpfnWndProc: Some(DefWindowProcW), hInstance: hi, ..zeroed() };
        assert_ne!(RegisterClassW(&wc), 0);
        let receiver = CreateWindowExW(WS_EX_NOACTIVATE, cls.as_ptr(), null(), WS_POPUP, 0, 0, 8, 8, null_mut(), null_mut(), hi, null());
        let bar = CreateWindowExW(WS_EX_NOACTIVATE, wide("STATIC").as_ptr(), null(), WS_POPUP, 0, 0, 1280, 48, null_mut(), null_mut(), hi, null());
        assert!(!receiver.is_null() && !bar.is_null());
        let mut found: HWND = null_mut();
        EnumWindows(Some(launch::find_launcher), &mut found as *mut _ as LPARAM);
        assert_eq!(found, receiver, "must route only to our synthetic recipient");
        SCALE.set(1.0);
        let l = bar_layout(bar);
        let x = l.lead_pos(SEARCH).expect("missing search button") + l.bw / 2;
        assert_eq!(hit(bar, x, 24), SEARCH, "button does not hit the compact magnifier");
        wndproc(bar, WM_LBUTTONDOWN, 1, (24 << 16) | x as isize);
        wndproc(bar, WM_LBUTTONUP, 0, (24 << 16) | x as isize);
        let mut msg: MSG = zeroed();
        assert_ne!(PeekMessageW(&mut msg, receiver, WM_HOTKEY, WM_HOTKEY, PM_REMOVE), 0);
        assert_eq!((msg.wParam, msg.lParam), (1, (MOD_ALT | MOD_NOREPEAT) as isize | ((VK_SPACE as isize) << 16)));
        assert_eq!(PeekMessageW(&mut msg, receiver, WM_HOTKEY, WM_HOTKEY, PM_REMOVE), 0, "one click must not toggle twice");
        DestroyWindow(receiver);

        // Simulate a launcher arriving after three rapid clicks. The installed-path check
        // below sees a missing executable, so no actual program can start. Registering a
        // window on the fixture desktop lets the real timer discover it on its next tick.
        std::fs::remove_file(p.join("programs").join("rs-search").join("rs-launcher.exe")).unwrap();
        BAR.store(bar as isize, Relaxed);
        for _ in 0..3 {
            wndproc(bar, WM_LBUTTONDOWN, 1, (24 << 16) | x as isize);
            wndproc(bar, WM_LBUTTONUP, 0, (24 << 16) | x as isize);
            assert!(!fly::is_open(fly::Kind::Start), "cold click showed Start while launcher was starting");
        }
        let ready = CreateWindowExW(WS_EX_NOACTIVATE, cls.as_ptr(), null(), WS_POPUP, 0, 0, 8, 8, null_mut(), null_mut(), hi, null());
        assert!(!ready.is_null());
        wndproc(bar, WM_TIMER, search_button::READY_TIMER, 0);
        assert_ne!(PeekMessageW(&mut msg, ready, WM_HOTKEY, WM_HOTKEY, PM_REMOVE), 0, "ready launcher never opened");
        assert_eq!(msg.wParam, 1);
        wndproc(bar, WM_TIMER, search_button::READY_TIMER, 0);
        assert_eq!(PeekMessageW(&mut msg, ready, WM_HOTKEY, WM_HOTKEY, PM_REMOVE), 0, "duplicate requests after readiness");
        assert!(!fly::is_open(fly::Kind::Start));
        DestroyWindow(ready);
        BAR.store(0, Relaxed);
        DestroyWindow(bar);
        UnregisterClassW(cls.as_ptr(), hi);
        SetThreadDesktop(original);
        CloseDesktop(desk);
    }
}
