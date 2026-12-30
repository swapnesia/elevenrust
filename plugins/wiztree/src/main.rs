#![windows_subsystem = "windows"]
// wiztree [X:]  Disk usage treemap on the NTFS MFT (the same reader as rs-du, from winrust-common).
// Click a folder: go in. Right click / Backspace: up. Click a file: show it in Explorer. Tab: next drive. F5: rescan. Esc: quit.
// Needs admin (raw volume); starts itself elevated (UAC) when it is not.
// shortcuts: one level of the tree at a time, expand Other to see smaller entries; a folder's own index size is not counted (see common/src/mft.rs).
use winrust_common::{t, tf};
use winrust_common::mft::*;
use std::{cell::RefCell, collections::HashMap, ptr::{null, null_mut}};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives},
    System::LibraryLoader::GetModuleHandleW,
    UI::{HiDpi::GetDpiForSystem, Input::KeyboardAndMouse::*, Shell::{IsUserAnAdmin, ShellExecuteW}, WindowsAndMessaging::*},
};

const MOUSE_LEAVE: u32 = 0x02A3; // WM_MOUSELEAVE is not exported under these windows-sys features.
const WM_DONE: u32 = WM_APP + 1; // lparam = Box<Result<Tree, String>>, wparam = the scan it answers
const DRIVE_FIXED: u32 = 3;
const MAX_CELLS: usize = 300;

const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}

struct Tree {
    recs: HashMap<u32, Rec>,
    tot: HashMap<u32, u64>,
    kids: HashMap<u32, Vec<u32>>,
}

fn build(recs: HashMap<u32, Rec>) -> Tree {
    let tot = totals(&recs, false);
    let mut kids: HashMap<u32, Vec<u32>> = HashMap::new();
    for (&id, r) in &recs {
        if id != ROOT && tot.contains_key(&id) {
            kids.entry(r.parent).or_default().push(id);
        }
    }
    for v in kids.values_mut() {
        v.sort_by_key(|id| (std::cmp::Reverse(tot[id]), *id));
    }
    Tree { recs, tot, kids }
}

// ROOT never occurs in kids, so it can represent the remaining siblings within a layout.
const OTHER: u32 = ROOT;

#[derive(Default)]
struct Page {
    items: Vec<(u32, u64)>,
    rest: u64,
    count: usize,
}

fn page(t: &Tree, dir: u32, offset: usize) -> Page {
    let ids = t.kids.get(&dir).and_then(|v| v.get(offset..)).unwrap_or_default();
    let (shown, rest) = ids.split_at(if ids.len() > MAX_CELLS { MAX_CELLS - 1 } else { ids.len() });
    let mut items: Vec<_> = shown.iter().map(|&id| (id, t.tot[&id])).collect();
    let bytes = rest.iter().map(|id| t.tot[id]).sum();
    if !rest.is_empty() {
        let at = items.partition_point(|&(_, size)| size >= bytes);
        items.insert(at, (OTHER, bytes));
    }
    Page { items, rest: bytes, count: rest.len() }
}

fn other(count: usize) -> String {
    let label = t!("Остальное", "Other", ja: "その他", pt: "Outros", zh: "其他", cs: "Ostatní", es: "Otros",
        de: "Sonstige", fr: "Autres", tr: "Diğer", tw: "其他", ko: "기타", ar: "أخرى", uk: "Інше", pl: "Pozostałe");
    format!("{label} ({count})")
}

#[derive(Default)]
enum ScanDisplay {
    #[default]
    Idle,
    Reading,
    Ready,
    Failed(String),
}

#[derive(Default)]
struct App {
    tree: Option<Tree>,
    drive: char,
    cur: u32,
    offset: usize,
    history: Vec<(u32, usize)>,
    page: Option<Page>,
    status: ScanDisplay,
    cells: Vec<(RECT, u32)>,
    hot: Option<usize>,
    focused: Option<u32>,
    dpi: i32,
    font: isize,
    header_font: isize,
    scan: usize, // the newest scan: an older one that finishes later is dropped
}
impl App {
    fn navigate(&mut self, dir: u32, offset: usize) {
        (self.cur, self.offset, self.page, self.hot) = (dir, offset, None, None);
        self.cells.clear();
        self.focused = None;
    }

    fn enter(&mut self, id: u32) {
        self.history.push((self.cur, self.offset));
        if id == OTHER { self.navigate(self.cur, self.offset + MAX_CELLS - 1); }
        else { self.navigate(id, 0); }
    }

    fn back(&mut self) {
        if let Some((dir, offset)) = self.history.pop() {
            self.navigate(dir, offset);
        }
    }

