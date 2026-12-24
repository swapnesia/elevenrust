//! Saving and restoring Explorer's native taskbar.

use super::*;
use std::{io::{self, Read, Write}, path::Path};

fn snapshot_path() -> io::Result<PathBuf> {
    std::env::var_os("APPDATA").map(PathBuf::from).filter(|p| p.is_absolute())
        .map(|p| p.join("topbar-taskbar-state.txt"))
        .ok_or_else(|| io::Error::other("user profile unavailable"))
}

// Windows 10/11 do not expose ABS_ALWAYSONTOP in ABM_GETSTATE; accept older snapshots with that bit.
fn read_mode(path: &Path) -> io::Result<Option<usize>> {
    let mut text = String::new();
    match std::fs::File::open(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        other => { other?.take(33).read_to_string(&mut text)?; }
    }
    text.trim().parse::<usize>().ok().filter(|v| *v <= 3 && text.len() <= 32)
        .map(Some).ok_or_else(|| io::Error::other("invalid taskbar state"))
}

fn remember_mode(path: &Path, current: usize) -> io::Result<usize> {
    if let Some(mode) = read_mode(path)? { return Ok(mode) }
    let mut file = match std::fs::File::create_new(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists =>
            return read_mode(path)?.ok_or(e), // another instance won; never overwrite it
        Err(e) => return Err(e),
    };
    write!(file, "{current}")?;
    file.sync_all()?;
    Ok(current)
}

// GETSTATE legitimately returns zero; first require a responsive native taskbar API.
unsafe fn ab_state(hwnd: HWND, state: Option<usize>) -> Option<usize> {
    let mut ab: APPBARDATA = zeroed();
    ab.cbSize = size_of::<APPBARDATA>() as u32;
    ab.hWnd = hwnd;
    if SHAppBarMessage(ABM_GETTASKBARPOS, &mut ab) == 0 { return None }
    if let Some(mode) = state {
        ab.lParam = mode as isize;
        SHAppBarMessage(ABM_SETSTATE, &mut ab);
    }
    Some(SHAppBarMessage(ABM_GETSTATE, &mut ab))
}

// A second topbar can also own Shell_TrayWnd. Only accept a window of the system Explorer.
unsafe fn native_owner(hwnd: HWND) -> bool {
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    let mut dir = [0u16; 260];
    let n = windows_sys::Win32::System::SystemInformation::GetWindowsDirectoryW(dir.as_mut_ptr(), dir.len() as u32) as usize;
    if n == 0 || n >= dir.len() { return false }
    let expected = PathBuf::from(String::from_utf16_lossy(&dir[..n])).join("explorer.exe");
    winrust_common::proc::exe_path(pid).is_some_and(|exe| expected.to_string_lossy().eq_ignore_ascii_case(&exe))
}

unsafe fn native_primary() -> HWND {
    let class = wide("Shell_TrayWnd");
    let mut h = null_mut();
    loop {
        h = FindWindowExW(null_mut(), h, class.as_ptr(), null());
        if h.is_null() || native_owner(h) { return h }
    }
}

/// Even when Explorer appears after us, never alter its mode or hide its bar before a durable snapshot exists.
pub(super) unsafe fn hide_taskbar() {
    let tb = native_primary();
    if tb.is_null() { return }
    if OLD_STATE.get().is_none() {
        let Some(current) = ab_state(tb, None) else { return };
        let Ok(mode) = snapshot_path().and_then(|p| remember_mode(&p, current)) else { return };
        OLD_STATE.set(Some(mode));
    }
    if ab_state(tb, Some(ABS_AUTOHIDE as usize)).is_none() { return }
    for t in ours_to_hide() {
        if native_owner(t) { ShowWindow(t, SW_HIDE); }
    }
}

/// Explorer's taskbars the bar replaces: the other monitors' ones while it has bars there (a display without a taskbar
/// counts as one), and on a display without a taskbar always.
pub(super) unsafe fn ours_to_hide() -> Vec<HWND> {
    let all = second::enabled();
    tray().into_iter().enumerate().filter(|&(i, t)| !t.is_null() && (i == 0 || all || second::hidden_at(t) || second::on_bar_monitor(t))).map(|(_, t)| t).collect()
}

// A strict restore needs an observed baseline. Native auto-hide can correctly be invisible.
fn restored(expected: Option<usize>, observed: Option<usize>, visible: bool) -> bool {
    let (Some(old), Some(actual)) = (expected, observed) else { return false };
    let hidden = ABS_AUTOHIDE as usize;
    (old & hidden) == (actual & hidden) && (actual & hidden != 0 || visible)
}

// None is not evidence of a pristine installation; only the installer can select the clean branch.
fn valid_preflight(clean: bool, saved: Option<usize>, observed: Option<usize>, visible: bool) -> bool {
    if !clean { return saved.is_some() }
    observed.is_some() && restored(saved.or(observed), observed, visible)
}

