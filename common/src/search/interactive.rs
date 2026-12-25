//! Cancel the actual local named-pipe operation, not merely the reply to an old GUI query.
use std::{
    fs::File,
    io,
    os::windows::io::AsRawHandle,
    ptr::null_mut,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{ERROR_IO_PENDING, HANDLE, WAIT_TIMEOUT},
    Storage::FileSystem::{FILE_FLAG_OVERLAPPED, ReadFile, WriteFile},
    System::IO::{CancelIoEx, GetOverlappedResult, GetOverlappedResultEx, OVERLAPPED},
};

// An explicit content-list reply can be large. Time out *inactivity*, not a progressing transfer.
const STALL: Duration = Duration::from_secs(2);

pub fn ask(d: char, q: &str, alive: impl Fn() -> bool) -> Option<io::Result<String>> {
    let pipe = match super::open_pipe(d, FILE_FLAG_OVERLAPPED, &alive)? {
        Ok(pipe) => pipe,
        Err(e) => return Some(Err(e)),
    };
    Some(exchange(&pipe, q, alive, STALL))
}

struct Pending<'a> {
    handle: HANDLE,
    op: &'a mut OVERLAPPED,
    active: bool,
}

impl Drop for Pending<'_> {
    fn drop(&mut self) {
        if self.active {
            // CancelIoEx submits a cancellation; it is NOT permission to free the operation's buffers.
            // Even cancellation racing normal completion must be reaped before its stack frame returns.
            let mut count = 0;
            unsafe {
                CancelIoEx(self.handle, self.op);
                GetOverlappedResult(self.handle, self.op, &mut count, 1);
            }
        }
    }
}

fn transfer(h: HANDLE, alive: &impl Fn() -> bool, stall: Duration, start: impl FnOnce(*mut OVERLAPPED) -> i32) -> io::Result<usize> {
    if !alive() { return Err(io::ErrorKind::Interrupted.into()); }
    let mut op = OVERLAPPED::default();
    // One operation on a private pipe handle at a time; its signaled state is unambiguous.
    let mut pending = Pending { handle: h, op: &mut op, active: false };
    if start(pending.op) == 0 {
        let e = io::Error::last_os_error();
        if e.raw_os_error() != Some(ERROR_IO_PENDING as i32) { return Err(e) }
    }
    pending.active = true;
    let since = Instant::now();
    let mut n = 0;
    loop {
        // Immediate success wakes immediately; 20ms is the interval for checking query cancellation.
        let ok = unsafe { GetOverlappedResultEx(h, pending.op, &mut n, 20, 0) };
        if ok != 0 {
            pending.active = false;
            return Ok(n as usize);
        }
        let e = io::Error::last_os_error();
        if e.raw_os_error() != Some(WAIT_TIMEOUT as i32) { return Err(e) }
        if !alive() { return Err(io::ErrorKind::Interrupted.into()) }
        if since.elapsed() >= stall { return Err(io::ErrorKind::TimedOut.into()) }
    }
}

