//! Offline ElevenRust wallpaper gallery. Applying a built-in image can opt into theme following.
use super::*;
use winrust_common::theme_wallpaper::{self, Palette};
#[path = "gallery_layout.rs"]
mod layout;
pub(super) use layout::Target;
use layout::{BoxPx, COLUMNS, SLOTS, WALLS};
use std::{cell::Cell, fs::{self, OpenOptions}, io::{self, Read, Write}, path::{Path, PathBuf}, sync::OnceLock};

struct Asset {
    id: &'static str,
    full: &'static [u8],
    thumbnail: &'static [u8],
}

macro_rules! originals {
    ($($id:literal),+ $(,)?) => {
        &[$(Asset {
            id: $id,
            full: include_bytes!(concat!("../../../assets/elevenrust-wallpapers/", $id, ".jpg")),
            thumbnail: include_bytes!(concat!("../../../assets/elevenrust-wallpapers/thumbs/", $id, ".jpg")),
        }),+]
    };
}
const ASSETS: &[Asset] = originals!("01", "02", "03", "04", "05", "06");
const MANIFEST: &str = include_str!("../../../assets/elevenrust-wallpapers/manifest.tsv");

#[derive(Clone, Copy)]
struct Entry<'a> { title: &'a str, group: &'a str }

fn parse_manifest(data: &str) -> Option<[Entry<'_>; ASSETS.len()]> {
    let mut ordered = [None; ASSETS.len()];
    let mut names = std::collections::HashSet::new();
    for line in data.trim_start_matches('\u{feff}').lines().map(str::trim).filter(|line| !line.is_empty()) {
        let mut fields = line.split('\t').map(str::trim);
        let (id, title, group) = (fields.next()?, fields.next()?, fields.next()?);
        if id == "id" && ordered.iter().all(Option::is_none) {
            continue; // the catalog may have a TSV header
        }
        let index = ASSETS.iter().position(|asset| asset.id == id)?;
        if fields.next().is_some() || title.is_empty() || group.is_empty()
            || ordered[index].is_some() || !names.insert(title.to_lowercase()) {
            return None;
        }
        ordered[index] = Some(Entry { title, group });
    }
    ordered.iter().all(Option::is_some).then(|| ordered.map(Option::unwrap))
}

