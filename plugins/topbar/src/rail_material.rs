//! Metrics and colours for the native ElevenRust rail. Device-space bounds are always exclusive.
/// Win32 COLORREF colours, not web-format RRGGBB.
#[derive(Clone, Copy)]
pub(crate) struct Material {
    pub paper: u32,
    pub tile: u32,
    pub group: u32,
    pub edge: u32,
    pub brand: u32,
}
/// Optical inset only: never change click/drag regions or minimum app widths.
pub(crate) fn face([l,t,r,b]: [i32;4], scale: f32) -> [i32;4] {
    let gap = (2. * scale).round().max(1.) as i32;
    let ix = gap.min((r-l).max(0)/2);
    let iy = gap.min((b-t).max(0)/2);
    [l+ix,t+iy,(r-ix).max(l+ix),(b-iy).max(t+iy)]
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_tile_bounds_are_inside_the_unchanged_hit_target() {
        for scale in [1., 1.25, 1.5, 2.] {
            for w in 0..150 {
                for h in [0, 15, 29, 48, 96] {
                    let r = face([-25, 10, -25 + w, 10 + h], scale);
                    assert!(r[0]>=-25 && r[2]<=-25+w && r[0]<=r[2]);
                    assert!(r[1]>=10 && r[3]<=10+h && r[1]<=r[3]);
                }
            }
        }
        assert_eq!(face([0, 4, 40, 44], 1.), [2, 6, 38, 42]);
    }
}
