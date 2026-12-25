//! Accent-linked built-in wallpapers. Only a confirmed themed image or a known
//! gallery original may follow; never choose a new scene on a theme notification.
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    io::{self, Cursor, Read, Write},
    os::windows::{ffi::{OsStrExt, OsStringExt}, fs::MetadataExt},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering::SeqCst},
};
use windows_sys::Win32::{
    Foundation::*,
    Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT,
    System::{Registry::*, Threading::*},
    UI::WindowsAndMessaging::*,
};

const DIRECTORY: &str = "ThemeWallpapers";
const STATE_FILE: &str = "applied-v1.txt";
const PREFERENCE: &str = "match-theme-v1.txt";
const LIMIT: u64 = 8 * 1024 * 1024;
const WIDTHS: [(u32, u32); 2] = [(3840, 2160), PREVIEW_SIZE];
pub const PREVIEW_SIZE:(u32,u32)=(320,180);
const LEVELS: [u8; 7] = [0, 34, 72, 118, 166, 213, 255];

struct Asset { id: &'static str, full: &'static [u8], thumbnail: &'static [u8] }
macro_rules! assets {
    ($($id:literal),+) => { &[$(Asset { id: $id,
        full: include_bytes!(concat!("../../assets/elevenrust-wallpapers/tones/", $id, ".png")),
        thumbnail: include_bytes!(concat!("../../assets/elevenrust-wallpapers/tones/thumbs/", $id, ".png"))
    }),+] }
}
static ASSETS: &[Asset] = assets!("01", "02", "03", "04", "05", "06");

// Static originals of the six current compositions. Some older galleries
// reused these numbers for different artwork; those must not be relabeled.
const ORIGINALS: [(u64, &str); 6] = [
    (265870, "4ef429581728fb6375a7d97296c349eaf1b753fda111e84c398163315c44a564"),
    (258432, "55b859c7b2e37fdb3c9aa171341ac9574dec0fe972aa475072d8d361e4039eb8"),
    (292333, "263c8ee64de17022196da347d8902d7ae8bd7421e84b6d18100881e18c3168b3"),
    (251046, "28da885e301335073c80218f0367807c191f4350876669d7bcf44e1daf2d3ef5"),
    (277733, "49664e5ef7267e88e790ffa4058bb099ac258ccc7cbc2ebe555c5cc8d24b500f"),
    (237941, "61ebb1103c59fca9fc818e2502a53ef6db718785e21322566674e411f11b9435"),
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Palette { accent: u32, bg: u32 }
impl Palette {
    pub fn new(accent: u32, bg: u32) -> Self { Self { accent: accent & 0xffffff, bg: bg & 0xffffff } }
    pub fn saved() -> Self {
        let (accent, bg) = crate::style::wallpaper_colors();
        Self::new(accent, bg)
    }
    fn light(self) -> bool {
        let [r,g,b] = rgb(self.bg).map(u32::from);
        (r * 2126 + g * 7152 + b * 722) / 10000 > 135
    }
    fn ramp(self) -> [[u8; 3]; 256] {
        let a = rgb(self.accent);
        let bg = rgb(self.bg);
        let white = [255; 3];
        let black = [0; 3];
        let stops = if self.light() {
            let base = mix(white, bg, 59);
            [base, mix(base,a,12), mix(base,a,25), mix(base,a,43), mix(base,a,68), mix(base,a,36), mix(base,white,86)]
        } else {
            let night = mix(black, mix(bg,a,14), 48);
            let visible = if a.iter().copied().max().unwrap_or(0) < 100 { mix(a,white,26) } else { a };
            [night, mix(night,visible,12), mix(night,visible,32), mix(night,visible,61), visible, mix(visible,white,34), mix(visible,white,72)]
        };
        std::array::from_fn(|i| {
            let hi = LEVELS.iter().position(|&p| usize::from(p) >= i).unwrap_or(6);
            if hi == 0 { stops[0] } else {
                let lo = usize::from(LEVELS[hi-1]);
                let span = usize::from(LEVELS[hi]) - lo;
                mix(stops[hi-1], stops[hi], (((i-lo)*100+span/2)/span) as u16)
            }
        })
    }
}
fn rgb(c: u32) -> [u8; 3] { [c as u8, (c >> 8) as u8, (c >> 16) as u8] }
fn mix(a: [u8; 3], b: [u8; 3], weight: u16) -> [u8; 3] {
    std::array::from_fn(|i| ((u16::from(a[i]) * (100-weight) + u16::from(b[i]) * weight + 50)/100) as u8)
}

fn tone_mask(bytes:&[u8], size:(u32,u32)) -> io::Result<image::GrayImage> {
    let mask=image::load_from_memory_with_format(bytes,image::ImageFormat::Png)
        .map_err(|e|io::Error::new(io::ErrorKind::InvalidData,e))?.into_luma8();
    if mask.dimensions()!=size { return Err(io::Error::new(io::ErrorKind::InvalidData,"invalid wallpaper tone dimensions")) }
    Ok(mask)
}

fn full_jpeg(bytes:&[u8], palette:Palette) -> io::Result<Vec<u8>> {
    let mask=tone_mask(bytes,WIDTHS[0])?;
    let (w,h)=mask.dimensions();
    let ramp=palette.ramp();
    let mut pixels=Vec::with_capacity(w as usize * h as usize * 3);
    for level in mask.into_raw() { pixels.extend_from_slice(&ramp[level as usize]); }
    let mut out=Cursor::new(Vec::new());
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out,93)
        .encode(&pixels,w,h,image::ExtendedColorType::Rgb8).map_err(|e|io::Error::new(io::ErrorKind::InvalidData,e))?;
    Ok(out.into_inner())
}

/// Top-down native Windows DIB pixels. Never compress a thumbnail only to decode it again on paint.
pub fn thumbnail_bgrx(index:usize,palette:Palette) -> Option<Vec<u32>> {
    let mask=tone_mask(ASSETS.get(index)?.thumbnail,PREVIEW_SIZE).ok()?;
    let ramp=palette.ramp().map(|[r,g,b]|u32::from_le_bytes([b,g,r,0]));
    Some(mask.iter().map(|&v|ramp[v as usize]).collect())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Selection { index: usize, palette: Palette }
impl Selection {
    fn key(self) -> String { format!("{}-{:06x}-{:06x}", ASSETS[self.index].id, self.palette.accent, self.palette.bg) }
    fn from_key(key: &str) -> Option<Self> {
        let (id, tail) = key.split_once('-')?;
        let (accent, bg) = tail.split_once('-')?;
        let index = ASSETS.iter().position(|a| a.id == id)?;
        if accent.len() != 6 || bg.len() != 6 { return None }
        let selection = Self { index, palette: Palette::new(u32::from_str_radix(accent,16).ok()?,u32::from_str_radix(bg,16).ok()?) };
        (selection.key() == key).then_some(selection)
    }
    fn file(self, dir: &Path) -> PathBuf { dir.join(format!("er-{}.jpg",self.key())) }
}
fn dir() -> io::Result<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).filter(|p| p.is_absolute())
        .map(|p| p.join("ElevenRust").join(DIRECTORY))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "local profile unavailable"))
}
fn plain(m: &fs::Metadata) -> bool { m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0 }

