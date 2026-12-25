//! Per-user WinRust appearance. The Windows' choices are observed, never changed.
use super::{Pal, Style, rgb};
use std::{io, path::PathBuf, sync::{LazyLock, Mutex}};

const FILE: &str = "appearance.txt";
const WINDOWS_BLUE: u32 = rgb(0, 120, 212);

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum AppearanceMode {
    #[default]
    System,
    Light,
    Dark,
    /// Preserve the selected preset or its Windows light/dark pair; change only the accent.
    Theme,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Appearance {
    pub mode: AppearanceMode,
    /// COLORREF; None inherits the accent of the current mode or preset.
    pub accent: Option<u32>,
}

/// A six-digit RGB accent, stored in the same COLORREF byte order used by a palette.
pub fn parse_accent(text: &str) -> Option<u32> {
    let hex = text.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) { return None }
    Some(argb_to_colorref(u32::from_str_radix(hex, 16).ok()?))
}

pub fn format_accent(color: u32) -> String {
    format!("#{:02X}{:02X}{:02X}", color & 255, (color >> 8) & 255, (color >> 16) & 255)
}

fn argb_to_colorref(argb: u32) -> u32 {
    rgb((argb >> 16) as u8, (argb >> 8) as u8, argb as u8)
}

fn style_for(mode: AppearanceMode, windows_light: bool) -> Option<Style> {
    match mode {
        AppearanceMode::Theme => None,
        AppearanceMode::Light => Some(Style::Win11Light),
        AppearanceMode::Dark => Some(Style::Win11Dark),
        AppearanceMode::System => Some(if windows_light { Style::Win11Light } else { Style::Win11Dark }),
    }
}

impl Appearance {
    fn parse(text: &str) -> Option<Self> {
        let mut mode = None;
        let mut accent = None;
        for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
            let (k, v) = line.split_once('=')?;
            match k {
                "mode" if mode.is_none() => mode = Some(match v {
                    "system" => AppearanceMode::System,
                    "light" => AppearanceMode::Light,
                    "dark" => AppearanceMode::Dark,
                    "theme" => AppearanceMode::Theme,
                    _ => return None,
                }),
                "accent" if accent.is_none() => accent = Some(parse_accent(v)?),
                _ => return None,
            }
        }
        Some(Self { mode: mode?, accent })
    }

    fn text(self) -> io::Result<String> {
        let mode = match self.mode {
            AppearanceMode::System => "system",
            AppearanceMode::Light => "light",
            AppearanceMode::Dark => "dark",
            AppearanceMode::Theme => "theme",
        };
        let mut text = format!("mode={mode}\n");
        if let Some(c) = self.accent {
            if c > 0xFFFFFF { return Err(io::Error::new(io::ErrorKind::InvalidInput, "Expected a 24-bit accent color (#RRGGBB)")) }
            text.push_str(&format!("accent={}\n", format_accent(c)));
        }
        Ok(text)
    }
}

fn dir() -> Option<PathBuf> {
    let base = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    base.is_absolute().then(|| base.join("WinRust"))
}

const LAYOUT_FILE: &str = "bar-layout-v1.txt";
fn layout_code(style: Style) -> Option<&'static str> {
    match style { Style::Normal => Some("standard"), Style::Dock => Some("floating"), Style::Tiling => Some("top-strip"), _ => None }
}
fn read_layout() -> Option<Style> {
    use std::io::Read;
    let mut text = String::new();
    std::fs::File::open(dir()?.join(LAYOUT_FILE)).ok()?.take(32).read_to_string(&mut text).ok()?;
    [Style::Normal,Style::Dock,Style::Tiling].into_iter().find(|&s| layout_code(s) == Some(text.trim()))
}
/// Only explicit per-user placement, without reinterpreting a saved preset.
pub fn layout_override() -> Option<Style> { state().layout }
/// Store only an explicit per-user rail layout; leave the old preset, mode/accent and side untouched.
pub fn try_set_layout_style(style: Style) -> io::Result<()> {
    let code = layout_code(style).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Invalid bar layout"))?;
    let dir = dir().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "LOCALAPPDATA"))?;
    super::write_atomic(&dir, LAYOUT_FILE, code)?;
    reload();
    super::broadcast();
    Ok(())
}

