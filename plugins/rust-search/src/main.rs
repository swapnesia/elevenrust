// rs [-d X] <term>...   search file names on an NTFS volume (reads the MFT; needs an admin shell).
// rs [-d X] page:2 <term>...   next 100 filename matches per drive (also accepted by the service).
// rs [-d X] --serve     keep the index in memory, follow the USN journal, answer queries over a named pipe.
// `rs text:<phrase> [*.ext] [C:\folder]` searches inside files (needs the server).
// With a server running, `rs <term>` answers in milliseconds; without one it scans the volume itself.
// rs --install / --uninstall   (admin) run the server at every boot as a SYSTEM scheduled task.
use std::{
    env,
    fs::{self, File},
    io::{self, Read, Write},
    mem::{size_of, ManuallyDrop},
    os::windows::io::FromRawHandle,
    path::PathBuf,
    ptr,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
mod common;
mod reply_cache;
use common::*;
use winrust_common::content::{self, LIST};
use winrust_common::search::{Exclude, REQUEST_MAX, ask_excluding, excludes, is_launchable_ext, parse_excludes, path_tier, strip_app_ext};
use windows_sys::Win32::{
    Foundation::*,
    Security::{Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW, SECURITY_ATTRIBUTES},
    Storage::FileSystem::*,
    System::{IO::DeviceIoControl, Ioctl::*, Pipes::*},
};

/// Compact file index. A file's slot is its MFT record number (the low 48 bits of the FRN; the sequence
/// number is dropped), so lookup is a plain Vec index. Names live in one byte arena instead of one
/// String each. ~12 bytes per slot + the name bytes, about a third of a HashMap<u64, (u64, String)>.
#[derive(Clone, Copy, Default)]
#[repr(C, packed(2))] // 10 bytes, not 12: ~3 MB less per 1.6 M slots (the snapshot file keeps its 12-byte slots)
struct Ent {
    parent: u32, // parent's record number
    off: u32,    // name offset in the arena
    len: u16,    // name length in bytes; 0 = slot unused
}

const _: () = assert!(size_of::<Ent>() == 10);

#[derive(Default)]
struct Index {
    ents: Vec<Ent>,
    replies: reply_cache::ReplyCache, // tied to this volume image; never part of the snapshot
    arena: Vec<u8>,
    live: usize,
    garbage: usize, // arena bytes owned by deleted/renamed entries
}

const MAGIC: &[u8; 8] = b"RSIDX001";
const REC_MASK: u64 = (1 << 48) - 1;
const MAX_REC: usize = 1 << 28; // ignore absurd record numbers rather than allocating for them

impl Index {
    fn new() -> Self {
        Self::default()
    }

    fn len(&self) -> usize {
        self.live
    }

    fn insert(&mut self, frn: u64, parent: u64, name: &str) {
        let rec = (frn & REC_MASK) as usize;
        if rec >= MAX_REC || name.len() > u16::MAX as usize {
            return;
        }
        self.replies.clear();
        if rec >= self.ents.len() {
            // grow in fixed chunks: after shrink() a doubling Vec would double the whole index
            if rec >= self.ents.capacity() {
                self.ents.reserve_exact(rec + 1 - self.ents.len() + (1 << 16));
            }
            self.ents.resize(rec + 1, Ent::default());
        }
        let old = self.ents[rec].len as usize;
        if old > 0 {
            self.garbage += old;
        } else {
            self.live += 1;
        }
        if self.arena.capacity() - self.arena.len() < name.len() {
            self.arena.reserve_exact(1 << 20);
        }
        let off = self.arena.len() as u32;
        self.arena.extend_from_slice(name.as_bytes());
        self.ents[rec] = Ent { parent: (parent & REC_MASK) as u32, off, len: name.len() as u16 };
        // a dead name is kept until it is an eighth of the arena (was a third: ~4 MB held for nothing on a busy disk)
        if self.garbage > (2 << 20) && self.garbage * 8 > self.arena.len() {
            self.compact();
        }
    }

    fn remove(&mut self, frn: u64) {
        if let Some(e) = self.ents.get_mut((frn & REC_MASK) as usize) {
            if e.len > 0 {
                self.replies.clear();
                self.garbage += e.len as usize;
                e.len = 0;
                self.live -= 1;
            }
        }
    }

    fn name(&self, e: &Ent) -> &str {
        // SAFETY: the arena only ever receives bytes of a &str, and (off, len) always span one whole name.
        unsafe { std::str::from_utf8_unchecked(&self.arena[e.off as usize..e.off as usize + e.len as usize]) }
    }

    /// (parent record, name) of a live record.
    fn get(&self, rec: u32) -> Option<(u32, &str)> {
        self.ents.get(rec as usize).filter(|e| e.len > 0).map(|e| (e.parent, self.name(e)))
    }

    /// `f(record number, name)` over every live entry, split across all cores; results keep record order.
    fn par_filter_map<T: Send>(&self, f: impl Fn(u32, &str) -> Option<T> + Sync) -> Vec<T> {
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
        let chunk = self.ents.len().div_ceil(threads).max(1);
        std::thread::scope(|s| {
            let f = &f;
            let jobs: Vec<_> = self
                .ents
                .chunks(chunk)
                .enumerate()
                .map(|(ci, c)| {
                    s.spawn(move || {
                        let live = c.iter().enumerate().filter(|(_, e)| e.len > 0);
                        live.filter_map(|(i, e)| f((ci * chunk + i) as u32, self.name(e))).collect::<Vec<T>>()
                    })
                })
                .collect();
            jobs.into_iter().flat_map(|j| j.join().unwrap()).collect()
        })
    }

    /// Count all hits, but for an early page keep at most 2k candidates per partition.
    /// The record number is the unique final tie-breaker, so discarding worse keys is exact.
    fn par_smallest<T: Ord + Send>(&self, k: usize, f: impl Fn(u32, &str) -> Option<T> + Sync) -> (Vec<T>, usize) {
        fn trim<T: Ord>(buf: &mut Vec<T>, k: usize) {
            if buf.len() > k {
                buf.select_nth_unstable(k);
                buf.truncate(k);
            }
        }
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
        let chunk = self.ents.len().div_ceil(threads).max(1);
        std::thread::scope(|s| {
            let jobs: Vec<_> = self.ents.chunks(chunk).enumerate().map(|(ci, c)| {
                let f = &f;
                s.spawn(move || {
                    let (mut kept, mut total) = (Vec::new(), 0);
                    for (i, e) in c.iter().enumerate().filter(|(_, e)| e.len > 0) {
                        if let Some(hit) = f((ci * chunk + i) as u32, self.name(e)) {
                            total += 1;
                            kept.push(hit);
                            if kept.len() == 2 * k { trim(&mut kept, k); }
                        }
                    }
                    trim(&mut kept, k);
                    (kept, total)
                })
            }).collect();
            let (mut kept, mut total) = (Vec::new(), 0);
            for job in jobs {
                let (mut part, count) = job.join().unwrap();
                total += count;
                kept.append(&mut part);
                trim(&mut kept, k);
            }
            (kept, total)
        })
    }

    fn compact(&mut self) {
        let mut arena = Vec::with_capacity(self.arena.len() - self.garbage);
        for e in self.ents.iter_mut().filter(|e| e.len > 0) {
            let s = e.off as usize;
            let off = arena.len() as u32;
            arena.extend_from_slice(&self.arena[s..s + e.len as usize]);
            e.off = off;
        }
        self.arena = arena;
        self.garbage = 0;
    }

    /// Snapshot file: header, then the slots, then the name arena. `jid`/`usn` = the journal position the
    /// snapshot is consistent with, so a later run can replay only what changed since.
    fn write_to(&self, w: &mut impl Write, jid: u64, usn: i64) -> io::Result<()> {
        w.write_all(MAGIC)?;
        for v in [jid, usn as u64, self.ents.len() as u64, self.arena.len() as u64, self.live as u64] {
            w.write_all(&v.to_le_bytes())?;
        }
        for e in &self.ents {
            w.write_all(&e.parent.to_le_bytes())?;
            w.write_all(&e.off.to_le_bytes())?;
            w.write_all(&e.len.to_le_bytes())?;
            w.write_all(&[0, 0])?;
        }
        w.write_all(&self.arena)
    }

    #[cfg(test)]
    fn read_from(b: &[u8]) -> Option<(Index, u64, i64)> {
        Self::read_snapshot(b, b.len() as u64, |_, _| true)
    }

    /// Decode directly into the live slot table and arena. Holding the entire snapshot file
    /// as a third allocation used to almost double memory use while restoring a large index.
    fn read_snapshot(mut reader: impl Read, file_len: u64, accept: impl FnOnce(u64, i64) -> bool) -> Option<(Index, u64, i64)> {
        let mut header = [0u8; 48];
        reader.read_exact(&mut header).ok()?;
        if &header[..8] != MAGIC { return None; }
        let num = |i: usize| u64::from_le_bytes(header[8 + i * 8..16 + i * 8].try_into().unwrap());
        let (jid, usn, slots, bytes, live) = (num(0), num(1) as i64, num(2), num(3), num(4));
        if !accept(jid, usn) || slots > MAX_REC as u64 || live > slots
            || slots.checked_mul(12)?.checked_add(48)?.checked_add(bytes)? != file_len { return None; }
        let (slots, bytes) = (usize::try_from(slots).ok()?, usize::try_from(bytes).ok()?);
        let mut ents = Vec::new();
        ents.try_reserve_exact(slots).ok()?;
        let mut block = [0u8; 12 * 1024];
        while ents.len() < slots {
            let count = (slots - ents.len()).min(1024);
            let records = &mut block[..count * 12];
            reader.read_exact(records).ok()?;
            for c in records.as_chunks::<12>().0 {
                ents.push(Ent { parent: u32::from_le_bytes(c[..4].try_into().unwrap()), off: u32::from_le_bytes(c[4..8].try_into().unwrap()),
                    len: u16::from_le_bytes(c[8..10].try_into().unwrap()) });
            }
        }
        let mut arena = Vec::new();
        arena.try_reserve_exact(bytes).ok()?;
        arena.resize(bytes, 0);
        reader.read_exact(&mut arena).ok()?;
        // Reject a file that grew or shrank since its length was sampled.
        if reader.read(&mut [0u8; 1]).ok()? != 0 { return None; }
        let (mut seen, mut used) = (0usize, 0usize);
        for e in ents.iter().filter(|e| e.len > 0) {
            let off = e.off as usize;
            std::str::from_utf8(arena.get(off..off.checked_add(e.len as usize)?)?).ok()?;
            seen += 1;
            used = used.checked_add(e.len as usize)?;
        }
        (seen as u64 == live).then(|| (Index { ents, arena, live: seen, garbage: bytes.saturating_sub(used), replies: Default::default() }, jid, usn))
    }

    /// Drop the slack left by growth; call once after the initial scan.
    fn shrink(&mut self) {
        self.compact();
        self.ents.shrink_to_fit();
        self.arena.shrink_to_fit();
    }
}
const SHOW: usize = 100;

fn open_volume(drive: char) -> Result<HANDLE, String> {
    let path: Vec<u16> = format!("\\\\.\\{drive}:").encode_utf16().chain([0]).collect();
    let h = unsafe {
        CreateFileW(path.as_ptr(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, ptr::null(), OPEN_EXISTING, 0, ptr::null_mut())
    };
    if h == INVALID_HANDLE_VALUE {
        return Err(winrust_common::tf!(
            "cannot open {drive}: (error {}). Run from an elevated (admin) shell; volume must be NTFS.",
            "cannot open {drive}: (error {}). Run from an elevated (admin) shell; volume must be NTFS.",
            tw: "無法開啟 {drive}:（錯誤 {}）。請以系統管理員身分執行，並確認磁碟區使用 NTFS。",
            unsafe { GetLastError() }
        ));
    }
    Ok(h)
}

/// Calls f(frn, parent frn, reason, name) for each USN_RECORD_V2 in an ioctl reply (first 8 bytes = next cursor).
fn records(b: &[u8], mut f: impl FnMut(u64, u64, u32, String)) {
    let mut off = 8;
    while off + 60 <= b.len() {
        let r = &b[off..];
        let len = u32::from_le_bytes(r[0..4].try_into().unwrap()) as usize;
        if len == 0 || u16::from_le_bytes(r[4..6].try_into().unwrap()) != 2 {
            break; // only V2 (NTFS)
        }
        let frn = u64::from_le_bytes(r[8..16].try_into().unwrap());
        let parent = u64::from_le_bytes(r[16..24].try_into().unwrap());
        let reason = u32::from_le_bytes(r[40..44].try_into().unwrap());
        let nlen = u16::from_le_bytes(r[56..58].try_into().unwrap()) as usize;
        let noff = u16::from_le_bytes(r[58..60].try_into().unwrap()) as usize;
        let name: Vec<u16> = r[noff..noff + nlen].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        f(frn, parent, reason, String::from_utf16_lossy(&name));
        off += len;
    }
}

fn scan(h: HANDLE) -> Result<Index, String> {
    let mut idx = Index::new();
    let mut med = MFT_ENUM_DATA_V0 { StartFileReferenceNumber: 0, LowUsn: 0, HighUsn: i64::MAX };
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let mut n = 0u32;
        let ok = unsafe {
            DeviceIoControl(
                h,
                FSCTL_ENUM_USN_DATA,
                &med as *const _ as _,
                size_of::<MFT_ENUM_DATA_V0>() as u32,
                buf.as_mut_ptr() as _,
                buf.len() as u32,
                &mut n,
                ptr::null_mut(),
            )
        };
        if ok == 0 {
            let e = unsafe { GetLastError() };
            return if e == ERROR_HANDLE_EOF {
                idx.shrink();
                Ok(idx)
            } else { Err(winrust_common::tf!("FSCTL_ENUM_USN_DATA failed (error {e})", "FSCTL_ENUM_USN_DATA failed (error {e})", tw: "FSCTL_ENUM_USN_DATA 失敗（錯誤 {e}）")) };
        }
        let b = &buf[..n as usize];
        med.StartFileReferenceNumber = u64::from_le_bytes(b[..8].try_into().unwrap());
        records(b, |frn, parent, _, name| {
            idx.insert(frn, parent, &name);
        });
    }
}

fn journal(h: HANDLE) -> Result<USN_JOURNAL_DATA_V0, String> {
    let mut j: USN_JOURNAL_DATA_V0 = unsafe { std::mem::zeroed() };
    let mut n = 0u32;
    let query = |j: &mut USN_JOURNAL_DATA_V0, n: &mut u32| unsafe {
        DeviceIoControl(h, FSCTL_QUERY_USN_JOURNAL, ptr::null(), 0, j as *mut _ as _, size_of::<USN_JOURNAL_DATA_V0>() as u32, n, ptr::null_mut()) != 0
    };
    if query(&mut j, &mut n) {
        return Ok(j);
    }
    let err = unsafe { GetLastError() };
    if err != ERROR_JOURNAL_NOT_ACTIVE {
        return Err(winrust_common::tf!("USN journal not available (error {err})", "USN journal not available (error {err})", tw: "無法使用 USN 變更日誌（錯誤 {err}）"));
    }
    // A drive nobody asked for one yet (a games or data disk) has none and the search used to give up on it. Made with
    // Windows' own default size (32 MB, grown 8 MB at a time), as its indexer would; nothing else on the drive changes.
    let create = CREATE_USN_JOURNAL_DATA { MaximumSize: 32 << 20, AllocationDelta: 8 << 20 };
    let made = unsafe { DeviceIoControl(h, FSCTL_CREATE_USN_JOURNAL, &create as *const _ as _, size_of::<CREATE_USN_JOURNAL_DATA>() as u32, ptr::null_mut(), 0, &mut n, ptr::null_mut()) != 0 };
    if !made || !query(&mut j, &mut n) {
        return Err(winrust_common::tf!("USN journal not available and could not be made (error {})", "USN journal not available and could not be made (error {})", tw: "無法使用或建立 USN 變更日誌（錯誤 {}）", unsafe { GetLastError() }));
    }
    Ok(j)
}

/// The live index plus the journal position it is consistent with. Index and position change together
/// under one lock, so a snapshot taken under that lock can always be resumed from `usn`.
struct Shared {
    idx: Index,
    jid: u64,
    usn: i64,
    dirty: bool, // changed since the last snapshot
}

/// Applies journal changes to the shared index. Returns only when the journal can no longer be followed.
fn tail(drive: char, sh: &Mutex<Shared>) {
    let h = match open_volume(drive) {
        Ok(h) => h,
        Err(e) => return eprintln!("{e}"),
    };
    let mask = USN_REASON_FILE_CREATE | USN_REASON_FILE_DELETE | USN_REASON_RENAME_NEW_NAME;
    let mut buf = vec![0u8; 1 << 16];
    let (jid, mut usn) = {
        let g = sh.lock().unwrap();
        (g.jid, g.usn)
    };
    loop {
        let rd = READ_USN_JOURNAL_DATA_V0 { StartUsn: usn, ReasonMask: mask, ReturnOnlyOnClose: 0, Timeout: 1, BytesToWaitFor: 1, UsnJournalID: jid };
        let mut n = 0u32;
        let ok = unsafe {
            DeviceIoControl(h, FSCTL_READ_USN_JOURNAL, &rd as *const _ as _, size_of::<READ_USN_JOURNAL_DATA_V0>() as u32, buf.as_mut_ptr() as _, buf.len() as u32, &mut n, ptr::null_mut())
        };
        if ok == 0 {
            eprintln!("{}", winrust_common::tf!("journal read failed (error {}); rebuilding the index", "journal read failed (error {}); rebuilding the index", tw: "無法讀取變更日誌（錯誤 {}），正在重建索引", unsafe { GetLastError() }));
            unsafe { CloseHandle(h) };
            return;
        }
        let b = &buf[..n as usize];
        usn = i64::from_le_bytes(b[..8].try_into().unwrap());
        let mut g = sh.lock().unwrap();
        if b.len() > 8 {
            records(b, |frn, parent, reason, name| {
                if reason & USN_REASON_FILE_DELETE != 0 {
                    g.idx.remove(frn);
                } else {
                    g.idx.insert(frn, parent, &name);
                }
            });
            g.dirty = true;
        }
        g.usn = usn;
    }
}

fn next_backoff(cur_secs: u64, ran: Duration) -> u64 {
    if ran >= Duration::from_secs(60) { 15 } else { (cur_secs * 2).min(120) }
}

/// Keeps the index current for as long as the process lives: follow the journal, and when that is no
/// longer possible (journal wrapped past us, recreated, volume remounted) index from scratch and go on.
fn maintain(drive: char, sh: Arc<Mutex<Shared>>) {
    let mut backoff = 15u64;
    loop {
        let t0 = Instant::now();
        tail(drive, &sh);
        // The old image may still serve requests while a volume reconnects, but it no longer
        // has a reliable journal cursor. Do not cache answers until a fresh image replaces it.
        sh.lock().unwrap().idx.replies.suspend();
        backoff = next_backoff(backoff, t0.elapsed());
        thread::sleep(Duration::from_secs(backoff)); // never spin or hammer a resetting disk
        loop {
            match open_volume(drive).and_then(|h| {
                // cursor first, then scan: nothing is missed
                let r = journal(h).and_then(|j| scan(h).map(|idx| (idx, j)));
                unsafe { CloseHandle(h) };
                r
            }) {
                Ok((idx, j)) => {
                    *sh.lock().unwrap() = Shared { idx, jid: j.UsnJournalID, usn: j.NextUsn, dirty: true };
                    eprintln!("{}", winrust_common::t!("index rebuilt", "index rebuilt", tw: "已重建索引"));
                    break;
                }
                Err(e) => {
                    backoff = (backoff * 2).min(120);
                    eprintln!("{}", winrust_common::tf!("rebuild failed: {e}; retrying in {backoff}s", "rebuild failed: {e}; retrying in {backoff}s", tw: "重建失敗：{e}。將於 {backoff} 秒後重試。"));
                    thread::sleep(Duration::from_secs(backoff));
                }
            }
        }
    }
}

/// Per-drive snapshot path. Under the account's own LOCALAPPDATA: for the SYSTEM service that is its private
/// profile, so other users cannot read a listing of every file name on the disk.
fn index_path(drive: char) -> Option<PathBuf> {
    Some(PathBuf::from(env::var_os("LOCALAPPDATA")?).join("rs-search").join(format!("index-{drive}.bin")))
}

/// The saved index and the journal position to resume from, if it still fits this volume's journal.
fn load_saved(drive: char, j: &USN_JOURNAL_DATA_V0) -> Option<(Index, i64)> {
    let file = File::open(index_path(drive)?).ok()?;
    let bytes = file.metadata().ok()?.len();
    let (idx, _, usn) = Index::read_snapshot(file, bytes, |jid, usn| {
        jid == j.UsnJournalID && usn >= j.FirstUsn && usn <= j.NextUsn
    })?;
    Some((idx, usn))
}

/// Only the periodic writer calls this. Consume the dirty flag while the journal position and
/// names are consistent. A newer journal event sets it again, even if the older save succeeds.
fn save_with(sh: &Mutex<Shared>, persist: impl FnOnce(&[u8]) -> io::Result<()>) -> io::Result<()> {
    let mut bytes = Vec::new();
    {
        let mut g = sh.lock().unwrap();
        if !g.dirty {
            return Ok(());
        }
        // Reserve exactly one snapshot, transiently. A failed allocation leaves the index dirty.
        bytes.try_reserve_exact(48 + 12 * g.idx.ents.len() + g.idx.arena.len()).map_err(io::Error::other)?;
        g.idx.write_to(&mut bytes, g.jid, g.usn)?;
        g.dirty = false;
    }
    persist(&bytes).inspect_err(|_| sh.lock().unwrap().dirty = true)
}

/// Queries and journal updates can run while the filesystem writes and renames the snapshot.
fn save(drive: char, sh: &Mutex<Shared>) {
    let Some(path) = index_path(drive) else { return };
    let r = save_with(sh, |bytes| {
        let tmp = path.with_extension("tmp");
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(&tmp, bytes)?;
        fs::rename(&tmp, &path)
    });
    if let Err(e) = r {
        eprintln!("{}", winrust_common::tf!("cannot save index to {}: {e}", "cannot save index to {}: {e}", tw: "無法將索引儲存至 {}：{e}", path.display()));
    }
}

const SAVE_EVERY: Duration = Duration::from_secs(600);

fn full_path(idx: &Index, drive: char, mut rec: u32) -> String {
    let mut parts = Vec::new();
    // depth cap guards against cycles in a corrupt index
    while let Some((parent, name)) = idx.get(rec) {
        parts.push(name);
        rec = parent;
        if parts.len() > 256 {
            break;
        }
    }
    parts.reverse();
    format!("{drive}:\\{}", parts.join("\\"))
}

/// Case-insensitive `name.contains(t)` for an already-lowercase `t`. Names are scanned millions of times
/// per query, so the ASCII case (nearly all names) must not allocate.
fn contains_ci(name: &str, t: &str) -> bool {
    if name.is_ascii() {
        // Lowercasing an ASCII name cannot introduce a non-ASCII term.
        if !t.is_ascii() { return false; }
        let (h, n) = (name.as_bytes(), t.as_bytes());
        if n.is_empty() {
            return true;
        }
        if n.len() > h.len() {
            return false;
        }
        // hand-rolled: the first-byte test rejects almost every position without a call
        'at: for i in 0..=h.len() - n.len() {
            if h[i].to_ascii_lowercase() != n[0] {
                continue;
            }
            for j in 1..n.len() {
                if h[i + j].to_ascii_lowercase() != n[j] {
                    continue 'at;
                }
            }
            return true;
        }
        false
    } else {
        name.to_lowercase().contains(t)
    }
}

