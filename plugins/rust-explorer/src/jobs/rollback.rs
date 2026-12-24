//! Cancellation only rolls back output this job can still identify, never a whole destination tree.
use super::*;
use std::{os::windows::{fs::{MetadataExt, OpenOptionsExt}, io::AsRawHandle}, sync::Mutex};
use windows_sys::Win32::{Foundation::HANDLE, Storage::FileSystem::*};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct FileId(u64, [u8; 16]);

fn info<T: Default>(h: HANDLE, class: FILE_INFO_BY_HANDLE_CLASS) -> Option<T> {
    let mut value = T::default();
    (unsafe { GetFileInformationByHandleEx(h, class, (&mut value as *mut T).cast(), size_of::<T>() as u32) } != 0)
        .then_some(value)
}

impl FileId {
    pub(super) fn read(h: HANDLE) -> Option<Self> {
        let id: FILE_ID_INFO = info(h, FileIdInfo)?;
        (id.FileId.Identifier != [0; 16]).then_some(Self(id.VolumeSerialNumber, id.FileId.Identifier))
    }
}

#[derive(Clone, Copy)]
pub(super) struct FileStamp {
    pub(super) file_id: FileId,
    attributes: u32,
    modified: i64,
    changed: i64,
    len: i64,
}

fn open(path: &Path, delete: bool) -> std::io::Result<fs::File> {
    fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES | if delete { DELETE } else { 0 })
        .share_mode(if delete { FILE_SHARE_READ } else { FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE })
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
}

impl FileStamp {
    fn read(h: HANDLE) -> Option<Self> {
        let basic: FILE_BASIC_INFO = info(h, FileBasicInfo)?;
        if basic.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return None;
        }
        let standard: FILE_STANDARD_INFO = info(h, FileStandardInfo)?;
        Some(Self {
            file_id: FileId::read(h)?, attributes: basic.FileAttributes,
            modified: basic.LastWriteTime, changed: basic.ChangeTime, len: standard.EndOfFile,
        })
    }

    pub(super) fn at(path: &Path) -> Option<Self> {
        Self::read(open(path, false).ok()?.as_raw_handle())
    }

    pub(super) fn is_directory(&self) -> bool {
        self.attributes & FILE_ATTRIBUTE_DIRECTORY != 0
    }

    fn matches(self, live: Self) -> bool {
        self.file_id == live.file_id && self.is_directory() == live.is_directory()
            && (self.is_directory() || (self.attributes, self.modified, self.changed, self.len)
                == (live.attributes, live.modified, live.changed, live.len))
    }
}

struct Created {
    src: PathBuf,
    dst: PathBuf,
    stamp: FileStamp,
}

impl Created {
    fn rollback(&self) {
        let Ok(file) = open(&self.dst, true) else { return };
        let handle = file.as_raw_handle();
        if !FileStamp::read(handle).is_some_and(|s| self.stamp.matches(s)) { return; }
        // A missing or subsequently modified source must not make us delete its remaining copy.
        let Ok(source) = fs::metadata(&self.src) else { return };
        if self.stamp.is_directory() != source.is_dir() { return; }
        // CopyFileEx preserves the source's modified time, with up to 2 s of FAT rounding.
        if !self.stamp.is_directory() && (!source.is_file() || source.len() != self.stamp.len as u64
            || source.last_write_time().abs_diff(self.stamp.modified as u64) > 20_000_000) {
            return;
        }
        // Delete the opened object, not a second lookup by path. Nonempty directories or in-use
        // objects stay. A filesystem that cannot verify an identity or disposition also stays.
        let disposition = FILE_DISPOSITION_INFO_EX {
            Flags: FILE_DISPOSITION_FLAG_DELETE | FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE,
        };
        unsafe { SetFileInformationByHandle(handle, FileDispositionInfoEx, (&raw const disposition).cast(), size_of_val(&disposition) as u32) };
    }
}

#[derive(Default)]
pub(super) struct CopyLedger(Mutex<Vec<Created>>);

impl CopyLedger {
    pub(super) fn record(&self, src: &Path, dst: &Path, stamp: Option<FileStamp>) {
        if let Some(stamp) = stamp {
            self.0.lock().unwrap().push(Created { src: src.into(), dst: dst.into(), stamp });
        }
    }

    pub(super) fn rollback(&self, tops: &[(PathBuf, PathBuf)]) {
        // Folders are recorded before contents. Reverse order removes files and empty leaves first.
        let roots: std::collections::HashSet<_> = tops.iter().map(|(_, root)| root.as_path()).collect();
        for item in self.0.lock().unwrap().iter().rev() {
            if item.dst.ancestors().any(|path| roots.contains(path)) {
                item.rollback();
            }
        }
    }
}