fn read_in(dir: PathBuf) -> Option<Appearance> {
    use std::io::Read;
    let mut text = String::new();
    std::fs::File::open(dir.join(FILE)).ok()?.take(1025).read_to_string(&mut text).ok()?;
    if text.len() > 1024 { return None }
    Appearance::parse(&text)
}

fn read_system_accent() -> u32 {
    use windows_sys::Win32::Graphics::Dwm::DwmGetColorizationColor;
    let (mut argb, mut opaque) = (0, 0);
    if unsafe { DwmGetColorizationColor(&mut argb, &mut opaque) } == 0 { argb_to_colorref(argb) }
    else { WINDOWS_BLUE }
}

fn legacy_style_recorded() -> bool {
    let Some(dir) = super::data_dir() else { return true };
    ["style.txt", "colors.txt"].into_iter().any(|name| dir.join(name).try_exists().unwrap_or(true))
        || super::windows_looks::legacy_pair_recorded()
}

#[derive(Clone, Copy)]
struct State {
    selected: Option<Appearance>,
    accent: u32,
    light: bool,
    preview: bool,
    legacy: bool,
    layout: Option<Style>,
}

impl State {
    fn read() -> Self {
        Self {
            selected: dir().and_then(read_in),
            accent: read_system_accent(),
            light: super::windows_looks::windows_is_light(),
            preview: std::env::var_os("WINRUST_STYLE").is_some(),
            legacy: legacy_style_recorded(),
            layout: read_layout(),
        }
    }
    fn active(self) -> Option<Appearance> {
        if self.preview { None } else { self.selected }
    }
    fn fresh_style(self) -> Option<Style> {
        if !self.legacy && !self.preview { style_for(AppearanceMode::System, self.light) } else { None }
    }
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| Mutex::new(State::read()));

fn state() -> State { *STATE.lock().unwrap() }

/// The explicit editor choice, None when the old style and named-look selection still control the appearance.
pub fn appearance() -> Option<Appearance> { state().selected }

/// The observed Windows accent, or Windows blue if DWM cannot supply one. Does not query DWM as a window repaints.
pub fn system_accent() -> u32 { state().accent }

/// Old presets supply only polarity and the chosen hue. Their files stay untouched;
/// layout, wallpaper, opacity and unrelated settings are not part of the conversion.
fn resolve(value: Option<Appearance>, observed: State) -> (Style, u32) {
    let value = value.unwrap_or(Appearance {
        mode: if observed.legacy || observed.preview { AppearanceMode::Theme } else { AppearanceMode::System },
        accent: None,
    });
    if let Some(style) = style_for(value.mode, observed.light) {
        return (style, value.accent.unwrap_or(observed.accent));
    }
    let look = super::windows_looks::active();
    let legacy = super::inherited_style(look);
    let raw = value.accent.or_else(|| legacy_accent(legacy, look)).unwrap_or(observed.accent);
    let style = if legacy.light() { Style::Win11Light } else { Style::Win11Dark };
    (style, raw)
}

fn legacy_accent(legacy: Style, look: Option<super::windows_looks::Look>) -> Option<u32> {
    let old = look.map_or_else(|| super::legacy_colors()[4], |t| t.colors[4]);
    if old != u32::MAX { Some(old) } else if matches!(legacy, Style::Normal | Style::Win11Light | Style::Win11Dark) {
        None
    } else { Some(super::palette_for(legacy).accent) }
}

static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
pub(super) fn invalidate() { GENERATION.fetch_add(1, std::sync::atomic::Ordering::Release); }

pub(super) fn tokens() -> (Style, u32, Pal) {
    type Entry = (u64, std::time::Instant, (Style, u32, Pal));
    thread_local! { static CACHE: std::cell::Cell<Option<Entry>> = const { std::cell::Cell::new(None) }; }
    let generation = GENERATION.load(std::sync::atomic::Ordering::Acquire);
    CACHE.with(|cache| {
        if let Some((g, t, entry)) = cache.get() {
            if g == generation && t.elapsed().as_millis() < 1000 { return entry }
        }
        let observed = state();
        let (style, raw) = resolve(observed.active(), observed);
        let entry = (style, raw, super::tonal_palette(style.light(), raw));
        cache.set(Some((generation, std::time::Instant::now(), entry)));
        entry
    })
}