/// A record the user's exclusions hide: its path's names are compared on the way up to the root, no String is built.
fn excluded(idx: &Index, drive: char, mut rec: u32, rules: &[Exclude]) -> bool {
    let mut names = Vec::with_capacity(16);
    while let Some((parent, name)) = idx.get(rec) {
        names.push(name);
        rec = parent;
        if names.len() > 256 {
            break;
        }
    }
    names.reverse();
    rules.iter().any(|r| r.hides(drive, &names))
}

/// A leading `*` anchors a nonempty suffix to the end of the file name; plain terms match anywhere.
fn term_matches(name: &str, t: &str) -> bool {
    match t.strip_prefix('*').filter(|e| !e.is_empty()) {
        Some(e) if !e.is_ascii() => !name.is_ascii() && name.to_lowercase().ends_with(e),
        Some(e) => name.len() >= e.len() && name.as_bytes()[name.len() - e.len()..].eq_ignore_ascii_case(e.as_bytes()),
        None => contains_ci(name, t),
    }
}

/// Ranked paths (exact name, then name starts with first term, then the rest; shorter names first) and total hit count.
/// Paths under `rules` (the user's search-exclude.txt) are not hits at all, so they cannot fill the 100 rows.
fn query(idx: &Index, drive: char, terms: &[String], rules: &[Exclude]) -> (Vec<String>, usize) {
    query_page(idx, drive, terms, rules, 0)
}

