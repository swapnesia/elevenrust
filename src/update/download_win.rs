//! The download-only worker uses the installer's existing curl transport, without invoking any system updater.
use std::{
    ffi::OsString,
    fs, io,
    os::windows::{ffi::{OsStrExt, OsStringExt}, fs::MetadataExt, process::CommandExt},
    path::{Component, Path, PathBuf, Prefix},
    process::{Command, Stdio},
    ptr::null_mut,
    time::{SystemTime, UNIX_EPOCH},
};
use windows::Win32::{
    System::Com::CoTaskMemFree,
    UI::Shell::{FOLDERID_ProgramFilesX64, KF_FLAG_DEFAULT, KF_FLAG_DEFAULT_PATH, KNOWN_FOLDER_FLAG, SHGetKnownFolderPath},
};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::{SECURITY_ATTRIBUTES, Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1}},
    Storage::FileSystem::{CreateDirectoryW, FILE_ATTRIBUTE_REPARSE_POINT},
    System::{SystemInformation::GetSystemDirectoryW, Threading::CREATE_NO_WINDOW},
};

/// No environment override, search path or working-directory binary is used by the elevated action.
fn system_dir() -> io::Result<PathBuf> {
    let mut data = [0u16; 260];
    let count = unsafe { GetSystemDirectoryW(data.as_mut_ptr(), data.len() as u32) } as usize;
    if count == 0 { return Err(io::Error::last_os_error()); }
    if count >= data.len() { return Err(io::Error::other("Windows system directory is too long")); }
    let path = PathBuf::from(OsString::from_wide(&data[..count]));
    if !local_absolute(&path) { return Err(io::Error::other("Windows system directory is not on a local drive")); }
    Ok(path)
}

/// The approved endpoint may redirect to GitHub's HTTPS asset CDN. Bytes are bounded even if a server omits Content-Length.
pub(super) fn get_bytes(url: &str, limit: usize) -> Result<Vec<u8>, String> {
    let dir = system_dir().map_err(|e| e.to_string())?;
    let windows_dir = dir.parent().ok_or("Windows system directory has no parent")?;
    let mut child = Command::new(dir.join("curl.exe"))
        .env_clear()
        .env("SystemRoot", windows_dir)
        .current_dir(&dir)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .args([
            "--disable", "--user-agent", "ElevenRust-Launcher", "--fail", "--silent", "--location", "--max-redirs", "5",
            "--proto", "=https", "--proto-redir", "=https", "--noproxy", "*",
            "--connect-timeout", "10", "--max-time", if limit <= 65536 { "25" } else { "180" },
            "--max-filesize", &limit.to_string(), "--", url,
        ])
        .spawn().map_err(|e| format!("system curl: {e}"))?;
    use std::io::Read;
    let mut data = Vec::new();
    let read = match child.stdout.take() {
        Some(pipe) => pipe.take(limit as u64 + 1).read_to_end(&mut data).map(|_| ()),
        None => Err(io::Error::other("curl output pipe is unavailable")),
    };
    if read.is_err() || data.len() > limit {
        let _ = child.kill();
        let _ = child.wait();
        return Err(read.err().map_or_else(|| "release asset exceeds its size limit".into(), |e| e.to_string()));
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    if !status.success() { return Err(format!("download request failed ({status})")); }
    Ok(data)
}

fn local_absolute(p: &Path) -> bool {
    p.is_absolute() && matches!(p.components().next(), Some(Component::Prefix(prefix))
        if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
}

fn known_program_files(flags: KNOWN_FOLDER_FLAG) -> io::Result<PathBuf> {
    unsafe {
        let raw = SHGetKnownFolderPath(&FOLDERID_ProgramFilesX64, flags, None).map_err(io::Error::other)?;
        if raw.is_null() { return Err(io::Error::other("Windows did not return Program Files")); }
        let value = PathBuf::from(OsString::from_wide(raw.as_wide()));
        CoTaskMemFree(Some(raw.0.cast()));
        Ok(value)
    }
}

pub(super) fn protected_root() -> io::Result<PathBuf> {
    let current = known_program_files(KF_FLAG_DEFAULT)?;
    let default = known_program_files(KF_FLAG_DEFAULT_PATH)?;
    if !local_absolute(&current) || current != default {
        return Err(io::Error::other("Program Files is not the standard local Windows directory"));
    }
    for entry in current.ancestors() {
        let m = fs::symlink_metadata(entry)?;
        if !m.is_dir() || m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(io::Error::other("the protected download location is not a plain local directory"));
        }
    }
    Ok(current)
}

/// Only SYSTEM and Administrators can change this directory. Use exact, mapped file rights
/// (rather than GENERIC_READ/EXECUTE) so the stored DACL can be checked after reopening it.
const CACHE_SD: &str = "O:BAG:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;BU)";
const CACHE_DIR: &str = "ElevenRust-PackageCache";

const PACKAGE_LIMIT: u64 = 128 * 1024 * 1024;

struct LocalSd(windows_sys::Win32::Security::PSECURITY_DESCRIPTOR);
impl Drop for LocalSd {
    fn drop(&mut self) { unsafe { LocalFree(self.0); } }
}
fn expected_sd() -> io::Result<LocalSd> {
    let sddl: Vec<_> = CACHE_SD.encode_utf16().chain(Some(0)).collect();
    let mut sd = null_mut();
    if unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), SDDL_REVISION_1, &mut sd, null_mut()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(LocalSd(sd))
}

