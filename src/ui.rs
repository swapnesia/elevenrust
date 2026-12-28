//! The window: drawing (GDI+ shapes, GDI text), layout, dialogs and the message loop handler.
use crate::*;

// ---------- drawing ----------
//
// One back buffer per paint: GDI+ for the anti-aliased shapes, then GDI (ClearType) for text on top.

pub(crate) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// COLORREF (0x00BBGGRR) + alpha -> GDI+ ARGB.
pub(crate) const fn argb(c: u32, a: u8) -> u32 {
    (a as u32) << 24 | (c & 255) << 16 | (c >> 8 & 255) << 8 | (c >> 16 & 255)
}

pub(crate) fn lerp(a: u32, b: u32, t: f32) -> u32 {
    let m = |sh: u32| (((a >> sh & 255) as f32) * (1.0 - t) + ((b >> sh & 255) as f32) * t) as u32;
    m(0) | m(8) << 8 | m(16) << 16
}

pub(crate) type Box4 = [f32; 4]; // left, top, right, bottom in logical px

pub(crate) struct Ui {
    dc: HDC,
    g: *mut GpGraphics,
    s: f32,
}
impl Ui {
    fn px(&self, v: f32) -> i32 {
        (v * self.s).round() as i32
    }
    unsafe fn shape(&self, b: Box4, rad: f32, color: u32) {
        let (s, mut path) = (self.s, null_mut::<GpPath>());
        let (x, y, w, h) = (b[0] * s, b[1] * s, (b[2] - b[0]) * s, (b[3] - b[1]) * s);
        let d = (rad * 2.0 * s).min(h).min(w).max(0.01);
        GdipCreatePath(FillModeAlternate, &mut path);
        GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
        GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
        GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
        GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
        GdipClosePathFigure(path);
        let mut br = null_mut::<GpSolidFill>();
        GdipCreateSolidFill(color, &mut br);
        GdipFillPath(self.g, br as *mut GpBrush, path);
        GdipDeleteBrush(br as *mut GpBrush);
        GdipDeletePath(path);
    }
    /// Rounded box with a 1 px outline (`line` == `fill` for none).
    unsafe fn round(&self, b: Box4, rad: f32, fill: u32, line: u32) {
        if line != fill {
            self.shape(b, rad, argb(line, 255));
            let i = 1.0 / self.s;
            self.shape([b[0] + i, b[1] + i, b[2] - i, b[3] - i], rad - i, argb(fill, 255));
        } else {
            self.shape(b, rad, argb(fill, 255));
        }
    }
    unsafe fn font(&self, size: f32, weight: i32, face: &str) -> HFONT {
        CreateFontW(-self.px(size), 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, wide(face).as_ptr())
    }
    unsafe fn text_in(&self, s: &str, b: Box4, size: f32, weight: i32, color: u32, flags: u32, face: &str) {
        let f = self.font(size, weight, face);
        let of = SelectObject(self.dc, f);
        SetTextColor(self.dc, color);
        SetBkMode(self.dc, TRANSPARENT as i32);
        let mut r = RECT { left: self.px(b[0]), top: self.px(b[1]), right: self.px(b[2]), bottom: self.px(b[3]) };
        DrawTextW(self.dc, wide(s).as_ptr(), -1, &mut r, flags | DT_NOPREFIX);
        SelectObject(self.dc, of);
        DeleteObject(f);
    }
    unsafe fn text(&self, s: &str, b: Box4, size: f32, weight: i32, color: u32, flags: u32) {
        self.text_in(s, b, size, weight, color, flags, winrust_common::style::sans_face());
    }
    /// Height with the same font, width and flags used to draw scrollable confirmation text.
    unsafe fn wrapped_height(&self, s: &str, width: f32) -> f32 {
        let f = self.font(12.5, 400, winrust_common::style::sans_face());
        let prev = SelectObject(self.dc, f);
        let mut rect = RECT { right: self.px(width), ..zeroed() };
        DrawTextW(self.dc, wide(s).as_ptr(), -1, &mut rect, DT_WORDBREAK | DT_EDITCONTROL | DT_NOPREFIX | DT_CALCRECT);
        SelectObject(self.dc, prev);
        DeleteObject(f);
        (rect.bottom - rect.top) as f32 / self.s + 2.0
    }
    /// Width of a single line of text, logical px.
    unsafe fn width(&self, s: &str, size: f32, weight: i32) -> f32 {
        let f = self.font(size, weight, winrust_common::style::sans_face());
        let of = SelectObject(self.dc, f);
        let mut r: RECT = zeroed();
        DrawTextW(self.dc, wide(s).as_ptr(), -1, &mut r, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
        SelectObject(self.dc, of);
        DeleteObject(f);
        r.right as f32 / self.s
    }
}

// layout, logical px: a setup wizard. A dark header with the accent line under it, the steps on the left, one page at a
// time on the right, the buttons at the bottom right.
pub(crate) const WIN_W: f32 = 800.0;
pub(crate) const WIN_H: f32 = 728.0;
const HEAD_H: f32 = 64.0;
const SIDE_W: f32 = 210.0;
const PAD: f32 = 32.0;
const X0: f32 = SIDE_W + PAD; // left edge of the page
const X1: f32 = WIN_W - PAD; // right edge of the page
const FOOT_Y: f32 = WIN_H - 68.0; // the footer's hairline
pub(crate) const BTN_H: f32 = 34.0;
const BTN_Y: f32 = WIN_H - 50.0;
pub(crate) const BTN_W: f32 = 130.0;
/// Rows of the custom page: every component that can be installed.
const N_ROWS: usize = {
    let (mut n, mut i) = (0, 0);
    while i < PLUGINS.len() {
        if PLUGINS[i].actions.is_some() {
            n += 1;
        }
        i += 1;
    }
    n
};
const N_GROUPS: u8 = CLEANUP + 1;
const ROW_H: f32 = 28.0;
const GROUP_H: f32 = 28.0; // a section's caption on the custom page
const LIST_TOP: f32 = 152.0; // the custom page's first caption
const NOTE_Y: f32 = FOOT_Y - 50.0; // status / the hovered component's description
const _: () = assert!(LIST_TOP + N_GROUPS as f32 * GROUP_H + N_ROWS as f32 * ROW_H <= NOTE_Y, "the custom list runs into the note: make WIN_H taller");

// clickable things
pub(crate) const ID_MAIN: usize = 0; // the primary button of the page
pub(crate) const ID_ROLLBACK: usize = 1;
pub(crate) const ID_OK: usize = 2;
pub(crate) const ID_CANCEL: usize = 3;
pub(crate) const ID_SWITCH: usize = 4;
pub(crate) const ID_GEAR: usize = 5;
pub(crate) const ID_LANG: usize = 6;
pub(crate) const ID_UPDATE: usize = 9; // manual signed-release download, never an install action
const ID_OPEN_RELEASE: usize = 20;
const ID_BACK: usize = 10;
const ID_RECOMMENDED: usize = 11;
const ID_CUSTOM: usize = 12;
const ID_TRY: usize = 13; // "try without installing" on the first page, nothing installed yet
const ID_UPD_PAGE: usize = 15; // first page: "Update" lists the installed components to update (#539)
const ID_SHORTCUTS: usize = 16; // opens rust-shortcuts.exe when installed
const ID_DEFAULT_APPS: usize = 17; // done page: opens Default apps for WinRust Notepad
const ID_DESKTOP: usize = 18;
const ID_RESTORE_DESKTOP: usize = 19;
const MODE_CARDS: [usize; 3] = [ID_RECOMMENDED, ID_DESKTOP, ID_CUSTOM];
pub(crate) const ID_CHECK: usize = 100; // + plugin index: the whole row toggles it
pub(crate) const STARTING: usize = usize::MAX - 1; // JOB before apply() picks its first step

pub(crate) const APPEARANCE_TIMER: usize = 0x4150;
use winrust_common::style as theme;


thread_local! {
    static PAGE: Cell<u8> = const { Cell::new(0) }; // 0 options, 1 components, 2 working, 3 done
    static INSTALL_MODE: Cell<usize> = const { Cell::new(ID_RECOMMENDED) };
    static REMOVING_ALL: Cell<bool> = const { Cell::new(false) };
    static RESTORING_DESKTOP: Cell<bool> = const { Cell::new(false) };
    static UPD_ONLY: Cell<bool> = const { Cell::new(false) }; // the custom page picks components to update, nothing is added or removed (#539)
}
/// Ticks of the "update selected" mode, apart from SELECTED: leaving the mode keeps the install / remove choice as it was.
static PICK: [std::sync::atomic::AtomicBool; PLUGINS.len()] = [const { std::sync::atomic::AtomicBool::new(false) }; PLUGINS.len()];

/// What "update selected" can refresh: installed components, not the extras (debloat and purge would run again).
fn open_update_page() {
    UPD_ONLY.set(true);
    updatable().for_each(|i| PICK[i].store(true, Relaxed));
    MSG.lock().unwrap().0.clear();
    PAGE.set(1);
    HOVER.set(None);
}

fn updatable() -> impl Iterator<Item = usize> {
    (0..PLUGINS.len()).filter(|&i| {
        let p = &PLUGINS[i];
        update_eligible(p.name, p.actions.is_some(), p.bulk, INSTALLED[i].load(Relaxed))
    })
}

/// The picked components, in install order.
fn picked() -> Vec<usize> {
    updatable().filter(|&i| PICK[i].load(Relaxed)).collect()
}
/// What the last job did, (plugin, install?, error) in order: the done page lists it.
pub(crate) static RESULTS: Mutex<Vec<(usize, bool, Option<String>)>> = Mutex::new(Vec::new());

/// Installable components, in install order (topbar comes before rust-explorer, which needs it).
pub(crate) fn ready() -> impl Iterator<Item = usize> {
    (0..PLUGINS.len()).filter(|&i| PLUGINS[i].actions.is_some() && PLUGINS[i].bulk)
}

/// On request only (command line `install debloat` or its box here), never part of "install everything".
pub(crate) fn extras() -> impl Iterator<Item = usize> {
    (0..PLUGINS.len()).filter(|&i| PLUGINS[i].actions.is_some() && !PLUGINS[i].bulk)
}

/// Every component the window can install, in install order: the components, then the extras.
pub(crate) fn rows() -> impl Iterator<Item = usize> {
    ready().chain(extras())
}

/// What the button would do now: (to remove, to install).
pub(crate) fn diff() -> (Vec<usize>, Vec<usize>) {
    plan(&rows().collect::<Vec<_>>(), |i| INSTALLED[i].load(Relaxed), |i| SELECTED[i].load(Relaxed))
}

/// The custom page starts as the system is, so a tick there is a change the user makes. The first page starts on
/// "Recommended" while that has something to add.
pub(crate) fn reset_selection() {
    UPD_ONLY.set(false);
    PICK.iter().for_each(|p| p.store(false, Relaxed));
    for i in rows() {
        SELECTED[i].store(INSTALLED[i].load(Relaxed), Relaxed);
    }
    INSTALL_MODE.set(if safe_steps().1 { ID_CUSTOM } else { ID_RECOMMENDED });
}

/// "Recommended": (the tools that replace nothing still to add, or the installed ones and true when none is missing).
fn safe_steps() -> (Vec<usize>, bool) {
    safe_plan(ready().map(|i| (i, PLUGINS[i].name, INSTALLED[i].load(Relaxed))))
}

fn desktop_steps(install: bool) -> Vec<usize> {
    let components = ready().map(|i| {
        let n = PLUGINS[i].name;
        (i, n, INSTALLED[i].load(Relaxed) || (!install && n == RUST_EXPLORER && RX_LEFTOVERS.load(Relaxed)))
    });
    desktop_plan(components, install, TOPBAR_LEFTOVERS.load(Relaxed))
}

fn desktop_title() -> &'static str {
    t!("Рабочий стол ElevenRust", "ElevenRust Desktop", ja: "ElevenRust デスクトップ", pt: "Área de trabalho ElevenRust", zh: "ElevenRust 桌面", cs: "Plocha ElevenRust", es: "Escritorio de ElevenRust", de: "ElevenRust-Desktop", fr: "Bureau ElevenRust", tr: "ElevenRust Masaüstü", tw: "ElevenRust 桌面", ko: "ElevenRust 데스크톱")
}

fn desktop_description() -> &'static str {
    t!("Заменит рабочий стол, панель задач, меню «Пуск» и Проводник. Остальные компоненты сохранятся.", "Replaces the desktop, taskbar, Start menu and File Explorer. Keeps other components.", ja: "デスクトップ、タスクバー、スタート メニュー、エクスプローラーを置き換えます。他のコンポーネントはそのままです。", pt: "Substitui a área de trabalho, a barra de tarefas, o menu Iniciar e o Explorador. Mantém os demais componentes.", zh: "替换桌面、任务栏、开始菜单和文件资源管理器。保留其他组件。", cs: "Nahradí plochu, hlavní panel, nabídku Start a Průzkumníka. Ostatní součásti zůstanou.", es: "Sustituye el escritorio, la barra de tareas, el menú Inicio y el Explorador. Conserva los demás componentes.", de: "Ersetzt Desktop, Taskleiste, Startmenü und Explorer. Andere Komponenten bleiben erhalten.", fr: "Remplace le bureau, la barre des tâches, le menu Démarrer et l’Explorateur. Les autres composants restent en place.", tr: "Masaüstünü, görev çubuğunu, Başlat menüsünü ve Dosya Gezgini’ni değiştirir. Diğer bileşenleri korur.", tw: "取代桌面、工作列、開始功能表和檔案總管。保留其他元件。", ko: "바탕 화면, 작업 표시줄, 시작 메뉴와 파일 탐색기를 교체합니다. 다른 구성 요소는 유지합니다.")
}

fn restore_desktop_box() -> Box4 {
    let top = card_box(MODE_CARDS.len() - 1)[3] + 14.0;
    [X0, top, X1, top + BTN_H]
}

fn primary_disabled() -> bool {
    if SETUP_STALE.get() { return true; }
    match INSTALL_MODE.get() {
        ID_DESKTOP => desktop_steps(true).is_empty(),
        ID_RECOMMENDED => safe_steps().1,
        _ => false,
    }
}

/// The running job's steps, (plugin, install?) in order: the progress page reads it.
pub(crate) static STEPS: Mutex<Vec<(usize, bool)>> = Mutex::new(Vec::new());

fn primary_box() -> Box4 {
    [X1 - BTN_W, BTN_Y, X1, BTN_Y + BTN_H]
}

fn back_box() -> Box4 {
    let p = primary_box();
    [p[0] - 10.0 - BTN_W, p[1], p[0] - 10.0, p[3]]
}

/// "Remove WinRust": plain red text at the bottom left of the first page.
pub(crate) fn rollback_box(_w: f32) -> Box4 {
    [X0 - 4.0, BTN_Y, X0 + 170.0, BTN_Y + BTN_H]
}

fn shortcuts_box() -> Box4 {
    [X0 + 172.0, BTN_Y, X0 + 254.0, BTN_Y + BTN_H]
}

/// "Try for 15 minutes": where "Remove WinRust" is once something is installed, a bit wider.
fn try_box() -> Box4 {
    [X0 - 4.0, BTN_Y, X0 + 330.0, BTN_Y + BTN_H]
}

/// The choice cards of the first page, in MODE_CARDS order.
const MODE_RIGHT: f32 = X0 + 282.0;

fn card_box(k: usize) -> Box4 {
    let t = 232.0 + k as f32 * 96.0;
    [X0, t, MODE_RIGHT, t + 86.0]
}

fn setup_preview_box() -> Box4 {
    [MODE_RIGHT + 14.0, card_box(0)[1], X1, card_box(MODE_CARDS.len() - 1)[3]]
}

/// "WinRust Notepad as default…": plain accent text at the bottom left of the done page, like "Remove WinRust" on the first.
fn default_apps_box() -> Box4 {
    [X0 - 4.0, BTN_Y, back_box()[0] - 12.0, BTN_Y + BTN_H]
}

thread_local! { static SHOW_DEFAULT: Cell<Option<bool>> = const { Cell::new(None) }; } // computed once per job

/// After installing wintools, when the signed-in user's .txt still opens with another program: Windows lets only the user
/// pick the default, so the done page links to Settings > Default apps > WinRust Notepad, where one click sets it.
fn show_default_link() -> bool {
    SHOW_DEFAULT.with(|c| {
        c.get().unwrap_or_else(|| {
            let installed = RESULTS.lock().unwrap().iter().any(|(i, install, err)| *install && err.is_none() && PLUGINS[*i].name == "wintools");
            let v = installed && !text_default_is_ours();
            c.set(Some(v));
            v
        })
    })
}

/// The user's handler for .txt is WinRust Notepad (UserChoiceLatest on newer Windows 11, else UserChoice).
fn text_default_is_ours() -> bool {
    let base = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.txt";
    let choice = reg_str(&format!(r"{base}\UserChoiceLatest\ProgId"), "ProgId").or_else(|| reg_str(&format!(r"{base}\UserChoice"), "ProgId"));
    choice.is_some_and(|p| p.eq_ignore_ascii_case("WinRustText"))
}

