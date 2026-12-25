//! Real Windows file-sharing and process-interruption checks for the in-place updater.
use super::*;
use std::{
    os::windows::{fs::OpenOptionsExt, process::CommandExt},
    process::{Child, Command},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const CHILD: &str = "ELEVENRUST_NATIVE_TRANSACTION_CHILD";
const EXE: &str = "rs-search/rs-launcher.exe";
const BAR: &str = "topbar/topbar.exe";
const MARKER: &str = "WinRust/version.txt";
const OLD: &[u8] = b"v0.8.15\n";
const NEW: &[u8] = b"v0.8.16\n";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let serial = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("elevenrust-native-txn-{}-{serial}", std::process::id()));
        fs::create_dir(&root).unwrap();
        for sub in ["rs-search", "topbar", "WinRust", "cache"] { fs::create_dir(root.join(sub)).unwrap(); }
        fs::write(root.join(MARKER), OLD).unwrap();
        fs::write(root.join(BAR), b"original taskbar").unwrap();
        Self(root)
    }
    fn journal(&self) -> PathBuf { self.0.join("cache").join("txn") }
    fn seed_launcher(&self) { fs::write(self.0.join(EXE), b"original launcher").unwrap(); }
    fn child(&self, exe: &Path, mode: &str) -> Worker {
        let child = Command::new(exe)
            .args([concat!(module_path!(), "::native_worker").split_once("::").unwrap().1, "--exact", "--ignored", "--nocapture"])
            .env(CHILD, mode)
            .env("ELEVENRUST_NATIVE_TRANSACTION_ROOT", &self.0)
            .creation_flags(CREATE_NO_WINDOW).spawn().unwrap();
        let mut worker = Worker(child);
        let ready = self.0.join("child-ready");
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if ready.is_file() { break }
            assert!(worker.0.try_wait().unwrap().is_none(), "fixture worker exited before readiness");
            assert!(Instant::now() < deadline, "fixture worker did not become ready");
            thread::sleep(Duration::from_millis(15));
        }
        worker
    }
}
impl Drop for Fixture {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}

struct Worker(Child);
impl Worker {
    fn stop(&mut self) {
        if self.0.try_wait().unwrap().is_none() { self.0.kill().unwrap(); }
        self.0.wait().unwrap();
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn entries() -> [(PathBuf, &'static [u8]); 3] {
    [(BAR.into(), b"updated taskbar"), (EXE.into(), b"updated launcher"), (MARKER.into(), NEW)]
}

#[test]
#[ignore = "helper process for the native transaction fixture"]
fn native_worker() {
    let Some(mode) = std::env::var_os(CHILD) else { return };
    let root = PathBuf::from(std::env::var_os("ELEVENRUST_NATIVE_TRANSACTION_ROOT").unwrap());
    assert_eq!(root.parent(), Some(std::env::temp_dir().as_path()));
    assert!(root.file_name().unwrap().to_string_lossy().starts_with("elevenrust-native-txn-"));
    let ready = || {
        durable_write(&root.join("child-ready"), b"ready\n").unwrap();
        loop { thread::park(); }
    };
    if mode == "mapped" { ready() }
    else if mode == "interrupt" {
        let entries = entries();
        let allowed = entries.each_ref().map(|(name, _)| name.clone());
        let moves = std::cell::Cell::new(0);
        let work = root.join("cache").join("txn");
        apply_with(&root, &work, &entries, &allowed, &|from, to| {
            move_file(from, to)?;
            moves.set(moves.get() + 1);
            if moves.get() == 3 { ready(); } // previous bar replaced, launcher moved away, marker untouched
            Ok(())
        }, |_, _| Ok(())).unwrap();
        panic!("never reached interrupted transition");
    } else {
        panic!("not an authorized fixture command");
    }
}

#[test]
fn windows_sharing_violation_rolls_back_whole_batch() {
    let f = Fixture::new();
    f.seed_launcher();
    let held = fs::OpenOptions::new().read(true).share_mode(1).open(f.0.join(EXE)).unwrap();
    let entries = entries();
    let allowed = entries.each_ref().map(|(name, _)| name.clone());
    let result = apply(&f.0, &f.journal(), &entries, &allowed);
    assert!(result.is_err(), "locked destination must not be treated as an installed update");
    assert_eq!(fs::read(f.0.join(BAR)).unwrap(), b"original taskbar");
    assert_eq!(fs::read(f.0.join(EXE)).unwrap(), b"original launcher");
    assert_eq!(fs::read(f.0.join(MARKER)).unwrap(), OLD);
    assert!(!f.journal().exists());
    drop(held);
    apply(&f.0, &f.journal(), &entries, &allowed).unwrap();
    assert_eq!(fs::read(f.0.join(EXE)).unwrap(), b"updated launcher");
    assert_eq!(fs::read(f.0.join(MARKER)).unwrap(), NEW);
}

#[test]
fn windows_actual_process_termination_recovers_uncommitted_batch() {
    let f = Fixture::new();
    f.seed_launcher();
    let mut child = f.child(&std::env::current_exe().unwrap(), "interrupt");
    assert_eq!(fs::read(f.0.join(BAR)).unwrap(), b"updated taskbar");
    assert!(!f.0.join(EXE).exists());
    assert_eq!(fs::read(f.0.join(MARKER)).unwrap(), OLD);
    assert!(f.journal().join(PLAN).is_file());
    child.stop(); // only the exact owned fixture process; no cleanup/unwind
    let entries = entries();
    let allowed = entries.each_ref().map(|(name, _)| name.clone());
    recover(&f.0, &f.journal(), &allowed).unwrap();
    assert_eq!(fs::read(f.0.join(BAR)).unwrap(), b"original taskbar");
    assert_eq!(fs::read(f.0.join(EXE)).unwrap(), b"original launcher");
    assert_eq!(fs::read(f.0.join(MARKER)).unwrap(), OLD);
    assert!(!f.journal().exists());
}

#[test]
fn windows_mapped_image_keeps_running_while_next_image_is_published() {
    let f = Fixture::new();
    let image = f.0.join(EXE);
    // Only a copied test harness, never an actual search/desktop binary. Windows really maps this PE.
    fs::copy(std::env::current_exe().unwrap(), &image).unwrap();
    let mut worker = f.child(&image, "mapped");
    let entries = entries(); // inert replacement bytes: we test the active image, not launch new bytes
    let allowed = entries.each_ref().map(|(name, _)| name.clone());
    apply(&f.0, &f.journal(), &entries, &allowed).unwrap();
    assert_eq!(fs::read(&image).unwrap(), b"updated launcher");
    assert_eq!(fs::read(f.0.join(MARKER)).unwrap(), NEW);
    assert!(worker.0.try_wait().unwrap().is_none(), "updater must not stop an existing process");
    let deferred = recover_deferred(&f.0, &f.journal(), &allowed).unwrap();
    assert_eq!(f.journal().join(FINISHED).is_file(), deferred);
    eprintln!("old loaded image cleanup deferred: {deferred}");
    worker.stop();
    assert!(!recover_deferred(&f.0, &f.journal(), &allowed).unwrap());
    assert!(!f.journal().exists());
}
