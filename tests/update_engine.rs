#[allow(dead_code)]
#[path = "../src/update/manifest.rs"]
mod manifest;
#[allow(dead_code)]
#[path = "../src/update/swap.rs"]
mod swap;
#[allow(dead_code)]
#[path = "../src/update/engine.rs"]
mod engine;

use ed25519_dalek::{Signer, SigningKey};
use engine::{ReleaseConfig, ReleaseTransport, check_release, combine_outcomes, available_version, needs_update};
use manifest::{hex, sha256_hex};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

struct FakeTransport {
    files: HashMap<String, Vec<u8>>,
}

impl ReleaseTransport for FakeTransport {
    fn fetch(&self, url: &str, dst: &Path) -> Result<(), String> {
        let bytes = self.files.get(url).ok_or_else(|| format!("missing mock url: {url}"))?;
        fs::write(dst, bytes).map_err(|e| e.to_string())
    }
}

fn temp_root(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("winrust-engine-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn build_release(base: &str, version: &str, assets: &[(&str, &[u8])]) -> (FakeTransport, String) {
    let key = SigningKey::from_bytes(&[11; 32]);
    let mut manifest_text = format!("winrust-manifest 1\nversion {version}\n");
    let mut files = HashMap::new();
    for &(name, body) in assets {
        manifest_text.push_str(&format!("{} {name}\n", sha256_hex(body)));
        files.insert(format!("{base}/download/{version}/{}", name.replace(' ', ".")), body.to_vec());
    }
    let sig = hex(&key.sign(manifest_text.as_bytes()).to_bytes());
    files.insert(format!("{base}/latest/download/manifest.txt"), manifest_text.into_bytes());
    files.insert(format!("{base}/latest/download/manifest.sig"), sig.into_bytes());
    (FakeTransport { files }, hex(key.verifying_key().as_bytes()))
}

fn copy_place(src: &Path, dst: &Path) -> Result<(), String> {
    fs::copy(src, dst).map(|_| ()).map_err(|e| e.to_string())
}

#[test]
fn swaps_outdated_exe_installs_companion_and_records_version() {
    let root = temp_root("ok");
    let (work, home, bar) = (root.join("work"), root.join("home"), root.join("topbar"));
    fs::create_dir_all(&work).unwrap();
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&bar).unwrap();
    fs::write(home.join("version.txt"), "v0.8.6").unwrap();
    fs::write(bar.join("topbar.exe"), b"old-topbar").unwrap();

    let base = "https://example.test/releases";
    let (transport, pubkey) = build_release(base, "v0.8.7", &[
        ("topbar.exe", b"new-topbar"),
        ("oxid-settings.exe", b"new-oxid"),
        ("purge.exe", b"not-installed"),
    ]);
    let resolve = |name: &str| match name {
        "topbar.exe" | "oxid-settings.exe" => vec![bar.join(name)],
        "purge.exe" => vec![root.join("purge").join(name)],
        _ => vec![],
    };

    let cfg = ReleaseConfig { base, work: &work, home: &home, running_own: None, key: &pubkey, approved: None };
    let msg = check_release(&cfg, &transport, &resolve, &copy_place).unwrap();
    assert!(msg.contains("topbar.exe") && msg.contains("oxid-settings.exe"));
    assert!(!msg.contains("purge.exe"));
    assert_eq!(fs::read(bar.join("topbar.exe")).unwrap(), b"new-topbar");
    assert_eq!(fs::read(bar.join("oxid-settings.exe")).unwrap(), b"new-oxid");
    assert!(!root.join("purge").join("purge.exe").exists());
    assert_eq!(fs::read_to_string(home.join("version.txt")).unwrap(), "v0.8.7");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn refuses_rollback_and_hash_mismatch_without_advancing_version_marker() {
    let root = temp_root("guards");
    let (work, home, bar) = (root.join("work"), root.join("home"), root.join("topbar"));
    fs::create_dir_all(&work).unwrap();
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&bar).unwrap();
    fs::write(home.join("version.txt"), "v0.8.7").unwrap();
    fs::write(bar.join("topbar.exe"), b"current").unwrap();

    let base = "https://example.test/releases";
    let (old_transport, pubkey) = build_release(base, "v0.8.6", &[("topbar.exe", b"downgrade")]);
    let resolve = |name: &str| if name == "topbar.exe" { vec![bar.join(name)] } else { vec![] };
    let cfg = ReleaseConfig { base, work: &work, home: &home, running_own: None, key: &pubkey, approved: None };
    assert!(check_release(&cfg, &old_transport, &resolve, &copy_place).is_err());
    assert_eq!(fs::read(bar.join("topbar.exe")).unwrap(), b"current");

    // Tampered asset fails SHA-256 check and must not advance version.txt
    let (mut bad_transport, pubkey) = build_release(base, "v0.8.8", &[("topbar.exe", b"good")]);
    bad_transport.files.insert(format!("{base}/download/v0.8.8/topbar.exe"), b"tampered".to_vec());
    let cfg = ReleaseConfig { base, work: &work, home: &home, running_own: None, key: &pubkey, approved: None };
    assert!(check_release(&cfg, &bad_transport, &resolve, &copy_place).is_err());
    assert_eq!(fs::read(bar.join("topbar.exe")).unwrap(), b"current");
    assert_eq!(fs::read_to_string(home.join("version.txt")).unwrap(), "v0.8.7");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn available_version_only_reports_strictly_newer_releases() {
    let root = temp_root("vercheck");
    let base = "https://example.test/releases";
    let (transport, pubkey) = build_release(base, "v0.8.8", &[]);
    assert_eq!(available_version(base, &root, &pubkey, "v0.8.7", &transport).unwrap().as_deref(), Some("v0.8.8"));
    assert_eq!(available_version(base, &root, &pubkey, "v0.8.8", &transport).unwrap(), None);
    assert_eq!(available_version(base, &root, &pubkey, "v0.8.9", &transport).unwrap(), None);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn unreadable_target_returns_error_and_does_not_advance_version_marker() {
    let root = temp_root("readerr");
    let (work, home, bar) = (root.join("work"), root.join("home"), root.join("topbar"));
    fs::create_dir_all(&work).unwrap();
    fs::create_dir_all(&home).unwrap();
    // A directory at the target path triggers a non-NotFound read error in fs::read
    fs::create_dir_all(bar.join("topbar.exe")).unwrap();
    fs::write(home.join("version.txt"), "v0.8.7").unwrap();

    assert!(needs_update("topbar.exe", &bar.join("topbar.exe"), &sha256_hex(b"new")).is_err());

    let base = "https://example.test/releases";
    let (transport, pubkey) = build_release(base, "v0.8.8", &[("topbar.exe", b"new")]);
    let resolve = |name: &str| if name == "topbar.exe" { vec![bar.join(name)] } else { vec![] };
    let cfg = ReleaseConfig { base, work: &work, home: &home, running_own: None, key: &pubkey, approved: None };
    assert!(check_release(&cfg, &transport, &resolve, &copy_place).is_err());
    assert_eq!(fs::read_to_string(home.join("version.txt")).unwrap(), "v0.8.7");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn combine_outcomes_preserves_stage1_message_and_surfaces_stage2_errors() {
    assert_eq!(combine_outcomes(Ok("v0.8.8: updated WinRust.exe".into()), Ok(String::new())), Ok("v0.8.8: updated WinRust.exe".into()));
    assert_eq!(combine_outcomes(Ok("v0.8.8: updated WinRust.exe".into()), Ok("v0.8.8: updated topbar.exe".into())), Ok("v0.8.8: updated WinRust.exe; v0.8.8: updated topbar.exe".into()));
    assert_eq!(combine_outcomes(Ok(String::new()), Ok("v0.8.8: updated topbar.exe".into())), Ok("v0.8.8: updated topbar.exe".into()));
    assert_eq!(combine_outcomes(Ok("v0.8.8: updated WinRust.exe".into()), Err("topbar.exe: busy".into())), Err("v0.8.8: updated WinRust.exe; topbar.exe: busy".into()));
    assert_eq!(combine_outcomes(Err("curl failed".into()), Ok(String::new())), Err("curl failed".into()));
}

#[test]
fn manual_check_requires_consent_and_pins_the_version() {
    let work = temp_root("manual");
    let base = "https://example.test/releases";
    let (transport, key) = build_release(base, "v0.8.8", &[]);
    let check = |current| engine::available_version(base, &work, &key, current, &transport);
    let never = |_: &str| -> Result<String, String> { panic!("unexpected installation") };
    assert!(engine::manual_update(check("v0.8.7"), |_| false, never).unwrap().is_none());
    assert!(engine::manual_update(check("v0.8.8"), |_| panic!(), never).unwrap().is_none());
    assert!(engine::manual_update(Err("offline".into()), |_| panic!(), never).is_err());
    assert_eq!(engine::manual_update(check("v0.8.7"), |_| true, |v| Ok(v.into())).unwrap().as_deref(), Some("v0.8.8"));
    let cfg = ReleaseConfig { base, work: &work, home: &work, running_own: None, key: &key, approved: Some("v0.8.9") };
    assert!(check_release(&cfg, &transport, &|_| panic!(), &copy_place).is_err());
    assert!(!work.join("version.txt").exists());
    fs::remove_dir_all(work).unwrap();
}


#[allow(dead_code)]
#[path = "../src/update/download.rs"]
mod download;

fn fake_x64_pe() -> Vec<u8> {
    let mut data = vec![0; 256];
    data[0..2].copy_from_slice(b"MZ");
    data[60..64].copy_from_slice(&64u32.to_le_bytes());
    data[64..68].copy_from_slice(b"PE\0\0");
    data[68..70].copy_from_slice(&0x8664u16.to_le_bytes());
    data[88..90].copy_from_slice(&0x020bu16.to_le_bytes());
    data
}

fn download_fixture(version: &str, assets: &[(&str, &[u8])]) -> (FakeTransport, String) {
    build_release(download::BASE, version, assets)
}

fn read_fixture(f: &FakeTransport, url: &str, max: usize) -> Result<Vec<u8>, String> {
    f.files.get(url).filter(|&b| b.len() <= max).cloned().ok_or_else(|| format!("missing or over-limit mock url: {url}"))
}

#[test]
fn installer_download_requires_a_pinned_key_before_any_fetch() {
    for key in ["", "  ", "not a public key"] {
        let err = download::latest("v0.8.8", key, |_, _| panic!("must not contact any endpoint")).err().unwrap();
        assert_eq!(err, download::DownloadError::Unconfigured);
    }
}

#[test]
fn installer_download_fetches_only_exact_owner_asset_then_writes_one_new_file() {
    let pe = fake_x64_pe();
    let (f, key) = download_fixture("v0.8.9", &[("WinRust.exe", &pe), ("topbar.exe", b"not the installer")]);
    let mut seen = Vec::new();
    let result = download::latest("v0.8.8", &key, |url, max| {
        seen.push(url.to_owned());
        read_fixture(&f, url, max)
    }).unwrap().unwrap();
    assert_eq!(result.version(), "v0.8.9");
    assert_eq!(seen, ["latest/download/manifest.txt", "latest/download/manifest.sig", "download/v0.8.9/WinRust.exe"].map(|s| format!("{}/{s}", download::BASE)));
    let dir = temp_root("download-exact-one");
    let saved = result.save_into(&dir, |_| Ok(())).unwrap();
    assert_eq!(saved, dir.join("ElevenRust-Desktop-x64.exe"));
    assert_eq!(fs::read(&saved).unwrap(), pe);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    // A second action must neither replace the first file nor leave a partial file.
    let sentinel = b"already exists";
    fs::write(&saved, sentinel).unwrap();
    assert!(result.save_into(&dir, |_| Ok(())).is_err());
    assert_eq!(fs::read(&saved).unwrap(), sentinel);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    fs::remove_file(&saved).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn installer_download_refuses_other_keys_and_ambiguous_or_alternate_asset_names() {
    let pe = fake_x64_pe();
    let (f, _) = download_fixture("v0.8.9", &[("WinRust.exe", &pe)]);
    let other = hex(SigningKey::from_bytes(&[19; 32]).verifying_key().as_bytes());
    assert!(download::latest("v0.8.8", &other, |url, max| {
        assert!(!url.ends_with(".exe"));
        read_fixture(&f, url, max)
    }).is_err());
    for assets in [
        vec![("winrust.exe", pe.as_slice())],
        vec![("topbar.exe", pe.as_slice())],
        vec![("WinRust.exe", pe.as_slice()), ("WINRUST.EXE", pe.as_slice())],
        vec![("WinRust.exe", pe.as_slice()), ("WinRust.exe", pe.as_slice())],
    ] {
        let (f, key) = download_fixture("v0.8.9", &assets);
        assert!(download::latest("v0.8.8", &key, |url, max| {
            assert!(!url.ends_with(".exe"));
            read_fixture(&f, url, max)
        }).is_err());
    }
}

#[test]
fn installer_download_never_fetches_a_downgrade_or_an_already_current_asset() {
    let pe = fake_x64_pe();
    for version in ["v0.8.8", "v0.8.7"] {
        let (f, key) = download_fixture(version, &[("WinRust.exe", &pe)]);
        assert!(download::latest("v0.8.8", &key, |url, max| {
            assert!(!url.ends_with(".exe"));
            read_fixture(&f, url, max)
        }).unwrap().is_none());
    }
}

#[test]
fn installer_download_rejects_tampered_and_non_x64_payloads() {
    let pe = fake_x64_pe();
    let (mut f, key) = download_fixture("v0.8.9", &[("WinRust.exe", &pe)]);
    f.files.get_mut(&format!("{}/download/v0.8.9/WinRust.exe", download::BASE)).unwrap().push(7);
    assert!(download::latest("v0.8.8", &key, |url, max| read_fixture(&f, url, max)).is_err());
    let mut wrong_arch = pe.clone();
    wrong_arch[68..70].copy_from_slice(&0x014cu16.to_le_bytes());
    for bad in [b"not an executable".as_slice(), wrong_arch.as_slice()] {
        let (f, key) = download_fixture("v0.8.9", &[("WinRust.exe", bad)]);
        assert!(download::latest("v0.8.8", &key, |url, max| read_fixture(&f, url, max)).is_err());
    }
}


#[test]
fn installer_download_rejects_an_oversize_manifest_before_requesting_any_other_asset() {
    let (_, key) = download_fixture("v0.8.9", &[]);
    let mut count = 0;
    let result = download::latest("v0.8.8", &key, |url, limit| {
        count += 1;
        assert!(url.ends_with("/manifest.txt"));
        assert_eq!(limit, 64 * 1024);
        Ok(vec![0; limit + 1])
    });
    assert!(result.is_err());
    assert_eq!(count, 1);
}


#[test]
fn installer_download_never_publishes_if_mark_of_the_web_fails() {
    let pe = fake_x64_pe();
    let (f, key) = download_fixture("v0.8.9", &[("WinRust.exe", &pe)]);
    let package = download::latest("v0.8.8", &key, |url, max| read_fixture(&f, url, max)).unwrap().unwrap();
    let dir = temp_root("download-mark-denied");
    let result = package.save_into(&dir, |partial| {
        assert_eq!(fs::read(partial).unwrap(), pe);
        assert!(!dir.join("ElevenRust-Desktop-x64.exe").exists());
        Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "synthetic zone mark failure"))
    });
    assert!(result.is_err(), "an unmarked installer must not become visible");
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    fs::remove_dir(dir).unwrap();
}

#[cfg(windows)]
#[allow(dead_code)]
#[path = "../src/update/download_win.rs"]
mod download_win;

#[cfg(windows)]
#[test]
fn installer_download_keeps_internet_zone_when_atomic_publish_moves_the_file() {
    let pe = fake_x64_pe();
    let (f, key) = download_fixture("v0.8.9", &[("WinRust.exe", &pe)]);
    let package = download::latest("v0.8.8", &key, |url, max| read_fixture(&f, url, max)).unwrap().unwrap();
    let dir = temp_root("download-native-zone");
    let final_path = package.save_into(&dir, download_win::mark_downloaded).unwrap();
    let mut stream = final_path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    assert_eq!(fs::read(PathBuf::from(stream)).unwrap(), b"[ZoneTransfer]\r\nZoneId=3\r\n");
    assert_eq!(fs::read(&final_path).unwrap(), pe);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    fs::remove_file(final_path).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn legacy_release_transport_only_allows_fixed_owner_routes_with_per_artifact_limits() {
    let url = |route: &str| format!("{}/{route}", download::BASE);
    assert_eq!(download::legacy_limit(&url("latest/download/manifest.txt")), Some(64 * 1024));
    assert_eq!(download::legacy_limit(&url("latest/download/manifest.sig")), Some(1024));
    assert_eq!(download::legacy_limit(&url("download/v0.8.9/WinRust.exe")), Some(128 * 1024 * 1024));
    assert_eq!(download::legacy_limit(&url("download/v0.8.9/Task.manager.exe")), Some(64 * 1024 * 1024));
    assert_eq!(download::legacy_limit("https://github.com/HuhDept/WinRust/releases/latest/download/manifest.txt"), None);
    assert_eq!(download::legacy_limit(&url("download/v0.8.9/../WinRust.exe")), None);
    assert_eq!(download::legacy_limit(&url("download/v0.8.9/WinRust.exe?x")), None);
}
