//! Settings overview geometry, outline graphics and restrained hover/page transitions.
//! Values move towards their targets once per painted frame; `paint` asks for the next one while something still moves.

use super::*;
use crate::glyphs::{GLYPHS, Seg};
use std::{collections::HashMap, time::Instant};
use windows_sys::Win32::Graphics::GdiPlus::*;

const STAGGER: f32 = 0.035;

#[derive(Default)]
pub(super) struct Fx {
    frame: Option<Instant>,
    /// When the view on screen appeared (None until its first paint, so a slow start does not eat the animation).
    shown: Option<Instant>,
    tiles: Vec<f32>,    // hover / focus, 0..1 (grown dynamically to match the number of pages)
    press: f32,         // the tile under a held button
    pub pressed: Option<usize>,
    row: (Option<usize>, f32),
    back: f32,
    pub back_hover: bool,
    switches: HashMap<usize, f32>,
    scroll: f32,
    wheel: f32, // the part of a wheel step smaller than a pixel
    moving: bool,
    dt: f32,
    still: bool, // Windows' "animation effects" are off
}

thread_local! { pub(super) static FX: RefCell<Fx> = RefCell::new(Fx::default()) }

pub(super) fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// `v` closer to `target`, by the same amount per second at any frame rate; snaps when close.
pub(super) fn approach(v: f32, target: f32, dt: f32, speed: f32) -> f32 {
    let n = v + (target - v) * (1.0 - (-speed * dt).exp());
    if (target - n).abs() < 0.004 { target } else { n }
}

fn animations() -> bool {
    let mut on: i32 = 1;
    unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut on as *mut i32 as _, 0) };
    on != 0
}

impl Fx {
    pub(super) fn begin(&mut self) {
        let now = Instant::now();
        // after a pause the first step is one ordinary frame, not the whole pause
        self.dt = self.frame.map_or(0.008, |f| (now - f).as_secs_f32().min(0.033));
        self.frame = Some(now);
        self.moving = false;
        self.still = !animations();
        self.shown.get_or_insert(now);
    }
    pub(super) fn moving(&self) -> bool {
        self.moving
    }
    fn step(&mut self, v: f32, target: f32, speed: f32) -> f32 {
        let n = if self.still { target } else { approach(v, target, self.dt, speed) };
        self.moving |= n != target;
        n
    }
    /// Reset motion used by subpages; overview geometry never animates away from its hit boxes.
    pub(super) fn enter(&mut self) {
        self.shown = None;
        self.row = (None, 0.0);
        self.switches.clear();
        (self.scroll, self.back_hover, self.pressed) = (0.0, false, None);
    }
    /// How far the `k`-th thing of the view has come in, 0..1 (linear).
    pub(super) fn appear(&mut self, k: usize, length: f32) -> f32 {
        if self.still {
            return 1.0;
        }
        let delay = STAGGER * k.min(12) as f32;
        let t = self.shown.map_or(0.0, |s| (s.elapsed().as_secs_f32() - delay) / length);
        self.moving |= t < 1.0;
        t.clamp(0.0, 1.0)
    }
    pub(super) fn tile(&mut self, i: usize, over: bool) -> (f32, f32) {
        if self.tiles.len() <= i {
            self.tiles.resize(i + 1, 0.0);
        }
        self.tiles[i] = self.step(self.tiles[i], over as u8 as f32, 16.0);
        let held = self.pressed == Some(i);
        if held {
            self.press = self.step(self.press, 1.0, 30.0);
        }
        (self.tiles[i], if held { self.press } else { 0.0 })
    }
    pub(super) fn release(&mut self) {
        (self.pressed, self.press) = (None, 0.0);
    }
    pub(super) fn row_hover(&mut self, i: Option<usize>) -> f32 {
        if self.row.0 != i {
            self.row = (i, 0.0);
        }
        self.row.1 = self.step(self.row.1, i.is_some() as u8 as f32, 18.0);
        self.row.1
    }
    pub(super) fn back(&mut self) -> f32 {
        self.back = self.step(self.back, self.back_hover as u8 as f32, 16.0);
        self.back
    }
    /// Where the knob of the switch in row `i` is, 0 (off) .. 1 (on).
    pub(super) fn knob(&mut self, i: usize, on: bool) -> f32 {
        let target = on as u8 as f32;
        let v = *self.switches.get(&i).unwrap_or(&target);
        let v = self.step(v, target, 18.0);
        self.switches.insert(i, v);
        v
    }
    pub(super) fn scroll(&mut self, target: i32) -> i32 {
        self.scroll = self.step(self.scroll, target as f32, 14.0);
        self.scroll.round() as i32
    }
    /// How far (logical px) a wheel step of `delta` scrolls; touchpads send many tiny ones, so fractions add up.
    pub(super) fn wheel(&mut self, delta: i16) -> i32 {
        self.wheel -= delta as f32 * 100.0 / 120.0;
        let by = self.wheel.trunc();
        self.wheel -= by;
        by as i32
    }
    /// Nothing but the scroll position can be changing on the page: it has finished coming in.
    pub(super) fn settled(&self) -> bool {
        self.shown.is_some_and(|s| s.elapsed().as_secs_f32() > 1.4)
    }
}

