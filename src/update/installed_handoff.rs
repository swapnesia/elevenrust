//! Verified launch handoff for the protected, already installed ElevenRust wizard.
use sha2::{Digest, Sha256};
use std::{
    fs::{File, OpenOptions},
    io::{self, Read},
    os::windows::{ffi::OsStrExt, fs::{MetadataExt, OpenOptionsExt}},
    path::{Component, Path, PathBuf},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WAIT_TIMEOUT},
    Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE},
    System::Threading::{GetProcessId, WaitForSingleObject},
    UI::{
        Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
        WindowsAndMessaging::{EnumWindows, GetClassNameW, GetPropW, GetWindowThreadProcessId, SW_SHOWNORMAL},
    },
};

pub(super) const READY_PROPERTY: &str = "ElevenRust.InstalledUpdate.Ready";
const MAX_EXE: u64 = 128 * 1024 * 1024;

pub(super) struct PinnedImage {
    path: PathBuf,
    _parent: File,
    _image: File,
}

fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> { s.as_ref().encode_wide().chain([0]).collect() }

impl PinnedImage {
    pub(super) fn path(&self) -> &Path { &self.path }
}

pub(super) fn lock_verified_image(root: &Path, relative: &Path, digest: &str) -> io::Result<PinnedImage> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "the installed executable could not be verified");
    let mut parts = relative.components();
    if !root.is_absolute() || !matches!(
        (parts.next(), parts.next(), parts.next()),
        (Some(Component::Normal(_)), Some(Component::Normal(_)), None)
    ) { return Err(invalid()); }
    let path = root.join(relative);
    // Keep the non-reparse directory and verified file fixed until the child has started.
    let parent = OpenOptions::new().read(true).share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path.parent().ok_or_else(invalid)?)?;
    let meta = parent.metadata()?;
    if !meta.is_dir() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 { return Err(invalid()); }
    let mut image = OpenOptions::new().read(true).share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(&path)?;
    let meta = image.metadata()?;
    if !meta.is_file() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || meta.len() == 0 || meta.len() > MAX_EXE { return Err(invalid()); }
    let mut hashing = Sha256::new();
    let mut buf = [0; 64 * 1024];
    let mut read = 0;
    loop {
        let n = image.read(&mut buf)?;
        if n == 0 { break; }
        read += n as u64;
        if read > MAX_EXE { return Err(invalid()); }
        hashing.update(&buf[..n]);
    }
    if read != meta.len() || format!("{:x}", hashing.finalize()) != digest { return Err(invalid()); }
    Ok(PinnedImage { path, _parent: parent, _image: image })
}

struct Child(HANDLE);
impl Drop for Child { fn drop(&mut self) { unsafe { CloseHandle(self.0); } } }

fn ready(pid: u32) -> bool {
    struct State { pid: u32, name: Vec<u16>, found: bool }
    unsafe extern "system" fn find(window: HWND, param: LPARAM) -> i32 {
        unsafe {
            let state = &mut *(param as *mut State);
            let mut pid = 0u32;
            let mut class = [0u16; 20];
            GetWindowThreadProcessId(window, &mut pid);
            if state.pid == pid {
                let len = GetClassNameW(window, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
                if class[..len].iter().copied().eq("WinRust".encode_utf16()) && !GetPropW(window, state.name.as_ptr()).is_null() {
                    state.found = true;
                    return 0;
                }
            }
            1
        }
    }
    let mut state = State { pid, name: wide(READY_PROPERTY), found: false };
    unsafe { EnumWindows(Some(find), (&mut state as *mut State) as LPARAM); }
    state.found
}

pub(super) fn open_when_ready(image: &PinnedImage, argument: &str, owner: HWND) -> io::Result<()> {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    struct Com;
    impl Drop for Com { fn drop(&mut self) { unsafe { CoUninitialize(); } } }
    let _com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok().map(|_| Com).map_err(io::Error::other)?;
    let file = wide(image.path());
    let directory = wide(image.path().parent().ok_or_else(|| io::Error::other("installer path has no directory"))?);
    let verb = wide("open");
    let parameter = wide(argument);
    // Use the ordinary Windows Open verb. Keep zone/policy checks and any standard Windows
    // consent or warning; do not use runas, a command string, or flags that suppress warnings.
    let mut exec = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_NOCLOSEPROCESS,
        hwnd: owner, lpVerb: verb.as_ptr(), lpFile: file.as_ptr(), lpParameters: parameter.as_ptr(),
        lpDirectory: directory.as_ptr(), nShow: SW_SHOWNORMAL,
        ..unsafe { std::mem::zeroed() }
    };
    if unsafe { ShellExecuteExW(&mut exec) } == 0 { return Err(io::Error::last_os_error()); }
    if exec.hProcess.is_null() { return Err(io::Error::other("Windows returned no new launcher process")); }
    let child = Child(exec.hProcess);
    let pid = unsafe { GetProcessId(child.0) };
    if pid == 0 { return Err(io::Error::last_os_error()); }
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(3) {
        if unsafe { WaitForSingleObject(child.0, 40) } != WAIT_TIMEOUT {
            return Err(io::Error::other("the new launcher exited before becoming ready"));
        }
        if ready(pid) { return Ok(()); }
    }
    Err(io::Error::new(io::ErrorKind::TimedOut, "the new launcher did not become ready"))
}
