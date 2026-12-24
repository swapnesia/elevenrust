//! Pure conversion rules for the taskbar transparency dialog and the background renderer.

pub(crate) fn transparency(opacity: u8) -> u8 { 100u8.saturating_sub(opacity) }

pub(crate) fn opacity_at(pos: i32) -> u8 { (100 - pos.clamp(0, 100)) as u8 }

pub(crate) fn background_alpha(opacity: u8) -> u8 {
    ((255 * u32::from(opacity.min(100)) / 100) as u8).max(1)
}

/// Exclusive visual geometry is shared by painting and pointer handling, in device pixels.
#[derive(Clone, Copy)]
pub(crate) struct MenuTrack { left: i32, right: i32 }
impl MenuTrack {
    pub fn new(left: i32, right: i32) -> Self { Self { left, right: right.max(left) } }

    pub fn percent_at(self, x: i32) -> u8 {
        let span = i64::from(self.right) - i64::from(self.left);
        if span == 0 { return 0; }
        let offset = i64::from(x.clamp(self.left, self.right)) - i64::from(self.left);
        ((offset * 100 + span / 2) / span) as u8
    }

    pub fn knob_at(self, percent: u8) -> i32 {
        let span = i64::from(self.right) - i64::from(self.left);
        (i64::from(self.left) + (span * i64::from(percent.min(100)) + 50) / 100) as i32
    }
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

#[cfg(test)]
mod inline_tests {
    use super::*;
    #[test]
    fn clicking_and_dragging_clamp_to_visible_track_and_preserve_endpoints() {
        let track = MenuTrack::new(19, 219);
        assert_eq!([track.percent_at(-20), track.percent_at(19), track.percent_at(89), track.percent_at(219), track.percent_at(400)], [0, 0, 35, 100, 100]);
        for value in 0..=100 {
            assert_eq!(track.percent_at(track.knob_at(value)), value);
        }
        assert_eq!(MenuTrack::new(19, 19).percent_at(900), 0);
    }

    #[test]
    fn only_the_builtin_menu_opts_in_to_inline_transparency() {
        let menus = include_str!("fly/menus.rs");
        let controls = include_str!("fly/draw/pages.rs");
        assert!(menus.contains(".opacity_slider("));
        let custom = menus.split("pub fn context_menu(").nth(1).unwrap().split("unsafe fn invoke_bar_command").next().unwrap();
        assert!(!custom.contains(".opacity_slider("));
        assert!(controls.contains("paint_inline_opacity("));
    }
}