/// The custom page's list, top down: (section, None) is a section's caption, (section, Some(plugin)) a component's row.
/// The update mode lists only what it can update; a section with nothing in it is left out.
fn lines() -> Vec<(u8, Option<usize>, Box4)> {
    let shown: Vec<usize> = if UPD_ONLY.get() { updatable().collect() } else { rows().collect() };
    let (mut v, mut y) = (Vec::new(), LIST_TOP);
    for g in 0..N_GROUPS {
        let mine: Vec<usize> = shown.iter().copied().filter(|&i| PLUGINS[i].group == g).collect();
        if mine.is_empty() {
            continue;
        }
        v.push((g, None, [X0, y, X1, y + GROUP_H]));
        y += GROUP_H;
        for i in mine {
            v.push((g, Some(i), [X0, y, X1, y + ROW_H]));
            y += ROW_H;
        }
    }
    v
}

const NAME_X: f32 = X0 + 54.0; // the name column of a row
const DESC_X: f32 = X0 + 250.0; // the short description column

/// Settings gear on the row of the plugin that has settings (topbar): (plugin index, box).
fn gear_box() -> Option<(usize, Box4)> {
    lines().into_iter().find_map(|(_, i, r)| i.filter(|&i| PLUGINS[i].settings).map(|i| (i, [DESC_X - 30.0, r[1] + 5.0, DESC_X - 6.0, r[3] - 5.0])))
}

/// Open-shortcuts button on the row of `rust-shortcuts` when installed.
fn shortcuts_row_box() -> Option<(usize, Box4)> {
    lines().into_iter().find_map(|(_, i, r)| i.filter(|&i| PLUGINS[i].name == "rust-shortcuts" && INSTALLED[i].load(Relaxed)).map(|i| (i, [DESC_X - 30.0, r[1] + 5.0, DESC_X - 6.0, r[3] - 5.0])))
}

/// On/off switch inside the settings panel's first row.
pub(crate) fn switch_box(w: f32) -> Box4 {
    let (d, _, _) = settings_boxes(w);
    let mid = d[1] + 72.0 + 32.0;
    [d[2] - 24.0 - 16.0 - 40.0, mid - 12.0, d[2] - 24.0 - 16.0, mid + 12.0]
}

/// Manual recheck at the bottom of the step list.
pub(crate) fn update_box(_w: f32) -> Box4 {
    [19.0, WIN_H - 91.0, SIDE_W - 17.0, WIN_H - 55.0]
}

fn open_release_box(w: f32) -> Box4 {
    let [l, t, r, b] = update_box(w);
    [l, t - 43.0, r, b - 43.0]
}

/// The language drop-down at the right end of the header, and one item of its list.
pub(crate) fn lang_box(_w: f32) -> Box4 {
    [X1 - 132.0, 19.0, X1, 45.0]
}
const LANG_ITEM_H: f32 = 26.0; // one item of the open list
const LANG_LIST: &str = "WinRustLangList";

/// Dialog panel and its (cancel, ok) buttons. Grows with the text: warnings must not end in "...".
pub(crate) fn dialog_boxes(w: f32) -> (Box4, Box4, Box4) {
    // shortcut: lines are estimated from the length (wide scripts count double); measure the text if it still gets cut
    let lines: usize = DIALOG.with_borrow(|d| d.as_ref().map_or(0, |d| d.text.lines().map(|l| l.chars().map(|c| if c >= '\u{2E80}' { 2 } else { 1 }).sum::<usize>().div_ceil(66).max(1)).sum()));
    panel_boxes(w, (lines as f32 * 17.5 + 150.0).clamp(440.0, WIN_H - 16.0))
}

/// The settings panel (one switch) and its (unused, done) buttons: a dialog's, shorter.
fn settings_boxes(w: f32) -> (Box4, Box4, Box4) {
    panel_boxes(w, 210.0)
}

fn panel_boxes(w: f32, dh: f32) -> (Box4, Box4, Box4) {
    let dw = 520.0;
    let (l, t) = ((w - dw) / 2.0, (WIN_H - dh) / 2.0);
    let (bt, r) = (t + dh - 20.0 - BTN_H, l + dw - 20.0);
    ([l, t, l + dw, t + dh], [r - BTN_W - 8.0 - BTN_W, bt, r - BTN_W - 8.0, bt + BTN_H], [r - BTN_W, bt, r, bt + BTN_H])
}

/// Pixels per logical px: the screen's DPI, shrunk so the whole window fits the work area (small screens, big DPI).
pub(crate) fn scale() -> f32 {
    unsafe {
        let dc = GetDC(null_mut());
        let mut s = GetDeviceCaps(dc, LOGPIXELSX as i32) as f32 / 96.0;
        ReleaseDC(null_mut(), dc);
        let mut wa: RECT = zeroed();
        if SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut wa as *mut _ as *mut _, 0) != 0 {
            let frame = GetSystemMetrics(SM_CYCAPTION) + 2 * GetSystemMetrics(SM_CYFIXEDFRAME) + 8;
            s = s.min(((wa.bottom - wa.top - frame) as f32 / WIN_H).max(0.5));
        }
        s
    }
}