/// Rank one fixed-size candidate block at a time. The record number breaks ties, so a stable index
/// gives disjoint pages even when the parallel scan returns the same candidates in a different order.
fn query_page(idx: &Index, drive: char, terms: &[String], rules: &[Exclude], offset: usize) -> (Vec<String>, usize) {
    let (rows, total) = ranked_page(idx, drive, terms, rules, offset);
    (rows.into_iter().map(|(_, p)| p).collect(), total)
}

fn ranked_page(idx: &Index, drive: char, terms: &[String], rules: &[Exclude], offset: usize) -> (Vec<(u32, String)>, usize) {
    let Some(first) = terms.first() else { return (Vec::new(), 0) };
    let first = winrust_common::search::rank_text(first);
    // Classify patterns once, not once per index entry. Keep the fast suffix/plain matching path.
    let (wild, plain): (Vec<_>, Vec<_>) = terms.iter().partition(|t| winrust_common::search::is_wildcard(t));
    // Launchable entries are candidates first so a name-length cut cannot drop them behind data files or folders.
    let candidate = |rec, n: &str| {
        if !plain.iter().all(|t| term_matches(n, t)) || !wild.iter().all(|t| winrust_common::search::wildcard_match(n, t)) || (!rules.is_empty() && excluded(idx, drive, rec, rules)) {
            return None;
        }
        // ASCII lowercasing cannot change byte length. Avoid an allocation for each common one-letter hit.
        let lower;
        let n = if n.is_ascii() { n } else { lower = n.to_lowercase(); &lower };
        let stem = strip_app_ext(n);
        let rank = if stem.eq_ignore_ascii_case(first) || n.eq_ignore_ascii_case(first) { 0 }
            else if n.get(..first.len()).is_some_and(|p| p.eq_ignore_ascii_case(first)) { 1 } else { 2 };
        Some((!is_launchable_ext(n) as u8, rank, stem.len(), rec))
    };
    const CAND: usize = 10 * SHOW;
    let start = offset / CAND * CAND;
    let (mut hits, total) = if start == 0 {
        idx.par_smallest(CAND, candidate)
    } else {
        // Deep pages use the original selection algorithm; do not allocate offset-sized heaps per core.
        let hits = idx.par_filter_map(candidate);
        let total = hits.len();
        (hits, total)
    };
    if offset >= total { return (Vec::new(), total); }
    if start != 0 { hits.select_nth_unstable(start); }
    let block = &mut hits[start..];
    if block.len() > CAND { block.select_nth_unstable(CAND - 1); }
    // Ties: OS component stores (WinSxS, WindowsApps) last, then shorter paths first.
    let mut paths: Vec<(u8, u8, u8, usize, String, u32)> = block.iter().take(CAND).copied()
        .map(|(_, rank, _, f)| {
            let p = full_path(idx, drive, f);
            let l = p.to_lowercase();
            let tier = path_tier(&l);
            let junk = JUNK.iter().any(|j| l.contains(j)) as u8;
            (tier, rank, junk, p.len(), p, f)
        })
        .collect();
    paths.sort_unstable();
    (paths.into_iter().skip(offset - start).take(SHOW).map(|t| (t.5, t.4)).collect(), total)
}

const JUNK: [&str; 2] = ["\\winsxs\\", "\\windowsapps\\"];

fn page_terms(terms: &[String]) -> Option<(usize, &[String])> {
    let (offset, terms) = match terms.first()?.strip_prefix("page:") {
        Some(n) => (n.parse::<usize>().ok()?.checked_sub(1)?.checked_mul(SHOW)?, &terms[1..]),
        None => (0, terms),
    };
    (!terms.is_empty()).then_some((offset, terms))
}

