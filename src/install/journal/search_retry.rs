use std::{fs, io, path::Path};

// A missing journal with rs.exe still present means "legacy install". Keep an empty
// on-disk marker after restoration so an interrupted cleanup cannot reapply Windows defaults.
pub(crate) fn uninstall(journal: &Path, exe: &Path, restore: impl FnOnce() -> Result<(), String>,
    cleanup: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    restore()?;
    let error = |e: io::Error| format!("{}: {e}", journal.display());
    let f = fs::OpenOptions::new().write(true).open(journal).map_err(error)?;
    f.set_len(0).and_then(|_| f.sync_all()).map_err(error)?;
    drop(f);
    cleanup()?;
    match fs::symlink_metadata(exe) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("{}: {e}", exe.display())),
        Ok(_) => return Err(format!("{}: {}", exe.display(), io::ErrorKind::AlreadyExists)),
    }
    fs::remove_file(journal).map_err(error)?;
    if let Some(dir) = journal.parent() { let _ = fs::remove_dir(dir); } // only when empty
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interrupted_cleanup_preserves_the_retry_marker_and_neighboring_files() {
        let base = std::env::temp_dir().join(format!("elevenrust-search-retry-{}", std::process::id()));
        fs::create_dir(&base).unwrap();
        let dir = base.join("journal");
        fs::create_dir(&dir).unwrap();
        let journal = dir.join("rust-search.txt");
        let exe = base.join("rs.exe");
        let neighbor = dir.join("other-plugin.txt");
        fs::write(&journal, b"original state").unwrap();
        fs::write(&exe, b"fixture").unwrap();
        fs::write(&neighbor, b"keep").unwrap();
        let denied = uninstall(&journal, &exe, || Err("access denied".into()), || panic!("not restored"));
        assert!(denied.is_err());
        assert_eq!(fs::read(&journal).unwrap(), b"original state");
        assert!(uninstall(&journal, &exe, || Ok(()), || Err("sharing violation".into())).is_err());
        let restored = || { assert!(fs::read(&journal).unwrap().is_empty()); Ok(()) };
        assert!(uninstall(&journal, &exe, restored, || Ok(())).is_err());
        fs::remove_file(&exe).unwrap();
        assert!(uninstall(&journal, &exe, restored, || Err("late cleanup failure".into())).is_err());
        uninstall(&journal, &exe, restored, || Ok(())).unwrap();
        assert!(!journal.exists());
        assert_eq!(fs::read(&neighbor).unwrap(), b"keep");
        fs::remove_file(neighbor).unwrap();
        fs::remove_dir(dir).unwrap();
        fs::remove_dir(base).unwrap();
    }
}
