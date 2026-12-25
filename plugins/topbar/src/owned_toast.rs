//! Draws a passive WinRust card only for the existing Explorer-less fallback notification feed.
use super::*;
use owned_toast_layout::{Edge, Layout};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;

const TIMEOUT: u32 = 6000;
const TIMER: usize = 1;

type Card = (String, String);
thread_local! {
    static HWND_CARD: Cell<HWND> = const { Cell::new(null_mut()) };
    static CARD: RefCell<Option<Card>> = const { RefCell::new(None) };
    static AT: Cell<Option<[i32; 4]>> = const { Cell::new(None) };
}

fn native_shell_present() -> bool {
    system_switcher() || unsafe { !find_other("Shell_TrayWnd").is_null() }
}

pub(super) unsafe fn deliver(bar: HWND, notes: &[notif::Note]) {
    let Some(n) = notes.first() else { return };
    let blocked = native_shell_present() || opt(Opt::NoToasts) != 0 || shot::notice_on() || fly::any_open()
        || FULLSCREEN.load(Relaxed) || !notif::accepts_banner(bar);
    owned_toast_layout::route(blocked, || {
        // Keep the batch in one card rather than reduce it to one Island line.
        if notes.len() != 1 || quns_fullscreen() { return false }
        let accepted = island::note(&n.app, &n.text);
        if accepted { hide(); }
        accepted
    }, || {
        let title: String = n.app.chars().take(96).collect();
        let body: String = if notes.len() == 1 { n.text.chars().take(420).collect() } else {
            notes.iter().flat_map(|n| n.app.chars().chain([':', ' ']).chain(n.text.chars()).chain(['\n']))
                .take(420).collect()
        };
        if !title.is_empty() || !body.is_empty() { show(bar, title, body); }
    });
}

unsafe fn at(bar: HWND) -> Option<[i32; 4]> {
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
        edge, anchor: tip_cx(&bar_layout(bar), CLOCK), size_dip: [320, 110], gap_dip: 12, dpi })
}

pub(super) unsafe fn hide() {
    let hwnd = HWND_CARD.get();
    if hwnd.is_null() || CARD.with_borrow(Option::is_none) { return }
    CARD.set(None);
    AT.set(None);
    KillTimer(hwnd, TIMER);
    ShowWindow(hwnd, SW_HIDE);
}

pub(super) unsafe fn follow(bar: HWND) {
    if CARD.with_borrow(Option::is_none) { return }
    if native_shell_present() || shot::notice_on() {
        hide();
    } else if let Some(bounds) = at(bar) {
        if AT.replace(Some(bounds)) != Some(bounds) { move_card(HWND_CARD.get(), bounds); }
    } else {
        hide();
    }
}

unsafe fn move_card(hwnd: HWND, [l, t, r, b]: [i32; 4]) {
    let dpi = GetDpiForWindow(hwnd).max(96) as i32;
    let radius = (12 * dpi + 48) / 96;
    let region = CreateRoundRectRgn(0, 0, r - l + 1, b - t + 1, radius * 2, radius * 2);
    if !region.is_null() && SetWindowRgn(hwnd, region, 0) == 0 { DeleteObject(region); }
    SetWindowPos(hwnd, HWND_TOPMOST, l, t, r - l, b - t, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    InvalidateRect(hwnd, null(), 0);
}

unsafe fn show(bar: HWND, title: String, body: String) {
    let Some(bounds @ [l, t, r, b]) = at(bar) else { return };
    let mut hwnd = HWND_CARD.get();
    if hwnd.is_null() {
        let hi = GetModuleHandleW(null());
        let class = wide("winrust_owned_toast");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi, lpszClassName: class.as_ptr(), ..zeroed() });
        hwnd = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT,
            class.as_ptr(), null(), WS_POPUP, l, t, r - l, b - t, bar, null_mut(), hi, null());
        if hwnd.is_null() { return }
        HWND_CARD.set(hwnd);
        if SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA) == 0 {
            DestroyWindow(hwnd);
            return;
        }
    }
    if SetTimer(hwnd, TIMER, TIMEOUT, None) == 0 { return }
    CARD.set(Some((title, body)));
    AT.set(Some(bounds));
    move_card(hwnd, bounds);
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER if wp == TIMER => { hide(); 0 }
        WM_NCHITTEST => HTTRANSPARENT as LRESULT,
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(hwnd, &mut ps);
            let mut rect: RECT = zeroed();
            GetClientRect(hwnd, &mut rect);
            let dpi = GetDpiForWindow(hwnd).max(96) as i32;
            let px = |v: i32| (v * dpi + 48) / 96;
            let p = pal();
            fill(dc, rect, p.bg, 0);
            if rect.right > px(38) && rect.bottom > px(28) {
                fill(dc, RECT { left: px(9), top: px(13), right: px(12), bottom: rect.bottom - px(13) }, p.accent, px(2));
                CARD.with_borrow(|c| {
                    if let Some((title, body)) = c {
                        let face = wide(ui_face());
                        let (text_top, pad) = (if title.is_empty() { 23 } else { 46 }, px(12));
                        // Caption identifies this card's renderer; the next line still names the actual source.
                        let caption = t!("Карточка ElevenRust", "ElevenRust notification card");
                        for (text, top, bottom, size, weight, flags, ink) in [
                            (caption, px(7), px(22), 10, 400, DT_SINGLELINE | DT_END_ELLIPSIS, p.dim),
                            (title.as_str(), px(24), px(44), 14, 600, DT_SINGLELINE | DT_END_ELLIPSIS, p.text),
                            (body.as_str(), px(text_top), rect.bottom - px(8), 12, 400, DT_WORDBREAK | DT_END_ELLIPSIS, p.text),
                        ] {
                            if text.is_empty() || top >= bottom { continue }
                            let font = CreateFontW(-px(size), 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr());
                            if font.is_null() { continue }
                            let old = SelectObject(dc, font);
                            winrust_common::dwrite::draw_text(dc, text, RECT { left: px(22), top, right: rect.right - pad, bottom },
                                ink, flags | DT_NOPREFIX);
                            SelectObject(dc, old);
                            DeleteObject(font);
                        }
                    }
                });
            }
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
