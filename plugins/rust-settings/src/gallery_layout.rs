//! Geometry and keyboard movement used by both the painter and input handling.
pub(crate) const COLUMNS: usize = 3;
pub(crate) const WALLS: usize = 6;
pub(crate) const SLOTS: u8 = 4; // two rows of cards, each occupying two settings row slots

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Target { Back, Mode, Accent, ApplyTheme, DiscardTheme, MatchTheme, Toggle, Tile(usize), Apply, Browse }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BoxPx { pub l: i32, pub t: i32, pub r: i32, pub b: i32 }

impl BoxPx {
    pub(crate) fn contains(self, x: i32, y: i32) -> bool {
        (self.l..self.r).contains(&x) && (self.t..self.b).contains(&y)
    }
}

pub(crate) fn tile(box_: BoxPx, dpi: i32, col: usize) -> Option<BoxPx> {
    if col >= COLUMNS { return None }
    let p = |v: i32| v * dpi.max(1) / 96;
    let gap = p(8);
    let inner = box_.r - box_.l - 2 * p(14) - gap * (COLUMNS as i32 - 1);
    if inner < p(36) * COLUMNS as i32 || box_.b - box_.t < p(36) { return None }
    let c = col as i32;
    let x = box_.l + p(14) + c * gap;
    Some(BoxPx { l: x + inner * c / COLUMNS as i32, r: x + inner * (c + 1) / COLUMNS as i32,
        t: box_.t + p(5), b: box_.b - p(5) })
}

/// Personalization's focus order, with real controls on both sides of the gallery.
pub(crate) fn tab(current: Option<Target>, backward: bool, open: bool, selected: bool) -> Option<Target> {
    use Target::*;
    let order: Vec<_> = [Back, Mode, Accent, ApplyTheme, DiscardTheme, MatchTheme, Toggle].into_iter()
        .chain((0..if open { WALLS } else { 0 }).map(Tile))
        .chain((open && selected).then_some(Apply))
        .chain([Browse])
        .collect();
    match current.and_then(|f| order.iter().position(|&t| t == f)) {
        Some(i) if backward => i.checked_sub(1).and_then(|i| order.get(i).copied()),
        Some(i) => order.get(i + 1).copied(),
        None if backward => order.last().copied(),
        None => order.first().copied(),
    }
}

pub(crate) fn step(current: Target, dx: i32, dy: i32, selected: bool) -> Target {
    match current {
        Target::Toggle if dy > 0 => Target::Tile(0),
        Target::Apply if dy < 0 => Target::Tile(WALLS - 1),
        Target::Tile(i) if dy < 0 && i < COLUMNS => Target::Toggle,
        Target::Tile(i) if dy > 0 && i + COLUMNS >= WALLS && selected => Target::Apply,
        Target::Tile(i) if dy < 0 => Target::Tile(i - COLUMNS),
        Target::Tile(i) if dy > 0 && i + COLUMNS < WALLS => Target::Tile(i + COLUMNS),
        Target::Tile(i) if dx < 0 && i % COLUMNS > 0 => Target::Tile(i - 1),
        Target::Tile(i) if dx > 0 && i % COLUMNS < COLUMNS - 1 => Target::Tile(i + 1),
        _ => current,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_row_picks_the_same_columns_at_three_dpis_without_selecting_gaps() {
        for dpi in [96, 144, 192] {
            let s = |v: i32| v * dpi / 96;
            let panel = BoxPx { l: s(32), t: s(190), r: s(792), b: s(294) };
            let a = tile(panel, dpi, 0).unwrap();
            let b = tile(panel, dpi, 1).unwrap();
            let c = tile(panel, dpi, 2).unwrap();
            assert_eq!((a.l, a.t, a.b, c.r), (s(46), panel.t + s(5), panel.b - s(5), s(778)));
            assert!(a.r < b.l && b.r < c.l && c.l < c.r);
            assert_eq!((b.l-a.r,c.l-b.r),(s(8),s(8)));
            assert!(!a.contains(a.r, s(240)) && !b.contains(a.r, s(240)));
            assert!(b.contains(b.l + s(3), s(250)));
        }
    }

    #[test]
    fn tab_leaves_the_gallery_forward_and_backward_with_or_without_selection() {
        use Target::*;
        assert_eq!(tab(Some(Toggle), true, true, true), Some(MatchTheme));
        assert_eq!(tab(Some(DiscardTheme), false, true, false), Some(MatchTheme));
        assert_eq!(tab(Some(MatchTheme), false, true, false), Some(Toggle));
        assert_eq!(tab(Some(Tile(5)), false, true, false), Some(Browse));
        assert_eq!(tab(Some(Browse), true, true, false), Some(Tile(5)));
        assert_eq!(tab(Some(Tile(5)), false, true, true), Some(Apply));
        assert_eq!(tab(Some(Apply), false, true, true), Some(Browse));
        assert_eq!(tab(Some(Browse), true, true, true), Some(Apply));
        assert_eq!(tab(Some(Apply), true, true, true), Some(Tile(5)));
    }

    #[test]
    fn outer_tab_boundaries_release_without_wrapping_even_when_collapsed() {
        use Target::*;
        assert_eq!(tab(None, false, false, false), Some(Back));
        assert_eq!(tab(None, true, false, false), Some(Browse));
        assert_eq!(tab(Some(Browse), false, true, false), None);
        assert_eq!(tab(Some(Back), true, true, true), None);
        assert_eq!(tab(Some(Toggle), false, false, false), Some(Browse));
        assert_eq!(tab(Some(Browse), true, false, false), Some(Toggle));
    }

    #[test]
    fn directional_focus_stays_in_grid_until_apply_is_enabled() {
        assert_eq!(step(Target::Tile(0), -1, 0, false), Target::Tile(0));
        assert_eq!(step(Target::Tile(2), 0, 1, false), Target::Tile(5));
        assert_eq!(step(Target::Tile(5), 0, 1, false), Target::Tile(5));
        assert_eq!(step(Target::Tile(5), 0, 1, true), Target::Apply);
        assert_eq!(step(Target::Tile(4), 0, -1, true), Target::Tile(1));
        assert_eq!(step(Target::Apply, 0, -1, true), Target::Tile(5));
    }
}
