//! Native, keyboard-reachable viewer commands below the image. The bitmap stage never sits beneath a button.
use super::*;
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED};

pub(super) const PREVIOUS: u16 = 6101;
pub(super) const NEXT: u16 = 6102;
pub(super) const FIT: u16 = 6103;
const IDS: [u16; 3] = [PREVIOUS, NEXT, FIT];

#[derive(Clone, Copy)]
pub(super) struct Layout {
    pub(super) media: RECT,
    footer: RECT,
    buttons: [RECT; 3],
    count: RECT,
    metadata: RECT,
}

fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT { RECT { left, top, right, bottom } }

pub(super) fn layout(w: i32, h: i32, dpi: i32) -> Layout {
    let p = |n: i32| (n * dpi.max(96) + 48) / 96;
    let (w, h) = (w.max(0), h.max(0));
    let strip = (h - p(54)).max(0);
    let pad = p(12).min(w / 2);
    let right = w - pad;
    let top = (strip + p(9)).min(h);
    let bottom = (h - p(9)).max(top);
    let edge = |x: i32| (pad + p(x)).min(right);
    let previous = rect(pad, top, edge(34), bottom);
    let ahead = rect(edge(98), top, edge(132), bottom);
    let fit_left = (right - p(146)).max(ahead.right).min(right);
    let fit = rect(fit_left, top, right, bottom);
    let mt = p(12).min(strip);
    Layout {
        media: rect(pad, mt, right, (strip - p(12)).max(mt)),
        footer: rect(0, strip, w, h),
        buttons: [previous, ahead, fit],
        count: rect(previous.right, strip, ahead.left, h),
        metadata: rect((ahead.right + p(6)).min(fit.left), strip, fit.left, h),
    }
}

pub(super) unsafe fn create(hwnd: HWND, font: HFONT) {
    let labels = [
        winrust_common::t!("Предыдущее фото", "Previous photo"),
        winrust_common::t!("Следующее фото", "Next photo"),
        winrust_common::t!("По размеру окна", "Fit to window"),
    ];
    for (id, label) in IDS.into_iter().zip(labels) {
        let button = unsafe { CreateWindowExW(0, wide("BUTTON").as_ptr(), wide(label).as_ptr(),
            WS_CHILD | WS_TABSTOP | BS_OWNERDRAW as u32, 0, 0, 0, 0, hwnd, id as usize as HMENU,
            GetModuleHandleW(null()), null_mut()) };
        if !button.is_null() { unsafe { SendMessageW(button, WM_SETFONT, font as usize, 0) }; }
    }
}

pub(super) unsafe fn place(hwnd: HWND, w: i32, h: i32, dpi: i32) {
    let l = layout(w, h, dpi);
    for (id, r) in IDS.into_iter().zip(l.buttons) {
        let h = unsafe { GetDlgItem(hwnd, id as i32) };
        if h.is_null() { continue; }
        if r.right - r.left >= 20 && r.bottom > r.top {
            unsafe { SetWindowPos(h, null_mut(), r.left, r.top, r.right-r.left, r.bottom-r.top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW) };
        } else {
            unsafe { ShowWindow(h, SW_HIDE) };
        }
    }
}

pub(super) fn availability(index: usize, total: usize, loaded: bool) -> [bool; 3] {
    [index < total && index > 0, index < total.saturating_sub(1), loaded]
}

pub(super) unsafe fn redraw(hwnd: HWND) {
    for id in IDS {
        let h = unsafe { GetDlgItem(hwnd, id as i32) };
        if !h.is_null() { unsafe { InvalidateRect(h, null(), 0) }; }
    }
}

pub(super) unsafe fn update(hwnd: HWND, enabled: [bool; 3]) {
    for (id, enabled) in IDS.into_iter().zip(enabled) {
        let b = unsafe { GetDlgItem(hwnd, id as i32) };
        if !b.is_null() && (unsafe { IsWindowEnabled(b) } != 0) != enabled {
            if !enabled && unsafe { GetFocus() } == b { unsafe { SetFocus(hwnd) }; }
            unsafe { EnableWindow(b, i32::from(enabled)) };
        }
    }
}

