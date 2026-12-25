//! One file-system reader per window; one replaceable job and one replaceable reply.
use std::sync::{Arc, Condvar, Mutex, atomic::{AtomicUsize, Ordering}};

struct Slots<J, R> {
    next: Option<(usize, J)>,
    ready: Option<(usize, R)>,
    closed: bool,
}
struct Shared<J, R> {
    slots: Mutex<Slots<J, R>>,
    wake: Condvar,
    current: AtomicUsize,
}
pub(super) struct Queue<J, R>(Arc<Shared<J, R>>);

impl<J: Send + 'static, R: Send + 'static> Queue<J, R> {
    pub(super) fn new(
        read: impl Fn(J, &dyn Fn() -> bool) -> R + Send + 'static,
        notify: impl Fn(usize) + Send + 'static,
    ) -> std::io::Result<Self> {
        let q = Self(Arc::new(Shared { slots: Mutex::new(Slots { next: None, ready: None, closed: false }), wake: Condvar::new(), current: AtomicUsize::new(0) }));
        let shared = q.0.clone();
        std::thread::Builder::new().name("folder-list".into()).spawn(move || loop {
            let (id, job) = {
                let mut slot = shared.slots.lock().unwrap();
                while slot.next.is_none() && !slot.closed { slot = shared.wake.wait(slot).unwrap(); }
                if slot.closed { return; }
                slot.next.take().unwrap()
            };
            let cancelled = || shared.current.load(Ordering::Relaxed) != id;
            let reply = read(job, &cancelled);
            let mut slot = shared.slots.lock().unwrap();
            if slot.closed || cancelled() { continue; }
            slot.ready = Some((id, reply));
            // The production wake is PostMessage (never SendMessage). Serialize it with close so
            // the worker cannot post to a recycled HWND after the UI thread tears the queue down.
            notify(id);
        })?;
        Ok(q)
    }

    pub(super) fn submit(&self, job: J) -> usize {
        let mut slot = self.0.slots.lock().unwrap();
        let id = self.0.current.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        slot.ready = None;
        slot.next = Some((id, job));
        drop(slot);
        self.0.wake.notify_one();
        id
    }

    pub(super) fn cancel(&self) {
        let mut slot = self.0.slots.lock().unwrap();
        self.0.current.fetch_add(1, Ordering::Relaxed);
        slot.next = None;
        slot.ready = None;
    }

    pub(super) fn take(&self, id: usize) -> Option<R> {
        let mut slot = self.0.slots.lock().unwrap();
        if slot.ready.as_ref()?.0 != id { return None; }
        slot.ready.take().map(|(_, reply)| reply)
    }
}
impl<J, R> Drop for Queue<J, R> {
    fn drop(&mut self) {
        let mut slot = self.0.slots.lock().unwrap();
        self.0.current.fetch_add(1, Ordering::Relaxed);
        slot.closed = true;
        slot.next = None;
        slot.ready = None;
        drop(slot);
        self.0.wake.notify_one();
        // Never join here: a Windows directory read may still be waiting on a device.
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;
    #[test]
    fn superseded_work_never_notifies_and_latest_navigation_wins() {
        let (entered, running) = mpsc::channel();
        let (allow, resume) = mpsc::channel();
        let (ready, messages) = mpsc::channel();
        let q = Queue::new(move |job, cancelled| {
            if job == "A" {
                entered.send(()).unwrap();
                resume.recv_timeout(Duration::from_secs(5)).unwrap();
                assert!(cancelled());
            }
            job
        }, move |id| { let _ = ready.send(id); }).unwrap();
        let a = q.submit("A");
        running.recv_timeout(Duration::from_secs(5)).unwrap();
        q.submit("B");
        let c = q.submit("C");
        allow.send(()).unwrap();
        assert_eq!(messages.recv_timeout(Duration::from_secs(5)).unwrap(), c);
        assert_eq!(q.take(a), None);
        assert_eq!(q.take(c), Some("C"));
        assert_eq!(q.take(c), None);
    }
    #[test]
    fn cancelled_or_closed_scan_cannot_deliver() {
        for close in [false, true] {
            let (entered, running) = mpsc::channel();
            let (allow, resume) = mpsc::channel();
            let (ready, messages) = mpsc::channel();
            let q = Queue::new(move |(), _| { entered.send(()).unwrap(); resume.recv().unwrap(); }, move |id| { let _ = ready.send(id); }).unwrap();
            q.submit(());
            running.recv_timeout(Duration::from_secs(5)).unwrap();
            if close { drop(q); } else { q.cancel(); drop(q); }
            allow.send(()).unwrap();
            assert_eq!(messages.recv_timeout(Duration::from_secs(5)), Err(mpsc::RecvTimeoutError::Disconnected));
        }
    }
}
