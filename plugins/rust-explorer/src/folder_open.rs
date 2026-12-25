//! Opening a fixed-disk folder admits its handle first, then populates it without blocking the window.
use super::*;
use std::time::SystemTime;

pub(super) const READY: u32 = WM_APP + 47;
type Order = (usize, bool, bool);
struct Read { dir: PathBuf, entries: fs::ReadDir, hide: bool, order: Order, seen: Option<SystemTime> }
struct Listing { dir: PathBuf, rows: Vec<Row>, order: Order, seen: Option<SystemTime> }
struct Pending { id: usize, preparing: bool, pick: Option<String> }
thread_local! {
    static READER: RefCell<Option<folder_queue::Queue<Read, Option<Listing>>>> = const { RefCell::new(None) };
    static PENDING: RefCell<Option<Pending>> = const { RefCell::new(None) };
}

fn read(job: Read, cancelled: &dyn Fn() -> bool) -> Option<Listing> {
    let mut rows = Vec::new();
    if !read_fs_entries(job.entries, false, job.hide, &mut rows, cancelled) || cancelled() { return None; }
    fill_known_sizes(&job.dir, &mut rows);
    let (col, asc, grouped) = job.order;
    sort_rows(&mut rows, col, asc, grouped);
    Some(Listing { dir: job.dir, rows, order: job.order, seen: job.seen })
}

pub(super) fn pending() -> bool { PENDING.with_borrow(|p| p.is_some()) }

pub(super) fn poll(h: HWND) -> bool {
    // A saturated Win32 message queue can refuse PostMessage. Reuse the window's existing refresh
    // timer to collect any completed read rather than leaving the location permanently empty.
    let id = PENDING.with_borrow(|p| p.as_ref().map(|p| p.id));
    if let Some(id) = id { finish(h, id); true } else { false }
}

pub(super) fn cancel() {
    PENDING.with_borrow_mut(|p| *p = None);
    READER.with_borrow(|r| { if let Some(q) = r { q.cancel(); } });
}

pub(super) fn close() {
    PENDING.with_borrow_mut(|p| *p = None);
    READER.with_borrow_mut(|q| *q = None);
}

pub(super) fn defer_selection(name: &str) -> bool {
    PENDING.with_borrow_mut(|p| {
        if let Some(p) = p { p.pick = Some(name.to_owned()); true } else { false }
    })
}

fn fixed_disk(dir: &Path) -> bool {
    use std::path::{Component, Prefix};
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    let mut parts = dir.components();
    let Some(Component::Prefix(prefix)) = parts.next() else { return false };
    let Prefix::Disk(letter) = prefix.kind() else { return false };
    if parts.next() != Some(Component::RootDir) { return false; }
    let root = [letter as u16, b':' as u16, b'\\' as u16, 0];
    unsafe { GetDriveTypeW(root.as_ptr()) == 3 } // leave remote, optical and removable volumes on their native path
}

pub(super) fn open(h: HWND, dir: PathBuf) {
    if desk() || dir == cur_dir() || !fixed_disk(&dir) || zipx::split_zip(&dir).is_some() {
        load(h, dir); return;
    }
    let seen = changed_at(&dir);
    let Ok(entries) = fs::read_dir(&dir) else { return }; // preserve even a previous in-flight listing
    cancel();
    clear_search_live();
    ui::set_search(None);
    let order = (SORT_COL.load(Relaxed), SORT_ASC.load(Relaxed), group_on(&dir));
    let job = Read { dir: dir.clone(), entries, hide: !SHOW_HIDDEN.load(Relaxed), order, seen };
    let id = READER.with_borrow_mut(|r| {
        if r.is_none() {
            let hw = h as usize;
            *r = folder_queue::Queue::new(read, move |id| { unsafe { PostMessageW(hw as HWND, READY, id, 0); } }).ok();
        }
        r.as_ref().map(|q| q.submit(job))
    });
    let Some(id) = id else { load(h, dir); return };
    PENDING.with_borrow_mut(|p| *p = Some(Pending { id, preparing: true, pick: None }));
    // The location, address, empty selection and command targets change together. Never show an old
    // file selection against a new path while the reader is in flight.
    load_rows(h, dir, seen, vec![], false);
    let prepared = PENDING.with_borrow_mut(|p| p.as_mut().filter(|p| p.id == id).is_some_and(|p| { p.preparing = false; true }));
    if prepared { unsafe { ui::status_dirty(h); PostMessageW(h, READY, id, 0); } } // COM may have pumped READY during setup.
}