fn catalog() -> Option<&'static [Entry<'static>; ASSETS.len()]> {
    static PARSED: OnceLock<Option<[Entry<'static>; ASSETS.len()]>> = OnceLock::new();
    PARSED.get_or_init(|| parse_manifest(MANIFEST)).as_ref()
}

#[derive(Clone, Copy, Default)]
struct GalleryState {
    open: bool,
    pending: Option<usize>,
}
impl GalleryState {
    fn toggle(&mut self) {
        self.open = !self.open;
        self.pending = None;
    }
    fn select(&mut self, index: usize) {
        if self.open && index < ASSETS.len() { self.pending = Some(index); }
    }
    fn discard_preview(&mut self) { self.pending = None; }
    fn selection(self) -> Option<usize> {
        self.pending.filter(|_| self.open)
    }
}
thread_local! {
    static STATE: Cell<GalleryState> = const { Cell::new(GalleryState { open: true, pending: None }) };
    static FOCUS: Cell<Option<Target>> = const { Cell::new(None) };
    static HOVER: Cell<Option<Target>> = const { Cell::new(None) };
    static FRAME: Cell<Option<Frame>> = const { Cell::new(None) };
    // The paint pass only reaches visible rows. Cache one native bitmap per preview, not per DPI/paint.
    static PREVIEWS: RefCell<[Option<(Option<Palette>, Thumbnail)>; ASSETS.len()]> = const { RefCell::new([const { None }; ASSETS.len()]) };
    static MATCHING: Cell<bool> = Cell::new(theme_wallpaper::preference());
}

pub(super) fn matches_theme() -> Option<bool> { Some(MATCHING.get()) }

pub(super) fn toggle_matching() -> io::Result<()> {
    let enable = !MATCHING.get();
    theme_wallpaper::set_preference(enable)?;
    MATCHING.set(enable);
    Ok(())
}

pub(super) fn toggle() {
    STATE.update(|mut state| { state.toggle(); state });
    FRAME.set(None);
    HOVER.set(None);
}
pub(super) fn select(index: usize) { STATE.update(|mut state| { state.select(index); state }); }
fn selected(index: usize) -> bool { STATE.get().selection() == Some(index) }

pub(super) fn is_gallery(row: &Row) -> bool {
    matches!(row, Row::WallpaperGrid(_) | Row::Item(_, _, Cmd::ToggleBuiltinWallpapers | Cmd::ApplyBuiltinWallpaper))
}

pub(super) fn rows() -> Vec<Row> {
    let Some(entries) = catalog() else { return vec![] };
    let state = STATE.get();
    let mut rows = vec![Row::Item(t!("Обои ElevenRust", "ElevenRust wallpapers").into(),
        if state.open { t!("Свернуть галерею", "Collapse gallery").into() } else { tf!("{} изображений", "{} images", entries.len()) },
        Cmd::ToggleBuiltinWallpapers)];
    if state.open {
        rows.extend((0..SLOTS).map(Row::WallpaperGrid));
        rows.push(Row::Item(t!("Применить обои", "Apply wallpaper").into(), String::new(), Cmd::ApplyBuiltinWallpaper));
    }
    rows
}

/// The gallery owns its rows. Do not rebuild other settings on a click.
pub(super) fn refresh_rows() {
    let ready = rows();
    APP.with_borrow_mut(|app| {
        let page = app.page;
        let Some(page) = app.pages.get_mut(page) else { return };
        if let Some(start) = page.rows.iter().position(is_gallery) {
            let len = page.rows[start..].iter().take_while(|r| is_gallery(r)).count();
            page.rows.splice(start..start + len, ready);
            app.hover = None;
        }
    });
}

#[derive(Clone, Copy)]
struct Frame {
    page: usize,
    first: usize,
    dpi: i32,
    scroll: i32,
    left: i32,
    right: i32,
    bottom: i32,
}

fn scale(v: i32, dpi: i32) -> i32 { v * dpi.max(1) / 96 }

impl Frame {
    fn row(self, slot: usize, span: usize) -> BoxPx {
        let y = |j: usize| scale(ROWS_TOP + ROW_H * (self.first + j) as i32, self.dpi) - self.scroll;
        BoxPx { l: self.left, t: y(slot), r: self.right, b: y(slot + span) }
    }

    fn tile(self, i: usize) -> Option<BoxPx> {
        layout::tile(self.row(1 + (i / COLUMNS) * 2, 2), self.dpi, i % COLUMNS)
    }

    fn apply(self) -> BoxPx {
        let bx = self.row(1 + SLOTS as usize, 1);
        let p = |v| scale(v, self.dpi);
        BoxPx { l: (bx.r - p(172)).max(bx.l + p(14)), t: bx.t + p(9),
            r: bx.r - p(14), b: bx.b - p(9) }
    }
}

fn first_row(a: &App) -> Option<usize> {
    if a.home { return None }
    a.pages.get(a.page)?.rows.iter().position(is_gallery)
}

/// Hit testing uses the painted device-pixel position, not the scroll destination.
pub(super) fn set_frame(a: &App, width: i32, bottom: i32, scroll: i32) {
    FRAME.set(first_row(a).map(|first| {
        let (left, right) = col(width, a.dpi);
        Frame { page: a.page, first, dpi: a.dpi, scroll, left, right, bottom }
    }));
    if scroll != scale(a.scroll, a.dpi) { HOVER.set(None); }
}

/// Outer Some consumes clicks on this surface, including gaps and disabled Apply.
pub(super) fn target_at(a: &App, x: i32, y: i32) -> Option<Option<Target>> {
    let f = FRAME.get().filter(|f| !a.home && f.page == a.page && f.dpi == a.dpi)?;
    if a.pending != 0 || a.prompt.is_some() || a.pick.is_some() || y < scale(ROWS_TOP, f.dpi) || y >= f.bottom {
        return None;
    }
    if f.row(0, 1).contains(x, y) { return Some(Some(Target::Toggle)); }
    if !STATE.get().open || !f.row(1, SLOTS as usize + 1).contains(x, y) { return None; }
    if f.apply().contains(x, y) { return Some(STATE.get().selection().map(|_| Target::Apply)); }
    Some((0..WALLS).find(|&i| f.tile(i).is_some_and(|r| r.contains(x, y))).map(Target::Tile))
}

pub(super) fn hover_at(x: i32, y: i32) -> bool {
    let target = APP.with_borrow(|a| target_at(a, x, y).flatten());
    HOVER.replace(target) != target
}

pub(super) fn clear_hover() -> bool { HOVER.take().is_some() }
pub(super) fn has_feedback() -> bool { HOVER.get().is_some() || FOCUS.get().is_some() }
pub(super) fn clear_focus() -> bool { FOCUS.take().is_some() }
pub(super) fn leave() { FRAME.set(None); HOVER.set(None); FOCUS.set(None); }

fn outside_target(row: &Row) -> Option<Target> {
    match row {
        Row::Item(_, _, Cmd::Wallpaper) => Some(Target::Browse),
        Row::Switch(_, _, Op::WallpaperColors) => Some(Target::MatchTheme),
        _ => None,
    }
}

pub(super) fn back_focused() -> bool { FOCUS.get() == Some(Target::Back) }

pub(super) fn outside_focused(row: &Row) -> bool {
    outside_target(row).is_some_and(|target| FOCUS.get() == Some(target))
}

fn outside_row(a: &App, target: Target) -> Option<usize> {
    a.pages.get(a.page)?.rows.iter().position(|row| outside_target(row) == Some(target))
}

unsafe fn reveal(hwnd: HWND, target: Target) {
    if target == Target::Back { return }
    let mut rc: RECT = unsafe { std::mem::zeroed() };
    unsafe { GetClientRect(hwnd, &mut rc) };
    let by = APP.with_borrow(|a| {
        let Some(first) = first_row(a) else { return 0 };
        let (row, span) = match target {
            Target::Appearance(i) => {
                let Some(start) = a.pages[a.page].rows.iter().position(|r| matches!(r, Row::AppearanceControls(0))) else {return 0};
                if i < 2 {(start,2)} else if i < 10 {(start+3,1)} else {(start+4,1)}
            }
            Target::Toggle => (first, 1),
            Target::Tile(i) => (first + 1 + i / COLUMNS * 2, 2),
            Target::Apply => (first + 1 + SLOTS as usize, 1),
            _ => {
                let Some(row) = outside_row(a, target) else { return 0 };
                (row, 1)
            }
        };
        let top = ROWS_TOP + ROW_H * row as i32;
        let bottom = top + ROW_H * span;
        let viewport = rc.bottom * 96 / a.dpi.max(1);
        if top - a.scroll < ROWS_TOP + 4 {
            top - ROWS_TOP - 4 - a.scroll
        } else if bottom - a.scroll > viewport - 12 {
            bottom - viewport + 12 - a.scroll
        } else { 0 }
    });
    unsafe { input::clamp_scroll(hwnd, by) };
}

pub(super) unsafe fn activate(hwnd: HWND, target: Target) {
    FOCUS.set(Some(target));
    let cmd = match target {
        Target::Back => { unsafe { input::go_home(hwnd) }; return }
        Target::Appearance(i) => { unsafe {appearance_editor::activate(hwnd, i)}; return; }
        Target::MatchTheme => {
            if let Err(e) = toggle_matching() { input::note(wallpaper_copy::save_error(&e)); }
            return;
        }
        Target::Browse => Cmd::Wallpaper,
        Target::Toggle => Cmd::ToggleBuiltinWallpapers,
        Target::Tile(i) => Cmd::PreviewBuiltinWallpaper(i),
        Target::Apply if STATE.get().selection().is_some() => Cmd::ApplyBuiltinWallpaper,
        Target::Apply => return,
    };
    let prior = STATE.get().selection();
    unsafe { input::run_cmd(hwnd, "", cmd) };
    if target == Target::Apply && STATE.get().selection().is_none() {
        FOCUS.set(prior.map(Target::Tile));
    }
}

fn cancel_drafts() {
    STATE.update(|mut state| { state.discard_preview(); state });
    clear_focus();
    HOVER.set(None);
}

pub(super) unsafe fn key(hwnd: HWND, key: u16) -> bool {
    if !matches!(key, VK_TAB | VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_RETURN | VK_SPACE | VK_ESCAPE)
        || unsafe { GetKeyState(i32::from(VK_CONTROL)) < 0 || GetKeyState(i32::from(VK_MENU)) < 0 }
        || !APP.with_borrow(|a| first_row(a).is_some() && a.pending == 0 && a.prompt.is_none()
            && a.pick.is_none()) {
        return false;
    }
    let state = STATE.get();
    let ready = state.selection().is_some();
    let active = FOCUS.get();
    if key == VK_ESCAPE {
        if active.is_none() && !ready { return false; }
        cancel_drafts();
        unsafe { InvalidateRect(hwnd, null(), 0) };
        return true;
    }
    let target = if key == VK_TAB {
        let target = layout::tab(active, unsafe { GetKeyState(i32::from(VK_SHIFT)) < 0 }, state.open, ready);
        let Some(target) = target else {
            // Personalization has no dialog tab manager beyond this custom order.
            // Clear the virtual focus and let the caller handle Tab outside the group.
            clear_focus();
            unsafe { InvalidateRect(hwnd, null(), 0) };
            return false;
        };
        target
    } else if let Some(active) = active {
        if matches!(key, VK_RETURN | VK_SPACE) {
            unsafe { activate(hwnd, active) };
            if let Some(target) = FOCUS.get() { unsafe { reveal(hwnd, target) }; }
            unsafe { InvalidateRect(hwnd, null(), 0) };
            return true;
        }
        if let Target::Appearance(i) = active {
            let n = match key {VK_LEFT | VK_UP => i.saturating_sub(1), _ => (i+1).min(11)};
            Target::Appearance(n)
        } else if state.open && matches!(active, Target::Toggle | Target::Tile(_) | Target::Apply) {
            let (dx, dy) = match key { VK_LEFT => (-1,0), VK_RIGHT => (1,0), VK_UP => (0,-1), _ => (0,1) };
            layout::step(active, dx, dy, ready)
        } else { return false }
    } else { return false };
    FOCUS.set(Some(target));
    HOVER.set(None);
    unsafe { reveal(hwnd, target); InvalidateRect(hwnd, null(), 0); }
    if let Target::Appearance(i) = target { unsafe {appearance_editor::focus(hwnd, i)} } else {unsafe {SetFocus(hwnd);}}
    true
}

fn rect(r: BoxPx) -> RECT { RECT { left: r.l, top: r.t, right: r.r, bottom: r.b } }

fn localized_title(i:usize, fallback:&str) -> &str {
    if winrust_common::lang() == winrust_common::Lang::Ru {
        ["Шёлковая складка","Бумажная магнолия","Перламутровая камера","Портик","Тихая вода","Зимородок"]
            .get(i).copied().unwrap_or(fallback)
    } else { fallback }
}

pub(super) unsafe fn paint_row(dc: HDC, r: RECT, row: &Row, fonts: [isize; 3], t: &Theme) {
    let Some(f) = FRAME.get() else { return };
    let [body, caption, icon] = fonts;
    let p = |v| scale(v, f.dpi);
    let rad = |v| if t.square { 0 } else { p(v) };
    let focus = FOCUS.get();
    let hover = HOVER.get();
    use draw::{mix, shape, text};
    match row {
        Row::WallpaperGrid(slot) => {
            let Some(entries) = catalog() else { return };
            let saved = unsafe { SaveDC(dc) };
            if saved == 0 { return }
            unsafe { IntersectClipRect(dc, r.left, r.top, r.right, r.bottom) };
            let from = *slot as usize / 2 * COLUMNS;
            for (i, entry) in entries.iter().enumerate().skip(from).take(COLUMNS) {
                let Some(bx) = f.tile(i) else { continue };
                let target = Some(Target::Tile(i));
                let chosen = selected(i);
                let active = focus == target;
                let hot = hover == target;
                let line = if active || chosen { t.accent } else if hot { t.dim } else { t.sep };
                let fill = if chosen { mix(t.card, t.accent, 0.13) } else if hot { t.hover } else { t.side };
                let edge = if active { p(2).max(2) } else { 1 };
                let inner = RECT { left: bx.l + edge, top: bx.t + edge, right: bx.r - edge, bottom: bx.b - edge };
                let preview = RECT { left: bx.l + p(5), top: bx.t + p(5), right: bx.r - p(5), bottom: bx.b - p(24) };
                let label = RECT { left: bx.l + p(8), top: bx.b - p(23), right: bx.r - p(if chosen { 24 } else { 8 }), bottom: bx.b - p(4) };
                unsafe {
                    shape(dc, rect(bx), line, rad(12));
                    shape(dc, inner, fill, rad(10));
                    draw_thumbnail(dc, preview, rad(6), i, MATCHING.get().then(|| Palette::new(t.accent, t.bg)));
                    if label.right > label.left { text(dc, caption, localized_title(i,entry.title), label, t.fg, DT_LEFT); }
                    if chosen { text(dc, icon, "\u{E73E}", RECT { left: bx.r - p(20), right: bx.r - p(7), ..label }, t.accent, DT_RIGHT); }
                }
            }
            unsafe { RestoreDC(dc, saved); }
        }
        Row::Item(label, value, Cmd::ToggleBuiltinWallpapers) => {
            let b = RECT { left: r.left + p(5), right: r.right - p(5), top: r.top + p(4), bottom: r.bottom - p(4) };
            let r = RECT { left: r.left + p(15), right: r.right - p(15), ..r };
            let w = (r.right - r.left) * 51 / 100;
            unsafe {
                if focus == Some(Target::Toggle) { shape(dc, b, t.accent, rad(12)); }
                let fill = if hover == Some(Target::Toggle) { t.hover } else { t.card };
                if focus == Some(Target::Toggle) || hover == Some(Target::Toggle) {
                    shape(dc, RECT { left:b.left+1, right:b.right-1, top:b.top+1, bottom:b.bottom-1 }, fill, rad(10));
                }
                text(dc, body, label, RECT { right: r.left + w, ..r }, t.fg, DT_LEFT);
                text(dc, caption, value, RECT { left: r.left + w + p(5), right: r.right - p(17), ..r }, t.dim, DT_RIGHT);
                text(dc, icon, if STATE.get().open { "\u{E70E}" } else { "\u{E70D}" }, r, t.dim, DT_RIGHT);
            }
        }
        Row::Item(label, _, Cmd::ApplyBuiltinWallpaper) => {
            let b = f.apply();
            let current = STATE.get().selection().and_then(|i| catalog()?.get(i).map(|e|(i,e)));
            let enabled = current.is_some();
            let status = current.map_or_else(|| t!("Выберите обои", "Choose a wallpaper").into(), |(i,e)| format!("{} · {}", localized_title(i,e.title), if winrust_common::lang()==winrust_common::Lang::Ru { "Складки и формы" } else { e.group }));
            let active = focus == Some(Target::Apply) && enabled;
            let hot = hover == Some(Target::Apply) && enabled;
            unsafe {
                if active {
                    shape(dc, RECT { left:b.l-2, top:b.t-2, right:b.r+2, bottom:b.b+2 }, t.accent, rad(12));
                    shape(dc, RECT { left:b.l-1, top:b.t-1, right:b.r+1, bottom:b.b+1 }, t.bg, rad(11));
                }
                let bg = if hot { mix(t.card, t.accent, 0.26) } else if enabled { mix(t.card, t.accent, 0.17) } else { t.side };
                shape(dc, rect(b), if enabled { t.accent } else { t.sep }, rad(12));
                shape(dc, RECT { left:b.l+1, top:b.t+1, right:b.r-1, bottom:b.b-1 }, bg, rad(10));
                let label_rect = RECT { left:b.l+p(5), top:b.t, right:b.r-p(5), bottom:b.b };
                text(dc, body, label, label_rect, if enabled { t.fg } else { t.dim }, DT_CENTER);
                if b.l - p(7) > r.left + p(14) {
                    text(dc, caption, &status, RECT { left:r.left+p(14), right:b.l-p(7), ..r }, t.dim, DT_LEFT);
                }
            }
        }
        _ => {}
    }
}

fn cache_image(dir: &Path, asset: &Asset) -> io::Result<PathBuf> {
    if !asset.full.starts_with(b"\xff\xd8\xff") || !asset.full.ends_with(b"\xff\xd9") {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid bundled JPEG"));
    }
    fs::create_dir_all(dir)?;
    // Retain the file Windows points to. Never overwrite an existing path, including from older editions.
    for suffix in 0..64 {
        let path = dir.join(if suffix == 0 { format!("{}.jpg", asset.id) } else { format!("{}-{suffix}.jpg", asset.id) });
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                file.write_all(asset.full)?;
                file.sync_all()?;
                return Ok(path);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                if fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && m.len() == asset.full.len() as u64) {
                    let mut previous = Vec::new();
                    if fs::File::open(&path).and_then(|f| f.take(asset.full.len() as u64 + 1).read_to_end(&mut previous)).is_ok()
                        && previous == asset.full {
                        return Ok(path);
                    }
                }
            }
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(io::ErrorKind::AlreadyExists, "wallpaper cache names already in use"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ApplyOutcome { Confirmed, Unverified }

fn confirmed_apply(
    state: GalleryState,
    assets: &[Asset],
    dir: &Path,
    allowed: impl Fn() -> io::Result<()>,
    set: impl FnOnce(&Path) -> io::Result<()>,
    verify: impl FnOnce(&Path) -> bool,
) -> io::Result<ApplyOutcome> {
    let asset = state.selection().and_then(|index| assets.get(index))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "select a wallpaper first"))?;
    allowed()?; // must be clear before creating even a cache directory
    let path = cache_image(dir, asset)?;
    allowed()?; // policy could have refreshed during extraction
    set(&path)?;
    Ok(if allowed().is_ok() && verify(&path) { ApplyOutcome::Confirmed } else { ApplyOutcome::Unverified })
}

