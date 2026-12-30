// Native taskbar-route smoke test. The launcher entry point itself installs hotkeys and
// may run user mods: never start main() in a test. Drive its real window procedure
// on a separate desktop (never made the input desktop) with a throwaway profile.
use super::*;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use std::path::PathBuf;

#[link(name = "user32")]
unsafe extern "system" {
    fn CreateDesktopW(name: *const u16, device: *const u16, mode: *const std::ffi::c_void, flags: u32, access: u32, sa: *const std::ffi::c_void) -> isize;
    fn SetThreadDesktop(desktop: isize) -> i32;
}
const CASE: &str = "first_key_window::compact_taskbar_first_input";
const CHILD: &str = "ELEVENRUST_NATIVE_SEARCH_FIXTURE";

#[test]
#[ignore = "opt-in Windows private-desktop GUI smoke, no installation or live desktop interaction"]
fn compact_taskbar_first_input() {
    let Some(profile) = std::env::var_os(CHILD) else {
        let profile = std::env::temp_dir().join(format!("elevenrust-search-test-{}-{}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&profile).unwrap();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([CASE, "--exact", "--ignored", "--nocapture"])
            .env(CHILD, &profile).env("LOCALAPPDATA", profile.join("local"))
            .env("APPDATA", profile.join("roaming")).env("ProgramData", profile.join("machine"))
            .env_remove("WINRUST_STYLE").spawn().unwrap();
        let until = Instant::now() + Duration::from_secs(45);
        let result = loop {
            if let Some(code) = child.try_wait().unwrap() { break Ok(code); }
            if Instant::now() > until { let _ = child.kill(); let _ = child.wait(); break Err("fixture did not respond within 45s"); }
            std::thread::sleep(Duration::from_millis(10));
        };
        // Unique directory created above and never populated from a user-selected path.
        fs::remove_dir_all(&profile).unwrap();
        let status = result.unwrap();
        assert!(status.success(), "private desktop search fixture exited with {status}");
        return;
    };
    let profile = PathBuf::from(profile);
    assert_eq!(profile.parent(), Some(std::env::temp_dir().as_path()));
    assert!(profile.file_name().unwrap().to_string_lossy().starts_with("elevenrust-search-test-"));
    assert_eq!(PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()), profile.join("local"));
    let pinned = profile.join("\u{043f}\u{0430}\u{0440}\u{0430}-fixture.txt");
    fs::write(&pinned, "test").unwrap();
    let pins = profile.join("roaming").join("WinRust");
    fs::create_dir_all(&pins).unwrap();
    fs::write(pins.join("search-pins.txt"), pinned.to_string_lossy().as_bytes()).unwrap();
    // The test-only catalog flag makes the actual query collector use no indexed drives.
    // Exclusions remain real; excluding all drives here would now correctly suppress our fixture pin.
    FIXTURE_CATALOG.set(std::sync::Arc::new(vec![])).unwrap();
    unsafe { run_fixture(&pinned.to_string_lossy()) };
}

unsafe fn pump_until(mut condition: impl FnMut() -> bool, reason: &str) {
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        if condition() { return; }
        assert!(Instant::now() < until, "timeout: {reason}");
        let mut m: MSG = zeroed();
        if PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 {
            assert_ne!(m.message, WM_QUIT, "unexpected quit: {reason}");
            TranslateMessage(&m);
            DispatchMessageW(&m);
        } else { std::thread::sleep(Duration::from_millis(1)); }
    }
}