fn marked(dir: &Path) -> Option<Selection> {
    let mut record=String::new();
    let path = dir.join(STATE_FILE);
    let meta = fs::symlink_metadata(&path).ok()?;
    if !plain(&meta) || !meta.is_file() || meta.len() > 79 { return None }
    fs::File::open(path).ok()?.take(80).read_to_string(&mut record).ok()?;
    Selection::from_key(record.trim_end_matches('\n'))
}
fn complete_cache_file(file: &mut fs::File, size:u64) -> io::Result<bool> {
    use std::io::{Seek, SeekFrom};
    if size < 5 { return Ok(false) }
    let mut head=[0;3]; let mut tail=[0;2];
    file.read_exact(&mut head)?;
    file.seek(SeekFrom::End(-2))?;
    file.read_exact(&mut tail)?;
    Ok(head==[0xff,0xd8,0xff] && tail==[0xff,0xd9])
}

fn cache(dir: &Path, selected: Selection) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let path=selected.file(dir);
    let partial=match fs::symlink_metadata(&path) {
        Ok(m) if m.is_file() && plain(&m) && m.len()<=LIMIT => {
            let mut file=fs::File::open(&path)?;
            if complete_cache_file(&mut file,m.len())? { return Ok(path) }
            let mut prefix=Vec::new();
            use std::io::Seek;
            file.rewind()?;
            file.take(LIMIT+1).read_to_end(&mut prefix)?;
            Some(prefix)
        }
        Ok(_) => return Err(io::Error::new(io::ErrorKind::InvalidData,"unsafe managed wallpaper cache entry")),
        Err(e) if e.kind()==io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    let magic=b"\xff\xd8\xff";
    if partial.as_ref().is_some_and(|p| !p.starts_with(magic) && !magic.starts_with(p)) {
        return Err(io::Error::new(io::ErrorKind::InvalidData,"unrecognized wallpaper cache entry"));
    }
    let bytes=full_jpeg(ASSETS[selected.index].full, selected.palette)?;
    // Recover partial output left by the old direct writer, but never replace unrelated content.
    if partial.as_ref().is_some_and(|p| !bytes.starts_with(p)) {
        return Err(io::Error::new(io::ErrorKind::InvalidData,"unrecognized wallpaper cache entry"));
    }
    let stamp=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let tmp=dir.join(format!(".er-{}-{}-{stamp}.tmp",selected.key(),std::process::id()));
    let mut file=OpenOptions::new().write(true).create_new(true).open(&tmp)?;
    let result=file.write_all(&bytes).and_then(|_|file.sync_all());
    drop(file);
    let result=result.and_then(|_|fs::rename(&tmp,&path));
    if let Err(e)=result { let _=fs::remove_file(&tmp); return Err(e) }
    Ok(path)
}
fn trim_cache(dir: &Path, keep: &Path) {
    let Ok(it)=fs::read_dir(dir) else { return; };
    let mut old=it.filter_map(Result::ok).filter_map(|e| {
        let p=e.path();
        if p==keep { return None }
        let m=fs::symlink_metadata(&p).ok()?;
        if !m.is_file() || !plain(&m) { return None }
        Selection::from_key(p.file_stem()?.to_str()?.strip_prefix("er-")?)?;
        (p.extension()?.to_str()? == "jpg").then_some((m.modified().ok(),p))
    }).collect::<Vec<_>>();
    old.sort_unstable_by(|a,b|b.0.cmp(&a.0));
    for (_,path) in old.into_iter().skip(7) { let _=fs::remove_file(path); }
}