/// The overview header stays put as the category list scrolls underneath it.
pub(super) fn header_height(dpi: i32) -> i32 {
    91 * dpi.max(1) / 96
}

pub(super) fn edges(cw: i32, dpi: i32) -> (i32, i32) {
    let w = (cw - 48 * dpi.max(1) / 96).clamp(0, 960 * dpi.max(1) / 96);
    ((cw - w) / 2, (cw + w) / 2)
}

pub(super) fn columns(cw: i32, dpi: i32) -> usize {
    if cw * 96 / dpi.max(1) >= 650 { 2 } else { 1 }
}

/// Card bounds in client pixels before scroll. Drawing and hit testing use the same rectangles.
pub(super) fn tiles(n: usize, cw: i32, dpi: i32) -> Vec<RECT> {
    let p = |v: i32| v * dpi.max(1) / 96;
    let cols = columns(cw, dpi) as i32;
    let (left, right) = edges(cw, dpi);
    let w = ((right - left - p(12) * (cols - 1)) / cols).max(0);
    (0..n as i32).map(|i| {
        let x = left + (i % cols) * (w + p(12));
        let y = header_height(dpi) + p(4 + (i / cols) * 68);
        RECT { left: x, top: y, right: x + w, bottom: y + p(60) }
    }).collect()
}

fn end_y(n: usize, cw: i32, dpi: i32) -> i32 {
    if n == 0 { return header_height(dpi); }
    let row = (n - 1) / columns(cw, dpi);
    header_height(dpi) + (4 + row as i32 * 68) * dpi.max(1) / 96 + (60 * dpi.max(1) / 96) + (18 * dpi.max(1) / 96)
}

/// The maximum scroll in logical pixels, rounded up to leave breathing room below the last card.
pub(super) fn home_max_scroll(n: usize, cw: i32, ch: i32, dpi: i32) -> i32 {
    let dpi = dpi.max(1);
    ((end_y(n, cw, dpi) - ch).max(0) * 96 + dpi - 1) / dpi
}

pub(super) fn reveal_tile(n: usize, cw: i32, ch: i32, dpi: i32, scroll: i32, i: usize) -> i32 {
    let dpi = dpi.max(1);
    let max = home_max_scroll(n, cw, ch, dpi);
    let scroll = scroll.clamp(0, max);
    let Some(r) = tiles(n, cw, dpi).get(i).copied() else { return scroll };
    let min = ((r.bottom + 16 * dpi / 96 - ch).max(0) * 96 + dpi - 1) / dpi;
    let high = ((r.top - header_height(dpi)) * 96 / dpi).max(0);
    scroll.max(min).min(high).min(max)
}