fn cycle(current: usize, backwards: bool, visible_enabled: [bool; 4]) -> usize {
    (1..=4).map(|offset| (current + if backwards { 4-offset } else { offset }) % 4)
        .find(|index| visible_enabled[*index]).unwrap_or(0)
}

fn forwarded_photo_action(action: Option<KeyAction>) -> bool {
    matches!(action, Some(KeyAction::Prev | KeyAction::Next | KeyAction::First | KeyAction::Last
        | KeyAction::Fit | KeyAction::ActualSize | KeyAction::Rotate(_)))
}

/// The native pushbutton handles Space. Enter activates the focused button (not another photo).
pub(super) unsafe fn keys(hwnd: HWND, message: &MSG) -> bool {
    use winrust_common::shortcuts::{current_mods, snapshot, MOD_ALT, MOD_CONTROL, MOD_SHIFT};
    if !matches!(message.message, WM_KEYDOWN | WM_SYSKEYDOWN) { return false; }
    let mods = current_mods();
    let local = message.message == WM_KEYDOWN && mods & (MOD_CONTROL | MOD_ALT | MOD_WIN) == 0;
    let handles = [hwnd, unsafe { GetDlgItem(hwnd, PREVIOUS as i32) },
        unsafe { GetDlgItem(hwnd, NEXT as i32) }, unsafe { GetDlgItem(hwnd, FIT as i32) }];
    let Some(current) = handles.iter().position(|&h| h == message.hwnd) else { return false };
    match message.wParam as u16 {
        VK_TAB if local => {
            let usable = handles.map(|h| !h.is_null() && unsafe { IsWindowVisible(h) != 0 && IsWindowEnabled(h) != 0 });
            let index = cycle(current, mods & MOD_SHIFT != 0, usable);
            unsafe { SetFocus(handles[index]) };
            true
        }
        VK_RETURN if current != 0 && local => { unsafe { SendMessageW(handles[current], BM_CLICK, 0, 0) }; true }
        VK_ESCAPE if current != 0 && local => { unsafe { SendMessageW(hwnd, WM_CLOSE, 0, 0) }; true }
        VK_SPACE if local => false, // the native focused button handles its unmodified Space
        _ if current != 0 && forwarded_photo_action(photo_key_action(&snapshot(), message.wParam as u32, mods)) => {
            unsafe { SendMessageW(hwnd, message.message, message.wParam, message.lParam) };
            true
        }
        _ => false, // in particular, never forward a Delete action or a key the viewer doesn't handle
    }
}

fn colors() -> (u32, u32, u32, u32, u32, u32) {
    use windows_sys::Win32::UI::Accessibility::{HIGHCONTRASTW, HCF_HIGHCONTRASTON};
    let mut hc = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    if unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, (&raw mut hc).cast(), 0) } != 0
        && hc.dwFlags & HCF_HIGHCONTRASTON != 0 {
        return unsafe { (GetSysColor(COLOR_BTNFACE), GetSysColor(COLOR_WINDOW), GetSysColor(COLOR_BTNTEXT),
            GetSysColor(COLOR_GRAYTEXT), GetSysColor(COLOR_WINDOWTEXT), GetSysColor(COLOR_HIGHLIGHT)) };
    }
    let p = winrust_common::style::pal();
    (p.bg, p.active, p.text, p.dim, p.line, p.accent)
}

unsafe fn fill(dc: HDC, area: &RECT, color: u32) {
    let brush = unsafe { CreateSolidBrush(color) };
    unsafe { FillRect(dc, area, brush); DeleteObject(brush) };
}

unsafe fn text(dc: HDC, mut r: RECT, s: &str, color: u32) {
    if r.right <= r.left { return; }
    unsafe {
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, color);
        DrawTextW(dc, wide(s).as_ptr(), -1, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
    }
}