fn create_protected(path: &Path) -> io::Result<()> {
    let sd = expected_sd()?;
    let attrs = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd.0, bInheritHandle: 0 };
    let wide: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    if unsafe { CreateDirectoryW(wide.as_ptr(), &attrs) } == 0 { return Err(io::Error::last_os_error()); }
    Ok(())
}

/// An existing directory is not trusted merely because its name matches. Read its descriptor
/// from the opened non-reparse handle and compare the actual owner and every ACE with ours.
fn owned_cache_directory(dir: &fs::File) -> io::Result<()> {
    use std::{os::windows::io::AsRawHandle, slice};
    use windows_sys::Win32::Security::{
        Authorization::{GetSecurityInfo, SE_FILE_OBJECT}, ACE_HEADER, DACL_SECURITY_INFORMATION,
        EqualSid, GetAce, GetSecurityDescriptorControl, GetSecurityDescriptorDacl, GetSecurityDescriptorOwner,
        OWNER_SECURITY_INFORMATION, SE_DACL_PROTECTED,
    };
    let expected = expected_sd()?;
    let (mut owner, mut acl, mut descriptor) = (null_mut(), null_mut(), null_mut());
    let error = unsafe { GetSecurityInfo(dir.as_raw_handle(), SE_FILE_OBJECT,
        OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION, &mut owner, null_mut(), &mut acl, null_mut(), &mut descriptor) };
    if error != 0 { return Err(io::Error::from_raw_os_error(error as i32)); }
    let actual = LocalSd(descriptor);
    let (mut wanted_owner, mut wanted_acl) = (null_mut(), null_mut());
    let (mut present, mut defaulted, mut control, mut revision) = (0, 0, 0u16, 0);
    let reject = || io::Error::new(io::ErrorKind::PermissionDenied, "the update cache is not protected by ElevenRust's expected permissions");
    unsafe {
        if owner.is_null() || acl.is_null() || actual.0.is_null()
            || GetSecurityDescriptorOwner(expected.0, &mut wanted_owner, &mut defaulted) == 0 || wanted_owner.is_null()
            || EqualSid(owner, wanted_owner) == 0
            || GetSecurityDescriptorControl(actual.0, &mut control, &mut revision) == 0 || control & SE_DACL_PROTECTED == 0
            || GetSecurityDescriptorDacl(expected.0, &mut present, &mut wanted_acl, &mut defaulted) == 0
            || present == 0 || wanted_acl.is_null() || (*acl).AceCount != (*wanted_acl).AceCount {
            return Err(reject());
        }
        for index in 0..u32::from((*acl).AceCount) {
            let (mut left, mut right) = (null_mut(), null_mut());
            if GetAce(acl, index, &mut left) == 0 || GetAce(wanted_acl, index, &mut right) == 0 { return Err(reject()); }
            let (l, r) = ((*left.cast::<ACE_HEADER>()).AceSize, (*right.cast::<ACE_HEADER>()).AceSize);
            if l != r || slice::from_raw_parts(left.cast::<u8>(), usize::from(l)) != slice::from_raw_parts(right.cast::<u8>(), usize::from(r)) { return Err(reject()); }
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Eq, PartialEq, Ord, PartialOrd)]
struct Slot { version: [u64; 3], digest: String }
impl Slot {
    fn new(version: &str, digest: &str) -> io::Result<Self> {
        let unrecognized = || io::Error::other("invalid signed cache identity");
        let [a,b,c] = super::manifest::ver(version).and_then(|v| v.try_into().ok()).ok_or_else(unrecognized)?;
        if version != format!("v{a}.{b}.{c}") || digest.len() != 64 || !digest.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)) {
            return Err(unrecognized());
        }
        Ok(Self { version: [a,b,c], digest: digest.into() })
    }
    fn file_name(&self) -> String {
        let [a,b,c] = self.version;
        format!("ElevenRust-v{a}.{b}.{c}-{}.exe", self.digest)
    }
    fn parse(name: &str) -> Option<Self> {
        let (v,h) = name.strip_prefix("ElevenRust-")?.strip_suffix(".exe")?.split_once('-')?;
        Self::new(v, h).ok()
    }
}

