//! Passive ElevenRust banners. Real arrivals remain Windows-owned when its shell is present.
use super::*;
use owned_toast_layout::{Edge, Layout, Origin, eligible, excerpt};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;

const TIMEOUT: u32 = 6000;
const TIMER: usize = 1;
const DISPLAY_TIMER: usize = 2;

struct Card {
    sender: String,
    body: String,
    origin: Origin,
    size: [i32; 2],
}

impl Card {
    fn new(n: &notif::Note, origin: Origin) -> Self {
        let sender = excerpt(n.app.trim(), 96);
        let body = excerpt(n.text.trim(), 420);
        let detailed = body.chars().count() > 70 || body.contains(['\r', '\n']);
        let height = if body.is_empty() { 56 } else if detailed { 148 } else { 106 };
        Self { sender, body, origin, size: [360, height] }
    }
}

thread_local! {
    static HWND_CARD: Cell<HWND> = const { Cell::new(null_mut()) };
    static CARD: RefCell<Option<Card>> = const { RefCell::new(None) };
    static AT: Cell<Option<[i32; 4]>> = const { Cell::new(None) };
}

pub(super) fn native_shell_present() -> bool {
    system_switcher() || unsafe { !find_other("Shell_TrayWnd").is_null() }
}

pub(super) unsafe fn deliver(bar: HWND, n: &notif::Note) -> bool {
    present(bar, n, Origin::Arrival)
}

/// The caller supplies a local example, never an item from Windows history.
pub(super) unsafe fn preview(bar: HWND, example: &notif::Note) -> bool {
    present(bar, example, Origin::Preview)
}

unsafe fn present(bar: HWND, n: &notif::Note, origin: Origin) -> bool {
    if !eligible(origin, native_shell_present(), opt(Opt::NoToasts) != 0 || shot::notice_on() ||
        (origin == Origin::Arrival && fly::any_open()) || FULLSCREEN.load(Relaxed)) || !notif::accepts_banner(bar) { return false }
    if n.app.trim().is_empty() && n.text.trim().is_empty() { return false }
    // A passive card has no imitation of the sender's interactive controls: replies and actions stay native.
    owned_toast_layout::route(|| show(bar, Card::new(n, origin)), ||
        origin == Origin::Arrival && !quns_fullscreen() && island::note(&n.app, &n.text))
}

unsafe fn at(bar: HWND, size_dip: [i32; 2]) -> Option<[i32; 4]> {
    let [left, top, right, bottom] = barmon::rect();
    let monitor = MonitorFromRect(&RECT { left, top, right, bottom }, MONITOR_DEFAULTTONEAREST);
    let mut info: MONITORINFO = zeroed();
    info.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(monitor, &mut info) == 0 { return None }
    let mut bar_rect: RECT = zeroed();
    let visible = IsWindowVisible(bar) != 0 && GetWindowRect(bar, &mut bar_rect) != 0
        && (!mac_dock() || BAR_P.get() > 0.0);
    let edge = if at_top() { Edge::Top } else if vert() {
        if i18n::style::side() == i18n::style::Side::Left { Edge::Left } else { Edge::Right }
    } else { Edge::Bottom };
    let rc = |r: RECT| [r.left, r.top, r.right, r.bottom];
    let dpi = if MonitorFromWindow(bar, MONITOR_DEFAULTTONEAREST) == monitor {
        GetDpiForWindow(bar)
    } else {
        (main_bar_scale() * 96.0).round() as u32
    };
    owned_toast_layout::place(Layout { work: rc(info.rcWork), visible_bar: visible.then(|| rc(bar_rect)),
        edge, anchor: tip_cx(&bar_layout(bar), CLOCK), size_dip, gap_dip: 12, dpi })
}

pub(super) unsafe fn invalidate() {
    let hwnd = HWND_CARD.get();
    if !hwnd.is_null() && CARD.with_borrow(Option::is_some) { InvalidateRect(hwnd, null(), 0); }
}

pub(super) unsafe fn hide() {
    let hwnd = HWND_CARD.get();
    if hwnd.is_null() || CARD.with_borrow(Option::is_none) { return }
    CARD.set(None);
    AT.set(None);
    KillTimer(hwnd, TIMER);
    KillTimer(hwnd, DISPLAY_TIMER);
    ShowWindow(hwnd, SW_HIDE);
}

