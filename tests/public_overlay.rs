//! Public release-byte validation, never run the installer or write outside the temporary fixture.
#![cfg(windows)]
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

use std::{fs, io::{self, Write}, path::{Path, PathBuf}, time::{SystemTime, UNIX_EPOCH}};

const KEY: &str = include_str!("../elevenrust-update-key.pub");
const LEGACY: &str = "v0.8.15";
const NEW: &str = "v0.8.16";
const NEW_PREVIEW: &str = "v0.8.16-preview.1";
const EXE: &str = "ElevenRust.exe";
const INSTALLER: &str = "WinRust/WinRust.exe";
const MARKER: &str = "WinRust/version.txt";
const MOTW: &[u8] = b"[ZoneTransfer]\r\nZoneId=3\r\n";
const FEED_URL: &str = "https://api.github.com/repos/swapnesia/elevenrust/releases?per_page=30&page=1";

fn names() -> Vec<&'static str> {
    include_str!("../payload.txt").lines().filter_map(|line| {
        line.split('#').next()?.split_once('=').map(|(name, _)| name.trim())
    }).collect()
}

struct Public {
    asset: Vec<u8>,
    manifest: Vec<u8>,
    sig: Vec<u8>,
}
impl Public {
    fn read(var: &str) -> Self {
        let dir = PathBuf::from(std::env::var_os(var).unwrap_or_else(|| panic!("provide {var}")));
        assert!(dir.is_absolute(), "provide an absolute release download directory");
        let read = |name| fs::read(dir.join(name)).unwrap();
        Self { asset: read(EXE), manifest: read("manifest.txt"), sig: read("manifest.sig") }
    }
    fn candidate(&self, tag: &str, is_preview: bool) -> serde_json::Value {
        serde_json::json!({
            "tag_name": tag,
            "draft": false,
            "prerelease": is_preview,
            "assets": ([EXE, "manifest.txt", "manifest.sig"].map(|name| serde_json::json!({ "name": name, "state": "uploaded" })))
        })
    }
    fn verify(&self, floor: &str, tag: &str, preview: bool) -> Result<Option<download::VerifiedInstaller>, download::DownloadError> {
        download::latest_cached_for_floor(floor, true, KEY, |url, max| {
            let bytes = if url == FEED_URL {
                serde_json::to_vec(&[self.candidate(tag, preview)]).unwrap()
            } else {
                // If an input is excluded by discovery, there must be no asset lookup.
                let endpoint = |name| format!("{}/download/{tag}/{name}", download::BASE);
                assert!(tag == LEGACY || tag == NEW, "preview requested unexpectedly: {url}");
                if url == endpoint("manifest.txt") { self.manifest.clone() }
                else if url == endpoint("manifest.sig") { self.sig.clone() }
                else if url == endpoint(EXE) { self.asset.clone() }
                else { panic!("unexpected transport URL: {url}") }
            };
            assert!(bytes.len() <= max, "fixture exceeds production transport cap");
            Ok(bytes)
        }, |_, _| None)
    }
}

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let nanos=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let path=std::env::temp_dir().join(format!("ElevenRust-public-overlay-{}-{nanos}",std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn write(&self, relative: &str, data: &[u8]) {
        let path=self.0.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path,data).unwrap();
    }
    fn read(&self, relative: &str) -> Vec<u8> { fs::read(self.0.join(relative)).unwrap() }
}
impl Drop for Temp {
    fn drop(&mut self) { let _=fs::remove_dir_all(&self.0); }
}

fn zone(path:&Path)->PathBuf {
    let mut value=path.as_os_str().to_os_string();
    value.push(":Zone.Identifier");
    PathBuf::from(value)
}

const TARGETS:[(&str,&str);9]=[
    (EXE,INSTALLER),
    ("topbar.exe","topbar/topbar.exe"),
    ("rs.exe","rs-search/rs.exe"),
    ("rs-launcher.exe","rs-search/rs-launcher.exe"),
    ("rust-settings.exe","rust-settings/rust-settings.exe"),
    ("Task manager.exe","rtaskmgr/rtaskmgr-win32.exe"),
    ("rust-explorer.exe","rust-explorer/rust-explorer.exe"),
    ("purge.exe","purge/purge.exe"), // deliberately absent
    ("wintools.exe","wintools/wintools.exe"), // deliberately no owned machine integration
];

fn plan<'a>(
    fixture:&Temp,
    release:&'a download::VerifiedInstaller,
    bundle:&bundle::Bundle<'a>,
) -> Vec<(PathBuf,&'a [u8])> {
    bundle::plan(bundle, release.bytes(), release.version(), PathBuf::from(MARKER),
        &fixture.read(MARKER), TARGETS.map(|(key, path)|(key,PathBuf::from(path))).into(),
        |name,path| {
            // Ownership is injected at the same boundary as the OS path/registry validation.
            if name=="wintools.exe" { return Ok(None) }
            match fs::read(fixture.0.join(path)) {
                Ok(bytes) => Ok(Some(bytes)),
                Err(e) if e.kind()==io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(e.to_string())
            }
        }).unwrap()
}

