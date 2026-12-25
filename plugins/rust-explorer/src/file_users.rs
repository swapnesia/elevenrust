//! Explicit, read-only application lookup for one selected local file.
use std::{ffi::OsStr, fs, io, os::windows::{ffi::OsStrExt, fs::MetadataExt}, path::{Component, Path, PathBuf, Prefix}, ptr::null, sync::atomic::{AtomicBool, Ordering}};
use windows_sys::Win32::{
    Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS, HWND},
    Storage::FileSystem::{FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_REPARSE_POINT, GetDriveTypeW},
    System::RestartManager::*,
    UI::WindowsAndMessaging::{GetWindowThreadProcessId, IsWindow, MB_ICONINFORMATION, MessageBoxW},
};
use winrust_common::t;

const DRIVE_FIXED: u32 = 3; // Win32 GetDriveTypeW
const MAX_APPS: usize = 256;
static BUSY: AtomicBool = AtomicBool::new(false);
struct Session(u32);
impl Drop for Session {
    fn drop(&mut self) { unsafe { RmEndSession(self.0); } }
}
struct Busy;
impl Drop for Busy {
    fn drop(&mut self) { BUSY.store(false, Ordering::Release); }
}

pub(super) fn label() -> &'static str {
    t!("Кто использует файл?", "Who is using this file?", ja: "このファイルを使用中のアプリ", pt: "Quem está usando este arquivo?", zh: "谁正在使用此文件？", cs: "Kdo používá tento soubor?", es: "¿Quién usa este archivo?", de: "Wer verwendet diese Datei?", fr: "Qui utilise ce fichier ?", tr: "Bu dosyayı kim kullanıyor?", tw: "誰正在使用此檔案？", ko: "이 파일을 사용하는 앱은?")
}

pub(super) fn local_name(path: &Path) -> bool {
    path.is_absolute()
        && matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        && path.file_name().is_some()
        && !path.components().any(|c| match c {
            Component::ParentDir => true,
            Component::Normal(s) => s.encode_wide().any(|u| u == 0 || u == b':' as u16),
            _ => false,
        })
}

fn wide(s: &OsStr) -> Vec<u16> { s.encode_wide().chain([0]).collect() }
fn ordinary(path: &Path) -> bool {
    if !local_name(path) { return false; }
    let root: PathBuf = path.components().take(2).collect();
    if unsafe { GetDriveTypeW(wide(root.as_os_str()).as_ptr()) } != DRIVE_FIXED { return false; }
    // Walk from the drive to the file to avoid following a junction or cloud placeholder.
    let ancestors: Vec<_> = path.ancestors().collect();
    ancestors.iter().rev().all(|p| fs::symlink_metadata(p).is_ok_and(|m|
        m.file_attributes() & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_OFFLINE) == 0
        && if *p == path { m.is_file() } else { m.is_dir() }))
}

fn winerr(code: u32) -> io::Error { io::Error::from_raw_os_error(code as i32) }

fn owners(path: &Path) -> io::Result<Vec<(u32, String)>> {
    if !ordinary(path) { return Err(io::ErrorKind::InvalidInput.into()); }
    let mut handle = 0;
    let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
    let result = unsafe { RmStartSession(&mut handle, 0, key.as_mut_ptr()) };
    if result != ERROR_SUCCESS { return Err(winerr(result)); }
    let session = Session(handle);
    let name = wide(path.as_os_str());
    if name[..name.len()-1].contains(&0) { return Err(io::ErrorKind::InvalidInput.into()); }
    let result = unsafe { RmRegisterResources(session.0, 1, &name.as_ptr(), 0, null(), 0, null()) };
    if result != ERROR_SUCCESS { return Err(winerr(result)); }
    let mut apps: Vec<RM_PROCESS_INFO> = Vec::new();
    let mut required = 0;
    let mut reasons = 0;
    for _ in 0..4 {
        let mut count = apps.len() as u32;
        let buf = if apps.is_empty() { std::ptr::null_mut() } else { apps.as_mut_ptr() };
        let result = unsafe { RmGetList(session.0, &mut required, &mut count, buf, &mut reasons) };
        match result {
            ERROR_SUCCESS => {
                apps.truncate(count as usize);
                let mut rows: Vec<_> = apps.iter().map(|a| (a.Process.dwProcessId, name_for(&a.strAppName))).collect();
                rows.sort_unstable();
                rows.dedup_by_key(|r| r.0);
                return Ok(rows);
            }
            ERROR_MORE_DATA if required > count && required as usize <= MAX_APPS => {
                apps.resize(required as usize, RM_PROCESS_INFO::default());
            }
            _ => return Err(winerr(result)),
        }
    }
    Err(io::ErrorKind::WouldBlock.into())
}

