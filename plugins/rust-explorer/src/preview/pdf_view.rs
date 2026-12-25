use super::{*, pdf::{self, Image, MAX_EDGE}};
use crate::ui::{font, pal, sc, ui_face};
use std::cell::RefCell;
use winrust_common::t;

const TIMER: usize = 1;
const PAD: i32 = 12;
const FOOT: i32 = 34;

struct View {
    list: HWND,
    popup: HWND,
    path: PathBuf,
    bounds: (u32, u32),
    index: u32,
    count: u32,
    ticket: Option<u64>,
    image: Option<Image>,
}

thread_local! {
    static VIEW: RefCell<Option<View>> = const { RefCell::new(None) };
}

pub(super) fn active(list: HWND) -> bool {
    VIEW.with_borrow(|view| view.as_ref().is_some_and(|v| v.list == list))
}

pub(super) unsafe fn close(list: HWND) {
    let old = VIEW.with_borrow_mut(|view| {
        if view.as_ref().is_some_and(|v| v.list == list) { view.take() } else { None }
    });
    if let Some(v) = old {
        if let Some(ticket) = v.ticket {
            pdf::discard(ticket);
        }
        DestroyWindow(v.popup);
    }
}

pub(crate) unsafe fn quick_look(list: HWND, path: &Path) -> bool {
    if !pdf::is_pdf(path) {
        return false;
    }
    if !active(list) {
        super::hide();
        open(list, path.to_path_buf());
    }
    true
}

fn resize(bounds: (i32, i32)) -> Option<(u32, u32)> {
    let width = (bounds.0 - 2 * sc(PAD)).min(MAX_EDGE as i32);
    let height = (bounds.1 - sc(PAD + FOOT)).min(MAX_EDGE as i32);
    (width >= 64 && height >= 64).then_some((width as u32, height as u32))
}

unsafe fn open(list: HWND, path: PathBuf) -> bool {
    let owner = GetAncestor(list, GA_ROOT);
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..std::mem::zeroed() };
    if GetMonitorInfoW(MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST), &mut info) == 0 {
        return false;
    }
    let a = info.rcWork;
    let w = ((a.right - a.left) * 4 / 5).min(sc(820));
    let h = ((a.bottom - a.top) * 9 / 10).min(sc(1010));
    let Some(bounds) = resize((w, h)) else { return false };
    let inst = GetModuleHandleW(ptr::null());
    let class = windows_sys::w!("ElevenRustPdfPreview");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(popup_proc),
        hInstance: inst,
        lpszClassName: class,
        hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
        ..std::mem::zeroed()
    };
    RegisterClassW(&wc);
    let title = crate::w(&path.file_name().unwrap_or_default().to_string_lossy());
    let popup = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class, title.as_ptr(), WS_POPUP | WS_BORDER,
        a.left + (a.right - a.left - w) / 2, a.top + (a.bottom - a.top - h) / 2,
        w, h, owner, ptr::null_mut(), inst, ptr::null(),
    );
    if popup.is_null() {
        return false;
    }
    VIEW.with_borrow_mut(|v| *v = Some(View { list, popup, bounds, path, index: 0, count: 0, ticket: None, image: None }));
    enqueue(popup, 0);
    if IsWindowVisible(owner) != 0 {
        ShowWindow(popup, SW_SHOWNOACTIVATE);
    }
    true
}

unsafe fn enqueue(popup: HWND, index: u32) {
    VIEW.with_borrow_mut(|view| {
        if let Some(v) = view.as_mut() {
            if let Some(ticket) = v.ticket.take() {
                pdf::discard(ticket);
            }
            v.index = index;
            v.image = None;
            v.ticket = pdf::request(v.path.clone(), index, v.bounds);
            if let Some(ticket) = v.ticket {
                if SetTimer(popup, TIMER, 24, None) == 0 {
                    pdf::discard(ticket);
                    v.ticket = None;
                }
            }
        }
    });
    InvalidateRect(popup, ptr::null(), 0);
}

fn requested_page(index: u32, count: u32, key: u16) -> Option<u32> {
    match key {
        VK_LEFT | VK_PRIOR if index > 0 => Some(index - 1),
        VK_RIGHT | VK_NEXT if index.saturating_add(1) < count => Some(index + 1),
        _ => None,
    }
}