/// Exact unadjusted COLORREF for swatches, editing and theme-aware artwork.
pub fn effective_accent() -> u32 { tokens().1 }

/// Selecting a new mode preserves a legacy hue. No files change merely by reading this.
pub fn editor_appearance() -> Appearance {
    let observed = state();
    if let Some(value) = observed.selected {
        if value.mode != AppearanceMode::Theme { return value }
    } else if !observed.legacy { return Appearance::default() }
    let (style, _) = resolve(observed.selected, observed);
    let look = super::windows_looks::active();
    Appearance {
        mode: if style.light() { AppearanceMode::Light } else { AppearanceMode::Dark },
        accent: observed.selected.and_then(|v| v.accent).or_else(|| legacy_accent(super::inherited_style(look), look)),
    }
}

pub fn preview_appearance(value: Appearance) -> Pal {
    let (style, raw) = resolve(Some(value), state());
    super::tonal_palette(style.light(), raw)
}

pub fn try_set_appearance(value: Appearance) -> io::Result<()> {
    try_set_appearance_notifying(value, super::broadcast)
}

/// Persist the same per-user choice with a caller-owned paint notification. This
/// lets an isolated native fixture address only its test HWNDs, never the desktop.
pub fn try_set_appearance_notifying(value: Appearance, notify: impl FnOnce()) -> io::Result<()> {
    let text = value.text()?;
    let dir = dir().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "LOCALAPPDATA"))?;
    super::write_atomic(&dir, FILE, &text)?;
    reload();
    notify();
    Ok(())
}

/// Forget only the editor's own file. This does not change Windows or overwrite the previous named look.
pub fn try_reset_appearance() -> io::Result<()> {
    clear()?;
    super::broadcast();
    Ok(())
}