struct Cache { root: PathBuf, path: PathBuf, _dir: fs::File }
impl Cache {
    fn open(create: bool) -> io::Result<Self> {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::*;
        let root = protected_root()?;
        let path = root.join(CACHE_DIR);
        if create { match create_protected(&path) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
            _ => {}
        } }
        let dir = fs::OpenOptions::new().access_mode(READ_CONTROL | FILE_READ_ATTRIBUTES)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE).open(&path)?;
        let m = dir.metadata()?;
        if !m.is_dir() || m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 { return Err(io::Error::other("unexpected cache directory type")); }
        owned_cache_directory(&dir)?;
        Ok(Self { root, path, _dir: dir })
    }
    fn package(&self, slot: &Slot) -> PathBuf { self.path.join(slot.file_name()) }

    /// An exclusive handle coordinates different launcher processes; no system task or global named mutex.
    fn publish_lock(&self) -> io::Result<fs::File> {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        let file = fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(self.path.join("publish.lock"))?;
        let m = file.metadata()?;
        if !m.is_file() || m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 { return Err(io::Error::other("invalid update lock")); }
        Ok(file)
    }

    // Exact recognized slot names in an ACL-verified directory establish an anti-rollback floor.
    // They are never sufficient to execute or reuse bytes: checked() requires a signed digest.
    fn check_floor(&self, candidate: &Slot) -> io::Result<Vec<Slot>> {
        let mut values = Vec::new();
        for entry in fs::read_dir(&self.path)? {
            let entry = entry?;
            let Some(slot) = entry.file_name().to_str().and_then(Slot::parse) else { continue };
            if slot.version > candidate.version || (slot.version == candidate.version && slot != *candidate) {
                return Err(io::Error::other("an equal or newer verified release was already staged with a different identity"));
            }
            values.push(slot);
        }
        Ok(values)
    }


    /// Keep a non-reparse file handle excluding other writers and renames while the bytes
    /// are checked. Restrict the MOTW read too: no streams or reparse points are followed.
    fn checked(&self, slot: &Slot) -> io::Result<(fs::File, Vec<u8>)> {
        use std::{io::Read as _, os::windows::fs::OpenOptionsExt};
        use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};
        let package = self.package(slot);
        let mut file = fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(&package)?;
        let m = file.metadata()?;
        if !m.is_file() || m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 || m.len() == 0 || m.len() > PACKAGE_LIMIT {
            return Err(io::Error::other("unexpected cache package type or size"));
        }
        let mut mark = package.as_os_str().to_owned(); mark.push(":Zone.Identifier");
        let mut zone = Vec::new();
        fs::File::open(PathBuf::from(mark))?.take(128).read_to_end(&mut zone)?;
        if zone != b"[ZoneTransfer]\r\nZoneId=3\r\n" { return Err(io::Error::other("cached package has no expected Internet-zone marker")); }
        let mut bytes = Vec::new();
        (&mut file).take(PACKAGE_LIMIT + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > PACKAGE_LIMIT || super::manifest::sha256_hex(&bytes) != slot.digest {
            return Err(io::Error::other("cached package does not match the signed release"));
        }
        Ok((file, bytes))
    }
}

