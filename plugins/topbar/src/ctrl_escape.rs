//! State for the alternative Start shortcut. Only the Escape key uses this state.
use std::cell::Cell;

#[derive(Clone, Copy, Default, PartialEq)]
enum Press { #[default] Up, Passed, Owned }

#[derive(Default)]
pub(crate) struct EscapePress(Cell<Press>);

pub(crate) fn eligible(ctrl: bool, shift: bool, alt: bool, win: bool, local: bool) -> bool {
    local && ctrl && !shift && !alt && !win
}

impl EscapePress {
    /// Return true only for a press handled by ElevenRust, including its repeats and release.
    pub(crate) fn route(&self, down: bool, try_start: impl FnOnce() -> bool) -> bool {
        if !down {
            return self.0.replace(Press::Up) == Press::Owned;
        }
        match self.0.get() {
            Press::Owned => true,
            Press::Passed => false,
            Press::Up => {
                let sent = try_start();
                self.0.set(if sent { Press::Owned } else { Press::Passed });
                sent
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_local_control_escape_is_a_start_shortcut() {
        for mask in 0..32 {
            assert_eq!(eligible(mask & 1 != 0, mask & 2 != 0, mask & 4 != 0, mask & 8 != 0, mask & 16 != 0),
                mask == 17, "modifiers/local window mask {mask}");
        }
    }

    #[test]
    fn an_owned_press_toggles_once_even_if_control_is_released_first() {
        let press = EscapePress::default();
        assert!(press.route(true, || true));
        for _ in 0..8 {
            assert!(press.route(true, || panic!("held Escape toggled Start twice")));
        }
        assert!(press.route(false, || panic!("key-up cannot open Start")));
        assert!(!press.route(false, || panic!("stray Escape release")));
        assert!(press.route(true, || true));
    }

    #[test]
    fn a_passed_press_stays_with_windows_until_escape_is_released() {
        let press = EscapePress::default();
        assert!(!press.route(true, || false)); // wrong modifiers, missing bar or a failed post
        assert!(!press.route(true, || panic!("adding Ctrl or starting the bar during a held Escape stole the repeat")));
        assert!(!press.route(false, || panic!("attempted dispatch on release")));
        assert!(press.route(true, || true)); // a new physical press can now be handled
    }
}
