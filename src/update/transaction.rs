//! Crash-recoverable replacement of a group of already installed files.
//! Caller must hold the installer mutation lock and supply an ACL-protected root and work parent.
//! Not simultaneous across names: a running process may keep its previous image. Recovery restores
//! the full previous batch until the final commit marker is durable, then only cleans up.
use std::{collections::HashSet, fs, io::{self, Read, Write}, path::{Component, Path, PathBuf}};

const PLAN: &str = "plan";
const COMMIT: &str = "commit";
const FINISHED: &str = "finished";
const MAGIC: &str = "E11TXN1\n";
const LIMIT: usize = 128;

fn invalid(reason: &str) -> io::Error { io::Error::new(io::ErrorKind::InvalidData, reason) }

fn relative_name(path: &Path) -> io::Result<String> {
    let mut out = Vec::new();
    for part in path.components() {
        let Component::Normal(part) = part else { return Err(invalid("transaction paths must be relative")); };
        let part = part.to_str().ok_or_else(|| invalid("transaction path is not UTF-8"))?;
        let base = part.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
        let device = matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || (base.len() == 4 && matches!(&base.as_bytes()[..3], b"COM" | b"LPT") && base.as_bytes()[3].is_ascii_digit());
        if part.len() > 120 || part.ends_with([' ', '.']) || device
            || !part.bytes().all(|b| b.is_ascii_alphanumeric() || b" ._-".contains(&b))
        { return Err(invalid("unsafe transaction path component")); }
        out.push(part);
    }
    if out.is_empty() || out.len() > 6 { return Err(invalid("invalid transaction path depth")); }
    Ok(out.join("/"))
}

fn ordinary_meta(path: &Path) -> io::Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(m) => {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if m.file_attributes() & 0x400 != 0 { return Err(invalid("transaction path is a reparse point")); }
            }
            if m.file_type().is_symlink() { return Err(invalid("transaction path is a symlink")); }
            Ok(Some(m))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn dir(path: &Path) -> io::Result<()> {
    if ordinary_meta(path)?.is_some_and(|m| m.is_dir()) { Ok(()) } else { Err(invalid("transaction parent directory is missing or not ordinary")) }
}

fn file(path: &Path) -> io::Result<bool> {
    match ordinary_meta(path)? {
        Some(m) if m.is_file() => Ok(true),
        Some(_) => Err(invalid("transaction file is not ordinary")),
        None => Ok(false),
    }
}

fn parents(root: &Path, relative: &Path) -> io::Result<()> {
    let mut cur = root.to_path_buf();
    for part in relative.parent().unwrap_or(Path::new("")).components() {
        cur.push(part);
        dir(&cur)?;
    }
    Ok(())
}

fn workspace(root: &Path, work: &Path) -> io::Result<bool> {
    if !root.is_absolute() { return Err(invalid("transaction requires an absolute protected root")); }
    dir(root)?;
    let rel = work.strip_prefix(root).map_err(|_| invalid("transaction work directory outside the protected root"))?;
    relative_name(rel)?;
    // A missing cache parent on first use is harmless for recover() only.
    let mut cur = root.to_path_buf();
    for part in rel.components() {
        cur.push(part);
        match ordinary_meta(&cur)? {
            Some(m) if m.is_dir() => {}
            Some(_) => return Err(invalid("transaction workspace is not an ordinary directory")),
            None => return Ok(false),
        }
    }
    Ok(true)
}

fn selection(root: &Path, work: &Path, names: &[PathBuf], allowed: &[PathBuf]) -> io::Result<Vec<String>> {
    if names.len() > LIMIT { return Err(invalid("too many transaction files")); }
    let allow: HashSet<_> = allowed.iter().map(|p| relative_name(p)).collect::<io::Result<_>>()?;
    let work_rel = relative_name(work.strip_prefix(root).map_err(|_| invalid("invalid transaction workspace"))?)?.to_ascii_lowercase();
    let work_prefix = format!("{work_rel}/");
    let mut seen = HashSet::new();
    names.iter().map(|p| {
        let name = relative_name(p)?;
        let folded = name.to_ascii_lowercase();
        if !allow.contains(&name) || folded == work_rel || folded.starts_with(&work_prefix) || !seen.insert(folded) {
            return Err(invalid("transaction contains an unapproved or duplicated target"));
        }
        Ok(name)
    }).collect()
}

