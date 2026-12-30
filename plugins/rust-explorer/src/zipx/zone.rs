//! Retain the Windows download zone when writing files from ZIP and 7z.
//! Only create a new destination. Never copy a private download URL or modify a pre-existing file.
use std::{ffi::OsString, fs, io::{self, Read}, os::windows::fs::OpenOptionsExt, path::Path};
use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};

fn stream(path: &Path) -> OsString {
    let mut name = path.as_os_str().to_owned();
    name.push(":Zone.Identifier");
    name
}

pub(crate) fn archive_zone(archive: &Path) -> io::Result<Option<u8>> {
    let mut bytes = Vec::new();
    match fs::File::open(stream(archive)) {
        Ok(f) => { f.take(65537).read_to_end(&mut bytes)?; }
        Err(e) if e.kind() == io::ErrorKind::NotFound || matches!(e.raw_os_error(), Some(1|50|123)) => return Ok(None),
        Err(e) => return Err(e),
    }
    if bytes.len() > 65536 { return Ok(Some(4)); }
    let text = if let Some(body) = bytes.strip_prefix(&[0xff, 0xfe]) {
        String::from_utf16_lossy(&body.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect::<Vec<_>>())
    } else {
        String::from_utf8_lossy(bytes.strip_prefix(&[0xef,0xbb,0xbf]).unwrap_or(&bytes)).into_owned()
    };
    let mut section = false;
    let mut highest = None;
    for l in text.lines().map(str::trim) {
        if l.starts_with('[') { section = l.eq_ignore_ascii_case("[ZoneTransfer]"); continue; }
        if section && let Some((key, value)) = l.split_once('=') && key.trim().eq_ignore_ascii_case("ZoneId") {
            let n = value.trim().parse::<u8>().ok().filter(|&v| v <= 4).unwrap_or(4);
            highest = Some(highest.map_or(n, |old: u8| old.max(n)));
        }
    }
    // An existing, unrecognized security stream is not affirmative evidence of a trusted file.
    Ok(match highest { Some(0..=2) => None, Some(n) => Some(n), None => Some(4) })
}

pub(crate) fn create_output(requested: &Path, zone: Option<u8>) -> io::Result<fs::File> {
    let parent = requested.parent().ok_or_else(|| io::Error::other("archive output has no parent"))?;
    let name = requested.file_name().ok_or_else(|| io::Error::other("archive output has no filename"))?;
    let mut dst = requested.to_path_buf();
    for _ in 0..128 {
        // Exclude delete/rename until the stream is marked and the file has finished writing.
        match fs::File::options().write(true).create_new(true).share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE).open(&dst) {
            Ok(file) => {
                if let Some(zone) = zone {
                    fs::write(stream(&dst), format!("[ZoneTransfer]\r\nZoneId={zone}\r\n"))
                        .map_err(|e| io::Error::new(e.kind(), format!("{}: could not preserve Windows download zone: {e}", dst.display())))?;
                }
                return Ok(file);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                dst = crate::jobs::free_name(parent, &name.to_string_lossy(), false);
            }
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(io::ErrorKind::AlreadyExists, "archive destination is busy"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zipx::{extract, extract_some, prepare, Writer};
    #[test]
    fn downloaded_zip_files_keep_zone_not_origin_url_and_do_not_overwrite() {
        let d = std::env::temp_dir().join(format!("er091-zone-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir_all(d.join("out")).unwrap();
        let src = d.join("doc.txt");
        let archive = d.join("sample.zip");
        fs::write(&src, "doc").unwrap();
        let mut writer = Writer::new(fs::File::create(&archive).unwrap());
        writer.add_prepared(prepare("doc.txt".into(), &src).unwrap()).unwrap();
        writer.finish().unwrap();
        extract(&archive,&d.join("ordinary"), |_| {}, |_| true).unwrap();
        assert_eq!(archive_zone(&d.join("ordinary/doc.txt")).unwrap(), None);
        fs::write(stream(&archive), "[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=https://example.org/private\r\n").unwrap();
        fs::write(d.join("out/doc.txt"), b"keep").unwrap();
        extract_some(&archive,&["doc.txt".into()],&d.join("out")).unwrap();
        assert_eq!(fs::read(d.join("out/doc.txt")).unwrap(), b"keep");
        assert!(!Path::new(&stream(&d.join("out/doc.txt"))).exists());
        let marked = d.join("out/doc (2).txt");
        assert_eq!(fs::read(&marked).unwrap(), b"doc");
        assert_eq!(fs::read_to_string(stream(&marked)).unwrap(),"[ZoneTransfer]\r\nZoneId=3\r\n");
        fs::remove_dir_all(d).unwrap();
    }
}