struct Lock(HANDLE);
impl Lock {
    fn take(wait_ms: u32) -> io::Result<Self> {
        let name: Vec<u16>="Local\\ElevenRust.BundledWallpaper.v1".encode_utf16().chain([0]).collect();
        unsafe {
            let h=CreateMutexW(std::ptr::null(),0,name.as_ptr());
            if h.is_null() { return Err(io::Error::last_os_error()) }
            if matches!(WaitForSingleObject(h,wait_ms), WAIT_OBJECT_0 | WAIT_ABANDONED) { Ok(Self(h)) }
            else { CloseHandle(h); Err(io::Error::new(io::ErrorKind::WouldBlock,"a wallpaper change is already running")) }
        }
    }
}
impl Drop for Lock { fn drop(&mut self) { unsafe { ReleaseMutex(self.0); CloseHandle(self.0); } } }

fn current_path() -> Option<PathBuf> {
    let mut buf=[u16::MAX; MAX_PATH as usize];
    if unsafe { SystemParametersInfoW(SPI_GETDESKWALLPAPER,buf.len() as u32,buf.as_mut_ptr().cast(),0) } == 0 { return None }
    let n=buf.iter().position(|&v|v==0).filter(|&n| n>0 && n+1<buf.len())?;
    let path = PathBuf::from(std::ffi::OsString::from_wide(&buf[..n]));
    path.is_absolute().then_some(path)
}

fn set(path: &Path) -> io::Result<()> {
    let mut text: Vec<_>=path.as_os_str().encode_wide().chain([0]).collect();
    if unsafe { SystemParametersInfoW(SPI_SETDESKWALLPAPER,0,text.as_mut_ptr().cast(),SPIF_UPDATEINIFILE|SPIF_SENDCHANGE) } == 0 {
        Err(io::Error::last_os_error())
    } else { Ok(()) }
}

#[derive(Debug, PartialEq, Eq)]
struct Active { index: usize, palette: Option<Palette> }

