//! The input indicator and drag fallback share a fast timer only while something
//! actually needs sampling. Ordinary layouts change on a window or layout event.
#[derive(Clone, Copy, Default)]
pub(crate) struct InputWatch {
    pub(crate) ime: bool,
    pub(crate) drag: bool,
}

impl InputWatch {
    pub(crate) fn needs_timer(self) -> bool { self.ime || self.drag }

    pub(crate) fn needs_query(self, same_source: bool, force: bool, armed: bool) -> bool {
        !same_source || force || (self.ime && !armed)
    }
}

pub(crate) fn reconcile_timer(armed: bool, wanted: bool, set: impl FnOnce(bool) -> bool) -> bool {
    if wanted != armed && set(wanted) { wanted } else { armed }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_layout_sleeps_until_the_source_changes() {
        let quiet = InputWatch::default();
        assert!(!quiet.needs_timer());
        assert!(!quiet.needs_query(true, false, false));
        assert!(quiet.needs_query(false, false, false)); // missed foreground / shell notification
        assert!(quiet.needs_query(true, true, false));  // explicit language signal, even with same HKL
    }

    #[test]
    fn mode_and_unregistered_drops_are_independent() {
        for (ime, drag, expected) in [(false, false, false), (true, false, true),
                                      (false, true, true), (true, true, true)] {
            let policy = InputWatch { ime, drag };
            assert_eq!(policy.needs_timer(), expected);
            assert_eq!(policy.needs_query(true, false, false), ime); // timer creation failed
            assert!(!policy.needs_query(true, false, true)); // already sampled by fast tick
        }
    }

    #[test]
    fn timer_only_changes_at_a_boundary_and_retries_failure() {
        let mut armed = false;
        let mut calls = vec![];
        for (wanted, ok) in [(false, true), (true, false), (true, true), (true, true),
                             (false, true), (false, true)] {
            armed = reconcile_timer(armed, wanted, |on| { calls.push(on); ok });
        }
        assert_eq!(calls, [true, true, false]);
        assert!(!armed);
    }
}
