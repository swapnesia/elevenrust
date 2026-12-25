//! Standalone Windows-only probe: rustc --edition=2024 -O scripts/measure-topbar-input-watch.rs -o probe.exe
//! Uses only this thread's private message queue; never registers a hook, changes focus or starts the shell.
#[path = "../plugins/topbar/src/lang/watch.rs"]
mod watch;

use std::{ffi::c_void, ptr::null_mut, sync::mpsc, time::{Duration, Instant}};
use watch::{reconcile_timer, InputWatch};

#[repr(C)]
#[derive(Default)]
struct Message { hwnd: *mut c_void, msg: u32, wp: usize, lp: isize, time: u32, x: i32, y: i32, private: u32 }

#[link(name = "user32")]
unsafe extern "system" {
    fn SetTimer(hwnd: *mut c_void, id: usize, ms: u32, callback: *const c_void) -> usize;
    fn KillTimer(hwnd: *mut c_void, id: usize) -> i32;
    fn GetMessageW(msg: *mut Message, hwnd: *mut c_void, min: u32, max: u32) -> i32;
}

struct Timer(usize);
impl Timer {
    fn new(ms: u32) -> Self {
        let id = unsafe { SetTimer(null_mut(), 0, ms, std::ptr::null()) };
        assert_ne!(id, 0);
        Self(id)
    }
}
impl Drop for Timer {
    fn drop(&mut self) { unsafe { KillTimer(null_mut(), self.0); } }
}

fn main() {
    for (label, previous, ime, drag) in [
        ("previous idle", true, false, false), ("ordinary idle", false, false, false),
        ("IME mode", false, true, false), ("drag fallback", false, false, true),
    ] {
        // Start at a settled label, like the bar between user actions. The existing status
        // timer is present in both versions. Simulate the worker round-trip, not its CPU cost.
        let (work, receive) = mpsc::sync_channel::<()>(1);
        let worker = std::thread::spawn(move || receive.iter().count());
        let w = InputWatch { ime, drag };
        let mut fast = None;
        let armed = reconcile_timer(false, previous || w.needs_timer(), |_| {
            fast = Some(Timer::new(80)); true
        });
        let id = fast.as_ref().map(|t| t.0);
        let status = Timer::new(1000);
        let stop = Timer::new(4050);
        let start = Instant::now();
        let (mut fast_count, mut status_count, mut drag_count) = (0usize, 0usize, 0usize);
        loop {
            let mut m = Message::default();
            assert!(unsafe { GetMessageW(&mut m, null_mut(), 0x0113, 0x0113) } > 0);
            if m.wp == stop.0 { break }
            if Some(m.wp) == id {
                fast_count += 1;
                if previous || ime { let _ = work.try_send(()); }
                if drag { drag_count += 1; }
            } else if m.wp == status.0 {
                status_count += 1;
                if !previous && w.needs_query(true, false, armed) { let _ = work.try_send(()); }
            }
        }
        drop(work);
        let jobs = worker.join().unwrap();
        println!("{label}: {} ms, fast={fast_count}, status={status_count}, worker={jobs}, fallback-drag={drag_count}", start.elapsed().as_millis());
        assert!(start.elapsed() >= Duration::from_millis(3900));
        assert!(status_count > 0);
        assert_eq!(fast_count != 0, previous || w.needs_timer());
        assert_eq!(jobs != 0, previous || ime);
        assert_eq!(drag_count != 0, drag);
    }
}