// The check variants are read-only. Preparation for a confirmed first install captures the native
// mode before any shell changes. Updating a running shell only verifies the existing snapshot.
pub(super) unsafe fn check_or_prepare(clean: bool, prepare: bool) -> bool {
    let Ok(path) = snapshot_path() else { return false };
    let Ok(saved) = read_mode(&path) else { return false };
    if !clean { return valid_preflight(false, saved, None, false) }
    let tb = native_primary();
    if tb.is_null() { return false }
    let observed = ab_state(tb, None);
    let visible = IsWindowVisible(tb) != 0;
    if !valid_preflight(true, saved, observed, visible) || native_primary() != tb { return false }
    if !prepare { return true }
    let Some(mode) = observed else { return false };
    remember_mode(&path, mode).is_ok_and(|expected| restored(Some(expected), ab_state(tb, None), IsWindowVisible(tb) != 0))
        && native_primary() == tb
}

/// Apply and observe the saved native mode. Never delete evidence here: shutdown, watchdog and
/// retry all use the same baseline. Missing or corrupt evidence allows a best-effort native handoff
/// but never reports a complete recovery or guesses the old setting.
pub(super) unsafe fn show_taskbar(wait: bool) -> bool {
    let saved = snapshot_path().and_then(|p| read_mode(&p)).ok().flatten();
    let expected = saved.or(OLD_STATE.get());
    if native_primary().is_null() && wait {
        let _ = winrust_common::proc::start_shell_explorer();
    }
    let rounds = if wait { 40 } else { 1 };
    for attempt in 0..rounds {
        let tb = native_primary();
        if !tb.is_null() {
            let before = ab_state(tb, None);
            if let (Some(mode), Some(actual)) = (expected, before)
                && (mode ^ actual) & ABS_AUTOHIDE as usize != 0 {
                let _ = ab_state(tb, Some(mode)); // a not-yet-ready channel is retried on this same HWND
            }
            ShowWindow(tb, SW_SHOWNA);
            for other in tray().into_iter().skip(1).filter(|&h| !h.is_null() && native_owner(h)) {
                ShowWindow(other, SW_SHOWNA);
            }
            let observed = ab_state(tb, None);
            if saved.is_none() && observed.is_some() && native_primary() == tb { return false }
            if restored(saved, observed, IsWindowVisible(tb) != 0) && native_primary() == tb { return true }
        }
        if attempt + 1 < rounds { std::thread::sleep(std::time::Duration::from_millis(100)); }
    }
    false
}

/// Only the final uninstall step may consume evidence, and only after independently rechecking it.
pub(super) unsafe fn forget_restored() -> bool {
    let Ok(path) = snapshot_path() else { return false };
    let Ok(Some(expected)) = read_mode(&path) else { return false };
    let tb = native_primary();
    !tb.is_null() && restored(Some(expected), ab_state(tb, None), IsWindowVisible(tb) != 0)
        && native_primary() == tb && std::fs::remove_file(path).is_ok()
}

// explorer re-shows its taskbar on hover / restart; hide it again
pub(super) unsafe fn hide_taskbar_if_shown() {
    if CLOSING.load(Relaxed) {
        return;
    }
    if ours_to_hide().into_iter().any(|t| IsWindowVisible(t) != 0) {
        hide_taskbar();
    }
}

#[cfg(test)]
mod recovery_tests {
    use super::{read_mode, remember_mode, restored, valid_preflight};

    #[test]
    fn restore_requires_an_observed_tray_and_matching_autohide() {
        assert!(!restored(None, None, true));
        assert!(!restored(Some(1), Some(0), true));
        assert!(!restored(Some(0), Some(0), false));
        assert!(restored(Some(1), Some(1), false));
        assert!(restored(Some(2), Some(0), true)); // legacy always-on-top bit
        assert!(!restored(None, Some(1), false));
        assert!(!restored(None, Some(0), true));
    }

    #[test]
    fn clean_preflight_requires_observation_and_update_requires_evidence() {
        assert!(!valid_preflight(false, None, Some(1), false)); // legacy snapshot lost
        assert!(valid_preflight(false, Some(1), None, false)); // running custom shell
        assert!(!valid_preflight(true, None, None, false));
        assert!(valid_preflight(true, None, Some(1), false)); // genuine native auto-hide
        assert!(valid_preflight(true, None, Some(0), true));
        assert!(!valid_preflight(true, None, Some(0), false));
        assert!(!valid_preflight(true, Some(1), Some(0), true)); // stale baseline on fresh install
    }

    #[test]
    fn snapshot_failure_or_corruption_cannot_overwrite_original_mode() {
        let root = std::env::temp_dir().join(format!("winrust-topbar-mode-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let p = root.join("mode.txt");
        assert!(remember_mode(&p, 0).is_err()); // parent absent
        std::fs::create_dir(&root).unwrap();
        assert_eq!(read_mode(&p).unwrap(), None);
        assert_eq!(remember_mode(&p, 1).unwrap(), 1);
        assert_eq!(remember_mode(&p, 0).unwrap(), 1);
        std::fs::write(&p, "bad").unwrap();
        assert!(remember_mode(&p, 0).is_err());
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "bad");
        std::fs::remove_file(p).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}