fn slot(work: &Path, i: usize, state: &str) -> PathBuf { work.join(format!("{i}.{state}")) }

#[cfg(windows)]
fn move_file(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" { fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32; }
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let (from, to) = (wide(from), wide(to));
    // MOVEFILE_WRITE_THROUGH, without REPLACE_EXISTING or COPY_ALLOWED.
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0x8) } == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

#[cfg(not(windows))]
fn move_file(from: &Path, to: &Path) -> io::Result<()> {
    // Only used by synthetic fixtures on non-Windows; they also run under the exclusive lock.
    if ordinary_meta(to)?.is_some() { return Err(io::ErrorKind::AlreadyExists.into()); }
    fs::rename(from, to)
}

fn durable_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut f = fs::OpenOptions::new().write(true).create_new(true).open(path)?;
    f.write_all(bytes)?;
    f.sync_all()
}

fn seal(work: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    let tmp = work.join(format!("{name}.tmp"));
    durable_write(&tmp, bytes)?;
    move_file(&tmp, &work.join(name))
}

fn mapped<T>(path: &Path, r: io::Result<T>) -> Result<T, String> {
    r.map_err(|e| format!("{}: {e}", path.display()))
}

/// Fail closed on unexpected siblings; avoid passing an arbitrary directory to recursive cleanup.
fn inspect(work: &Path, plan_len: Option<usize>) -> io::Result<()> {
    for entry in fs::read_dir(work)? {
        let entry = entry?;
        let filename = entry.file_name();
        let name = filename.to_str().ok_or_else(|| invalid("unknown transaction sibling"))?;
        let numbered = name.split_once('.').is_some_and(|(num, kind)| {
            num.parse::<usize>().is_ok_and(|i| i.to_string() == num && i < plan_len.unwrap_or(LIMIT)
                && (kind == "new" || (kind == "old" && plan_len.is_some())))
        });
        if !(numbered || name == "plan.tmp" || (plan_len.is_some() && matches!(name, PLAN | COMMIT | FINISHED | "commit.tmp"))) || !file(&entry.path())? {
            return Err(invalid("unexpected transaction file; kept all recovery data"));
        }
    }
    Ok(())
}

fn clean(work: &Path) -> io::Result<()> {
    let root_file = |name: &str| work.join(name);
    for entry in fs::read_dir(work)? {
        let entry = entry?;
        if ![PLAN, COMMIT, FINISHED].iter().any(|&name| entry.file_name() == name) { fs::remove_file(entry.path())?; }
    }
    // FINISHED is last so cleanup can never make a committed plan look pending.
    for name in [COMMIT, PLAN, FINISHED] {
        let path = root_file(name);
        if file(&path)? { fs::remove_file(path)?; }
    }
    fs::remove_dir(work)
}

fn same_contents(path: &Path, contents: &[u8]) -> io::Result<bool> {
    let mut f = fs::File::open(path)?;
    if f.metadata()?.len() != contents.len() as u64 { return Ok(false); }
    let mut buf = [0; 64 * 1024];
    for part in contents.chunks(buf.len()) {
        f.read_exact(&mut buf[..part.len()])?;
        if buf[..part.len()] != *part { return Ok(false); }
    }
    Ok(true)
}