/// A button: `kind` 0 = primary (accent), 1 = secondary (outlined), 2 = danger (red), 3 = disabled.
pub(crate) unsafe fn button(ui: &Ui, b: Box4, label: &str, kind: u8, hot: bool) {
    let p = theme::pal();
    let (fill, line, wt) = match kind {
        0 => (p.accent, p.accent, 700),
        1 => (p.bg, p.dim, 600),
        2 => { let c = p.readable(BAD); (c, c, 700) },
        _ => (p.active, p.active, 600),
    };
    let (fill, line) = if hot && kind != 3 { (lerp(fill, p.text, 0.10), lerp(line, p.text, 0.16)) } else { (fill, line) };
    let fg = if matches!(kind, 0 | 2) { theme::ink_on(fill) } else if kind == 3 { p.dim } else { p.text };
    ui.round(b, 3.0, fill, line);
    ui.text(&label.to_uppercase(), b, 12.5, wt, fg, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
}

/// The on/off switch of the settings panel.
unsafe fn switch(ui: &Ui, b: Box4, on: bool, dim: bool) {
    let track = if on { theme::pal().accent } else { theme::pal().dim };
    let track = if dim { lerp(track, theme::card(), 0.5) } else { track };
    let h = b[3] - b[1];
    ui.round(b, h / 2.0, track, track);
    let k = h - 4.0;
    let x = if on { b[2] - 2.0 - k } else { b[0] + 2.0 };
    ui.round([x, b[1] + 2.0, x + k, b[3] - 2.0], k / 2.0, theme::ink_on(track), theme::ink_on(track));
}

/// A square check box: accent with a tick when on.
unsafe fn check(ui: &Ui, b: Box4, on: bool, dim: bool) {
    let c = if dim { lerp(theme::pal().accent, theme::pal().bg, 0.5) } else { theme::pal().accent };
    if on {
        ui.round(b, 2.0, c, c);
        ui.text_in("\u{E73E}", b, 11.0, 700, theme::ink_on(c), DT_CENTER | DT_VCENTER | DT_SINGLELINE, winrust_common::style::icon_face());
    } else {
        ui.round(b, 2.0, theme::pal().bg, if dim { theme::pal().line } else { theme::pal().dim });
    }
}

/// A round option button centred on (x, y).
unsafe fn radio(ui: &Ui, x: f32, y: f32, on: bool) {
    let r = 9.0;
    ui.round([x - r, y - r, x + r, y + r], r, theme::pal().bg, if on { theme::pal().accent } else { theme::pal().dim });
    if on {
        ui.round([x - 5.0, y - 5.0, x + 5.0, y + 5.0], 5.0, theme::pal().accent, theme::pal().accent);
    }
}

/// The coloured glyph of a component.
fn tile_color(name: &str) -> u32 {
    match name {
        "rust-search" => rgb(10, 132, 255),
        "rtaskmgr-win32" => rgb(48, 209, 88),
        "topbar" => rgb(94, 92, 230),
        "rust-explorer" | "rust-explorer-app" => rgb(255, 159, 10),
        "wiztree" => rgb(191, 90, 242),
        "photoview" => rgb(255, 55, 95),
        "rust-shortcuts" => rgb(50, 173, 230),
        "wintools" => rgb(48, 176, 199),
        "debloat" => rgb(100, 210, 255),
        "purge" => rgb(255, 69, 58),
        _ => rgb(142, 142, 147),
    }
}

/// The page's title and the line under it.
unsafe fn title(ui: &Ui, t: &str, sub: &str) {
    ui.text(t, [X0, 90.0, X1, 122.0], 22.0, 600, theme::pal().text, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
    ui.text(sub, [X0, 122.0, X1, 144.0], 13.0, 400, theme::pal().dim, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
}

/// A section's caption on the custom page.
fn group_name(g: u8) -> &'static str {
    match g {
        SHELL => t!("Оболочка: панель задач и Проводник", "Shell: the taskbar and Explorer", ja: "シェル: タスクバーとエクスプローラー", pt: "Shell: barra de tarefas e Explorer", zh: "外壳：任务栏和资源管理器", tw: "殼層：工作列與檔案總管"),
        REPLACE => t!("Замены программ Windows", "Replacements for Windows programs", ja: "Windows プログラムの置き換え", pt: "Substitutos de programas do Windows", zh: "替换 Windows 程序", tw: "取代 Windows 內建程式"),
        APPS => t!("Программы, которые ничего не меняют в Windows", "Apps that change nothing in Windows", ja: "Windows を何も変更しないアプリ", pt: "Apps que não mudam nada no Windows", zh: "不更改 Windows 的程序", tw: "不更動 Windows 設定的應用程式"),
        _ => t!("Очистка Windows: только по вашему выбору", "Windows clean-up: only when you choose", ja: "Windows のクリーンアップ: 選択したときのみ", pt: "Limpeza do Windows: só quando você escolher", zh: "Windows 清理：仅在手动选择时", tw: "Windows 清理：僅在您選擇時執行"),
    }
}

/// The status line (the last job's message, a language switch) or `fallback`, wrapped over two lines above the footer.
unsafe fn note(ui: &Ui, fallback: &str) {
    let (m, ok) = MSG.lock().unwrap().clone();
    let (m, fg) = if m.is_empty() { (fallback.to_string(), theme::pal().dim) } else if ok { (m, theme::pal().readable(GOOD)) } else { (m, theme::pal().readable(BAD)) };
    ui.text(&m, [X0, NOTE_Y, X1, FOOT_Y - 8.0], 12.0, 400, fg, DT_LEFT | DT_WORDBREAK | DT_EDITCONTROL | DT_END_ELLIPSIS);
}

fn names(v: &[usize]) -> String {
    v.iter().map(|&i| PLUGINS[i].title.get()).collect::<Vec<_>>().join(", ")
}

pub(crate) unsafe fn paint(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let hdc = BeginPaint(hwnd, &mut ps);
    let mut rc: RECT = zeroed();
    GetClientRect(hwnd, &mut rc);
    let (cw, ch) = (rc.right, rc.bottom);
    let mem = CreateCompatibleDC(hdc);
    let bmp = CreateCompatibleBitmap(hdc, cw, ch);
    let ob = SelectObject(mem, bmp);
    let s = scale();
    let bgb = CreateSolidBrush(theme::pal().bg);
    FillRect(mem, &rc, bgb);
    DeleteObject(bgb);
    let mut g = null_mut::<GpGraphics>();
    GdipCreateFromHDC(mem, &mut g);
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    let ui = Ui { dc: mem, g, s };
    let w = cw as f32 / s;
    let hover = HOVER.get();
    let hot = |id: usize| hover == Some(id);
    let icons = winrust_common::style::icon_face();
    let hair = 1.0 / s;
    let page = PAGE.get();
    let mode = INSTALL_MODE.get();

    // header: the name on the left, the language on the right, the accent line under it
    ui.shape([0.0, 0.0, w, HEAD_H], 0.0, argb(theme::pal().bg, 255));
    ui.shape([0.0, HEAD_H, w, HEAD_H + 3.0], 0.0, argb(theme::pal().accent, 255));
    let mark = [PAD - 6.0, 19.0, PAD + 20.0, 45.0];
    ui.round(mark, 3.0, theme::pal().accent, theme::pal().accent);
    ui.text("11", mark, 14.0, 800, theme::on_accent(), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    ui.text("ElevenRust", [PAD + 32.0, 0.0, X1, HEAD_H], 20.0, 700, theme::pal().text, DT_LEFT | DT_SINGLELINE | DT_VCENTER);
    let tw = ui.width("ElevenRust", 20.0, 700);
    ui.text(t!("Установка", "Setup", ja: "セットアップ", pt: "Instalação", zh: "安装程序", es: "Instalación", fr: "Installation", tr: "Kurulum", tw: "安裝程式", ko: "설치"), [PAD + 40.0 + tw, 0.0, X1 - 140.0, HEAD_H], 16.0, 300, theme::pal().dim, DT_LEFT | DT_SINGLELINE | DT_VCENTER);
    let lb = lang_box(w);
    let open = LANG_OPEN.get().is_some();
    ui.round(lb, 3.0, if hot(ID_LANG) || open { theme::pal().hover } else { theme::pal().bg }, if open { theme::pal().accent } else { theme::pal().line });
    ui.text(i18n::lang().name(), [lb[0] + 10.0, lb[1], lb[2] - 26.0, lb[3]], 13.0, 400, theme::pal().text, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
    ui.text_in(if open { "\u{E70E}" } else { "\u{E70D}" }, [lb[2] - 22.0, lb[1], lb[2] - 8.0, lb[3]], 9.0, 400, theme::pal().dim, DT_RIGHT | DT_SINGLELINE | DT_VCENTER, icons);

    // the steps on the left: the current one lit, the done ones ticked
    ui.shape([0.0, HEAD_H + 3.0, SIDE_W, WIN_H + 1.0], 0.0, argb(theme::input(), 255));
    let steps_names = [
        t!("Параметры", "Options", ja: "オプション", pt: "Opções", zh: "选项", es: "Opciones", de: "Optionen", tr: "Seçenekler", tw: "選項", ko: "옵션"),
        t!("Компоненты", "Components", ja: "コンポーネント", pt: "Componentes", zh: "组件", es: "Componentes", de: "Komponenten", fr: "Composants", tr: "Bileşenler", tw: "元件", ko: "구성 요소", ar: "المكونات", uk: "Компоненти", pl: "Składniki"),
        t!("Установка", "Installing", ja: "インストール", pt: "Instalação", zh: "安装", es: "Instalando", de: "Installation", fr: "Installation en cours", tr: "Yükleniyor", tw: "正在安裝", ko: "설치 중"),
        t!("Готово", "Finish", ja: "完了", pt: "Concluir", zh: "完成", es: "Finalizar", de: "Fertig", fr: "Terminé", tr: "Bitti", tw: "完成", ko: "완료", ar: "إنهاء", pl: "Zakończ"),
    ];
    for (k, label) in steps_names.iter().enumerate() {
        let y = 100.0 + k as f32 * 46.0;
        let cur = k as u8 == page;
        // Express picks the components itself: that step counts as done once it is past
        let done = (k as u8) < page;
        if cur {
            ui.shape([0.0, y, 4.0, y + 38.0], 0.0, argb(theme::pal().accent, 255));
            ui.shape([4.0, y, SIDE_W, y + 38.0], 0.0, argb(theme::pal().active, 255));
        }
        let c = [22.0, y + 8.0, 44.0, y + 30.0];
        if done {
            ui.round(c, 11.0, theme::pal().accent, theme::pal().accent);
            ui.text_in("\u{E73E}", c, 10.0, 700, theme::on_accent(), DT_CENTER | DT_VCENTER | DT_SINGLELINE, icons);
        } else {
            let line = if cur { theme::pal().accent } else { theme::pal().dim };
            ui.round(c, 11.0, theme::input(), line);
            ui.text(&(k + 1).to_string(), c, 11.0, 600, if cur { theme::pal().text } else { theme::pal().dim }, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        }
        let fg = if cur { theme::pal().text } else if done { lerp(theme::pal().text, theme::pal().dim, 0.3) } else { theme::pal().dim };
        ui.text(label, [56.0, y, SIDE_W - 8.0, y + 38.0], 13.5, if cur { 600 } else { 400 }, fg, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
    }
    let downloading = DOWNLOAD_BUSY.load(Relaxed);
    let (ready, installed_ready) = RELEASE_READY.with_borrow(|release|
        (release.is_some(), matches!(release, Some(ReadyRelease::Installed(_)))));
    let disabled = downloading || HANDOFF_BUSY.load(Relaxed) || BUSY.load(Relaxed);
    let status = RELEASE_LINE.with_borrow(|s| s.clone());
    ui.text(&status, [20.0, WIN_H - 202.0, SIDE_W - 16.0, WIN_H - 142.0], 12.5, 400, if ready { theme::pal().readable(GOOD) } else { theme::pal().dim },
        DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS | DT_EDITCONTROL);
    if ready {
        let label = if installed_ready { t!("Открыть новую версию", "Reopen setup") } else { t!("Открыть обновление", "Open update") };
        button(&ui, open_release_box(w), label, if disabled { 3 } else { 0 }, hot(ID_OPEN_RELEASE) && !disabled);
    }
    let check_text = if downloading { t!("Проверяем…", "Checking…") } else { t!("Перепроверить · F5", "Check again · F5") };
    button(&ui, update_box(w), check_text, if disabled { 3 } else { 1 }, hot(ID_UPDATE) && !disabled);

    ui.text(update::current(), [20.0, WIN_H - 48.0, SIDE_W - 12.0, WIN_H - 24.0], 12.0, 400, theme::pal().dim, DT_LEFT | DT_SINGLELINE | DT_VCENTER);
    ui.shape([SIDE_W, FOOT_Y, w, FOOT_Y + hair], 0.0, argb(theme::pal().line, 255));

    let n = PLUGINS.len();
    let n_inst = rows().filter(|&i| INSTALLED[i].load(Relaxed)).count();
    match page {
        0 => {
            let sub = if n_inst == 0 {
                t!("Выберите, как установить ElevenRust.", "Choose how to install ElevenRust.", ja: "ElevenRust のインストール方法を選んでください。", pt: "Escolha como instalar a ElevenRust.", zh: "请选择 ElevenRust 的安装方式。", es: "Elige cómo instalar ElevenRust.", de: "Wählen Sie, wie ElevenRust installiert werden soll.", fr: "Choisissez comment installer ElevenRust.", tr: "ElevenRust'u nasıl kuralım? Direksiyon sende.", tw: "請選擇 ElevenRust 的安裝方式。", ko: "ElevenRust 설치 방법을 선택하세요.").to_string()
            } else {
                tf!("Установлено компонентов: {}. Выберите, что сделать.", "{} components installed. Choose what to do.", ja: "インストール済みのコンポーネント: {} 個。操作を選んでください。", pt: "{} componentes instalados. Escolha o que fazer.", zh: "已安装 {} 个组件。请选择要执行的操作。", es: "{} componentes instalados. Elige qué hacer.", de: "{} Komponenten installiert. Wählen Sie, was Sie tun möchten.", fr: "{} composants installés. Choisissez l’action à effectuer.", tr: "{} bileşen yüklü. Şimdi ne yapalım?", tw: "已安裝 {} 個元件。請選擇要執行的動作。", n_inst)
            };
            title(&ui, t!("Параметры установки", "Installation options", ja: "インストール オプション", pt: "Opções de instalação", zh: "安装选项", es: "Opciones de instalación", de: "Installationsoptionen", fr: "Options d’installation", tr: "Kurulum seçenekleri", tw: "安裝選項", ko: "설치 옵션"), &sub);
            // the system check
            let admin = winrust_common::proc::elevated();
            let checks = [
                (admin, if admin { t!("Права администратора есть", "Running as administrator", ja: "管理者として実行中", pt: "Executando como administrador", zh: "正以管理员身份运行", es: "Ejecutándose como administrador", de: "Als Administrator ausgeführt", fr: "Exécution en tant qu’administrateur", tr: "Yönetici olarak çalışıyor", tw: "正以系統管理員身分執行", ko: "관리자 권한으로 실행 중") } else { t!("Нет прав администратора: запустите от имени администратора", "Not an administrator: run the installer as administrator", ja: "管理者ではありません: 管理者として実行してください", pt: "Sem direitos de administrador: execute como administrador", zh: "没有管理员权限：请以管理员身份运行", es: "Sin permisos de administrador: ejecuta el instalador como administrador", de: "Kein Administrator: Starten Sie das Setup als Administrator", fr: "Vous n’êtes pas administrateur : relancez l’installeur en tant qu’administrateur", tr: "Yönetici izni yok: kurucuyu yönetici olarak aç", tw: "沒有系統管理員權限：請以系統管理員身分執行安裝程式", ko: "관리자 권한이 없습니다. 설치 프로그램을 관리자 권한으로 실행하세요.", ar: "لست مسؤولًا: شغّل المثبّت كمسؤول", uk: "Немає прав адміністратора: запустіть від імені адміністратора", pl: "Brak uprawnień administratora: uruchom instalator jako administrator") }),
                (true, t!("Замена оболочки выключена по умолчанию.", "Shell replacement is off by default.")),
            ];
            for (k, (ok, text)) in checks.iter().enumerate() {
                let y = 156.0 + k as f32 * 22.0;
                ui.text_in(if *ok { "\u{E73E}" } else { "\u{E711}" }, [X0, y, X0 + 16.0, y + 20.0], 11.0, 700, if *ok { theme::pal().accent } else { theme::pal().readable(BAD) }, DT_LEFT | DT_SINGLELINE | DT_VCENTER, icons);
                ui.text(text, [X0 + 22.0, y, X1, y + 20.0], 12.5, 400, theme::pal().dim, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
            }
            let cards = [
                (
                    t!("Отдельные приложения", "Standalone apps"),
                    if safe_steps().1 {
                        t!("Рекомендуемые приложения уже установлены.", "The recommended apps are already installed.")
                    } else {
                        t!("Без замены оболочки и панели Windows.", "Keeps the current desktop and taskbar.")
                    },
                ),
                (
                    desktop_title(),
                    if desktop_steps(true).is_empty() {
                        t!("Компоненты уже установлены.", "The components are already installed.")
                    } else {
                        t!("По выбору: панель, Пуск и Проводник ElevenRust.", "Optional replacement: ElevenRust taskbar, Start and File Explorer.")
                    },
                ),
                (
                    t!("Выбрать самому", "Choose components"),
                    t!("Откройте список установки, обновления и удаления.", "Review individual components to add, update or remove."),
                ),
            ];
            let panel = setup_preview_box();
            ui.text(t!("Компоненты", "Components", ar: "المكونات", uk: "Компоненти", pl: "Składniki"), [X0, panel[1] - 31.0, MODE_RIGHT, panel[1] - 3.0],
                14.0, 600, theme::pal().text, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
            ui.round(panel, 6.0, theme::card(), theme::pal().line);
            ui.text(t!("Что изменится", "What changes"), [panel[0] + 14.0, panel[1] + 9.0, panel[2] - 14.0, panel[1] + 38.0],
                14.0, 600, theme::pal().text, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
            let (plan, plan_hint) = match mode {
                ID_DESKTOP => (step_names(&desktop_steps(true)),
                    t!("Добавится запуск оболочки ElevenRust. Сохраните работу. Для возврата используйте отдельную команду ниже.", "ElevenRust shell startup is added. Save your work. Use the separate restore command to switch back.")),
                ID_CUSTOM => (t!("Выбор на следующем экране", "Choose on the next screen").into(),
                    t!("Установка и удаление не начнутся без подтверждения точного списка.", "Setup shows the exact list before installing or removing anything.")),
                _ => {
                    let (ids, present) = safe_steps();
                    (if present { t!("Не нужно устанавливать повторно", "Nothing to reinstall").into() } else { step_names(&ids) },
                        t!("Текущие рабочий стол, Пуск и панель не меняются. Программы по умолчанию остаются прежними.", "Keeps the current desktop, Start and taskbar. Setup does not change default apps."))
                }
            };
            ui.text(&plan, [panel[0] + 14.0, panel[1] + 45.0, panel[2] - 14.0, panel[1] + 131.0],
                13.0, 600, theme::pal().text, DT_LEFT | DT_WORDBREAK | DT_EDITCONTROL | DT_END_ELLIPSIS);
            ui.shape([panel[0] + 14.0, panel[1] + 140.0, panel[2] - 14.0, panel[1] + 140.0 + hair], 0.0, argb(theme::pal().line, 255));
            ui.text(plan_hint, [panel[0] + 14.0, panel[1] + 153.0, panel[2] - 14.0, panel[3] - 11.0],
                12.5, 400, theme::pal().dim, DT_LEFT | DT_WORDBREAK | DT_EDITCONTROL | DT_END_ELLIPSIS);
            for (k, (&id, (head, text))) in MODE_CARDS.iter().zip(&cards).enumerate() {
                let b = card_box(k);
                let sel = mode == id;
                let h = hot(id);
                ui.round(b, 3.0, if sel { lerp(theme::pal().bg, theme::pal().accent, 0.07) } else if h { theme::pal().hover } else { theme::card() }, if sel { theme::pal().accent } else { theme::pal().line });
                radio(&ui, b[0] + 24.0, b[1] + 26.0, sel);
                ui.text(head, [b[0] + 46.0, b[1] + 14.0, b[2] - 16.0, b[1] + 38.0], 15.0, 600, theme::pal().text, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
                ui.text(text, [b[0] + 46.0, b[1] + 40.0, b[2] - 16.0, b[3] - 8.0], 12.5, 400, theme::pal().dim, DT_LEFT | DT_WORDBREAK | DT_EDITCONTROL | DT_END_ELLIPSIS);
            }
            if !desktop_steps(false).is_empty() {
                button(&ui, restore_desktop_box(), t!("Восстановить рабочий стол Windows", "Restore Windows Desktop", ja: "Windows デスクトップを復元", pt: "Restaurar a área de trabalho do Windows", zh: "恢复 Windows 桌面", cs: "Obnovit plochu Windows", es: "Restaurar el escritorio de Windows", de: "Windows-Desktop wiederherstellen", fr: "Restaurer le bureau Windows", tr: "Windows Masaüstünü Geri Yükle", tw: "還原 Windows 桌面", ko: "Windows 바탕 화면 복원"), 1, hot(ID_RESTORE_DESKTOP));
            }
            note(&ui, "");
            if n_inst == 0 {
                ui.text(t!("Попробовать 15 минут без установки", "Try for 15 minutes without installing", ja: "インストールせずに 15 分間試す", pt: "Testar por 15 minutos sem instalar", zh: "免安装试用 15 分钟", es: "Probar 15 minutos sin instalar", de: "15 Minuten ohne Installation testen", fr: "Essayer pendant 15 minutes sans installer", tr: "Yüklemeden 15 dakika dene", tw: "免安裝試用 15 分鐘", ko: "설치 없이 15분 동안 사용해 보기", ar: "التجربة لمدة 15 دقيقة دون تثبيت", uk: "Спробувати 15 хвилин без встановлення", pl: "Wypróbuj przez 15 minut bez instalacji"), try_box(), 13.0, 600, if hot(ID_TRY) { theme::pal().text } else { theme::pal().accent }, DT_LEFT | DT_SINGLELINE | DT_VCENTER);
            }
            if n_inst > 0 {
                let rb = rollback_box(w);
                ui.text(t!("Удалить ElevenRust", "Remove ElevenRust", ja: "ElevenRust を削除", pt: "Remover a ElevenRust", zh: "移除 ElevenRust", es: "Quitar ElevenRust", de: "ElevenRust entfernen", fr: "Désinstaller ElevenRust", tr: "ElevenRust'u kaldır", tw: "移除 ElevenRust", ko: "ElevenRust 제거"), rb, 13.0, 400, if hot(ID_ROLLBACK) { lerp(theme::pal().readable(BAD), theme::pal().text, 0.3) } else { theme::pal().readable(BAD) }, DT_LEFT | DT_SINGLELINE | DT_VCENTER);
                if winrust_common::shortcuts::tool_exe().is_some() {
                    ui.text(t!("Горячие клавиши…", "Shortcuts…", ja: "ショートカット…", pt: "Atalhos…", zh: "快捷键设置…", tw: "快速鍵…", ar: "الاختصارات…", uk: "Гарячі клавіші…", pl: "Skróty…"), shortcuts_box(), 13.0, 600, if hot(ID_SHORTCUTS) { theme::pal().text } else { theme::pal().accent }, DT_LEFT | DT_SINGLELINE | DT_VCENTER);
                }
            }
            if updatable().next().is_some() {
                button(&ui, back_box(), t!("Обновить…", "Update…", ja: "更新…", pt: "Atualizar…", zh: "更新…", tw: "更新…", ar: "تحديث…", uk: "Оновити…", pl: "Zaktualizuj…"), 1, hot(ID_UPD_PAGE));
            }
            let label = if mode == ID_CUSTOM { t!("Далее", "Next") }
                else { t!("Проверить план", "Review plan") };
            let off = primary_disabled();
            button(&ui, primary_box(), label, if off { 3 } else { 0 }, hot(ID_MAIN));
        }
        1 => {
            let upd = UPD_ONLY.get();
            if upd {
                title(&ui, t!("Обновление", "Update", ja: "更新", pt: "Atualização", zh: "更新", tw: "更新", ar: "التحديث", uk: "Оновлення", pl: "Aktualizacja"), t!("Отмеченное обновится из этой версии установщика. Настройки сохраняются.", "The ticked components are updated from this installer. Settings are kept.", ja: "チェックしたものをこのインストーラーから更新します。設定は保持されます。", pt: "Os marcados são atualizados a partir deste instalador. As configurações são mantidas.", zh: "勾选的组件将用此安装程序更新，设置会保留。", tw: "已勾選的元件將由此安裝程式進行更新，設定將會保留。", ar: "تُحدّث المكونات المحددة من هذا المثبّت. وتبقى الإعدادات كما هي.", uk: "Позначені компоненти оновляться з цієї версії інсталятора. Параметри зберігаються.", pl: "Zaznaczone składniki zostaną zaktualizowane z tego instalatora. Ustawienia zostaną zachowane."));
            } else {
                title(&ui, t!("Выборочная установка", "Custom installation", ja: "カスタム インストール", pt: "Instalação personalizada", zh: "自定义安装", es: "Instalación personalizada", de: "Benutzerdefinierte Installation", fr: "Installation personnalisée", tr: "Özel kurulum", tw: "自訂安裝", ko: "사용자 지정 설치"), t!("Отметьте, что должно стоять. Снятая галочка у установленного компонента удалит его.", "Tick what should be installed. Unticking an installed component removes it.", ja: "インストールするものにチェックを入れてください。インストール済みのもののチェックを外すと削除されます。", pt: "Marque o que deve ficar instalado. Desmarcar um componente instalado o remove.", zh: "勾选要安装的组件。取消勾选已安装的组件会将其移除。", es: "Marca lo que se debe instalar. Desmarcar un componente instalado lo quita.", de: "Haken Sie an, was installiert werden soll. Wenn Sie den Haken bei einer installierten Komponente entfernen, wird sie entfernt.", fr: "Cochez les composants à installer. Décocher un composant installé le supprimera.", tr: "Yüklemek istediklerini işaretle. Kurulu bir bileşenin işaretini kaldırırsan o bileşen silinir.", tw: "勾選要安裝的元件。取消勾選已安裝的元件將會移除它。", ko: "설치할 구성 요소를 선택하세요. 이미 설치된 항목의 선택을 해제하면 제거됩니다."));
            }
            let (to_rm, to_add) = diff();
            let gear = gear_box();
            for (g, row, r) in lines() {
                let Some(i) = row else {
                    ui.text(group_name(g), [X0, r[1] + 6.0, X1, r[3]], 12.0, 700, theme::pal().dim, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
                    continue;
                };
                let p = &PLUGINS[i];
                let mid = (r[1] + r[3]) / 2.0;
                if hot(ID_CHECK + i) {
                    ui.shape(r, 0.0, argb(theme::pal().hover, 255));
                }
                ui.shape([r[0], r[3] - hair, r[2], r[3]], 0.0, argb(theme::pal().line, 255));
                let on = if upd { PICK[i].load(Relaxed) } else { SELECTED[i].load(Relaxed) };
                check(&ui, [X0 + 8.0, mid - 9.0, X0 + 26.0, mid + 9.0], on, !upd && locked(i));
                ui.text_in(p.glyph, [X0 + 32.0, mid - 10.0, X0 + 50.0, mid + 10.0], 14.0, 400, tile_color(p.name), DT_CENTER | DT_VCENTER | DT_SINGLELINE, icons);
                let gb = gear.filter(|&(gi, _)| gi == i).map(|(_, gb)| gb);
                let sb = shortcuts_row_box().filter(|&(si, _)| si == i).map(|(_, sb)| sb);
                ui.text(p.title.get(), [NAME_X, r[1], gb.or(sb).map_or(DESC_X - 8.0, |b| b[0] - 4.0), r[3]], 13.5, 600, theme::pal().text, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
                if let Some(gb) = gb {
                    ui.text_in("\u{E713}", gb, 14.0, 400, if hot(ID_GEAR) { theme::pal().text } else { theme::pal().dim }, DT_CENTER | DT_VCENTER | DT_SINGLELINE, icons);
                } else if let Some(sb) = sb {
                    ui.text_in("\u{E8A7}", sb, 13.0, 400, if hot(ID_SHORTCUTS) { theme::pal().text } else { theme::pal().accent }, DT_CENTER | DT_VCENTER | DT_SINGLELINE, icons);
                }
                let installed = INSTALLED[i].load(Relaxed);
                let status = if upd {
                    Some(if on { (t!("Будет обновлён", "Will be updated", ja: "更新されます", pt: "Será atualizado", zh: "将被更新", tw: "將會更新", ar: "سيُحدّث", uk: "Буде оновлено", pl: "Zostanie zaktualizowane"), theme::pal().accent) } else { (t!("Не меняется", "Left as it is", ja: "変更なし", pt: "Fica como está", zh: "保持不变", tw: "保持不變", ar: "تُرك كما هو", uk: "Не змінюється", pl: "Bez zmian"), theme::pal().dim) })
                } else if to_rm.contains(&i) {
                    Some((t!("Будет удалён", "Will be removed", ja: "削除されます", pt: "Será removido", zh: "将被移除", es: "Se quitará", de: "Wird entfernt", fr: "Sera supprimé", tr: "Kaldırılacak", tw: "將會移除", ar: "سيُزال", uk: "Буде видалено", pl: "Zostanie usunięte"), theme::pal().readable(BAD)))
                } else if to_add.contains(&i) {
                    Some((t!("Будет установлен", "Will be installed", ja: "インストールされます", pt: "Será instalado", zh: "将被安装", es: "Se instalará", de: "Wird installiert", fr: "Sera installé", tr: "Yüklenecek", tw: "將會安裝", ar: "سيُثبّت", uk: "Буде встановлено", pl: "Zostanie zainstalowane"), theme::pal().accent))
                } else if installed {
                    Some((if p.group != CLEANUP { t!("Установлен", "Installed", ja: "インストール済み", pt: "Instalado", zh: "已安装", es: "Instalado", de: "Installiert", fr: "Installé", tr: "Yüklü", tw: "已安裝", ar: "المثبتة", uk: "Установлено") } else { t!("Применён", "Applied", ja: "適用済み", pt: "Aplicado", zh: "已应用", es: "Aplicado", de: "Angewendet", fr: "Appliqué", tr: "Uygulandı", tw: "已套用", ar: "تم التطبيق", uk: "Застосовано", pl: "Zastosowano") }, theme::pal().dim))
                } else {
                    None
                };
                let mut right = r[2] - 8.0;
                if let Some((st, c)) = status {
                    let sw = ui.width(st, 12.0, 400);
                    ui.text(st, [right - sw - 2.0, r[1], right, r[3]], 12.0, 400, c, DT_RIGHT | DT_SINGLELINE | DT_VCENTER);
                    right -= sw + 14.0;
                }
                let desc = p.desc.get();
                let short = desc.split(". ").next().unwrap_or(desc).trim_end_matches('.');
                ui.text(short, [DESC_X, r[1], right, r[3]], 12.0, 400, theme::pal().dim, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
            }
            // the hovered component's full description, else the status line
            match hover.filter(|&h| h >= ID_CHECK).map(|h| h - ID_CHECK) {
                Some(i) => ui.text(PLUGINS[i].desc.get(), [X0, NOTE_Y, X1, FOOT_Y - 8.0], 12.0, 400, theme::pal().dim, DT_LEFT | DT_WORDBREAK | DT_EDITCONTROL | DT_END_ELLIPSIS),
                None => note(&ui, t!("Наведите на компонент, чтобы прочитать, что он меняет.", "Point at a component to read what it changes.", ja: "コンポーネントにポインターを合わせると、何が変わるかが表示されます。", pt: "Aponte para um componente para ler o que ele altera.", zh: "将指针移到组件上，即可查看它会更改什么。", es: "Pasa el puntero por un componente para leer qué cambia.", de: "Zeigen Sie auf eine Komponente, um zu lesen, was sie ändert.", fr: "Survolez un composant pour voir les modifications qu’il apporte.", tr: "Neyi değiştirdiğini görmek için bileşenin üzerine gel.", tw: "將游標移至元件上方，即可檢視其變更內容。", ar: "أشِر إلى مكوّن لقراءة ما يغيّره.", uk: "Наведіть на компонент, щоб прочитати, що він змінює.", pl: "Wskaż składnik, aby przeczytać, co zmienia.")),
            }
            button(&ui, back_box(), t!("Назад", "Back", ja: "戻る", pt: "Voltar", zh: "上一步", es: "Atrás", de: "Zurück", fr: "Retour", tr: "Geri", tw: "上一步", ko: "뒤로", ar: "رجوع", uk: "Назад", pl: "Wstecz"), 1, hot(ID_BACK));
            let n_pick = picked().len();
            let (label, kind) = if upd {
                if n_pick == 0 { (t!("Ничего не выбрано", "Nothing selected", ja: "未選択", pt: "Nada selecionado", zh: "未选择", tw: "未選取任何項目", ar: "لم يُحدّد شيء", uk: "Нічого не вибрано", pl: "Nic nie wybrano").to_string(), 3) } else { (tf!("Обновить ({n_pick})", "Update ({n_pick})", ja: "更新 ({n_pick})", pt: "Atualizar ({n_pick})", zh: "更新（{n_pick}）", tw: "更新（{n_pick}）", ar: "تحديث ({n_pick})", uk: "Оновити ({n_pick})", pl: "Zaktualizuj ({n_pick})"), 0) }
            } else { match (to_rm.len(), to_add.len()) {
                (0, 0) if n_inst == 0 => (t!("Ничего не выбрано", "Nothing selected", ja: "未選択", pt: "Nada selecionado", zh: "未选择", es: "No hay nada seleccionado", de: "Nichts ausgewählt", fr: "Aucun composant sélectionné", tr: "Hiçbir şey seçilmedi", tw: "未選取任何項目", ar: "لم يُحدّد شيء", uk: "Нічого не вибрано", pl: "Nic nie wybrano").to_string(), 3),
                (0, 0) => (t!("Обновить…", "Update…", ja: "更新…", pt: "Atualizar…", zh: "更新…", tw: "更新…", ar: "تحديث…", uk: "Оновити…", pl: "Zaktualizuj…").to_string(), 0), // not a dead button on an installed set (#932)
                (0, a) => (tf!("Установить ({a})", "Install ({a})", ja: "インストール ({a})", pt: "Instalar ({a})", zh: "安装（{a}）", es: "Instalar ({a})", de: "Installieren ({a})", fr: "Installer ({a})", tr: "Yükle ({a})", tw: "安裝（{a}）", ar: "تثبيت ({a})", uk: "Установити ({a})", pl: "Zainstaluj ({a})"), 0),
                (r, 0) => (tf!("Удалить ({r})", "Remove ({r})", ja: "削除 ({r})", pt: "Remover ({r})", zh: "移除（{r}）", es: "Quitar ({r})", de: "Entfernen ({r})", fr: "Supprimer ({r})", tr: "Kaldır ({r})", tw: "移除（{r}）", ar: "إزالة ({r})", uk: "Видалити ({r})", pl: "Usuń ({r})"), 2),
                (r, a) => (tf!("Применить +{a} −{r}", "Apply +{a} −{r}", ja: "適用 +{a} −{r}", pt: "Aplicar +{a} −{r}", zh: "应用 +{a} −{r}", es: "Aplicar +{a} −{r}", de: "Anwenden +{a} −{r}", fr: "Appliquer +{a} −{r}", tr: "Uygula +{a} -{r}", tw: "套用 +{a} −{r}", ar: "تطبيق +{a} −{r}", uk: "Застосувати +{a} −{r}", pl: "Zastosuj +{a} −{r}"), 0),
            }
            };
            button(&ui, primary_box(), &label, kind, hot(ID_MAIN) && kind != 3);
        }
        2 => {
            let all = REMOVING_ALL.get();
            title(
                &ui,
                if RESTORING_DESKTOP.get() { t!("Возврат рабочего стола Windows", "Restoring Windows desktop") } else if all { t!("Удаление ElevenRust", "Removing ElevenRust", ja: "ElevenRust を削除しています", pt: "Removendo a ElevenRust", zh: "正在移除 ElevenRust", es: "Quitando ElevenRust", de: "ElevenRust wird entfernt", fr: "Désinstallation de ElevenRust", tr: "ElevenRust kaldırılıyor", tw: "正在移除 ElevenRust") } else { t!("Установка ElevenRust", "Installing ElevenRust", ja: "ElevenRust をインストールしています", pt: "Instalando a ElevenRust", zh: "正在安装 ElevenRust", es: "Instalando ElevenRust", de: "ElevenRust wird installiert", fr: "Installation de ElevenRust", tr: "ElevenRust yükleniyor", tw: "正在安裝 ElevenRust") },
                t!("Не закрывайте окно до конца. Экран может мигнуть, пока меняются части Windows.", "Keep the window open until it finishes. The screen may flicker while Windows parts are swapped.", ja: "完了するまでウィンドウを閉じないでください。Windows の部品を入れ替える間、画面がちらつくことがあります。", pt: "Mantenha a janela aberta até terminar. A tela pode piscar enquanto partes do Windows são trocadas.", zh: "完成之前请不要关闭窗口。替换 Windows 部件时屏幕可能会闪烁。", es: "Deja la ventana abierta hasta que termine. La pantalla puede parpadear mientras se cambian partes de Windows.", de: "Lassen Sie das Fenster geöffnet, bis der Vorgang abgeschlossen ist. Der Bildschirm kann flackern, während Windows-Teile ausgetauscht werden.", fr: "Gardez cette fenêtre ouverte jusqu’à la fin. L’écran peut clignoter pendant le remplacement des composants Windows.", tr: "İşlem bitene kadar pencereyi açık tut. Windows bileşenleri değişirken ekran titreyebilir.", tw: "完成前請勿關閉此視窗。取代 Windows 元件時，螢幕可能會閃爍。", ar: "أبقِ النافذة مفتوحة حتى ينتهي. قد تومض الشاشة أثناء تبديل أجزاء Windows.", uk: "Не закривайте вікно до завершення. Екран може блимнути, поки замінюються компоненти Windows.", pl: "Nie zamykaj okna do zakończenia. Ekran może migotać podczas podmiany elementów Windows."),
            );
            let steps = STEPS.lock().unwrap().clone();
            let job = JOB.load(Relaxed);
            let pos = steps.iter().position(|&(i, _)| i == job);
            let total = steps.len().max(1);
            let bar = [X0, 186.0, X1, 194.0];
            ui.round(bar, 1.0, theme::pal().line, theme::pal().line);
            let (now_text, frac) = if all || pos.is_none() {
                // no steps to count: a segment sweeps along the track
                let t = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis()) % 1400) as f32 / 1400.0;
                let (a, b) = ((-0.3 + 1.3 * t).max(0.0), (1.3 * t).min(1.0));
                let bw = bar[2] - bar[0];
                ui.round([bar[0] + bw * a, bar[1], bar[0] + bw * b, bar[3]], 1.0, theme::pal().accent, theme::pal().accent);
                (if all { t!("Возвращаются стандартные части Windows…", "Bringing the stock Windows parts back…", ja: "Windows 標準の部品を戻しています…", pt: "Trazendo de volta as partes originais do Windows…", zh: "正在恢复系统自带的 Windows 部件…", es: "Devolviendo las partes originales de Windows…", de: "Die Standardteile von Windows werden wiederhergestellt …", fr: "Restauration des composants Windows d’origine…", tr: "Windows'un kendi bileşenleri geri getiriliyor…", tw: "正在還原 Windows 原廠元件…", ar: "جارٍ إعادة أجزاء Windows الأصلية…", uk: "Повертаються стандартні компоненти Windows…", pl: "Przywracanie oryginalnych elementów Windows…").to_string() } else { t!("Подготовка и точка восстановления…", "Preparing and making a restore point…", ja: "準備と復元ポイントの作成中…", pt: "Preparando e criando um ponto de restauração…", zh: "正在准备并创建还原点…", es: "Preparando y creando un punto de restauración…", de: "Vorbereitung und Erstellen eines Wiederherstellungspunkts …", fr: "Préparation et création d’un point de restauration…", tr: "Hazırlanıyor ve geri yükleme noktası oluşturuluyor…", tw: "正在準備並建立還原點…", ar: "جارٍ التحضير وإنشاء نقطة استعادة…", uk: "Підготовка й створення точки відновлення…", pl: "Przygotowywanie i tworzenie punktu przywracania…").to_string() }, None)
            } else {
                let q = pos.unwrap_or(0);
                let f = (q as f32 + 0.5) / total as f32;
                ui.round([bar[0], bar[1], bar[0] + (bar[2] - bar[0]) * f, bar[3]], 1.0, theme::pal().accent, theme::pal().accent);
                let (i, install) = steps[q];
                let verb = if install { t!("Устанавливается", "Installing", ja: "インストール中", pt: "Instalando", zh: "正在安装", es: "Instalando", de: "Wird installiert", fr: "Installation en cours", tr: "Yükleniyor", tw: "正在安裝", ar: "جارٍ التثبيت", uk: "Встановлюється", pl: "Instalowanie") } else { t!("Удаляется", "Removing", ja: "削除中", pt: "Removendo", zh: "正在移除", es: "Quitando", de: "Wird entfernt", fr: "Suppression", tr: "Kaldırılıyor", tw: "正在移除", ar: "جارٍ الإزالة", uk: "Видаляється", pl: "Usuwanie") };
                (format!("{verb}: {}  ({} / {total})", PLUGINS[i].title.get(), q + 1), Some(f))
            };
            ui.text(&now_text, [X0, 160.0, X1 - 60.0, 182.0], 13.0, 400, theme::pal().text, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
            if let Some(f) = frac {
                ui.text(&format!("{}%", (f * 100.0) as u32), [X1 - 60.0, 160.0, X1, 182.0], 13.0, 600, theme::pal().accent, DT_RIGHT | DT_SINGLELINE | DT_VCENTER);
            }
            for (k, &(i, install)) in steps.iter().enumerate() {
                let y = 216.0 + k as f32 * 30.0;
                let (glyph, gc, word) = match pos {
                    Some(q) if k < q => ("\u{E73E}", theme::pal().accent, if install { t!("Готово", "Done", ja: "完了", pt: "Pronto", zh: "完成", es: "Listo", de: "Fertig", fr: "Terminé", tr: "Tamamlandı", tw: "完成", ar: "تم", uk: "Готово", pl: "Gotowe") } else { t!("Удалён", "Removed", ja: "削除済み", pt: "Removido", zh: "已移除", es: "Quitado", de: "Entfernt", fr: "Supprimé", tr: "Kaldırıldı", tw: "已移除", ar: "أُزيل", uk: "Видалено", pl: "Usunięto") }),
                    Some(q) if k == q => ("\u{E768}", theme::pal().accent, if install { t!("Установка…", "Installing…", ja: "インストール中…", pt: "Instalando…", zh: "正在安装…", es: "Instalando…", de: "Installation läuft …", fr: "Installation…", tr: "Yükleniyor…", tw: "正在安裝…", ar: "جارٍ التثبيت…", pl: "Instalowanie…") } else { t!("Удаление…", "Removing…", ja: "削除中…", pt: "Removendo…", zh: "正在移除…", es: "Quitando…", de: "Wird entfernt …", fr: "Suppression…", tr: "Kaldırılıyor…", tw: "正在移除…", ar: "جارٍ الإزالة…", uk: "Видалення…", pl: "Usuwanie…") }),
                    _ => ("\u{E915}", theme::pal().dim, t!("В очереди", "Queued", ja: "待機中", pt: "Na fila", zh: "已排队", es: "En cola", de: "In der Warteschlange", fr: "En attente", tr: "Sırada", tw: "已排入佇列", ar: "في الانتظار", uk: "У черзі", pl: "W kolejce")),
                };
                ui.text_in(glyph, [X0, y, X0 + 18.0, y + 24.0], 11.0, 700, gc, DT_LEFT | DT_SINGLELINE | DT_VCENTER, icons);
                ui.text(PLUGINS[i].title.get(), [X0 + 26.0, y, X0 + 260.0, y + 24.0], 13.0, 400, theme::pal().text, DT_LEFT | DT_SINGLELINE | DT_VCENTER);
                ui.text(word, [X0 + 260.0, y, X1, y + 24.0], 12.5, 400, theme::pal().dim, DT_RIGHT | DT_SINGLELINE | DT_VCENTER);
            }
            let _ = n;
        }
        _ => {
            let (msg, ok) = MSG.lock().unwrap().clone();
            let all = REMOVING_ALL.get();
            let restore = RESTORING_DESKTOP.get();
            let results = RESULTS.lock().unwrap().clone();
            let c = [X0, 92.0, X0 + 44.0, 136.0];
            let col = if ok { theme::pal().accent } else { theme::pal().readable(BAD) };
            ui.round(c, 22.0, col, col);
            ui.text_in(if ok { "\u{E73E}" } else { "\u{E711}" }, c, 18.0, 700, theme::ink_on(col), DT_CENTER | DT_VCENTER | DT_SINGLELINE, icons);
            let head = if restore {
                if ok { t!("Шаги возврата выполнены", "Restore steps finished") }
                else { t!("Возврат не подтверждён", "Restore not confirmed") }
            } else { match (ok, all) {
                (true, true) => t!("ElevenRust удалён", "ElevenRust has been removed", ja: "ElevenRust を削除しました", pt: "A ElevenRust foi removida", zh: "ElevenRust 已移除", es: "ElevenRust se ha quitado", de: "ElevenRust wurde entfernt", fr: "ElevenRust a été désinstallé", tr: "ElevenRust kaldırıldı", tw: "ElevenRust 已移除"),
                (true, false) => t!("Установка ElevenRust завершена", "ElevenRust setup has finished", ja: "ElevenRust のセットアップが完了しました", pt: "A instalação da ElevenRust terminou", zh: "ElevenRust 安装已完成", es: "La instalación de ElevenRust ha terminado", de: "Das ElevenRust-Setup ist abgeschlossen", fr: "L’installation de ElevenRust est terminée", tr: "ElevenRust kurulumu tamamlandı", tw: "ElevenRust 安裝已完成"),
                (false, _) => t!("Готово, но не всё получилось", "Finished, but not everything worked", ja: "完了しましたが、一部失敗しました", pt: "Concluído, mas nem tudo funcionou", zh: "已完成，但有部分失败", es: "Terminó, pero no todo funcionó", de: "Abgeschlossen, aber nicht alles hat funktioniert", fr: "Terminé, mais certaines opérations ont échoué", tr: "Bitti ama bazı şeyler yolunda gitmedi", tw: "已完成，但部分項目發生問題", ar: "انتهى، لكن لم ينجح كل شيء", uk: "Завершено, але не все вдалося", pl: "Zakończono, ale nie wszystko się udało"),
            }};
            ui.text(head, [c[2] + 16.0, 92.0, X1, 118.0], 21.0, 600, theme::pal().text, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
            let sub = if restore && ok {
                t!("Проверьте «Пуск», панель и Проводник Windows, затем войдите снова.", "Check Windows Start, the taskbar and Explorer, then sign in again.")
            } else if restore {
                t!("Сохраните сообщения и резервные данные. Подробности ниже.", "Keep the messages and recovery files. See details below.")
            } else if !ok {
                t!("Проверьте ошибки в списке ниже.", "Review the errors in the list below.")
            } else if all {
                t!("Проверьте нужные стандартные компоненты Windows.", "Check the Windows components you use.")
            } else {
                t!("Подробности по компонентам см. ниже.", "See the per-component status below.")
            };
            ui.text(sub, [c[2] + 16.0, 118.0, X1, 138.0], 12.5, 400, theme::pal().dim, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
            if !results.is_empty() {
                ui.text(t!("Компонент", "Component", ja: "コンポーネント", pt: "Componente", zh: "组件", es: "Componente", de: "Komponente", fr: "Composant", tr: "Bileşen", tw: "元件"), [X0, 166.0, X0 + 260.0, 188.0], 12.0, 700, theme::pal().dim, DT_LEFT | DT_SINGLELINE | DT_VCENTER);
                ui.text(t!("Состояние", "Status", ja: "状態", pt: "Status", zh: "状态", es: "Estado", fr: "État", tr: "Durum", tw: "狀態", ar: "الحالة", uk: "Стан", pl: "Stan"), [X0 + 260.0, 166.0, X1, 188.0], 12.0, 700, theme::pal().dim, DT_RIGHT | DT_SINGLELINE | DT_VCENTER);
                ui.shape([X0, 190.0, X1, 190.0 + hair], 0.0, argb(theme::pal().line, 255));
            }
            for (k, (i, install, err)) in results.iter().enumerate() {
                let y = 196.0 + k as f32 * 28.0;
                if y + 26.0 > NOTE_Y {
                    break;
                }
                ui.text(PLUGINS[*i].title.get(), [X0, y, X0 + 260.0, y + 26.0], 13.0, 400, theme::pal().text, DT_LEFT | DT_SINGLELINE | DT_VCENTER);
                let (word, c) = match err {
                    Some(_) => (t!("Ошибка", "Failed", ja: "失敗", pt: "Falhou", zh: "失败", es: "Falló", de: "Fehlgeschlagen", fr: "Échec", tr: "Başarısız", tw: "失敗", ar: "فشل", uk: "Помилка"), theme::pal().readable(BAD)),
                    None if *install => (t!("Установлен", "Installed", ja: "インストール済み", pt: "Instalado", zh: "已安装", es: "Instalado", de: "Installiert", fr: "Installé", tr: "Yüklü", tw: "已安裝", ar: "المثبتة", uk: "Установлено"), theme::pal().accent),
                    None => (t!("Удалён", "Removed", ja: "削除済み", pt: "Removido", zh: "已移除", es: "Quitado", de: "Entfernt", fr: "Supprimé", tr: "Kaldırıldı", tw: "已移除", ar: "أُزيل", uk: "Видалено", pl: "Usunięto"), theme::pal().dim),
                };
                ui.text(word, [X0 + 260.0, y, X1, y + 26.0], 13.0, 600, c, DT_RIGHT | DT_SINGLELINE | DT_VCENTER);
            }
            ui.text(&msg, [X0, NOTE_Y, X1, FOOT_Y - 8.0], 12.0, 400, if ok { theme::pal().dim } else { theme::pal().readable(BAD) }, DT_LEFT | DT_WORDBREAK | DT_EDITCONTROL | DT_END_ELLIPSIS);
            if show_default_link() {
                ui.text(t!("Сделать Блокнот ElevenRust программой по умолчанию…", "Make ElevenRust Notepad the default app…", ja: "ElevenRust メモ帳を既定のアプリにする…", pt: "Definir o Bloco de Notas ElevenRust como padrão…", zh: "将 ElevenRust 记事本设为默认应用…", es: "Hacer de ElevenRust Bloc de notas la app predeterminada…", de: "ElevenRust Editor als Standard-App festlegen…", fr: "Faire de ElevenRust Bloc-notes l’app par défaut…", tr: "ElevenRust Not Defteri'ni varsayılan uygulama yap…", tw: "將 ElevenRust 記事本設為預設應用程式…"), default_apps_box(), 13.0, 600, if hot(ID_DEFAULT_APPS) { theme::pal().text } else { theme::pal().accent }, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
            }
            button(&ui, back_box(), t!("К параметрам", "Options", ja: "オプション", pt: "Opções", zh: "选项", es: "Opciones", de: "Zu den Optionen", tr: "Seçenekler", tw: "選項", ar: "الخيارات", uk: "До параметрів", pl: "Opcje"), 1, hot(ID_BACK));
            button(&ui, primary_box(), t!("Закрыть", "Close", ja: "閉じる", pt: "Fechar", zh: "关闭", es: "Cerrar", de: "Schließen", fr: "Fermer", tr: "Kapat", tw: "關閉", ar: "إغلاق", uk: "Закрити", pl: "Zamknij"), 0, hot(ID_MAIN));
        }
    }

    // confirmation dialog over the dimmed window
    let dialog = DIALOG.with_borrow(|d| d.as_ref().map(|d| (d.title.clone(), d.text.clone(), d.ok.clone(), d.danger)));
    if let Some((title, text, ok_label, danger)) = dialog {
        ui.shape([0.0, 0.0, w, WIN_H + 1.0], 0.0, argb(0, 160));
        let (d, cancel, okb) = dialog_boxes(w);
        ui.round(d, 4.0, theme::card(), theme::pal().line);
        ui.shape([d[0], d[1], d[2], d[1] + 3.0], 0.0, argb(if danger { theme::pal().readable(BAD) } else { theme::pal().accent }, 255));
        ui.text(&title, [d[0] + 24.0, d[1] + 22.0, d[2] - 24.0, d[1] + 50.0], 16.0, 600, theme::pal().text, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        let [l, t, rt, b] = [d[0] + 24.0, d[1] + 60.0, d[2] - 24.0, cancel[1] - 36.0];
        let height = ui.wrapped_height(&text, rt - l);
        let limit = (height - (b - t)).max(0.0);
        let offset = DIALOG_SCROLL.get().clamp(0.0, limit);
        DIALOG_SCROLL.set(offset);
        DIALOG_SCROLL_MAX.set(limit);
        if offset >= limit { DIALOG_REVIEWED.set(true); }
        let clip = SaveDC(ui.dc);
        IntersectClipRect(ui.dc, ui.px(l), ui.px(t), ui.px(rt), ui.px(b));
        ui.text(&text, [l, t - offset, rt, t - offset + height], 12.5, 400, theme::pal().dim, DT_LEFT | DT_WORDBREAK | DT_EDITCONTROL);
        RestoreDC(ui.dc, clip);
        if limit > 0.0 {
            let rail = [rt + 7.0, t, rt + 10.0, b];
            let thumb_h = ((b - t) * (b - t) / height).max(16.0);
            let thumb_t = t + (b - t - thumb_h).max(0.0) * offset / limit;
            ui.shape(rail, 0.0, argb(theme::pal().line, 255));
            ui.shape([rail[0], thumb_t, rail[2], thumb_t + thumb_h], 0.0, argb(theme::pal().dim, 255));
            let cue = if can_confirm_dialog() { t!("Прокрутка: ↑ ↓ · Page Up / Down", "Scroll: ↑ ↓ · Page Up / Down") }
                else { t!("До конца плана: Page Down или колесо мыши", "Review to the end: Page Down or mouse wheel") };
            ui.text(cue, [l, b + 4.0, rt, cancel[1] - 5.0], 11.0, 400, theme::pal().dim, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
        }
        button(&ui, cancel, t!("Отмена", "Cancel", ja: "キャンセル", pt: "Cancelar", zh: "取消", es: "Cancelar", de: "Abbrechen", fr: "Annuler", tr: "İptal", tw: "取消", uk: "Скасувати", pl: "Anuluj"), 1, hot(ID_CANCEL));
        let confirm_ready = can_confirm_dialog();
        button(&ui, okb, &ok_label, if !confirm_ready { 3 } else if danger { 2 } else { 0 }, confirm_ready && hot(ID_OK));
        let [l, t, rt, b] = if DIALOG_FOCUS.get() == ID_OK { okb } else { cancel };
        let color = argb(theme::pal().accent, 255);
        for edge in [[l - 2.0, t - 2.0, rt + 2.0, t], [l - 2.0, b, rt + 2.0, b + 2.0],
            [l - 2.0, t, l, b], [rt, t, rt + 2.0, b]] {
            ui.shape(edge, 0.0, color);
        }
    }

    // settings panel of a plugin (topbar: the OneDrive icon)
    if let Some(i) = SETTINGS.get() {
        ui.shape([0.0, 0.0, w, WIN_H + 1.0], 0.0, argb(0, 160));
        let (d, _, closeb) = settings_boxes(w);
        ui.round(d, 4.0, theme::card(), theme::pal().line);
        ui.shape([d[0], d[1], d[2], d[1] + 3.0], 0.0, argb(theme::pal().accent, 255));
        ui.text(&tf!("Настройки: {}", "{} settings", ja: "{} の設定", pt: "Configurações de {}", zh: "{} 设置", es: "Configuración de {}", de: "{}-Einstellungen", fr: "Paramètres de {}", tr: "{} ayarları", tw: "{} 設定", ar: "إعدادات {}", uk: "Налаштування: {}", pl: "{} – ustawienia", PLUGINS[i].title.get()), [d[0] + 24.0, d[1] + 22.0, d[2] - 24.0, d[1] + 50.0], 16.0, 600, theme::pal().text, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        let group = [d[0] + 24.0, d[1] + 72.0, d[2] - 24.0, d[1] + 72.0 + 64.0];
        let inner = theme::input();
        ui.round(group, 3.0, inner, inner);
        let (sw, t) = (switch_box(w), group[1]);
        ui.text(t!("Скрыть значок OneDrive", "Hide the OneDrive icon", ja: "OneDrive アイコンを隠す", pt: "Ocultar o ícone do OneDrive", zh: "隐藏 OneDrive 图标", es: "Ocultar el ícono de OneDrive", de: "OneDrive-Symbol ausblenden", fr: "Masquer l’icône OneDrive", tr: "OneDrive simgesini gizle", tw: "隱藏 OneDrive 圖示", ar: "إخفاء أيقونة OneDrive", uk: "Приховати значок OneDrive", pl: "Ukryj ikonę OneDrive"), [group[0] + 16.0, t + 12.0, sw[0] - 12.0, t + 32.0], 14.0, 500, theme::pal().text, DT_LEFT | DT_SINGLELINE | DT_VCENTER);
        ui.text(t!("Синхронизация продолжает работать", "Sync keeps working", ja: "同期は引き続き動作します", pt: "A sincronização continua funcionando", zh: "同步功能仍可正常使用", es: "La sincronización sigue funcionando", de: "Die Synchronisierung läuft weiter", fr: "La synchronisation continue de fonctionner", tr: "Eşitleme çalışmaya devam eder", tw: "同步處理功能仍可正常運作", ar: "تستمر المزامنة في العمل", uk: "Синхронізація продовжує працювати", pl: "Synchronizacja nadal działa"), [group[0] + 16.0, t + 32.0, sw[0] - 12.0, t + 52.0], 12.0, 400, theme::pal().dim, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
        switch(&ui, sw, od_hidden(), false);
        button(&ui, closeb, t!("Готово", "Done", ja: "完了", pt: "Concluído", zh: "完成", es: "Listo", de: "Fertig", fr: "Terminé", tr: "Tamamlandı", tw: "完成", ar: "تم", uk: "Готово", pl: "Gotowe"), 0, hot(ID_CANCEL));
    }

    GdipDeleteGraphics(g);
    BitBlt(hdc, 0, 0, cw, ch, mem, 0, 0, SRCCOPY);
    SelectObject(mem, ob);
    DeleteObject(bmp);
    DeleteDC(mem);
    EndPaint(hwnd, &ps);
}

// ---------- window ----------

/// What a confirmed dialog runs.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PlanSource { Recommended, DesktopInstall, DesktopRestore, Custom, Update }

pub(crate) enum Act {
    Plan(PlanSource, Vec<(usize, bool)>),
    Rollback,
    Dismiss,
}
pub(crate) struct Dialog {
    title: String,
    text: String,
    ok: String,
    danger: bool,
    act: Act,
}
thread_local! {
    pub(crate) static DIALOG: std::cell::RefCell<Option<Dialog>> = const { std::cell::RefCell::new(None) };
    static DIALOG_FOCUS: Cell<usize> = const { Cell::new(ID_CANCEL) };
    static DIALOG_SCROLL: Cell<f32> = const { Cell::new(0.0) };
    static DIALOG_SCROLL_MAX: Cell<f32> = const { Cell::new(0.0) };
    static DIALOG_REVIEWED: Cell<bool> = const { Cell::new(false) };
}

fn dismiss_dialog() -> bool {
    DIALOG.with_borrow(|d| d.as_ref().is_some_and(|d| matches!(d.act, Act::Dismiss)))
}

fn can_confirm_dialog() -> bool {
    dismiss_dialog() || (!mutations_locked() && DIALOG_REVIEWED.get())
}

fn scroll_dialog(hwnd: HWND, amount: f32) {
    DIALOG_SCROLL.set((DIALOG_SCROLL.get() + amount).clamp(0.0, DIALOG_SCROLL_MAX.get()));
    unsafe { InvalidateRect(hwnd, null(), 0) };
}

/// Clickable thing under the cursor (ID_*). While a panel is up only its buttons count; while a job runs nothing does.
pub(crate) unsafe fn hit(hwnd: HWND, lp: isize) -> Option<usize> {
    let (x, y) = ((lp & 0xFFFF) as i16 as f32, ((lp >> 16) & 0xFFFF) as i16 as f32);
    let mut rc: RECT = zeroed();
    let s = scale();
    GetClientRect(hwnd, &mut rc);
    let w = rc.right as f32 / s;
    let inside = |b: Box4| x >= b[0] * s && x <= b[2] * s && y >= b[1] * s && y <= b[3] * s;
    if SETTINGS.get().is_some() {
        let (_, _, closeb) = settings_boxes(w);
        return if inside(switch_box(w)) && !mutations_locked() { Some(ID_SWITCH) } else if inside(closeb) { Some(ID_CANCEL) } else { None };
    }
    if DIALOG.with_borrow(|d| d.is_some()) {
        let (_, cancel, ok) = dialog_boxes(w);
        return if inside(ok) && can_confirm_dialog() { Some(ID_OK) } else if inside(cancel) { Some(ID_CANCEL) } else { None };
    }
    if BUSY.load(Relaxed) || HANDOFF_BUSY.load(Relaxed) { return None; }
    if !DOWNLOAD_BUSY.load(Relaxed) && inside(open_release_box(w)) && RELEASE_READY.with_borrow(|r| r.is_some()) {
        return Some(ID_OPEN_RELEASE);
    }
    if !DOWNLOAD_BUSY.load(Relaxed) && inside(update_box(w)) { return Some(ID_UPDATE); }
    if SETUP_STALE.get() { return None; }
    if inside(lang_box(w)) { return Some(ID_LANG); }
    let n_inst = rows().any(|i| INSTALLED[i].load(Relaxed));
    match PAGE.get() {
        0 => {
            for (k, &id) in MODE_CARDS.iter().enumerate() {
                if inside(card_box(k)) {
                    return Some(id);
                }
            }
            if inside(restore_desktop_box()) && !desktop_steps(false).is_empty() {
                return Some(ID_RESTORE_DESKTOP);
            }
            if n_inst && inside(rollback_box(w)) {
                return Some(ID_ROLLBACK);
            }
            if n_inst && winrust_common::shortcuts::tool_exe().is_some() && inside(shortcuts_box()) {
                return Some(ID_SHORTCUTS);
            }
            if !n_inst && inside(try_box()) {
                return Some(ID_TRY);
            }
            if updatable().next().is_some() && inside(back_box()) {
                return Some(ID_UPD_PAGE);
            }
            (inside(primary_box()) && !primary_disabled()).then_some(ID_MAIN)
        }
        1 => {
            if gear_box().is_some_and(|(_, b)| inside(b)) {
                return Some(ID_GEAR);
            }
            if shortcuts_row_box().is_some_and(|(_, b)| inside(b)) {
                return Some(ID_SHORTCUTS);
            }
            if let Some(i) = lines().into_iter().find_map(|(_, i, r)| i.filter(|_| inside(r))) {
                return Some(ID_CHECK + i);
            }
            if inside(back_box()) {
                return Some(ID_BACK);
            }
            let off = if UPD_ONLY.get() { picked().is_empty() } else { diff() == (vec![], vec![]) && updatable().next().is_none() };
            (inside(primary_box()) && !off).then_some(ID_MAIN)
        }
        3 => {
            if show_default_link() && inside(default_apps_box()) {
                return Some(ID_DEFAULT_APPS);
            }
            if inside(back_box()) {
                return Some(ID_BACK);
            }
            inside(primary_box()).then_some(ID_MAIN)
        }
        _ => None,
    }
}

/// Runs `job` off the UI thread; its Ok/Err text becomes the status line and the done page follows. `which` = plugin
/// index, n = rollback.
pub(crate) fn start(hwnd: HWND, which: usize, job: impl FnOnce() -> Result<String, String> + Send + 'static) {
    if mutations_locked() || unsafe { check_setup_stale(hwnd) } { return; }
    JOB.store(which, Relaxed);
    BUSY.store(true, Relaxed);
    REMOVING_ALL.set(which == PLUGINS.len());
    RESTORING_DESKTOP.set(false);
    RESULTS.lock().unwrap().clear();
    SHOW_DEFAULT.set(None);
    MSG.lock().unwrap().0.clear();
    HOVER.set(None);
    PAGE.set(2);
    unsafe {
        SetTimer(hwnd, 1, 40, None); // the progress page animates while it waits
        InvalidateRect(hwnd, null(), 0);
    }
    let h = hwnd as isize;
    thread::spawn(move || {
        *MSG.lock().unwrap() = match job() {
            Ok(m) => (m, true),
            Err(e) => (tf!("Ошибка: {e}", "Error: {e}", ja: "エラー: {e}", pt: "Erro: {e}", zh: "错误：{e}", de: "Fehler: {e}", fr: "Erreur : {e}", tr: "Hata: {e}", tw: "錯誤：{e}", ar: "خطأ: {e}", uk: "Помилка: {e}", pl: "Błąd: {e}"), false),
        };
        refresh();
        BUSY.store(false, Relaxed);
        unsafe { PostMessageW(h as HWND, WM_DONE, 0, 0) };
    });
}

/// The job ended (WM_DONE): the done page.
pub(crate) unsafe fn finished(hwnd: HWND) {
    KillTimer(hwnd, 1);
    PAGE.set(3);
    InvalidateRect(hwnd, null(), 0);
}

fn observed_plan(source: PlanSource) -> Vec<(usize, bool)> {
    match source {
        PlanSource::Recommended => {
            let (list, all_present) = safe_steps();
            if all_present { vec![] } else { list.into_iter().map(|i| (i, true)).collect() }
        }
        PlanSource::DesktopInstall => desktop_steps(true).into_iter().map(|i| (i, true)).collect(),
        PlanSource::DesktopRestore => desktop_steps(false).into_iter().map(|i| (i, false)).collect(),
        PlanSource::Update => picked().into_iter().map(|i| (i, true)).collect(),
        PlanSource::Custom => {
            let (rm, add) = diff();
            rm.into_iter().map(|i| (i, false)).chain(add.into_iter().map(|i| (i, true))).collect()
        }
    }
}

fn step_names(list: &[usize]) -> String {
    if list.is_empty() { t!("Нет изменений", "No changes").into() }
    else { list.iter().map(|&i| format!("• {}", PLUGINS[i].title.get())).collect::<Vec<_>>().join("\n") }
}

fn plan_notice(hwnd: HWND, text: String) {
    unsafe { ask(hwnd, Dialog {
        title: t!("Операция не запущена", "Nothing was started").into(),
        text,
        ok: t!("Закрыть", "Close", ar: "إغلاق", uk: "Закрити", pl: "Zamknij").into(),
        danger: false,
        act: Act::Dismiss,
    }) }
}

fn shell_step(steps: &[(usize, bool)]) -> bool {
    steps.iter().any(|&(i, _)| matches!(PLUGINS[i].name, "topbar" | RUST_EXPLORER))
}

unsafe fn confirm_preset(hwnd: HWND, source: PlanSource) {
    refresh(); // read the actual installed components just before making a plan
    let steps = observed_plan(source);
    if steps.is_empty() {
        return plan_notice(hwnd, t!("Установщик не нашёл изменений для этого действия.", "Setup found no changes for this action.").into());
    }
    if shell_step(&steps) && let Err(error) = same_desktop_user() {
        return plan_notice(hwnd, error);
    }
    let ids: Vec<_> = steps.iter().map(|&(i, _)| i).collect();
    let (title, intro, info, ok) = match source {
        PlanSource::Recommended => (
            t!("План установки", "Installation plan"),
            t!("Будут установлены:", "To install:"),
            t!("Текущая оболочка и программы по умолчанию не меняются.", "Keeps the current shell and default apps."),
            t!("Установить", "Install", ar: "تثبيت", pl: "Zainstaluj"),
        ),
        PlanSource::DesktopInstall => (
            desktop_title(),
            t!("Будут установлены:", "To install:"),
            t!("Это замена оболочки и её автозапуска. Сохраните работу. Проводник и панель Windows могут ненадолго исчезнуть. Для возврата снова откройте этот установщик.", "This replaces the shell and its startup. Save your work. Explorer and the taskbar may briefly disappear. Reopen this installer to switch back."),
            t!("Заменить оболочку", "Replace shell"),
        ),
        PlanSource::DesktopRestore => (
            t!("Восстановить рабочий стол Windows", "Restore Windows Desktop"),
            t!("Будут сняты в этом порядке:", "To remove, in this order:"),
            t!("Отдельные приложения не удаляются. Резервное состояние проверяется при выполнении. Если возврат не подтверждён, сохраните резервные данные. После выполнения проверьте Пуск, панель и Проводник.", "Standalone apps stay installed. Recovery data is checked during the operation. If restore is not confirmed, keep the recovery files. Afterward, check Start, the taskbar and Explorer."),
            t!("Начать возврат", "Start restore"),
        ),
        _ => return,
    };
    let info = if source == PlanSource::DesktopInstall {
        format!("{}\n\n{info}", desktop_description())
    } else {
        info.into()
    };
    unsafe { ask(hwnd, Dialog {
        title: title.into(),
        text: format!("{intro}\n{}\n\n{info}", step_names(&ids)),
        ok: ok.into(),
        danger: shell_step(&steps),
        act: Act::Plan(source, steps),
    }) }
}

fn apply_steps(h: isize, steps: Vec<(usize, bool)>, update: bool) -> Result<String, String> {
    *STEPS.lock().unwrap() = steps.clone();
    let (mut added, mut removed, mut failed, mut warned) = (Vec::new(), Vec::new(), Vec::new(), false);
    run_steps(steps.into_iter().map(|(i, install)| (i, PLUGINS[i].name, install)), |i, install| {
        JOB.store(i, Relaxed);
        unsafe { InvalidateRect(h as HWND, null(), 0) };
        let r = if install && update { update_installed_plugin(i) } else if install { install_plugin(i) } else { uninstall_plugin(i) };
        let success = r.is_ok();
        match r {
            Ok(_) => {
                warned |= !WARN.lock().unwrap().is_empty(); // each step clears the list first
                if install { added.push(PLUGINS[i].title.get()) } else { removed.push(PLUGINS[i].title.get()) }
                RESULTS.lock().unwrap().push((i, install, None));
            }
            Err(e) => {
                failed.push(format!("{}: {e}", PLUGINS[i].title.get()));
                RESULTS.lock().unwrap().push((i, install, Some(e)));
            }
        }
        refresh();
        success
    });
    STEPS.lock().unwrap().clear();
    let mut done = vec![];
    if !added.is_empty() {
        done.push(format!("{} {}", if update { t!("Обновлено:", "Updated:", ja: "更新:", pt: "Atualizados:", zh: "已更新：", es: "Actualizado:", de: "Aktualisiert:", fr: "Mis à jour :", tr: "Güncellendi:", tw: "已更新：", ar: "المحدّثة:", uk: "Оновлено:", pl: "Zaktualizowano:") } else { t!("Установлено:", "Installed:", ja: "インストール:", pt: "Instalados:", zh: "已安装：", es: "Instalado:", de: "Installiert:", fr: "Installé :", tr: "Yüklendi:", tw: "已安裝：", ar: "المثبّتة:", uk: "Установлено:", pl: "Zainstalowano:") }, added.join(", ")));
    }
    if !removed.is_empty() {
        done.push(format!("{} {}", t!("Удалено:", "Removed:", ja: "削除:", pt: "Removidos:", zh: "已移除：", es: "Quitado:", de: "Entfernt:", fr: "Supprimé :", tr: "Kaldırıldı:", tw: "已移除：", ar: "المزالة:", uk: "Видалено:", pl: "Usunięto:"), removed.join(", ")));
    }
    let done = done.join(". ");
    if !failed.is_empty() {
        return Err(format!("{}.{}", failed.join("; "), if done.is_empty() { String::new() } else { format!(" {done}.") }));
    }
    let note = if warned { t!(" Есть предупреждения (см. %ProgramData%\\plugin-launcher\\install.log).", " There are warnings (see %ProgramData%\\plugin-launcher\\install.log).", ja: " 警告があります (%ProgramData%\\plugin-launcher\\install.log を参照)。", pt: " Há avisos (veja %ProgramData%\\plugin-launcher\\install.log).", zh: " 有警告（见 %ProgramData%\\plugin-launcher\\install.log）。", es: " Hay advertencias (consulta %ProgramData%\\plugin-launcher\\install.log).", de: " Es gibt Warnungen (siehe %ProgramData%\\plugin-launcher\\install.log).", fr: " Il y a des avertissements (voir %ProgramData%\\plugin-launcher\\install.log).", tr: " Uyarılar var (bkz. %ProgramData%\\plugin-launcher\\install.log).", tw: " 發生警告（請參閱 %ProgramData%\\plugin-launcher\\install.log）。", ar: " توجد تحذيرات (راجع %ProgramData%\\plugin-launcher\\install.log).", uk: " Є попередження (див. %ProgramData%\\plugin-launcher\\install.log).", pl: " Są ostrzeżenia (zobacz %ProgramData%\\plugin-launcher\\install.log).") } else { "" };
    Ok(format!("{done}.{note}"))
}

/// A purge that has run stays on: unticking it would only delete purge.exe, the apps do not come back.
fn locked(i: usize) -> bool {
    PLUGINS[i].name == "purge" && INSTALLED[i].load(Relaxed)
}

pub(crate) unsafe fn ask(hwnd: HWND, d: Dialog) {
    DIALOG_FOCUS.set(ID_CANCEL);
    DIALOG_SCROLL.set(0.0);
    DIALOG_SCROLL_MAX.set(0.0);
    DIALOG_REVIEWED.set(false);
    DIALOG.set(Some(d));
    HOVER.set(None);
    InvalidateRect(hwnd, null(), 0);
}

pub(crate) unsafe fn close_dialog(hwnd: HWND, run: bool) {
    if run && (!can_confirm_dialog() || (!dismiss_dialog() && check_setup_stale(hwnd))) { return; }
    let Some(d) = DIALOG.take() else { return };
    HOVER.set(None);
    InvalidateRect(hwnd, null(), 0);
    if !run || BUSY.load(Relaxed) {
        return;
    }
    match d.act {
        Act::Dismiss => {}
        Act::Rollback => start(hwnd, PLUGINS.len(), rollback),
        Act::Plan(source, steps) => {
            refresh(); // do not accept a stale plan after an external installation or recovery attempt
            if !confirmed_steps_match(&steps, &observed_plan(source)) {
                return plan_notice(hwnd, t!("Список изменений изменился. Откройте план снова и проверьте его.", "The list of changes has changed. Review the plan again.").into());
            }
            if shell_step(&steps) && let Err(error) = same_desktop_user() {
                return plan_notice(hwnd, error);
            }
            let h = hwnd as isize;
            start(hwnd, STARTING, move || apply_steps(h, steps, source == PlanSource::Update));
            RESTORING_DESKTOP.set(source == PlanSource::DesktopRestore);
        }
    }
}

pub(crate) unsafe fn click(hwnd: HWND, id: usize) {
    if HANDOFF_BUSY.load(Relaxed) { return; }
    if SETUP_STALE.get() && !matches!(id, ID_CANCEL | ID_OK | ID_UPDATE | ID_OPEN_RELEASE) { return; }
    if SETTINGS.get().is_some() {
        if id == ID_SWITCH {
            if mutations_locked() || check_setup_stale(hwnd) { return; }
            if let Err(e) = set_od_hidden(!od_hidden()) {
                *MSG.lock().unwrap() = (tf!("Ошибка: {e}", "Error: {e}", ja: "エラー: {e}", pt: "Erro: {e}", zh: "错误：{e}", de: "Fehler: {e}", fr: "Erreur : {e}", tr: "Hata: {e}", tw: "錯誤：{e}", ar: "خطأ: {e}", uk: "Помилка: {e}", pl: "Błąd: {e}"), false);
            }
        } else if id == ID_CANCEL {
            SETTINGS.set(None);
        }
        HOVER.set(None);
        InvalidateRect(hwnd, null(), 0);
        return;
    }
    if id == ID_OK || id == ID_CANCEL {
        return close_dialog(hwnd, id == ID_OK);
    }
    if BUSY.load(Relaxed) {
        return;
    }
    let repaint = || InvalidateRect(hwnd, null(), 0);
    match (PAGE.get(), id) {
        (_, ID_LANG) => {
            open_lang_list(hwnd);
            HOVER.set(None);
            repaint();
        }
        (_, ID_UPDATE) => start_release_download(hwnd),
        (_, ID_OPEN_RELEASE) => open_ready_release(hwnd),
        (_, ID_SHORTCUTS) => {
            let _ = winrust_common::shortcuts::open_tool(None);
        }
        (0, ID_RECOMMENDED | ID_DESKTOP | ID_CUSTOM) => {
            INSTALL_MODE.set(id);
            repaint();
        }
        (0, ID_RESTORE_DESKTOP) => confirm_preset(hwnd, PlanSource::DesktopRestore),
        (0, ID_MAIN) if INSTALL_MODE.get() == ID_DESKTOP => confirm_preset(hwnd, PlanSource::DesktopInstall),
        (0, ID_MAIN) if INSTALL_MODE.get() == ID_CUSTOM => {
            MSG.lock().unwrap().0.clear();
            PAGE.set(1);
            HOVER.set(None);
            repaint();
        }
        (0, ID_MAIN) => confirm_preset(hwnd, PlanSource::Recommended),
        (0, ID_UPD_PAGE) => {
            open_update_page();
            repaint();
        }
        (1, ID_MAIN) if !UPD_ONLY.get() && diff() == (vec![], vec![]) => {
            open_update_page();
            repaint();
        }
        (0, ID_TRY) => {
            if mutations_locked() || check_setup_stale(hwnd) { return; }
            // its own process: the trial outlives this window and always puts the taskbar back
            match env::current_exe().and_then(|e| Command::new(e).arg("try").spawn()) {
                Ok(_) => { ShowWindow(hwnd, SW_MINIMIZE); }
                Err(e) => *MSG.lock().unwrap() = (tf!("Ошибка: {e}", "Error: {e}", ja: "エラー: {e}", pt: "Erro: {e}", zh: "错误：{e}", de: "Fehler: {e}", fr: "Erreur : {e}", tr: "Hata: {e}", tw: "錯誤：{e}", ar: "خطأ: {e}", uk: "Помилка: {e}", pl: "Błąd: {e}"), false),
            }
            repaint();
        }
        (0, ID_ROLLBACK) => ask(hwnd, Dialog {
            title: t!("Удалить ElevenRust?", "Remove ElevenRust?", ja: "ElevenRust を削除しますか?", pt: "Remover a ElevenRust?", zh: "移除 ElevenRust？", es: "¿Quitar ElevenRust?", de: "ElevenRust entfernen?", fr: "Désinstaller ElevenRust ?", tr: "ElevenRust kaldırılsın mı?", tw: "要移除 ElevenRust 嗎？").into(),
            text: t!("Установщик попробует удалить все обнаруженные компоненты ElevenRust. Исходное состояние Windows проверяйте после завершения.", "Setup will attempt to remove all detected ElevenRust components. Verify the original Windows features afterward.").into(),
            ok: t!("Удалить всё", "Remove all", ja: "すべて削除", pt: "Remover tudo", zh: "全部移除", es: "Quitar todo", de: "Alles entfernen", fr: "Tout supprimer", tr: "Hepsini kaldır", tw: "全部移除", ar: "إزالة الكل", uk: "Видалити все", pl: "Usuń wszystko").into(),
            danger: true,
            act: Act::Rollback,
        }),
        (1, ID_BACK) => {
            UPD_ONLY.set(false);
            PAGE.set(0);
            HOVER.set(None);
            repaint();
        }
        (1, ID_GEAR) => {
            SETTINGS.set(PLUGINS.iter().position(|p| p.settings));
            HOVER.set(None);
            repaint();
        }
        (1, i) if i >= ID_CHECK && UPD_ONLY.get() => {
            PICK[i - ID_CHECK].fetch_xor(true, Relaxed);
            repaint();
        }
        (1, ID_MAIN) if UPD_ONLY.get() => {
            refresh();
            let steps = observed_plan(PlanSource::Update);
            let ids: Vec<_> = steps.iter().map(|&(i, _)| i).collect();
            if ids.is_empty() {
                return plan_notice(hwnd, t!("Нет выбранных компонентов для обновления.", "No selected components can be updated.").into());
            }
            ask(hwnd, Dialog {
                title: t!("Обновить выбранные?", "Update the selected?", ja: "選択したものを更新しますか?", pt: "Atualizar os selecionados?", zh: "更新所选项目？", tw: "要更新所選項目嗎？", ar: "هل تريد تحديث المحددة؟", uk: "Оновити вибрані?", pl: "Zaktualizować wybrane?").into(),
                text: tf!("Будут обновлены из этой версии установщика: {}. Остальные компоненты не трогаются, настройки сохраняются.", "Updated from this installer: {}. The other components are left alone, settings are kept.", ja: "このインストーラーから更新: {}。他のコンポーネントは変更されず、設定は保持されます。", pt: "Atualizados a partir deste instalador: {}. Os outros componentes ficam como estão, as configurações são mantidas.", zh: "将用此安装程序更新：{}。其他组件保持不变，设置会保留。", tw: "將由此安裝程式更新：{}。其他元件保持不變，設定將會保留。", ar: "حُدّثت من هذا المثبّت: {}. وتُترك المكونات الأخرى كما هي، وتبقى الإعدادات.", uk: "Буде оновлено з цієї версії інсталятора: {}. Інші компоненти залишаться без змін, налаштування збережуться.", pl: "Z tego instalatora zostaną zaktualizowane: {}. Inne składniki pozostaną bez zmian, ustawienia zostaną zachowane.", names(&ids)),
                ok: t!("Обновить", "Update", ja: "更新", pt: "Atualizar", zh: "更新", tw: "更新", ar: "التحديث", uk: "Оновити", pl: "Aktualizuj").into(),
                danger: false,
                act: Act::Plan(PlanSource::Update, steps),
            })
        }
        (1, i) if i >= ID_CHECK => {
            let i = i - ID_CHECK;
            if !locked(i) {
                let on = !SELECTED[i].fetch_xor(true, Relaxed);
                if let Some((other, v)) = linked(PLUGINS[i].name, on) {
                    PLUGINS.iter().position(|p| p.name == other).inspect(|&o| SELECTED[o].store(v, Relaxed));
                }
            }
            repaint();
        }
        (1, ID_MAIN) => {
            refresh();
            let steps = observed_plan(PlanSource::Custom);
            if steps.is_empty() {
                return plan_notice(hwnd, t!("Нет выбранных изменений.", "No changes selected.").into());
            }
            let rm: Vec<_> = steps.iter().filter_map(|&(i, install)| (!install).then_some(i)).collect();
            let add: Vec<_> = steps.iter().filter_map(|&(i, install)| install.then_some(i)).collect();
            let purge = add.iter().any(|&i| PLUGINS[i].name == "purge");
            let mut text = if purge {
                t!("В этом плане есть необратимое удаление приложений.\n\n", "This plan includes permanent app removal.\n\n").to_string()
            } else if shell_step(&steps) {
                t!("План меняет оболочку или панель. Сохраните работу.\n\n", "This plan changes the shell or taskbar. Save your work.\n\n").to_string()
            } else { String::new() };
            if !add.is_empty() {
                text.push_str(&tf!("Будет установлено: {}.", "To be installed: {}.", ja: "インストールされるもの: {}。", pt: "Serão instalados: {}.", zh: "将安装：{}。", es: "Se instalará: {}.", de: "Wird installiert: {}.", fr: "À installer : {}.", tr: "Yüklenecek: {}.", tw: "將安裝：{}。", ar: "ستُثبّت: {}.", uk: "Буде встановлено: {}.", pl: "Do zainstalowania: {}.", names(&add)));
            }
            if !rm.is_empty() {
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(&tf!("Будет удалено: {}.", "To be removed: {}.", names(&rm)));
            }
            // what the big ones change gets its own warning
            let mut big: Vec<usize> = add.iter().copied().filter(|&i| PLUGINS[i].name == RUST_EXPLORER || !PLUGINS[i].bulk).collect();
            big.sort_by_key(|&i| PLUGINS[i].name != "purge"); // the one that cannot be undone is read first
            for i in big {
                text.push_str(&format!("\n\n{}: {}", PLUGINS[i].title.get(), PLUGINS[i].warn.get()));
            }
            if !add.is_empty() {
                text.push_str(t!("\n\nТочка восстановления Windows может быть недоступна. Сохраните важные данные.", "\n\nA Windows restore point may not be available. Back up anything important."));
            }
            let (title, ok, danger) = if purge {
                (t!("Удалить приложения навсегда?", "Remove apps for good?", ja: "アプリを完全に削除しますか?", pt: "Remover os apps de vez?", zh: "永久删除应用？", es: "¿Quitar las aplicaciones para siempre?", de: "Apps dauerhaft entfernen?", fr: "Supprimer définitivement les applications ?", tr: "Uygulamalar kalıcı olarak silinsin mi?", tw: "要永久移除應用程式嗎？", ar: "هل تريد إزالة التطبيقات نهائيًا؟", uk: "Видалити програми назавжди?", pl: "Usunąć aplikacje na zawsze?"), t!("Удалить навсегда", "Remove for good", ja: "完全に削除", pt: "Remover de vez", zh: "永久删除", es: "Quitar para siempre", de: "Dauerhaft entfernen", fr: "Supprimer définitivement", tr: "Kalıcı olarak sil", tw: "永久移除", ar: "إزالة نهائية", uk: "Видалити назавжди", pl: "Usuń na zawsze"), true)
            } else if add.is_empty() {
                (t!("Удалить выбранное?", "Remove the selected?", ja: "選択したものを削除しますか?", pt: "Remover os selecionados?", zh: "移除所选项目？", es: "¿Quitar lo seleccionado?", de: "Auswahl entfernen?", fr: "Supprimer les éléments sélectionnés ?", tr: "Seçilenler kaldırılsın mı?", tw: "要移除選取的項目嗎？", ar: "هل تريد إزالة المحددة؟", uk: "Видалити вибране?", pl: "Usunąć wybrane?"), t!("Удалить", "Remove", ja: "削除", pt: "Remover", zh: "移除", es: "Quitar", de: "Entfernen", fr: "Supprimer", tr: "Kaldır", tw: "移除", ar: "إزالة", uk: "Видалити", pl: "Usuń"), true)
            } else if rm.is_empty() {
                (t!("Установить выбранное?", "Install the selected?", ja: "選択したものをインストールしますか?", pt: "Instalar os selecionados?", zh: "安装所选项目？", es: "¿Instalar lo seleccionado?", de: "Auswahl installieren?", fr: "Installer les éléments sélectionnés ?", tr: "Seçilenler yüklensin mi?", tw: "要安裝選取的項目嗎？", ar: "هل تريد تثبيت المحددة؟", uk: "Установити вибране?", pl: "Zainstalować wybrane?"), t!("Установить", "Install", ja: "インストール", pt: "Instalar", zh: "安装", es: "Instalar", de: "Installieren", fr: "Installer", tr: "Yükle", tw: "安裝", ko: "설치", ar: "تثبيت", pl: "Zainstaluj"), false)
            } else {
                (t!("Применить изменения?", "Apply the changes?", ja: "変更を適用しますか?", pt: "Aplicar as alterações?", zh: "应用更改？", es: "¿Aplicar los cambios?", de: "Änderungen anwenden?", fr: "Appliquer les modifications ?", tr: "Değişiklikler uygulansın mı?", tw: "要套用變更嗎？", ar: "هل تريد تطبيق التغييرات؟", uk: "Застосувати зміни?", pl: "Zastosować zmiany?"), t!("Применить", "Apply", ja: "適用", pt: "Aplicar", zh: "应用", es: "Aplicar", de: "Anwenden", fr: "Appliquer", tr: "Uygula", tw: "套用", ar: "تطبيق", uk: "Застосувати", pl: "Zastosuj"), false)
            };
            let danger = danger || shell_step(&steps);
            ask(hwnd, Dialog { title: title.into(), text, ok: ok.into(), danger, act: Act::Plan(PlanSource::Custom, steps) });
        }
        (3, ID_DEFAULT_APPS) => {
            // the installer runs elevated: explorer.exe opens Settings as the desktop user; one click there sets the default
            // RegisteredApplications keeps the English name in every UI language
            let uri = winrust_common::settings::default_apps_uri("WinRust Notepad");
            let _ = Command::new("explorer.exe").arg(uri).spawn();
        }
        (3, ID_BACK) => {
            reset_selection();
            MSG.lock().unwrap().0.clear();
            PAGE.set(0);
            HOVER.set(None);
            repaint();
        }
        (3, ID_MAIN) => {
            DestroyWindow(hwnd);
        }
        _ => {}
    }
}

thread_local! { static LANG_OPEN: Cell<Option<HWND>> = const { Cell::new(None) }; } // the open language list
thread_local! { static LANG_PARENT: Cell<Option<HWND>> = const { Cell::new(None) }; } // the window it belongs to
thread_local! { static LANG_HOVER: Cell<usize> = const { Cell::new(usize::MAX) }; }
thread_local! { static LANG_ANIM: Cell<Option<(std::time::Instant, i32, i32)>> = const { Cell::new(None) }; } // opened at, final x, y
const LANG_ANIM_MS: f32 = 160.0;
pub(crate) const WM_LANG_DONE: u32 = WM_APP + 9; // a language was picked in the list: say that a restart is needed
const LANGS: [i18n::Lang; 15] = [i18n::Lang::En, i18n::Lang::Ru, i18n::Lang::Ja, i18n::Lang::Pt, i18n::Lang::Zh, i18n::Lang::Cs, i18n::Lang::Es, i18n::Lang::De, i18n::Lang::Fr, i18n::Lang::Tr, i18n::Lang::ZhTw, i18n::Lang::Ko, i18n::Lang::Uk, i18n::Lang::Ar, i18n::Lang::Pl];

unsafe fn lang_scale() -> f32 {
    let dc = GetDC(null_mut());
    let s = GetDeviceCaps(dc, LOGPIXELSX as i32) as f32 / 96.0;
    ReleaseDC(null_mut(), dc);
    s
}

/// The item of the open list under `y` (device px), if any.
fn lang_item_at(y: i32, s: f32) -> Option<usize> {
    let pad = (4.0 * s) as i32;
    let h = (LANG_ITEM_H * s) as i32;
    let i = (y - pad) / h.max(1);
    (y >= pad && (i as usize) < LANGS.len()).then_some(i as usize)
}

unsafe fn paint_lang_list(h: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let dc = BeginPaint(h, &mut ps);
    let mut rc: RECT = zeroed();
    GetClientRect(h, &mut rc);
    let s = lang_scale();
    let bg = CreateSolidBrush(theme::card());
    FillRect(dc, &rc, bg);
    DeleteObject(bg);
    let border = CreateSolidBrush(theme::pal().line);
    FillRect(dc, &RECT { right: rc.right, bottom: (s as i32).max(1), ..rc }, border);
    FillRect(dc, &RECT { left: rc.left, top: rc.bottom - (s as i32).max(1), right: rc.right, bottom: rc.bottom }, border);
    FillRect(dc, &RECT { left: rc.left, top: rc.top, right: (s as i32).max(1), bottom: rc.bottom }, border);
    FillRect(dc, &RECT { left: rc.right - (s as i32).max(1), top: rc.top, right: rc.right, bottom: rc.bottom }, border);
    DeleteObject(border);
    let pad = (4.0 * s) as i32;
    let ih = (LANG_ITEM_H * s) as i32;
    let hover = LANG_HOVER.get();
    let font = CreateFontW(-(13.0 * s) as i32, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(winrust_common::style::sans_face()).as_ptr());
    for (i, l) in LANGS.iter().enumerate() {
        let r = RECT { left: (4.0 * s) as i32, top: pad + ih * i as i32, right: rc.right - (4.0 * s) as i32, bottom: pad + ih * (i as i32 + 1) };
        if i == hover {
            let b = CreateSolidBrush(lerp(theme::card(), theme::pal().text, 0.1));
            FillRect(dc, &r, b);
            DeleteObject(b);
        }
        let cur = *l == i18n::lang();
        let f = SelectObject(dc, font);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, if cur { theme::pal().accent } else { theme::pal().text });
        let mut tr = r;
        DrawTextW(dc, wide(l.name()).as_ptr(), -1, &mut tr, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);
        if cur {
            let icon = CreateFontW(-(12.0 * s) as i32, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(winrust_common::style::icon_face()).as_ptr());
            let fi = SelectObject(dc, icon);
            let mut tr = r;
            DrawTextW(dc, wide("\u{E73E}").as_ptr(), -1, &mut tr, DT_RIGHT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);
            SelectObject(dc, fi);
            DeleteObject(icon);
        }
        SelectObject(dc, f);
    }
    DeleteObject(font);
    EndPaint(h, &ps);
}

unsafe extern "system" fn lang_list_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            paint_lang_list(h);
            0
        }
        WM_MOUSEMOVE => {
            let s = lang_scale();
            let y = (lp >> 16) as i16 as i32;
            let i = lang_item_at(y, s).unwrap_or(usize::MAX);
            if i != LANG_HOVER.get() {
                LANG_HOVER.set(i);
                InvalidateRect(h, null(), 0);
            }
            let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
            TrackMouseEvent(&mut t);
            0
        }
        WM_MOUSELEAVE => {
            LANG_HOVER.set(usize::MAX);
            InvalidateRect(h, null(), 0);
            0
        }
        WM_LBUTTONUP => {
            let s = lang_scale();
            let y = (lp >> 16) as i16 as i32;
            if let Some(i) = lang_item_at(y, s).filter(|_| !SETUP_STALE.get() && !HANDOFF_BUSY.load(Relaxed)) {
                let written = i18n::set_lang(LANGS[i]);
                // the installer repaints itself; the other programs read lang.txt when they start
                if let Some(parent) = LANG_PARENT.get() {
                    PostMessageW(parent, WM_LANG_DONE, written as usize, 0);
                }
            }
            DestroyWindow(h);
            0
        }
        WM_KEYDOWN if wp as u16 == VK_ESCAPE => {
            DestroyWindow(h);
            0
        }
        WM_KILLFOCUS => {
            DestroyWindow(h);
            0
        }
        WM_TIMER => {
            // opening animation: fades in while sliding down into place, ease-out
            if let Some((t0, x, y)) = LANG_ANIM.get() {
                let t = (t0.elapsed().as_secs_f32() * 1000.0 / LANG_ANIM_MS).min(1.0);
                let e = 1.0 - (1.0 - t).powi(3);
                SetLayeredWindowAttributes(h, 0, (255.0 * e) as u8, LWA_ALPHA);
                SetWindowPos(h, null_mut(), x, y - (8.0 * lang_scale() * (1.0 - e)) as i32, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                if t >= 1.0 {
                    KillTimer(h, 1);
                    LANG_ANIM.set(None);
                }
            }
            0
        }
        WM_DESTROY => {
            LANG_OPEN.set(None);
            LANG_ANIM.set(None);
            if let Some(p) = LANG_PARENT.get() {
                InvalidateRect(p, null(), 0); // the caret points down again
            }
            0
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

/// Opens the language list under the drop-down box in the top right corner.
pub(crate) unsafe fn open_lang_list(hwnd: HWND) {
    if LANG_OPEN.get().is_some() {
        return;
    }
    let s = lang_scale();
    let hi = GetModuleHandleW(null());
    let cls = wide(LANG_LIST);
    let wc = WNDCLASSW { lpfnWndProc: Some(lang_list_proc), hInstance: hi, hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: cls.as_ptr(), ..zeroed() };
    RegisterClassW(&wc);
    let b = lang_box(WIN_W);
    let mut pt = POINT { x: (b[0] * s) as i32, y: (b[3] * s) as i32 + 2 };
    ClientToScreen(hwnd, &mut pt);
    let w = ((b[2] - b[0]) * s) as i32;
    let h = ((LANG_ITEM_H * LANGS.len() as f32 + 8.0) * s) as i32;
    let list = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED, cls.as_ptr(), null(), WS_POPUP, pt.x, pt.y, w, h, null_mut(), null_mut(), hi, null());
    LANG_HOVER.set(usize::MAX);
    LANG_PARENT.set(Some(hwnd));
    LANG_OPEN.set(Some(list));
    SetLayeredWindowAttributes(list, 0, 0, LWA_ALPHA);
    LANG_ANIM.set(Some((std::time::Instant::now(), pt.x, pt.y)));
    SetTimer(list, 1, 10, None);
    ShowWindow(list, SW_SHOW);
    SetForegroundWindow(list);
    InvalidateRect(hwnd, null(), 0); // the caret points up while the list is open
}

/// The status line after a language switch: the other programs follow lang.txt at once. `written` is false
/// when lang.txt could not be written (the installer runs without administrator rights), which is said instead.
pub(crate) fn lang_changed(hwnd: HWND, written: bool) {
    let (text, ok) = if written {
        (
            t!(
                "Язык изменён во всех программах ElevenRust.",
                "Language changed in every ElevenRust program.",
                ja: "すべての ElevenRust プログラムの言語を変更しました。",
                pt: "Idioma alterado em todos os programas da ElevenRust.",
                zh: "所有 ElevenRust 程序的语言都已切换。", es: "Idioma cambiado en todos los programas de ElevenRust.", de: "Die Sprache wurde in allen ElevenRust-Programmen geändert.", fr: "La langue a été changée dans tous les programmes ElevenRust.", tr: "Dil bütün ElevenRust programlarında değiştirildi.", tw: "所有 ElevenRust 程式的語言均已切換。", ko: "모든 ElevenRust 프로그램의 언어가 변경되었습니다."
            ),
            true,
        )
    } else {
        (
            t!(
                "Язык переключён только в этом окне: %ProgramData%\\WinRust\\lang.txt защищён от записи. Запустите установщик от имени администратора, чтобы он применился везде.",
                "Only this window switched: %ProgramData%\\WinRust\\lang.txt could not be written. Run the installer as administrator to apply the language everywhere.",
                ja: "このウィンドウだけが切り替わりました: %ProgramData%\\WinRust\\lang.txt に書き込めません。すべてに反映するにはインストーラーを管理者として実行してください。",
                pt: "Somente esta janela mudou: não foi possível gravar %ProgramData%\\WinRust\\lang.txt. Execute o instalador como administrador para aplicar o idioma em todos.",
                zh: "只有这个窗口切换了：无法写入 %ProgramData%\\WinRust\\lang.txt。请以管理员身份运行安装程序，才能让所有程序都生效。", es: "Solo cambió esta ventana: no se pudo escribir %ProgramData%\\WinRust\\lang.txt. Ejecuta el instalador como administrador para aplicar el idioma en todas.", de: "Nur dieses Fenster wurde umgestellt: %ProgramData%\\WinRust\\lang.txt konnte nicht geschrieben werden. Führen Sie das Setup als Administrator aus, um die Sprache überall zu übernehmen.", fr: "La langue n’a changé que dans cette fenêtre : impossible d’écrire %ProgramData%\\WinRust\\lang.txt. Relancez l’installeur en tant qu’administrateur pour appliquer la langue partout.", tr: "Yalnızca bu pencerenin dili değişti: %ProgramData%\\WinRust\\lang.txt yazılamadı. Her yerde uygulamak için kurucuyu yönetici olarak aç.", tw: "僅切換此視窗：無法寫入 %ProgramData%\\WinRust\\lang.txt。請以系統管理員身分執行安裝程式，以套用至所有程式。", ko: "이 창에만 언어가 적용되었습니다. %ProgramData%\\WinRust\\lang.txt에 쓸 수 없습니다. 모든 프로그램에 적용하려면 설치 프로그램을 관리자 권한으로 실행하세요."
            ),
            false,
        )
    };
    *MSG.lock().unwrap() = (text.into(), ok);
    unsafe { InvalidateRect(hwnd, null(), 0) };
}

const WM_DOWNLOAD_DONE: u32 = WM_APP + 10;
pub(crate) const WM_CHECK_RELEASE: u32 = WM_APP + 11;
const WM_UPDATE_VERIFIED: u32 = WM_APP + 12;
const WM_HANDOFF_DONE: u32 = WM_APP + 13;
static DOWNLOAD_BUSY: AtomicBool = AtomicBool::new(false);
static HANDOFF_BUSY: AtomicBool = AtomicBool::new(false);
static HANDOFF_OUTCOME: Mutex<Option<Result<(), String>>> = Mutex::new(None);
type DownloadOutcome = Result<update::InteractiveRelease, update::DownloadError>;
static DOWNLOAD_OUTCOME: Mutex<Option<DownloadOutcome>> = Mutex::new(None);
static UPDATE_VERIFIED: Mutex<Option<(String, String)>> = Mutex::new(None);

#[derive(Clone)]
enum ReadyRelease { Cached(update::SavedRelease), Installed(update::SavedRelease) }

thread_local! {
    static RELEASE_LINE: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    static RELEASE_READY: std::cell::RefCell<Option<ReadyRelease>> = const { std::cell::RefCell::new(None) };
    static SETUP_STALE: Cell<bool> = const { Cell::new(false) };
    static AUTO_HANDOFF_TRIED: Cell<bool> = const { Cell::new(false) };
}

fn mutations_locked() -> bool {
    SETUP_STALE.get() || BUSY.load(Relaxed) || DOWNLOAD_BUSY.load(Relaxed) || HANDOFF_BUSY.load(Relaxed)
}

fn stale_notice() -> String {
    t!("Это старое окно. Откройте ElevenRust из «Пуска».", "This setup is out of date. Reopen ElevenRust from Start.").into()
}

unsafe fn check_setup_stale(hwnd: HWND) -> bool {
    if !SETUP_STALE.get() && update::refuse_older_setup().is_err() {
        SETUP_STALE.set(true);
        RELEASE_LINE.replace(stale_notice());
        HOVER.set(None);
        InvalidateRect(hwnd, null(), 0);
    }
    SETUP_STALE.get()
}

pub(crate) fn prepare_wizard(resumed: bool) {
    if resumed {
        let version = update::current();
        RELEASE_LINE.replace(tf!("Мастер {version} открыт. Перезапустите открытые компоненты, чтобы применить обновление.",
            "Setup {version} opened. Restart running components to load the new files."));
    } else if update::refuse_older_setup().is_err() {
        SETUP_STALE.set(true);
        RELEASE_LINE.replace(stale_notice());
    }
}

pub(crate) unsafe fn watch_releases(hwnd: HWND) {
    PostMessageW(hwnd, WM_CHECK_RELEASE, 0, 0);

}

unsafe fn start_release_download(hwnd: HWND) {
    if BUSY.load(Relaxed) || HANDOFF_BUSY.load(Relaxed) || DOWNLOAD_BUSY.swap(true, Relaxed) { return; }
    RELEASE_READY.with_borrow_mut(|offer| { if matches!(offer, Some(ReadyRelease::Cached(_))) { *offer = None; } });
    RELEASE_LINE.replace(t!("Проверяем и применяем подписанное обновление…", "Checking and applying a signed update…").into());
    HOVER.set(None);
    InvalidateRect(hwnd, null(), 0);
    let window = hwnd as isize;
    if let Err(e) = thread::Builder::new().name("elevenrust-download".into()).spawn(move || {
        let result = update::interactive_release(|old, package| {
            *UPDATE_VERIFIED.lock().unwrap() = Some((old.to_owned(), package.to_owned()));
            unsafe { PostMessageW(window as HWND, WM_UPDATE_VERIFIED, 0, 0); }
        });
        *DOWNLOAD_OUTCOME.lock().unwrap() = Some(result);
        unsafe { PostMessageW(window as HWND, WM_DOWNLOAD_DONE, 0, 0); }
    }) {
        *DOWNLOAD_OUTCOME.lock().unwrap() = Some(Err(update::DownloadError::Failure(e.to_string())));
        finish_release_download(hwnd);
    }
}

unsafe fn finish_release_download(hwnd: HWND) {
    let Some(result) = DOWNLOAD_OUTCOME.lock().unwrap().take() else { return };
    DOWNLOAD_BUSY.store(false, Relaxed);
    let status = match result {
        Ok(update::InteractiveRelease::Available(saved)) => {
            let version = &saved.version;
            let msg = tf!("Версия {version} скачана и проверена.", "Version {version} is verified and ready.");
            RELEASE_READY.replace(Some(ReadyRelease::Cached(saved)));
            msg
        }
        Ok(update::InteractiveRelease::NoUpdate) => t!("Новых подписанных версий нет.", "No newer signed release found.").into(),
        Ok(update::InteractiveRelease::Unsupported) => t!("Для этой версии нужно ручное обновление.", "This release needs a manual update.").into(),
        Ok(update::InteractiveRelease::Current(saved)) => {
            let (status, open_now) = received_installed_release(&saved, false);
            if open_now { return start_installed_handoff(hwnd, saved); }
            status
        }
        Ok(update::InteractiveRelease::Applied(saved)) => {
            refresh();
            let (status, open_now) = received_installed_release(&saved, true);
            if open_now { return start_installed_handoff(hwnd, saved); }
            status
        }
        Err(update::DownloadError::Unconfigured) => t!("В этой сборке не настроена проверка подписи обновлений.", "Update signing is not configured in this build.").into(),
        Err(update::DownloadError::Failure(detail)) => {
            eprintln!("ElevenRust update check: {detail}");
            t!("Обновление не завершено. F5: повторить.", "Update did not finish. Press F5 to retry.").into()
        }
    };
    let stale = check_setup_stale(hwnd);
    let has_installed_offer = RELEASE_READY.with_borrow(|r| matches!(r, Some(ReadyRelease::Installed(_))));
    RELEASE_LINE.replace(if stale && !has_installed_offer { stale_notice() } else { status });
    InvalidateRect(hwnd, null(), 0);
}

fn received_installed_release(saved: &update::SavedRelease, changed: bool) -> (String, bool) {
    use setup_flow::Handoff;
    let version = &saved.version;
    let work_open = PAGE.get() != 0 || INSTALL_MODE.get() != ID_RECOMMENDED
        || SETTINGS.get().is_some() || LANG_OPEN.get().is_some() || DIALOG.with_borrow(Option::is_some);
    match setup_flow::handoff(version != update::current(), work_open, AUTO_HANDOFF_TRIED.get()) {
        Handoff::None => {
            update::refresh_managed_shortcuts(changed);
            SETUP_STALE.set(false);
            RELEASE_READY.replace(None);
            (if changed {
                tf!("Установлена {version}. Перезапустите открытые компоненты.", "{version} installed. Restart open components to use it.")
            } else {
                tf!("Установленные файлы актуальны: {version}.", "Installed files are current: {version}.")
            }, false)
        }
        step @ (Handoff::Offer | Handoff::Automatic) => {
            SETUP_STALE.set(true);
            RELEASE_READY.replace(Some(ReadyRelease::Installed(saved.clone())));
            let auto = step == Handoff::Automatic;
            if auto { AUTO_HANDOFF_TRIED.set(true); }
            (tf!("На диске {version}. Откройте новый мастер.", "{version} is installed. Reopen setup to continue."), auto)
        }
    }
}

unsafe fn start_installed_handoff(hwnd: HWND, saved: update::SavedRelease) {
    if BUSY.load(Relaxed) || DOWNLOAD_BUSY.load(Relaxed) || HANDOFF_BUSY.swap(true, Relaxed) { return; }
    HOVER.set(None);
    let version = &saved.version;
    RELEASE_LINE.replace(tf!("Открываем установленную версию {version}…", "Opening installed setup {version}…"));
    InvalidateRect(hwnd, null(), 0);
    let window = hwnd as isize;
    if let Err(error) = thread::Builder::new().name("elevenrust-handoff".into()).spawn(move || {
        let result = update::reopen_installed(&saved, window as HWND);
        *HANDOFF_OUTCOME.lock().unwrap() = Some(result);
        unsafe { PostMessageW(window as HWND, WM_HANDOFF_DONE, 0, 0); }
    }) {
        *HANDOFF_OUTCOME.lock().unwrap() = Some(Err(error.to_string()));
        finish_installed_handoff(hwnd);
    }
}

unsafe fn finish_installed_handoff(hwnd: HWND) {
    let Some(result) = HANDOFF_OUTCOME.lock().unwrap().take() else { return };
    HANDOFF_BUSY.store(false, Relaxed);
    match result {
        Ok(()) => { DestroyWindow(hwnd); }
        Err(detail) => {
            eprintln!("ElevenRust installed setup handoff: {detail}");
            RELEASE_LINE.replace(t!("Обновление на диске. Новый мастер не открылся.", "Update installed. The new setup window did not open.").into());
            InvalidateRect(hwnd, null(), 0);
        }
    }
}

unsafe fn open_ready_release(hwnd: HWND) {
    if BUSY.load(Relaxed) || DOWNLOAD_BUSY.load(Relaxed) { return; }
    let Some(release) = RELEASE_READY.with_borrow(Clone::clone) else { return };
    let saved = match release {
        ReadyRelease::Installed(saved) => return start_installed_handoff(hwnd, saved),
        ReadyRelease::Cached(saved) => saved,
    };
    match update::open_release(&saved, hwnd) {
        Ok(()) => { PostMessageW(hwnd, WM_CLOSE, 0, 0); }
        Err(detail) => {
            eprintln!("ElevenRust update handoff: {detail}");
            RELEASE_READY.replace(None);
            RELEASE_LINE.replace(t!("Не удалось открыть проверенный файл. Повторить: F5.", "Could not open the verified file. Press F5 to retry.").into());
            InvalidateRect(hwnd, null(), 0);
        }
    }
}


pub(crate) unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let style_change = theme::is_saved_change(msg, wp, lp)
        || theme::is_windows_appearance_change(msg, wp);
    if style_change || (msg == WM_TIMER && wp == APPEARANCE_TIMER) {
        if style_change || theme::refresh_user_appearance() {
            if style_change { theme::reload(); }
            theme::apply_frame(hwnd);
            InvalidateRect(hwnd, null(), 0);
            if let Some(list) = LANG_OPEN.get() { InvalidateRect(list, null(), 0); }
        }
        return 0;
    }
    match msg {
        WM_PAINT => paint(hwnd),
        WM_ERASEBKGND => return 1,
        WM_MOUSEMOVE => {
            let h = hit(hwnd, lp);
            if h != HOVER.get() {
                HOVER.set(h);
                InvalidateRect(hwnd, null(), 0);
            }
            let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            TrackMouseEvent(&mut t);
        }
        WM_SETCURSOR if (lp & 0xFFFF) as u32 == HTCLIENT => {
            SetCursor(LoadCursorW(null_mut(), if HOVER.get().is_some() { IDC_HAND } else { IDC_ARROW }));
            return 1;
        }
        WM_MOUSELEAVE => {
            HOVER.set(None);
            InvalidateRect(hwnd, null(), 0);
        }
        WM_LBUTTONUP => {
            if let Some(i) = hit(hwnd, lp) {
                click(hwnd, i);
            }
        }
        WM_KEYDOWN if SETTINGS.get().is_some() && wp as u16 == VK_ESCAPE => {
            SETTINGS.set(None);
            InvalidateRect(hwnd, null(), 0);
        }
        WM_MOUSEWHEEL if DIALOG.with_borrow(|d| d.is_some()) => {
            let ticks = (wp >> 16) as i16 as f32 / 120.0;
            scroll_dialog(hwnd, -ticks * 54.0);
        }
        WM_KEYDOWN if DIALOG.with_borrow(|d| d.is_some()) => match wp as u16 {
            VK_ESCAPE => close_dialog(hwnd, false),
            VK_TAB | VK_LEFT | VK_RIGHT if can_confirm_dialog() => {
                DIALOG_FOCUS.set(if DIALOG_FOCUS.get() == ID_CANCEL { ID_OK } else { ID_CANCEL });
                InvalidateRect(hwnd, null(), 0);
            }
            VK_PRIOR => scroll_dialog(hwnd, -220.0),
            VK_NEXT => scroll_dialog(hwnd, 220.0),
            VK_UP => scroll_dialog(hwnd, -28.0),
            VK_DOWN => scroll_dialog(hwnd, 28.0),
            VK_HOME => scroll_dialog(hwnd, -DIALOG_SCROLL_MAX.get()),
            VK_END => scroll_dialog(hwnd, DIALOG_SCROLL_MAX.get()),
            VK_RETURN | VK_SPACE => close_dialog(hwnd, DIALOG_FOCUS.get() == ID_OK),
            _ => {}
        },
        WM_KEYDOWN if wp as u16 == VK_F5 && (lp & (1 << 30)) == 0 && SETTINGS.get().is_none() => start_release_download(hwnd),
        WM_CHECK_RELEASE => start_release_download(hwnd),
        WM_UPDATE_VERIFIED => {
            if let Some((installed, package)) = UPDATE_VERIFIED.lock().unwrap().take() {
                RELEASE_LINE.replace(tf!("Установлено: {installed}\nПроверен пакет: {package}", "Installed: {installed}\nVerified package: {package}"));
                InvalidateRect(hwnd, null(), 0);
            }
        }
        WM_DOWNLOAD_DONE => finish_release_download(hwnd),
        WM_HANDOFF_DONE => finish_installed_handoff(hwnd),
        WM_LANG_DONE => lang_changed(hwnd, wp != 0),
        WM_DONE => finished(hwnd),
        WM_TIMER if wp == WIZARD_RESUME_TIMER => finish_wizard_resume(hwnd),
        WM_TIMER if wp == 1 => {
            InvalidateRect(hwnd, null(), 0); // the progress page's animation
        }
        // Preserve the transaction during writes; never trap the user behind a Windows launch warning.
        WM_CLOSE if BUSY.load(Relaxed) || update::AUTO_WRITING.load(Relaxed) => {}
        WM_DESTROY => {
            LANG_OPEN.with(|o| {
                if let Some(h) = o.take() {
                    DestroyWindow(h);
                }
            });
            PostQuitMessage(0)
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}