/// Temporary files are built in a new owner-only-writable folder with the same ACL as the cache.
pub(super) fn fresh_directory(root: &Path) -> io::Result<PathBuf> {
    let seed = SystemTime::now().duration_since(UNIX_EPOCH).map_err(io::Error::other)?.as_nanos();
    for attempt in 0..8 {
        let path = root.join(format!("ElevenRust-Download-{}-{seed}-{attempt}", std::process::id()));
        match create_protected(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(io::ErrorKind::AlreadyExists, "could not reserve a staging folder"))
}

/// Preserve SmartScreen's normal Internet-zone treatment even though the file did not come from a browser.
/// Mark our own partial before the atomic publish. A filesystem without this capability never gets the EXE.
pub(super) fn mark_downloaded(partial: &Path) -> io::Result<()> {
    use std::io::Write as _;
    let mut stream = partial.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    let mut mark = fs::OpenOptions::new().write(true).create_new(true).open(PathBuf::from(stream))?;
    mark.write_all(b"[ZoneTransfer]\r\nZoneId=3\r\n")?;
    mark.sync_all()
}

/// Remove only recognizable owned cache files when the last component is removed. Locked
/// images and unrelated files stay untouched; never recursively remove a shared directory.
pub(super) fn clear_cache() -> io::Result<()> {
    let cache = match Cache::open(false) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        other => other?,
    };
    let guard = cache.publish_lock()?;
    for entry in fs::read_dir(&cache.path)? {
        let entry = entry?;
        let Some(slot) = entry.file_name().to_str().and_then(Slot::parse) else { continue };
        if cache.checked(&slot).is_ok() { let _ = fs::remove_file(cache.package(&slot)); }
    }
    let dir = cache.path.clone();
    drop(guard);
    let _ = fs::remove_file(dir.join("publish.lock"));
    drop(cache);
    let _ = fs::remove_dir(dir);
    Ok(())
}

/// Hold the validated cross-process cache directory handle while the transaction uses its fixed journal.
pub(super) fn with_transaction_root<T>(f: impl FnOnce(&Path, &Path) -> Result<T, String>) -> Result<T, String> {
    let cache = Cache::open(true).map_err(|e| e.to_string())?;
    f(&cache.root, &cache.path)
}

pub(super) fn cached_bytes(version: &str, digest: &str) -> Option<Vec<u8>> {
    let slot = Slot::new(version, digest).ok()?;
    let cache = Cache::open(false).ok()?;
    cache.check_floor(&slot).ok()?;
    cache.checked(&slot).ok().map(|(_, bytes)| bytes)
}

pub(super) fn save(installer: &super::download::VerifiedInstaller, digest: &str) -> io::Result<()> {
    let slot = Slot::new(installer.version(), digest)?;
    let cache = Cache::open(true)?;
    let _guard = cache.publish_lock()?;
    let slots = cache.check_floor(&slot)?;
    if cache.checked(&slot).is_err() {
        let stage = fresh_directory(&cache.root)?;
        let result = installer.save_into(&stage, mark_downloaded)
            .and_then(|file| move_staged(&file, &cache.package(&slot)).inspect_err(|_| { let _ = fs::remove_file(&file); }));
        let _ = fs::remove_dir(&stage); // never recursively remove unexpected files
        result?;
    }
    // Keep the current and preceding package, but never fail an update merely because Windows
    // still has an older installer mapped. A later successful check can clean it up.
    let previous = slots.iter().filter(|item| item.version < slot.version).map(|item| item.version).max();
    for old in slots {
        if previous.is_some_and(|floor| old.version < floor) {
            let p = cache.package(&old);
            if fs::symlink_metadata(&p).is_ok_and(|m| m.is_file() && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0) { let _ = fs::remove_file(p); }
        }
    }
    Ok(())
}

/// Stage and destination are on the same volume. Never edit an EXE in place.
fn move_staged(file: &Path, dest: &Path) -> io::Result<()> {
    use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH};
    let to_wide = |p: &Path| p.as_os_str().encode_wide().chain(Some(0)).collect::<Vec<_>>();
    let ok = unsafe { MoveFileExW(to_wide(file).as_ptr(), to_wide(dest).as_ptr(), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) };
    if ok != 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}