fn recover_with(root: &Path, work: &Path, allowed: &[PathBuf],
    mv: &impl Fn(&Path, &Path) -> io::Result<()>) -> Result<bool, String>
{
    if !mapped(work, workspace(root, work))? { return Ok(false); }
    let plan = work.join(PLAN);
    let finished_path = work.join(FINISHED);
    let pending = mapped(&plan, file(&plan))?;
    let finished = mapped(&finished_path, file(&finished_path))?;
    if pending && finished { return Err("multiple transaction plans; kept recovery data".into()); }
    if !pending && !finished {
        mapped(work, inspect(work, None))?;
        return mapped(work, clean(work)).map(|_| false); // no installed files were touched
    }
    let read_plan = if finished { &finished_path } else { &plan };
    let mut text = String::new();
    let f = mapped(read_plan, fs::File::open(read_plan))?;
    mapped(read_plan, f.take(96 * 1024 + 1).read_to_string(&mut text))?;
    if text.len() > 96 * 1024 || !text.ends_with('\n') { return Err("incomplete transaction plan; kept recovery data".into()); }
    let text = text.strip_prefix(MAGIC).ok_or("unknown transaction plan; kept recovery data")?;
    let requested: Vec<_> = text.lines().map(PathBuf::from).collect();
    if requested.is_empty() { return Err("empty transaction plan; kept recovery data".into()); }
    let names = mapped(read_plan, selection(root, work, &requested, allowed))?;
    mapped(work, inspect(work, Some(names.len())))?;
    let commit = work.join(COMMIT);
    let marker_present = mapped(&commit, file(&commit))?;
    if marker_present && !mapped(&commit, same_contents(&commit, b"done\n"))? {
        return Err("invalid transaction commit marker; kept recovery data".into());
    }
    let committed = finished || marker_present;
    if !committed {
        for name in &names {
            let dst = root.join(name);
            mapped(&dst, parents(root, Path::new(name)))?;
        }
        for (i, name) in names.iter().enumerate().rev() {
            let dst = root.join(name);
            let old = slot(work, i, "old");
            let present = mapped(&dst, file(&dst))?;
            if !mapped(&old, file(&old))? {
                if !present { return Err(format!("{}: missing target and no confirmed restore; kept recovery data", dst.display())); }
                continue;
            }
            // Leave the backup in place if we stop before restoring the destination.
            if present {
                let stage = slot(work, i, "new");
                if mapped(&stage, file(&stage))? {
                    return Err(format!("{}: both installed and staged images exist; kept recovery data", dst.display()));
                }
                mapped(&dst, mv(&dst, &stage))?;
            }
            mapped(&dst, mv(&old, &dst))?;
        }
    }
    if committed && !finished {
        // Do not delete any backup until the pending name has durably moved out
        // of the rollback state, even if an earlier marker deletion is replayed.
        mapped(&plan, move_file(&plan, &finished_path))?;
    }
    match clean(work) {
        // This state can only clean its own numbered backups, even if another
        // update/uninstall changes the destinations after commit.
        Err(e) if committed && cleanup_is_locked(&e) => Ok(true),
        r => mapped(work, r).map(|_| false),
    }
}

fn cleanup_is_locked(e: &io::Error) -> bool {
    #[cfg(windows)]
    { matches!(e.raw_os_error(), Some(5 | 32 | 33)) } // access denied, sharing or lock violation
    #[cfg(not(windows))]
    { e.kind() == io::ErrorKind::PermissionDenied }
}

/// True means a finalized commit still has locked backups; it is safe to start
/// a new transaction with a different fresh workspace. Pending rollback errors
/// always fail closed and the journal must not be skipped.
pub(crate) fn recover_deferred(root: &Path, work: &Path, allowed: &[PathBuf]) -> Result<bool, String> {
    recover_with(root, work, allowed, &move_file)
}

/// Resolve an interrupted protected transaction without installing any staged file.
#[cfg(test)]
pub(crate) fn recover(root: &Path, work: &Path, allowed: &[PathBuf]) -> Result<(), String> {
    if recover_deferred(root, work, allowed)? { return Err("committed transaction cleanup is deferred".into()); }
    Ok(())
}

