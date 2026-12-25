//! Accent-linked built-in wallpapers. The last confirmed path is the consent boundary:
//! an external wallpaper or an unreadable/managed Windows policy stops our updates.
use std::{
    fs::{self, OpenOptions},
    io::{self, Cursor, Read, Write},
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering::SeqCst},
};
use windows_sys::Win32::{
    Foundation::*,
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Palette { accent: u32, bg: u32 }
impl Palette {
    pub fn new(accent: u32, bg: u32) -> Self { Self { accent: accent & 0xffffff, bg: bg & 0xffffff } }
    pub fn saved() -> Self { let p = crate::style::pal(); Self::new(crate::style::effective_accent(), p.bg) }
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
fn marked(dir: &Path) -> Option<Selection> {
    let mut record=String::new();
    fs::File::open(dir.join(STATE_FILE)).ok()?.take(80).read_to_string(&mut record).ok()?;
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
        Ok(m) if m.is_file() && m.len()<=LIMIT => {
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
        if !m.is_file() { return None }
        Selection::from_key(p.file_stem()?.to_str()?.strip_prefix("er-")?)?;
        (p.extension()?.to_str()? == "jpg").then_some((m.modified().ok(),p))
    }).collect::<Vec<_>>();
    old.sort_unstable_by(|a,b|b.0.cmp(&a.0));
    for (_,path) in old.into_iter().skip(7) { let _=fs::remove_file(path); }
}

struct Lock(HANDLE);
impl Lock {
    fn take() -> io::Result<Self> {
        let name: Vec<u16>="Local\\ElevenRust.BundledWallpaper.v1".encode_utf16().chain([0]).collect();
        unsafe {
            let h=CreateMutexW(std::ptr::null(),0,name.as_ptr());
            if h.is_null() { return Err(io::Error::last_os_error()) }
            if matches!(WaitForSingleObject(h,0), WAIT_OBJECT_0 | WAIT_ABANDONED) { Ok(Self(h)) }
            else { CloseHandle(h); Err(io::Error::new(io::ErrorKind::WouldBlock,"a wallpaper change is already running")) }
        }
    }
}
impl Drop for Lock { fn drop(&mut self) { unsafe { ReleaseMutex(self.0); CloseHandle(self.0); } } }

fn current_is(expected: &Path) -> bool {
    let mut buf=[u16::MAX; MAX_PATH as usize];
    if unsafe { SystemParametersInfoW(SPI_GETDESKWALLPAPER,buf.len() as u32,buf.as_mut_ptr().cast(),0) } == 0 { return false }
    let Some(n)=buf.iter().position(|&v|v==0).filter(|&n| n>0 && n+1<buf.len()) else { return false };
    expected.as_os_str().encode_wide().eq(buf[..n].iter().copied())
}

fn set(path: &Path) -> io::Result<()> {
    let mut text: Vec<_>=path.as_os_str().encode_wide().chain([0]).collect();
    if unsafe { SystemParametersInfoW(SPI_SETDESKWALLPAPER,0,text.as_mut_ptr().cast(),SPIF_UPDATEINIFILE|SPIF_SENDCHANGE) } == 0 {
        Err(io::Error::last_os_error())
    } else { Ok(()) }
}

fn matches_follow(dir: &Path, is_current: impl FnOnce(&Path) -> bool) -> Option<Selection> {
    let s=marked(dir)?;
    is_current(&s.file(dir)).then_some(s)
}

fn apply_inner(dir:&Path, new:Selection, expected:Option<&Path>) -> io::Result<bool> {
    check_policy()?;
    let path=cache(dir,new)?;
    check_policy()?;
    // Another application or Windows may have changed the picture while the JPEG was being encoded.
    if expected.is_some_and(|p| !current_is(p)) { return Ok(false) }
    set(&path)?;
    if check_policy().is_err() || !current_is(&path) { return Ok(false) }
    crate::style::write_atomic(dir,STATE_FILE,&new.key())?;
    if unsafe { GetSystemMetrics(SM_CMONITORS) } == 1 { trim_cache(dir,&path); }
    Ok(true)
}

pub fn apply(index:usize) -> io::Result<bool> {
    if index>=ASSETS.len() { return Err(io::Error::new(io::ErrorKind::InvalidInput,"unknown bundled wallpaper")) }
    let _lock=Lock::take()?;
    apply_inner(&dir()?,Selection{index,palette:Palette::saved()},None)
}

pub fn preference() -> bool {
    dir().ok().is_some_and(|d| pref_at(&d))
}

fn pref_at(dir:&Path) -> bool {
    match fs::read_to_string(dir.join(PREFERENCE)) {
        Ok(text) => text.trim() == "on",
        Err(e) => e.kind()==io::ErrorKind::NotFound,
    }
}

/// The switch changes only the preference. An explicit gallery Apply opts the current
/// artwork into future refreshes; enabling it never changes a personal wallpaper.
pub fn set_preference(on:bool) -> io::Result<()> {
    let _lock=Lock::take()?;
    let dir=dir()?;
    fs::create_dir_all(&dir)?;
    crate::style::write_atomic(&dir,PREFERENCE,if on { "on" } else { "off" })?;
    if !on {
        match fs::remove_file(dir.join(STATE_FILE)) {
            Err(e) if e.kind()==io::ErrorKind::NotFound => {}
            other => other?,
        }
    }
    Ok(())
}

fn refresh() -> io::Result<()> {
    // SPI changes the desktop as a whole. Do not touch independent wallpapers on other screens.
    if unsafe { GetSystemMetrics(SM_CMONITORS) } != 1 || crate::live_wallpaper::file().is_some() { return Ok(()) }
    let dir=dir()?;
    let _lock=Lock::take()?;
    if !pref_at(&dir) { return Ok(()) }
    let Some(old)=matches_follow(&dir,current_is) else { return Ok(()) };
    let palette=Palette::saved();
    if old.palette!=palette { apply_inner(&dir,Selection{index:old.index,palette},Some(&old.file(&dir)))?; }
    Ok(())
}

/// Coalesce theme broadcasts off the UI thread. Reads policy and renders only for the last
/// confirmed gallery picture, never after a user chooses a personal Windows wallpaper.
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
        assert_eq!(matches_follow(&dir,|p|p==s.file(&dir)),Some(s));
        assert_eq!(matches_follow(&dir,|p|p==Path::new(r"C:\Pictures\personal.jpg")),None);
        assert!(Selection::from_key("../01-000000-ffffff").is_none());
        assert!(pref_at(&dir));
        fs::write(dir.join(PREFERENCE),"off").unwrap();
        assert!(!pref_at(&dir));
        fs::remove_file(dir.join(PREFERENCE)).unwrap();
        fs::remove_file(dir.join(STATE_FILE)).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