fn page_text(paths: impl ExactSizeIterator<Item=String>, total: usize, offset: usize) -> String {
    let remaining = total.saturating_sub(offset.saturating_add(paths.len()));
    let mut out = String::new();
    for p in paths { out.push_str(&p); out.push('\n'); }
    if remaining > 0 { out += &format!("... {remaining} more (page:{})\n", offset / SHOW + 2); }
    out
}

fn render(idx: &Index, drive: char, terms: &[String], rules: &[Exclude]) -> String {
    let Some((offset, terms)) = page_terms(terms) else { return String::new() };
    let (rows, total) = ranked_page(idx, drive, terms, rules, offset);
    page_text(rows.into_iter().map(|(_, p)| p), total, offset)
}

/// Only complete filename pages pass through here. File contents and LIST replies never enter
/// the cache. On a hit, materialize current paths from bounded record IDs, not stored path strings.
fn filename_reply(idx: &mut Index, drive: char, client: u32, request: &str) -> String {
    if let Some(page) = idx.replies.get(client, drive, request) {
        return page_text(page.ids.iter().map(|&id| full_path(idx, drive, id)), page.total, page.offset);
    }
    let (q, rest) = request.split_once('\n').unwrap_or((request, ""));
    let terms = split_terms(q);
    let Some((offset, terms)) = page_terms(&terms) else { return String::new() };
    let rules: Vec<_> = parse_excludes(rest).into_iter().filter(|r| r.drive.is_none_or(|d| d == drive)).collect();
    let (rows, total) = ranked_page(idx, drive, terms, &rules, offset);
    idx.replies.remember(client, drive, request, rows.iter().map(|(id, _)| *id), total, offset);
    page_text(rows.into_iter().map(|(_, p)| p), total, offset)
}

/// The reply to a content search's request `\u{2}folder\u{2}ext,ext`: every file under the folder with one of those
/// extensions. Names only: the client reads them with its own rights.
fn list_files(idx: &Index, drive: char, request: &str, rules: &[Exclude]) -> String {
    let (folder, exts) = request.split_once(LIST).unwrap_or((request, ""));
    let folder = format!("{}\\", folder.trim_end_matches('\\').to_lowercase());
    let exts: Vec<&str> = exts.split(',').collect();
    let paths = idx.par_filter_map(|rec, n| {
        let (_, ext) = n.rsplit_once('.')?;
        if !exts.iter().any(|e| ext.eq_ignore_ascii_case(e)) || excluded(idx, drive, rec, rules) {
            return None;
        }
        let p = full_path(idx, drive, rec);
        p.to_lowercase().starts_with(&folder).then_some(p)
    });
    format!("{LIST}ok\n{}", paths.join("\n"))
}

/// Pipe security: only SYSTEM, Administrators and `allow` (a user SID) get access. None = Windows' default for a pipe
/// (full control for SYSTEM, Administrators and the owner; others may read but cannot send a query).
fn pipe_security(allow: Option<&str>) -> Result<Option<SECURITY_ATTRIBUTES>, String> {
    let Some(sid) = allow else { return Ok(None) };
    let sddl: Vec<u16> = format!("D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;{sid})").encode_utf16().chain([0]).collect();
    let mut sd = ptr::null_mut();
    let ok = unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), 1, &mut sd, ptr::null_mut()) };
    if ok == 0 {
        return Err(winrust_common::tf!("bad --allow SID (error {})", "bad --allow SID (error {})", tw: "--allow 指定的 SID 無效（錯誤 {}）", unsafe { GetLastError() }));
    }
    // sd is intentionally never freed: it lives as long as the pipe, i.e. the process
    Ok(Some(SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd, bInheritHandle: 0 }))
}

fn serve(drive: char, allow: Option<String>) -> Result<(), String> {
    let sa = pipe_security(allow.as_deref())?;
    let h = open_volume(drive)?;
    let j = journal(h)?; // read the cursor BEFORE scanning so no change is missed
    let t = Instant::now();
    // A saved snapshot is only a head start: the journal replays everything that changed since it was written.
    let (idx, usn, how) = match load_saved(drive, &j) {
        Some((idx, usn)) => (idx, usn, "loaded"),
        None => (scan(h)?, j.NextUsn, "scanned"),
    };
    unsafe { CloseHandle(h) };
    eprintln!("{how} {} entries in {:?}, serving {}", idx.len(), t.elapsed(), pipe_name(drive));
    let idx = Arc::new(Mutex::new(Shared { idx, jid: j.UsnJournalID, usn, dirty: how == "scanned" }));

    let sh = idx.clone();
    thread::spawn(move || maintain(drive, sh));
    let sh = idx.clone();
    thread::spawn(move || loop {
        save(drive, &sh);
        thread::sleep(SAVE_EVERY);
    });

    let name: Vec<u16> = pipe_name(drive).encode_utf16().chain([0]).collect();
    // the index names every file on the drive, other users' too: it is answered on this PC only, never over the network
    // All instances are made at once and never closed: with the maximum reached, nobody who may write to the pipe (which
    // includes making instances) can add one of their own. Several, so a client that connects and says nothing holds up only one.
    const INSTANCES: u32 = 8;
    let mut pipes = Vec::new();
    for i in 0..INSTANCES {
        let first = if i == 0 { FILE_FLAG_FIRST_PIPE_INSTANCE } else { 0 };
        let pipe = unsafe {
            CreateNamedPipeW(name.as_ptr(), PIPE_ACCESS_DUPLEX | first, PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, INSTANCES, 1 << 16, 1 << 16, 0, sa.as_ref().map_or(ptr::null(), |s| s as *const _))
        };
        if pipe == INVALID_HANDLE_VALUE {
            return Err(winrust_common::tf!("cannot create pipe (error {}); is a server already running?", "cannot create pipe (error {}); is a server already running?", tw: "無法建立管道（錯誤 {}）。服務可能已在執行。", unsafe { GetLastError() }));
        }
        pipes.push(pipe as usize);
    }
    let own = pipes.pop().unwrap_or_default();
    for pipe in pipes {
        let idx = idx.clone();
        thread::spawn(move || answer(pipe as HANDLE, drive, &idx));
    }
    answer(own as HANDLE, drive, &idx)
}

fn service_reply(pipe: HANDLE, drive: char, idx: &Mutex<Shared>, request: &str) -> Option<String> {
    let (q, rest) = request.split_once('\n').unwrap_or((request, ""));
    if q.trim().is_empty() { return None; }
    if let Some(list) = q.strip_prefix(LIST) {
        let rules: Vec<_> = parse_excludes(rest).into_iter().filter(|r| r.drive.is_none_or(|d| d == drive)).collect();
        return Some(list_files(&idx.lock().unwrap().idx, drive, list, &rules));
    }
    let mut client = 0;
    // This is a reuse partition, not authentication. The existing local pipe DACL authorizes
    // every request before we get here. If Windows cannot identify the client, skip caching.
    if unsafe { GetNamedPipeClientProcessId(pipe, &mut client) } == 0 { client = 0; }
    Some(filename_reply(&mut idx.lock().unwrap().idx, drive, client, request))
}

/// One pipe instance: a client at a time, for ever.
fn answer(pipe: HANDLE, drive: char, idx: &Mutex<Shared>) -> ! {
    loop {
        let ok = unsafe { ConnectNamedPipe(pipe, ptr::null_mut()) };
        if ok != 0 || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED {
            // ManuallyDrop: the pipe handle is reused for the next client, so File must not close it
            let mut f = ManuallyDrop::new(unsafe { File::from_raw_handle(pipe as _) });
            let mut buf = [0u8; REQUEST_MAX];
            if let Ok(n) = f.read(&mut buf) {
                // the typed text, then the client's exclusions, one per line (common/src/search.rs, request)
                let req = String::from_utf8_lossy(&buf[..n]);
                if let Some(out) = service_reply(pipe, drive, idx, &req) {
                    let _ = f.write_all(out.as_bytes());
                    let _ = f.sync_all(); // FlushFileBuffers: wait until the client has read the reply
                }
            }
        }
        unsafe { DisconnectNamedPipe(pipe) };
    }
}

/// rs --bench <term>: scan once, then time the query 5 times (separates query cost from pipe/process overhead).
fn bench(drive: char, args: &[String]) -> Result<(), String> {
    let terms = split_terms(&args.join(" "));
    if terms.is_empty() {
        return Err(winrust_common::t!("usage: rs --bench <term>", "usage: rs --bench <term>", tw: "用法：rs --bench <關鍵字>").into());
    }
    let idx = scan(open_volume(drive)?)?;
    for _ in 0..5 {
        let t = Instant::now();
        let (_, total) = query(&idx, drive, &terms, &[]);
        println!("{}", winrust_common::tf!("query {:?} -> {total} hits in {:?}", "query {:?} -> {total} hits in {:?}", tw: "查詢 {:?}，找到 {total} 筆結果，耗時 {:?}", terms, t.elapsed()));
    }
    Ok(())
}

const TASK: &str = "rs-search";

fn ps(script: &str) -> Result<String, String> {
    let o = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .output()
        .map_err(|e| winrust_common::tf!("cannot run powershell: {e}", "cannot run powershell: {e}", tw: "無法執行 PowerShell：{e}"))?;
    if o.status.success() {
        Ok(String::from_utf8_lossy(&o.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&o.stderr).into_owned())
    }
}

fn install_dir() -> std::path::PathBuf {
    PathBuf::from(winrust_common::launch::program_files_dir()).join("rs-search")
}

