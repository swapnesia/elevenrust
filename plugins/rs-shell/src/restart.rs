use std::time::{Duration, Instant};

/// Both shell modes hand back control on a failed launch or a fourth crash in two minutes.
pub(crate) fn restart(attempts: &mut u32, since: &mut Instant, now: Instant, launch: impl FnOnce() -> bool) -> bool {
    if now.duration_since(*since) > Duration::from_secs(120) {
        *attempts = 0;
        *since = now;
    }
    *attempts += 1;
    *attempts <= 3 && launch()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fourth_crash_returns_control_to_windows_without_another_launch() {
        let mut attempts = 0;
        let now = Instant::now();
        let mut window = now;
        for _ in 0..3 {
            assert!(restart(&mut attempts, &mut window, now, || true));
        }
        assert!(!restart(&mut attempts, &mut window, now, || panic!("retry limit exceeded")));
    }

    #[test]
    fn launch_failure_returns_control_immediately() {
        assert!(!restart(&mut 0, &mut Instant::now(), Instant::now(), || false));
    }

    #[test]
    fn rare_crashes_do_not_accumulate() {
        let began = Instant::now();
        let mut window = began;
        let mut attempts = 3;
        assert!(!restart(&mut attempts, &mut window, began + Duration::from_secs(120), || true));
        assert!(restart(&mut attempts, &mut window, began + Duration::from_secs(121), || true));
        assert_eq!(attempts, 1);
        assert_eq!(window, began + Duration::from_secs(121));
    }
}