pub(super) unsafe fn paint_status(dc: HDC, layout: Layout, a: &App) {
    let (base, _, fg, dim, border, _) = colors();
    unsafe {
        fill(dc, &layout.footer, base);
        fill(dc, &RECT { bottom: layout.footer.top + 1, ..layout.footer }, border);
        let old = SelectObject(dc, a.font as _);
        let count = if a.files.is_empty() { "—".into() } else { format!("{} / {}", a.idx + 1, a.files.len()) };
        text(dc, layout.count, &count, fg);
        if let Some(img) = &a.img {
            let w = layout.media.right - layout.media.left;
            let h = layout.media.bottom - layout.media.top;
            let desc = if let Some((zoom, _, _)) = view(a, f64::from(w), f64::from(h)) {
                format!("{} × {}  ·  {:.0}%", img.w, img.h, zoom * 100.0)
            } else { format!("{} × {}", img.w, img.h) };
            text(dc, layout.metadata, &desc, dim);
        }
        SelectObject(dc, old);
    }
}

pub(super) unsafe fn paint_button(item: &DRAWITEMSTRUCT, font: HFONT) -> bool {
    let label = match item.CtlID as u16 {
        PREVIOUS => "←",
        NEXT => "→",
        FIT => winrust_common::t!("По размеру окна", "Fit to window"),
        _ => return false,
    };
    let (base, active, fg, dim, line, accent) = colors();
    let pressed = item.itemState & ODS_SELECTED != 0;
    let disabled = item.itemState & ODS_DISABLED != 0;
    let focused = item.itemState & ODS_FOCUS != 0;
    unsafe {
        let r = item.rcItem;
        fill(item.hDC, &r, if pressed { active } else { base });
        let b = CreateSolidBrush(if focused || pressed { accent } else { line });
        FrameRect(item.hDC, &r, b);
        DeleteObject(b);
        let old = SelectObject(item.hDC, font as _);
        text(item.hDC, RECT { left: r.left + 2, right: r.right - 2, ..r }, label, if disabled { dim } else { fg });
        SelectObject(item.hDC, old);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn controls_and_image_never_overlap_at_common_sizes_and_dpi() {
        for (w, h, dpi) in [(1200, 800, 96), (800, 420, 144), (350, 160, 192), (1, 1, 96)] {
            let l = layout(w, h, dpi);
            assert!(l.media.bottom <= l.footer.top);
            assert!(l.media.left <= l.media.right && l.media.right <= w);
            for pair in l.buttons.windows(2) { assert!(pair[0].right <= pair[1].left); }
            for r in l.buttons { assert!(r.top >= l.footer.top && r.left <= r.right && r.right <= w && r.bottom <= h); }
        }
    }
    #[test]
    fn toolbar_routes_modified_photo_bindings_but_not_delete_or_system_keys() {
        use winrust_common::shortcuts::{Action, MOD_ALT, MOD_CONTROL, Shortcut, defaults};
        let mut table = defaults();
        table[Action::PhotoNext as usize] = Shortcut::new(MOD_CONTROL, b'J' as u32);
        table[Action::PhotoFit as usize] = Shortcut::new(MOD_ALT, b'V' as u32);
        let navigation = photo_key_action(&table, b'J' as u32, MOD_CONTROL);
        let fit = photo_key_action(&table, b'V' as u32, MOD_ALT);
        assert!(forwarded_photo_action(navigation));
        assert!(forwarded_photo_action(fit));
        assert!(!forwarded_photo_action(Some(KeyAction::Delete)));
        assert!(!forwarded_photo_action(photo_key_action(&table, VK_F4 as u32, MOD_ALT)));
    }
    #[test]
    fn keyboard_skips_disabled_navigation_in_both_directions() {
        assert_eq!(availability(0, 2, true), [false, true, true]);
        assert_eq!(availability(1, 2, true), [true, false, true]);
        assert_eq!(availability(0, 0, false), [false, false, false]);
        assert_eq!(cycle(0, false, [true, false, true, true]), 2);
        assert_eq!(cycle(0, true, [true, false, true, true]), 3);
        assert_eq!(cycle(0, false, [true, false, false, false]), 0);
    }
}