fn apply_with(root: &Path, work: &Path, entries: &[(PathBuf, &[u8])], allowed: &[PathBuf],
    mv: &impl Fn(&Path, &Path) -> io::Result<()>,
    prepare: impl Fn(&Path, &Path) -> io::Result<()>) -> Result<(), String>
{
    if recover_deferred(root, work, allowed)? { return Err("committed transaction still holds locked backups".into()); }
    let requested: Vec<_> = entries.iter().map(|(p, _)| p.clone()).collect();
    let names = mapped(work, selection(root, work, &requested, allowed))?;
    let mut changed = Vec::new();
    for (name, (_, bytes)) in names.into_iter().zip(entries) {
        let dst = root.join(&name);
        mapped(&dst, parents(root, Path::new(&name)))?;
        if !mapped(&dst, file(&dst))? {
            return Err(format!("{}: installed target no longer exists", dst.display()));
        }
        if !mapped(&dst, same_contents(&dst, bytes))? { changed.push((name, *bytes)); }
    }
    if changed.is_empty() { return Ok(()); }
    mapped(work, fs::create_dir(work))?;
    let run = (|| -> Result<(), String> {
        let mut plan = MAGIC.to_string();
        for (i, (name, bytes)) in changed.iter().enumerate() {
            let stage = slot(work, i, "new");
            mapped(&stage, durable_write(&stage, bytes))?;
            mapped(&stage, prepare(Path::new(name), &stage))?;
            plan.push_str(name);
            plan.push('\n');
        }
        mapped(work, seal(work, PLAN, plan.as_bytes()))?;
        for (i, (name, _)) in changed.iter().enumerate() {
            let dst = root.join(name);
            mapped(&dst, mv(&dst, &slot(work, i, "old")))?;
            mapped(&dst, mv(&slot(work, i, "new"), &dst))?;
        }
        mapped(work, seal(work, COMMIT, b"done\n"))
    })();
    if let Err(e) = run {
        return match recover_with(root, work, allowed, mv) {
            Ok(_) => Err(e),
            Err(rollback) => Err(format!("{e}; rollback incomplete (previous copies retained): {rollback}")),
        };
    }
    // A process executing a previous image may hold its backup open. A committed
    // update still succeeded; the next transaction retries this cleanup first.
    let _ = recover_deferred(root, work, allowed);
    Ok(())
}

/// Replace differing existing destinations from verified embedded bytes, as one recoverable batch.
#[cfg(test)]
pub(crate) fn apply(root: &Path, work: &Path, entries: &[(PathBuf, &[u8])], allowed: &[PathBuf]) -> Result<(), String> {
    apply_with_stage(root, work, entries, allowed, |_, _| Ok(()))
}

