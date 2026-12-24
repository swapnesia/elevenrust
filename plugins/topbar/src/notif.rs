//! The notifications under the calendar (#126): Windows keeps them, UserNotificationListener reads and dismisses them.
//! The calls wait, so they run in a thread; the flyout paints the last answer.
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering::Relaxed},
};
use windows::UI::Notifications::{KnownNotificationBindings, Management::UserNotificationListener, Management::UserNotificationListenerAccessStatus as Status, NotificationKinds, UserNotification};

#[derive(Clone)]
pub struct Note {
    pub id: u32,
    pub app: String,
    pub text: String,
    own: bool,
    created: i64,
}

/// How many the panel shows.
pub const ROWS: usize = 3;

/// A stroked outline (not a private-use font character). Same silhouette at every taskbar scale.
pub unsafe fn bell(dc: super::HDC, rect: super::RECT, size: i32, ink: u32) {
    use windows_sys::Win32::Graphics::GdiPlus::*;
    let s = size.min(rect.right - rect.left).min(rect.bottom - rect.top) as f32;
    if s < 4.0 { return }
    let mut g = std::ptr::null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() { return }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    let mut p = std::ptr::null_mut();
    let color = 0xff000000 | (ink & 255) << 16 | (ink & 0xff00) | ((ink >> 16) & 255);
    if GdipCreatePen1(color, (s * 0.088).max(1.0), UnitPixel, &mut p) == 0 && !p.is_null() {
        GdipSetPenStartCap(p, LineCapRound);
        GdipSetPenEndCap(p, LineCapRound);
        let x = |u: f32| (rect.left + rect.right) as f32 * 0.5 + s * (u - 0.5);
        let y = |v: f32| (rect.top + rect.bottom) as f32 * 0.5 + s * (v - 0.5);
        GdipDrawBezier(g,p,x(0.14),y(0.73), x(0.34),y(0.50), x(0.15),y(0.16), x(0.50),y(0.15));
        GdipDrawBezier(g,p,x(0.50),y(0.15), x(0.85),y(0.16), x(0.66),y(0.50), x(0.86),y(0.73));
        GdipDrawLine(g,p,x(0.14),y(0.73),x(0.86),y(0.73));
        GdipDrawArc(g,p,x(0.40),y(0.72),s*0.20,s*0.17,0.0,180.0);
        GdipDeletePen(p);
    }
    GdipDeleteGraphics(g);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access { Checking, Ask, Denied, Unavailable, Allowed }

pub struct Snapshot { pub access: Access, pub entries: Vec<Note> }
impl Snapshot {
    fn empty(access: Access) -> Self { Self { access, entries: Vec::new() } }
}
pub static LIST: Mutex<Snapshot> = Mutex::new(Snapshot { access: Access::Checking, entries: Vec::new() });
static BUSY: AtomicBool = AtomicBool::new(false);
static REQUESTING: AtomicBool = AtomicBool::new(false);
static SERIAL: Mutex<()> = Mutex::new(());

/// A desktop EXE without package identity cannot declare userNotificationListener.
fn has_package() -> bool {
    let mut len = 0;
    unsafe { windows_sys::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName(&mut len, std::ptr::null_mut())
        == windows_sys::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER }
}

fn access_for(status: Status, packaged: bool) -> Access {
    match status {
        Status::Allowed => Access::Allowed,
        _ if !packaged => Access::Unavailable,
        Status::Denied => Access::Denied,
        Status::Unspecified => Access::Ask,
        _ => Access::Unavailable,
    }
}

/// One line out of a toast's text elements.
fn one_line(parts: &[String]) -> String {
    parts.iter().flat_map(|p| p.split_whitespace()).collect::<Vec<_>>().join(" ")
}

fn note(n: &UserNotification) -> windows::core::Result<Note> {
    // Legacy/textless toasts still have an ID and source. Do not silently drop them from history.
    let texts = n.Notification().and_then(|notification| notification.Visual()).and_then(|visual| {
        visual.GetBinding(&KnownNotificationBindings::ToastGeneric()?).or_else(|_| visual.Bindings()?.GetAt(0))
    }).and_then(|binding| binding.GetTextElements());
    let parts: Vec<String> = texts.into_iter().flatten().filter_map(|t| t.Text().ok().map(|s| s.to_string())).collect();
    let info = n.AppInfo().ok();
    let app = info.as_ref().and_then(|a| a.DisplayInfo().ok()).and_then(|d| d.DisplayName().ok()).map(|s| s.to_string()).unwrap_or_default();
    let own = info.as_ref().and_then(|a| a.AppUserModelId().ok()).is_some_and(|id| own_sender(&id.to_string()));
    Ok(Note { id: n.Id()?, app, text: one_line(&parts), own, created: n.CreationTime().map_or(0, |t| t.UniversalTime) })
}

fn own_sender(id: &str) -> bool {
    // Never trust display names and never replay a system/security sender as an ElevenRust banner.
    ["ElevenRust.notify", "WinRust.notify"].iter().any(|own| id.eq_ignore_ascii_case(own))
}

fn read() -> windows::core::Result<Snapshot> {
    let l = UserNotificationListener::Current()?;
    let status = l.GetAccessStatus()?;
    let access = access_for(status, status != Status::Allowed && has_package());
    if access != Access::Allowed {
        return Ok(Snapshot::empty(access));
    }
    let all = l.GetNotificationsAsync(NotificationKinds::Toast)?.join()?;
    let mut v: Vec<Note> = all.into_iter().filter_map(|n| note(&n).ok()).collect();
    newest_first(&mut v); // enumeration order is not an arrival guarantee
    Ok(Snapshot { access: Access::Allowed, entries: v })
}

fn newest_first(v: &mut [Note]) {
    v.sort_unstable_by_key(|n| std::cmp::Reverse((n.created,n.id)));
}

fn fetch() -> Snapshot { read().unwrap_or_else(|_| Snapshot::empty(Access::Unavailable)) }

/// Only invoked by an explicit click on the flyout's UI thread. Never block it on the OS dialog.
pub fn request() {
    if LIST.lock().unwrap().access != Access::Ask || REQUESTING.swap(true, Relaxed) { return }
    let op = UserNotificationListener::Current().and_then(|l| l.RequestAccessAsync());
    std::thread::spawn(move || {
        let _com = Apartment::new();
        let requested = op.and_then(|op| op.join());
        let _guard = SERIAL.lock().unwrap();
        *LIST.lock().unwrap() = if requested.is_ok() { fetch() } else { Snapshot::empty(Access::Unavailable) };
        REQUESTING.store(false, Relaxed);
    });
}

struct Apartment(bool);
impl Apartment {
    fn new() -> Self {
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
        Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
    }
}
impl Drop for Apartment {
    fn drop(&mut self) { if self.0 { unsafe { windows::Win32::System::Com::CoUninitialize(); } } }
}

/// Runs `f` on the listener (if given), then reads the list again. One thread at a time.
fn run(f: Option<Box<dyn FnOnce(&UserNotificationListener) + Send>>) {
    if f.is_none() && (REQUESTING.load(Relaxed) || BUSY.swap(true, Relaxed)) {
        return;
    }
    std::thread::spawn(move || {
        let _com = Apartment::new();
        let refresh_only = f.is_none();
        let _serial = SERIAL.lock().unwrap();
        if let (Some(f), Ok(l)) = (f, UserNotificationListener::Current()) {
            if l.GetAccessStatus().ok() == Some(Status::Allowed) { f(&l); }
        }
        let snapshot = fetch();
        if snapshot.access != Access::Allowed { forget(); }
        *LIST.lock().unwrap() = snapshot;
        if refresh_only { BUSY.store(false, Relaxed); }
    });
}

pub fn refresh() {
    run(None);
}

/// Notifications that came since the last look, for the bar's pop-up.
pub static FRESH: Mutex<Vec<Note>> = Mutex::new(Vec::new());
static SEEN: Mutex<Option<Vec<u32>>> = Mutex::new(None);

pub fn forget() {
    *SEEN.lock().unwrap() = None;
    FRESH.lock().unwrap().clear();
}

/// What is new in `now`; the first look only remembers.
fn fresh(seen: &mut Option<Vec<u32>>, now: &[Note]) -> Vec<Note> {
    let old = seen.replace(now.iter().map(|n| n.id).collect());
    old.map(|o| now.iter().filter(|n| !o.contains(&n.id)).cloned().collect()).unwrap_or_default()
}

/// Looks for new notifications and tells the bar; nothing pops up over a game, a presentation or in quiet hours.
// shortcut: asked every 4 s; Windows gives its own event only to packaged apps
pub fn poll() {
    if BUSY.swap(true, Relaxed) {
        return;
    }
    std::thread::spawn(|| {
        let _com = Apartment::new();
        let _serial = SERIAL.lock().unwrap();
        let snapshot = fetch();
        if snapshot.access == Access::Allowed {
            let new: Vec<_> = fresh(&mut SEEN.lock().unwrap(), &snapshot.entries).into_iter().filter(|n| n.own).collect();
            if !new.is_empty() && accepts_banner() {
                let mut fresh = FRESH.lock().unwrap();
                fresh.extend(new.into_iter().take(ROWS));
                let bar = super::BAR.load(Relaxed) as windows_sys::Win32::Foundation::HWND;
                if bar.is_null() || unsafe { windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(bar, super::TOAST, 0, 0) } == 0 {
                    fresh.clear(); // do not replay stale items on a later successful post
                }
            }
        } else { forget(); }
        *LIST.lock().unwrap() = snapshot;
        BUSY.store(false, Relaxed);
    });
}

pub fn accepts_banner() -> bool {
    use windows_sys::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_ACCEPTS_NOTIFICATIONS};
    use windows::UI::Notifications::{ToastNotificationManager, ToastNotificationMode};
    let mut state = 0;
    if unsafe { SHQueryUserNotificationState(&mut state) } < 0 || state != QUNS_ACCEPTS_NOTIFICATIONS { return false }
    ToastNotificationManager::GetDefault().and_then(|m| m.NotificationMode()).ok() == Some(ToastNotificationMode::Unrestricted)
}

