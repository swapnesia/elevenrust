//! Remove known installer artifacts without recursively erasing a pre-existing folder.
use std::{fs, io::ErrorKind, path::Path};

const FILES: [&str; 5] = ["rust-explorer.exe", "rs-shell.exe",
    "folders-0.reg", "folders-1.reg", "folders-2.reg"];

fn is_link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)] {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_REPARSE_POINT. Includes junctions, not just symlinks.
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))] { meta.file_type().is_symlink() }
}

pub(crate) fn remove_explorer_files(dir: &Path) -> Result<(), String> {
    remove_owned_files(dir, &FILES)
}

pub(crate) fn remove_owned_files(dir: &Path, files: &[&str]) -> Result<(), String> {
    // Callers provide only exact owned leaf names, never paths or user data.
    if files.iter().any(|n| n.is_empty() || n.contains(['/', '\\', ':']) || *n == "." || *n == "..") {
        return Err("invalid owned file name".into());
    }
    let err = |p: &Path, e: std::io::Error| format!("{}: {e}", p.display());
    match fs::symlink_metadata(dir) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(err(dir, e)),
        Ok(m) if !m.is_dir() || is_link(&m) => return Err(format!("{}: expected an ordinary install directory", dir.display())),
        Ok(_) => {}
    }
    for name in files {
        let path = dir.join(name);
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(e) => return Err(err(&path, e)),
            Ok(m) if !m.is_file() || is_link(&m) => return Err(format!("{}: expected an ordinary owned file", path.display())),
            Ok(_) => {}
        }
        match remove_when_released(&path) {
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(err(&path, e)),
            Ok(()) => {}
        }
    }
    match fs::remove_dir(dir) {
        Ok(()) => Ok(()),
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::DirectoryNotEmpty) => Ok(()),
        Err(e) => Err(err(dir, e)),
    }
}

fn remove_when_released(path: &Path) -> std::io::Result<()> {
    for attempt in 0..=30 {
        // Re-check the type after every wait; never follow a newly substituted link.
        let meta = fs::symlink_metadata(path)?;
        if !meta.is_file() || is_link(&meta) {
            return Err(std::io::Error::other("not an ordinary owned file"));
        }
        match fs::remove_file(path) {
            Err(e) if attempt < 30 && matches!(e.raw_os_error(), Some(5 | 32)) =>
                std::thread::sleep(std::time::Duration::from_millis(200)),
            result => return result,
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    fn dir(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("er091-owned-{}-{name}", std::process::id()));
        fs::create_dir(&p).unwrap();
        p
    }
    #[test]
    fn unrelated_neighbors_and_subdirectories_survive() {
        let p = dir("neighbor");
        for name in FILES { fs::write(p.join(name), b"owned").unwrap(); }
        fs::write(p.join("notes.txt"), b"mine").unwrap();
        fs::create_dir(p.join("documents")).unwrap();
        fs::write(p.join("documents").join("report.txt"), b"mine").unwrap();
        remove_explorer_files(&p).unwrap();
        for name in FILES { assert!(!p.join(name).exists()); }
        assert_eq!(fs::read(p.join("notes.txt")).unwrap(), b"mine");
        assert_eq!(fs::read(p.join("documents").join("report.txt")).unwrap(), b"mine");
        fs::remove_dir_all(&p).unwrap();
    }
    #[test]
    fn same_named_directory_is_not_recursively_removed() {
        let p = dir("directory");
        let child = p.join(FILES[0]);
        fs::create_dir(&child).unwrap();
        fs::write(child.join("private.txt"), b"mine").unwrap();
        assert!(remove_explorer_files(&p).is_err());
        assert_eq!(fs::read(child.join("private.txt")).unwrap(), b"mine");
        fs::remove_dir_all(&p).unwrap();
    }
    #[test]
    fn taskbar_preferences_and_unowned_exes_survive() {
        let p = dir("topbar");
        for n in ["topbar.exe", "reshell.exe", "oxid-settings.exe"] { fs::write(p.join(n), b"owned").unwrap(); }
        fs::write(p.join("topbar.cfg"), b"region=1").unwrap();
        fs::write(p.join("other.exe"), b"not ours").unwrap();
        remove_owned_files(&p, &["topbar.exe", "reshell.exe", "oxid-settings.exe"]).unwrap();
        assert_eq!(fs::read(p.join("topbar.cfg")).unwrap(), b"region=1");
        assert_eq!(fs::read(p.join("other.exe")).unwrap(), b"not ours");
        assert!(remove_owned_files(&p, &["../unrelated"]).is_err());
        fs::remove_dir_all(&p).unwrap();
    }
    #[test]
    fn empty_directory_is_removed_and_repeat_is_safe() {
        let p = dir("empty");
        fs::write(p.join(FILES[0]), b"owned").unwrap();
        remove_explorer_files(&p).unwrap();
        assert!(!p.exists());
        remove_explorer_files(&p).unwrap();
    }
}
