//! Keeps the compact magnifier on the dedicated search when it needs to restart.
use super::{fly, i18n, open_launcher, BAR, Relaxed};
use std::{
    cell::RefCell,
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{GetForegroundWindow, KillTimer, SetTimer},
};

pub(super) const READY_TIMER: usize = 48;
const POLL_MS: u32 = 32;
const TIMEOUT: Duration = Duration::from_secs(2);

struct Pending {
    foreground: HWND,
    deadline: Instant,
    failed: Arc<AtomicBool>,
}

thread_local! {
    static PENDING: RefCell<Option<Pending>> = const { RefCell::new(None) };
}

fn fallback() { fly::toggle(fly::Kind::Start); }

pub(super) unsafe fn click() {
    if PENDING.with_borrow(Option::is_some) || open_launcher() { return; }

    let hwnd = BAR.load(Relaxed) as HWND;
    if hwnd.is_null() || SetTimer(hwnd, READY_TIMER, POLL_MS, None) == 0 {
        return fallback();
    }
    let failed = Arc::new(AtomicBool::new(false));
    PENDING.with_borrow_mut(|p| *p = Some(Pending {
        foreground: GetForegroundWindow(),
        deadline: Instant::now() + TIMEOUT,
        failed: failed.clone(),
    }));

    // A slow program launch (I/O, Defender, or token setup) never blocks mouse or paint.
    if std::thread::Builder::new().spawn(move || {
        let started = std::env::var_os("ProgramFiles").is_some_and(|base| {
            let exe = PathBuf::from(base).join(r"rs-search\rs-launcher.exe");
            exe.is_file() && i18n::launch::program(&exe.to_string_lossy())
        });
        if !started { failed.store(true, Relaxed); }
    }).is_err() {
        PENDING.with_borrow_mut(Option::take);
        KillTimer(hwnd, READY_TIMER);
        fallback();
    }
}

pub(super) unsafe fn tick(hwnd: HWND) {
    let Some(pending) = PENDING.with_borrow_mut(Option::take) else {
        KillTimer(hwnd, READY_TIMER);
        return;
    };
    let focused = GetForegroundWindow() == pending.foreground;
    let outcome = ready(focused, || open_launcher(), pending.failed.load(Relaxed), Instant::now() >= pending.deadline);
    if outcome == Ready::Wait {
        PENDING.with_borrow_mut(|p| *p = Some(pending));
        return;
    }
    KillTimer(hwnd, READY_TIMER);
    if outcome == Ready::Fallback { fallback(); }
}
#[derive(Debug, PartialEq, Eq)]
enum Ready { Wait, Opened, Fallback, Cancel }

fn ready(focused: bool, post: impl FnOnce() -> bool, launch_failed: bool, expired: bool) -> Ready {
    if !focused { Ready::Cancel }
    else if post() { Ready::Opened }
    else if launch_failed || expired { Ready::Fallback }
    else { Ready::Wait }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cold_start_does_not_substitute_the_start_menu_while_launcher_loads() {
        assert_eq!(ready(true, || false, false, false), Ready::Wait);
        assert_eq!(ready(true, || true, false, false), Ready::Opened);
    }

    #[test]
    fn absent_failed_or_stalled_launcher_falls_back_once() {
        assert_eq!(ready(true, || false, true, false), Ready::Fallback);
        assert_eq!(ready(true, || false, false, true), Ready::Fallback);
        assert_eq!(ready(true, || true, false, true), Ready::Opened);
    }

    #[test]
    fn changing_foreground_abandons_the_pending_click() {
        assert_eq!(ready(false, || panic!("must not steal focus"), false, false), Ready::Cancel);
        assert_eq!(ready(false, || panic!("must not steal focus"), false, true), Ready::Cancel);
    }
}