/// The row has room for one line: the whole text in a box (#339).
pub fn open(id: u32) {
    let Some(n) = LIST.lock().unwrap().entries.iter().find(|n| n.id == id).cloned() else { return };
    std::thread::spawn(move || {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MB_OK, MessageBoxW};
        let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
        // This is a reader opened by the user, not another app's warning or action dialog.
        let text = if n.app.is_empty() { n.text } else { format!("{}\n\n{}", n.app, n.text) };
        let caption = winrust_common::t!("ElevenRust · Уведомление", "ElevenRust · Notification");
        unsafe { MessageBoxW(std::ptr::null_mut(), wide(&text).as_ptr(), wide(caption).as_ptr(), MB_OK) };
    });
}

pub fn dismiss(id: u32) {
    LIST.lock().unwrap().entries.retain(|n| n.id != id);
    run(Some(Box::new(move |l| _ = l.RemoveNotification(id))));
}

pub fn clear() {
    let ids: Vec<u32> = LIST.lock().unwrap().entries.drain(..).map(|n| n.id).collect();
    run(Some(Box::new(move |l| {
        // Remove only what the user just saw: arrivals after their click should not be cleared.
        for id in ids {
            let _ = l.RemoveNotification(id);
        }
    })));
}

#[cfg(test)]
mod tests {
    #[test]
    fn bell_raster_has_a_dome_rim_and_clapper_at_each_scale() {
        use windows_sys::Win32::Graphics::{Gdi::*, GdiPlus::*};
        use windows_sys::Win32::Foundation::RECT;
        // A memory DC only: this never shows a window, reads the screen, or calls the listener.
        unsafe {
            let inp = GdiplusStartupInput { GdiplusVersion: 1, ..std::mem::zeroed() };
            let mut token = 0;
            assert_eq!(GdiplusStartup(&mut token, &inp, std::ptr::null_mut()), 0);
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = 48;
            bmi.bmiHeader.biHeight = -48;
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            let mut bits = std::ptr::null_mut();
            let bmp = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            assert!(!bmp.is_null());
            let old = SelectObject(dc, bmp);
            let frame = std::slice::from_raw_parts_mut(bits.cast::<u32>(), 48 * 48);
            for size in [16, 20, 24, 32] {
                frame.fill(0);
                super::bell(dc, RECT { left: 0, top: 0, right: 48, bottom: 48 }, size, 0xffffff);
                GdiFlush();
                let coords: Vec<_> = frame.iter().enumerate().filter(|(_, px)| **px & 0xffffff != 0)
                    .map(|(i, _)| ((i % 48) as i32, (i / 48) as i32)).collect();
                let mid = 24;
                let half = (size+1)/2;
                assert!(coords.iter().all(|&(x,y)| (x-mid).abs()<=half && (y-mid).abs()<=half));
                let width = |lo,hi| coords.iter().filter(|(_,y)| *y >= lo && *y <= hi)
                    .map(|&(x,_)| x).fold(None, |b: Option<(i32,i32)>,x| Some(b.map_or((x,x),|(a,z)|(a.min(x),z.max(x)))))
                    .map_or(0, |(a,z)| z-a+1);
                assert!(width(mid-half, mid-size/5)>0, "dome missing at {size}");
                assert!(width(mid,mid+size/4) >= size/2, "rim missing at {size}");
                assert!(width(mid+size/3,mid+half)>0, "clapper missing at {size}");
            }
            SelectObject(dc, old); DeleteObject(bmp); DeleteDC(dc); GdiplusShutdown(token);
        }
    }
    #[test]
    fn unpackaged_or_denied_is_not_an_empty_inbox_or_an_automatic_consent_prompt() {
        use super::{access_for, Access, Status};
        assert_eq!(access_for(Status::Unspecified, false), Access::Unavailable);
        assert_eq!(access_for(Status::Unspecified, true), Access::Ask);
        assert_eq!(access_for(Status::Denied, true), Access::Denied);
        assert_eq!(access_for(Status::Allowed, true), Access::Allowed);
        assert_eq!(access_for(Status::Allowed, false), Access::Allowed);
    }
    #[test]
    fn only_what_came_since_the_last_look_is_fresh() {
        let n = |id| super::Note { id, app: String::new(), text: String::new(), own: false, created: 0 };
        let ids = |v: Vec<super::Note>| v.iter().map(|n| n.id).collect::<Vec<_>>();
        let mut seen = None;
        assert!(super::fresh(&mut seen, &[n(1), n(2)]).is_empty()); // the bar just started
        assert_eq!(ids(super::fresh(&mut seen, &[n(3), n(2)])), [3]);
        assert!(super::fresh(&mut seen, &[n(2)]).is_empty());
    }

    #[test]
    fn toast_lines_become_one() {
        assert_eq!(super::one_line(&["Title".into(), "two\r\n lines".into(), String::new()]), "Title two lines");
    }
    #[test]
    fn foreign_and_security_senders_are_not_redrawn_as_our_banners() {
        for id in ["", "ElevenRust", "Windows.SystemToast.SecurityAndMaintenance", "ElevenRust.notify.other"] {
            assert!(!super::own_sender(id));
        }
        assert!(super::own_sender("ElevenRust.notify"));
        assert!(super::own_sender("WinRust.notify"));
    }
    #[test]
    fn newest_message_surfaces_even_when_windows_enumerates_in_mixed_order() {
        let n = |id,created| super::Note { id,created,app:String::new(),text:String::new(),own:false };
        let mut rows = [n(1,500),n(3,100),n(12,200),n(7,200)];
        super::newest_first(&mut rows);
        assert_eq!(rows.map(|n|n.id), [1,12,7,3]);
    }
}