pub(super) fn tile_at(n: usize, cw: i32, ch: i32, dpi: i32, scroll: i32, x: i32, y: i32) -> Option<usize> {
    if y < header_height(dpi) || y >= ch { return None; }
    let y = y + scroll.clamp(0, home_max_scroll(n, cw, ch, dpi)) * dpi.max(1) / 96;
    tiles(n, cw, dpi).iter().position(|r| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
}

/// The back button of a page (device px).
pub(super) fn back_rect(cw: i32, dpi: i32) -> RECT {
    let p = |v: i32| v * dpi / 96;
    let l = col(cw, dpi).0;
    RECT { left: l, top: p(24), right: l + p(40), bottom: p(64) }
}

fn argb(color: u32, a: f32) -> u32 {
    ((a.clamp(0.0, 1.0) * 255.0) as u32) << 24 | (color & 255) << 16 | (color & 0xFF00) | (color >> 16 & 255)
}

unsafe fn rounded(x: f32, y: f32, w: f32, h: f32, d: f32) -> *mut GpPath {
    unsafe {
        let mut path = null_mut();
        GdipCreatePath(FillModeAlternate, &mut path);
        let d = d.min(w).min(h).max(0.1);
        GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
        GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
        GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
        GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
        GdipClosePathFigure(path);
        path
    }
}

unsafe fn fill(g: *mut GpGraphics, path: *mut GpPath, color: u32) {
    unsafe {
        let mut br = null_mut();
        GdipCreateSolidFill(color, &mut br);
        GdipFillPath(g, br as *mut GpBrush, path);
        GdipDeleteBrush(br as *mut GpBrush);
    }
}

unsafe fn glyph_path(segs: &[Seg], x: f32, y: f32, k: f32) -> *mut GpPath {
    unsafe {
        let mut path = null_mut();
        GdipCreatePath(FillModeAlternate, &mut path);
        let at = |px: f32, py: f32| (x + px * k, y + py * k);
        let mut pen = (0.0, 0.0);
        for s in segs {
            match *s {
                Seg::M(px, py) => {
                    GdipStartPathFigure(path);
                    pen = at(px, py);
                }
                Seg::L(px, py) => {
                    let to = at(px, py);
                    GdipAddPathLine(path, pen.0, pen.1, to.0, to.1);
                    pen = to;
                }
                Seg::C(ax, ay, bx, by, px, py) => {
                    let (a, b, to) = (at(ax, ay), at(bx, by), at(px, py));
                    GdipAddPathBezier(path, pen.0, pen.1, a.0, a.1, b.0, b.1, to.0, to.1);
                    pen = to;
                }
                Seg::Z => {
                    GdipClosePathFigure(path);
                }
            }
        }
        path
    }
}

unsafe fn canvas(dc: HDC) -> Option<*mut GpGraphics> {
    unsafe {
        let mut g = null_mut();
        if GdipCreateFromHDC(dc, &mut g) != Ok {
            return None;
        }
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
        Some(g)
    }
}

/// Draw a monochrome mark from the same outline set on the overview, title and Security window.
pub(super) unsafe fn icon(dc: HDC, i: usize, cx: f32, cy: f32, size: f32, ink: u32) {
    unsafe {
        let Some(segs) = GLYPHS.get(i) else { return };
        let Some(g) = canvas(dc) else { return };
        let k = size / 24.0;
        let path = glyph_path(segs, cx - 12.0 * k, cy - 12.0 * k, k);
        let mut pen = null_mut();
        if GdipCreatePen1(argb(ink, 1.0), (k * 1.8).max(1.0), UnitPixel, &mut pen) == Ok {
            GdipSetPenLineCap197819(pen, LineCapRound, LineCapRound, DashCapRound);
            GdipSetPenLineJoin(pen, LineJoinRound);
            GdipDrawPath(g, pen, path);
            GdipDeletePen(pen);
        }
        GdipDeletePath(path);
        GdipDeleteGraphics(g);
    }
}

/// Lays `color` over `r` with opacity `a`: fading what is under it, GDI text included.
pub(super) unsafe fn veil(dc: HDC, r: RECT, color: u32, a: f32, d: i32) {
    unsafe {
        let mut g = null_mut();
        if a <= 0.0 || GdipCreateFromHDC(dc, &mut g) != Ok {
            return;
        }
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        GdipSetPixelOffsetMode(g, PixelOffsetModeHalf); // no seams at the edges of a square veil
        let p = rounded(r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32, d as f32);
        fill(g, p, argb(color, a));
        GdipDeletePath(p);
        GdipDeleteGraphics(g);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_geometry_keeps_all_pages_reachable_at_mixed_dpi() {
        for dpi in [96, 120, 144, 168, 192] {
            let p = |v: i32| v * dpi / 96;
            for (width, height, cols) in [(940, 620, 2), (710, 410, 2), (490, 520, 1), (340, 330, 1)] {
                let (cw, ch) = (p(width), p(height));
                let t = tiles(PAGE_KEYS.len(), cw, dpi);
                let top = header_height(dpi);
                let max = home_max_scroll(t.len(), cw, ch, dpi);
                assert_eq!(columns(cw, dpi), cols);
                assert_eq!(max == 0, width == 940, "{width} x {height} @ {dpi}");
                for (i, r) in t.iter().enumerate() {
                    assert!(r.left >= p(16) && r.right <= cw - p(16));
                    let scroll = reveal_tile(t.len(), cw, ch, dpi, 0, i);
                    let offset = scroll * dpi / 96;
                    assert!(r.top - offset >= top, "{i} underneath header");
                    assert!(r.bottom - offset <= ch - p(12), "{i} clipped below");
                    let x = (r.left + r.right) / 2;
                    assert_eq!(tile_at(t.len(), cw, ch, dpi, scroll, x, (r.top + r.bottom) / 2 - offset), Some(i));
                    assert_eq!(tile_at(t.len(), cw, ch, dpi, scroll, x, top - 1), None);
                    assert!(t[i + 1..].iter().all(|o| o.left >= r.right || o.top >= r.bottom || o.right <= r.left));
                }
            }
        }
    }

    #[test]
    fn fx_tile_handles_more_than_eleven_pages_without_panicking() {
        let mut fx = Fx::default();
        fx.still = true;
        assert_eq!(fx.tile(11, true), (1.0, 0.0));
        assert_eq!(fx.tile(15, false), (0.0, 0.0));
        assert_eq!(fx.tiles.len(), 16);
    }

    #[test]
    fn values_reach_their_target() {
        let mut v = 0.0;
        for _ in 0..200 {
            v = approach(v, 1.0, 0.008, 16.0);
        }
        assert_eq!(v, 1.0);
        assert!(ease_out(0.0) == 0.0 && ease_out(2.0) == 1.0);
    }
}
