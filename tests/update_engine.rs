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
    let error = check_release(&cfg, &transport, &resolve, &copy_place).unwrap_err();
    assert!(error.starts_with(&format!("v0.8.8: {}", bar.join("topbar.exe").display())), "{error}");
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

const FEED: &str = "https://api.github.com/repos/swapnesia/elevenrust/releases?per_page=30&page=1";

fn listed(tag: &str) -> serde_json::Value {
    serde_json::json!({
        "draft": false, "prerelease": false, "tag_name": tag, "name": "Just a release",
        "assets": (["manifest.txt", "manifest.sig", "ElevenRust.exe"].map(|name| serde_json::json!({
            "name": name, "state": "uploaded", "browser_download_url": "https://untrusted.invalid/from-json"
        })))
    })
}

fn feed(f: &mut FakeTransport, releases: &[serde_json::Value]) {
    f.files.insert(FEED.into(), serde_json::to_vec(releases).unwrap());
}

fn download_fixture(version: &str, assets: &[(&str, &[u8])]) -> (FakeTransport, String) {
    let (mut f, key) = build_release(download::BASE, version, assets);
    for name in ["manifest.txt", "manifest.sig"] {
        let body = f.files.remove(&format!("{}/latest/download/{name}", download::BASE)).unwrap();
        f.files.insert(format!("{}/download/{version}/{name}", download::BASE), body);
    }
    feed(&mut f, &[listed(version)]);
    (f, key)
}

fn read_fixture(f: &FakeTransport, url: &str, max: usize) -> Result<Vec<u8>, String> {
    f.files.get(url).filter(|&b| b.len() <= max).cloned().ok_or_else(|| format!("missing or over-limit mock url: {url}"))
}

#[test]
fn installer_download_requires_a_pinned_key_before_any_fetch() {
    for key in ["", "  ", "not a public key", &"00".repeat(32)] {
        let err = download::latest("v0.8.8", key, |_, _| panic!("must not contact any endpoint")).err().unwrap();
        assert_eq!(err, download::DownloadError::Unconfigured);
    }
}

#[test]
fn installer_download_fetches_only_exact_owner_asset_then_writes_one_new_file() {
    let pe = fake_x64_pe();
    let (f, key) = download_fixture("v0.8.9", &[("ElevenRust.exe", &pe), ("topbar.exe", b"not the installer")]);
    let mut seen = Vec::new();
    let result = download::latest("v0.8.8", &key, |url, max| {
        seen.push(url.to_owned());
        read_fixture(&f, url, max)
    }).unwrap().unwrap();
    assert_eq!(result.version(), "v0.8.9");
    assert_eq!(seen, [FEED.to_string(), format!("{}/download/v0.8.9/manifest.txt", download::BASE), format!("{}/download/v0.8.9/manifest.sig", download::BASE), format!("{}/download/v0.8.9/ElevenRust.exe", download::BASE)]);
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
    let (f, _) = download_fixture("v0.8.9", &[("ElevenRust.exe", &pe)]);
    let other = hex(SigningKey::from_bytes(&[19; 32]).verifying_key().as_bytes());
    assert!(download::latest("v0.8.8", &other, |url, max| {
        assert!(!url.ends_with(".exe"));
        read_fixture(&f, url, max)
    }).is_err());
    for assets in [
        vec![("elevenrust.exe", pe.as_slice())],
        vec![("WinRust.exe", pe.as_slice())],
        vec![("topbar.exe", pe.as_slice())],
        vec![("ElevenRust.exe", pe.as_slice()), ("ELEVENRUST.EXE", pe.as_slice())],
        vec![("ElevenRust.exe", pe.as_slice()), ("ElevenRust.exe", pe.as_slice())],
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
        let (f, key) = download_fixture(version, &[("ElevenRust.exe", &pe)]);
        assert!(download::latest("v0.8.8", &key, |url, max| {
            assert!(!url.ends_with(".exe"));
            read_fixture(&f, url, max)
        }).unwrap().is_none());
    }
}

