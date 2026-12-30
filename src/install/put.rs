//! Copies an unpacked plugin exe into place. Also a test target (std and the t!/tf! texts only).
use std::{fs, io, path::{Path, PathBuf}, thread, time::Duration};
use winrust_common::tf;

/// The unpacked exe is still there. An antivirus may delete it between unpacking and copying; the copy would then fail
/// with "cannot find the file" next to the destination's name, as if the installed program were missing.
pub(crate) fn staged(src: &Path) -> Result<(), String> {
    if src.is_file() {
        return Ok(());
    }
    Err(tf!("{}: распакованного файла нет, возможно, его удалил антивирус", "{}: the unpacked file is gone, an antivirus may have removed it", ja: "{}: 展開したファイルがありません。ウイルス対策ソフトが削除した可能性があります", pt: "{}: o arquivo descompactado sumiu; talvez um antivírus o tenha removido", zh: "{}：解压的文件不见了，可能已被杀毒软件删除", es: "{}: el archivo desempaquetado ya no está; puede que un antivirus lo haya eliminado", de: "{}: Die entpackte Datei fehlt; möglicherweise hat ein Antivirenprogramm sie entfernt", fr: "{} : le fichier décompressé a disparu ; un antivirus l’a peut-être supprimé", tr: "{}: çıkarılan dosya yok; bir antivirüs programı onu silmiş olabilir", tw: "{}：解壓縮的檔案不見了，可能已被防毒軟體刪除", ar: "{}: اختفى الملف المفكوك ضغطه، وربما أزاله برنامج مكافحة الفيروسات", uk: "{}: розпакованого файлу немає, можливо, його видалив антивірус", pl: "{}: rozpakowany plik zniknął, mógł go usunąć antywirus", src.display()))
}

/// Retry short-lived Windows file locks without ever truncating the installed file.
fn retry<T>(mut op: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    for _ in 0..30 {
        match op() {
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32)) => thread::sleep(Duration::from_millis(200)),
            result => return result,
        }
    }
    op()
}

fn sibling(dst: &Path, n: u32) -> PathBuf {
    let mut name = dst.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".install-{}-{n}", std::process::id()));
    dst.with_file_name(name)
}

fn reserve(dst: &Path) -> io::Result<PathBuf> {
    // Only clean up the file we successfully reserved; a similarly named neighbor
    // may belong to another installer or a user's own work.
    for n in 0..128 {
        let temp = sibling(dst, n);
        match fs::File::create_new(&temp) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            result => return result.map(|_| temp),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

fn replace_with(src: &Path, dst: &Path, copy: impl Fn(&Path, &Path) -> io::Result<u64>) -> Result<(), String> {
    staged(src)?;
    let path_error = |e: io::Error| format!("{}: {e}", dst.display());
    let temp = retry(|| reserve(dst)).map_err(path_error)?;
    let result = retry(|| copy(src, &temp))
        .map_err(|e| staged(src).err().unwrap_or_else(|| path_error(e)))
        .and_then(|_| retry(|| fs::rename(&temp, dst)).map_err(path_error));
    result.map_err(|mut e| {
        if let Err(cleanup) = retry(|| fs::remove_file(&temp)) {
            if cleanup.kind() != io::ErrorKind::NotFound {
                e.push_str(&format!("; {}: {cleanup}", temp.display()));
            }
        }
        e
    })
}

/// Copy to an owned sibling first, then replace only after the copy is complete.
pub(crate) fn put(src: &Path, dst: &Path) -> Result<(), String> {
    replace_with(src, dst, |from, to| fs::copy(from, to))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn dir(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("winrust-put-{n}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn copies_the_unpacked_exe() {
        let d = dir("copy");
        let (src, dst) = (d.join("tmp.exe"), d.join("installed.exe"));
        fs::write(&src, b"new").unwrap();
        fs::write(&dst, b"old").unwrap();
        put(&src, &dst).unwrap();
        assert_eq!(fs::read(&dst).unwrap(), b"new");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn interrupted_partial_copy_preserves_original_and_neighbor() {
        let d = dir("partial-copy");
        let (src, dst) = (d.join("tmp.exe"), d.join("installed.exe"));
        let neighbor = sibling(&dst, 0);
        fs::write(&src, b"replacement").unwrap();
        fs::write(&dst, b"old").unwrap();
        fs::write(&neighbor, b"unrelated").unwrap();
        assert!(replace_with(&src, &dst, |_, p| {
            fs::write(p, b"partial")?;
            Err(io::Error::other("injected interrupted copy"))
        }).is_err());
        assert_eq!(fs::read(&dst).unwrap(), b"old");
        assert_eq!(fs::read(&neighbor).unwrap(), b"unrelated");
        assert_eq!(fs::read_dir(&d).unwrap().count(), 3);
        put(&src, &dst).unwrap();
        assert_eq!(fs::read(&dst).unwrap(), b"replacement");
        assert_eq!(fs::read(&neighbor).unwrap(), b"unrelated");
        let _ = fs::remove_dir_all(&d);
    }

    #[cfg(windows)]
    #[test]
    fn replacement_waits_for_busy_installed_file() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = dir("busy-dst");
        let (src, dst) = (d.join("tmp.exe"), d.join("installed.exe"));
        fs::write(&src, b"new").unwrap();
        fs::write(&dst, b"old").unwrap();
        let busy = fs::OpenOptions::new().read(true).share_mode(3).open(&dst).unwrap();
        let release = thread::spawn(move || {
            thread::sleep(Duration::from_millis(400));
            drop(busy);
        });
        put(&src, &dst).unwrap();
        release.join().unwrap();
        assert_eq!(fs::read(&dst).unwrap(), b"new");
        let _ = fs::remove_dir_all(&d);
    }

    #[cfg(windows)]
    #[test]
    fn read_only_source_can_be_copied() {
        let d = dir("readonly-src");
        let (src, dst) = (d.join("tmp.exe"), d.join("installed.exe"));
        fs::write(&src, b"new").unwrap();
        fs::write(&dst, b"old").unwrap();
        let mut perms = fs::metadata(&src).unwrap().permissions();
        perms.set_readonly(true);
        fs::set_permissions(&src, perms).unwrap();
        let result = put(&src, &dst);
        for file in [&src, &dst] {
            let mut perms = fs::metadata(file).unwrap().permissions();
            perms.set_readonly(false);
            fs::set_permissions(file, perms).unwrap();
        }
        result.unwrap();
        assert_eq!(fs::read(&dst).unwrap(), b"new");
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_missing_source_is_named_not_the_installed_copy() {
        let d = dir("gone");
        let (src, dst) = (d.join("plugin-launcher-tmp-1").join("rust-explorer.exe"), d.join("rust-explorer.exe"));
        fs::write(&dst, b"old").unwrap();
        let e = put(&src, &dst).unwrap_err();
        assert!(e.starts_with(&src.display().to_string()), "{e}");
        assert!(!e.contains(&dst.display().to_string()), "{e}");
        assert!(e.contains("антивирус"), "tests run in Russian: {e}");
        assert_eq!(fs::read(&dst).unwrap(), b"old", "the installed copy is left alone");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn staged_accepts_only_a_file() {
        let d = dir("staged");
        assert!(staged(&d).is_err(), "a folder is not an exe");
        fs::write(d.join("a.exe"), b"x").unwrap();
        assert!(staged(&d.join("a.exe")).is_ok());
        let _ = fs::remove_dir_all(&d);
    }
}
