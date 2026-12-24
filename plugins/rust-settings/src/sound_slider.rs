//! Shared geometry for drawing a mixer row and interpreting clicks/dragging.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Slider {
    pub label: (i32, i32),
    pub percent: (i32, i32),
    pub track: (i32, i32),
    pub stacked: bool,
}

pub(crate) fn layout(cw: i32, dpi: i32, column: (i32, i32)) -> Slider {
    let p = |v: i32| px(v, dpi);
    let left = (column.0 + p(16)).clamp(0, cw.max(0));
    let right = (column.1.min(cw) - p(16)).max(left);
    let available = right - left;
    let percent_width = p(46).min(available); // reserve enough for 100%, not today's value
    let (gap, clearance, tail) = (p(8), p(14), p(2));
    let budget = available - p(68) - gap - percent_width - clearance - tail;
    // Keep room for a label and a usable track; stack them if that no longer fits.
    if budget >= p(68).max(1) {
        let rt = right - tail;
        let track = (rt - budget.min(p(220)), rt);
        let text_edge = track.0 - clearance;
        let percent = (text_edge - percent_width, text_edge);
        Slider { label: (left, percent.0 - gap), percent, track, stacked: false }
    } else {
        let percent = (right - percent_width, right);
        Slider { label: (left, (percent.0 - gap).max(left)), percent, track: (left, right), stacked: true }
    }
}

pub(crate) fn px(dip: i32, dpi: i32) -> i32 {
    dip * dpi.max(1) / 96
}

impl Slider {
    pub(crate) fn text_height(&self, row_height: i32, dpi: i32) -> i32 {
        if self.stacked { px(24, dpi).min(row_height) } else { row_height }
    }

    pub(crate) fn center_y(&self, row_height: i32, dpi: i32) -> i32 {
        if self.stacked { px(36, dpi).min(row_height) } else { row_height / 2 }
    }

    pub(crate) fn can_adjust(&self) -> bool {
        self.track.0 < self.track.1
    }

    pub(crate) fn hit(&self, x: i32, y: i32, row_height: i32, dpi: i32) -> bool {
        let padding = px(12, dpi);
        let top = if self.stacked { self.text_height(row_height, dpi) } else { 0 };
        self.can_adjust() && x >= self.track.0 - padding && x <= self.track.1 + padding && y >= top && y < row_height
    }

    pub(crate) fn value_at(&self, x: i32) -> f32 {
        let (l, r) = self.track;
        (((x - l) as f32 / (r - l).max(1) as f32).clamp(0.0, 1.0) * 100.0).round() / 100.0
    }

    pub(crate) fn thumb_x(&self, value: f32) -> i32 {
        self.track.0 + ((self.track.1 - self.track.0) as f32 * value.clamp(0.0, 1.0)).round() as i32
    }
}

/// Find the visible mixer row and its device-pixel offset, using the painted scroll position.
/// Invert the same floored DIP conversion so fractional DPI cannot shift the click into an adjoining row.
pub(crate) fn row_at(y: i32, scroll: i32, dpi: i32, top: i32, height: i32, count: usize) -> Option<(usize, i32)> {
    if y < px(top - 8, dpi) { return None; } // clipped under the page header
    let pixel = y + scroll;
    let dip = ((i64::from(pixel) + 1) * 96 - 1).div_euclid(i64::from(dpi.max(1)));
    let delta = dip - i64::from(top);
    if delta < 0 { return None; }
    let i = (delta / i64::from(height)) as usize;
    (i < count).then(|| (i, pixel - px(top + height * i as i32, dpi)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arrange(cw: i32, dpi: i32) -> Slider {
        let p = |v: i32| v * dpi / 96;
        let w = (cw - p(64)).min(p(760)).max(p(200));
        let l = ((cw - w) / 2).max(p(16));
        layout(cw, dpi, (l, l + w))
    }

    #[test]
    fn short_windows_still_have_distinct_label_percent_and_usable_track() {
        for (cw, dpi) in [(320, 96), (320, 120), (320, 144), (320, 192), (480, 120), (500, 168), (640, 192)] {
            let s = arrange(cw, dpi);
            assert!(s.label.0 < s.label.1, "{cw} @ {dpi}: {s:?}");
            assert!(s.label.1 <= s.percent.0, "{cw} @ {dpi}: {s:?}");
            assert_eq!(s.percent.1 - s.percent.0, 46 * dpi / 96, "{cw} @ {dpi}: {s:?}");
            assert!(s.track.0 < s.track.1 && s.track.1 + 11 * dpi / 96 <= cw, "{cw} @ {dpi}: {s:?}");
            if !s.stacked {
                assert!(s.percent.1 + 12 * dpi / 96 < s.track.0, "{cw} @ {dpi}: {s:?}");
            }
        }
    }

    #[test]
    fn regular_windows_preserve_the_220_dip_track() {
        for dpi in [96, 120, 144, 192] {
            let s = arrange(800 * dpi / 96, dpi);
            assert!(!s.stacked);
            assert_eq!(s.track.1 - s.track.0, 220 * dpi / 96);
        }
    }

    #[test]
    fn mouse_only_starts_on_control_and_drag_clamps_at_the_same_visual_ends() {
        for (cw, dpi) in [(320, 96), (320, 192), (500, 168), (800, 96)] {
            let s = arrange(cw, dpi);
            let height = px(52, dpi);
            let cy = s.center_y(height, dpi);
            let (left, right) = s.track;
            assert!(s.hit(left, cy, height, dpi) && s.hit(right, cy, height, dpi));
            assert!(!s.hit(left, height, height, dpi));
            if s.stacked {
                assert!(!s.hit(left, s.text_height(height, dpi) - 1, height, dpi));
            } else {
                assert!(!s.hit(s.percent.1 - 1, cy, height, dpi));
            }
            assert_eq!(s.value_at(left), 0.0);
            assert_eq!(s.value_at(right), 1.0);
            assert_eq!(s.value_at(s.thumb_x(0.5)), 0.5);
            assert_eq!(s.value_at(right + 100), 1.0);
            assert_eq!(s.value_at(left - 100), 0.0);
        }
    }

    #[test]
    fn mixer_click_uses_the_scrolled_frame_and_exact_fractional_dpi_row_edges() {
        let (dpi, scroll, top, h, count) = (110, 91, 84, 52, 100);
        let row_y = |i| px(top + h * i, dpi) - scroll;
        for i in 4..30 {
            assert_eq!(row_at(row_y(i), scroll, dpi, top, h, count), Some((i as usize, 0)));
            assert_eq!(row_at(row_y(i + 1) - 1, scroll, dpi, top, h, count).map(|v| v.0), Some(i as usize));
        }
        assert_eq!(row_at(0, scroll, dpi, top, h, count), None);
        assert_eq!(row_at(row_y(count as i32), scroll, dpi, top, h, count), None);
    }

}