fn name_for(raw: &[u16]) -> String {
    String::from_utf16_lossy(raw.split(|&c| c == 0).next().unwrap_or_default())
        .chars().filter(|c| !c.is_control()).take(160).collect::<String>().trim().to_owned()
}

pub(super) fn show(owner: HWND, path: PathBuf) {
    if !local_name(&path) { return; }
    let mut owner_pid = 0;
    let owner_thread = unsafe { GetWindowThreadProcessId(owner, &mut owner_pid) };
    if owner_thread == 0 || owner_pid != std::process::id() || BUSY.swap(true, Ordering::Acquire) { return; }
    let owner = owner as usize;
    let guard = Busy;
    let _ = std::thread::Builder::new().name("file-users".into()).spawn(move || {
        let _guard = guard;
        let mut pid = 0;
        let owner = owner as HWND;
        let result = owners(&path);
        if unsafe { IsWindow(owner) == 0 || GetWindowThreadProcessId(owner, &mut pid) != owner_thread } || pid != owner_pid { return; }
        let heading = path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
        let body = match result {
            Ok(rows) if rows.is_empty() => t!(
                "Windows не определила, кто использует файл. Это не означает, что файл свободен.",
                "Windows did not identify an application using this file. This does not prove the file is unlocked.").into(),
            Ok(rows) => {
                let mut body = rows.iter().take(12).map(|(pid, name)| if name.is_empty() { format!("PID {pid}") } else { format!("{name} (PID {pid})") }).collect::<Vec<_>>().join("\n");
                if rows.len() > 12 { body.push_str(&format!("\n… +{}", rows.len()-12)); }
                body
            }
            Err(e) if e.kind() == io::ErrorKind::InvalidInput => t!(
                "Проверка доступна для обычных файлов на локальном диске.",
                "This check is available for ordinary files on a local disk.").into(),
            Err(e) => format!("{}\n{e}", t!("Не удалось проверить файл.", "Could not check this file.")),
        };
        let message = format!("{heading}\n\n{body}");
        unsafe { MessageBoxW(owner, wide(OsStr::new(&message)).as_ptr(), wide(OsStr::new(label())).as_ptr(), MB_ICONINFORMATION); }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_plain_drive_paths_are_candidates() {
        for p in [r"file.txt", r"\\server\share\file.txt", r"\\?\C:\temp\file.txt", r"C:\dir\..\file.txt"] {
            assert!(!local_name(Path::new(p)), "{p}");
        }
        assert!(local_name(Path::new(r"C:\temp\file.txt")));
        assert_eq!(name_for(&[65, 10, 66, 0, 89]), "AB");
    }

    #[test]
    #[ignore = "requires normal Windows Restart Manager session access"]
    fn restart_manager_identifies_a_real_held_file() {
        use std::os::windows::fs::OpenOptionsExt;
        let path = std::env::temp_dir().join(format!("elevenrust-owned-file-{}.fixture", std::process::id()));
        let file = fs::OpenOptions::new().create_new(true).write(true).share_mode(0).open(&path).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup { fn drop(&mut self) { let _ = fs::remove_file(&self.0); } }
        let _cleanup = Cleanup(path.clone());
        let result = owners(&path);
        drop(file);
        let rows = result.unwrap();
        assert!(rows.iter().any(|r| r.0 == std::process::id()), "{rows:?}");
    }
}