/// Registers and starts one boot task per drive. A drive whose task was disabled (Task Scheduler, `Disable-ScheduledTask`)
/// stays disabled and is not started: reinstalling or updating must not bring back a drive the user turned off.
fn task_script(drives: &[char], exe: &str, sid: &str) -> String {
    let list = drives.iter().map(|d| format!("'{d}'")).collect::<Vec<_>>().join(",");
    format!(
        "$off = @(Get-ScheduledTask -TaskName '{TASK}-*' -ErrorAction SilentlyContinue | Where-Object State -eq 'Disabled' | ForEach-Object TaskName); \
         Unregister-ScheduledTask -TaskName {TASK} -Confirm:$false -ErrorAction SilentlyContinue; \
         $t = New-ScheduledTaskTrigger -AtStartup; \
         $s = New-ScheduledTaskSettingsSet -ExecutionTimeLimit ([TimeSpan]::Zero) -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -Priority 4 -RestartCount 3 -RestartInterval (New-TimeSpan -Minutes 1); \
         foreach ($d in {list}) {{ \
           $n = \"{TASK}-$d\"; \
           $a = New-ScheduledTaskAction -Execute '{exe}' -Argument \"-d $d --serve --allow {sid}\"; \
           Register-ScheduledTask -TaskName $n -Action $a -Trigger $t -Settings $s -User SYSTEM -RunLevel Highest -Force | Out-Null; \
           if ($off -contains $n) {{ Disable-ScheduledTask -TaskName $n | Out-Null; \"off $d\" }} else {{ Start-ScheduledTask -TaskName $n }} \
         }}"
    )
}

/// Runs `rs --serve` for every fixed NTFS drive at boot, as SYSTEM, from Program Files (admin-only writable:
/// a SYSTEM task must never run a binary from a user-writable folder). The installing user gets the pipes.
fn install() -> Result<(), String> {
    // the installer passes the signed-in user's SID when UAC was answered with another administrator
    let (sid, who) = match env::var(winrust_common::reg::SID_ENV).ok().filter(|s| winrust_common::reg::valid_sid(s)) {
        Some(sid) => (sid, String::new()),
        None => {
            let who = ps("whoami /user /fo csv /nh")?;
            (who.trim().rsplit('"').nth(1).unwrap_or("").to_string(), who) // "DOM\user","S-1-5-..."
        }
    };
    if !winrust_common::reg::valid_sid(&sid) {
        return Err(winrust_common::tf!("cannot determine your SID from: {who}", "cannot determine your SID from: {who}", tw: "無法從以下內容判斷你的 SID：{who}"));
    }
    let drives = fixed_ntfs_drives();
    if drives.is_empty() {
        return Err(winrust_common::t!("no fixed NTFS drives found", "no fixed NTFS drives found", tw: "找不到使用 NTFS 的固定式磁碟機").into());
    }
    let _ = ps(&format!("Get-ScheduledTask -TaskName '{TASK}*' -ErrorAction SilentlyContinue | Stop-ScheduledTask; Start-Sleep 1"));
    let dir = install_dir();
    let dst = dir.join("rs.exe");
    let me = env::current_exe().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| winrust_common::tf!("{}: {e} (run as admin)", "{}: {e} (run as admin)", tw: "{}：{e}（請以系統管理員身分執行）", dir.display()))?;
    if me.canonicalize().ok() != dst.canonicalize().ok() {
        std::fs::copy(&me, &dst).map_err(|e| winrust_common::tf!("copy to {}: {e}", "copy to {}: {e}", tw: "無法複製到 {}：{e}", dst.display()))?;
    }
    let off: Vec<String> = ps(&task_script(&drives, &dst.display().to_string(), &sid))?.lines().filter_map(|l| l.trim().strip_prefix("off ")).map(|d| format!("{d}:")).collect();
    let names: Vec<String> = drives.iter().map(|d| format!("{d}:")).filter(|d| !off.contains(d)).collect();
    println!("{}", winrust_common::tf!("installed to {} for {} and started; runs at every boot. Query with: rs <term>", "installed to {} for {} and started; runs at every boot. Query with: rs <term>", tw: "已安裝至 {}，並啟動 {} 的搜尋服務。服務會在每次開機時啟動。查詢方式：rs <關鍵字>", dst.display(), names.join(" ")));
    if !off.is_empty() {
        println!("{}", winrust_common::tf!("kept disabled: {}", "kept disabled: {}", tw: "維持停用：{}", off.join(" ")));
    }
    Ok(())
}

fn uninstall() -> Result<(), String> {
    ps(&format!("Get-ScheduledTask -TaskName '{TASK}*' -ErrorAction SilentlyContinue | ForEach-Object {{ Stop-ScheduledTask -InputObject $_; Unregister-ScheduledTask -InputObject $_ -Confirm:$false }}; Start-Sleep 1"))?;
    let cache = PathBuf::from(winrust_common::launch::system32_dir()).join(r"config\systemprofile\AppData\Local\rs-search");
    winrust_common::install::search_cleanup::uninstall_files(&install_dir(), &cache)?;
    println!("{}", winrust_common::t!("uninstalled", "uninstalled", tw: "已解除安裝"));
    Ok(())
}

fn split_terms(s: &str) -> Vec<String> {
    s.split_whitespace().map(|t| t.to_lowercase()).collect()
}

/// The boot task has no console, so stderr would go nowhere: when run from Program Files, send it to serve-<drive>.log there
/// (admin-only writable, unlike ProgramData where a user could plant a link for SYSTEM to follow). Restarted at 1 MB.
fn serve_log(drive: char) {
    use std::os::windows::io::IntoRawHandle;
    use windows_sys::Win32::System::Console::{STD_ERROR_HANDLE, SetStdHandle};
    if !env::current_exe().is_ok_and(|e| e.starts_with(install_dir())) {
        return;
    }
    let p = install_dir().join(format!("serve-{drive}.log"));
    if std::fs::metadata(&p).is_ok_and(|m| m.len() > 1 << 20) {
        let _ = std::fs::remove_file(&p);
    }
    let Ok(f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) else { return };
    unsafe { SetStdHandle(STD_ERROR_HANDLE, f.into_raw_handle() as _) };
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    eprintln!("{}", winrust_common::tf!("[{t}] serve {drive}: start", "[{t}] serve {drive}: start", tw: "[{t}] 正在啟動 {drive}: 的搜尋服務")); // unix seconds, like the launcher's install.log
}