pub(super) fn clear() -> io::Result<()> {
    if let Some(dir) = dir() {
        match std::fs::remove_file(dir.join(FILE)) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    reload();
    Ok(())
}

/// For a host toolkit or higher-integrity window that cannot receive the normal
/// broadcast. Only reads the current user's preference; never changes Windows.
pub fn refresh_user_appearance() -> bool {
    let next = dir().and_then(read_in);
    let mut state = STATE.lock().unwrap();
    if state.selected == next { return false }
    state.selected = next;
    invalidate();
    true
}

pub(super) fn reload() {
    *STATE.lock().unwrap() = State::read();
    invalidate();
}

/// Call only from the existing Windows appearance notification path; no new timer or polling.
pub(super) fn refresh_windows(light: bool) -> bool {
    let mut state = STATE.lock().unwrap();
    let accent = read_system_accent();
    let selected = state.active();
    let follows_mode = selected.is_some_and(|config| config.mode == AppearanceMode::System)
        || (selected.is_none_or(|config| config.mode == AppearanceMode::Theme) && state.fresh_style().is_some());
    let changed = !state.preview && ((state.accent != accent && selected.is_none_or(|config| config.accent.is_none()))
        || (state.light != light && follows_mode));
    (state.accent, state.light) = (accent, light);
    changed
}

/// Use the native mode only for an actually fresh setup, not a previously selected preset.
pub(super) fn fresh_style() -> Option<Style> { state().fresh_style() }

pub(super) fn style_override() -> Option<Style> {
    let observed = state();
    observed.active().and_then(|p| style_for(p.mode, observed.light))
}

pub(super) fn ink_on(color: u32) -> u32 {
    super::tonal::opposite_ink(color)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_is_rgb_and_uses_colorref_in_memory() {
        assert_eq!(parse_accent("#09b6E4"), Some(rgb(0x09, 0xb6, 0xe4)));
        assert_eq!(format_accent(rgb(0x09, 0xb6, 0xe4)), "#09B6E4");
        for bad in ["09b6E4", "#abc", "#-01234", "#0123456", "#+12345", "#ffx000", "#１２３４５６", "#fF0000 #x"] {
            assert_eq!(parse_accent(bad), None, "{bad}");
        }
    }

    #[test]
    fn windows_argb_drops_alpha_without_swapping_red_and_blue() {
        assert_eq!(argb_to_colorref(0xbe09b6e4), rgb(0x09, 0xb6, 0xe4));
        assert_eq!(argb_to_colorref(0x0090ab1f), rgb(0x90, 0xab, 0x1f));
    }

    #[test]
    fn forced_light_and_dark_ignore_system_polarity() {
        assert_eq!(style_for(AppearanceMode::System, true), Some(Style::Win11Light));
        assert_eq!(style_for(AppearanceMode::System, false), Some(Style::Win11Dark));
        assert_eq!(style_for(AppearanceMode::Light, false), Some(Style::Win11Light));
        assert_eq!(style_for(AppearanceMode::Dark, true), Some(Style::Win11Dark));
    }

    #[test]
    fn parses_one_atomic_pair_and_rejects_corruption() {
        for a in [Appearance::default(), Appearance { mode: AppearanceMode::Dark, accent: Some(0) }] {
            assert_eq!(Appearance::parse(&a.text().unwrap()), Some(a));
        }
        for bad in ["", "accent=#000000", "mode=dark\nmode=light", "mode=dark\naccent=#000000\naccent=#FFFFFF",
                    "mode=light\naccent=broken", "mode=Auto", "mode=system\nother=1"] {
            assert!(Appearance::parse(bad).is_none(), "{bad}");
        }
        assert!(Appearance { mode: AppearanceMode::System, accent: Some(0xFF00_FFFF) }.text().is_err());
    }

    #[test]
    fn fresh_default_uses_windows_mode_without_moving_explicit_looks() {
        let mut s = State { selected: None, accent: WINDOWS_BLUE, light: true, preview: false, legacy: false, layout: None };
        assert_eq!(s.fresh_style(), Some(Style::Win11Light));
        s.light = false;
        assert_eq!(s.fresh_style(), Some(Style::Win11Dark));
        assert_eq!(State { legacy: true, ..s }.fresh_style(), None);
        assert_eq!(State { preview: true, ..s }.fresh_style(), None);
        assert_eq!(State { selected: Some(Appearance::default()), ..s }.fresh_style(), Some(Style::Win11Dark));
        assert_eq!(style_for(AppearanceMode::Theme, true), None);
    }

    #[test]
    fn named_theme_surfaces_and_accent_use_one_preview_and_apply_cascade() {
        use std::{fs, process::Command};
        use super::super::{pal, style, Theme, is_saved_change, msg};
        const CHILD: &str = "ELEVENRUST_THEME_CASCADE_FIXTURE";
        if std::env::var_os(CHILD).is_none() {
            let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
            let root = std::env::temp_dir().join(format!("elevenrust-theme-{}-{stamp}", std::process::id()));
            let shared = root.join("data").join("WinRust");
            let user = root.join("user").join("WinRust");
            fs::create_dir_all(&shared).unwrap();
            fs::create_dir_all(&user).unwrap();
            fs::write(shared.join("themes.txt"), "Slate\truby\t85\tbg=14283c;text=efe7dc;accent=007d66;\n").unwrap();
            fs::write(shared.join("windows-looks.txt"), "light=Slate\ndark=Slate\n").unwrap();
            let result = Command::new(std::env::current_exe().unwrap())
                .args(["style::appearance::tests::named_theme_surfaces_and_accent_use_one_preview_and_apply_cascade", "--exact", "--nocapture"])
                .env(CHILD, &root).env("ProgramData", root.join("data")).env("LOCALAPPDATA", root.join("user"))
                .env_remove("WINRUST_STYLE").output().unwrap();
            let _ = fs::remove_file(user.join("appearance.txt"));
            let _ = fs::remove_file(user.join(LAYOUT_FILE));
            let _ = fs::remove_file(shared.join("style.txt"));
            let _ = fs::remove_file(shared.join("floating.txt"));
            let _ = fs::remove_file(shared.join("themes.txt"));
            let _ = fs::remove_file(shared.join("windows-looks.txt"));
            for p in [user, shared, root.join("user"), root.join("data"), root] { let _ = fs::remove_dir(p); }
            assert!(result.status.success(), "{}\n{}", String::from_utf8_lossy(&result.stdout), String::from_utf8_lossy(&result.stderr));
            return;
        }
        let root = PathBuf::from(std::env::var_os(CHILD).unwrap());
        assert!(root.starts_with(std::env::temp_dir()) && root.file_name().is_some_and(|n| n.to_string_lossy().starts_with("elevenrust-theme-")));
        assert_eq!(std::env::var_os("LOCALAPPDATA").map(PathBuf::from), Some(root.join("user")));
        let file = root.join("user").join("WinRust").join("appearance.txt");
        let load = |a: Appearance| {
            fs::write(&file, a.text().unwrap()).unwrap(); // no broadcast or writes outside the fixture
            super::super::reload();
        };
        let initial = editor_appearance();
        let raw = rgb(0, 125, 102);
        assert_eq!(initial, Appearance { mode: AppearanceMode::Dark, accent: Some(raw) });
        assert_eq!(style(), Style::Win11Dark);
        assert_eq!(super::super::layout_style(), Style::Ruby);
        let colors = |p: Pal| (p.bg, p.text, p.accent);
        assert_eq!(colors(pal()), colors(super::super::tonal_palette(false, raw)));
        assert_eq!(effective_accent(), raw);
        assert_eq!(colors(pal()), colors(preview_appearance(initial)));
        assert!(!file.exists(), "read-only migration must not overwrite the previous profile");
        let red = rgb(199, 46, 64);
        let draft = Appearance { accent: Some(red), ..initial };
        let overlay = colors(preview_appearance(draft));
        assert_ne!(colors(pal()), overlay, "preview cannot modify live paint");
        load(draft);
        assert_eq!(colors(pal()), overlay);
        assert_eq!(effective_accent(), red);
        assert_eq!(Theme::current("Saved with accent").colors[4], red);
        let light = Appearance { mode: AppearanceMode::Light, accent: None };
        let peek = colors(preview_appearance(light));
        load(light);
        assert_eq!(colors(pal()), peek);
        assert_eq!(effective_accent(), system_accent());
        assert_eq!(super::super::layout_style(), Style::Ruby);
        load(initial);
        assert_eq!(effective_accent(), raw);
        // Existing gallery selections are modernized in memory, never overwriting the
        // old choice or its independent geometry. Exercise every prior preset.
        let shared = root.join("data/WinRust");
        fs::remove_file(&file).unwrap();
        fs::remove_file(shared.join("windows-looks.txt")).unwrap();
        fs::write(shared.join("floating.txt"), "1").unwrap();
        for legacy in super::super::ALL {
            fs::write(shared.join("style.txt"), legacy.name()).unwrap();
            super::super::reload();
            assert_eq!(super::super::layout_style(), legacy);
            let next = if legacy.light() { Style::Win11Light } else { Style::Win11Dark };
            assert_eq!(style(), next);
            assert_eq!(colors(pal()), colors(preview_appearance(editor_appearance())));
            assert!(!file.exists());
            assert!(super::super::floating());
            assert_eq!(fs::read_to_string(shared.join("style.txt")).unwrap(), legacy.name());
        }
        let existing = fs::read(shared.join("style.txt")).unwrap();
        let selected_hue = effective_accent();
        fs::write(root.join("user/WinRust").join(LAYOUT_FILE), layout_code(Style::Normal).unwrap()).unwrap();
        super::super::reload();
        assert_eq!(super::super::layout_style(), Style::Normal);
        assert_eq!(effective_accent(), selected_hue);
        assert_eq!(fs::read(shared.join("style.txt")).unwrap(), existing);
        assert!(layout_code(Style::Win98).is_none());
        assert!(is_saved_change(msg(), 0, 0));
        assert!(!is_saved_change(msg(), 1, 0) && !is_saved_change(msg(), 0, 1));
    }

    #[test]
    fn accent_ink_is_readable_on_dark_and_pale_colors() {
        assert_eq!(ink_on(rgb(0, 0, 0)), rgb(255, 255, 255));
        assert_eq!(ink_on(rgb(255, 255, 255)), rgb(0, 0, 0));
        assert_eq!(ink_on(rgb(255, 208, 35)), rgb(0, 0, 0));
    }
}
