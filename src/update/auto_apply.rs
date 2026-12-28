//! User-initiated-only application of a verified public release. No installer actions,
//! child processes, services, registrations, restarts, or changes to plugin settings.
use super::*;
use std::{io::{ErrorKind, Read}, os::windows::fs::MetadataExt};
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

const LAUNCHER: &str = r"WinRust\WinRust.exe";
const VERSION: &str = r"WinRust\version.txt";
const ARP_SUBKEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\WinRust";
const FILE_LIMIT: u64 = 128 * 1024 * 1024;

pub(crate) static AUTO_WRITING: AtomicBool = AtomicBool::new(false);
struct Writing;
impl Writing {
    fn begin() -> Self { AUTO_WRITING.store(true, Relaxed); Self }
}
impl Drop for Writing {
    fn drop(&mut self) { AUTO_WRITING.store(false, Relaxed); }
}

pub(crate) enum InteractiveRelease {
    NoUpdate,
    Unsupported,
    Available(SavedRelease),
    Current(SavedRelease),
    Applied(SavedRelease),
}

/// Normal setup already entered through its requireAdministrator Windows manifest. No
/// fallback elevation or task is created if Windows has not granted those rights.
pub(crate) fn interactive_release(on_verified: impl FnOnce(&str, &str)) -> Result<InteractiveRelease, DownloadError> {
    if !download::usable_key(KEY) { return Err(DownloadError::Unconfigured); }
    let _lock = UpdateLock::acquire().ok_or_else(|| failure("an ElevenRust update is already running"))?;
    let root = download_win::protected_root().map_err(|e| failure(e.to_string()))?;
    let registered = launcher_registered(&root);
    if !registered {
        if root.join(LAUNCHER).exists() { return Err(failure("existing launcher ownership could not be verified")); }
        // No managed desktop installation: retain the setup choices, never perform a fresh install.
        return download_release().map(|r| r.map_or(InteractiveRelease::NoUpdate, InteractiveRelease::Available));
    }
    if !i18n::proc::elevated() { return Err(failure("Windows elevation is required to update this installed desktop")); }
    download_win::with_transaction_root(|root, work| check_managed(root, work, on_verified)).map_err(failure)
}

fn failure(value: impl Into<String>) -> DownloadError { DownloadError::Failure(value.into()) }

fn launcher_registered(root: &Path) -> bool {
    engine::launcher_registered(&root.join(LAUNCHER), |field| machine_string(ARP_SUBKEY, field))
}

fn canonical_version(s: &str) -> Option<[u64; 3]> {
    let [major, minor, patch] = ver(s)?.try_into().ok()?;
    (format!("v{major}.{minor}.{patch}") == s).then_some([major, minor, patch])
}

pub(crate) const RESUME_INSTALLED_ARG: &str = "--resume-installed-update";

fn marker_matches(root: &Path, expected: &str) -> bool {
    read_member(&root.join(VERSION), 128).ok().flatten()
        .is_some_and(|bytes| std::str::from_utf8(&bytes).is_ok_and(|text| text.trim() == expected))
}

/// Accept the one-shot startup flag only in the managed canonical executable after the version commits.
pub(crate) fn is_resumed_installed_launcher() -> bool {
    let Ok(root) = download_win::protected_root() else { return false; };
    if !launcher_registered(&root) || !marker_matches(&root, current()) { return false; }
    let exe = root.join(LAUNCHER);
    member_exists(&exe, FILE_LIMIT).ok() == Some(true)
        && std::env::current_exe().ok().and_then(|p| p.canonicalize().ok())
            .zip(exe.canonicalize().ok()).is_some_and(|(me, installed)| me == installed)
}

/// Replace only the old installer window after a fresh verified update; no component or session is closed here.
pub(crate) fn reopen_installed(release: &SavedRelease, owner: HWND) -> Result<(), String> {
    if !canonical_version(&release.version).zip(canonical_version(current())).is_some_and(|(new, old)| new > old) {
        return Err("the verified launcher is not newer than this window".into());
    }
    let lock = UpdateLock::acquire().ok_or("another ElevenRust update is still running")?;
    let root = download_win::protected_root().map_err(|e| e.to_string())?;
    if !launcher_registered(&root) || !marker_matches(&root, &release.version) {
        return Err("the installed launcher version is no longer current".into());
    }
    let image = installed_handoff::lock_verified_image(&root, Path::new(LAUNCHER), &release.digest)
        .map_err(|e| e.to_string())?;
    drop(lock);
    installed_handoff::open_when_ready(&image, RESUME_INSTALLED_ARG, owner).map_err(|e| e.to_string())
}

/// Fixed destinations from the installer, relative to the real protected Program Files directory.
/// The journal never gets to name an arbitrary path. All plugin siblings remain optional here.
fn owned_paths() -> Result<Vec<(&'static str, PathBuf)>, String> {
    let base = program_files();
    let mut list = vec![("ElevenRust.exe", PathBuf::from(LAUNCHER))];
    for &(name, _) in &PAYLOAD {
        for path in targets(name) {
            let relative = path.strip_prefix(&base).map_err(|_| "payload destination is outside Program Files")?;
            if relative.components().count() != 2 { return Err("unexpected payload destination".into()); }
            list.push((name, relative.to_owned()));
        }
    }
    Ok(list)
}

fn ordinary(meta: &fs::Metadata) -> bool { meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0 }

/// Inspect only real files in their real installation folder, never follow junctions or streams.
fn member_exists(path: &Path, limit: u64) -> Result<bool, String> {
    let err = |e: std::io::Error| format!("{}: {e}", path.display());
    let Some(parent) = path.parent() else { return Err("no component directory".into()); };
    let m = match fs::symlink_metadata(parent) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
        other => other.map_err(err)?,
    };
    if !m.is_dir() || !ordinary(&m) { return Err(format!("{}: invalid component directory", parent.display())); }
    let m = match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
        other => other.map_err(err)?,
    };
    if !m.is_file() || !ordinary(&m) || m.len() > limit { return Err(format!("{}: invalid component file", path.display())); }
    Ok(true)
}

