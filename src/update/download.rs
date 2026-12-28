//! Read-only release verification for the installer's download button. This module has no update/apply hooks.
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

use ed25519_dalek::VerifyingKey;
use super::manifest::{sha256_hex, unhex, ver, verify};

pub(crate) const BASE: &str = "https://github.com/swapnesia/elevenrust/releases";
const SIGNED_ASSET: &str = "ElevenRust.exe";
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
    digest: String,
    bytes: Vec<u8>,
}

impl VerifiedInstaller {
    pub(crate) fn version(&self) -> &str { &self.version }

    pub(crate) fn digest(&self) -> String { self.digest.clone() }

    pub(crate) fn bytes(&self) -> &[u8] { &self.bytes }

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
    if tag.len() > 63 { return None; }
    let parsed = ver(tag)?;
    match parsed.as_slice() {
        [major, minor, patch] if tag == format!("v{major}.{minor}.{patch}") => Some(parsed),
        _ => None,
    }
}

pub(super) fn x64_pe(data: &[u8]) -> bool {
    let Some(raw) = data.get(60..64).and_then(|b| <[u8; 4]>::try_from(b).ok()) else { return false };
    let at = u32::from_le_bytes(raw) as usize;
    data.starts_with(b"MZ") && at >= 64 && data.get(at..at.saturating_add(26)).is_some_and(|header| {
        header.starts_with(b"PE\0\0") && header[4..6] == 0x8664u16.to_le_bytes() && header[24..26] == 0x020bu16.to_le_bytes()
    })
}

const RELEASES_API: &str = "https://api.github.com/repos/swapnesia/elevenrust/releases";
const PAGE_SIZE: usize = 30;
const PAGE_LIMIT: usize = 8;
const METADATA_LIMIT: usize = 2 * 1024 * 1024;

fn fail(message: &str) -> DownloadError { DownloadError::Failure(message.into()) }

fn candidate(release: &serde_json::Value) -> Option<(&str, Vec<u64>)> {
    // GitHub's JSON is discovery only. Never trust a display name, body, digest or URL supplied by it.
    if release.get("draft")?.as_bool()? || release.get("prerelease")?.as_bool()? { return None; }
    let tag = release.get("tag_name")?.as_str()?;
    let version = stable_version(tag)?;
    let assets = release.get("assets")?.as_array()?;
    for wanted in ["manifest.txt", "manifest.sig", SIGNED_ASSET] {
        let mut matches = assets.iter().filter(|a| a["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(wanted)));
        let asset = matches.next()?;
        if asset["name"] != wanted || asset["state"] != "uploaded" || matches.next().is_some() {
            return None;
        }
    }
    Some((tag, version))
}

#[cfg(test)]
pub(crate) fn latest(
    current: &str, key: &str, fetch: impl FnMut(&str, usize) -> Result<Vec<u8>, String>,
) -> Result<Option<VerifiedInstaller>, DownloadError> {
    latest_cached(current, key, fetch, |_, _| None)
}

pub(crate) fn latest_cached(
    current: &str,
    key: &str,
    fetch: impl FnMut(&str, usize) -> Result<Vec<u8>, String>,
    load_cached: impl FnMut(&str, &str) -> Option<Vec<u8>>,
) -> Result<Option<VerifiedInstaller>, DownloadError> {
    latest_cached_for_floor(current, false, key, fetch, load_cached)
}

/// For an installed desktop, also re-verify the installed tag when it is the latest:
/// older setup versions may have written the launcher marker without refreshing every component.
pub(crate) fn latest_cached_for_floor(
    current: &str,
    include_equal: bool,
    key: &str,
    mut fetch: impl FnMut(&str, usize) -> Result<Vec<u8>, String>,
    mut load_cached: impl FnMut(&str, &str) -> Option<Vec<u8>>,
) -> Result<Option<VerifiedInstaller>, DownloadError> {
    if !usable_key(key) { return Err(DownloadError::Unconfigured); }
    let own = stable_version(current).ok_or_else(|| fail("invalid local release version"))?;
    let mut get = |url: &str, limit: usize| {
        let data = fetch(url, limit).map_err(DownloadError::Failure)?;
        if data.len() > limit { return Err(fail("release data exceeds its size limit")); }
        Ok(data)
    };

    // Follow stable releases only, even when a prerelease uses a numeric tag.
    // Consult a bounded recent window instead of fetching an unlimited archive at every launch.
    let mut floor = own;
    let mut tag = None;
    for page in 1..=PAGE_LIMIT {
        let url = format!("{RELEASES_API}?per_page={PAGE_SIZE}&page={page}");
        let bytes = get(&url, METADATA_LIMIT)?;
        let entries: Vec<serde_json::Value> = serde_json::from_slice(&bytes)
            .map_err(|_| fail("invalid GitHub releases response"))?;
        if entries.len() > PAGE_SIZE { return Err(fail("invalid GitHub releases page size")); }
        for (name, version) in entries.iter().filter_map(candidate) {
            if version > floor || (include_equal && tag.is_none() && version == floor) {
                floor = version;
                tag = Some(name.to_owned());
            }
        }
        if entries.len() < PAGE_SIZE { break; }
    }
    let Some(tag) = tag else { return Ok(None) };
    let base = format!("{BASE}/download/{tag}");
    let manifest = get(&format!("{base}/manifest.txt"), MANIFEST_LIMIT)?;
    let sig = get(&format!("{base}/manifest.sig"), SIGNATURE_LIMIT)?;
    let sig = std::str::from_utf8(&sig).map_err(|_| fail("manifest signature is not UTF-8"))?;
    let signed = verify(&manifest, sig, key).map_err(DownloadError::Failure)?;
    if signed.version != tag { return Err(fail("the signed version does not match the release tag")); }

    let mut candidates = signed.files.iter().filter(|(_, name)| name.eq_ignore_ascii_case(SIGNED_ASSET));
    let Some((hash, _)) = candidates.next().filter(|(_, name)| name == SIGNED_ASSET) else {
        return Err(fail("the signed manifest does not name ElevenRust.exe"));
    };
    if candidates.next().is_some() { return Err(fail("the signed manifest names the installer more than once")); }
    let verified = |bytes| VerifiedInstaller { version: tag.clone(), digest: hash.clone(), bytes };
    // The cache is just a source of bytes: re-authorize it against the freshly signed manifest.
    if let Some(bytes) = load_cached(&tag, hash) {
        if bytes.len() <= INSTALLER_LIMIT && x64_pe(&bytes) && &sha256_hex(&bytes) == hash {
            return Ok(Some(verified(bytes)));
        }
    }
    let bytes = get(&format!("{base}/{SIGNED_ASSET}"), INSTALLER_LIMIT)?;
    if &sha256_hex(&bytes) != hash { return Err(fail("installer SHA-256 does not match the signed manifest")); }
    if !x64_pe(&bytes) { return Err(fail("the release asset is not a Windows x64 executable")); }
    Ok(Some(verified(bytes)))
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
            Some(if name.eq_ignore_ascii_case("WinRust.exe") { INSTALLER_LIMIT } else { PLUGIN_LIMIT })
        }
    }
}
