//! Accessible accent-derived application surfaces. Colors are Win32 COLORREFs.
use super::{Pal, mix, rgb};

const WHITE: u32 = 0xffffff;

fn luminance(c: u32) -> f64 {
    fn linear(v: u32) -> f64 {
        let v = (v & 255) as f64 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    }
    0.2126 * linear(c) + 0.7152 * linear(c >> 8) + 0.0722 * linear(c >> 16)
}
fn ratio(a: f64, b: f64) -> f64 { (a.max(b) + 0.05) / (a.min(b) + 0.05) }

#[cfg(test)]
fn contrast(a: u32, b: u32) -> f64 { ratio(luminance(a), luminance(b)) }

/// Keep the raw hue when readable, otherwise use the nearest 1/32 step toward the
/// high-contrast endpoint. Checking the worst interaction surface covers base fills too.
fn ink(raw: u32, toward: u32, surface: u32) -> u32 {
    let bg = luminance(surface);
    if ratio(luminance(raw), bg) >= 4.52 { return raw }
    let at = |n: i32| mix(raw, toward, n as f32 / 32.0);
    let (mut lo, mut hi) = (0, 32);
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if ratio(luminance(at(mid)), bg) >= 4.52 { hi = mid } else { lo = mid }
    }
    at(hi)
}

pub(super) fn opposite_ink(color: u32) -> u32 {
    let l = luminance(color);
    if ratio(l, 0.0) >= ratio(l, 1.0) { 0 } else { WHITE }
}

impl Pal {
    fn bright_canvas(self) -> bool { (self.text & 255) < (self.bg & 255) }
    /// A raised card, still carrying the canvas hue instead of turning pure white.
    pub fn card(self) -> u32 {
        if self.bright_canvas() { mix(self.bg, WHITE, 0.46) } else { mix(self.bg, WHITE, 0.047) }
    }
    /// Text or glyphs with independent semantic hues, e.g. success/error status.
    pub fn readable(self, raw: u32) -> u32 {
        ink(raw, if self.bright_canvas() { 0 } else { WHITE }, self.active)
    }
    /// A recessed field. White/black endpoints are never used as the whole fill.
    pub fn input(self) -> u32 {
        if self.bright_canvas() { mix(self.bg, WHITE, 0.18) } else { mix(self.bg, 0, 0.24) }
    }
}

/// The only source of first-party UI colors. COLORREF is BGR in memory; raw is never
/// written back after contrast adaptation. Data, image pixels and system UI keep their colors.
pub fn tonal_palette(light: bool, raw: u32) -> Pal {
    let raw = raw & WHITE;
    let (bg, hover, active, line, text, muted, towards) = if light {
        (mix(rgb(244,245,247), raw, 0.11), mix(rgb(227,230,235), raw, 0.14),
         mix(rgb(217,220,226), raw, 0.21), mix(rgb(193,197,206), raw, 0.20),
         rgb(26,29,35), rgb(69,75,87), 0)
    } else {
        (mix(rgb(23,25,31), raw, 0.12), mix(rgb(39,42,50), raw, 0.16),
         mix(rgb(48,51,60), raw, 0.22), mix(rgb(64,68,78), raw, 0.20),
         rgb(245,247,251), rgb(191,197,207), WHITE)
    };
    Pal { bg, line, hover, active, text, dim: ink(muted, towards, active), accent: ink(raw, towards, active) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::rgb;

    #[test]
    fn canvas_card_input_selection_and_separator_all_follow_the_accent() {
        for light in [true, false] {
            let purple = tonal_palette(light, rgb(116, 36, 224));
            let teal = tonal_palette(light, rgb(8, 159, 128));
            let layers = |p: Pal| [p.bg, p.card(), p.input(), p.line, p.hover, p.active];
            for (a, b) in layers(purple).into_iter().zip(layers(teal)) {
                assert_ne!(a, b);
            }
            assert_ne!(purple.bg, purple.card());
            assert_ne!(purple.card(), purple.input());
            assert_ne!(purple.hover, purple.active);
        }
    }

    #[test]
    fn primary_secondary_and_accent_ink_meet_aa_in_both_modes() {
        for light in [true, false] {
            for r in [0, 31, 96, 160, 224, 255] {
                for g in [0, 31, 96, 160, 224, 255] {
                    for b in [0, 31, 96, 160, 224, 255] {
                        let p = tonal_palette(light, rgb(r, g, b));
                        for surface in [p.bg, p.card(), p.input(), p.hover, p.active] {
                            for ink in [p.text, p.dim, p.accent] {
                                assert!(contrast(ink, surface) >= 4.5, "mode={light} raw={r},{g},{b} ink={ink:x} layer={surface:x}");
                            }
                        }
                        assert!(contrast(super::super::appearance::ink_on(p.accent), p.accent) >= 4.5);
                    }
                }
            }
        }
    }
}
