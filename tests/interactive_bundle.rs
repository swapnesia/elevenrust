//! Tests the signed release -> verified payload boundary using only synthetic files.
#[allow(dead_code)]
#[path = "../src/update/manifest.rs"]
mod manifest;
#[allow(dead_code)]
#[path = "../src/update/download.rs"]
mod download;
#[allow(dead_code)]
#[path = "../src/update/bundle.rs"]
mod bundle;
#[allow(dead_code)]
#[path = "../src/update/transaction.rs"]
mod transaction;

use ed25519_dalek::{Signer, SigningKey};
use manifest::{hex, sha256_hex};
use std::{collections::BTreeMap, fs, path::PathBuf};

const FEED: &str = "https://api.github.com/repos/swapnesia/elevenrust/releases?per_page=30&page=1";
const TAG: &str = "v0.8.15";

fn expected_names() -> Vec<&'static str> {
    include_str!("../payload.txt")
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.split_once('='))
        .map(|(name, _source_path)| name.trim())
        .collect()
}

// Only the headers that the production parser reads, plus a distinct marker byte.
// These are not runnable Windows binaries.
fn fake_pe(marker: u8) -> Vec<u8> {
    let mut pe = vec![marker; 256];
    pe[..2].copy_from_slice(b"MZ");
    pe[60..64].copy_from_slice(&64u32.to_le_bytes());
    pe[64..68].copy_from_slice(b"PE\0\0");
    pe[68..70].copy_from_slice(&0x8664u16.to_le_bytes());
    pe[88..90].copy_from_slice(&0x020bu16.to_le_bytes());
    pe
}

fn bundle_bytes(version: &str, content: &BTreeMap<&str, Vec<u8>>) -> Vec<u8> {
    let mut bytes = fake_pe(0x11);
    let mut index = format!("elevenrust-payload 1\nversion {version}\n");
    for (name, image) in content {
        index.push_str(&format!("{name}\t{}\t{}\t{}\n", bytes.len(), image.len(), sha256_hex(image)));
        bytes.extend_from_slice(image);
    }
    let index_len: u32 = index.len().try_into().unwrap();
    bytes.extend_from_slice(index.as_bytes());
    bytes.extend_from_slice(&index_len.to_le_bytes());
    bytes.extend_from_slice(b"ELEVENRUSTINDEX1");
    bytes
}

fn test_payload() -> BTreeMap<&'static str, Vec<u8>> {
    expected_names().into_iter().enumerate().map(|(i, name)| (name, fake_pe(0x20 + i as u8))).collect()
}

struct Feed {
    key: String,
    manifest: Vec<u8>,
    signature: Vec<u8>,
    asset: Vec<u8>,
}

impl Feed {
    fn signed(asset: Vec<u8>) -> Self {
        // A deterministic test key only; not a production credential.
        let signer = SigningKey::from_bytes(&[29; 32]);
        let manifest = format!("winrust-manifest 1\nversion {TAG}\n{} ElevenRust.exe\n", sha256_hex(&asset)).into_bytes();
        Self {
            key: hex(signer.verifying_key().as_bytes()),
            signature: hex(&signer.sign(&manifest).to_bytes()).into_bytes(),
            manifest,
            asset,
        }
    }

    fn read(&self, url: &str, limit: usize) -> Result<Vec<u8>, String> {
        let endpoint = |name| format!("{}/download/{TAG}/{name}", download::BASE);
        let data = if url == FEED {
            serde_json::to_vec(&[serde_json::json!({
                "draft": false,
                "prerelease": true,
                "tag_name": TAG,
                "assets": (["manifest.txt", "manifest.sig", "ElevenRust.exe"].map(|name| serde_json::json!({
                    "name": name, "state": "uploaded",
                    "browser_download_url": "https://not-the-release.invalid/do-not-use"
                }))),
            })]).unwrap()
        } else if url == endpoint("manifest.txt") { self.manifest.clone() }
        else if url == endpoint("manifest.sig") { self.signature.clone() }
        else if url == endpoint("ElevenRust.exe") { self.asset.clone() }
        else { panic!("unexpected endpoint: {url}") };
        assert!(data.len() <= limit);
        Ok(data)
    }

