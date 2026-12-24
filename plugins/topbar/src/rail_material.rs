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
fn blend(a: u32, b: u32, percent: u32) -> u32 {
    let ch = |shift: u32| ((((a >> shift) & 255) * (100-percent) + ((b >> shift) & 255)*percent + 50)/100) << shift;
    ch(0) | ch(8) | ch(16)
}
impl Material {
    pub fn new(light: bool, custom_background: Option<u32>, accent: u32, text: u32) -> Self {
        let paper = custom_background.unwrap_or(if light { 0xfbefe9 } else { 0x33231c });
        let tile = blend(paper, if light { 0xffffff } else { 0 }, if light { 72 } else { 24 });
        Self { paper, tile, group: blend(paper, text, if light { 4 } else { 5 }), edge: blend(paper, text, 19),
            brand: blend(accent, text, if light { 35 } else { 58 }) }
    }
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
    fn surfaces_follow_system_polarity_and_do_not_replace_custom_backgrounds() {
        let dark = Material::new(false, None, 0xff7700, 0xffffff);
        let light = Material::new(true, None, 0xff7700, 0x101010);
        assert_eq!(dark.paper, 0x33231c);
        assert_eq!(light.paper, 0xfbefe9);
        assert_ne!(dark.tile, dark.paper);
        assert_ne!(light.tile, light.paper);
        assert_ne!(dark.brand, light.brand);
        assert_eq!(Material::new(false, Some(0x304050), 0x223344, 0xffffff).paper, 0x304050);
    }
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
