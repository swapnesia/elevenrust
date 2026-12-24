//! Pure conversion rules for the taskbar transparency dialog and the background renderer.

pub(crate) fn transparency(opacity: u8) -> u8 { 100u8.saturating_sub(opacity) }

pub(crate) fn opacity_at(pos: i32) -> u8 { (100 - pos.clamp(0, 100)) as u8 }

pub(crate) fn background_alpha(opacity: u8) -> u8 {
    ((255 * u32::from(opacity.min(100)) / 100) as u8).max(1)
}

pub(crate) fn changed_opacity(saved: u8, pos: i32) -> Option<u8> {
    let amount = opacity_at(pos);
    (amount != saved).then_some(amount)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_describes_transparency_not_stored_opacity() {
        assert_eq!((transparency(100), transparency(85), transparency(0)), (0, 15, 100));
        for stored in 0..=100 {
            assert_eq!(opacity_at(i32::from(transparency(stored))), stored);
        }
        assert_eq!((opacity_at(-25), opacity_at(180)), (100, 0));
    }

    #[test]
    fn transparent_background_never_becomes_click_through() {
        assert_eq!(background_alpha(0), 1);
        assert_eq!(background_alpha(100), 255);
        for stored in 0..100 {
            assert!(background_alpha(stored) > 0 && background_alpha(stored) < 255);
        }
    }

    #[test]
    fn applying_the_same_percent_does_not_write_or_end_legacy_mode() {
        assert_eq!(changed_opacity(85, 15), None);
        assert_eq!(changed_opacity(85, 43), Some(57));
        assert_eq!(changed_opacity(0, 100), None);
    }
}