fn exchange(pipe: &File, q: &str, alive: impl Fn() -> bool, stall: Duration) -> io::Result<String> {
    let h = pipe.as_raw_handle();
    let len = u32::try_from(q.len()).map_err(|_| io::ErrorKind::InvalidInput)?;
    let wrote = transfer(h, &alive, stall, |op| unsafe { WriteFile(h, q.as_ptr(), len, null_mut(), op) })?;
    if wrote != q.len() { return Err(io::ErrorKind::WriteZero.into()) }
    let (mut out, mut chunk) = (Vec::new(), [0u8; 1 << 16]);
    loop {
        match transfer(h, &alive, stall, |op| unsafe { ReadFile(h, chunk.as_mut_ptr(), chunk.len() as u32, null_mut(), op) }) {
            Ok(0) => break,
            Ok(n) => out.extend_from_slice(&chunk[..n]),
            Err(e) if matches!(e.raw_os_error(), Some(109 | 233)) => break,
            Err(e) => return Err(e),
        }
    }
    Ok(super::paths_only(&String::from_utf8_lossy(&out)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs::OpenOptions, io::{Read, Write}, os::windows::{fs::OpenOptionsExt, io::FromRawHandle},
        ptr::null, sync::{Arc, atomic::{AtomicBool, AtomicU64, Ordering::SeqCst}, mpsc}, thread,
    };
    use windows_sys::Win32::{
        Foundation::{ERROR_PIPE_CONNECTED, GetLastError, INVALID_HANDLE_VALUE},
        Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, FlushFileBuffers, PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION},
        System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS},
    };

    // Never binds a production name or sends test queries to a real service.
    fn fixture(reply: bool) -> (File, mpsc::Receiver<()>, mpsc::Sender<()>, thread::JoinHandle<()>) {
        static ID: AtomicU64 = AtomicU64::new(0);
        let name = format!(r"\\.\pipe\elevenrust-test-{}-{}", std::process::id(), ID.fetch_add(1, SeqCst));
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let (ready, opened) = mpsc::channel();
        let (enter, reading) = mpsc::channel();
        let (release, stop) = mpsc::channel();
        let server = thread::spawn(move || {
            let pipe = unsafe { CreateNamedPipeW(wide.as_ptr(), PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_REJECT_REMOTE_CLIENTS, 1, 8192, 8192, 0, null()) };
            assert_ne!(pipe, INVALID_HANDLE_VALUE, "{}", io::Error::last_os_error());
            let mut file = unsafe { File::from_raw_handle(pipe) };
            ready.send(()).unwrap();
            assert!(unsafe { ConnectNamedPipe(pipe, null_mut()) != 0 || GetLastError() == ERROR_PIPE_CONNECTED });
            let mut buf = [0; 128];
            let n = file.read(&mut buf).unwrap();
            assert_eq!(&buf[..n], b"query");
            enter.send(()).unwrap();
            if reply {
                file.write_all(b"C:\\fixture\\ok.txt\n\x01not-a-path\n").unwrap();
                assert_ne!(unsafe { FlushFileBuffers(pipe) }, 0);
            } else {
                let _ = stop.recv_timeout(Duration::from_secs(8));
            }
        });
        opened.recv_timeout(Duration::from_secs(3)).unwrap();
        let client = OpenOptions::new().read(true).write(true).custom_flags(FILE_FLAG_OVERLAPPED)
            .security_qos_flags(SECURITY_IDENTIFICATION).open(name).unwrap();
        (client, reading, release, server)
    }

    #[test]
    fn a_stalled_request_cancels_and_the_same_worker_can_serve_the_next_query() {
        let (client, entered, release, server) = fixture(false);
        let (next_client, _seen, _release_next, next_server) = fixture(true);
        let alive = Arc::new(AtomicBool::new(true));
        let worker_alive = alive.clone();
        let (send, recv) = mpsc::channel();
        let worker = thread::spawn(move || {
            let first = exchange(&client, "query", || worker_alive.load(SeqCst), Duration::from_secs(30));
            let next = exchange(&next_client, "query", || true, STALL);
            send.send((first.unwrap_err().kind(), next.unwrap())).unwrap();
        });
        entered.recv_timeout(Duration::from_secs(3)).unwrap();
        let started = Instant::now();
        alive.store(false, SeqCst);
        let got = recv.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(got, (io::ErrorKind::Interrupted, "C:\\fixture\\ok.txt\n".into()));
        eprintln!("Blocked native read cancelled and next request completed in {:?}", started.elapsed());
        release.send(()).unwrap();
        worker.join().unwrap();
        server.join().unwrap();
        next_server.join().unwrap();
    }

    #[test]
    fn stalled_current_request_fails_after_inactivity_without_waiting_for_disconnect() {
        let (client, _entered, release, server) = fixture(false);
        let since = Instant::now();
        assert_eq!(exchange(&client, "query", || true, Duration::from_millis(65)).unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert!(since.elapsed() < Duration::from_secs(2));
        release.send(()).unwrap();
        server.join().unwrap();
    }
}
