//! Migrate only installer-owned all-users Start links. Never resolve or follow a shortcut.
use std::{collections::HashMap, ffi::{OsStr, OsString}, fs, io::{self, Read}, os::windows::{ffi::{OsStrExt, OsStringExt}, fs::MetadataExt}, path::{Component, Path, PathBuf, Prefix}};
use windows::{core::{Interface, PCWSTR}, Win32::{System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateGuid, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile, STGM}, UI::Shell::{FOLDERID_CommonPrograms, IShellLinkW, KF_FLAG_DEFAULT, KF_FLAG_DEFAULT_PATH, SHGetKnownFolderPath, SLGP_RAWPATH, ShellLink}}};
use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, MoveFileW};
use windows_sys::Win32::UI::Shell::{SHCNE_CREATE, SHCNE_DELETE, SHCNE_RENAMEITEM};
use winrust_common::{tables, Lang};
use super::wintools_links::{WT_LINKS, names};

fn wide(s: &OsStr) -> Vec<u16> { s.encode_wide().chain([0]).collect() }
fn plain(m: &fs::Metadata) -> bool { m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0 }

fn safe_dir(path: &Path) -> bool {
    path.is_absolute() && matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        && path.ancestors().all(|dir| fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir() && plain(&m)))
}

pub(crate) fn programs() -> io::Result<PathBuf> {
    let fetch = |flags| unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_CommonPrograms, flags, None).map_err(io::Error::other)?;
        if p.is_null() { return Err(io::Error::other("Missing shared Programs directory")); }
        let path = PathBuf::from(OsString::from_wide(p.as_wide()));
        CoTaskMemFree(Some(p.0.cast()));
        Ok(path)
    };
    let path = fetch(KF_FLAG_DEFAULT)?;
    if path != fetch(KF_FLAG_DEFAULT_PATH)? || !safe_dir(&path) { return Err(io::Error::other("Shared Programs is not its standard local directory")); }
    Ok(path)
}

fn same_payload(path: &Path, bytes: &[u8]) -> bool {
    if !path.parent().is_some_and(safe_dir) || !fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && plain(&m) && m.len() == bytes.len() as u64) { return false; }
    let Ok(mut f) = fs::File::open(path) else { return false };
    let mut block = [0u8; 32768];
    bytes.chunks(block.len()).all(|expected| f.read_exact(&mut block[..expected.len()]).is_ok() && &block[..expected.len()] == expected)
}

fn owned(path: &Path, exe: &Path, arg: &str) -> bool {
    if !fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && plain(&m) && m.len() < 1024*1024) { return false; }
    let read = || unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        l.cast::<IPersistFile>()?.Load(PCWSTR(wide(path.as_os_str()).as_ptr()), STGM(0))?;
        let mut buf = vec![0; 32768];
        l.GetPath(&mut buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)?;
        let target = String::from_utf16_lossy(&buf[..buf.iter().position(|&n| n==0).unwrap_or(buf.len())]);
        if !exe.to_str().is_some_and(|expected| target.eq_ignore_ascii_case(expected)) { return Ok(false); }
        buf.fill(0);
        l.GetArguments(&mut buf)?;
        Ok::<_, windows::core::Error>(buf[..buf.iter().position(|&n| n==0).unwrap_or(buf.len())].iter().copied().eq(arg.encode_utf16()))
    };
    read().unwrap_or(false)
}

/// Tell the Windows app catalog exactly which link changed; do not reset anyone's index or pins.
#[cfg(not(test))]
fn announce(event: u32, path: &Path, new_path: Option<&Path>) {
    use windows_sys::Win32::UI::Shell::{SHChangeNotify, SHCNF_PATHW, SHCNF_FLUSHNOWAIT};
    let from = wide(path.as_os_str());
    let to = new_path.map(|p| wide(p.as_os_str()));
    unsafe { SHChangeNotify(event as i32, SHCNF_PATHW | SHCNF_FLUSHNOWAIT, from.as_ptr().cast(),
        to.as_ref().map_or(std::ptr::null(), |p| p.as_ptr().cast())); }
}
#[cfg(test)]
fn announce(_: u32, _: &Path, _: Option<&Path>) {}

fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    let ok = unsafe { MoveFileW(wide(from.as_os_str()).as_ptr(), wide(to.as_os_str()).as_ptr()) };
    if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