pub(super) fn open_verified(version: &str, digest: &str, hwnd: windows_sys::Win32::Foundation::HWND) -> io::Result<()> {
    use windows_sys::Win32::{Foundation::{HINSTANCE, HWND}, UI::WindowsAndMessaging::SW_SHOWNORMAL};
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(window: HWND, operation: *const u16, file: *const u16, args: *const u16, directory: *const u16, show: i32) -> HINSTANCE;
    }
    let open: Vec<_> = "open".encode_utf16().chain(Some(0)).collect();
    let cache = Cache::open(false)?;
    let slot = Slot::new(version, digest)?;
    let _guard = cache.publish_lock()?;
    cache.check_floor(&slot)?;
    let (_locked, bytes) = cache.checked(&slot)?;
    drop(bytes);
    let path: Vec<_> = cache.package(&slot).as_os_str().encode_wide().chain(Some(0)).collect();
    let cwd: Vec<_> = cache.path.as_os_str().encode_wide().chain(Some(0)).collect();
    // No runas/no-zone-checks flags, no command string, no installation switches. The installer
    // opens its normal UI; no startup or component configuration is changed by this action.
    let result = unsafe { ShellExecuteW(hwnd, open.as_ptr(), path.as_ptr(), std::ptr::null(), cwd.as_ptr(), SW_SHOWNORMAL) };
    if result as isize <= 32 { return Err(io::Error::other(format!("Windows did not open the update ({})", result as isize))); }
    Ok(())
}

#[cfg(test)]
mod cache_tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS;

    // Truly isolated fixture: no registration, Program Files, genuine installer execution, or GUI.
    fn fixture() -> Cache {
        let serial = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let path = std::env::temp_dir().join(format!("elevenrust-slot-test-{}-{serial}", std::process::id()));
        fs::create_dir(&path).unwrap();
        let dir = fs::OpenOptions::new().read(true).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(&path).unwrap();
        Cache { root: path.clone(), path, _dir: dir }
    }

    fn publish(cache: &Cache, version: &str, bytes: &[u8]) -> Slot {
        let slot = Slot::new(version, &super::super::manifest::sha256_hex(bytes)).unwrap();
        let src = cache.path.join("fixture.partial");
        fs::write(&src, bytes).unwrap();
        mark_downloaded(&src).unwrap();
        move_staged(&src, &cache.package(&slot)).unwrap();
        slot
    }

    #[test]
    fn locked_running_slot_does_not_block_two_successive_updates_or_allow_rollback() {
        let cache = fixture();
        let a = publish(&cache, "v0.8.9", b"old fixture bytes");
        let (running, _) = cache.checked(&a).unwrap(); // excludes writes/deletes, just like a running image
        let b = publish(&cache, "v0.8.10", b"updated fixture bytes");
        let (running_b, _) = cache.checked(&b).unwrap();
        let c = publish(&cache, "v0.8.11", b"yet another update");
        let (verified_c, bytes) = cache.checked(&c).unwrap();
        assert_eq!(bytes, b"yet another update");
        for stale in [&a, &b] { assert!(cache.check_floor(stale).is_err()); }
        assert!(cache.check_floor(&c).is_ok());
        let republished = Slot::new("v0.8.11", &"0".repeat(64)).unwrap();
        assert!(cache.check_floor(&republished).is_err());
        drop((running, running_b, verified_c));
        let dir = cache.path.clone(); drop(cache);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reused_bytes_need_matching_hash_and_internet_zone_and_only_one_writer() {
        let cache = fixture();
        let lock = cache.publish_lock().unwrap();
        assert!(cache.publish_lock().is_err());
        drop(lock);
        let slot = publish(&cache, "v7.12.2", b"verified fixture");
        let path = cache.package(&slot);
        assert!(cache.checked(&slot).is_ok());
        fs::write(&path, b"tampered fixture").unwrap();
        assert!(cache.checked(&slot).is_err());
        fs::write(&path, b"verified fixture").unwrap();
        let mut z = path.as_os_str().to_owned(); z.push(":Zone.Identifier");
        fs::remove_file(PathBuf::from(z)).unwrap();
        assert!(cache.checked(&slot).is_err());
        let dir = cache.path.clone(); drop(cache);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_our_canonical_cache_names_participate() {
        let digest = "a".repeat(64);
        let canonical = Slot::new("v1.2.3", &digest).unwrap();
        assert_eq!(Slot::parse(&canonical.file_name()), Some(canonical));
        for v in ["1.2.3", "v1.02.3", "../v1.2.3", "v1.2.3-rc.1"] { assert!(Slot::new(v, &digest).is_err()); }
        assert!(Slot::new("v1.2.3", &digest.to_uppercase()).is_err());
        assert!(Slot::parse("another-app.exe").is_none());
    }
}