#[test]
fn installer_download_rejects_tampered_and_non_x64_payloads() {
    let pe = fake_x64_pe();
    let (mut f, key) = download_fixture("v0.8.9", &[("ElevenRust.exe", &pe)]);
    f.files.get_mut(&format!("{}/download/v0.8.9/ElevenRust.exe", download::BASE)).unwrap().push(7);
    assert!(download::latest("v0.8.8", &key, |url, max| read_fixture(&f, url, max)).is_err());
    let mut wrong_arch = pe.clone();
    wrong_arch[68..70].copy_from_slice(&0x014cu16.to_le_bytes());
    for bad in [b"not an executable".as_slice(), wrong_arch.as_slice()] {
        let (f, key) = download_fixture("v0.8.9", &[("ElevenRust.exe", bad)]);
        assert!(download::latest("v0.8.8", &key, |url, max| read_fixture(&f, url, max)).is_err());
    }
}


#[test]
fn installer_download_rejects_an_oversize_manifest_before_requesting_any_other_asset() {
    let (f, key) = download_fixture("v0.8.9", &[]);
    let mut count = 0;
    let result = download::latest("v0.8.8", &key, |url, limit| {
        count += 1;
        if url == FEED { return read_fixture(&f, url, limit); }
        assert!(url.ends_with("/manifest.txt"));
        assert_eq!(limit, 64 * 1024);
        Ok(vec![0; limit + 1])
    });
    assert!(result.is_err());
    assert_eq!(count, 2);
}