pub(crate) unsafe fn active_key(list: HWND, key: u32, mods: u32) -> bool {
    if !active(list) || mods != 0 {
        return false;
    }
    let key = key as u16;
    if key == VK_ESCAPE {
        close(list);
        return true;
    }
    if [VK_LEFT, VK_RIGHT, VK_PRIOR, VK_NEXT].contains(&key) {
        let next = VIEW.with_borrow(|view| {
            let v = view.as_ref()?;
            if v.ticket.is_some() { return None }
            Some((v.popup, requested_page(v.index, v.count, key)?))
        });
        if let Some((popup, index)) = next {
            enqueue(popup, index);
        }
        return true;
    }
    false
}

pub(super) unsafe fn list_message(list: HWND, msg: u32, wp: WPARAM) -> bool {
    match msg {
        WM_KEYDOWN => {
            if active_key(list, wp as u32, winrust_common::shortcuts::current_mods()) {
                return true;
            }
            close(list);
        }
        WM_KILLFOCUS | WM_NCDESTROY | WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_MOUSEWHEEL | LVM_SETITEMCOUNT | LVM_DELETEALLITEMS => close(list),
        _ => {}
    }
    false
}

unsafe fn paint(h: HWND) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let dc = BeginPaint(h, &mut ps);
    let mut r: RECT = std::mem::zeroed();
    GetClientRect(h, &mut r);
    let colors = pal();
    let brush = CreateSolidBrush(colors.bg);
    FillRect(dc, &r, brush);
    DeleteObject(brush);
    let p = sc(PAD);
    let foot = sc(FOOT);
    let f = font(13, 400, ui_face()) as HFONT;
    let old = SelectObject(dc, f);
    SetTextColor(dc, colors.text);
    SetBkMode(dc, TRANSPARENT as i32);
    VIEW.with_borrow(|view| {
        let Some(v) = view.as_ref().filter(|v| v.popup == h) else { return };
        if let Some(i) = &v.image {
            let (w, h) = (i.size.0 as i32, i.size.1 as i32);
            let bitmap = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1,
                    biBitCount: 32, biCompression: BI_RGB, ..std::mem::zeroed()
                },
                ..std::mem::zeroed()
            };
            let mw = (r.right - 2 * p).max(1);
            let mh = (r.bottom - p - foot).max(1);
            let (dw, dh) = pdf::fit((f64::from(w), f64::from(h)), (mw.min(MAX_EDGE as i32) as u32, mh.min(MAX_EDGE as i32) as u32)).unwrap_or((1, 1));
            let (dw, dh) = (dw as i32, dh as i32);
            StretchDIBits(dc, (r.right - dw) / 2, p + (mh - dh) / 2, dw, dh, 0, 0, w, h,
                i.bgra.as_ptr().cast(), &bitmap, DIB_RGB_COLORS, SRCCOPY);
        } else {
            let status = if v.ticket.is_some() {
                t!("Загрузка PDF…", "Loading PDF…", ja: "PDF を読み込み中…", pt: "A carregar PDF…", zh: "正在加载 PDF…", cs: "Načítání PDF…", es: "Cargando PDF…", de: "PDF wird geladen…", fr: "Chargement du PDF…", tr: "PDF yükleniyor…", tw: "正在載入 PDF…", ko: "PDF 불러오는 중…")
            } else {
                t!("Предпросмотр PDF недоступен", "PDF preview unavailable", ja: "PDF をプレビューできません", pt: "Pré-visualização de PDF indisponível", zh: "无法预览 PDF", cs: "Náhled PDF není dostupný", es: "Vista previa de PDF no disponible", de: "PDF-Vorschau nicht verfügbar", fr: "Aperçu PDF indisponible", tr: "PDF önizlemesi kullanılamıyor", tw: "無法預覽 PDF", ko: "PDF 미리 보기를 사용할 수 없음")
            };
            let mut body = RECT { left: p, top: p, right: r.right - p, bottom: r.bottom - foot };
            let text = crate::w(status);
            DrawTextW(dc, text.as_ptr(), -1, &mut body, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
        }
        let footer = if v.count > 0 { format!("←  {}/{}  →     ·     Esc", v.index + 1, v.count) } else { "Esc".into() };
        let text = crate::w(&footer);
        let mut strip = RECT { left: p, top: r.bottom - foot, right: r.right - p, bottom: r.bottom };
        DrawTextW(dc, text.as_ptr(), -1, &mut strip, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
    });
    SelectObject(dc, old);
    DeleteObject(f as _);
    EndPaint(h, &ps);
}

