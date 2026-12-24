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
            "--disable", "--fail", "--silent", "--location", "--max-redirs", "5",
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

fn protected_root() -> io::Result<PathBuf> {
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

/// A new protected directory, created atomically with the expected owner and inherited permissions for its contents.
/// Users may read the finished artifact but cannot change it or its staging file.
fn fresh_directory(root: &Path) -> io::Result<PathBuf> {
    let seed = SystemTime::now().duration_since(UNIX_EPOCH).map_err(io::Error::other)?.as_nanos();
    let sddl: Vec<u16> = "O:BAG:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;GRGX;;;BU)".encode_utf16().chain(Some(0)).collect();
    let mut sd = null_mut();
    if unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), SDDL_REVISION_1, &mut sd, null_mut()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let attrs = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd, bInheritHandle: 0 };
    let result = (|| {
        for attempt in 0..8 {
            let path = root.join(format!("ElevenRust-Download-{}-{seed}-{attempt}", std::process::id()));
            let wide: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
            if unsafe { CreateDirectoryW(wide.as_ptr(), &attrs) } != 0 { return Ok(path); }
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::AlreadyExists { return Err(error); }
        }
        Err(io::Error::new(io::ErrorKind::AlreadyExists, "could not reserve a unique download folder"))
    })();
    unsafe { LocalFree(sd); }
    result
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

pub(super) fn save(installer: &super::download::VerifiedInstaller) -> io::Result<PathBuf> {
    let dir = fresh_directory(&protected_root()?)?;
    installer.save_into(&dir, mark_downloaded).inspect_err(|_| {
        // Never remove a directory recursively: on interrupted or unusual I/O, preserve anything unexpected.
        let _ = fs::remove_dir(&dir);
    })
}