    fn hit(&self, lp: LPARAM) -> Option<usize> {
        let (x, y) = ((lp & 0xFFFF) as i16 as i32, (lp >> 16) as i16 as i32);
        self.cells.iter().position(|(r, _)| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
    }
}

thread_local! { static APP: RefCell<App> = RefCell::new(App { drive: 'C', cur: ROOT, dpi: 96, ..Default::default() }) }

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Squarified treemap: `items` (id, size) biggest first, laid out in the rectangle (x, y, w, h).
fn squarify(items: &[(u32, u64)], (mut x, mut y, mut w, mut h): (f64, f64, f64, f64)) -> Vec<(u32, [f64; 4])> {
    let total: f64 = items.iter().map(|i| i.1 as f64).sum();
    let mut out = vec![];
    if total <= 0.0 || w <= 0.0 || h <= 0.0 {
        return out;
    }
    let scale = w * h / total;
    let area = |k: usize| items[k].1 as f64 * scale;
    let mut i = 0;
    while i < items.len() {
        let side = w.min(h);
        let worst = |s: f64, mx: f64, mn: f64| (side * side * mx / (s * s)).max(s * s / (side * side * mn));
        let (mut j, mut s, mut mx, mut mn) = (i + 1, area(i), area(i), area(i));
        let mut cur = worst(s, mx, mn);
        while j < items.len() {
            let a = area(j);
            let next = worst(s + a, mx.max(a), mn.min(a));
            if next > cur {
                break;
            }
            (s, mx, mn, cur, j) = (s + a, mx.max(a), mn.min(a), next, j + 1);
        }
        if w >= h {
            // a column on the left
            let (cw, mut yy) = (s / h, y);
            for k in i..j {
                let ch = area(k) / cw;
                out.push((items[k].0, [x, yy, x + cw, yy + ch]));
                yy += ch;
            }
            x += cw;
            w -= cw;
        } else {
            // a row on top
            let (rh, mut xx) = (s / w, x);
            for k in i..j {
                let cw = area(k) / rh;
                out.push((items[k].0, [xx, y, xx + cw, y + rh]));
                xx += cw;
            }
            y += rh;
            h -= rh;
        }
        i = j;
    }
    out
}

/// Stable colour per extension / folder name (folders darker than files).
fn color(name: &str, dir: bool) -> u32 {
    let key = if dir { name } else { name.rsplit_once('.').map_or("", |e| e.1) };
    let hue = (key.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b.to_ascii_lowercase() as u32)) % 360) as f64;
    let (s, v) = if dir { (0.28, 0.36) } else { (0.39, 0.47) }; // muted: the map reads calm, the labels stay legible
    let f = |n: f64| {
        let k = (n + hue / 60.0) % 6.0;
        ((v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)) * 255.0) as u8
    };
    rgb(f(5.0), f(3.0), f(1.0))
}

fn fixed_drives() -> Vec<char> {
    let mask = unsafe { GetLogicalDrives() };
    ('A'..='Z').filter(|c| mask & (1 << (*c as u8 - b'A')) != 0 && unsafe { GetDriveTypeW(wide(&format!("{c}:\\")).as_ptr()) } == DRIVE_FIXED).collect()
}

fn rescan(hwnd: HWND, drive: char) {
    let n = APP.with_borrow_mut(|a| {
        a.history.clear();
        a.navigate(ROOT, 0);
        (a.tree, a.drive) = (None, drive);
        a.status = ScanDisplay::Reading;
        a.scan += 1;
        a.scan
    });
    unsafe { InvalidateRect(hwnd, null(), 0) };
    let h = hwnd as isize;
    std::thread::spawn(move || {
        let r: Result<Tree, String> = scan(drive).map(build);
        unsafe { PostMessageW(h as HWND, WM_DONE, n, Box::into_raw(Box::new(r)) as isize) };
    });
}

/// A dark caption on the dark styles (#301).
unsafe fn title_bar(hwnd: HWND) {
    unsafe { winrust_common::style::apply_frame(hwnd) };
}

struct DiskLayout { header: RECT, map: RECT, legend: Option<RECT>, footer: RECT }

fn disk_layout(w: i32, h: i32, dpi: i32) -> DiskLayout {
    let p = |n: i32| n * dpi.max(96) / 96;
    let (w, h) = (w.max(0), h.max(0));
    let footer = (h - p(32)).max(0);
    let header = p(88).min(footer);
    let pad = p(14).min(w / 2);
    let band_top = (header + p(12)).min(footer);
    let band_bottom = (footer - p(10)).max(band_top);
    let legend = (w >= p(920) && band_bottom - band_top >= p(118)).then(|| {
        RECT { left: w - pad - p(250), top: band_top, right: w - pad, bottom: band_bottom }
    });
    let map_right = legend.map_or(w - pad, |r| r.left - p(12)).max(pad);
    DiskLayout {
        header: RECT { left: 0, top: 0, right: w, bottom: header },
        map: RECT { left: pad, top: band_top, right: map_right, bottom: band_bottom },
        legend,
        footer: RECT { left: 0, top: footer, right: w, bottom: h },
    }
}

fn keyboard_item(cells: &[(RECT, u32)], current: Option<u32>, backwards: bool) -> Option<u32> {
    if cells.is_empty() { return None; }
    let i = current.and_then(|id| cells.iter().position(|&(_, k)| k == id));
    let n = if backwards { i.map_or(cells.len() - 1, |i| i.saturating_sub(1)) }
        else { i.map_or(0, |i| (i + 1).min(cells.len() - 1)) };
    Some(cells[n].1)
}