fn make_link(path: &Path, exe: &Path, arg: &str, icon: i32) -> io::Result<()> {
    let id = unsafe { CoCreateGuid() }.map_err(io::Error::other)?;
    let temp = path.with_file_name(format!("ElevenRust-{id:?}.lnk"));
    fs::File::create_new(&temp)?;
    let result = (|| {
        unsafe {
            let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(io::Error::other)?;
            let dest = wide(exe.as_os_str());
            l.SetPath(PCWSTR(dest.as_ptr())).map_err(io::Error::other)?;
            l.SetArguments(PCWSTR(wide(OsStr::new(arg)).as_ptr())).map_err(io::Error::other)?;
            l.SetIconLocation(PCWSTR(dest.as_ptr()), icon).map_err(io::Error::other)?;
            l.cast::<IPersistFile>().and_then(|f| f.Save(PCWSTR(wide(temp.as_os_str()).as_ptr()), true)).map_err(io::Error::other)?;
        }
        if !owned(&temp, exe, arg) { return Err(io::Error::other("New shortcut did not verify")); }
        move_new(&temp, path)
    })();
    let _ = fs::remove_file(temp);
    result
}

struct Apartment;
impl Apartment {
    fn new() -> io::Result<Self> {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok().map_err(io::Error::other)?;
        Ok(Self)
    }
}
impl Drop for Apartment { fn drop(&mut self) { unsafe { CoUninitialize() }; } }

/// The caller already established the canonical installed launcher. Verify the optional component
/// against its own embedded payload before touching even a link to that component.
pub(crate) fn repair(pf: &Path, dir: &Path, lang: Lang, payload: &[(&str, &[u8])], handoff: bool) -> io::Result<usize> {
    if !safe_dir(dir) || !safe_dir(pf) { return Err(io::Error::other("Unsafe shortcut directory")); }
    let mut links = HashMap::new();
    // One listing, no recursive traversal or resolution of other apps' files.
    for e in fs::read_dir(dir)? {
        let e = e?;
        let p = e.path();
        if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) {
            if let Some(n) = p.file_stem().and_then(OsStr::to_str) { links.insert(n.to_lowercase(), p); }
        }
    }
    let _com = Apartment::new()?;
    let mut changed = 0;
    let mut verified = HashMap::new();
    let mut group = |rel: &str, image: &str, arg: &str, labels: Vec<&str>, preferred: &str, terminal: bool| -> io::Result<()> {
        let exe = pf.join(rel);
        // An absent old label needs no COM or payload access. A foreign current name is a collision, never a replacement.
        let old: Vec<_> = if terminal { Vec::new() } else { labels.iter()
            .filter_map(|label| links.get(&label.replace("ElevenRust", "WinRust").to_lowercase())).collect() };
        if terminal && !handoff && changed == 0 { return Ok(()); }
        if old.is_empty() && (!terminal || labels.iter().any(|label| links.contains_key(&label.to_lowercase()))) { return Ok(()); }
        if !*verified.entry(exe.clone()).or_insert_with(|| payload.iter().find(|x| x.0 == image).is_some_and(|(_, bytes)| same_payload(&exe, bytes))) { return Ok(()); }
        let dest = dir.join(format!("{preferred}.lnk"));
        let owned_current = labels.iter().filter_map(|label| links.get(&label.to_lowercase())).any(|p| owned(p,&exe,arg));
        // A foreign link already occupying an official name in any supported language is a collision.
        // Changing UI language is not permission to route around it and rename an old pin.
        if !owned_current && labels.iter().any(|label| links.contains_key(&label.to_lowercase())) { return Ok(()); }
        let mut done = owned_current;
        for p in old.into_iter().filter(|p| owned(p, &exe, arg)) {
            if !done {
                // Preserve original bytes, custom icon, working directory and other link data.
                if fs::symlink_metadata(&dest).is_ok() { return Ok(()); }
                move_new(p, &dest)?;
                if !owned(&dest, &exe, arg) { return Err(io::Error::other("Migrated shortcut did not verify")); }
                announce(SHCNE_RENAMEITEM, p, Some(&dest));
                done = true;
            } else { fs::remove_file(p)?; announce(SHCNE_DELETE, p, None); }
            changed += 1;
        }
        if !done && terminal && fs::symlink_metadata(&dest).is_err_and(|e| e.kind()==io::ErrorKind::NotFound) {
            make_link(&dest, &exe, arg, 8)?; announce(SHCNE_CREATE, &dest, None); changed += 1;
        }
        Ok(())
    };
    let mut problems = Vec::new();
    for (ru, en, mode) in WT_LINKS {
        let preferred = tables::text(lang,en).unwrap_or(if lang==Lang::Ru {ru} else {en});
        if let Err(e) = group(r"wintools\wintools.exe","wintools.exe",mode,names(ru,en),preferred,mode=="terminal") { problems.push(format!("{mode}: {e}")); }
    }
    for (rel,image,label) in [
        (r"winrust-files\rs-files.exe","rust-explorer.exe","ElevenRust Explorer"),
        (r"rust-settings\rust-settings.exe","rust-settings.exe","ElevenRust Settings"),
        (r"rust-shortcuts\rust-shortcuts.exe","rust-shortcuts.exe","ElevenRust Shortcuts"),
        (r"winrust-disk\wiztree.exe","wiztree.exe","ElevenRust Disk")
    ] { if let Err(e) = group(rel,image,"",vec![label],label,false) { problems.push(format!("{label}: {e}")); } }
    if problems.is_empty() { Ok(changed) } else { Err(io::Error::other(problems.join("; "))) }
}