    fn verified(&self, floor: &str, repair_equal: bool) -> Result<Option<download::VerifiedInstaller>, download::DownloadError> {
        download::latest_cached_for_floor(floor, repair_equal, &self.key, |url, cap| self.read(url, cap), |_, _| None)
    }
}

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("elevenrust-verified-fixture-{}-{now}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Temp {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}

#[test]
fn signed_preview_equal_to_the_launcher_can_supply_exact_installed_payload_names() {
    let contents = test_payload();
    assert!(contents.contains_key("Task manager.exe"), "the bundle needs the bare payload name, not its source path");
    let feed = Feed::signed(bundle_bytes(TAG, &contents));
    assert!(feed.verified(TAG, false).unwrap().is_none(), "ordinary checks still skip equal versions");
    assert!(feed.verified("v0.8.16", true).unwrap().is_none(), "repair mode cannot fetch a downgrade");
    let package = feed.verified(TAG, true).unwrap().expect("same-version repair obtains verified bytes");
    let parsed = bundle::parse(package.bytes(), package.version(), &expected_names()).unwrap().expect("indexed package");
    for (name, bytes) in contents {
        assert_eq!(parsed.get(name), Some(bytes.as_slice()), "{name}");
    }
}

#[test]
fn tampered_package_never_yields_payload_bytes_and_current_file_is_unchanged() {
    let dir = Temp::new();
    let installed = dir.0.join("topbar.exe");
    fs::write(&installed, b"current owned component").unwrap();
    let mut feed = Feed::signed(bundle_bytes(TAG, &test_payload()));
    feed.asset[512] ^= 1; // change synthetic component bytes after the manifest was signed
    assert!(feed.verified(TAG, true).is_err());
    assert_eq!(fs::read(installed).unwrap(), b"current owned component");
}

#[test]
fn a_valid_manifest_does_not_override_the_bundle_version_or_inventory() {
    let contents = test_payload();
    let mut missing = contents.clone();
    missing.remove("wintools.exe");
    let mut unexpected = contents.clone();
    unexpected.insert("unknown.exe", fake_pe(0x72));
    for bytes in [
        bundle_bytes("v0.8.16", &contents),
        bundle_bytes(TAG, &missing),
        bundle_bytes(TAG, &unexpected),
    ] {
        let feed = Feed::signed(bytes);
        let package = feed.verified(TAG, true).unwrap().unwrap();
        assert!(bundle::parse(package.bytes(), package.version(), &expected_names()).is_err());
    }
}

#[test]
fn a_verified_legacy_format_does_not_produce_a_silent_overlay_plan() {
    let feed = Feed::signed(fake_pe(0x71));
    let package = feed.verified(TAG, true).unwrap().unwrap();
    assert!(bundle::parse(package.bytes(), package.version(), &expected_names()).unwrap().is_none());
}

#[test]
fn verified_equal_release_repairs_owned_components_without_enabling_others() {
    let dir = Temp::new();
    let root = &dir.0;
    let work = root.join("cache").join("transaction");
    fs::create_dir_all(work.parent().unwrap()).unwrap();
    let topbar = PathBuf::from("topbar/topbar.exe");
    let settings = PathBuf::from("rust-settings/rust-settings.exe");
    let unrelated = PathBuf::from("other-app/topbar.exe");
    let not_installed = PathBuf::from("purge/purge.exe");
    for (relative, bytes) in [
        (&topbar, b"stale topbar".as_slice()),
        (&settings, b"stale settings".as_slice()),
        (&unrelated, b"not ours".as_slice()),
    ] {
        let file = root.join(relative);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, bytes).unwrap();
    }
    let allowed = [topbar.clone(), settings.clone()];
    let feed = Feed::signed(bundle_bytes(TAG, &test_payload()));
    let package = feed.verified(TAG, true).unwrap().unwrap();
    let parsed = bundle::parse(package.bytes(), package.version(), &expected_names()).unwrap().unwrap();
    let entry = |relative: PathBuf, name: &str| (relative, parsed.get(name).unwrap());
    // Refuse an attempt to extend an owned transaction to an unrelated existing file.
    assert!(transaction::apply(root, &work, &[
        entry(topbar.clone(), "topbar.exe"),
        entry(unrelated.clone(), "topbar.exe"),
    ], &allowed).is_err());
    assert_eq!(fs::read(root.join(&topbar)).unwrap(), b"stale topbar");
    assert_eq!(fs::read(root.join(&unrelated)).unwrap(), b"not ours");

    transaction::recover(root, &work, &allowed).unwrap();
    transaction::apply(root, &work, &[
        entry(topbar.clone(), "topbar.exe"),
        entry(settings.clone(), "rust-settings.exe"),
    ], &allowed).unwrap();
    transaction::recover(root, &work, &allowed).unwrap();
    assert_eq!(fs::read(root.join(topbar)).unwrap(), parsed.get("topbar.exe").unwrap());
    assert_eq!(fs::read(root.join(settings)).unwrap(), parsed.get("rust-settings.exe").unwrap());
    assert_eq!(fs::read(root.join(unrelated)).unwrap(), b"not ours");
    assert!(!root.join(not_installed).exists(), "an unselected optional component must remain absent");
}