pub(super) fn apply_selected() -> io::Result<ApplyOutcome> {
    if MATCHING.get() {
        let i=STATE.get().selection().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput,"select a wallpaper first"))?;
        let confirmed=theme_wallpaper::apply(i)?;
        if confirmed { STATE.update(|mut state| { state.pending=None; state }); }
        return Ok(if confirmed { ApplyOutcome::Confirmed } else { ApplyOutcome::Unverified });
    }
    let dir = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).filter(|p| p.is_absolute())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "local Windows profile unavailable"))?;
    let outcome = confirmed_apply(STATE.get(), ASSETS, &dir.join("ElevenRust").join("Wallpapers"),
        sys::check_builtin_wallpaper_policy, sys::set_wallpaper, sys::builtin_wallpaper_is_current)?;
    if outcome == ApplyOutcome::Confirmed { STATE.update(|mut state| { state.pending = None; state }); }
    Ok(outcome)
}

struct Thumbnail { bitmap: HBITMAP, width: i32, height: i32 }
impl Thumbnail {
    fn tinted(dc:HDC, index:usize, palette:Palette) -> Option<Self> {
        let pixels=theme_wallpaper::thumbnail_bgrx(index,palette)?;
        let (w,h)=theme_wallpaper::PREVIEW_SIZE;
        if pixels.len()!=(w*h) as usize { return None }
        unsafe {
            let info=BITMAPINFO{bmiHeader:BITMAPINFOHEADER{biSize:std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth:w as i32,biHeight:-(h as i32),biPlanes:1,biBitCount:32,biCompression:BI_RGB,
                ..std::mem::zeroed()},..std::mem::zeroed()};
            let bitmap=CreateDIBitmap(dc,&info.bmiHeader,CBM_INIT as u32,pixels.as_ptr().cast(),&info,DIB_RGB_COLORS);
            (!bitmap.is_null()).then_some(Self{bitmap,width:w as i32,height:h as i32})
        }
    }