pub(super) unsafe fn follow(bar: HWND) {
    let Some((origin, size)) = CARD.with_borrow(|c| c.as_ref().map(|c| (c.origin, c.size))) else { return };
    if !eligible(origin, native_shell_present(), shot::notice_on() || FULLSCREEN.load(Relaxed)) {
        hide();
    } else if let Some(bounds) = at(bar, size) {
        if AT.get() != Some(bounds) && move_card(HWND_CARD.get(), bounds) { AT.set(Some(bounds)); }
    } else {
        hide();
    }
}

unsafe fn move_card(hwnd: HWND, [l, t, r, b]: [i32; 4]) -> bool {
    let dpi = GetDpiForWindow(hwnd).max(96) as i32;
    let radius = (12 * dpi + 48) / 96;
    let region = CreateRoundRectRgn(0, 0, r - l + 1, b - t + 1, radius * 2, radius * 2);
    if !region.is_null() && SetWindowRgn(hwnd, region, 0) == 0 { DeleteObject(region); }
    if SetWindowPos(hwnd, HWND_TOPMOST, l, t, r - l, b - t, SWP_NOACTIVATE | SWP_SHOWWINDOW) == 0 { return false }
    InvalidateRect(hwnd, null(), 0);
    true
}

unsafe fn show(bar: HWND, card: Card) -> bool {
    let Some(bounds @ [l, t, r, b]) = at(bar, card.size) else { return false };
    let mut hwnd = HWND_CARD.get();
    if hwnd.is_null() {
        let hi = GetModuleHandleW(null());
        let class = wide("ElevenRust.NotificationCard");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi, lpszClassName: class.as_ptr(), ..zeroed() });
        hwnd = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT,
            class.as_ptr(), null(), WS_POPUP, l, t, r - l, b - t, bar, null_mut(), hi, null());
        if hwnd.is_null() { return false }
        HWND_CARD.set(hwnd);
        if SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA) == 0 {
            DestroyWindow(hwnd);
            return false;
        }
    }
    if SetTimer(hwnd, TIMER, TIMEOUT, None) == 0 { return false }
    // Only sample while a card is visible. An exclusive game can start with the same foreground HWND.
    if SetTimer(hwnd, DISPLAY_TIMER, 500, None) == 0 {
        KillTimer(hwnd, TIMER);
        hide();
        return false;
    }
    CARD.set(Some(card));
    if !move_card(hwnd, bounds) { hide(); return false }
    AT.set(Some(bounds));
    true
}