fn plain_directory(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && plain(&m))
}

fn original_index(dir: &Path, path: &Path) -> Option<usize> {
    let original_dir = dir.parent()?.join("Wallpapers");
    if path.parent()? != original_dir || !plain_directory(dir.parent()?) || !plain_directory(&original_dir) { return None }
    let name = path.file_name()?.to_str()?.strip_suffix(".jpg")?;
    let id = if let Some((id, suffix)) = name.split_once('-') {
        let n = suffix.parse::<u8>().ok()?;
        if !(1..=63).contains(&n) || n.to_string() != suffix { return None }
        id
    } else { name };
    let index = ASSETS.iter().position(|a| a.id == id)?;
    let meta = fs::symlink_metadata(path).ok()?;
    let (length, digest) = ORIGINALS[index];
    if !meta.is_file() || !plain(&meta) || meta.len() != length { return None }
    let mut data = Vec::with_capacity(length as usize);
    fs::File::open(path).ok()?.take(length+1).read_to_end(&mut data).ok()?;
    (data.len() as u64 == length && format!("{:x}", Sha256::digest(&data)) == digest).then_some(index)
}

fn file_stamp(path: &Path) -> Option<(u64,u64,u64)> {
    let m = fs::symlink_metadata(path).ok()?;
    (m.is_file() && plain(&m) && (5..=LIMIT).contains(&m.len()))
        .then_some((m.len(),m.last_write_time(),m.creation_time()))
}

fn matches_follow(dir: &Path, path: &Path) -> Option<Active> {
    if dir.parent().is_some_and(plain_directory) && path.parent() == Some(dir) && plain_directory(dir) {
        let (len,_,_)=file_stamp(path)?;
        let mut file=fs::File::open(path).ok()?;
        if !complete_cache_file(&mut file,len).ok()? { return None }
        if let Some(old) = marked(dir).filter(|s| s.file(dir) == path) {
            return Some(Active { index: old.index, palette: Some(old.palette) });
        }
        // Versions that removed the marker when matching was disabled can
        // still have the exact themed image active. A name alone isn't proof.
        let key=path.file_name()?.to_str()?.strip_prefix("er-")?.strip_suffix(".jpg")?;
        let old=Selection::from_key(key)?;
        let mut bytes=Vec::with_capacity(len as usize);
        use std::io::Seek;
        file.rewind().ok()?;
        file.take(len+1).read_to_end(&mut bytes).ok()?;
        if full_jpeg(ASSETS[old.index].full,old.palette).ok()? == bytes {
            return Some(Active { index: old.index, palette: Some(old.palette) });
        }
        return None;
    }
    original_index(dir, path).map(|index| Active { index, palette: None })
}

fn save_current(dir: &Path, selected: Selection, path: &Path) -> io::Result<()> {
    crate::style::write_atomic(dir, STATE_FILE, &selected.key())?;
    trim_cache(dir, path);
    Ok(())
}

pub fn apply(index:usize) -> io::Result<bool> {
    if index>=ASSETS.len() { return Err(io::Error::new(io::ErrorKind::InvalidInput,"unknown bundled wallpaper")) }
    let _lock=Lock::take(0)?;
    let dir = dir()?;
    check_policy()?;
    let next = Selection { index, palette: Palette::saved() };
    let path = cache(&dir, next)?;
    check_policy()?;
    set(&path)?;
    if check_policy().is_err() || current_path().as_deref() != Some(&path) { return Ok(false) }
    if unsafe { GetSystemMetrics(SM_CMONITORS) } == 1 {
        save_current(&dir,next,&path)?;
    } else {
        crate::style::write_atomic(&dir, STATE_FILE, &next.key())?;
    }
    Ok(true)
}

pub fn preference() -> bool {
    dir().ok().is_some_and(|d| pref_at(&d))
}

fn pref_at(dir:&Path) -> bool {
    let path=dir.join(PREFERENCE);
    match fs::symlink_metadata(&path) {
        Ok(m) if plain(&m) && m.is_file() && m.len() < 16 => fs::read_to_string(path).is_ok_and(|text| text.trim()=="on"),
        Err(e) => e.kind()==io::ErrorKind::NotFound,
        _ => false,
    }
}