pub(super) fn finish(h: HWND, id: usize) {
    if !PENDING.with_borrow(|p| p.as_ref().is_some_and(|p| p.id == id && !p.preparing)) { return; }
    let Some(Some(mut listing)) = READER.with_borrow(|r| r.as_ref()?.take(id)) else { return };
    let pick = PENDING.with_borrow_mut(|p| p.take().and_then(|p| p.pick));
    if cur_dir() != listing.dir || ui::searching() { return; }
    let order = (SORT_COL.load(Relaxed), SORT_ASC.load(Relaxed), group_on(&listing.dir));
    if order != listing.order { sort_rows(&mut listing.rows, order.0, order.1, order.2); }
    load_rows(h, listing.dir, listing.seen, listing.rows, true);
    if let Some(name) = pick { select_row(&name); }
    unsafe { ui::status_dirty(h) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc, time::{Duration, Instant}};

    static NEXT_FIXTURE: AtomicUsize = AtomicUsize::new(0);
    static CONTROL_STATE: std::sync::Mutex<()> = std::sync::Mutex::new(());

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let root = env::temp_dir().canonicalize().unwrap();
            // canonicalize on Windows adds the verbatim prefix; the ordinary browser path uses a DOS letter.
            let root = PathBuf::from(root.to_string_lossy().trim_start_matches(r"\\?\"));
            let stamp = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos();
            // FILETIME can repeat across threads in the same process on Windows.
            let seq = NEXT_FIXTURE.fetch_add(1, Relaxed);
            let path = root.join(format!("elevenrust-folder-test-{}-{stamp}-{seq}", std::process::id()));
            assert_eq!(path.parent(), Some(root.as_path()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) { fs::remove_dir_all(&self.0).unwrap(); }
    }

    #[test]
    fn selection_can_arrive_before_rows_and_invalid_navigation_preserves_pending_folder() {
        let fixture = Fixture::new();
        ST.with_borrow_mut(|s| s.dir = fixture.0.clone());
        PENDING.with_borrow_mut(|p| *p = Some(Pending { id: 123, preparing: false, pick: None }));
        select_row("picked.txt"); // the actual shell /select handler
        assert!(fixed_disk(&fixture.0));
        open(ptr::null_mut(), fixture.0.join("missing")); // no window calls for an unreadable target
        assert_eq!(cur_dir(), fixture.0);
        assert_eq!(PENDING.with_borrow(|p| p.as_ref().unwrap().pick.clone()).as_deref(), Some("picked.txt"));
        cancel();
        assert!(!defer_selection("stale.txt"));
        assert!(!fixed_disk(Path::new(r"\\server\share")));
        assert!(!fixed_disk(Path::new("C:relative")));
    }

    // No live shell window, install, or global settings changes. The ping is a thread message only:
    // it measures how long the directory-read/sort stage keeps the calling UI thread from its queue.
    fn fixture_measure(count: usize, repeats: usize) {
        let _serial = CONTROL_STATE.lock().unwrap(); // shared sort settings are process-wide
        let dir = Fixture::new();
        for i in (0..count).rev() {
            let p = dir.0.join(format!("sample-{i}.txt"));
            if i % 29 == 0 { fs::create_dir(p).unwrap() } else { fs::write(p, (i as u64).to_le_bytes()).unwrap() }
        }
        let (notify, replies) = mpsc::channel();
        let q = folder_queue::Queue::new(read, move |id| { let _ = notify.send(id); }).unwrap();
        const PING: u32 = WM_APP + 203;
        let mut msg: MSG = unsafe { std::mem::zeroed() };
        let tid = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
        unsafe { PeekMessageW(&mut msg, ptr::null_mut(), PING, PING, PM_NOREMOVE) }; // create just this thread queue
        let post = || assert_ne!(unsafe { PostThreadMessageW(tid, PING, 1, 0) }, 0);
        let mut ping = || assert_ne!(unsafe { PeekMessageW(&mut msg, ptr::null_mut(), PING, PING, PM_REMOVE) }, 0);
        let (mut old, mut new, mut done) = (Vec::new(), Vec::new(), Vec::new());
        for pass in 0..=repeats {
            post();
            let t = Instant::now();
            let _ = changed_at(&dir.0);
            let before = rows_of(&dir.0).unwrap();
            ping();
            let previous = t.elapsed().as_micros();
            post();
            let t = Instant::now();
            let seen = changed_at(&dir.0);
            let job = Read { entries: fs::read_dir(&dir.0).unwrap(), dir: dir.0.clone(), hide: !SHOW_HIDDEN.load(Relaxed), order: (SORT_COL.load(Relaxed), SORT_ASC.load(Relaxed), false), seen };
            let id = q.submit(job);
            ping();
            let dispatch = t.elapsed().as_micros();
            assert_eq!(replies.recv_timeout(Duration::from_secs(30)).unwrap(), id);
            let after = q.take(id).unwrap().unwrap().rows;
            let total = t.elapsed().as_micros();
            assert_eq!(after.len(), count);
            assert!(!super::super::listing::rows_differ(&before.iter().collect::<Vec<_>>(), &after));
            if pass > 0 { old.push(previous); new.push(dispatch); done.push(total); }
        }
        old.sort(); new.sort(); done.sort();
        let mid = repeats / 2;
        println!("entries={count} repeats={repeats}: medians (us) UI sync={} dispatch={} async complete={}", old[mid], new[mid], done[mid]);
    }

    #[test]
    #[ignore = "Windows message-only common controls; no desktop shell registration"]
    fn real_controls_back_queued_select_and_close() {
        let _serial = CONTROL_STATE.lock().unwrap();
        let root = Fixture::new();
        let (a, b) = (root.0.join("A"), root.0.join("B"));
        for dir in [&a, &b] {
            fs::create_dir(dir).unwrap();
            for i in 0..32 { fs::write(dir.join(format!("item-{i}")), []).unwrap(); }
        }
        unsafe {
            let cc = INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_LISTVIEW_CLASSES };
            assert_ne!(InitCommonControlsEx(&cc), 0);
            let instance = GetModuleHandleW(ptr::null());
            let win = |class: &str, parent: HWND, style| {
                let h = CreateWindowExW(0, w(class).as_ptr(), ptr::null(), style, 0, 0, 400, 200, parent, ptr::null_mut(), instance, ptr::null_mut());
                assert!(!h.is_null()); h
            };
            let h = win("Static", HWND_MESSAGE, 0);
            let list = win("SysListView32", h, WS_CHILD | LVS_OWNERDATA | LVS_REPORT);
            let tab = win("Static", h, WS_CHILD);
            let edit = win("Edit", tab, WS_CHILD);
            ST.with_borrow_mut(|s| { s.list = list; s.main_list = list; s.tab = tab; s.edit = edit; s.tabs = vec![Tab::new(PathBuf::new())]; });
            open(h, a.clone());
            select_row("item-10");
            let id_a = PENDING.with_borrow(|p| p.as_ref().unwrap().id);
            open(h, b.clone()); // without pumping the A result
            assert_eq!(cur_dir(), b);
            assert!(ST.with_borrow(|s| s.rows.is_empty()));
            assert!(selected().2.is_empty()); // never old files joined to the new directory
            finish(h, id_a);
            assert!(pending());
            select_row("item-12");
            let initial_order = SORT_ASC.load(Relaxed);
            on_ui(h, 30, 0); // change Name order while the previous order is on the worker
            // Typing an address before completion should not replace it or the queued selection.
            SetWindowTextW(edit, w("unsubmitted-address").as_ptr());
            let deadline = Instant::now() + Duration::from_secs(10);
            let mut msg: MSG = std::mem::zeroed();
            while pending() && Instant::now() < deadline {
                if PeekMessageW(&mut msg, h, READY, READY, PM_REMOVE) != 0 { finish(h, msg.wParam) }
                else { std::thread::yield_now(); }
            }
            assert!(!pending());
            assert_eq!(selected().2, [b.join("item-12")]);
            let expected = if initial_order { "item-31" } else { "item-0" };
            assert_eq!(ST.with_borrow(|s| s.rows[0].name.clone()), expected);
            on_ui(h, 30, 0); // restore the original order
            let mut title = [0u16; 80];
            GetWindowTextW(edit, title.as_mut_ptr(), title.len() as i32);
            assert_eq!(wstr(title.as_ptr()), "unsubmitted-address");
            nav(h, true);
            assert_eq!(cur_dir(), a);
            open(h, b.clone());
            let id_b = PENDING.with_borrow(|p| p.as_ref().unwrap().id);
            nav(h, true); // back before B's completion
            finish(h, id_b);
            assert_eq!(cur_dir(), a);
            assert_eq!(ST.with_borrow(|s| s.rows.len()), 32);
            open(h, b);
            close();
            assert!(!pending());
            assert_ne!(DestroyWindow(h), 0);
        }
    }

    #[test]
    fn worker_and_synchronous_reader_return_identical_sorted_entries() { fixture_measure(100, 1); }

    #[test]
    #[ignore = "manual Windows folder benchmark: creates & removes 10,000 temporary entries"]
    fn timed_fixture() { fixture_measure(100, 5); fixture_measure(10_000, 5); }
}