unsafe fn paint_card(dc: HDC, rect: RECT, dpi: i32, card: &Card, p: i18n::style::Pal, face: &[u16]) {
    let px = |v: i32| (v * dpi + 48) / 96;
    let surface = mix(p.bg, p.accent, 0.065);
    fill(dc, rect, mix(p.line, p.accent, 0.24), 0);
    fill(dc, RECT { left: px(1), top: px(1), right: rect.right - px(1), bottom: rect.bottom - px(1) }, surface, px(22));
    if rect.right <= px(76) || rect.bottom <= px(42) { return }
    let badge = RECT { left: px(15), top: px(12), right: px(45), bottom: px(42) };
    fill(dc, badge, mix(surface, p.accent, 0.20), px(12));
    notif::bell(dc, badge, px(17), p.accent);
    let right = rect.right - px(16);
    // DirectWrite normally draws the text. Its GDI fallback must not paint white rectangles in dark mode.
    SetBkMode(dc, TRANSPARENT as i32);
    let line = |text: &str, r: RECT, size, weight, flags, ink| {
        if text.is_empty() || r.top >= r.bottom || r.left >= r.right { return }
        let font = CreateFontW(-px(size), 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr());
        if font.is_null() { return }
        let old = SelectObject(dc, font);
        winrust_common::dwrite::draw_text(dc, text, r, ink, flags | DT_NOPREFIX | DT_END_ELLIPSIS);
        SelectObject(dc, old);
        DeleteObject(font);
    };
    line(&card.sender, RECT { left: px(55), top: px(10), right, bottom: px(44).min(rect.bottom) },
        15, 600, DT_SINGLELINE | DT_VCENTER, p.text);
    line(&card.body, RECT { left: px(17), top: px(52), right, bottom: rect.bottom - px(10) },
        14, 400, DT_WORDBREAK, p.text);
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER if wp == TIMER => { hide(); 0 }
        WM_TIMER if wp == DISPLAY_TIMER => {
            if CARD.with_borrow(Option::is_some) && fullscreen::exclusive_display_owner() { hide(); }
            0
        }
        WM_NCHITTEST => HTTRANSPARENT as LRESULT,
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(hwnd, &mut ps);
            let mut rect: RECT = zeroed();
            GetClientRect(hwnd, &mut rect);
            CARD.with_borrow(|c| {
                if let Some(card) = c {
                    paint_card(dc, rect, GetDpiForWindow(hwnd).max(96) as i32, card, pal(), &wide(ui_face()));
                }
            });
            EndPaint(hwnd, &ps);
            0
        }
        WM_NCDESTROY => {
            HWND_CARD.set(null_mut());
            CARD.set(None);
            AT.set(None);
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn themed_card_paints_the_application_and_wrapped_message_in_both_modes() {
        // Off-screen DIB only. No desktop capture, message enumeration, consent prompt or notification.
        unsafe {
            use windows_sys::Win32::Graphics::GdiPlus::*;
            let mut token = 0;
            let inp = GdiplusStartupInput { GdiplusVersion: 1, ..zeroed() };
            assert_eq!(GdiplusStartup(&mut token, &inp, null_mut()), 0);
            for (dpi, bg, accent, ink) in [(96, rgb(24,24,28), rgb(210,147,231), rgb(245,242,246)),
                (144, rgb(248,245,249), rgb(105,46,139), rgb(30,26,32)),
                (192, rgb(23,28,30), rgb(97,211,185), rgb(236,245,241))] {
                let px = |v: i32| (v*dpi+48)/96;
                let (w, h) = (px(360), px(148));
                let dc = CreateCompatibleDC(null_mut());
                assert!(!dc.is_null());
                let mut bmi: BITMAPINFO = zeroed();
                bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
                bmi.bmiHeader.biWidth = w;
                bmi.bmiHeader.biHeight = -h;
                bmi.bmiHeader.biPlanes = 1;
                bmi.bmiHeader.biBitCount = 32;
                let mut bits = null_mut();
                let bmp = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
                assert!(!bmp.is_null());
                let old = SelectObject(dc, bmp);
                let p = i18n::style::Pal { bg, line: mix(bg,ink,0.15), accent, text: ink,
                    hover: bg, active: bg, dim: ink };
                let card = Card { origin: Origin::Preview, sender: "Sketchbook".into(),
                    body: "The illustration is ready to review. Open the workspace to compare the ink and watercolor studies side by side.".into(),
                    size: [360,148] };
                paint_card(dc, RECT {left:0, top:0, right:w, bottom:h}, dpi, &card, p, &wide("Segoe UI"));
                GdiFlush();
                let pixels = std::slice::from_raw_parts(bits.cast::<u32>(), (w*h) as usize);
                let sample = |x: i32, y: i32| pixels[(y*w+x) as usize] & 0xffffff;
                let surface = sample(px(340), px(140));
                let expected = mix(bg,accent,0.065);
                let bgr_to_rgb = |c: u32| (c & 255) << 16 | c & 0xff00 | (c >> 16) & 255;
                assert_eq!(surface, bgr_to_rgb(expected), "surface does not follow theme at {dpi} DPI");
                assert_ne!(sample(px(20),px(22)), surface, "accent badge missing at {dpi} DPI");
                for (t, b) in [(9,43),(52,73),(74,117)] {
                    let x0 = px(if t == 9 { 55 } else { 17 });
                    let ink_pixels = (px(t)..px(b)).flat_map(|y| (x0..px(340)).map(move |x| (x,y)))
                        .filter(|&(x,y)| sample(x,y) != surface).count();
                    assert!(ink_pixels > 8, "no text ink in {t}..{b} at {dpi} DPI");
                }
                SelectObject(dc, old); DeleteObject(bmp); DeleteDC(dc);
            }
            GdiplusShutdown(token);
        }
    }
}