fn create_owned_dir(path: &Path) -> io::Result<()> {
    match fs::create_dir(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind()==io::ErrorKind::AlreadyExists && plain_directory(path) => Ok(()),
        Err(e) => Err(e),
    }
}

fn save_preference(dir: &Path, on: bool) -> io::Result<()> {
    let parent = dir.parent().ok_or(io::ErrorKind::InvalidInput)?;
    create_owned_dir(parent)?;
    create_owned_dir(dir)?;
    let path = dir.join(PREFERENCE);
    match fs::symlink_metadata(&path) {
        Ok(m) if plain(&m) && m.is_file() => {},
        Err(e) if e.kind()==io::ErrorKind::NotFound => {},
        Ok(_) => return Err(io::ErrorKind::InvalidData.into()),
        Err(e) => return Err(e),
    }
    // Turning off freezes the current colors. Keep provenance so re-enabling
    // can resume matching without reselecting the same wallpaper.
    crate::style::write_atomic(dir,PREFERENCE,if on { "on" } else { "off" })
}

pub fn set_preference(on:bool) -> io::Result<()> {
    save_preference(&dir()?, on)?;
    if on { schedule_refresh(); }
    Ok(())
}

fn background_can_follow(monitors: i32, video_settings: Option<&Path>) -> bool {
    // SPI changes the desktop as a whole. A missing video configuration is
    // normal even though %APPDATA% always provides a path to it.
    if monitors != 1 { return false }
    let Some(path) = video_settings else { return false };
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) => return e.kind()==io::ErrorKind::NotFound,
    };
    const MAX: u64 = 64 * 1024;
    if !meta.is_file() || !plain(&meta) || meta.len() > MAX { return false }
    let mut content = String::new();
    fs::File::open(path).and_then(|f| f.take(MAX+1).read_to_string(&mut content))
        .is_ok_and(|n| n as u64 <= MAX && !crate::live_wallpaper::Live::parse(&content).active())
}

fn follow_current() -> Option<PathBuf> {
    if !background_can_follow(unsafe { GetSystemMetrics(SM_CMONITORS) }, crate::live_wallpaper::file().as_deref()) { return None }
    current_path()
}