unsafe extern "system" fn popup_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER if wp == TIMER => {
            let repaint = VIEW.with_borrow_mut(|view| {
                let v = view.as_mut().filter(|v| v.popup == h)?;
                let outcome = pdf::take(v.ticket?)?;
                v.ticket = None;
                if let Some(i) = outcome {
                    v.count = i.count;
                    v.index = i.index;
                    v.image = Some(i);
                }
                Some(())
            }).is_some();
            if repaint {
                KillTimer(h, TIMER);
                InvalidateRect(h, ptr::null(), 0);
            }
            0
        }
        WM_PAINT => { paint(h); 0 }
        WM_MOUSEACTIVATE => MA_NOACTIVATEANDEAT as isize,
        WM_CLOSE => {
            let list = VIEW.with_borrow(|view| view.as_ref().filter(|v| v.popup == h).map(|v| v.list));
            if let Some(list) = list { close(list); } else { DestroyWindow(h); }
            0
        }
        WM_ERASEBKGND => 1,
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigation_never_walks_past_pdf_page_count() {
        assert_eq!(requested_page(0, 2, VK_NEXT), Some(1));
        assert_eq!(requested_page(1, 2, VK_PRIOR), Some(0));
        assert_eq!(requested_page(1, 2, VK_NEXT), None);
        assert_eq!(requested_page(0, 0, VK_NEXT), None);
    }

    #[test]
    fn quick_look_arrow_and_escape_use_the_real_explorer_list_subclass() {
        use std::time::{Duration, Instant};

        struct Fixture(HWND, PathBuf);
        impl Drop for Fixture {
            fn drop(&mut self) {
                unsafe { DestroyWindow(self.0) };
                let _ = fs::remove_file(&self.1);
            }
        }
        let path = std::env::temp_dir().join(format!("elevenrust-pdf-preview-{}.pdf", std::process::id()));
        let mut new = fs::OpenOptions::new().create_new(true).write(true).open(&path).expect("create synthetic PDF fixture");
        let mut fixture = Fixture(ptr::null_mut(), path);
        use std::io::Write;
        new.write_all(&pdf::tests::sample()).unwrap();
        drop(new);

        unsafe {
            let inst = GetModuleHandleW(ptr::null());
            InitCommonControlsEx(&INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_LISTVIEW_CLASSES });
            let owner = CreateWindowExW(0, windows_sys::w!("STATIC"), ptr::null(), WS_POPUP, 0, 0, 420, 300,
                ptr::null_mut(), ptr::null_mut(), inst, ptr::null());
            assert!(!owner.is_null());
            fixture.0 = owner;
            let list = CreateWindowExW(0, windows_sys::w!("SysListView32"), ptr::null(),
                WS_CHILD | LVS_OWNERDATA | LVS_REPORT, 0, 0, 400, 290, owner, ptr::null_mut(), inst, ptr::null());
            assert!(!list.is_null());
            super::super::attach(list);
            assert!(quick_look(list, &fixture.1));
            assert!(active(list));
            let popup = VIEW.with_borrow(|view| view.as_ref().unwrap().popup);
            assert!(IsWindow(popup) != 0);
            let await_page = |index| {
                let until = Instant::now() + Duration::from_secs(10);
                loop {
                    SendMessageW(popup, WM_TIMER, TIMER, 0);
                    if VIEW.with_borrow(|view| view.as_ref().and_then(|v| v.image.as_ref()).is_some_and(|i| i.index == index && i.count == 2)) {
                        break;
                    }
                    assert!(Instant::now() < until, "no preview for synthetic page {index}");
                    std::thread::sleep(Duration::from_millis(25));
                }
            };
            await_page(0);
            SendMessageW(list, WM_KEYDOWN, usize::from(VK_RIGHT), 0);
            await_page(1);
            SendMessageW(list, WM_KEYDOWN, usize::from(VK_ESCAPE), 0);
            assert!(!active(list));
            assert_eq!(IsWindow(popup), 0);
        }
    }
}
