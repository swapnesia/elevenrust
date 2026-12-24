/// Minimum axis length that keeps natural button widths and the right-hand controls clear.
pub(crate) const fn content_width(
    compact_n: i32,
    labeled_n: i32,
    gap: i32,
    icon_max: i32,
    label_max: i32,
    left: i32,
    right: i32,
) -> i32 {
    let compact_n = if compact_n > 0 { compact_n } else { 0 };
    let labeled_n = if labeled_n > 0 { labeled_n } else { 0 };
    let count = compact_n + labeled_n;
    let gap_n = if count > 1 { count - 1 } else { 0 };
    let buttons = compact_n * icon_max + labeled_n * label_max + gap_n * gap;
    left + buttons + right
}

/// Floating bars and explicit content-fit mode keep controls at their natural widths.
pub(crate) const fn keep_natural_widths(content_fit: bool, floating_bar: bool) -> bool {
    content_fit || floating_bar
}

/// Width of one compact (icon-only) button: the icon plus its air on both sides, the same number `layout()` draws as
/// `bw`. The icon size setting moves it, so it cannot be a fixed bar-size slot.
pub(crate) const fn compact_width(icon_px: i32, air: i32) -> i32 {
    let icon_px = if icon_px > 0 { icon_px } else { 0 };
    let air = if air > 0 { air } else { 0 };
    icon_px + 2 * air
}

/// Width of the dock: fit to natural content when enabled, otherwise keep its configured default.
pub(crate) const fn dock_width(screen_w: i32, default_w: i32, content_w: Option<i32>, dock_min_w: i32, fit_min_w: i32) -> i32 {
    match content_w {
        Some(w) => fitted_width(screen_w, w, fit_min_w),
        None => fitted_width(screen_w, default_w, dock_min_w),
    }
}

pub(crate) const fn centered_x(screen_w: i32, content_w: i32) -> i32 {
    (screen_w - content_w) / 2
}

pub(crate) const fn fitted_width(screen_w: i32, content_w: i32, min_w: i32) -> i32 {
    let screen_w = if screen_w > 0 { screen_w } else { 0 };
    let content_w = if content_w < screen_w { content_w } else { screen_w };
    let min_w = if min_w < screen_w { min_w } else { screen_w };
    let min_w = if min_w > 0 { min_w } else { 0 };
    if content_w > min_w { content_w } else { min_w }
}

/// Width of each app cell in the Oxid dock: natural `cell` while `apps_n * cell <= room`, otherwise shrunk to fit `room`
/// without letting apps cross into the right-hand controls.
pub(crate) const fn dock_cell(apps_n: i32, room: i32, cell: i32, min_cell: i32) -> i32 {
    let cell = if cell > 0 { cell } else { 1 };
    let min_cell = if min_cell > 0 { min_cell } else { 1 };
    let floor = if min_cell < cell { min_cell } else { cell };
    if apps_n <= 0 || apps_n * cell <= room {
        cell
    } else if room <= 0 {
        floor
    } else {
        let fit = room / apps_n;
        if fit < floor { floor } else if fit > cell { cell } else { fit }
    }
}

/// Reserve a whole slot for the overflow control before fitting apps. A partial app
/// is never visible: it would need the same pixels as the tray or overflow hit area.
pub(super) struct AppViewport {
    pub shown: usize,
    pub span: i32,
    pub more: Option<(i32, i32)>,
}

pub(super) fn app_viewport(count: usize, room: i32, gap: i32, more_width: i32, width: impl Fn(usize) -> i32) -> AppViewport {
    let room = room.max(0);
    let more_width = more_width.min(room);
    let mut end = 0;
    let mut shown = 0;
    let mut more_at = 0;
    for i in 0..count {
        end += if i == 0 { width(i) } else { gap + width(i) };
        if end > room {
            return AppViewport { shown, span: more_at + more_width, more: (more_width > 0).then_some((more_at, more_width)) };
        }
        if end + gap + more_width <= room {
            shown = i + 1;
            more_at = end + gap;
        }
    }
    AppViewport { shown: count, span: end, more: None }
}

#[cfg(test)]
mod overflow_tests {
    use super::*;

    #[test]
    fn overflow_keeps_whole_labeled_apps_and_one_reachable_control() {
        let view = app_viewport(3, 90, 4, 24, |i| [60, 24, 24][i]);
        assert_eq!((view.shown, view.span, view.more), (1, 88, Some((64, 24))));
        let view = app_viewport(3, 29, 4, 22, |_| 42);
        assert_eq!((view.shown, view.span, view.more), (0, 22, Some((0, 22))));
        let view = app_viewport(2, 88, 4, 24, |_| 42);
        assert_eq!((view.shown, view.span, view.more), (2, 88, None));
    }
}
