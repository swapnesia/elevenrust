//! The notifications under the calendar (#126): Windows owns them. Consent enables a read-only projection of selected application senders.
//! The calls wait, so they run in a thread; the flyout paints the last answer.
use std::sync::{
    Mutex, OnceLock,
    atomic::{AtomicBool, Ordering::Relaxed},
};
use windows::UI::Notifications::{KnownNotificationBindings, Management::UserNotificationListener, Management::UserNotificationListenerAccessStatus as Status, NotificationKinds, UserNotification};

#[derive(Clone)]
pub struct Note {
    pub id: u32,
    pub app: String,
    pub text: String,
    sender: String,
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

pub struct Snapshot { pub access: Access, pub entries: Vec<Note>, hidden: Vec<(u32, i64)> }
impl Snapshot {
    fn empty(access: Access) -> Self { Self { access, entries: Vec::new(), hidden: Vec::new() } }
}
pub static LIST: Mutex<Snapshot> = Mutex::new(Snapshot { access: Access::Checking, entries: Vec::new(), hidden: Vec::new() });
static BUSY: AtomicBool = AtomicBool::new(false);
static REQUESTING: AtomicBool = AtomicBool::new(false);
static SERIAL: Mutex<()> = Mutex::new(());

/// A desktop EXE without package identity cannot declare userNotificationListener.
fn has_package() -> bool {
    static PACKAGED: OnceLock<bool> = OnceLock::new();
    *PACKAGED.get_or_init(|| {
        let mut len = 0;
        unsafe { windows_sys::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName(&mut len, std::ptr::null_mut())
            == windows_sys::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER }
    })
}

fn access_for(status: Status, packaged: bool) -> Access {
    if !packaged { return Access::Unavailable }
    match status {
        Status::Allowed => Access::Allowed,
        Status::Denied => Access::Denied,
        Status::Unspecified => Access::Ask,
        _ => Access::Unavailable,
    }
}

/// One line out of a toast's text elements.
fn one_line(parts: &[String]) -> String {
    parts.iter().flat_map(|p| p.split_whitespace()).collect::<Vec<_>>().join(" ")
}

fn note(n: &UserNotification) -> windows::core::Result<Option<Note>> {
    let info = n.AppInfo()?;
    let sender = info.AppUserModelId()?.to_string();
    // Windows owns unrecognized and security senders. Do not access their text.
    if !app_sender(&sender) { return Ok(None) }
    // Legacy/textless toasts still have an ID and source. Do not silently drop them from history.
    let texts = n.Notification().and_then(|notification| notification.Visual()).and_then(|visual| {
        visual.GetBinding(&KnownNotificationBindings::ToastGeneric()?).or_else(|_| visual.Bindings()?.GetAt(0))
    }).and_then(|binding| binding.GetTextElements());
    let parts: Vec<String> = texts.into_iter().flatten().filter_map(|t| t.Text().ok().map(|s| s.to_string())).collect();
    let app = info.DisplayInfo().and_then(|d| d.DisplayName()).map(|s| s.to_string()).unwrap_or_default();
    let app = if app.trim().is_empty() { sender.clone() } else { app };
    Ok(Some(Note { id: n.Id()?, app, text: one_line(&parts), sender, created: n.CreationTime().map_or(0, |t| t.UniversalTime) }))
}

// Windows keeps ownership of system and security messages. No sender is inferred from display text.
fn app_sender(id: &str) -> bool {
    // Exact IDs only; a display name or a vendor prefix must never make a warning
    // look like an ordinary chat message. Unsupported IDs retain native delivery.
    const APPS: &[&str] = &[
        "ElevenRust.notify", "WinRust.notify", "TelegramDesktop", "Chrome", "MSEdge",
        "com.squirrel.Discord.Discord", "MSTeams_8wekyb3d8bbwe!MSTeams",
        "Microsoft.Outlook", "Microsoft.Office.OUTLOOK.EXE.15",
        "Microsoft.OutlookForWindows_8wekyb3d8bbwe!Microsoft.OutlookforWindows",
        "OpenAI.ChatGPT-Desktop_2p2nqsd0c76g0!ChatGPT", "OpenAI.Codex_2p2nqsd0c76g0!App",
        "5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App",
        "TelegramMessengerLLP.TelegramDesktop_t4vj0pshhgkwm!TelegramDesktop",
    ];
    APPS.iter().any(|known| id.eq_ignore_ascii_case(known))
}

fn banners_enabled(id: &str) -> bool {
    if !app_sender(id) { return false }
    let key = format!(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Notifications\Settings\{id}");
    ["Enabled", "ShowBanner"].iter().all(|name| winrust_common::reg::get_dword(&key, name) != Some(0))
}

fn read() -> windows::core::Result<Snapshot> {
    if !has_package() { return Ok(Snapshot::empty(Access::Unavailable)) }
    let l = UserNotificationListener::Current()?;
    let access = access_for(l.GetAccessStatus()?, true);
    if access != Access::Allowed {
        return Ok(Snapshot::empty(access));
    }
    let all = l.GetNotificationsAsync(NotificationKinds::Toast)?.join()?;
    let mut v: Vec<Note> = all.into_iter().filter_map(|n| note(&n).ok().flatten()).collect();
    newest_first(&mut v); // enumeration order is not an arrival guarantee
    Ok(Snapshot { access: Access::Allowed, entries: v, hidden: Vec::new() })
}

fn newest_first(v: &mut [Note]) {
    v.sort_unstable_by_key(|n| std::cmp::Reverse((n.created,n.id)));
}

fn fetch() -> Snapshot { read().unwrap_or_else(|_| Snapshot::empty(Access::Unavailable)) }

// Dismissing a local copy must not remove the original or break a Windows toast's actions.
fn merge_snapshot(old: &mut Snapshot, mut new: Snapshot) {
    if new.access == Access::Allowed && !old.hidden.is_empty() {
        let active: std::collections::HashSet<_> = new.entries.iter().map(|n| (n.id, n.created)).collect();
        old.hidden.retain(|key| active.contains(key));
        new.hidden = std::mem::take(&mut old.hidden);
        let hidden: std::collections::HashSet<_> = new.hidden.iter().copied().collect();
        new.entries.retain(|n| !hidden.contains(&(n.id, n.created)));
    }
    *old = new;
}
fn publish(new: Snapshot) { merge_snapshot(&mut LIST.lock().unwrap(), new); }

/// Only invoked by an explicit click on the flyout's UI thread. Never block it on the OS dialog.
pub fn request() {
    if LIST.lock().unwrap().access != Access::Ask || REQUESTING.swap(true, Relaxed) { return }
    let op = UserNotificationListener::Current().and_then(|l| l.RequestAccessAsync());
    std::thread::spawn(move || {
        let _com = Apartment::new();
        let requested = op.and_then(|op| op.join());
        let _guard = SERIAL.lock().unwrap();
        publish(if requested.is_ok() { fetch() } else { Snapshot::empty(Access::Unavailable) });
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

/// Refresh only on request; a plain EXE has no listener identity and needs no worker.
pub fn refresh() {
    if !has_package() {
        LIST.lock().unwrap().access = Access::Unavailable;
        return;
    }
    if REQUESTING.load(Relaxed) || BUSY.swap(true, Relaxed) { return }
    std::thread::spawn(|| {
        let _com = Apartment::new();
        let _serial = SERIAL.lock().unwrap();
        let snapshot = fetch();
        if snapshot.access != Access::Allowed { forget(); }
        publish(snapshot);
        BUSY.store(false, Relaxed);
    });
}

#[path = "notif_queue.rs"]
mod queue;
type Seen = Option<std::collections::HashSet<(u32, i64)>>;
static SEEN: Mutex<Seen> = Mutex::new(None);
static PENDING: Mutex<queue::Pending<Note>> = Mutex::new(queue::Pending::new());
static EPOCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn forget() {
    let mut seen = SEEN.lock().unwrap();
    EPOCH.fetch_add(1, Relaxed);
    *seen = None;
    PENDING.lock().unwrap().clear();
}

pub fn dispatch(bar: super::HWND) {
    let note = PENDING.lock().unwrap().next(std::time::Instant::now());
    if let Some(note) = note {
        if LIST.lock().unwrap().hidden.contains(&(note.id, note.created)) { return }
        if !unsafe { super::owned_toast::deliver(bar, &note) } {
            PENDING.lock().unwrap().clear();
        }
    }
}

/// What is new in `now`; the first look only remembers.
fn fresh(seen: &mut Seen, now: &[Note]) -> Vec<Note> {
    let old = seen.replace(now.iter().map(|n| (n.id, n.created)).collect());
    old.map(|o| now.iter().filter(|n| !o.contains(&(n.id, n.created))).cloned().collect()).unwrap_or_default()
}

/// The native permission belongs to the package. Do not create a worker on every idle tick in the portable build.
pub fn poll() {
    if !has_package() {
        LIST.lock().unwrap().access = Access::Unavailable;
        return;
    }
    let epoch = EPOCH.load(Relaxed);
    if REQUESTING.load(Relaxed) || BUSY.swap(true, Relaxed) {
        return;
    }
    std::thread::spawn(move || {
        let _com = Apartment::new();
        let _serial = SERIAL.lock().unwrap();
        let snapshot = fetch();
        if snapshot.access == Access::Allowed {
            let arrivals = {
                let mut seen = SEEN.lock().unwrap();
                (epoch == EPOCH.load(Relaxed)).then(|| fresh(&mut seen, &snapshot.entries))
            };
            if let Some(arrivals) = arrivals {
                let current: std::collections::HashSet<_> = snapshot.entries.iter().map(|n| (n.id, n.created)).collect();
                // Per-app preference reads may block. Never hold the UI queue lock across them.
                let eligible: Vec<_> = arrivals.into_iter().rev()
                    .filter(|n| !n.app.trim().is_empty() && banners_enabled(&n.sender)).collect();
                let mut pending = PENDING.lock().unwrap();
                if epoch == EPOCH.load(Relaxed) {
                    pending.retain(|n| current.contains(&(n.id, n.created)));
                    let now = std::time::Instant::now();
                    for n in eligible { pending.push(now, n); }
                    if !pending.is_empty() {
                        let bar = super::BAR.load(Relaxed) as windows_sys::Win32::Foundation::HWND;
                        if bar.is_null() || unsafe { windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(bar, super::TOAST, 0, 0) } == 0 {
                            pending.clear();
                        }
                    }
                }
            }
        } else { forget(); }
        publish(snapshot);
        BUSY.store(false, Relaxed);
    });
}

fn permits(state: i32, unrestricted: bool, fullscreen: bool, exclusive: impl FnOnce() -> bool) -> bool {
    use windows_sys::Win32::UI::Shell::{QUNS_ACCEPTS_NOTIFICATIONS, QUNS_APP, QUNS_BUSY};
    unrestricted && !fullscreen && matches!(state, QUNS_ACCEPTS_NOTIFICATIONS | QUNS_APP | QUNS_BUSY) && !exclusive()
}

/// Only called for the replacement desktop. Windows can report BUSY for an ordinary maximized window
/// without Explorer. Check actual monitors, explicit presentation mode, session state and Focus Assist.
pub fn accepts_banner(bar: super::HWND) -> bool {
    use windows_sys::Win32::UI::Shell::SHQueryUserNotificationState;
    use windows::UI::Notifications::{ToastNotificationManager, ToastNotificationMode};
    let mut state = 0;
    if unsafe { SHQueryUserNotificationState(&mut state) } < 0 { return false }
    let unrestricted = ToastNotificationManager::GetDefault().and_then(|m| m.NotificationMode()).ok() == Some(ToastNotificationMode::Unrestricted);
    permits(state, unrestricted, !unsafe { super::fullscreen::fullscreen_monitors(bar) }.is_empty(), super::fullscreen::exclusive_display_owner)
}

pub(super) fn example() -> Note {
    Note { id: 0, created: 0, sender: "ElevenRust.notify".into(), app: "ElevenRust".into(),
        text: winrust_common::t!("Так выглядит баннер в выбранной теме.", "This is how a banner looks in your theme.",
            ja: "現在のテーマでのバナーの表示例です。", pt: "Assim fica um banner no seu tema.", zh: "这是当前主题下的横幅。",
            es: "Así se ve un banner con tu tema.", de: "So sieht ein Banner mit deinem Design aus.", fr: "Voici une bannière dans votre thème.",
            tr: "Bir bildirim seçili temada böyle görünür.", tw: "這是目前佈景主題下的橫幅。", ko: "현재 테마의 배너 예시입니다.").into() }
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
    let mut list = LIST.lock().unwrap();
    if let Some(index) = list.entries.iter().position(|n| n.id == id) {
        let n = list.entries.remove(index);
        list.hidden.push((n.id, n.created));
    }
}

pub fn clear() {
    let mut list = LIST.lock().unwrap();
    for n in std::mem::take(&mut list.entries) { list.hidden.push((n.id, n.created)); }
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
        assert_eq!(access_for(Status::Allowed, false), Access::Unavailable);
    }
    #[test]
    fn only_what_came_since_the_last_look_is_fresh() {
        let n = |id| super::Note { id, app: String::new(), text: String::new(), sender: String::new(), created: 0 };
        let ids = |v: Vec<super::Note>| v.iter().map(|n| n.id).collect::<Vec<_>>();
        let mut seen = None;
        assert!(super::fresh(&mut seen, &[n(1), n(2)]).is_empty()); // the bar just started
        assert_eq!(ids(super::fresh(&mut seen, &[n(3), n(2)])), [3]);
        assert!(super::fresh(&mut seen, &[n(2)]).is_empty());
    }

    #[test]
    fn dismissed_copies_hide_only_that_identity_lifetime_and_never_touch_windows() {
        use super::{merge_snapshot, Access, Note, Snapshot};
        let snapshot = |created| Snapshot { access: Access::Allowed, entries: vec![Note {
            id: 7, created, app: "Chat".into(), text: "Synthetic".into(), sender: "Chrome".into()
        }], hidden: vec![] };
        let mut old = snapshot(1);
        old.hidden.push((7, 1));
        merge_snapshot(&mut old, snapshot(1));
        assert!(old.entries.is_empty());
        merge_snapshot(&mut old, snapshot(2));
        assert_eq!(old.entries.len(), 1);
        assert!(old.hidden.is_empty());
        merge_snapshot(&mut old, Snapshot::empty(Access::Denied));
        assert!(old.hidden.is_empty());
        assert!(old.entries.is_empty());
    }

    #[test]
    fn regular_application_toasts_can_reach_the_shell() {
        for id in ["TelegramDesktop", "Chrome", "MSTeams_8wekyb3d8bbwe!MSTeams", "Microsoft.Outlook",
                   "OpenAI.Codex_2p2nqsd0c76g0!App", "com.squirrel.Discord.Discord"] {
            assert!(super::app_sender(id), "{id}");
        }
    }

    #[test]
    fn a_replaced_toast_with_a_new_creation_time_is_delivered_once() {
        let n = |created| super::Note { id: 7, app: "Chat".into(), text: "Hi".into(), sender: "Chat".into(), created };
        let mut seen = None;
        assert!(super::fresh(&mut seen, &[n(100)]).is_empty());
        assert_eq!(super::fresh(&mut seen, &[n(200)]).len(), 1);
        assert!(super::fresh(&mut seen, &[n(200)]).is_empty());
    }

    #[test]
    fn quiet_hours_lock_presentation_and_fullscreen_block_even_on_the_replacement_desktop() {
        use windows_sys::Win32::UI::Shell::*;
        for state in [QUNS_ACCEPTS_NOTIFICATIONS, QUNS_APP, QUNS_BUSY] {
            assert!(super::permits(state, true, false, || false));
            assert!(!super::permits(state, true, false, || true));
            assert!(!super::permits(state, false, false, || panic!("quiet state must short-circuit")));
            assert!(!super::permits(state, true, true, || panic!("already fullscreen")));
        }
        for state in [QUNS_QUIET_TIME, QUNS_NOT_PRESENT, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, 0] {
            assert!(!super::permits(state, true, false, || panic!("blocked by shell")));
        }
    }

    #[test]
    #[ignore = "manual check of the current user's Windows notification permission; no content is read"]
    fn listener_can_enumerate_without_prompting() -> windows::core::Result<()> {
        use super::*;
        let _com = Apartment::new();
        let listener = UserNotificationListener::Current()?;
        assert_eq!(listener.GetAccessStatus()?, Status::Allowed);
        let _ = listener.GetNotificationsAsync(NotificationKinds::Toast)?.join()?.Size()?;
        Ok(())
    }

    #[test]
    fn toast_lines_become_one() {
        assert_eq!(super::one_line(&["Title".into(), "two\r\n lines".into(), String::new()]), "Title two lines");
    }
    #[test]
    fn unknown_system_and_security_senders_stay_out_of_banners() {
        for id in ["", "ElevenRust", "Windows.SystemToast.SecurityAndMaintenance", "ElevenRust.notify.other", "Random.Product", "ChatGPT", "OpenAI.Codex_2p2nqsd0c76g0!Security", "com.squirrel.Discord.Discord.backup", "Chrome\\anything", "Microsoft.SecHealthUI_8wekyb3d8bbwe!SecHealthUI", "Microsoft.Windows.ShellExperienceHost", "  "] {
            assert!(!super::app_sender(id));
        }
        assert!(super::app_sender("ElevenRust.notify"));
        assert!(super::app_sender("WinRust.notify"));
    }
    #[test]
    fn newest_message_surfaces_even_when_windows_enumerates_in_mixed_order() {
        let n = |id,created| super::Note { id,created,app:String::new(),text:String::new(),sender:String::new() };
        let mut rows = [n(1,500),n(3,100),n(12,200),n(7,200)];
        super::newest_first(&mut rows);
        assert_eq!(rows.map(|n|n.id), [1,12,7,3]);
    }
}