fn header_text(status: &ScanDisplay, drive: char, path: Option<&str>, measured: Option<u64>) -> (String, String) {
    let first = path.map_or_else(|| tf!("Диск {drive}:", "Drive {drive}:"), str::to_owned);
    let description = match (status, measured) {
        (ScanDisplay::Ready, Some(bytes)) => tf!("Учтено в карте: {}", "Mapped size: {}", human(bytes)),
        (ScanDisplay::Failed(_), _) => t!("Не удалось прочитать карту диска", "Disk map could not be read").into(),
        (ScanDisplay::Reading, _) => t!("Читаем таблицу файлов NTFS…", "Reading the NTFS file table…").into(),
        _ => t!("Нет данных для карты", "No map data").into(),
    };
    (first, description)
}

unsafe fn paint(hwnd: HWND) {
    unsafe {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let dc = BeginPaint(hwnd, &mut ps);
        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut rc);
        let (w, h) = (rc.right, rc.bottom);
        let mem = CreateCompatibleDC(dc);
        let bmp = CreateCompatibleBitmap(dc, w.max(1), h.max(1));
        let old = SelectObject(mem, bmp);
        APP.with_borrow_mut(|a| {
            let p = |n: i32| n * a.dpi.max(96) / 96;
            let l = disk_layout(w, h, a.dpi);
            let fill = |r: &RECT, c: u32| {
                let b = CreateSolidBrush(c);
                FillRect(mem, r, b);
                DeleteObject(b as _);
            };
            let frame = |r: &RECT, c: u32| {
                let b = CreateSolidBrush(c);
                FrameRect(mem, r, b);
                DeleteObject(b as _);
            };
            let pal = winrust_common::style::pal();
            let card = winrust_common::style::card();
            fill(&rc, pal.bg);
            fill(&l.header, card);
            fill(&l.footer, card);
            if l.header.bottom > 0 {
                fill(&RECT { top: l.header.bottom - 1, ..l.header }, pal.line);
            }
            if h > l.footer.top {
                fill(&RECT { bottom: l.footer.top + 1, ..l.footer }, pal.line);
            }
            SelectObject(mem, a.font as _);
            SetBkMode(mem, TRANSPARENT as _);
            let text = |s: &str, mut r: RECT, c: u32, fmt: u32| {
                if r.right <= r.left || r.bottom <= r.top { return; }
                SetTextColor(mem, c);
                let t = wide(s);
                DrawTextW(mem, t.as_ptr(), -1, &mut r, fmt);
            };
            let one = DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX;
            let mut shown = None;
            let mut path = None;
            let mut foot = match &a.status { ScanDisplay::Failed(error) => error.clone(), _ => String::new() };
            let previous_hover = a.hot.and_then(|n| a.cells.get(n)).map(|&(_, id)| id);
            a.cells.clear();
            if let Some(t) = &a.tree {
                path = Some(path_of(&t.recs, a.cur, a.drive).0);
                let view = a.page.get_or_insert_with(|| page(t, a.cur, a.offset));
                if a.offset != 0 {
                    let remaining = t.kids.get(&a.cur).map_or(0, |ids| ids.len().saturating_sub(a.offset));
                    if let Some(path) = &mut path { path.push_str(&format!("  ·  {}", other(remaining))); }
                }
                let label = other(view.count);
                let map = l.map;
                fill(&map, card);
                for (id, r) in squarify(&view.items, (f64::from(map.left), f64::from(map.top),
                    f64::from(map.right - map.left), f64::from(map.bottom - map.top))) {
                    let r = RECT { left: r[0] as i32, top: r[1] as i32, right: r[2] as i32, bottom: r[3] as i32 };
                    if r.right - r.left >= 3 && r.bottom - r.top >= 3 { a.cells.push((r, id)); }
                }
                a.hot = previous_hover.and_then(|id| a.cells.iter().position(|&(_, k)| k == id));
                let focus = a.focused.filter(|id| GetFocus() == hwnd && a.cells.iter().any(|&(_, current)| current == *id));
                let active = a.hot.and_then(|n| a.cells.get(n)).map(|&(_, id)| id).or(focus);
                for (c, id) in &a.cells {
                    let (name, size, tint) = if *id == OTHER {
                        (&label, view.rest, rgb(82, 95, 113))
                    } else {
                        let rec = &t.recs[id];
                        (&rec.name, t.tot[id], color(&rec.name, rec.dir))
                    };
                    let inner = RECT { left: c.left + 1, top: c.top + 1, right: c.right - 1, bottom: c.bottom - 1 };
                    fill(&inner, tint);
                    if active == Some(*id) { frame(&inner, rgb(244, 247, 255)); }
                    if focus == Some(*id) && inner.right - inner.left > 4 && inner.bottom - inner.top > 4 {
                        let ring = RECT { left: inner.left + 2, top: inner.top + 2, right: inner.right - 2, bottom: inner.bottom - 2 };
                        frame(&ring, rgb(244, 247, 255));
                    }
                    if inner.right - inner.left > p(84) && inner.bottom - inner.top > p(50) {
                        let r = RECT { left: inner.left + p(9), top: inner.top + p(6), right: inner.right - p(6), bottom: inner.top + p(27) };
                        text(name, r, rgb(255, 255, 255), one);
                        text(&human(size), RECT { top: r.bottom, bottom: r.bottom + p(19), ..r }, rgb(235, 242, 252), one);
                    }
                }
                if a.cells.is_empty() {
                    text(t!("Нет элементов с измеримым размером", "No items with a measurable size"), map, pal.dim,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
                }
                if let Some(panel) = l.legend {
                    fill(&panel, card);
                    let inner = RECT { left: panel.left + p(12), top: panel.top + p(8), right: panel.right - p(12), bottom: panel.top + p(32) };
                    text(t!("Крупнейшие элементы", "Largest items"), inner, pal.text, one);
                    let space = ((panel.bottom - inner.bottom - p(10)) / p(35).max(1)).clamp(0, 5) as usize;
                    for (i, (id, size)) in view.items.iter().copied().filter(|(id, _)| *id != OTHER).take(space).enumerate() {
                        let rec = &t.recs[&id];
                        let top = inner.bottom + p(35) * i as i32;
                        let row = RECT { top, bottom: top + p(34), ..inner };
                        if active == Some(id) { fill(&row, pal.active); }
                        fill(&RECT { left: row.left, top: row.top + p(8), right: row.left + p(3), bottom: row.bottom - p(8) },
                            if active == Some(id) { pal.accent } else { color(&rec.name, rec.dir) });
                        let label = RECT { left: row.left + p(10), right: row.right - p(76), ..row };
                        text(&rec.name, label, pal.text, one);
                        text(&human(size), RECT { left: label.right + p(4), ..row }, pal.dim,
                            DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
                    }
                }
                shown = Some(if a.offset == 0 { t.tot.get(&a.cur).copied().unwrap_or(0) }
                    else { view.items.iter().map(|i| i.1).sum() });
                foot = match active {
                    Some(OTHER) => format!("{label}  ·  {}", human(view.rest)),
                    Some(id) if t.tot.contains_key(&id) => format!("{}  ·  {}", path_of(&t.recs, id, a.drive).0, human(t.tot[&id])),
                    _ => {
                        use winrust_common::shortcuts::{get, Action};
                        footer_hint(get(Action::DiskUp), get(Action::DiskNextDrive), get(Action::DiskRefresh))
                    }
                };
            } else {
                let center = DT_CENTER | DT_VCENTER | DT_WORDBREAK | DT_NOPREFIX;
                let body = match &a.status {
                    ScanDisplay::Reading => t!("Сканирование диска. Карта появится после чтения данных.", "Scanning the drive. The map will appear after the data is read."),
                    ScanDisplay::Failed(error) => error,
                    _ => t!("Карта недоступна", "Disk map unavailable"),
                };
                text(body, l.map, pal.dim, center);
            }
            let (head, desc) = header_text(&a.status, a.drive, path.as_deref(), shown);
            let cap = |top: i32, bottom: i32| RECT { left: p(14), top: p(top), right: w - p(14), bottom: p(bottom).min(l.header.bottom) };
            text(t!("Хранилище  ·  Только просмотр", "Storage  ·  Read only"), cap(8, 26), pal.accent, one);
            SelectObject(mem, a.header_font as _);
            text(&head, cap(27, 57), pal.text, one);
            SelectObject(mem, a.font as _);
            text(&desc, cap(58, 81), pal.dim, one);
            text(&foot, RECT { left: p(14), right: w - p(14), ..l.footer }, pal.dim, one);
        });
        BitBlt(dc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
        SelectObject(mem, old);
        DeleteObject(bmp as _);
        DeleteDC(mem);
        EndPaint(hwnd, &ps);
    }
}

fn footer_hint(up: winrust_common::shortcuts::Shortcut, drive: winrust_common::shortcuts::Shortcut, refresh: winrust_common::shortcuts::Shortcut) -> String {
    let mut parts = vec![
        t!("Щелчок: открыть папку / показать файл    Ctrl+щелчок: открыть в проводнике", "Click: open folder / show file    Ctrl+click: reveal in Explorer", ja: "クリック: フォルダーを開く / ファイルを表示    Ctrl+クリック: エクスプローラーで開く", pt: "Clique: abrir pasta / mostrar arquivo    Ctrl+clique: abrir no Explorer", zh: "单击：打开文件夹 / 定位文件    Ctrl+单击：在资源管理器中定位", es: "Clic: abrir carpeta / mostrar archivo    Ctrl+clic: mostrar en el Explorador", fr: "Clic\u{00A0}: ouvrir le dossier / afficher le fichier    Ctrl+clic\u{00A0}: afficher dans l’Explorateur", tw: "點一下：開啟資料夾 / 顯示檔案    Ctrl+點一下：在檔案總管中顯示", ar: "النقر: فتح المجلد / عرض الملف    Ctrl+النقر: الإظهار في مستكشف الملفات", uk: "Клік: відкрити теку / показати файл    Ctrl+клік: показати в Провіднику", pl: "Kliknięcie: otwórz folder / pokaż plik    Ctrl+kliknięcie: pokaż w Eksploratorze").to_string(),
        if up.is_none() {
            t!("ПКМ: вверх", "Right click: up", ja: "右クリック: 上へ", pt: "Botão direito: subir", zh: "右键：上一层", es: "Clic derecho: subir", fr: "Clic droit\u{00A0}: remonter", tw: "右鍵：上一層", ar: "النقر بزر الماوس الأيمن: إلى الأعلى", uk: "ПКМ: угору", pl: "Prawy przycisk: w górę").into()
        } else {
            tf!("ПКМ, {}: вверх", "Right click, {}: up", ja: "右クリック、{}: 上へ", pt: "Botão direito, {}: subir", zh: "右键、{}：上一层", es: "Clic derecho, {}: subir", fr: "Clic droit, {}\u{00A0}: remonter", tw: "右鍵、{}：上一層", ar: "النقر بزر الماوس الأيمن، {}: إلى الأعلى", uk: "ПКМ, {}: угору", pl: "Prawy przycisk, {}: w górę", up.format())
        },
    ];
    parts.push(t!("←/→: фокус, Enter: открыть", "←/→: focus, Enter: open").into());
    if !drive.is_none() {
        parts.push(tf!("{}: диск", "{}: drive", ja: "{}: ドライブ", pt: "{}: unidade", zh: "{}：磁盘", es: "{}: unidad", fr: "{}\u{00A0}: lecteur", tw: "{}：磁碟機", ar: "{}: محرك أقراص", uk: "{}: диск", pl: "{}: dysk", drive.format()));
    }
    if !refresh.is_none() {
        parts.push(tf!("{}: обновить", "{}: rescan", ja: "{}: 再スキャン", pt: "{}: examinar", zh: "{}：重新扫描", es: "{}: volver a analizar", fr: "{}\u{00A0}: réanalyser", tw: "{}：重新掃描", ar: "{}: إعادة الفحص", uk: "{}: оновити", pl: "{}: skanuj ponownie", refresh.format()));
    }
    parts.join("    ")
}

fn up(hwnd: HWND) {
    APP.with_borrow_mut(App::back);
    unsafe { InvalidateRect(hwnd, null(), 0) };
}

fn activate_cell(hwnd: HWND, id: u32, ctrl: bool) {
    let path = APP.with_borrow_mut(|a| {
        if !a.cells.iter().any(|&(_, visible)| visible == id) { return None; }
        if id == OTHER { a.enter(id); return None; }
        let t = a.tree.as_ref()?;
        if t.recs.get(&id)?.dir && !ctrl {
            a.enter(id);
            None
        } else {
            Some(path_of(&t.recs, id, a.drive).0)
        }
    });
    if let Some(path) = path { winrust_common::reveal(&path); }
    unsafe { InvalidateRect(hwnd, null(), 0) };
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if winrust_common::style::is_saved_change(msg, wp, lp) || winrust_common::style::is_windows_appearance_change(msg, wp)
            || (msg == WM_TIMER && wp == 0x4150 && winrust_common::style::refresh_user_appearance()) {
            winrust_common::style::reload(); // the style changed in the bar's menu
            title_bar(hwnd);
            winrust_common::icons::apply(hwnd, 1);
            InvalidateRect(hwnd, null(), 0);
            return 0;
        }
        match msg {
            WM_CREATE => {
                SetTimer(hwnd, 0x4150, 450, None); // read-only color fallback for an elevated scan window
                let dpi = GetDpiForSystem() as i32;
                let f = CreateFontW(-(15 * dpi / 96), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(winrust_common::style::sans_face()).as_ptr());
                let header = CreateFontW(-(23 * dpi / 96), 0, 0, 0, 600, 0, 0, 0, 1, 0, 0, 5, 0, wide(winrust_common::style::sans_face()).as_ptr());
                APP.with_borrow_mut(|a| (a.dpi, a.font, a.header_font) = (dpi, f as isize, header as isize));
                0
            }
            WM_PAINT => {
                paint(hwnd);
                0
            }
            WM_ERASEBKGND => 1,
            WM_DONE => {
                let r = *Box::from_raw(lp as *mut Result<Tree, String>);
                if wp != APP.with_borrow(|a| a.scan) {
                    return 0;
                }
                match r {
                    Ok(t) => APP.with_borrow_mut(|a| {
                        a.status = ScanDisplay::Ready;
                        a.tree = Some(t);
                    }),
                    Err(e) => APP.with_borrow_mut(|a| a.status = ScanDisplay::Failed(e)),
                }
                InvalidateRect(hwnd, null(), 0);
                0
            }
            WM_MOUSEMOVE => {
                let changed = APP.with_borrow_mut(|a| {
                    let n = a.hit(lp);
                    std::mem::replace(&mut a.hot, n) != n
                });
                if changed {
                    let mut track = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                    TrackMouseEvent(&mut track);
                    InvalidateRect(hwnd, null(), 0);
                }
                0
            }
            MOUSE_LEAVE => {
                APP.with_borrow_mut(|a| a.hot = None);
                InvalidateRect(hwnd, null(), 0);
                0
            }
            WM_SIZE => {
                APP.with_borrow_mut(|a| { a.hot = None; a.cells.clear(); });
                InvalidateRect(hwnd, null(), 0);
                0
            }
            WM_SETFOCUS | WM_KILLFOCUS => { InvalidateRect(hwnd, null(), 0); 0 }
            WM_LBUTTONDOWN => {
                let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
                let id = APP.with_borrow(|a| a.hit(lp).map(|n| a.cells[n].1));
                if let Some(id) = id { activate_cell(hwnd, id, ctrl); }
                0
            }
            WM_RBUTTONDOWN => {
                up(hwnd);
                0
            }
            m if m == winrust_common::shortcuts::msg() => {
                winrust_common::shortcuts::reload();
                InvalidateRect(hwnd, null(), 0);
                0
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                use winrust_common::shortcuts::{current_mods, get, Action};
                let (vk, mods) = (wp as u32, current_mods());
                let is = |a: Action| get(a).matches(mods, vk);
                if vk == VK_ESCAPE as u32 && mods == 0 {
                    DestroyWindow(hwnd);
                } else if is(Action::DiskUp) {
                    up(hwnd);
                } else if is(Action::DiskRefresh) {
                    rescan(hwnd, APP.with_borrow(|a| a.drive));
                } else if is(Action::DiskNextDrive) {
                    let (d, all) = (APP.with_borrow(|a| a.drive), fixed_drives());
                    if let Some(n) = all.iter().position(|&c| c == d) {
                        rescan(hwnd, all[(n + 1) % all.len()]);
                    }
                } else if mods == 0 && matches!(vk as u16, VK_LEFT | VK_RIGHT) {
                    APP.with_borrow_mut(|a| {
                        a.focused = keyboard_item(&a.cells, a.focused, vk as u16 == VK_LEFT);
                        a.hot = None;
                    });
                    InvalidateRect(hwnd, null(), 0);
                } else if mods == 0 && vk as u16 == VK_RETURN && lp & (1 << 30) == 0 {
                    if let Some(id) = APP.with_borrow(|a| a.focused) { activate_cell(hwnd, id, false); }
                }
                0
            }
            WM_DESTROY => {
                for f in APP.with_borrow(|a| [a.font, a.header_font]) {
                    if f != 0 { DeleteObject(f as _); }
                }
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

/// The token's elevation type: 3 is the split token Explorer gives, which a UAC request raises. Anything else without admin
/// rights cannot be raised from here: a standard user (1), or the "basic user" token `runas /trustlevel` derives from an
/// elevated one (WinRust starts the bar, the search and what they open with it), which still says 2 (full). From that one
/// a UAC request quietly starts another copy without rights.
fn elevation() -> i32 {
    use windows_sys::Win32::{Security::{GetTokenInformation, TOKEN_QUERY, TokenElevationType}, System::Threading::{GetCurrentProcess, OpenProcessToken}};
    unsafe {
        let (mut tok, mut kind, mut n) = (null_mut(), 0i32, 0u32);
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok) == 0 {
            return 1;
        }
        let ok = GetTokenInformation(tok, TokenElevationType, (&mut kind as *mut i32).cast(), 4, &mut n) != 0;
        CloseHandle(tok);
        if ok { kind } else { 1 }
    }
}

/// Explorer is the shell (not WinRust's file manager): it can start a program with its own token.
fn explorer_is_shell() -> bool {
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(GetShellWindow(), &mut pid);
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if p.is_null() {
            return false;
        }
        let (mut b, mut len) = ([0u16; 520], 520u32);
        let ok = QueryFullProcessImageNameW(p, 0, b.as_mut_ptr(), &mut len) != 0;
        CloseHandle(p);
        ok && String::from_utf16_lossy(&b[..len as usize]).to_lowercase().ends_with("\\explorer.exe")
    }
}

/// Explorer starts programs without arguments: the copy it starts finds them here (written a moment before).
fn note_path() -> Option<std::path::PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|l| std::path::PathBuf::from(l).join(r"WinRust\disk-start.txt"))
}

fn take_note() -> Option<Vec<String>> {
    let p = note_path()?;
    let fresh = p.metadata().ok()?.modified().ok()?.elapsed().is_ok_and(|e| e.as_secs() < 30);
    let text = std::fs::read_to_string(&p).ok()?;
    let _ = std::fs::remove_file(&p);
    fresh.then(|| text.split_whitespace().map(String::from).collect())
}

fn main() {
    unsafe {
        let mut args: Vec<String> = std::env::args().skip(1).collect();
        if args.is_empty() {
            args = take_note().unwrap_or_default();
        }
        let has = |f: &str| args.iter().any(|a| a == f);
        let drive = args.iter().find(|a| a.len() == 2 && a.ends_with(':')).and_then(|a| a.chars().next()).filter(char::is_ascii_alphabetic).map_or('C', |c| c.to_ascii_uppercase());
        if IsUserAnAdmin() == 0 {
            // raw volume access needs admin. Asked for once at most: on a PC that elevates without a prompt, a copy that
            // could not be raised started the next one forever (the cursor spun, nothing opened)
            let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
            let mode = format!("{drive}:");
            if has("--elevated") {
                let msg = t!("ElevenRust Disk нужны права администратора, чтобы читать диски, а Windows их не дала. Откройте его из меню «Пуск».", "ElevenRust Disk needs administrator rights to read the drives, and Windows did not give them. Open it from the Start menu.", ja: "ElevenRust Disk はドライブを読み取るために管理者権限が必要ですが、Windows から付与されませんでした。スタート メニューから開いてください。", pt: "O ElevenRust Disk precisa de direitos de administrador para ler as unidades, e o Windows não os concedeu. Abra-o pelo menu Iniciar.", zh: "ElevenRust Disk 需要管理员权限才能读取磁盘，但 Windows 没有授予。请从开始菜单打开它。", es: "ElevenRust Disk necesita permisos de administrador para leer las unidades y Windows no los concedió. Ábrelo desde el menú Inicio.", de: "ElevenRust Disk benötigt Administratorrechte, um die Laufwerke zu lesen, und Windows hat sie nicht erteilt. Öffnen Sie es über das Startmenü.", fr: "ElevenRust Disk a besoin des droits d’administrateur pour lire les lecteurs, mais Windows ne les lui a pas accordés. Ouvrez-le depuis le menu Démarrer.", tr: "ElevenRust Disk sürücüleri okumak için yönetici izni istiyor, Windows vermedi. Başlat menüsünden aç.", tw: "ElevenRust Disk 需要系統管理員權限才能讀取磁碟機，但 Windows 未授予該權限。請從「開始」功能表開啟它。");
                MessageBoxW(null_mut(), wide(msg).as_ptr(), wide("ElevenRust Disk").as_ptr(), MB_ICONWARNING);
                return;
            }
            if elevation() != 3 && !has("--via-shell") && explorer_is_shell() {
                // a token UAC cannot raise: Explorer starts a copy with its own, and that one asks
                if let Some(note) = note_path() {
                    let _ = note.parent().map(std::fs::create_dir_all);
                    if std::fs::write(&note, format!("{mode} --via-shell")).is_ok() && std::process::Command::new("explorer.exe").arg(&exe).spawn().is_ok() {
                        return;
                    }
                }
            }
            ShellExecuteW(null_mut(), wide("runas").as_ptr(), wide(&exe).as_ptr(), wide(&format!("{mode} --elevated")).as_ptr(), null(), SW_SHOWNORMAL);
            return;
        }
        SetProcessDPIAware();
        let (inst, class) = (GetModuleHandleW(null()), wide("WinRustDisk"));
        let wc = WNDCLASSW { style: 0, lpfnWndProc: Some(proc), cbClsExtra: 0, cbWndExtra: 0, hInstance: inst, hIcon: LoadIconW(inst, 1 as _), hCursor: LoadCursorW(null_mut(), IDC_ARROW), hbrBackground: null_mut(), lpszMenuName: null(), lpszClassName: class.as_ptr() };
        RegisterClassW(&wc);
        let p = winrust_common::place::centered(1280, 800);
        let title = t!("ElevenRust · Анализ диска", "ElevenRust · Disk analysis");
        let hwnd = CreateWindowExW(0, class.as_ptr(), wide(title).as_ptr(), WS_OVERLAPPEDWINDOW | WS_VISIBLE, p.x, p.y, p.w, p.h, null_mut(), null_mut(), inst, null());
        winrust_common::shortcuts::allow_broadcast(hwnd); // runs elevated, the settings program does not
        winrust_common::icons::apply(hwnd, 1);
        title_bar(hwnd);
        rescan(hwnd, drive);
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Use the real Win32 size message on an owned window without starting a disk scan.
    #[test]
    fn resizing_invalidates_the_whole_client() {
        unsafe extern "system" fn size_proc(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
            if m == WM_SIZE { return unsafe { proc(w, m, wp, lp) }; }
            unsafe { DefWindowProcW(w, m, wp, lp) }
        }
        unsafe {
            use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
            let instance = GetModuleHandleW(null());
            let class = wide("ElevenRustDiskResizeTest");
            assert_ne!(RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(size_proc), hInstance: instance, lpszClassName: class.as_ptr(), ..std::mem::zeroed()
            }), 0);
            let w = CreateWindowExW(WS_EX_NOACTIVATE, class.as_ptr(), null(), WS_POPUP,
                0, 0, 240, 180, std::ptr::null_mut(), std::ptr::null_mut(), instance, null());
            assert!(!w.is_null());
            SetWindowPos(w, HWND_BOTTOM, -2000, -2000, 240, 180, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            ValidateRect(w, null());
            // Windows need not invalidate old pixels on growth without CS_H/VREDRAW.
            // A size message must explicitly request a whole-client redraw.
            SendMessageW(w, WM_SIZE, SIZE_RESTORED as usize, (180 << 16) | 240);
            let mut update: RECT = std::mem::zeroed();
            let pending = GetUpdateRect(w, &mut update, 0) != 0;
            DestroyWindow(w);
            UnregisterClassW(class.as_ptr(), instance);
            assert!(pending);
            assert_eq!((update.left, update.top, update.right, update.bottom), (0, 0, 240, 180));
        }
    }

    #[test]
    fn desktop_layout_has_separate_map_summary_and_status_bands() {
        for (w, h, dpi) in [(1220, 790, 96), (1400, 720, 144), (520, 300, 96), (0, 0, 96)] {
            let l = disk_layout(w, h, dpi);
            assert!(l.header.bottom <= l.map.top && l.map.bottom <= l.footer.top);
            assert!(l.map.left <= l.map.right && l.map.right <= w);
            if let Some(r) = l.legend {
                assert!(l.map.right < r.left && r.right <= w && r.bottom <= l.footer.top);
            }
        }
        assert!(disk_layout(1220, 790, 96).legend.is_some());
        assert!(disk_layout(520, 300, 96).legend.is_none());
    }

    #[test]
    fn scan_header_reports_mapped_size_only_for_ready_data() {
        let expected = human(2400);
        assert!(!header_text(&ScanDisplay::Reading, 'D', None, Some(2400)).1.contains(&expected));
        assert!(!header_text(&ScanDisplay::Failed("fixture".into()), 'D', None, Some(2400)).1.contains(&expected));
        let (head, detail) = header_text(&ScanDisplay::Ready, 'D', Some(r"D:\Example"), Some(2400));
        assert_eq!(head, r"D:\Example");
        assert!(detail.contains(&expected));
        assert!(!header_text(&ScanDisplay::Ready, 'D', None, None).1.contains(&human(0)));
    }

    #[test]
    fn keyboard_focus_uses_actual_visible_cell_ids() {
        let r = RECT { left: 0, top: 0, right: 8, bottom: 8 };
        let cells = [(r, 71), (r, 84), (r, OTHER)];
        assert_eq!(keyboard_item(&cells, None, false), Some(71));
        assert_eq!(keyboard_item(&cells, Some(71), false), Some(84));
        assert_eq!(keyboard_item(&cells, Some(OTHER), false), Some(OTHER));
        assert_eq!(keyboard_item(&cells, Some(OTHER), true), Some(84));
        assert_eq!(keyboard_item(&[], Some(71), true), None);
    }

    #[test]
    fn back_restores_overflow_page_and_invalidates_old_targets() {
        let mut a = App { cur: ROOT, ..Default::default() };
        a.cells.push((RECT { left: 10, top: 10, right: 40, bottom: 40 }, OTHER));
        assert_eq!(a.hit((20 << 16) | 20), Some(0));
        assert_eq!(a.hit((20 << 16) | 40), None);
        a.enter(OTHER);
        assert!(a.cells.is_empty());
        a.enter(OTHER);
        a.enter(42);
        assert_eq!((a.cur, a.offset), (42, 0));
        a.page = Some(Page::default());
        a.back();
        assert!(a.page.is_none());
        assert_eq!((a.cur, a.offset), (ROOT, 598));
        a.back();
        assert_eq!((a.cur, a.offset), (ROOT, 299));
        a.back();
        a.back();
        assert_eq!((a.cur, a.offset), (ROOT, 0));
    }

    #[test]
    fn overflow_preserves_bytes_and_reaches_each_child_once() {
        for count in [0, 1, 299, 300, 301, 599, 600, 3939] {
            let t = build((0..count).map(|i| (100 + i, Rec {
                parent: ROOT, name: i.to_string(), dir: false, alloc: u64::from(i + 1), logical: 0,
            })).collect());
            let mut seen = std::collections::HashSet::new();
            let mut bytes = t.tot.get(&ROOT).copied().unwrap_or_default();
            loop {
                let v = page(&t, ROOT, seen.len());
                assert!(v.items.len() <= MAX_CELLS);
                assert!(v.items.windows(2).all(|w| w[0].1 >= w[1].1));
                assert_eq!(v.items.iter().map(|i| i.1).sum::<u64>(), bytes);
                assert_eq!(v.count > 0, count as usize - seen.len() > MAX_CELLS);
                for (id, size) in v.items {
                    if id != OTHER { assert!(seen.insert(id)); bytes -= size; }
                }
                assert_eq!(bytes, v.rest);
                if v.count == 0 { break; }
            }
            assert_eq!(seen.len(), count as usize);
        }
    }

    #[test]
    fn treemap_fills_the_rect_and_keeps_size_ratios() {
        let items = [(1, 600), (2, 300), (3, 200), (4, 100), (5, 100)];
        let cells = squarify(&items, (0.0, 0.0, 400.0, 300.0));
        assert_eq!(cells.len(), 5);
        let a = |id: u32| {
            let r = cells.iter().find(|c| c.0 == id).unwrap().1;
            (r[2] - r[0]) * (r[3] - r[1])
        };
        let total: f64 = (1..=5).map(a).sum();
        assert!((total - 120_000.0).abs() < 1.0, "area {total}");
        assert!((a(1) / a(2) - 2.0).abs() < 1e-6);
    }

    #[test]
    fn footer_hint_follows_configured_shortcuts() {
        use winrust_common::shortcuts::{Action, NONE, Shortcut};
        let def = footer_hint(Action::DiskUp.default(), Action::DiskNextDrive.default(), Action::DiskRefresh.default());
        assert!(def.contains("Backspace") && def.contains("Tab") && def.contains("F5"), "{def}");
        let custom = footer_hint(Shortcut::new(0, b'U' as u32), NONE, Shortcut::new(winrust_common::shortcuts::MOD_CONTROL, b'R' as u32));
        assert!(custom.contains("U") && !custom.contains("Tab") && !custom.contains("none") && custom.contains("Ctrl+R"), "{custom}");
        let all_off = footer_hint(NONE, NONE, NONE);
        assert!(!all_off.contains("Backspace") && !all_off.contains("Tab") && !all_off.contains("F5") && !all_off.contains("none"), "{all_off}");
    }
}
