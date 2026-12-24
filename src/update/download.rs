//! Read-only release verification for the installer's download button. This module has no update/apply hooks.
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

use ed25519_dalek::VerifyingKey;
use super::manifest::{sha256_hex, unhex, ver, verify};

pub(crate) const BASE: &str = "https://github.com/swapnesia/elevenrust/releases";
const SIGNED_ASSET: &str = "WinRust.exe";
const SAVED_NAME: &str = "ElevenRust-Desktop-x64.exe";
const MANIFEST_LIMIT: usize = 64 * 1024;
const SIGNATURE_LIMIT: usize = 1024;
const INSTALLER_LIMIT: usize = 128 * 1024 * 1024;
const PLUGIN_LIMIT: usize = 64 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum DownloadError {
    Unconfigured,
    Failure(String),
}

pub(crate) struct VerifiedInstaller {
    version: String,
    bytes: Vec<u8>,
}

impl VerifiedInstaller {
    pub(crate) fn version(&self) -> &str { &self.version }

    /// The caller creates a new protected directory. Publish one name only after the complete file is flushed and marked.
    pub(crate) fn save_into(&self, dir: &Path, mark: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<PathBuf> {
        let partial = dir.join("installer.partial");
        let dest = dir.join(SAVED_NAME);
        let mut file = OpenOptions::new().write(true).create_new(true).open(&partial)?;
        let result = file.write_all(&self.bytes).and_then(|()| file.sync_all());
        drop(file);
        if let Err(e) = result.and_then(|()| mark(&partial)).and_then(|()| publish_without_replacing(&partial, &dest)) {
            // Delete only the file created above, never an existing target or other directory contents.
            let _ = fs::remove_file(&partial);
            return Err(e);
        }
        Ok(dest)
    }
}

#[cfg(windows)]
fn publish_without_replacing(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileW;
    let wide = |p: &Path| p.as_os_str().encode_wide().chain(Some(0)).collect::<Vec<_>>();
    // Unlike std::fs::rename on Windows, MoveFileW cannot replace an existing destination.
    if unsafe { MoveFileW(wide(from).as_ptr(), wide(to).as_ptr()) } == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

#[cfg(not(windows))]
fn publish_without_replacing(from: &Path, to: &Path) -> io::Result<()> {
    fs::hard_link(from, to)?;
    fs::remove_file(from)
}

/// An absent, malformed or unusable build-time key must not trigger an HTTP request.
pub(crate) fn usable_key(key: &str) -> bool {
    let bytes: Option<[u8; 32]> = unhex(key.trim()).and_then(|k| k.try_into().ok());
    bytes.and_then(|k| VerifyingKey::from_bytes(&k).ok()).is_some_and(|k| !k.is_weak())
}

/// Canonical numeric release tags are also the path segment for the release asset.
fn stable_version(tag: &str) -> Option<Vec<u64>> {
    let parsed = ver(tag)?;
    match parsed.as_slice() {
        [major, minor, patch] if tag == format!("v{major}.{minor}.{patch}") => Some(parsed),
        _ => None,
    }
}

fn x64_pe(data: &[u8]) -> bool {
    let Some(raw) = data.get(60..64).and_then(|b| <[u8; 4]>::try_from(b).ok()) else { return false };
    let at = u32::from_le_bytes(raw) as usize;
    data.starts_with(b"MZ") && at >= 64 && data.get(at..at.saturating_add(26)).is_some_and(|header| {
        header.starts_with(b"PE\0\0") && header[4..6] == 0x8664u16.to_le_bytes() && header[24..26] == 0x020bu16.to_le_bytes()
    })
}

pub(crate) fn latest(
    current: &str,
    key: &str,
    mut fetch: impl FnMut(&str, usize) -> Result<Vec<u8>, String>,
) -> Result<Option<VerifiedInstaller>, DownloadError> {
    if !usable_key(key) { return Err(DownloadError::Unconfigured); }
    let err = |text: &str| DownloadError::Failure(text.into());
    let own = stable_version(current).ok_or_else(|| err("invalid local release version"))?;
    let mut get = |relative: &str, limit: usize| {
        let data = fetch(&format!("{BASE}/{relative}"), limit).map_err(DownloadError::Failure)?;
        if data.len() > limit { return Err(err("release asset exceeds its size limit")); }
        Ok(data)
    };
    let manifest = get("latest/download/manifest.txt", MANIFEST_LIMIT)?;
    let sig = get("latest/download/manifest.sig", SIGNATURE_LIMIT)?;
    let sig = std::str::from_utf8(&sig).map_err(|_| err("manifest signature is not UTF-8"))?;
    let signed = verify(&manifest, sig, key).map_err(DownloadError::Failure)?;
    let version = stable_version(&signed.version).ok_or_else(|| err("invalid signed release version"))?;
    if version <= own { return Ok(None); }

    let mut candidates = signed.files.iter().filter(|(_, name)| name.eq_ignore_ascii_case(SIGNED_ASSET));
    let Some((hash, _)) = candidates.next().filter(|(_, name)| name == SIGNED_ASSET) else {
        return Err(err("the signed manifest does not name WinRust.exe"));
    };
    if candidates.next().is_some() { return Err(err("the signed manifest names the installer more than once")); }
    let bytes = get(&format!("download/{}/{SIGNED_ASSET}", signed.version), INSTALLER_LIMIT)?;
    if &sha256_hex(&bytes) != hash { return Err(err("installer SHA-256 does not match the signed manifest")); }
    if !x64_pe(&bytes) { return Err(err("the release asset is not a Windows x64 executable")); }
    Ok(Some(VerifiedInstaller { version: signed.version, bytes }))
}

/// Only the legacy updater uses this map. Never accept a second owner, a query or an arbitrary URL there.
pub(crate) fn legacy_limit(url: &str) -> Option<usize> {
    let route = url.strip_prefix(BASE)?.strip_prefix('/')?;
    match route {
        "latest/download/manifest.txt" => Some(MANIFEST_LIMIT),
        "latest/download/manifest.sig" => Some(SIGNATURE_LIMIT),
        _ => {
            let (tag, name) = route.strip_prefix("download/")?.split_once('/')?;
            ver(tag)?;
            if name.contains("..") || !name.to_ascii_lowercase().ends_with(".exe")
                || !name.bytes().all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c)) {
                return None;
            }
            Some(if name.eq_ignore_ascii_case(SIGNED_ASSET) { INSTALLER_LIMIT } else { PLUGIN_LIMIT })
        }
    }
}