/// Requires the two signed release directories. It borrows files but never launches any executable.
#[test]
#[ignore = "local integration using signed public package files indicated by ELEVENRUST_REAL_15 and ELEVENRUST_REAL_16"]
fn real_signed_windows_overlay_preserves_selection_and_repairs_equal_version() {
    let old=Public::read("ELEVENRUST_REAL_15");
    let mut new=Public::read("ELEVENRUST_REAL_16");
    // Replay verified 0.8.15 bytes as the baseline; its actual GitHub entry was a prerelease.
    let old_release=old.verify(LEGACY,LEGACY,false).unwrap().unwrap();
    let legacy_bundle=bundle::parse(old_release.bytes(),LEGACY,&names()).unwrap().unwrap();

    // Exact same release bytes: a public VM suffix is excluded, a numeric production tag would be eligible.
    assert!(new.verify(LEGACY,NEW_PREVIEW,true).unwrap().is_none());
    assert!(new.verify(LEGACY,NEW,true).unwrap().is_none());
    assert!(new.verify("v0.8.17",NEW,false).unwrap().is_none());
    assert!(old.verify(NEW,LEGACY,true).unwrap().is_none());

    let fixture=Temp::new();
    fixture.write(INSTALLER,old_release.bytes());
    fixture.write(MARKER,LEGACY.as_bytes());
    fixture.write("topbar/settings.txt",b"keep local settings");
    const REGISTRATION: &[u8] = b"DisplayName=ElevenRust\nPublisher=swapnesia\nDisplayVersion=0.8.15\n";
    fixture.write("mock-registration.txt",REGISTRATION);
    fixture.write("elsewhere/topbar.exe",b"foreign executable");
    fixture.write("wintools/wintools.exe",legacy_bundle.get("wintools.exe").unwrap());
    for (name,dest) in TARGETS.into_iter().skip(1).take(6) {
        fixture.write(dest,legacy_bundle.get(name).unwrap());
    }
    new.asset[512]^=1;
    assert!(new.verify(LEGACY,NEW,false).is_err());
    assert_eq!(fixture.read(MARKER),LEGACY.as_bytes());
    assert_eq!(fixture.read(INSTALLER),old_release.bytes());
    new.asset[512]^=1;

    let release=new.verify(LEGACY,NEW,false).unwrap().unwrap();
    let expected=names();
    let indexed=bundle::parse(release.bytes(),NEW,&expected).unwrap().unwrap();
    assert_eq!(expected.len(),17);
    let allowed:Vec<_>=TARGETS.map(|(_,path)|PathBuf::from(path)).into_iter().chain([PathBuf::from(MARKER)]).collect();
    let cache=fixture.0.join("cache");
    fs::create_dir(&cache).unwrap();
    let journal=cache.join("txn");
    let prepare=|relative:&Path,staged:&Path| -> io::Result<()> {
        // Exact production ADS contents on a real Windows filesystem. No other stream or target touched.
        if relative==Path::new(INSTALLER) {
            let mut file=fs::OpenOptions::new().write(true).create_new(true).open(zone(staged))?;
            file.write_all(MOTW)?;
            file.sync_all()?;
        }
        Ok(())
    };

    let actions=plan(&fixture,&release,&indexed);
    let paths:Vec<_>=actions.iter().map(|(path,_)|path.to_str().unwrap()).collect();
    assert!(paths.contains(&"rs-search/rs-launcher.exe"));
    assert_eq!(&paths[paths.len()-2..], &[INSTALLER,MARKER]);
    transaction::apply_with_stage(&fixture.0,&journal,&actions,&allowed,prepare).unwrap();
    assert!(!transaction::recover_deferred(&fixture.0,&journal,&allowed).unwrap());
    assert!(plan(&fixture,&release,&indexed).is_empty());
    assert_eq!(fixture.read(MARKER),NEW.as_bytes());
    assert_eq!(fixture.read(INSTALLER),release.bytes());
    assert_eq!(fs::read(zone(&fixture.0.join(INSTALLER))).unwrap(),MOTW);
    assert_eq!(fixture.read("topbar/settings.txt"),b"keep local settings");
    assert_eq!(fixture.read("mock-registration.txt"),REGISTRATION);
    assert_eq!(fixture.read("elsewhere/topbar.exe"),b"foreign executable");
    assert_eq!(fixture.read("wintools/wintools.exe"),legacy_bundle.get("wintools.exe").unwrap());
    assert!(!fixture.0.join("purge").exists());
    for (name,dest) in TARGETS.into_iter().skip(1).take(6) {
        assert_eq!(fixture.read(dest),indexed.get(name).unwrap(),"{dest}");
    }

    // Same version relaunch: heal a stale managed owned component, no selection or marker change.
    fixture.write("topbar/topbar.exe",legacy_bundle.get("topbar.exe").unwrap());
    let fresh=new.verify(NEW,NEW,false).unwrap().unwrap();
    let bundle=bundle::parse(fresh.bytes(),NEW,&expected).unwrap().unwrap();
    let repair=plan(&fixture,&fresh,&bundle);
    assert_eq!(repair.iter().map(|(path,_)|path.to_str().unwrap()).collect::<Vec<_>>(),["topbar/topbar.exe"]);
    transaction::apply_with_stage(&fixture.0,&journal,&repair,&allowed,prepare).unwrap();
    assert!(plan(&fixture,&fresh,&bundle).is_empty());
    assert!(!journal.exists());
    println!("signed package {} -> {}; verified payloads={}, first overlay writes={}, equal-version repair writes=1, launcher MOTW intact",old_release.digest(),release.digest(),expected.len(),actions.len());
}
