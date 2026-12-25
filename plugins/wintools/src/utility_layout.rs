//! Stateless client geometry shared by the native management tools.
#[derive(Debug, Clone, Copy, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn top(self, n: i32, gap: i32) -> (Self, Self) {
        let n = n.clamp(0, self.h);
        let step = (n + gap).min(self.h);
        (Self { h: n, ..self }, Self { y: self.y + step, h: self.h - step, ..self })
    }

    pub fn left(self, n: i32, gap: i32) -> (Self, Self) {
        let n = n.clamp(0, self.w);
        let step = (n + gap).min(self.w);
        (Self { w: n, ..self }, Self { x: self.x + step, w: self.w - step, ..self })
    }
}

pub fn canvas(w: i32, h: i32, scale: impl Fn(i32) -> i32) -> Rect {
    let gutter = scale(14).min(w / 2);
    let top = scale(54).min(h);
    Rect { x: gutter, y: top, w: w - gutter * 2, h: (h - top - scale(12)).max(0) }
}

pub struct EventLayout {
    pub channel: Rect,
    pub level: Rect,
    pub search: Rect,
    pub list: Rect,
    pub detail: Rect,
}

impl EventLayout {
    pub fn new(w: i32, h: i32, scale: impl Fn(i32) -> i32) -> Self {
        let area = canvas(w, h, &scale);
        let gap = scale(8);
        let row = scale(26);
        let (filters, rest) = area.top(row, gap);
        let (channel, level, search, content) = if area.w >= scale(570) {
            let (channel, tail) = filters.left((filters.w * 43 / 100).min(scale(380)), gap);
            let (level, search) = tail.left((filters.w * 21 / 100).min(scale(180)), gap);
            (channel, level, search, rest)
        } else {
            let (channel, level) = filters.left(filters.w * 58 / 100, gap);
            let (search, rest) = rest.top(row, gap);
            (channel, level, search, rest)
        };
        let (list, detail) = content.top(content.h * 2 / 3, gap);
        Self { channel, level, search, list, detail }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sx(dpi: i32) -> impl Fn(i32)->i32 { move |v| (v*dpi+48)/96 }
    #[test]
    fn event_filters_always_have_room_for_search() {
        for dpi in [96,120,144,192] { let s=sx(dpi);
            for width in [320,448,589,640,900,1920] {
                let w=s(width); let l=EventLayout::new(w,s(640),&s);
                for a in [l.channel,l.level,l.search,l.list,l.detail] {
                    assert!(a.w>0 && a.h>0 && a.x>=0 && a.y>=0 && a.x+a.w<=w && a.y+a.h<=s(640));
                }
                assert!(l.search.w>=s(112));
                assert!(l.list.y>=l.search.y+l.search.h && l.detail.y>l.list.y+l.list.h);
                assert!(l.level.x>=l.channel.x+l.channel.w);
                assert!(l.search.x>=l.level.x+l.level.w || l.search.y>=l.level.y+l.level.h);
            }
        }
    }
    #[test]
    fn empty_client_has_no_negative_extents() {
        for (w,h) in [(0,0),(1,1),(30,32),(600,0)] {
            let l=EventLayout::new(w,h,sx(96));
            for r in [l.channel,l.level,l.search,l.list,l.detail] { assert!(r.w>=0 && r.h>=0 && r.x+r.w<=w && r.y+r.h<=h); }
        }
    }
}