fn read_member(path: &Path, limit: u64) -> Result<Option<Vec<u8>>, String> {
    if !member_exists(path, limit)? { return Ok(None); }
    let err = |e: std::io::Error| format!("{}: {e}", path.display());
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
    let file = fs::OpenOptions::new().read(true).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(path).map_err(err)?;
    let fm = file.metadata().map_err(err)?;
    if !fm.is_file() || !ordinary(&fm) { return Err(format!("{}: invalid component handle", path.display())); }
    let mut data = Vec::new();
    file.take(limit + 1).read_to_end(&mut data).map_err(err)?;
    if data.len() as u64 > limit { return Err(format!("{}: component exceeds its limit", path.display())); }
    Ok(Some(data))
}

const JOURNAL_PREFIX: &str = "InteractiveTransaction-";
fn prior_journals(cache: &Path) -> Result<Vec<PathBuf>, String> {
    let mut journals = vec![];
    for ent in fs::read_dir(cache).map_err(|e| e.to_string())? {
        let ent = ent.map_err(|e| e.to_string())?;
        let named = ent.file_name().to_str().and_then(|name| name.strip_prefix(JOURNAL_PREFIX))
            .and_then(|suffix| suffix.split_once('-'))
            .is_some_and(|(pid, serial)| pid.parse::<u32>().is_ok_and(|n| n.to_string() == pid)
                && serial.parse::<u128>().is_ok_and(|n| n.to_string() == serial));
        if named { journals.push(ent.path()); }
        if journals.len() > 128 { return Err("too many update journals; recovery data was kept".into()); }
    }
    journals.sort();
    Ok(journals)
}

fn check_managed(root: &Path, cache: &Path, on_verified: impl FnOnce(&str, &str)) -> Result<InteractiveRelease, String> {
    let paths = owned_paths()?;
    let allowed: Vec<_> = paths.iter().map(|(_, p)| p.clone()).chain([PathBuf::from(VERSION)]).collect();
    let deferred = {
        let _writing = Writing::begin();
        let mut retained = 0;
        for journal in prior_journals(cache)? {
            if transaction::recover_deferred(root, &journal, &allowed)? { retained += 1; }
        }
        retained
    };
    let marker = read_member(&root.join(VERSION), 128)?.ok_or("installed ElevenRust version marker is missing; use setup to repair the installation")?;
    let installed = std::str::from_utf8(&marker).map_err(|_| "invalid installed version marker")?.trim();
    let installed_version = canonical_version(installed).ok_or("invalid installed version marker")?;
    let running_version = canonical_version(current()).ok_or("invalid running launcher version")?;
    let lowest = if installed_version >= running_version { installed } else { current() };
    let floor = installed_version.max(running_version);
    // Recovery precedes the check above. A missing registered executable now is not a fresh install.
    if !member_exists(&root.join(LAUNCHER), FILE_LIMIT)? { return Err("installed ElevenRust launcher is missing".into()); }

    let transport = CurlTransport;
    let package = download::latest_cached_for_floor(lowest, true, KEY,
        |url, max| transport.fetch_bytes(url, max), download_win::cached_bytes)
        .map_err(|e| match e { DownloadError::Failure(s) => s, DownloadError::Unconfigured => "signed channel is not configured".into() })?;
    let Some(package) = package else { return Ok(InteractiveRelease::NoUpdate); };
    let candidate = canonical_version(package.version()).ok_or("invalid signed release version")?;
    if candidate < floor { return Err("signed release is older than the installed launcher".into()); }
    let expected: Vec<_> = PAYLOAD.iter().map(|(name, _)| *name).collect();
    let payload = bundle::parse(package.bytes(), package.version(), &expected)?;
    let digest = package.digest();
    if payload.is_none() && (candidate <= floor || canonical_version(current()).is_some_and(|v| candidate <= v)) {
        return Ok(InteractiveRelease::Unsupported);
    }
    // Save once in the protected verified cache. It enforces the cross-launch version+hash floor
    // independent of the version marker and preserves Internet-zone marking of the launcher package.
    download_win::save(&package, &digest).map_err(|e| e.to_string())?;
    let Some(payload) = payload else {
        return Ok(InteractiveRelease::Available(SavedRelease { version: package.version().into(), digest }));
    };
    on_verified(installed, package.version());

    let actions = bundle::plan(&payload, package.bytes(), package.version(), PathBuf::from(VERSION), &marker, paths, |name, relative| {
        let dest = root.join(relative);
        if name == "wintools.exe" && !engine::wintools_registered(&dest, installed_wintools_debugger) {
            return Ok(None); // an unrelated same-named file without a known machine integration
        }
        read_member(&dest, FILE_LIMIT)
    })?;
    if actions.is_empty() {
        return Ok(InteractiveRelease::Current(SavedRelease { version: package.version().into(), digest }));
    }
    if deferred >= 16 { return Err("restart ElevenRust to finish cleaning previous update files".into()); }
    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e| e.to_string())?.as_nanos();
    let journal = cache.join(format!("{JOURNAL_PREFIX}{}-{seed}", std::process::id()));
    let _writing = Writing::begin();
    transaction::apply_with_stage(root, &journal, &actions, &allowed, |relative, stage| {
        if relative == Path::new(LAUNCHER) { download_win::mark_downloaded(stage) } else { Ok(()) }
    })?;
    Ok(InteractiveRelease::Applied(SavedRelease { version: package.version().into(), digest }))
}