    fn decode(jpg: &[u8]) -> Self {
        use windows::core::Interface;
        use windows::Win32::UI::Shell::SHCreateMemStream;
        use windows_sys::Win32::Graphics::GdiPlus::*;
        let (mut bitmap, mut w, mut h) = (null_mut(), 0, 0);
        unsafe {
            // Keep the stream alive until GDI+ has copied the pixels out and disposed the source.
            if let Some(stream) = SHCreateMemStream(Some(jpg)) {
                let mut img = null_mut();
                if GdipLoadImageFromStream(stream.as_raw(), &mut img) == Ok {
                    if GdipGetImageWidth(img, &mut w) == Ok && GdipGetImageHeight(img, &mut h) == Ok
                        && (1..=320).contains(&w) && (1..=180).contains(&h) {
                        GdipCreateHBITMAPFromBitmap(img.cast(), &mut bitmap, 0);
                    }
                    GdipDisposeImage(img);
                }
            }
        }
        Self { bitmap, width: w as i32, height: h as i32 }
    }
}

impl Drop for Thumbnail {
    fn drop(&mut self) {
        if !self.bitmap.is_null() { unsafe { DeleteObject(self.bitmap as _) }; }
    }
}

pub(super) unsafe fn draw_thumbnail(dc: HDC, area: RECT, corners: i32, index: usize, palette: Option<Palette>) {
    let Some(asset) = ASSETS.get(index) else { return };
    PREVIEWS.with_borrow_mut(|cache| {
        let entry=&mut cache[index];
        if entry.as_ref().is_none_or(|(cached,_)| *cached!=palette) {
            let thumb=palette.and_then(|p|Thumbnail::tinted(dc,index,p)).unwrap_or_else(||Thumbnail::decode(asset.thumbnail));
            *entry=Some((palette,thumb));
        }
        let Some((_,thumb))=entry.as_ref() else { return; };
        if thumb.bitmap.is_null() { return; }
        unsafe {
            let mem = CreateCompatibleDC(dc);
            if mem.is_null() { return; }
            let old = SelectObject(mem, thumb.bitmap as _);
            let saved = SaveDC(dc);
            if saved != 0 {
                let mask = CreateRoundRectRgn(area.left, area.top, area.right + 1, area.bottom + 1, corners, corners);
                if !mask.is_null() {
                    ExtSelectClipRgn(dc, mask, RGN_AND);
                    DeleteObject(mask as _);
                }
                SetStretchBltMode(dc, HALFTONE);
                let (x, y, w, h) = winrust_common::live_wallpaper::fill_crop(thumb.width, thumb.height,
                    area.right - area.left, area.bottom - area.top);
                StretchBlt(dc, area.left, area.top, area.right - area.left, area.bottom - area.top,
                    mem, x, y, w, h, SRCCOPY);
                RestoreDC(dc, saved);
            }
            SelectObject(mem, old);
            DeleteDC(mem);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn visible_tile_and_disabled_apply_use_the_last_painted_scroll_at_fractional_dpi() {
        let a = App { pages: vec![Page { title: String::new(), rows: rows() }], home: false, dpi: 132,
            scroll: 180, ..Default::default() };
        set_frame(&a, 1080, 800, 60); // scroll animation has not reached a.scroll
        let f = FRAME.get().unwrap();
        let first = f.tile(1).unwrap();
        assert_eq!(target_at(&a, first.l + 4, first.t + 7), Some(Some(Target::Tile(1))));
        let gap = first.r;
        assert_eq!(target_at(&a, gap, first.t + 7), Some(None));
        let apply = f.apply();
        assert_eq!(target_at(&a, apply.l + 4, apply.t + 4), Some(None));
        select(1); // only the draft, no Windows setter or extraction
        assert_eq!(target_at(&a, apply.l + 4, apply.t + 4), Some(Some(Target::Apply)));
    }

    #[test]
    fn cancelling_the_preview_resets_virtual_focus_without_closing_the_gallery() {
        select(4);
        FOCUS.set(Some(Target::Tile(4)));
        assert_eq!(STATE.get().selection(), Some(4));
        cancel_drafts();
        assert!(STATE.get().open);
        assert_eq!(STATE.get().selection(), None);
        assert_eq!(FOCUS.get(), None);
    }

    fn fixture_apply(state: GalleryState, assets: &[Asset], dir: &Path, set: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<ApplyOutcome> {
        confirmed_apply(state, assets, dir, || Ok(()), set, |_| true)
    }

    #[test]
    fn managed_or_unreadable_policy_blocks_before_any_extraction() {
        for kind in [io::ErrorKind::PermissionDenied, io::ErrorKind::InvalidData] {
            let dir = fixture();
            let state = GalleryState { open: true, pending: Some(0) };
            let error = confirmed_apply(state, ASSETS, &dir, || Err(kind.into()),
                |_| panic!("managed Windows policy must block SPI"), |_| panic!("readback before set")).unwrap_err();
            assert_eq!(error.kind(), kind);
            assert!(!dir.exists(), "no cache side effects");
        }
    }

    #[test]
    fn policy_refresh_during_extraction_blocks_before_spi() {
        let dir = fixture();
        let state = GalleryState { open: true, pending: Some(0) };
        let calls = Cell::new(0);
        let result = confirmed_apply(state, ASSETS, &dir, || {
            calls.set(calls.get() + 1);
            if calls.get() == 1 { Ok(()) } else { Err(io::ErrorKind::PermissionDenied.into()) }
        }, |_| panic!("no set after policy refresh"), |_| panic!("readback before set"));
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn policy_refresh_after_spi_never_confirms_change() {
        let dir = fixture();
        let state = GalleryState { open: true, pending: Some(0) };
        let calls = Cell::new(0);
        let outcome = confirmed_apply(state, ASSETS, &dir, || {
            calls.set(calls.get() + 1);
            if calls.get() < 3 { Ok(()) } else { Err(io::ErrorKind::PermissionDenied.into()) }
        }, |_| Ok(()), |_| panic!("newly managed wallpaper is not confirmed")).unwrap();
        assert_eq!(outcome, ApplyOutcome::Unverified);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn spi_acknowledgement_alone_is_not_a_verified_change() {
        let dir = fixture();
        let state = GalleryState { open: true, pending: Some(0) };
        let apply = |confirmed| confirmed_apply(state, ASSETS, &dir, || Ok(()), |_| Ok(()), |_| confirmed);
        assert_eq!(apply(false).unwrap(), ApplyOutcome::Unverified);
        assert_eq!(apply(true).unwrap(), ApplyOutcome::Confirmed);
        assert!(confirmed_apply(state, ASSETS, &dir, || Ok(()),
            |_| Err(io::ErrorKind::PermissionDenied.into()), |_| panic!("readback after rejected SPI")).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn wallpaper_follow_click_and_keyboard_save_off_in_an_isolated_profile() {
        const INPUT: &str = "ELEVENRUST_WALLPAPER_SWITCH_FIXTURE_INPUT";
        const TEST: &str = "gallery::tests::wallpaper_follow_click_and_keyboard_save_off_in_an_isolated_profile";
        if let Ok(input) = std::env::var(INPUT) {
            let base = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).canonicalize().unwrap();
            let profile = base.parent().unwrap();
            assert_eq!(fs::read_to_string(profile.join("fixture-marker")).unwrap(), TEST);
            for var in ["APPDATA","ProgramData"] {
                let path = PathBuf::from(std::env::var_os(var).unwrap()).canonicalize().unwrap();
                assert_ne!(path,base);
                assert_eq!(path.parent(),Some(profile));
            }
            assert_eq!(matches_theme(),Some(true));
            let mut pgs=pages();
            pgs[PERSONAL_PAGE].rows = vec![Row::Switch(wallpaper_copy::current().toggle.into(), matches_theme, Op::WallpaperColors)];
            pgs[PERSONAL_PAGE].rows.extend(rows());
            APP.with_borrow_mut(|a| *a=App { home:false, page:PERSONAL_PAGE, dpi:96, pages:pgs, ..App::default() });
            unsafe {
                // Hidden test window: no settings application, user desktop or wallpaper worker.
                let h=CreateWindowExW(0,wide("STATIC").as_ptr(),null(),WS_POPUP,0,0,820,640,
                    null_mut(),null_mut(),GetModuleHandleW(null()),null());
                assert!(!h.is_null());
                APP.with_borrow(|a| set_frame(a,820,640,0));
                match input.as_str() {
                    "mouse" => {
                        let (x,y)=(740,ROWS_TOP+ROW_H/2);
                        assert!(matches!(input::click(x,y,820),Some(Act::Do(Op::WallpaperColors))));
                        handlers::on_lbuttondown(h,((y as isize)<<16)|x as isize);
                    }
                    "keyboard" => {
                        FOCUS.set(Some(Target::Appearance(11)));
                        assert!(key(h,VK_TAB));
                        assert_eq!(FOCUS.get(),Some(Target::MatchTheme));
                        assert!(key(h,VK_SPACE));
                    }
                    _ => panic!("unknown fixture input"),
                }
                DestroyWindow(h);
            }
            assert_eq!(matches_theme(),Some(false));
            assert!(!theme_wallpaper::preference());
            let dir=base.join("ElevenRust").join("ThemeWallpapers");
            assert_eq!(fs::read_to_string(dir.join("match-theme-v1.txt")).unwrap(),"off");
            assert_eq!(fs::read_dir(dir).unwrap().count(),1,"no background or receipt created");
            return;
        }
        for input in ["mouse","keyboard"] {
            let profile=fixture();
            let local=profile.join("Local");
            let roaming=profile.join("Roaming");
            let data=profile.join("Data");
            fs::create_dir(&profile).unwrap();
            for path in [&local,&roaming,&data] { fs::create_dir(path).unwrap(); }
            let marker=profile.join("fixture-marker");
            fs::write(&marker,TEST).unwrap();
            let result=std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact",TEST,"--nocapture","--test-threads=1"])
                .env(INPUT,input).env("LOCALAPPDATA",&local).env("APPDATA",&roaming).env("ProgramData",&data)
                .output().unwrap();
            assert!(result.status.success() && String::from_utf8_lossy(&result.stdout).contains("1 passed"),
                "{input}: {}
{}",String::from_utf8_lossy(&result.stdout),String::from_utf8_lossy(&result.stderr));
            let product=local.join("ElevenRust");
            let dir=product.join("ThemeWallpapers");
            fs::remove_file(dir.join("match-theme-v1.txt")).unwrap();
            for path in [&dir,&product,&local,&roaming,&data] { fs::remove_dir(path).unwrap(); }
            fs::remove_file(marker).unwrap();
            fs::remove_dir(profile).unwrap();
        }
    }

    fn fixture() -> PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!("elevenrust-gallery-{}-{}-{seq}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()))
    }

    #[test]
    fn embedded_catalog_covers_all_ids_with_named_jpeg_pairs() {
        let entries = catalog().expect("strictly match the packaged gallery TSV");
        assert_eq!(entries.len(), 6);
        for asset in ASSETS {
            assert!(asset.full.starts_with(b"\xff\xd8\xff") && asset.full.ends_with(b"\xff\xd9"), "full {}", asset.id);
            assert!(asset.thumbnail.starts_with(b"\xff\xd8\xff") && asset.thumbnail.ends_with(b"\xff\xd9"), "thumbnail {}", asset.id);
        }
    }
    // Manual performance probe: same GDI painting path as the gallery, without opening a window.
    #[test]
    #[ignore = "local cold-paint timing; no fixed CI threshold"]
    fn benchmark_cold_six_gallery_tiles() {
        use windows_sys::Win32::Graphics::GdiPlus::*;
        unsafe {
            let mut token=0;
            let startup=GdiplusStartupInput{GdiplusVersion:1,..std::mem::zeroed()};
            assert_eq!(GdiplusStartup(&mut token,&startup,null_mut()),Ok);
            let dc=CreateCompatibleDC(null_mut());
            let info=BITMAPINFO{bmiHeader:BITMAPINFOHEADER{biSize:40,biWidth:320,biHeight:-180,
                biPlanes:1,biBitCount:32,biCompression:BI_RGB,..std::mem::zeroed()},..std::mem::zeroed()};
            let mut bits=null_mut();
            let target=CreateDIBSection(dc,&info,DIB_RGB_COLORS,&mut bits,null_mut(),0);
            assert!(!dc.is_null()&&!target.is_null());
            let prev=SelectObject(dc,target as _);
            let mut times=Vec::new();
            for _ in 0..21 {
                PREVIEWS.with_borrow_mut(|c| c.fill_with(||None));
                let start=std::time::Instant::now();
                for index in 0..ASSETS.len() {
                    draw_thumbnail(dc, RECT{left:0,top:0,right:320,bottom:180},8,index,
                        Some(Palette::new(0xf08030,0x141414)));
                }
                GdiFlush();
                times.push(start.elapsed().as_micros());
            }
            assert_ne!(GetPixel(dc,160,90),0);
            PREVIEWS.with_borrow_mut(|c| c.fill_with(||None));
            SelectObject(dc,prev); DeleteObject(target as _); DeleteDC(dc); GdiplusShutdown(token);
            times.sort_unstable();
            println!("cold-six-gallery-us median={} p95={} samples={}",times[10],times[19],times.len());
        }
    }

    #[test]
    fn windows_decodes_every_bundled_thumbnail_in_memory() {
        use windows_sys::Win32::Graphics::GdiPlus::*;
        unsafe {
            let mut token = 0;
            let mut startup: GdiplusStartupInput = std::mem::zeroed();
            startup.GdiplusVersion = 1;
            assert_eq!(GdiplusStartup(&mut token, &startup, null_mut()), Ok);
            for asset in ASSETS {
                let thumbnail = Thumbnail::decode(asset.thumbnail);
                assert!(!thumbnail.bitmap.is_null(), "thumbnail {}", asset.id);
                assert_eq!((thumbnail.width, thumbnail.height), (320, 180), "thumbnail {}", asset.id);
            }
            GdiplusShutdown(token);
        }
    }

    #[test]
    fn manifest_rejects_missing_or_duplicate_entries() {
        assert!(parse_manifest("01\tAurora\tSpace").is_none());
        assert!(parse_manifest(&format!("{MANIFEST}\n01\tShadow\tNature")).is_none());
    }
    #[test]
    fn opening_and_selecting_do_not_apply_or_extract() {
        let dir = fixture();
        let mut state = GalleryState::default();
        state.select(0);
        assert!(fixture_apply(state, ASSETS, &dir, |_| panic!("apply before opening")).is_err());
        state.toggle();
        assert!(fixture_apply(state, ASSETS, &dir, |_| panic!("apply without selection")).is_err());
        state.select(1);
        assert_eq!(state.selection(), Some(1));
        assert!(!dir.exists());
        state.toggle();
        assert!(fixture_apply(state, ASSETS, &dir, |_| panic!("apply after collapse")).is_err());
        assert!(!dir.exists());
    }
    #[test]
    fn explicit_apply_extracts_only_the_selected_image_without_overwriting() {
        let dir = fixture();
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("02.jpg"), b"foreign").unwrap();
        let bytes = b"\xff\xd8\xff fixture 02 \xff\xd9";
        let test_assets = [
            Asset { id: "01", full: b"not selected", thumbnail: b"" },
            Asset { id: "02", full: bytes, thumbnail: b"not the original" },
        ];
        let state = GalleryState { open: true, pending: Some(1) };
        for _ in 0..2 {
            fixture_apply(state, &test_assets, &dir, |file| {
                assert_eq!(file.file_name().unwrap(), "02-1.jpg");
                assert_eq!(fs::read(file).unwrap(), bytes);
                Ok(())
            }).unwrap();
        }
        assert_eq!(fs::read(dir.join("02.jpg")).unwrap(), b"foreign");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn invalid_or_unwritable_cache_never_reaches_windows_setter() {
        let dir = fixture();
        fs::write(&dir, b"not a directory").unwrap();
        let state = GalleryState { open: true, pending: Some(0) };
        assert!(fixture_apply(state, ASSETS, &dir, |_| panic!("applying from invalid cache")).is_err());
        assert_eq!(fs::read(&dir).unwrap(), b"not a directory");
        fs::remove_file(&dir).unwrap();
    }
}

pub(super) fn set_appearance_focus(i: usize) { FOCUS.set(Some(Target::Appearance(i))); }

pub(super) unsafe fn focus_appearance(hwnd: HWND, i: usize) {
    let target = Target::Appearance(i);
    FOCUS.set(Some(target));
    unsafe { reveal(hwnd,target); appearance_editor::focus(hwnd,i); InvalidateRect(hwnd,null(),0); }
}
