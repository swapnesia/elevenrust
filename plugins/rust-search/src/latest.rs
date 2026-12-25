//! One running job and one replaceable pending job, per provider. No queued query history.
use std::sync::{Arc, Mutex, mpsc::{self, SyncSender}};

type Job = Box<dyn FnOnce() + Send + 'static>;

#[derive(Default)]
struct Slot { newest: u64, job: Option<Job> }

#[derive(Clone)]
pub struct Lane {
    pending: Arc<Mutex<Slot>>,
    wake: SyncSender<()>,
}

impl Lane {
    pub fn new(name: &str) -> Self {
        let pending = Arc::new(Mutex::new(Slot::default()));
        let slot = pending.clone();
        let (wake, rx) = mpsc::sync_channel(1);
        std::thread::Builder::new().name(name.into()).spawn(move || {
            while rx.recv().is_ok() {
                let job = slot.lock().unwrap().job.take();
                if let Some(job) = job {
                    // A failed provider request must not retire this entire lane.
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
                }
            }
        }).expect("start search provider");
        Self { pending, wake }
    }

    pub fn submit(&self, seq: u64, job: impl FnOnce() + Send + 'static) {
        let mut slot = self.pending.lock().unwrap();
        // An older submission may race a newly scheduled generation.
        if seq < slot.newest { return }
        slot.newest = seq;
        slot.job = Some(Box::new(job));
        drop(slot);
        // A wake that is already waiting will consume the latest job, not the older one.
        let _ = self.wake.try_send(());
    }
}

pub struct Providers {
    pub local: Lane,
    pub files: Lane,
}

impl Providers {
    pub fn new() -> Self {
        Self { local: Lane::new("search-local"), files: Lane::new("search-files") }
    }

    /// Publish usable local rows before starting IPC. Closing the card or typing new text
    /// invalidates both phases, including work that was queued before the newer query.
    pub fn search<C, P, I>(&self, seq: u64, current: C, prepare: P)
    where
        C: Fn() -> bool + Send + 'static,
        P: FnOnce() -> Option<I> + Send + 'static,
        I: FnOnce() + Send + 'static,
    {
        let files = self.files.clone();
        self.local.submit(seq, move || {
            if !current() { return }
            if let Some(indexed) = prepare() {
                if !current() { return }
                files.submit(seq, move || { if current() { indexed() } });
            }
        });
    }
}