#[test]
fn installer_download_never_publishes_if_mark_of_the_web_fails() {
    let pe = fake_x64_pe();
    let (f, key) = download_fixture("v0.8.9", &[("ElevenRust.exe", &pe)]);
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
    let (f, key) = download_fixture("v0.8.9", &[("ElevenRust.exe", &pe)]);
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

#[test]
fn channel_uses_highest_stable_tag_not_preview_title_order_or_json_urls() {
    let pe = fake_x64_pe();
    let (mut f, key) = download_fixture("v0.10.0", &[("ElevenRust.exe", &pe)]);
    let production = listed("v0.9.99");
    let mut numeric_preview = listed("v40.1.0");
    numeric_preview["prerelease"] = true.into();
    let mut unspecified = listed("v50.0.0");
    unspecified.as_object_mut().unwrap().remove("prerelease");
    let mut draft = listed("v40.0.0");
    draft["draft"] = true.into();
    let mut unsigned = listed("v30.0.0");
    unsigned["name"] = "signed and verified".into();
    unsigned["assets"].as_array_mut().unwrap().pop();
    let mut unfinished = listed("v20.0.0");
    unfinished["assets"][1]["state"] = "starter".into();
    feed(&mut f, &[draft, unsigned, production, listed("v3.0.0-preview.1"), listed("v1.0.0/../../x"), listed("v01.12.2"), listed("v0.10.0"), unfinished, numeric_preview, unspecified]);
    assert_eq!(download::latest("v0.8.9", &key, |url, max| read_fixture(&f, url, max)).unwrap().unwrap().version(), "v0.10.0");
}

#[test]
fn channel_does_not_fetch_a_binary_or_fall_back_if_signed_tag_differs() {
    let pe = fake_x64_pe();
    let (mut f, key) = download_fixture("v0.10.0", &[("ElevenRust.exe", &pe)]);
    for name in ["manifest.txt", "manifest.sig"] {
        let bytes = f.files[&format!("{}/download/v0.10.0/{name}", download::BASE)].clone();
        f.files.insert(format!("{}/download/v0.11.0/{name}", download::BASE), bytes);
    }
    feed(&mut f, &[listed("v0.10.0"), listed("v0.11.0")]);
    let mut seen = Vec::new();
    assert!(download::latest("v0.8.9", &key, |url, max| {
        seen.push(url.to_string()); read_fixture(&f, url, max)
    }).is_err());
    assert_eq!(seen.len(), 3);
    assert!(seen[1..].iter().all(|s| s.contains("/v0.11.0/manifest.")));
}

#[test]
fn channel_bounds_and_validates_feed_before_fetching_assets() {
    let (_, key) = download_fixture("v0.8.9", &[]);
    for bad in [b"{".to_vec(), b"{}".to_vec(), vec![b' '; 2 * 1024 * 1024 + 1]] {
        let mut calls = 0;
        assert!(download::latest("v0.8.8", &key, |url, limit| {
            assert_eq!(url, FEED); assert!(limit <= 2 * 1024 * 1024);
            calls += 1; Ok(bad.clone())
        }).is_err());
        assert_eq!(calls, 1);
    }
}

#[test]
fn channel_checks_next_page_and_ignores_unpublished_or_unsigned_entries() {
    let pe = fake_x64_pe();
    let (mut f, key) = download_fixture("v3.10.0", &[("ElevenRust.exe", &pe)]);
    feed(&mut f, &vec![listed("v0.0.0-preview.1"); 30]);
    let mut release = listed("v3.10.0");
    release["prerelease"] = false.into();
    f.files.insert(FEED.replace("page=1", "page=2"), serde_json::to_vec(&[release]).unwrap());
    assert_eq!(download::latest("v3.9.0", &key, |u, n| read_fixture(&f, u, n)).unwrap().unwrap().version(), "v3.10.0");
}

#[test]
fn channel_reuses_only_verified_cache_and_recovers_when_cache_is_stale() {
    let pe = fake_x64_pe();
    let (f, key) = download_fixture("v1.10.0", &[("ElevenRust.exe", &pe)]);
    let expected = sha256_hex(&pe);
    for valid in [true, false] {
        let mut asset_fetches = 0;
        let mut cache_calls = 0;
        let package = download::latest_cached("v1.9.9", &key, |url, n| {
            if url.ends_with(".exe") { asset_fetches += 1; }
            read_fixture(&f, url, n)
        }, |version, hash| {
            cache_calls += 1;
            assert_eq!((version, hash), ("v1.10.0", expected.as_str()));
            Some(if valid { pe.clone() } else { b"corrupt cache".to_vec() })
        }).unwrap().unwrap();
        assert_eq!(cache_calls, 1);
        assert_eq!(asset_fetches, if valid { 0 } else { 1 });
        assert_eq!(package.digest(), expected);
    }
}

#[test]
fn channel_never_uses_cache_or_downloads_an_exe_with_an_untrusted_manifest() {
    let pe = fake_x64_pe();
    let (mut f, key) = download_fixture("v1.10.0", &[("ElevenRust.exe", &pe)]);
    f.files.get_mut(&format!("{}/download/v1.10.0/manifest.sig", download::BASE)).unwrap().clear();
    assert!(download::latest_cached("v1.9.9", &key, |url, n| {
        assert!(!url.ends_with(".exe")); read_fixture(&f, url, n)
    }, |_, _| panic!("no cache read until verified")).is_err());
}

#[test]
fn channel_does_not_fetch_any_unsigned_asset_even_if_a_release_claims_to_be_signed() {
    let (mut f, key) = download_fixture("v2.0.0", &[]);
    let mut r = listed("v2.0.0");
    r["name"] = "Official signed ElevenRust".into();
    r["assets"].as_array_mut().unwrap().retain(|a| a["name"] != "manifest.sig");
    feed(&mut f, &[r]);
    let mut calls = 0;
    assert!(download::latest("v1.0.0", &key, |url, n| {
        assert_eq!(url, FEED); calls += 1; read_fixture(&f, url, n)
    }).unwrap().is_none());
    assert_eq!(calls, 1);
}

#[test]
fn channel_bounds_the_number_of_discovery_requests() {
    let (_, key) = download_fixture("v2.0.0", &[]);
    let recent = serde_json::to_vec(&vec![listed("v1.0.0"); 30]).unwrap();
    let mut calls = 0;
    assert!(download::latest("v2.0.0", &key, |url, _| {
        calls += 1; assert!(calls <= 8); assert!(url.ends_with(&format!("&page={calls}")));
        Ok(recent.clone())
    }).unwrap().is_none());
    assert_eq!(calls, 8);
}

#[test]
fn selected_payload_replaces_only_the_confirmed_existing_executable() {
    let d = temp_root("wintools-refresh");
    let dst = d.join("wintools.exe");
    let unrelated = d.join("topbar.exe");
    let stage = d.join("wintools.payload");
    fs::write(&dst, b"old package").unwrap();
    fs::write(&unrelated, b"unrelated").unwrap();
    let held = fs::File::open(&dst).unwrap();

    assert!(engine::refresh_installed_binary(&dst, &stage, b"verified new package").unwrap());
    assert_eq!(fs::read(&dst).unwrap(), b"verified new package");
    assert_eq!(fs::read(&unrelated).unwrap(), b"unrelated");
    let mut old = Vec::new();
    std::io::Read::read_to_end(&mut &held, &mut old).unwrap();
    assert_eq!(old, b"old package");
    drop(held);
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn payload_refresh_is_a_noop_for_matching_bytes_and_does_not_install_missing_targets() {
    let d = temp_root("wintools-unchanged");
    let dst = d.join("wintools.exe");
    let stage = d.join("staged.payload");
    assert!(engine::refresh_installed_binary(&dst, &stage, b"new").is_err());
    assert!(!stage.exists() && !dst.exists());
    fs::write(&dst, b"new").unwrap();
    assert!(!engine::refresh_installed_binary(&dst, &stage, b"new").unwrap());
    assert!(!stage.exists());
    assert_eq!(fs::read(dst).unwrap(), b"new");
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn payload_refresh_keeps_the_old_exe_when_staging_fails() {
    let d = temp_root("wintools-stage-fails");
    let dst = d.join("wintools.exe");
    let stage = d.join("not-owned.payload");
    fs::write(&dst, b"old").unwrap();
    fs::write(&stage, b"occupied").unwrap();
    assert!(engine::refresh_installed_binary(&dst, &stage, b"new").is_err());
    assert_eq!(fs::read(dst).unwrap(), b"old");
    assert_eq!(fs::read(stage).unwrap(), b"occupied");
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn wintools_refresh_needs_the_exact_owned_machine_integration() {
    let target = Path::new(r"C:\Program Files\wintools\wintools.exe");
    let path = format!(r#""{}""#, target.display());
    let has = |entry: &str, value: &str| engine::wintools_registered(target, |name| (name == entry).then(|| value.into()));
    assert!(has("calc.exe", &path));
    assert!(has("notepad.exe", &path.to_ascii_uppercase()));
    assert!(!has("unknown.exe", &path));
    assert!(!has("calc.exe", r#""C:\Different\wintools.exe""#));
    assert!(!has("calc.exe", &format!("{path} --other-mode")));
    assert!(!has("calc.exe", r#""%ProgramFiles%\wintools\wintools.exe""#));
    assert!(!engine::wintools_registered(target, |_| None));
}

#[test]
fn silent_setup_updates_require_exact_elevenrust_brand_not_the_shared_upstream_key() {
    let launcher = Path::new(r"C:\Program Files\WinRust\WinRust.exe");
    let cmd = format!("\"{}\" rollback --yes", launcher.display());
    let check = |name: Option<&str>, publisher: Option<&str>, uninstall: Option<&str>| {
        engine::launcher_registered(launcher, |field| match field {
            "DisplayName" => name,
            "Publisher" => publisher,
            "UninstallString" => uninstall,
            _ => None,
        }.map(str::to_owned))
    };
    assert!(check(Some("elevenrust"), Some("SWAPNESIA"), Some(&cmd)));
    assert!(!check(Some("WinRust"), Some("swapnesia"), Some(&cmd)));
    assert!(!check(Some("ElevenRust preview"), Some("swapnesia"), Some(&cmd)));
    assert!(!check(Some("ElevenRust"), Some("other-publisher"), Some(&cmd)));
    assert!(!check(Some("ElevenRust"), None, Some(&cmd)));
    assert!(!check(None, Some("swapnesia"), Some(&cmd)));
    assert!(!check(Some("ElevenRust"), Some("swapnesia"), None));
    assert!(!check(Some("ElevenRust"), Some("swapnesia"), Some("WinRust.exe rollback --yes")));
}