#[cfg(test)]
pub(crate) fn native_fixture() {
    let _com = Apartment::new().unwrap();
    let root = std::env::temp_dir().join(format!("elevenrust-links-{:?}", unsafe { CoCreateGuid() }.unwrap()));
    fs::create_dir(&root).unwrap();
    struct Cleanup(PathBuf);
    impl Drop for Cleanup { fn drop(&mut self) { let _=fs::remove_dir_all(&self.0); } }
    let _cleanup = Cleanup(root.clone());
    let pf = root.join("Programs");
    let menu = root.join("Menu");
    let exe = pf.join("wintools").join("wintools.exe");
    fs::create_dir_all(exe.parent().unwrap()).unwrap();
    fs::create_dir(&menu).unwrap();
    fs::write(&exe, b"fixture bytes, not code").unwrap();
    let payload: &[(&str, &[u8])] = &[("wintools.exe", b"fixture bytes, not code")];
    let path = |s: &str| menu.join(format!("{s}.lnk"));
    let old=path("Блокнот WinRust");
    let current=path("Блокнот ElevenRust");
    let terminal=path("Командная строка ElevenRust");
    let unrelated=path("Калькулятор WinRust");
    let old_player=path("Плеер WinRust");
    let new_player=path("Плеер ElevenRust");
    let dead=path("Диспетчер устройств WinRust");
    let alias=path("My custom WinRust shortcut");
    let short=path("WinRust Notepad");
    make_link(&old,&exe,"notepad",0).unwrap();
    make_link(&short,&exe,"notepad",0).unwrap();
    make_link(&unrelated,&exe,"notepad other",1).unwrap();
    make_link(&alias,&exe,"notepad",0).unwrap();
    make_link(&old_player,&exe,"player",6).unwrap();
    make_link(&new_player,&pf.join("Other.exe"),"player",0).unwrap();
    fs::write(&dead,b"invalid shortcut").unwrap();
    let old_bytes=fs::read(&old).unwrap();
    let unchanged=|p: &Path| fs::read(p).unwrap();
    let originals:Vec<_>=[&unrelated,&new_player,&old_player,&dead,&alias].map(|p| unchanged(p)).into();
    // An unmatched payload must not create any shortcuts or migrate stale remnants.
    assert_eq!(repair(&pf,&menu,Lang::Ru,&[],true).unwrap(),0);
    // Preserve a personalized icon, arguments and target; never overwrite a colliding unrelated destination.
    assert_eq!(repair(&pf,&menu,Lang::Ru,payload,true).unwrap(),3);
    assert!(!old.exists() && !short.exists());
    assert_eq!(fs::read(&current).unwrap(), old_bytes);
    assert!(owned(&terminal,&exe,"terminal"));
    for (p,original) in [&unrelated,&new_player,&old_player,&dead,&alias].iter().zip(originals) { assert_eq!(fs::read(p).unwrap(), original); }
    assert_eq!(repair(&pf,&menu,Lang::En,payload,true).unwrap(),0);
    fs::remove_file(&terminal).unwrap();
    // An ordinary subsequent launch does not put back a deliberately removed Terminal link.
    assert_eq!(repair(&pf,&menu,Lang::Ru,payload,false).unwrap(),0);
    assert!(!terminal.exists());

    let locked=path("Просмотр событий WinRust");
    let old_notice=path("Уведомления WinRust");
    make_link(&locked,&exe,"events",3).unwrap();
    make_link(&old_notice,&exe,"notify",7).unwrap();
    use std::os::windows::fs::OpenOptionsExt;
    let hold=fs::OpenOptions::new().read(true).share_mode(1).open(&locked).unwrap();
    assert!(repair(&pf,&menu,Lang::Ru,payload,false).is_err());
    assert!(locked.exists());
    assert!(owned(&path("Уведомления ElevenRust"),&exe,"notify"),"one locked link must not stall other apps");
    drop(hold);
    assert_eq!(repair(&pf,&menu,Lang::Ru,payload,false).unwrap(),1);
    let junction=root.join("redirect");
    if std::os::windows::fs::symlink_dir(&menu,&junction).is_ok() {
        assert!(repair(&pf,&junction,Lang::Ru,payload,true).is_err());
        fs::remove_dir(junction).unwrap();
    }
}