unsafe fn run_fixture(pinned: &str) {
    let name = wide(&format!("ElevenRustTest-{}", std::process::id()));
    let desktop = CreateDesktopW(name.as_ptr(), null(), null(), 0, 0x1ff, null());
    assert_ne!(desktop, 0, "cannot create private desktop: {}", GetLastError());
    assert_ne!(SetThreadDesktop(desktop), 0, "cannot enter private desktop: {}", GetLastError());
    let mut token = 0;
    let mut input: GdiplusStartupInput = zeroed();
    input.GdiplusVersion = 1;
    assert_eq!(GdiplusStartup(&mut token, &input, null_mut()), 0);
    let instance = GetModuleHandleW(null());
    let class = wide("rs_launcher");
    let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: instance, lpszClassName: class.as_ptr(), ..zeroed() };
    assert_ne!(RegisterClassW(&wc), 0);
    let hwnd = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST, class.as_ptr(), wide("Search fixture").as_ptr(), WS_POPUP, 0, 0, 10, 10, null_mut(), null_mut(), instance, null());
    assert!(!hwnd.is_null());
    st(|s| s.scale = search_scale());
    apply_style(hwnd);
    let mut first_paints = Vec::new();
    let mut openings = Vec::new();
    for (case, word) in ["settings", "\u{043f}\u{0430}\u{0440}\u{0430}", "2+2", "settings", "\u{043d}\u{0430}\u{0441}", "2+2", "\u{043f}\u{0430}\u{0440}\u{0430}"].into_iter().enumerate() {
        let excluded = case == 6;
        if excluded {
            // The same existing pin must disappear when the user excludes its enclosing folder.
            let dir = PathBuf::from(pinned).parent().unwrap().to_owned();
            fs::write(winrust_common::search::exclude_file().unwrap(), dir.to_string_lossy().as_bytes()).unwrap();
        }
        let opened = Instant::now();
        // Same posted message and parameters as topbar::launch::open_launcher for a compact button.
        assert_ne!(PostMessageW(hwnd, WM_HOTKEY, 1, (MOD_ALT | MOD_NOREPEAT) as isize | ((VK_SPACE as isize) << 16)), 0);
        pump_until(|| IsWindowVisible(hwnd) != 0 && st(|s| s.ta > 0.0), "open");
        UpdateWindow(hwnd);
        openings.push(opened.elapsed().as_micros());
        eprintln!("first frame of {}-unit query, opening took {} us", word.encode_utf16().count(), openings.last().unwrap());
        let mut letters = word.encode_utf16();
        let first = letters.next().unwrap();
        let began = Instant::now();
        SendMessageW(hwnd, WM_CHAR, first as usize, 0);
        assert!(st(|s| s.text == [first] && s.ta > 0.0), "first key lost/window dismissed");
        assert_ne!(InvalidateRect(hwnd, null(), 0), 0);
        assert_ne!(UpdateWindow(hwnd), 0);
        first_paints.push(began.elapsed().as_micros());
        for next in letters { SendMessageW(hwnd, WM_CHAR, next as usize, 0); }
        assert_eq!(st(|s| String::from_utf16_lossy(&s.text)), word, "rapid query input lost");
        pump_until(|| st(|s| s.index_answered.is_some()), "receive final query");
        assert!(IsWindowVisible(hwnd) != 0 && st(|s| s.ta > 0.0));
        if word == "settings" {
            assert!(st(|s| s.results.iter().any(|r| quick::split(r).is_some_and(|v| v.3.starts_with("run:ms-settings:")))), "settings destination missing");
        } else if word == "\u{043f}\u{0430}\u{0440}\u{0430}" {
            assert_eq!(st(|s| s.results.iter().any(|r| r == pinned)), !excluded,
                "Cyrillic fixture pin should be present unless explicitly excluded");
        } else if word == "2+2" {
            assert!(st(|s| s.results.iter().any(|r| quick::split(r).is_some_and(|r| r.0 == "= 4"))), "current calculator result not delivered");
            if let Some(path) = std::env::var_os("ELEVENRUST_NATIVE_CALC_BMP") {
                let only_calculator = st(|s| s.results.iter().filter(|r| quick::split(r).is_some_and(|v| v.0 == "= 4")).cloned().collect());
                apply_results(hwnd, only_calculator);
                capture_calculator(hwnd, PathBuf::from(path));
            }
        }
        assert_ne!(PostMessageW(hwnd, WM_HOTKEY, 1, (MOD_ALT | MOD_NOREPEAT) as isize | ((VK_SPACE as isize) << 16)), 0);
        pump_until(|| IsWindowVisible(hwnd) == 0, "close");
    }
    println!("private-desktop native open through first paint (us): {openings:?}");
    println!("private-desktop WM_CHAR through first paint (us): {first_paints:?}");
    DestroyWindow(hwnd);
    UnregisterClassW(class.as_ptr(), instance);
    windows_sys::Win32::Graphics::GdiPlus::GdiplusShutdown(token);
    // The child process exits immediately; Windows closes its private desktop handle.
}


unsafe fn capture_calculator(hwnd: HWND, out: PathBuf) {
    assert!(st(|s| s.text == "2+2".encode_utf16().collect::<Vec<_>>() && s.results.len() == 1));
    let size = st(|s| (s.viewport.width, s.th.round() as i32));
    SetWindowPos(hwnd, null_mut(), 0, 0, size.0, size.1, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
    InvalidateRect(hwnd, null(), 0);
    UpdateWindow(hwnd);
    let window_dc = GetDC(hwnd);
    let dc = CreateCompatibleDC(window_dc);
    let mut bi: BITMAPINFO = zeroed();
    bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    bi.bmiHeader.biWidth = size.0;
    bi.bmiHeader.biHeight = -size.1;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    let mut bits = null_mut();
    let bmp = CreateDIBSection(window_dc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    assert!(!bmp.is_null() && !bits.is_null());
    let old = SelectObject(dc, bmp);
    assert_ne!(BitBlt(dc, 0, 0, size.0, size.1, window_dc, 0, 0, SRCCOPY), 0);
    GdiFlush();
    assert_eq!(GetPixel(dc, size.0 / 2, 7), rgb(c_bg()), "unpainted private window");
    let pixels = std::slice::from_raw_parts(bits.cast::<u8>(), (size.0 * size.1 * 4) as usize);
    let mut b = Vec::with_capacity(54 + pixels.len());
    b.extend(b"BM"); b.extend(((54 + pixels.len()) as u32).to_le_bytes());
    b.extend(0u32.to_le_bytes()); b.extend(54u32.to_le_bytes()); b.extend(40u32.to_le_bytes());
    b.extend(size.0.to_le_bytes()); b.extend((-size.1).to_le_bytes());
    b.extend(1u16.to_le_bytes()); b.extend(32u16.to_le_bytes()); b.resize(54, 0); b.extend_from_slice(pixels);
    fs::write(out, b).unwrap();
    SelectObject(dc, old); DeleteObject(bmp); DeleteDC(dc); ReleaseDC(hwnd, window_dc);
}
