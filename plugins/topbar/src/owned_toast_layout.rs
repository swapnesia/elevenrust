//! Pure placement for a WinRust-drawn card; does not inspect, move, or replace Windows notifications.
//! All bounds/anchors are physical virtual-screen pixels. Only card dimensions and padding are DIPs.

pub type Rect = [i32; 4];

#[derive(Clone, Copy)]
pub enum Edge { Top, Bottom, Left, Right }

pub struct Layout {
    pub work: Rect,
    /// The owning bar's actual visible rectangle, or None when auto-hidden.
    pub visible_bar: Option<Rect>,
    pub edge: Edge,
    /// Clock/element centre along the bar's long axis, in virtual-screen pixels.
    pub anchor: i32,
    pub size_dip: [i32; 2],
    pub gap_dip: i32,
    pub dpi: u32,
}

/// Returns a card within the monitor's work area and away from the visible bar.
/// Its dimensions may shrink on a small screen; caller reflows/clips text to fit.
pub fn place(input: Layout) -> Option<Rect> {
    if input.size_dip.iter().any(|&size| size <= 0) || input.gap_dip < 0 { return None }
    let [mut l, mut t, mut r, mut b] = input.work.map(i64::from);
    if let Some([bl, bt, br, bb]) = input.visible_bar.map(|rect| rect.map(i64::from)) {
        if l.max(bl) < r.min(br) && t.max(bt) < b.min(bb) {
            // If Windows already reserved the strip, bar and work don't intersect; don't count it again.
            match input.edge {
                Edge::Top => t = t.max(bb),
                Edge::Bottom => b = b.min(bt),
                Edge::Left => l = l.max(br),
                Edge::Right => r = r.min(bl),
            }
        }
    }
    if l >= r || t >= b { return None }
    let dpi = i64::from(if input.dpi == 0 { 96 } else { input.dpi });
    let px = |dip: i32| (i64::from(dip) * dpi + 48) / 96;
    let gap = px(input.gap_dip);
    let (gx, gy) = (gap.min((r - l - 1) / 2), gap.min((b - t - 1) / 2));
    let (l, t, r, b) = (l + gx, t + gy, r - gx, b - gy);
    let (w, h) = (px(input.size_dip[0]).clamp(1, r - l), px(input.size_dip[1]).clamp(1, b - t));
    let anchor = i64::from(input.anchor);
    let (x, y) = match input.edge {
        Edge::Top => ((anchor - w / 2).clamp(l, r - w), t),
        Edge::Bottom => ((anchor - w / 2).clamp(l, r - w), b - h),
        Edge::Left => (l, (anchor - h / 2).clamp(t, b - h)),
        Edge::Right => (r - w, (anchor - h / 2).clamp(t, b - h)),
    };
    Some([x, y, x + w, y + h].map(|coord| coord as i32))
}

/// A native toast or a higher-priority WinRust surface keeps the card quiet.
/// The card callback only runs if the Island did not accept the delivery.
pub fn route(blocked: bool, offer_island: impl FnOnce() -> bool, show_card: impl FnOnce()) {
    if !blocked && !offer_island() { show_card(); }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(edge: Edge, bar: Option<Rect>) -> Layout {
        Layout { work: [0, 0, 1000, 1000], visible_bar: bar, edge, anchor: 500, size_dip: [320, 120], gap_dip: 12, dpi: 96 }
    }

    #[test]
    fn native_or_priority_surface_blocks_both_channels_and_island_blocks_duplicate_card() {
        use std::cell::Cell;
        let calls = Cell::new(0);
        route(true, || panic!("must not call Island"), || panic!("must not show card"));
        route(false, || true, || panic!("must not duplicate the Island"));
        route(false, || false, || calls.set(calls.get() + 1));
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn all_four_edges_use_the_inside_of_the_panel() {
        for (edge, bar, want) in [
            (Edge::Top, [0, 0, 1000, 50], [340, 62, 660, 182]),
            (Edge::Bottom, [0, 950, 1000, 1000], [340, 818, 660, 938]),
            (Edge::Left, [0, 0, 50, 1000], [62, 440, 382, 560]),
            (Edge::Right, [950, 0, 1000, 1000], [618, 440, 938, 560]),
        ] {
            assert_eq!(place(input(edge, Some(bar))), Some(want));
        }
    }

    #[test]
    fn mixed_dpi_scales_only_the_card_and_margin_on_a_negative_monitor() {
        for (dpi, w, h, gap) in [(0, 320, 120, 12), (96, 320, 120, 12), (120, 400, 150, 15),
            (144, 480, 180, 18), (192, 640, 240, 24)] {
            let x = Layout { work: [-1920, -1080, 0, 0], anchor: 120, dpi, ..input(Edge::Bottom, Some([-1900, -60, 0, 0])) };
            assert_eq!(place(x), Some([-gap - w, -60 - gap - h, -gap, -60 - gap]));
        }
    }

    #[test]
    fn there_is_no_double_reservation_and_a_hidden_bar_uses_the_work_edge() {
        let reserved = Layout { work: [0, 0, 1000, 950], ..input(Edge::Bottom, Some([0, 950, 1000, 1000])) };
        assert_eq!(place(reserved), Some([340, 818, 660, 938]));
        assert_eq!(place(input(Edge::Bottom, None)), Some([340, 868, 660, 988]));
        let peeking = input(Edge::Bottom, Some([0, 990, 1000, 1020]));
        assert_eq!(place(peeking), Some([340, 858, 660, 978]));
        assert_eq!(place(input(Edge::Bottom, Some([0, 1000, 1000, 1020]))), Some([340, 868, 660, 988]));
    }

    #[test]
    fn tiny_screen_shrinks_the_card_and_empty_space_is_not_reported_as_placement() {
        let tiny = Layout { work: [-80, -60, 0, 0], dpi: 192, ..input(Edge::Left, Some([-80, -60, -60, 0])) };
        assert_eq!(place(tiny), Some([-36, -36, -24, -24]));
        assert!(place(input(Edge::Bottom, Some([0, 0, 1000, 1000]))).is_none());
        assert!(place(Layout { work: [0, 0, 0, 0], ..input(Edge::Bottom, None) }).is_none());
    }
}
