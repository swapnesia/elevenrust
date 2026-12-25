//! Pure layout decisions for the accessories, in the caller's scaled coordinates.
pub(crate) fn status_slots(width: i32, gap: i32, measured: [i32; 5]) -> [Option<(i32,i32)>; 5] {
    // Position stays at the left. The encoding is the most important right-hand detail;
    // at small sizes remove secondary fields instead of letting opposite edges collide.
    let mut slots = [None; 5];
    let (mut left, mut right) = (gap, width.saturating_sub(gap));
    for i in [0, 4, 1, 3, 2] {
        let w = measured[i].max(1);
        if right.saturating_sub(left) < w { continue; }
        if i <= 1 {
            slots[i] = Some((left, left + w)); left += w + gap;
        } else {
            slots[i] = Some((right - w, right)); right -= w + gap;
        }
    }
    slots
}

/// Positions in DIPs; the width and breakpoint may both be device pixels.
pub(crate) fn notification_rows(width: i32, breakpoint: i32) -> (i32,i32,i32) {
    if width < breakpoint { (68, 108, 152) } else { (68, 68, 116) }
}

pub(crate) fn playback_changed(previous: (i64,i64,bool), current: (i64,i64,bool), subtitle_changed: bool) -> bool {
    subtitle_changed || previous != current
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_labels_never_overlap_at_narrow_width_or_large_fonts() {
        for scale in [1, 2, 3] {
            for width in [0, 20, 195, 285, 330, 450, 510, 720, 960] {
                let measured = [106, 136, 66, 166, 110].map(|n| n * scale);
                let row = status_slots(width * scale, 12 * scale, measured);
                let mut visible: Vec<_> = row.into_iter().flatten().collect();
                visible.sort();
                assert!(visible.iter().all(|&(a,b)| a < b && a >= 0 && b <= width * scale));
                assert!(visible.windows(2).all(|pair| pair[0].1 + 12 * scale <= pair[1].0));
                if width >= 195 { assert!(row[0].is_some(), "caret position should remain visible"); }
                if width >= 720 { assert!(row.iter().all(Option::is_some)); }
            }
        }
    }

    #[test]
    fn narrow_notification_actions_stack_and_do_not_cover_list() {
        for width in [225, 255, 300, 347, 512, 1000] {
            let (toggle_y, clear_y, list_y) = notification_rows(width, 352);
            assert_eq!(toggle_y, 68);
            if width < 352 { assert!(clear_y >= toggle_y + 36); } else { assert_eq!(toggle_y,clear_y); }
            assert!(list_y >= clear_y + 40);
        }
    }

    #[test]
    fn paused_unchanged_player_does_not_invalidate_the_client() {
        assert!(!playback_changed((170, 400, false), (170, 400, false), false));
        assert!(playback_changed((170, 400, false), (171, 400, false), false));
        assert!(playback_changed((170, 400, false), (170, 400, true), false));
        assert!(playback_changed((170, 400, false), (170, 404, false), false));
        assert!(playback_changed((170, 400, false), (170, 400, false), true));
    }
}
