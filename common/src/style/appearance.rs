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
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Appearance {
    pub mode: AppearanceMode,
    /// COLORREF; None follows the current Windows accent.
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

fn style_for(mode: AppearanceMode, windows_light: bool) -> Style {
    if mode == AppearanceMode::Light || (mode == AppearanceMode::System && windows_light) { Style::Win11Light }
    else { Style::Win11Dark }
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
}

impl State {
    fn read() -> Self {
        Self {
            selected: dir().and_then(read_in),
            accent: read_system_accent(),
            light: super::windows_looks::windows_is_light(),
            preview: std::env::var_os("WINRUST_STYLE").is_some(),
            legacy: legacy_style_recorded(),
        }
    }
    fn active(self) -> Option<Appearance> {
        if self.preview { None } else { self.selected }
    }
    fn fresh_style(self) -> Option<Style> {
        (!self.legacy && !self.preview && self.selected.is_none()).then(|| style_for(AppearanceMode::System, self.light))
    }
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| Mutex::new(State::read()));

fn state() -> State { *STATE.lock().unwrap() }

/// The explicit editor choice, None when the old style and named-look selection still control the appearance.
pub fn appearance() -> Option<Appearance> { state().selected }

/// The observed Windows accent, or Windows blue if DWM cannot supply one. Does not query DWM as a window repaints.
pub fn system_accent() -> u32 { state().accent }

/// Compute the editor's proposed colors without writing anything or changing other WinRust windows.
pub fn preview_appearance(value: Appearance) -> Pal {
    let observed = state();
    let mut pal = *super::palette_for(style_for(value.mode, observed.light));
    pal.accent = value.accent.filter(|&c| c <= 0xFFFFFF).unwrap_or(observed.accent);
    pal
}

pub fn try_set_appearance(value: Appearance) -> io::Result<()> {
    let text = value.text()?;
    let dir = dir().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "LOCALAPPDATA"))?;
    super::write_atomic(&dir, FILE, &text)?;
    reload();
    super::broadcast();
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

pub(super) fn reload() {
    *STATE.lock().unwrap() = State::read();
}

/// Call only from the existing Windows appearance notification path; no new timer or polling.
pub(super) fn refresh_windows() -> bool {
    let mut state = STATE.lock().unwrap();
    let accent = read_system_accent();
    let light = super::windows_looks::windows_is_light();
    let selected = state.active();
    let changed = !state.preview && ((state.accent != accent && selected.is_none_or(|config| config.accent.is_none()))
        || (state.light != light && (state.fresh_style().is_some() || selected.is_some_and(|config| config.mode == AppearanceMode::System))));
    (state.accent, state.light) = (accent, light);
    changed
}

/// Use the native mode only for an actually fresh setup, not a previously selected preset.
pub(super) fn fresh_style() -> Option<Style> { state().fresh_style() }

pub(super) fn style_override() -> Option<Style> {
    let observed = state();
    observed.active().map(|p| style_for(p.mode, observed.light))
}

fn resolved_accent(style: Style, palette_accent: u32, observed: State) -> u32 {
    if observed.preview { return palette_accent }
    if let Some(a) = observed.active() { return a.accent.unwrap_or(observed.accent) }
    if palette_accent == u32::MAX && matches!(style, Style::Normal | Style::Win11Light | Style::Win11Dark) {
        observed.accent
    } else {
        palette_accent
    }
}

pub(super) fn palette_accent(style: Style, existing_override: u32) -> u32 {
    resolved_accent(style, existing_override, state())
}

pub(super) fn ink_on(color: u32) -> u32 {
    let linear = |n: u32| {
        let n = n as f32 / 255.0;
        if n <= 0.04045 { n / 12.92 } else { ((n + 0.055) / 1.055).powf(2.4) }
    };
    let lum = 0.2126 * linear(color & 255) + 0.7152 * linear((color >> 8) & 255) + 0.0722 * linear((color >> 16) & 255);
    if lum > 0.179 { rgb(0, 0, 0) } else { rgb(255, 255, 255) }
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
        assert_eq!(style_for(AppearanceMode::System, true), Style::Win11Light);
        assert_eq!(style_for(AppearanceMode::System, false), Style::Win11Dark);
        assert_eq!(style_for(AppearanceMode::Light, false), Style::Win11Light);
        assert_eq!(style_for(AppearanceMode::Dark, true), Style::Win11Dark);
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
    fn windows_accents_apply_to_both_base_palettes_and_allow_custom_and_legacy_presets() {
        let mut s = State { selected: None, accent: rgb(20, 140, 50), light: true, preview: false, legacy: false };
        for style in [Style::Normal, Style::Win11Light, Style::Win11Dark] {
            assert_eq!(resolved_accent(style, u32::MAX, s), s.accent);
            assert_eq!(resolved_accent(style, 1, s), 1); // old theme's explicit accent
        }
        assert_eq!(resolved_accent(Style::Ruby, u32::MAX, s), u32::MAX);
        s.selected = Some(Appearance { mode: AppearanceMode::Dark, accent: None });
        assert_eq!(resolved_accent(Style::Win11Dark, 1, s), s.accent);
        s.selected.as_mut().unwrap().accent = Some(0);
        assert_eq!(resolved_accent(Style::Win11Dark, 1, s), 0); // black is not absence
        s.preview = true;
        assert_eq!(resolved_accent(Style::Normal, 1, s), 1);
    }

    #[test]
    fn fresh_default_uses_windows_mode_without_moving_explicit_looks() {
        let mut s = State { selected: None, accent: WINDOWS_BLUE, light: true, preview: false, legacy: false };
        assert_eq!(s.fresh_style(), Some(Style::Win11Light));
        s.light = false;
        assert_eq!(s.fresh_style(), Some(Style::Win11Dark));
        assert_eq!(State { legacy: true, ..s }.fresh_style(), None);
        assert_eq!(State { preview: true, ..s }.fresh_style(), None);
        assert_eq!(State { selected: Some(Appearance::default()), ..s }.fresh_style(), None);
    }

    #[test]
    fn accent_ink_is_readable_on_dark_and_pale_colors() {
        assert_eq!(ink_on(rgb(0, 0, 0)), rgb(255, 255, 255));
        assert_eq!(ink_on(rgb(255, 255, 255)), rgb(0, 0, 0));
        assert_eq!(ink_on(rgb(255, 208, 35)), rgb(0, 0, 0));
    }
}
