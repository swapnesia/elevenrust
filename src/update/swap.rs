//! Replaces installed exes with a downloaded one, all targets or none. A running exe cannot be overwritten but can be
//! renamed: the old one becomes `<name>.old` (deleted by the next run). The new file is staged as `<name>.new` first and
//! moved in with one rename, so a power cut never leaves a half-written exe. Also a test target (std only).
use std::{fs, io, path::{Path, PathBuf}};

fn with_ext(p: &Path, ext: &str) -> PathBuf {
    PathBuf::from(format!("{}.{ext}", p.display()))
}

// Recovery never follows a redirect instead of the known executable or one of its siblings.
fn ordinary(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 { return false }
    }
    !meta.file_type().is_symlink()
}

#[cfg(windows)]
fn restore_without_replacing(old: &Path, dst: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" { fn MoveFileW(old: *const u16, dst: *const u16) -> i32; }
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let (from, to) = (wide(old), wide(dst));
    // Unlike std::fs::rename on Windows, MoveFileW rejects an existing destination.
    if unsafe { MoveFileW(from.as_ptr(), to.as_ptr()) } == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

#[cfg(not(windows))]
fn restore_without_replacing(old: &Path, dst: &Path) -> io::Result<()> {
    fs::hard_link(old, dst)
}

/// Repair or clean only the exact swap siblings of a known installer target, while the update lock is held.
/// A staged .new file is never installed by recovery.
pub(crate) fn recover_target(dst: &Path) -> io::Result<()> {
    let Some(dir) = dst.parent() else { return Err(io::Error::other("swap target has no parent")) };
    let Some(name) = dst.file_name().and_then(|s| s.to_str()) else {
        return Err(io::Error::other("invalid swap target name"));
    };
    let name = name.to_ascii_lowercase();
    match fs::symlink_metadata(dir) {
        Ok(meta) if meta.is_dir() && ordinary(&meta) => {}
        Ok(_) => return Err(io::Error::other("swap directory is not an ordinary directory")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    }
    let installed = match fs::symlink_metadata(dst) {
        Ok(meta) if meta.is_file() && ordinary(&meta) => true,
        Ok(_) => return Err(io::Error::other("swap target is not an ordinary file")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        Err(e) => return Err(e),
    };
    let mut backups = Vec::new();
    let mut stage = None;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let entry_name = entry.file_name();
        let Some(entry_name) = entry_name.to_str() else { continue };
        let lower = entry_name.to_ascii_lowercase();
        let Some(suffix) = lower.strip_prefix(&name) else { continue };
        let backup = suffix.strip_prefix(".old").is_some_and(|s| s.bytes().all(|b| b.is_ascii_digit()));
        if !backup && suffix != ".new" { continue }
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)?;
        if !meta.is_file() || !ordinary(&meta) {
            return Err(io::Error::other("swap sibling is not an ordinary file"));
        }
        if backup {
            backups.push(path);
        } else if stage.replace(path).is_some() {
            return Err(io::Error::other("multiple staged files; kept all swap files for recovery"));
        }
    }
    if !installed {
        match backups.as_slice() {
            [old] if stage.is_some() => {
                // Publish the known previous copy without overwriting a name that reappeared since the check.
                restore_without_replacing(old, dst)?;
            }
            [] if stage.is_none() => return Ok(()), // not installed
            [] => return Err(io::Error::other("installed executable and previous copy are missing; kept the staged file")),
            [_] => return Err(io::Error::other("previous copy without a pending swap; kept it without reinstalling")),
            _ => return Err(io::Error::other("multiple previous copies; kept all swap files for recovery")),
        }
    }
    // The installed name now exists. Old running images may still be locked; retry cleanup next time.
    for path in backups.into_iter().chain(stage) {
        let _ = fs::remove_file(path);
    }
    Ok(())
}

/// A free name for the old file: a previous `.old` may still belong to a running program.
fn aside(dst: &Path) -> PathBuf {
    let old = with_ext(dst, "old");
    let _ = fs::remove_file(&old);
    if !old.exists() {
        return old;
    }
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    with_ext(dst, &format!("old{t}"))
}

pub(crate) fn swap_all(new: &Path, targets: &[PathBuf]) -> Result<(), String> {
    swap_all_with(new, targets, |from, to| fs::rename(from, to))
}

fn swap_all_with(new: &Path, targets: &[PathBuf], rename: impl Fn(&Path, &Path) -> io::Result<()>) -> Result<(), String> {
    let err = |p: &Path, e: std::io::Error| format!("{}: {e}", p.display());
    for t in targets {
        let stage = with_ext(t, "new");
        if let Err(e) = fs::copy(new, &stage) {
            targets.iter().for_each(|t| drop(fs::remove_file(with_ext(t, "new"))));
            return Err(err(t, e));
        }
    }
    let mut done: Vec<(&PathBuf, PathBuf)> = vec![];
    for t in targets {
        let old = aside(t);
        let mut keep_stage = false;
        let moved = rename(t, &old).map_err(|e| err(t, e)).and_then(|_| {
            rename(&with_ext(t, "new"), t).map_err(|e| {
                if let Err(restore) = rename(&old, t) {
                    // Leave the interrupted pair in place so the next sweep can recover it.
                    keep_stage = true;
                    return format!("{}; could not restore previous copy: {restore}", err(t, e));
                }
                err(t, e)
            })
        });
        match moved {
            Ok(()) => done.push((t, old)),
            Err(e) => {
                for (d, o) in done.iter().rev() {
                    let _ = rename(o, d);
                }
                targets.iter().filter(|d| !keep_stage || *d != t)
                    .for_each(|d| drop(fs::remove_file(with_ext(d, "new"))));
                return Err(e);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(n: &str) -> PathBuf {
        let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let d = std::env::temp_dir().join(format!("winrust-swap-{n}-{}-{time}", std::process::id()));
        fs::create_dir(&d).unwrap();
        d
    }

    #[test]
    fn recovers_previous_copy_and_leaves_unrelated_files() {
        let d = dir("recover");
        let a = d.join("topbar.exe");
        for (name, data) in [
            ("topbar.EXE.old", "previous"), ("topbar.exe.new", "staged"),
            ("partner.exe.old", "unrelated"), ("topbar.exe.old-not-a-swap", "unrelated"),
        ] {
            fs::write(d.join(name), data).unwrap();
        }
        recover_target(&a).unwrap();
        assert_eq!(fs::read_to_string(&a).unwrap(), "previous");
        assert!(!d.join("topbar.EXE.old").exists() && !d.join("topbar.exe.new").exists());
        assert!(d.join("partner.exe.old").exists() && d.join("topbar.exe.old-not-a-swap").exists());
        recover_target(&a).unwrap(); // idempotent
    }

    #[test]
    fn dated_backup_is_retained_without_a_pending_swap_and_recovers_with_one() {
        let d = dir("dated");
        let a = d.join("topbar.exe");
        fs::write(d.join("topbar.exe.old123"), "previous").unwrap();
        assert!(recover_target(&a).is_err());
        assert!(!a.exists());
        assert_eq!(fs::read_to_string(d.join("topbar.exe.old123")).unwrap(), "previous");
        fs::write(d.join("topbar.exe.new"), "staged").unwrap();
        recover_target(&a).unwrap();
        assert_eq!(fs::read_to_string(a).unwrap(), "previous");
    }

    #[test]
    fn ambiguous_backups_and_orphan_stage_are_not_destroyed_or_promoted() {
        let d = dir("no_guess");
        let a = d.join("topbar.exe");
        let stage = d.join("topbar.exe.new");
        fs::write(&stage, "staged").unwrap();
        assert!(recover_target(&a).is_err());
        let old = d.join("topbar.exe.old");
        let dated = d.join("topbar.exe.old123");
        fs::write(&old, "one").unwrap();
        fs::write(&dated, "two").unwrap();
        assert!(recover_target(&a).is_err());
        assert!(!a.exists());
        assert_eq!(fs::read_to_string(stage).unwrap(), "staged");
        assert_eq!(fs::read_to_string(old).unwrap(), "one");
        assert_eq!(fs::read_to_string(dated).unwrap(), "two");
    }

    #[test]
    fn failed_replacement_and_failed_rollback_keep_safe_recovery_possible() {
        let d = dir("retry");
        let a = d.join("topbar.exe");
        let n = d.join("download");
        let old = d.join("topbar.exe.old");
        let stage = d.join("topbar.exe.new");
        fs::write(&a, "previous").unwrap();
        fs::write(&n, "downloaded").unwrap();
        let calls = std::cell::Cell::new(0);
        let result = swap_all_with(&n, std::slice::from_ref(&a), |from, to| {
            calls.set(calls.get() + 1);
            if calls.get() == 1 { fs::rename(from, to) }
            else { Err(io::Error::other("injected rename failure")) }
        });
        assert!(result.unwrap_err().contains("could not restore previous copy"));
        assert!(!a.exists());
        assert_eq!(fs::read_to_string(&old).unwrap(), "previous");
        assert_eq!(fs::read_to_string(&stage).unwrap(), "downloaded");
        recover_target(&a).unwrap();
        assert_eq!(fs::read_to_string(&a).unwrap(), "previous");
        assert!(!old.exists() && !stage.exists());
    }

    #[test]
    fn recovery_cannot_replace_a_concurrent_destination() {
        let d = dir("no_clobber");
        let dst = d.join("topbar.exe");
        let src = d.join("topbar.exe.old");
        fs::write(&dst, "other-operation").unwrap();
        fs::write(&src, "previous").unwrap();
        assert!(restore_without_replacing(&src, &dst).is_err());
        assert_eq!(fs::read_to_string(&dst).unwrap(), "other-operation");
        assert_eq!(fs::read_to_string(&src).unwrap(), "previous");
    }

    #[test]
    fn installed_target_is_not_replaced_and_a_bad_sibling_leaves_backups() {
        let d = dir("installed");
        let a = d.join("topbar.exe");
        let old = d.join("topbar.exe.old");
        let stage = d.join("topbar.exe.new");
        fs::write(&a, "installed").unwrap();
        fs::write(&old, "backup").unwrap();
        fs::create_dir(&stage).unwrap();
        assert!(recover_target(&a).is_err());
        assert_eq!(fs::read_to_string(&old).unwrap(), "backup");
        fs::remove_dir(&stage).unwrap();
        recover_target(&a).unwrap();
        assert_eq!(fs::read_to_string(&a).unwrap(), "installed");
        assert!(!old.exists());
        recover_target(&d.join("never-installed.exe")).unwrap();
        recover_target(&d.join("none").join("never-installed.exe")).unwrap();
    }

    #[test]
    fn all_targets_get_the_new_file_and_keep_the_old_one_aside() {
        let d = dir("ok");
        let (a, b, n) = (d.join("a.exe"), d.join("b.exe"), d.join("n"));
        fs::write(&a, "old").unwrap();
        fs::write(&b, "old").unwrap();
        fs::write(&n, "new").unwrap();
        swap_all(&n, &[a.clone(), b.clone()]).unwrap();
        assert_eq!((fs::read_to_string(&a).unwrap(), fs::read_to_string(&b).unwrap()), ("new".into(), "new".into()));
        assert_eq!(fs::read_to_string(d.join("a.exe.old")).unwrap(), "old");
        assert!(!d.join("a.exe.new").exists());
    }

    #[test]
    fn a_failure_on_the_second_target_restores_the_first() {
        let d = dir("fail");
        let (a, b, n) = (d.join("a.exe"), d.join("b.exe"), d.join("n")); // b.exe does not exist: its rename fails
        fs::write(&a, "old").unwrap();
        fs::write(&n, "new").unwrap();
        assert!(swap_all(&n, &[a.clone(), b]).is_err());
        assert_eq!(fs::read_to_string(&a).unwrap(), "old");
        assert!(!d.join("a.exe.new").exists() && !d.join("b.exe.new").exists());
    }

    #[test]
    fn a_failed_copy_touches_nothing() {
        let d = dir("copy");
        let (a, n) = (d.join("a.exe"), d.join("n"));
        fs::write(&a, "old").unwrap();
        fs::write(&n, "new").unwrap();
        assert!(swap_all(&n, &[a.clone(), d.join("no-such-dir").join("b.exe")]).is_err());
        assert_eq!(fs::read_to_string(&a).unwrap(), "old");
        assert!(!d.join("a.exe.new").exists());
    }
}
