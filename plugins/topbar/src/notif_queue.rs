//! Process-local, bounded handoff from the WinRT worker to the UI. No content is persisted.
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const LIMIT: usize = 32;
const INTERVAL: Duration = Duration::from_millis(6200);
const MAX_AGE: Duration = Duration::from_secs(45);

pub(super) struct Pending<T> {
    entries: VecDeque<(Instant, T)>,
    last: Option<Instant>,
}
impl<T> Pending<T> {
    pub(super) const fn new() -> Self { Self { entries: VecDeque::new(), last: None } }
    pub(super) fn is_empty(&self) -> bool { self.entries.is_empty() }
    pub(super) fn clear(&mut self) { self.entries.clear(); self.last = None; }
    pub(super) fn retain(&mut self, mut keep: impl FnMut(&T) -> bool) { self.entries.retain(|(_, n)| keep(n)); }
    pub(super) fn push(&mut self, now: Instant, entry: T) {
        if self.entries.len() >= LIMIT { self.entries.pop_front(); }
        self.entries.push_back((now, entry));
    }
    pub(super) fn next(&mut self, now: Instant) -> Option<T> {
        while self.entries.front().is_some_and(|(time, _)| now.saturating_duration_since(*time) > MAX_AGE) {
            self.entries.pop_front();
        }
        if self.last.is_some_and(|time| now.saturating_duration_since(time) < INTERVAL) { return None }
        let (_, entry) = self.entries.pop_front()?;
        self.last = Some(now);
        Some(entry)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overlapping_polls_keep_order_and_do_not_overwrite_visible_card() {
        let now = Instant::now();
        let mut q = Pending::new();
        for n in 0..4 { q.push(now, n); }
        assert_eq!(q.next(now), Some(0));
        q.push(now, 4);
        assert_eq!(q.next(now), None);
        for n in 1..=4 { assert_eq!(q.next(now + INTERVAL*n), Some(n)); }
        assert!(q.is_empty());
    }
    #[test]
    fn evicts_oldest_and_never_replays_a_dismissed_or_stale_item() {
        let now = Instant::now();
        let mut q = Pending::new();
        for n in 0..=LIMIT { q.push(now, n); }
        assert_eq!(q.next(now), Some(1));
        q.retain(|n| *n != 2);
        assert_eq!(q.next(now+INTERVAL), Some(3));
        assert_eq!(q.next(now+MAX_AGE+INTERVAL), None);
        assert!(q.is_empty());
    }
    #[test]
    fn disabled_permission_or_blocked_display_drops_the_whole_backlog() {
        let t = Instant::now();
        let mut q = Pending::new();
        q.push(t, 1); q.push(t, 2);
        assert_eq!(q.next(t), Some(1));
        q.clear();
        assert_eq!(q.next(t+INTERVAL), None);
        q.push(t, 3);
        assert_eq!(q.next(t), Some(3));
    }
}
