//! Pixel bounds for monitor-aware flyouts and logical density for Notification Center.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Edge { Left, Top, Right, Bottom }

pub(super) struct Viewport { bounds: [i32; 4] }

impl Viewport {
    pub(super) fn new(screen: [i32; 4], work: [i32; 4], bar: [i32; 4], edge: Edge, gap: i32) -> Option<Self> {
        let mut a = [screen[0].max(work[0]), screen[1].max(work[1]), screen[2].min(work[2]), screen[3].min(work[3])];
        // Work area might still include our dock (e.g. no appbar registered), or already exclude it.
        match edge {
            Edge::Left => a[0] = a[0].max(bar[2]),
            Edge::Top => a[1] = a[1].max(bar[3]),
            Edge::Right => a[2] = a[2].min(bar[0]),
            Edge::Bottom => a[3] = a[3].min(bar[1]),
        }
        // On exceptionally small displays drop the cosmetic margin before giving up any content.
        let dx = gap.min(((a[2] - a[0] - 1) / 2).max(0));
        let dy = gap.min(((a[3] - a[1] - 1) / 2).max(0));
        let bounds = [a[0] + dx, a[1] + dy, a[2] - dx, a[3] - dy];
        (bounds[2] > bounds[0] && bounds[3] > bounds[1]).then_some(Self { bounds })
    }

    pub(super) fn bounds(&self) -> [i32; 4] { self.bounds }

    pub(super) fn logical(&self, scale: f32) -> (i32, i32) {
        let [l, t, r, b] = self.bounds;
        let scale = scale.max(0.1);
        (((r - l) as f32 / scale) as i32, ((b - t) as f32 / scale) as i32)
    }

    pub(super) fn place(&self, bar: [i32; 4], edge: Edge, center: bool, size: [i32; 2], pill_x: Option<i32>) -> (i32, i32, i32, i32) {
        let [l, t, r, b] = self.bounds;
        let [w, h] = [size[0].clamp(1, r - l), size[1].clamp(1, b - t)];
        let x = match edge {
            Edge::Left => l,
            Edge::Right => r - w,
            _ => pill_x.unwrap_or(if center { (bar[0] + bar[2] - w) / 2 } else { bar[2] - w }),
        }.clamp(l, r - w);
        let y = match edge {
            Edge::Top => t,
            Edge::Bottom => b - h,
            _ => bar[3] - h,
        }.clamp(t, b - h);
        (x, y, w, h)
    }
}

pub(super) struct Notes {
    pub(super) height: i32,
    pub(super) rows: usize,
    pub(super) row: i32,
    pub(super) list_top: i32,
    pub(super) footer: i32,
    pub(super) footer_height: i32,
    pub(super) recovery: (i32, i32),
}

impl Notes {
    pub(super) fn new(room: i32, preferred_rows: usize) -> Self {
        let room = room.max(1);
        let footer_height = if room >= 250 { 82 } else { 58.min(room / 3) };
        let list_top = if room >= 210 { 67 } else { 55.min((room - footer_height) / 2) };
        let body = (room - footer_height - list_top).max(0);
        let rows = ((body / 62) as usize).clamp(1, preferred_rows.max(1));
        let row = (body / rows as i32).min(62);
        let footer = list_top + row * rows as i32;
        let recovery_end = (footer - 5).max(list_top);
        let recovery = ((recovery_end - 32).max(list_top), recovery_end);
        Self { height: footer + footer_height, rows, row, list_top, footer, footer_height, recovery }
    }
}
pub(super) struct StartHeader {
    pub(super) title_top: i32,
    pub(super) title_bottom: i32,
    pub(super) search_top: i32,
    pub(super) search_bottom: i32,
    pub(super) content_top: i32,
}

impl StartHeader {
    pub(super) fn new(room: i32) -> Self {
        if room >= 245 {
            Self { title_top: 18, title_bottom: 43, search_top: 54, search_bottom: 94, content_top: 106 }
        } else {
            Self { title_top: 14, title_bottom: 38, search_top: 46, search_bottom: 81, content_top: 91 }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_title_search_and_content_have_real_space_between_them() {
        for room in [176, 220, 299, 640] {
            let h = StartHeader::new(room);
            assert!(h.title_top >= 14);
            if room >= 245 { assert!(h.title_top >= 18); }
            assert!(h.title_bottom - h.title_top >= 24);
            assert!(h.search_top - h.title_bottom >= 8);
            assert!(h.content_top - h.search_bottom >= 10);
            assert!(h.search_bottom - h.search_top >= 34);
            assert!(h.content_top + 64 < room);
        }
    }

    #[test]
    fn dense_monitors_never_clip_flyout_or_cover_owned_bar() {
        for (screen, work, bar, edge, scale, before) in [
            ([0, 0, 1024, 768], [0, 0, 1024, 768], [0, 672, 1024, 768], Edge::Bottom, 2., (560, 640)),
            ([0, 0, 1280, 720], [0, 0, 1280, 720], [0, 624, 1280, 720], Edge::Bottom, 2., (360, 335)),
            ([-1280, -120, 0, 600], [-1230, -120, 0, 568], [-1260, -105, -15, -35], Edge::Top, 1.75, (560, 640)),
            ([-840, 20, 0, 640], [-840, 20, -45, 640], [-840, 20, -747, 640], Edge::Left, 2.25, (560, 640)),
            ([200, -500, 1050, 250], [224, -478, 1050, 221], [955, -480, 1040, 221], Edge::Right, 2., (560, 640)),
        ] {
            let area = Viewport::new(screen, work, bar, edge, (8.0 * scale) as i32).unwrap();
            let (dw, dh) = area.logical(scale);
            let (_, _, w, h) = area.place(bar, edge, true, [(dw.min(before.0) as f32 * scale).round() as i32, (dh.min(before.1) as f32 * scale).round() as i32], None);
            for (centered, pill) in [(false, None), (true, None), (false, Some(work[2] - 5)), (false, Some(work[0] - 50))] {
                let (x, y, _, _) = area.place(bar, edge, centered, [w, h], pill);
                assert!(x >= work[0] && x + w <= work[2] && y >= work[1] && y + h <= work[3]);
                match edge {
                    Edge::Bottom => assert!(y + h <= bar[1]),
                    Edge::Top => assert!(y >= bar[3]),
                    Edge::Left => assert!(x >= bar[2]),
                    Edge::Right => assert!(x + w <= bar[0]),
                }
            }
        }
    }

    #[test]
    fn dense_notifications_keep_settings_recovery_and_all_rows_reachable() {
        for height in [175, 211, 257, 296, 335, 630] {
            let l = Notes::new(height, 3);
            assert!(l.height <= height);
            assert!(l.rows >= 1);
            assert!(l.row >= 28);
            assert!(l.list_top + l.rows as i32 * l.row <= l.footer);
            assert!(l.recovery.0 >= l.list_top && l.recovery.1 <= l.footer);
            assert!(l.footer + l.footer_height <= l.height);
            let n = 49usize;
            assert_eq!((0..n.div_ceil(l.rows)).flat_map(|page| (0..n).skip(page*l.rows).take(l.rows)).collect::<Vec<_>>(), (0..n).collect::<Vec<_>>());
        }
        assert_eq!(Notes::new(296, 3).rows, 2);
        assert_eq!(Notes::new(335, 3).rows, 3);
    }
}