/// Prepare metadata (e.g. the downloaded package's Internet zone marker) before sealing the plan.
pub(crate) fn apply_with_stage(root: &Path, work: &Path, entries: &[(PathBuf, &[u8])], allowed: &[PathBuf],
    prepare: impl Fn(&Path, &Path) -> io::Result<()>) -> Result<(), String>
{
    apply_with(root, work, entries, allowed, &move_file, prepare)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
            let root = std::env::temp_dir().join(format!("elevenrust-transaction-{}-{now}", std::process::id()));
            fs::create_dir(&root).unwrap();
            fs::create_dir(root.join("pkg")).unwrap();
            Self(root)
        }
        fn work(&self) -> PathBuf { self.0.join("pkg").join("txn") }
        fn path(&self, name: &str) -> PathBuf { self.0.join(name) }
    }
    impl Drop for Fixture { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

    #[test]
    fn committed_batch_is_idempotent_and_does_not_install_unselected_targets() {
        let f = Fixture::new();
        let a = PathBuf::from("a.exe");
        let b = PathBuf::from("b.exe");
        let allowed = [a.clone(), b.clone(), PathBuf::from("unselected.exe")];
        fs::write(f.path("a.exe"), b"old-a").unwrap();
        fs::write(f.path("b.exe"), b"old-b").unwrap();
        let entries = [(a, b"new-a".as_slice()), (b, b"new-b".as_slice())];
        apply(&f.0, &f.work(), &entries, &allowed).unwrap();
        recover(&f.0, &f.work(), &allowed).unwrap();
        apply(&f.0, &f.work(), &entries, &allowed).unwrap();
        assert_eq!(fs::read(f.path("a.exe")).unwrap(), b"new-a");
        assert_eq!(fs::read(f.path("b.exe")).unwrap(), b"new-b");
        assert!(!f.path("unselected.exe").exists() && !f.work().exists());
    }

    #[test]
    fn crash_between_publish_operations_restores_the_entire_previous_batch() {
        let f = Fixture::new();
        let allowed = [PathBuf::from("a.exe"), PathBuf::from("b.exe")];
        let work = f.work();
        fs::create_dir(&work).unwrap();
        fs::write(work.join(PLAN), b"E11TXN1\na.exe\nb.exe\n").unwrap();
        fs::write(f.path("a.exe"), b"new-a").unwrap();
        fs::write(slot(&work, 0, "old"), b"old-a").unwrap();
        // The second existing name moved aside; the staged update did not reach it.
        fs::write(slot(&work, 1, "old"), b"old-b").unwrap();
        fs::write(slot(&work, 1, "new"), b"new-b").unwrap();
        recover(&f.0, &work, &allowed).unwrap();
        recover(&f.0, &work, &allowed).unwrap();
        assert_eq!(fs::read(f.path("a.exe")).unwrap(), b"old-a");
        assert_eq!(fs::read(f.path("b.exe")).unwrap(), b"old-b");
        assert!(!work.exists());
    }

    #[test]
    fn committed_state_cleans_backups_without_rolling_back() {
        let f = Fixture::new();
        let allowed = [PathBuf::from("a.exe")];
        let work = f.work();
        fs::create_dir(&work).unwrap();
        fs::write(work.join(PLAN), b"E11TXN1\na.exe\n").unwrap();
        fs::write(work.join(COMMIT), b"done\n").unwrap();
        fs::write(f.path("a.exe"), b"new").unwrap();
        fs::write(slot(&work, 0, "old"), b"old").unwrap();
        recover(&f.0, &work, &allowed).unwrap();
        assert_eq!(fs::read(f.path("a.exe")).unwrap(), b"new");
        assert!(!work.exists());
    }

    #[test]
    fn interrupted_cleanup_cannot_reenter_rollback() {
        let f = Fixture::new();
        let allowed = [PathBuf::from("a.exe")];
        let work = f.work();
        fs::create_dir(&work).unwrap();
        fs::write(work.join(FINISHED), b"E11TXN1\na.exe\n").unwrap();
        fs::write(f.path("a.exe"), b"new").unwrap();
        fs::write(slot(&work, 0, "old"), b"old").unwrap();
        recover(&f.0, &work, &allowed).unwrap();
        assert_eq!(fs::read(f.path("a.exe")).unwrap(), b"new");
        assert!(!work.exists());
    }

    #[test]
    fn committed_cleanup_never_recreates_an_uninstalled_component() {
        let f = Fixture::new();
        let allowed = [PathBuf::from("uninstalled/a.exe")];
        let work = f.work();
        fs::create_dir(&work).unwrap();
        fs::write(work.join(PLAN), b"E11TXN1\nuninstalled/a.exe\n").unwrap();
        fs::write(work.join(COMMIT), b"done\n").unwrap();
        fs::write(slot(&work, 0, "old"), b"old").unwrap();
        assert!(!recover_deferred(&f.0, &work, &allowed).unwrap());
        assert!(!f.path("uninstalled").exists() && !work.exists());
    }

    #[cfg(windows)]
    #[test]
    fn a_locked_finalized_backup_can_coexist_with_a_later_transaction() {
        use std::os::windows::fs::OpenOptionsExt;
        let f = Fixture::new();
        let name = PathBuf::from("a.exe");
        let allowed = [name.clone()];
        let work = f.work();
        fs::create_dir(&work).unwrap();
        fs::write(work.join(PLAN), b"E11TXN1\na.exe\n").unwrap();
        fs::write(work.join(COMMIT), b"done\n").unwrap();
        fs::write(f.path("a.exe"), b"new-a").unwrap();
        let old = slot(&work, 0, "old");
        fs::write(&old, b"old-a").unwrap();
        let held = fs::OpenOptions::new().read(true).share_mode(1).open(&old).unwrap(); // no delete/rename
        assert!(recover_deferred(&f.0, &work, &allowed).unwrap());
        assert!(work.join(FINISHED).exists() && !work.join(PLAN).exists());
        let next = f.path("pkg/later");
        apply(&f.0, &next, &[(name, b"newer-a")], &allowed).unwrap();
        assert_eq!(fs::read(f.path("a.exe")).unwrap(), b"newer-a");
        assert!(recover_deferred(&f.0, &work, &allowed).unwrap());
        drop(held);
        assert!(!recover_deferred(&f.0, &work, &allowed).unwrap());
        assert_eq!(fs::read(f.path("a.exe")).unwrap(), b"newer-a");
    }

    #[test]
    fn failed_restore_keeps_the_plan_and_backups_until_a_later_retry() {
        use std::cell::Cell;
        let f = Fixture::new();
        fs::write(f.path("a.exe"), b"old-a").unwrap();
        fs::write(f.path("b.exe"), b"old-b").unwrap();
        let allowed = [PathBuf::from("a.exe"), PathBuf::from("b.exe")];
        let entries = [(allowed[0].clone(), b"new-a".as_slice()), (allowed[1].clone(), b"new-b".as_slice())];
        let count = Cell::new(0);
        let err = apply_with(&f.0, &f.work(), &entries, &allowed, &|from, to| {
            count.set(count.get() + 1);
            if count.get() < 4 { move_file(from, to) } else { Err(io::Error::other("injected share violation")) }
        }, |_, _| Ok(())).unwrap_err();
        assert!(err.contains("rollback incomplete"));
        assert!(f.work().join(PLAN).exists());
        assert_eq!(fs::read(slot(&f.work(), 0, "old")).unwrap(), b"old-a");
        assert_eq!(fs::read(slot(&f.work(), 1, "old")).unwrap(), b"old-b");
        recover(&f.0, &f.work(), &allowed).unwrap();
        assert_eq!(fs::read(f.path("a.exe")).unwrap(), b"old-a");
        assert_eq!(fs::read(f.path("b.exe")).unwrap(), b"old-b");
        assert!(!f.work().exists());
    }

    #[test]
    fn failing_to_prepare_a_staged_file_never_changes_installed_targets() {
        let f = Fixture::new();
        let a = PathBuf::from("a.exe");
        let b = PathBuf::from("b.exe");
        fs::write(f.path("a.exe"), b"old-a").unwrap();
        fs::write(f.path("b.exe"), b"old-b").unwrap();
        let work = f.work();
        let entries = [(a.clone(), b"new-a".as_slice()), (b.clone(), b"new-b".as_slice())];
        let r = apply_with_stage(&f.0, &work, &entries, &[a, b], |name, stage| {
            assert!(stage.starts_with(&work) && !work.join(PLAN).exists());
            assert_eq!(fs::read(f.0.join(name)).unwrap()[..3], *b"old");
            if name == Path::new("b.exe") { Err(io::Error::other("injected metadata error")) } else { Ok(()) }
        });
        assert!(r.unwrap_err().contains("metadata error"));
        assert_eq!(fs::read(f.path("a.exe")).unwrap(), b"old-a");
        assert_eq!(fs::read(f.path("b.exe")).unwrap(), b"old-b");
        assert!(!work.exists());
    }

    #[cfg(windows)]
    #[test]
    fn same_volume_publish_preserves_the_launchers_internet_zone_stream() {
        let f = Fixture::new();
        let path = PathBuf::from("WinRust.exe");
        let dst = f.0.join(&path);
        fs::write(&dst, b"old").unwrap();
        let stream = |p: &Path| {
            let mut name = p.as_os_str().to_os_string();
            name.push(":Zone.Identifier");
            PathBuf::from(name)
        };
        const INTERNET: &[u8] = b"[ZoneTransfer]\r\nZoneId=3\r\n";
        apply_with_stage(&f.0, &f.work(), &[(path.clone(), b"new")], &[path], |_, stage| {
            durable_write(&stream(stage), INTERNET)
        }).unwrap();
        assert_eq!(fs::read(&dst).unwrap(), b"new");
        assert_eq!(fs::read(stream(&dst)).unwrap(), INTERNET);
    }

    #[test]
    fn rejected_selection_or_plan_never_modifies_installed_files() {
        let f = Fixture::new();
        let a = PathBuf::from("a.exe");
        let missing = PathBuf::from("missing.exe");
        let allowed = [a.clone(), missing.clone()];
        fs::write(f.path("a.exe"), b"old").unwrap();
        for bad in ["../a.exe", "a.exe:stream", "a.exe.", "unknown.exe", "pkg/txn/file"] {
            assert!(apply(&f.0, &f.work(), &[(PathBuf::from(bad), b"new")], &allowed).is_err());
        }
        assert!(apply(&f.0, &f.work(), &[(a.clone(), b"new"), (a.clone(), b"new")], &allowed).is_err());
        assert!(apply(&f.0, &f.work(), &[(a.clone(), b"new"), (missing, b"new")], &allowed).is_err());
        let work = f.work();
        fs::create_dir(&work).unwrap();
        fs::write(work.join(PLAN), b"E11TXN1\nunknown.exe\n").unwrap();
        assert!(recover(&f.0, &work, &allowed).is_err());
        assert!(work.join(PLAN).exists());
        assert_eq!(fs::read(f.path("a.exe")).unwrap(), b"old");
    }
}

#[cfg(all(test, windows))]
#[path = "transaction_native_tests.rs"]
mod native_tests;