fn refresh_in(
    dir: &Path,
    palette: Palette,
    current: impl Fn() -> Option<PathBuf>,
    check_policy: impl Fn() -> io::Result<()>,
    set: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<bool> {
    if !pref_at(dir) { return Ok(false) }
    let Some(expected) = current() else { return Ok(false) };
    if marked(dir).is_some_and(|s| s.palette == palette && s.file(dir) == expected) { return Ok(false) }
    let Some(active) = matches_follow(dir, &expected) else { return Ok(false) };
    let stamp = file_stamp(&expected);
    if active.palette == Some(palette) { return Ok(false) }
    check_policy()?;
    let next = Selection { index: active.index, palette };
    // Reject redirected product directories before creating or writing any files.
    create_owned_dir(dir)?;
    let path = cache(dir, next)?;
    check_policy()?;
    if current().as_deref() != Some(&expected) || !pref_at(dir)
        || stamp.is_none() || stamp != file_stamp(&expected)
    {
        return Ok(false);
    }
    set(&path)?;
    if check_policy().is_err() || current().as_deref() != Some(&path) { return Ok(false) }
    save_current(dir, next, &path)?;
    Ok(true)
}

fn refresh() -> io::Result<()> {
    // A different process may still be finishing the previous mode/accent.
    // Wait only on this background worker, then read the newest saved palette.
    let _lock=Lock::take(3000)?;
    let dir=dir()?;
    crate::style::refresh_user_appearance();
    refresh_in(&dir, Palette::saved(), follow_current, check_policy, set)?;
    Ok(())
}

/// Coalesce theme broadcasts off the UI thread. Render only for a proven active
/// gallery picture, never after a user chooses a personal Windows wallpaper.
pub fn schedule_refresh() {
    static RUNNING:AtomicBool=AtomicBool::new(false);
    static PENDING:AtomicBool=AtomicBool::new(false);
    PENDING.store(true,SeqCst);
    if RUNNING.swap(true,SeqCst){return}
    if std::thread::Builder::new().name("elevenrust-wallpaper".into()).spawn(||loop {
        PENDING.store(false,SeqCst);
        let _=refresh();
        RUNNING.store(false,SeqCst);
        if !PENDING.load(SeqCst) || RUNNING.swap(true,SeqCst) { break }
    }).is_err(){RUNNING.store(false,SeqCst)}
}

/// Same Windows policy as the still-image gallery, checking existence without reading a
/// forced network path. An unreadable key is a reason not to change the wallpaper.
fn check_policy() -> io::Result<()> {
    let wide=|s:&str|s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let active=wide(r"Software\Microsoft\Windows\CurrentVersion\Policies\ActiveDesktop");
    let system=wide(r"Software\Microsoft\Windows\CurrentVersion\Policies\System");
    let lock=wide("NoChangingWallPaper");
    let forced=wide("Wallpaper");
    let absent=|r|matches!(r,ERROR_FILE_NOT_FOUND|ERROR_PATH_NOT_FOUND);
    for root in [HKEY_CURRENT_USER,HKEY_LOCAL_MACHINE] {
        let (mut value,mut size)=(0u32,4u32);
        let a=unsafe{RegGetValueW(root,active.as_ptr(),lock.as_ptr(),RRF_RT_REG_DWORD,
            std::ptr::null_mut(),(&raw mut value).cast(),&mut size)};
        let mut len=0;
        let b=unsafe{RegGetValueW(root,system.as_ptr(),forced.as_ptr(),RRF_RT_REG_SZ|RRF_RT_REG_EXPAND_SZ|RRF_NOEXPAND,
            std::ptr::null_mut(),std::ptr::null_mut(),&mut len)};
        if !((absent(a)||a==ERROR_SUCCESS&&size==4&&value==0)&&absent(b)) {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied,
                crate::t!("Политика Windows блокирует обои или недоступна для проверки.", "Windows wallpaper policy blocks the change or could not be checked.")));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
            let path = std::env::temp_dir().join(format!("elevenrust-wallpaper-test-{}-{stamp}", std::process::id()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Fixture { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

    #[test]
    fn resolving_appdata_does_not_mean_there_is_an_active_video() {
        let fixture = Fixture::new();
        let path = fixture.0.join("wallpaper.txt");
        assert!(background_can_follow(1, Some(&path)), "normal APPDATA resolves a path even if no video was configured");
        fs::write(&path, "volume=25\nvideo=\n").unwrap();
        assert!(background_can_follow(1, Some(&path)), "persisted empty video selection is not an active video");
        for content in ["video=C:\\video.mp4", "monitor=fixture-display\tC:\\video.mp4"] {
            fs::write(&path, content).unwrap();
            assert!(!background_can_follow(1, Some(&path)));
        }
        fs::remove_file(&path).unwrap();
        assert!(!background_can_follow(2, Some(&path)));
        assert!(!background_can_follow(1, None), "unavailable profile cannot rule out a video");
        fs::create_dir(&path).unwrap();
        assert!(!background_can_follow(1, Some(&path)), "an unreadable configuration does not allow writes");
    }

    #[test]
    fn recognizes_a_verified_static_original_but_not_a_similarly_named_personal_file() {
        let fixture = Fixture::new();
        let dir = fixture.0.join(DIRECTORY);
        let originals = fixture.0.join("Wallpapers");
        fs::create_dir(&originals).unwrap();
        let original = originals.join("03-5.jpg");
        let bytes = include_bytes!("../../assets/elevenrust-wallpapers/03.jpg");
        fs::write(&original, bytes).unwrap();
        assert_eq!(matches_follow(&dir, &original).map(|s| s.index), Some(2));
        fs::write(&original, b"personal photo").unwrap();
        assert_eq!(matches_follow(&dir, &original), None);
        let misleading = originals.join("03-65.jpg");
        fs::write(&misleading, bytes).unwrap();
        assert_eq!(matches_follow(&dir, &misleading), None);
        let outside = fixture.0.join("03.jpg");
        fs::write(&outside, bytes).unwrap();
        assert_eq!(matches_follow(&dir, &outside), None);
    }

    #[test]
    fn an_already_tinted_stillwater_can_recover_its_missing_marker() {
        let fixture=Fixture::new();
        let dir=fixture.0.join(DIRECTORY);
        let pink=Selection {index:4,palette:Palette::new(0x693afa,0x171320)};
        let current=cache(&dir,pink).unwrap();
        assert!(marked(&dir).is_none());
        let old=Active { index:4,palette:Some(pink.palette) };
        assert_eq!(matches_follow(&dir,&current),Some(old), "earlier editions removed the marker when follow was turned off");
        let mut changed=fs::read(&current).unwrap();
        changed[10]^=1;
        fs::write(&current,changed).unwrap();
        assert_eq!(matches_follow(&dir,&current),None,"an otherwise valid JPEG with a managed name is not sufficient provenance");
    }

    #[test]
    fn mode_and_accent_follow_the_existing_image_without_another_apply() {
        use std::cell::{Cell, RefCell};
        let fixture = Fixture::new();
        let dir = fixture.0.join(DIRECTORY);
        let originals = fixture.0.join("Wallpapers");
        fs::create_dir(&originals).unwrap();
        let original=originals.join("05.jpg");
        let original_data=include_bytes!("../../assets/elevenrust-wallpapers/05.jpg");
        fs::write(&original, original_data).unwrap();
        let current=RefCell::new(Some(original.clone()));
        let writes=Cell::new(0);
        let change=|palette| refresh_in(&dir,palette,|| current.borrow().clone(),|| Ok(()),|path| {
            writes.set(writes.get()+1);
            current.replace(Some(path.to_owned()));
            Ok(())
        });
        let light=Palette::new(0x7531ec,0xf2eded);
        let dark=Palette::new(0x7531ec,0x131127);
        let accent=Palette::new(0x5abe2c,0x151d13);
        assert!(change(light).unwrap(), "default follows an already selected library image");
        let light_file=current.borrow().clone().unwrap();
        let light_pixels=fs::read(light_file).unwrap();
        assert_eq!(marked(&dir).unwrap().index,4);
        assert!(!change(light).unwrap(), "a duplicate notification does not rerender");
        assert!(change(dark).unwrap(), "same accent follows light to dark");
        let dark_bytes=fs::read(current.borrow().as_ref().unwrap()).unwrap();
        assert_ne!(light_pixels,dark_bytes);
        save_preference(&dir,false).unwrap();
        let saved_dark=current.borrow().clone();
        assert!(!change(accent).unwrap(), "off freezes the current colors");
        assert_eq!(*current.borrow(),saved_dark);
        assert_eq!(marked(&dir).unwrap().palette,dark);
        save_preference(&dir,true).unwrap();
        assert!(change(accent).unwrap(), "on catches up without using Apply");
        let state=marked(&dir).unwrap();
        assert_eq!(state,Selection { index:4,palette:accent });
        assert_ne!(fs::read(current.borrow().as_ref().unwrap()).unwrap(),dark_bytes);
        assert_eq!(fs::read(original).unwrap(),original_data, "migration never rewrites the originally selected file");
        // Windows changes to a personal picture even though the old marker is retained.
        current.replace(Some(fixture.0.join("personal.jpg")));
        assert!(!change(light).unwrap());
        assert_eq!(writes.get(),3);
    }

    #[test]
    fn refresh_rechecks_the_active_source_video_monitor_and_policy_after_rendering() {
        use std::cell::Cell;
        let fixture = Fixture::new();
        let dir = fixture.0.join(DIRECTORY);
        let originals = fixture.0.join("Wallpapers");
        fs::create_dir(&originals).unwrap();
        let original=originals.join("01.jpg");
        fs::write(&original, include_bytes!("../../assets/elevenrust-wallpapers/01.jpg")).unwrap();
        let palette=Palette::new(0xfe8612,0x11163a);
        let video=fixture.0.join("wallpaper.txt");
        for guard in ["personal", "video", "monitor", "off", "policy"] {
            save_preference(&dir,true).unwrap();
            let count=Cell::new(0);
            let policy=Cell::new(0);
            let result=refresh_in(&dir,palette,|| {
                let previous=count.get();
                count.set(previous+1);
                if previous!=0 {
                    match guard {
                        "personal" => return Some(fixture.0.join("personal.jpg")),
                        "video" => fs::write(&video, "video=fixture.mp4").unwrap(),
                        "off" => save_preference(&dir,false).unwrap(),
                        _ => {},
                    }
                }
                let monitors=if previous>0 && guard=="monitor" {2} else {1};
                // The production eligibility check also runs on final readback.
                background_can_follow(monitors,Some(&video)).then(|| original.clone())
            },|| {
                let previous=policy.get();
                policy.set(previous+1);
                if previous>0 && guard=="policy" { Err(io::ErrorKind::PermissionDenied.into()) } else { Ok(()) }
            },|_| panic!("must not replace a changed or protected desktop"));
            if guard=="policy" { assert_eq!(result.unwrap_err().kind(),io::ErrorKind::PermissionDenied); }
            else { assert!(!result.unwrap(),"{guard}"); }
            assert!(marked(&dir).is_none());
            let _=fs::remove_file(&video);
        }
    }

    #[test]
    fn accent_and_mode_change_the_same_tone_map() {
        let blue=Palette::new(0xf08030,0x161616);
        let rose=Palette::new(0x6330f0,0x161616);
        let light=Palette::new(0xf08030,0xf3f3f3);
        assert_eq!(blue.ramp()[166],rgb(blue.accent));
        assert_ne!(blue.ramp()[166],rose.ramp()[166]);
        assert!(light.ramp()[0].iter().all(|&x|x>210));
        assert!(blue.ramp()[0].iter().all(|&x|x<50));
        let a=thumbnail_bgrx(0,blue).unwrap();
        let b=thumbnail_bgrx(0,rose).unwrap();
        assert_ne!(a,b);
        assert_eq!(a.len(),(PREVIEW_SIZE.0*PREVIEW_SIZE.1) as usize);
    }

    #[test]
    fn all_six_previews_are_valid_and_recolor() {
        for i in 0..ASSETS.len() {
            let a=thumbnail_bgrx(i,Palette::new(0xf08030,0x141414)).unwrap();
            let b=thumbnail_bgrx(i,Palette::new(0x205bcc,0xf3f3f3)).unwrap();
            assert_ne!(a,b);
            assert_eq!(b.len(),320*180);
            assert!(b.iter().all(|v|v >> 24 == 0));
            assert!(b.windows(2).any(|w|w[0]!=w[1]));
        }
    }

    #[test]
    fn a_partial_owned_jpeg_is_repaired_but_other_contents_are_not_replaced() {
        let nanos=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir=std::env::temp_dir().join(format!("elevenrust-cache-test-{}-{nanos}",std::process::id()));
        fs::create_dir(&dir).unwrap();
        let selection=Selection{index:0,palette:Palette::new(0xf08030,0x141414)};
        let file=selection.file(&dir);
        fs::write(&file,b"\xff\xd8\xff").unwrap();
        let repaired=cache(&dir,selection).and_then(fs::read);
        fs::write(&file,b"unrelated file").unwrap();
        let refused=cache(&dir,selection).is_err();
        let preserved=fs::read(&file).unwrap();
        fs::remove_file(file).unwrap();
        fs::remove_dir(dir).unwrap();
        let img=image::load_from_memory_with_format(&repaired.unwrap(),image::ImageFormat::Jpeg).unwrap();
        assert_eq!((img.width(),img.height()),(3840,2160));
        assert!(refused);
        assert_eq!(&preserved,b"unrelated file");
    }

    #[test]
    fn only_the_last_owned_wallpaper_can_follow() {
        let serial=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir=std::env::temp_dir().join(format!("elevenrust-follow-test-{}-{serial}",std::process::id()));
        fs::create_dir(&dir).unwrap();
        let s=Selection{index:2,palette:Palette::new(0xff732b,0x1a1a1a)};
        fs::write(dir.join(STATE_FILE),s.key()).unwrap();
        fs::write(s.file(&dir), b"\xff\xd8\xff\xff\xd9").unwrap();
        assert_eq!(matches_follow(&dir,&s.file(&dir)),Some(Active { index:s.index,palette:Some(s.palette) }));
        assert_eq!(matches_follow(&dir,Path::new(r"C:\Pictures\personal.jpg")),None);
        assert!(Selection::from_key("../01-000000-ffffff").is_none());
        assert!(pref_at(&dir));
        fs::write(dir.join(PREFERENCE),"off").unwrap();
        assert!(!pref_at(&dir));
        fs::remove_file(dir.join(PREFERENCE)).unwrap();
        fs::remove_file(dir.join(STATE_FILE)).unwrap();
        fs::remove_file(s.file(&dir)).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