fn main() {
    if winrust_common::extract::serve_filter() {
        return;
    }
    let mut args: Vec<String> = env::args().skip(1).collect();
    let (mut drive, mut explicit) = ('C', None);
    if args.first().map(|a| a == "-d").unwrap_or(false) && args.len() >= 2 {
        drive = args[1].chars().next().unwrap_or('C').to_ascii_uppercase();
        explicit = Some(drive);
        args.drain(..2);
    }
    let cmd = args.first().map(String::as_str);
    if cmd == Some("--serve") {
        serve_log(drive);
    }
    if matches!(cmd, Some("--serve" | "--install" | "--uninstall" | "--bench")) {
        let allow = args.iter().position(|a| a == "--allow").and_then(|i| args.get(i + 1)).cloned();
        let r = match cmd {
            Some("--serve") => serve(drive, allow),
            Some("--install") => install(),
            Some("--bench") => bench(drive, &args[1..]),
            _ => uninstall(),
        };
        if let Err(e) = r {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }
    let q = args.join(" ");
    if let Some(query) = content::parse(&q) {
        match content::search(&query, || true, |_| ()) {
            Some(paths) => paths.iter().for_each(|p| println!("{p}")),
            None => {
                eprintln!("{}", winrust_common::t!("searching inside files needs the running rust-search service (update it if it is old)", "searching inside files needs the running rust-search service (update it if it is old)", tw: "搜尋檔案內容需要執行 rust-search 服務。如果版本過舊，請先更新。"));
                std::process::exit(1);
            }
        }
        return;
    }
    let terms = split_terms(&q);
    if terms.is_empty() {
        eprintln!("{}", winrust_common::t!("usage: rs [-d X] <term>...   |   rs [-d X] --serve", "usage: rs [-d X] <term>...   |   rs [-d X] --serve", tw: "用法：rs [-d X] <關鍵字>...   |   rs [-d X] --serve"));
        std::process::exit(2);
    }

    // Ask every drive's service; a missing pipe only means that drive has none (or the user excluded the whole drive).
    let rules = excludes();
    let mut answered = false;
    for d in explicit.map_or_else(drive_letters, |d| vec![d]) {
        match ask_excluding(d, &q, &rules) {
            Some(Ok(out)) => {
                answered = true;
                print!("{out}");
            }
            Some(Err(e)) => {
                eprintln!("{}", winrust_common::tf!("cannot reach the {d}: service: {e}", "cannot reach the {d}: service: {e}", tw: "無法連線至 {d}: 的搜尋服務：{e}"));
                std::process::exit(1);
            }
            None => {}
        }
    }
    if answered {
        return;
    }
    // No service anywhere: scan the volume(s) ourselves (needs an admin shell).
    for d in explicit.map_or_else(fixed_ntfs_drives, |d| vec![d]).into_iter().filter(|&d| !rules.iter().any(|r| r.hides_drive(d))) {
        let t = Instant::now();
        let idx = open_volume(d).and_then(scan).unwrap_or_else(|e| {
            eprintln!("{e}");
            std::process::exit(1);
        });
        eprintln!("{}", winrust_common::tf!("no server running; indexed {} entries on {d}: in {:?}", "no server running; indexed {} entries on {d}: in {:?}", tw: "搜尋服務未啟動，已為 {d}: 的 {} 個項目建立索引，耗時 {:?}", idx.len(), t.elapsed()));
        let rules: Vec<Exclude> = rules.iter().filter(|r| r.drive.is_none_or(|x| x == d)).cloned().collect();
        print!("{}", render(&idx, d, &terms, &rules));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Index {
        let mut idx = Index::new();
        idx.insert(5, 0, "Users"); // parent 0 is not in the index = volume root
        idx.insert(6, 5, "Docs");
        idx.insert(7, 6, "Report Final.TXT");
        idx.insert(8, 6, "report");
        idx.insert(10, 0, "WinSxS");
        idx.insert(11, 10, "hosts");
        idx.insert(12, 6, "hosts"); // longer path than the WinSxS one, but must still win
        idx
    }

    #[test]
    fn frn_sequence_bits_are_ignored_and_delete_rename_work() {
        let mut idx = sample();
        idx.insert((3 << 48) | 13, (9 << 48) | 6, "new.txt"); // real FRNs carry a sequence number up top
        assert_eq!(full_path(&idx, 'C', 13), "C:\\Users\\Docs\\new.txt");
        idx.insert(13, 6, "renamed.txt");
        idx.remove((3 << 48) | 7);
        assert_eq!(full_path(&idx, 'C', 13), "C:\\Users\\Docs\\renamed.txt");
        assert_eq!(query(&idx, 'C', &["report".into()], &[]).1, 1); // "Report Final.TXT" is gone
        assert_eq!(idx.len(), 7);
    }

    #[test]
    fn saving_does_not_hold_index_lock_or_lose_journal_changes() {
        let sh = Mutex::new(Shared { idx: sample(), jid: 42, usn: 100, dirty: true });
        save_with(&sh, |bytes| {
            let (_, jid, usn) = Index::read_from(bytes).unwrap();
            assert_eq!((jid, usn), (42, 100));
            let mut g = sh.try_lock().expect("queries must run during disk I/O");
            g.usn += 1;
            g.dirty = true;
            Ok(())
        }).unwrap();
        assert!(sh.lock().unwrap().dirty);
        assert!(save_with(&sh, |_| Err(io::Error::other("disk full"))).is_err());
        assert!(sh.lock().unwrap().dirty);
        save_with(&sh, |bytes| {
            assert_eq!(Index::read_from(bytes).unwrap().2, 101);
            Ok(())
        }).unwrap();
        save_with(&sh, |_| panic!("clean index was written twice")).unwrap();
    }

    #[test]
    fn non_ascii_terms_match_only_possible_names() {
        for name in ["", "ReadMe.TXT", "公司報表A.TXT", "ÄPFEL.txt", "ß", "abé", "測試🍎"] {
            for q in ["報表a", "🍎", "äpfel", "a", "", "txt", "é"] {
                assert_eq!(contains_ci(name, q), name.to_lowercase().contains(q));
            }
        }
    }

    #[test]
    fn wire_page_cache_matches_independent_ranking_and_loses_no_new_entries() {
        let mut idx = sample();
        for i in 100..4700 {
            let n = ["\u{130}nput-Alpha", "Alpha", "\u{4eac}Alpha", "z-ALPHA"][i % 4];
            let ext = ["EXE", "lnk", "txt"][i % 3];
            idx.insert(i as u64, [5,6,10][i % 3], &format!("{n}-{}.{ext}", i % 107));
        }
        for (q, rest) in [("a", ""), ("page:2 a", ""), ("page:11 a", ""), ("a", "C:\\Users\\Docs\nWinSxS"),
            ("a", "WinSxS\nC:\\Users\\Docs"), ("i\u{307}", ""), ("*.lnk", "C:\\Users\\Docs"),
            ("\u{4eac}", "D:\\Users"), ("nothing matches", ""), ("page:99999 a", "")] {
            let wire = format!("{q}\n{rest}");
            let terms = split_terms(q);
            let (offset, terms) = page_terms(&terms).unwrap();
            let (paths,n) = exhaustive_page(&idx,terms,&parse_excludes(rest),offset);
            // Independent serializer: compare exact paths, continuation line and final newline.
            let mut oracle = paths.join("\n");
            if !paths.is_empty() { oracle.push('\n'); }
            let left = n.saturating_sub(offset + paths.len());
            if left != 0 { oracle += &format!("... {left} more (page:{})\n", offset / SHOW + 2); }
            for client in [27,27,81,0] {
                assert_eq!(filename_reply(&mut idx, 'C', client, &wire), oracle, "{wire}");
            }
            assert!(idx.replies.get(0, 'C', &wire).is_none());
        }
        const Q: &str = "wanted\nhidden";
        assert_eq!(filename_reply(&mut idx,'C',27,Q), "");
        idx.insert(80, 5, "Docs2");
        idx.insert(81, 80, "wanted.txt");
        assert_eq!(filename_reply(&mut idx,'C',27,Q), "C:\\Users\\Docs2\\wanted.txt\n");
        idx.insert(80, 5, "hidden");
        assert_eq!(filename_reply(&mut idx,'C',27,Q), "");
        idx.insert(80, 5, "changed");
        assert_eq!(filename_reply(&mut idx,'C',27,Q), "C:\\Users\\changed\\wanted.txt\n");
        idx.remove(81);
        assert_eq!(filename_reply(&mut idx,'C',27,Q), "");
        idx.replies.suspend();
        assert!(idx.replies.get(27,'C',Q).is_none(), "lost journal invalidates even unchanged rows");
        assert_eq!(filename_reply(&mut idx,'C',27,Q), "");
        assert!(idx.replies.get(27,'C',Q).is_none(), "old image stays uncached during rebuild");
        let (mut restored, ..) = Index::read_from(&snapshot(&idx)).unwrap();
        assert!(restored.replies.get(27,'C',Q).is_none(), "snapshot must not restore previous cache");
        assert!(Index::new().replies.get(27,'C',Q).is_none(), "a rescan gets a new cache");
        assert_eq!(filename_reply(&mut restored,'C',27,Q), "");
    }

    #[test]
    fn local_pipe_partitions_filename_pages_and_bypasses_content_lists() {
        // Fresh same-process local pipe, synthetic volume image, no running/installing a service.
        let name = format!(r"\\.\pipe\elevenrust-fixture-filename-page-{}", std::process::id());
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let handle = unsafe { CreateNamedPipeW(wide.as_ptr(), PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, 1, 8192, 8192, 0, ptr::null()) };
        assert_ne!(handle, INVALID_HANDLE_VALUE);
        let mut server = unsafe { File::from_raw_handle(handle as _) };
        let mut client = fs::OpenOptions::new().read(true).write(true).open(name).unwrap();
        let connected = unsafe { ConnectNamedPipe(handle, ptr::null_mut()) };
        assert!(connected != 0 || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED);
        let sh = Mutex::new(Shared { idx: sample(), jid: 11, usn: 22, dirty: false });
        let q = "report\n\\WinSxS";
        let list = format!("{LIST}C:\\Users{LIST}txt");
        for req in [q, q, &list] {
            client.write_all(req.as_bytes()).unwrap();
            let mut buffer = vec![0; req.len()];
            server.read_exact(&mut buffer).unwrap();
            let text = service_reply(handle,'C',&sh,str::from_utf8(&buffer).unwrap()).unwrap();
            server.write_all(text.as_bytes()).unwrap();
            let mut reply = vec![0; text.len()];
            client.read_exact(&mut reply).unwrap();
            if req == q {
                assert_eq!(str::from_utf8(&reply).unwrap(), "C:\\Users\\Docs\\report\nC:\\Users\\Docs\\Report Final.TXT\n");
                assert!(sh.lock().unwrap().idx.replies.get(std::process::id(),'C',q).is_some());
            } else {
                assert_eq!(str::from_utf8(&reply).unwrap(), format!("{LIST}ok\nC:\\Users\\Docs\\Report Final.TXT"));
                assert!(sh.lock().unwrap().idx.replies.get(std::process::id(),'C',req).is_none());
            }
        }
    }

    #[test]
    #[ignore = "synthetic A/B; no volume or live pipe access"]
    fn bench_identical_filename_requests() {
        let mut idx = Index::new();
        idx.insert(1, 0, "fixture");
        for n in 2..200 { idx.insert(n, 1, &format!("d{n}")); }
        for n in 200..600_200 {
            let stem = ["Fixture-Alpha", "\u{130}nput-alpha", "notepad", "library", "delta"][n as usize % 5];
            let ext = ["dll", "txt", "exe", "lnk", "log", "dat", "bak"][n as usize % 7];
            idx.insert(n, 2 + (n % 198), &format!("{stem}-{}.{ext}", n % 111113));
        }
        idx.shrink();
        let workload = ["notepad", "*.dll", "a\nC:\\fixture\\d2\nbin", "page:11 a", "i\u{307}", "absent-key"];
        let mut uncached = [Vec::new(),Vec::new(),Vec::new(),Vec::new(),Vec::new(),Vec::new()];
        let mut warm = uncached.clone();
        for n in 0..8 {
            for (i,&q) in workload.iter().enumerate() {
                let a = Instant::now();
                let control = filename_reply(&mut idx, 'C', 0, q);
                let elapsed_a = a.elapsed().as_micros();
                let b = Instant::now();
                let cached = filename_reply(&mut idx, 'C', 27, q);
                let elapsed_b = b.elapsed().as_micros();
                assert_eq!(control,cached);
                if n>0 { uncached[i].push(elapsed_a); warm[i].push(elapsed_b); }
                std::hint::black_box(cached);
            }
        }
        for (i, label) in ["stem","extension","exclude","deep page","unicode","empty"].into_iter().enumerate() {
            uncached[i].sort_unstable(); warm[i].sort_unstable();
            eprintln!("{label} median of 7: uncached {} us, repeated {} us", uncached[i][3],warm[i][3]);
        }
    }

    fn snapshot(idx: &Index) -> Vec<u8> {
        let mut b = Vec::new();
        idx.write_to(&mut b, 42, 1000).unwrap();
        b
    }

    #[test]
    fn snapshot_roundtrips_including_garbage_and_deletes() {
        let mut idx = sample();
        idx.insert(13, 6, "old name");
        idx.insert(13, 6, "new name"); // leaves garbage in the arena
        idx.remove(7);
        let (back, jid, usn) = Index::read_from(&snapshot(&idx)).unwrap();
        assert_eq!((jid, usn, back.len(), back.garbage), (42, 1000, idx.len(), idx.garbage));
        assert_eq!(full_path(&back, 'C', 13), "C:\\Users\\Docs\\new name");
        assert_eq!(query(&back, 'C', &["report".into()], &[]).1, 1); // record 7 stays deleted
    }

    #[test]
    fn corrupt_snapshots_are_rejected_not_trusted() {
        let good = snapshot(&sample());
        assert!(Index::read_from(&good).is_some());
        assert!(Index::read_from(&good[..good.len() - 1]).is_none(), "truncated");
        assert!(Index::read_from(&[good.clone(), vec![0]].concat()).is_none(), "trailing bytes");
        let mut bad_magic = good.clone();
        bad_magic[0] ^= 0xff;
        assert!(Index::read_from(&bad_magic).is_none(), "magic");
        let mut bad_utf8 = good.clone();
        *bad_utf8.last_mut().unwrap() = 0xff; // last byte of the arena: not valid UTF-8 (read back unchecked otherwise)
        assert!(Index::read_from(&bad_utf8).is_none(), "utf-8");
        let mut bad_count = good.clone();
        bad_count[8 + 4 * 8] ^= 1; // the `live` counter no longer matches the slots
        assert!(Index::read_from(&bad_count).is_none(), "live count");
        assert!(Index::read_from(&[]).is_none());
    }

    #[test]
    fn stale_journal_rejects_snapshot_before_reading_the_slot_table_or_arena() {
        let mut good = snapshot(&sample());
        let size = good.len() as u64;
        let mut cursor = io::Cursor::new(&good);
        assert!(Index::read_snapshot(&mut cursor, size, |_, _| false).is_none());
        assert_eq!(cursor.position(), 48);
        good[32..40].copy_from_slice(&u64::MAX.to_le_bytes());
        assert!(Index::read_from(&good).is_none());
    }

    // Independent pre-optimization ranking oracle, including Unicode lowercasing and the original
    // block cut. Compare exact strings, ordering and total count, not just the first result.
    fn exhaustive_page(idx: &Index, terms: &[String], rules: &[Exclude], offset: usize) -> (Vec<String>, usize) {
        let mut hits = Vec::new();
        for (rec, e) in idx.ents.iter().enumerate().filter(|(_, e)| e.len > 0) {
            let name = idx.name(e);
            if !terms.iter().all(|t| term_matches(name, t)) || excluded(idx, 'C', rec as u32, rules) { continue }
            let n = name.to_lowercase();
            let stem = strip_app_ext(&n);
            let rank = if stem == terms[0] || n == terms[0] { 0 } else if n.starts_with(&terms[0]) { 1 } else { 2 };
            hits.push((!is_launchable_ext(&n) as u8, rank, stem.len(), rec as u32));
        }
        hits.sort_unstable();
        let k = SHOW * 10;
        let start = offset / k * k;
        let mut paths: Vec<_> = hits.iter().skip(start).take(k).map(|&(_, rank, _, rec)| {
            let p = full_path(idx, 'C', rec);
            let l = p.to_lowercase();
            (path_tier(&l), rank, JUNK.iter().any(|j| l.contains(j)), p.len(), p)
        }).collect();
        paths.sort_unstable();
        (paths.into_iter().skip(offset - start).take(SHOW).map(|p| p.4).collect(), hits.len())
    }

    #[test]
    fn bounded_ranking_is_exact_for_broad_unicode_excluded_and_deep_queries() {
        let mut idx = Index::new();
        idx.insert(2, 0, "fixture");
        idx.insert(3, 2, "hidden");
        idx.insert(4, 2, "WinSxS");
        for i in 20..12_050 {
            let prefix = ["Alpha", "ALPHA", "\u{130}nput-alpha", "\u{4eac}Alpha", "Alpha-long", "z-ALPHA"][i as usize % 6];
            let ext = [".lnk", ".EXE", ".txt", ".dat", ".EXE.lnk"][i as usize % 5];
            idx.insert(i, [2, 3, 4][i as usize % 3], &format!("{prefix}-{}{ext}", i % 117));
        }
        for (q, rules) in [("a", vec![]), ("alpha", parse_excludes("hidden")), ("*.lnk", vec![]),
            ("i\u{307}", vec![]), ("\u{4eac}", vec![]), ("absent", vec![])] {
            let terms = vec![q.into()];
            for offset in [0, 100, 900, 1_000, 2_100, 12_800] {
                assert_eq!(query_page(&idx, 'C', &terms, &rules, offset), exhaustive_page(&idx, &terms, &rules, offset),
                    "query={q}, offset={offset}");
            }
        }
    }

    #[test]
    fn start_menu_shortcuts_come_first() {
        let mut idx = sample();
        idx.insert(30, 0, "ProgramData");
        idx.insert(31, 30, "Start Menu");
        idx.insert(32, 31, "Programs");
        idx.insert(33, 32, "My Editor.lnk");
        idx.insert(34, 6, "editor"); // exact name match, but not an app shortcut
        idx.insert(35, 6, "My Editor.lnk"); // .lnk outside the Start Menu (not Recent): second tier, after the apps
        let (p, _) = query(&idx, 'C', &["editor".into()], &[]);
        assert_eq!(p[0], "C:\\ProgramData\\Start Menu\\Programs\\My Editor.lnk");
        assert!(p[1].ends_with("My Editor.lnk") && !p[1].contains("Start Menu"), "other shortcuts come right after the apps");
        assert_eq!(p[2], "C:\\Users\\Docs\\editor");
    }

    #[test]
    fn contains_ci_handles_ascii_and_unicode() {
        assert!(contains_ci("Report Final.TXT", "final"));
        assert!(!contains_ci("abc", "abcd"));
        assert!(contains_ci("ÄPFEL.txt", "äpfel")); // non-ASCII falls back to to_lowercase
        assert!(contains_ci("anything", ""));
    }

    #[test]
    fn leading_star_matches_a_name_suffix() {
        assert!(term_matches("report123", "*123"));
        assert!(!term_matches("report123.xls", "*123"));
        assert!(term_matches("report123.xls", "123"));
        assert!(term_matches("RÉSUMÉ", "*mé"));
        assert!(!term_matches("report123", "*"));
        assert!(term_matches("Song.MP3", "*.mp3"));
        assert!(!term_matches("song.mp3.txt", "*.mp3"));
        assert!(!term_matches("a", "*.mp3"));
        assert!(term_matches("my.mp3.bak", ".mp3"));
    }

    // cargo test --release -- --ignored --nocapture
    #[test]
    #[ignore]
    fn bench_query_over_1_5m_names() {
        let mut idx = Index::new();
        for i in 1..1_500_000u64 {
            idx.insert(i, 5, &format!("Some_File_Name_{i}.dat"));
        }
        let t = std::time::Instant::now();
        let (_, total) = query(&idx, 'C', &["name_77".into()], &[]);
        eprintln!("query over {} names: {:?}, {total} hits", idx.len(), t.elapsed());
    }

    // cargo test --release bench_exclusions -- --ignored --nocapture
    #[test]
    #[ignore]
    fn bench_exclusions_over_1_5m_names_six_folders_deep() {
        let mut idx = Index::new();
        for (i, n) in ["Users", "Alice", "src", "app", "node_modules", "pkg"].iter().enumerate() {
            idx.insert(10 + i as u64, if i == 0 { 0 } else { 9 + i as u64 }, n);
        }
        for i in 100..1_500_000u64 {
            idx.insert(i, 15, &format!("Some_File_Name_{i}.dat"));
        }
        // none of them matches: the worst case, every hit is walked up to the root and kept
        let rules = parse_excludes("C:\\Temp\nbuild\n.git\nAppData\\Local\\Temp");
        for terms in [["name_77".to_string()], ["file".to_string()]] {
            let t = Instant::now();
            let (_, all) = query(&idx, 'C', &terms, &[]);
            let plain = t.elapsed();
            let t = Instant::now();
            let (_, left) = query(&idx, 'C', &terms, &rules);
            eprintln!("{terms:?}: {all} hits in {plain:?}; with 4 exclusions {left} hits in {:?}", t.elapsed());
        }
    }

    #[test]
    #[ignore]
    fn bench_snapshot_of_1_5m_names() {
        let mut idx = Index::new();
        for i in 1..1_500_000u64 {
            idx.insert(i, 5, &format!("Some_File_Name_{i}.dat"));
        }
        let (t, b) = (Instant::now(), snapshot(&idx));
        let w = t.elapsed();
        let t = Instant::now();
        assert!(Index::read_from(&b).is_some());
        eprintln!("snapshot {} MB: write {w:?}, load+validate {:?}", b.len() >> 20, t.elapsed());
    }

    #[test]
    fn compaction_keeps_live_names() {
        let mut idx = sample();
        let big = "x".repeat(1000);
        for _ in 0..9000 {
            idx.insert(20, 6, &big); // each rewrite orphans 1000 bytes -> triggers compact() past 8 MB
        }
        assert!(idx.arena.len() < 4 << 20, "arena was not compacted: {}", idx.arena.len());
        assert_eq!(idx.get(20).unwrap().1, big);
        assert_eq!(full_path(&idx, 'C', 12), "C:\\Users\\Docs\\hosts");
    }

    #[test]
    fn os_component_stores_rank_last_within_a_tie() {
        let (p, total) = query(&sample(), 'C', &["hosts".into()], &[]);
        assert_eq!(total, 2);
        assert_eq!(p, vec!["C:\\Users\\Docs\\hosts", "C:\\WinSxS\\hosts"]);
    }

    #[test]
    fn exe_files_rank_first() {
        let mut idx = sample();
        idx.insert(20, 6, "tool.txt");
        idx.insert(21, 0, "tooling.exe"); // longer name and path than tool.txt, must still be first
        let (p, _) = query(&idx, 'C', &["tool".into()], &[]);
        assert_eq!(p[0], "C:\\tooling.exe");
    }

    #[test]
    fn url_and_bat_files_survive_caps_and_outrank_folders() {
        let mut idx = Index::new();
        idx.insert(1, 0, "Users");
        idx.insert(2, 1, "Desktop");
        idx.insert(6000, 2, "Marvel Rivals.url");
        idx.insert(6001, 2, "Grammar Correct.bat");
        idx.insert(6002, 2, "grammar.cmd");
        for i in 0..1050u64 {
            idx.insert(10 + i, 0, &format!("d{i}"));
            idx.insert(2000 + i, 10 + i, "grammar");
            idx.insert(4000 + i, 10 + i, "Marvel Rivals");
        }
        let (p, _) = query(&idx, 'C', &["grammar".into()], &[]);
        assert_eq!(p[0], "C:\\Users\\Desktop\\grammar.cmd");
        assert_eq!(p[1], "C:\\Users\\Desktop\\Grammar Correct.bat");
        let (p, _) = query(&idx, 'C', &["marvel".into(), "rivals".into()], &[]);
        assert_eq!(p[0], "C:\\Users\\Desktop\\Marvel Rivals.url");
    }

    #[test]
    fn content_search_lists_files_under_the_folder_by_extension() {
        let out = list_files(&sample(), 'C', "c:\\users\u{2}txt", &[]);
        assert_eq!(out, "\u{2}ok\nC:\\Users\\Docs\\Report Final.TXT");
        assert_eq!(list_files(&sample(), 'C', "C:\\WinSxS\u{2}txt", &[]), "\u{2}ok\n");
    }

    #[test]
    fn resolves_paths() {
        assert_eq!(full_path(&sample(), 'C', 7), "C:\\Users\\Docs\\Report Final.TXT");
    }

    #[test]
    fn ranks_exact_then_prefix_and_requires_all_terms() {
        let idx = sample();
        let (p, total) = query(&idx, 'C', &["report".into()], &[]);
        assert_eq!(total, 2);
        assert_eq!(p[0], "C:\\Users\\Docs\\report");
        assert_eq!(p[1], "C:\\Users\\Docs\\Report Final.TXT");
        assert_eq!(query(&idx, 'C', &["report".into(), "txt".into()], &[]).1, 1);
        assert_eq!(query(&idx, 'C', &["nope".into()], &[]).1, 0);
    }

    #[test]
    fn rebuild_backoff_grows_and_resets_after_stable_run() {
        let b = next_backoff(15, Duration::from_secs(2));
        assert_eq!(b, 30);
        let b = next_backoff(b, Duration::from_secs(5));
        assert_eq!(b, 60);
        let b = next_backoff(b, Duration::from_secs(5));
        assert_eq!(b, 120);
        let b = next_backoff(b, Duration::from_secs(5));
        assert_eq!(b, 120);
        assert_eq!(next_backoff(b, Duration::from_secs(60)), 15);
    }

    #[test]
    fn filename_pages_reach_every_match_across_candidate_blocks() {
        let mut idx = sample();
        for i in 0..3939 {
            idx.insert(100 + i, 6, &format!("photo-{i:04}.jpg"));
        }
        let search = |q: &str| render(&idx, 'C', &split_terms(q), &[]);
        let first = search("photo *.jpg");
        assert_eq!(first, search("page:1 photo *.jpg"));
        assert!(first.ends_with("... 3839 more (page:2)\n"));
        let mut all = std::collections::HashSet::new();
        for page in 1..=40 {
            let reply = search(&format!("page:{page} photo *.jpg"));
            let paths: Vec<_> = reply.lines().filter(|l| !l.starts_with("... ")).collect();
            assert_eq!(paths.len(), if page == 40 { 39 } else { SHOW });
            for path in paths { assert!(all.insert(path.to_string()), "{path} listed twice"); }
        }
        assert_eq!(all.len(), 3939);
        assert!(search("page:41 photo").is_empty());
        assert_eq!(search("page:11 photo"), search("page:11 photo"));
    }

    #[test]
    fn pages_validate_offsets_and_exclude_before_counting() {
        let mut idx = sample();
        idx.insert(40, 0, "Tmp");
        for i in 0..202 {
            idx.insert(100 + i, if i % 2 == 0 { 40 } else { 6 }, &format!("photo-{i}.jpg"));
        }
        let search = |q: &str| render(&idx, 'C', &split_terms(q), &parse_excludes(r"C:\Tmp"));
        for bad in ["page:0 photo", "page:-1 photo", "page:no photo", "page:2", "page:18446744073709551615 photo"] {
            assert!(search(bad).is_empty());
        }
        let second = search("PAGE:2 photo");
        assert_eq!(second.lines().count(), 1);
        assert!(second.starts_with(r"C:\Users\Docs\photo-"));
        assert!(search("page:3 photo").is_empty());
    }

    #[test]
    fn excluded_folders_are_not_hits_and_cannot_crowd_out_the_rest() {
        let mut idx = sample();
        idx.insert(40, 0, "Tmp");
        for i in 0..150u64 {
            idx.insert(100 + i, 40, &format!("r{i}.json")); // C:\Tmp\r0.json: shorter than any real hit, so it fills the rows
        }
        idx.insert(41, 6, "real.json");
        let json = [".json".to_string()];
        let (p, total) = query(&idx, 'C', &json, &[]);
        assert_eq!((total, p.len()), (151, SHOW));
        assert!(!p.iter().any(|p| p.ends_with("real.json")), "without exclusions the folder takes every row");

        let (p, total) = query(&idx, 'C', &json, &parse_excludes(r"C:\Tmp"));
        assert_eq!((total, p), (1, vec![r"C:\Users\Docs\real.json".to_string()]));
        assert_eq!(query(&idx, 'C', &["tmp".into()], &parse_excludes(r"c:\tmp")).1, 0, "the folder itself");
        assert_eq!(query(&idx, 'C', &json, &parse_excludes(r"D:\Tmp")).1, 151, "another drive's folder");
        assert_eq!(query(&idx, 'C', &json, &parse_excludes("tmp")).1, 1, "a name without a drive: anywhere");
        assert_eq!(query(&idx, 'C', &["report".into()], &parse_excludes(r"Users\Docs")).1, 0);
        assert!(excluded(&idx, 'C', 7, &parse_excludes("docs")) && !excluded(&idx, 'C', 11, &parse_excludes("docs")));
    }

    #[test]
    fn reinstall_keeps_disabled_drive_tasks_off() {
        let s = task_script(&['C', 'W'], r"C:\Program Files\rs-search\rs.exe", "S-1-5-21-1-2-3-1001");
        let (off, reg) = (s.find("$off = ").unwrap(), s.find("Register-ScheduledTask").unwrap());
        assert!(off < reg, "the disabled tasks are read before they are replaced");
        assert!(s[..reg].contains("Where-Object State -eq 'Disabled'"));
        assert!(s.contains("foreach ($d in 'C','W')"));
        assert!(s[reg..].contains("if ($off -contains $n) { Disable-ScheduledTask -TaskName $n"), "{s}");
        assert!(s.contains(r#"-Execute 'C:\Program Files\rs-search\rs.exe' -Argument "-d $d --serve --allow S-1-5-21-1-2-3-1001""#), "{s}");
    }
    #[test]
    fn wildcards_cover_the_whole_name() {
        let mut idx = Index::new();
        let names = ["report 2024.pdf", "Report.PDF", "my report.pdf.bak", "annual report.pdf", "img_1.jpg", "img_12.jpg", "IMG_A.JPG", "Ärger 1.txt", "报告.txt", "readme"];
        for (i, n) in names.iter().enumerate() { idx.insert(i as u64 + 1, 0, n); }
        idx.insert(20, 0, "Old");
        idx.insert(21, 20, "report old.pdf");
        let find = |q: &str, rules: &str| -> Vec<String> {
            let terms: Vec<String> = q.split_whitespace().map(str::to_lowercase).collect();
            query(&idx, 'C', &terms, &parse_excludes(rules)).0.into_iter().map(|p| p[3..].to_string()).collect()
        };
        for (q, want) in [
            ("report*.pdf", &["Report.PDF", "report 2024.pdf", r"Old\report old.pdf"][..]),
            ("*report*", &["Report.PDF", "report 2024.pdf", r"Old\report old.pdf", "annual report.pdf", "my report.pdf.bak"]),
            ("img_?.jpg", &["IMG_A.JPG", "img_1.jpg"]),
            ("report*", &["Report.PDF", "report 2024.pdf", r"Old\report old.pdf"]),
            ("2024 rep*", &["report 2024.pdf"]),
            ("img*.jpg *.jpg", &["IMG_A.JPG", "img_1.jpg", "img_12.jpg"]),
            ("port repo*bak", &[]),
            ("ärger*", &["Ärger 1.txt"]),
            ("??.txt", &["报告.txt"]),
            ("read?", &[]),
            ("*.pdf", &["Report.PDF", "report 2024.pdf", "annual report.pdf", r"Old\report old.pdf"]),
            ("*", &[]),
        ] {
            assert_eq!(find(q, ""), want, "{q}");
        }
        assert_eq!(find("report*.pdf", "old"), ["Report.PDF", "report 2024.pdf"]);
        assert_eq!(find("report*.pdf", "ol?"), find("report*.pdf", ""), "exclusions are whole names");
    }
}
