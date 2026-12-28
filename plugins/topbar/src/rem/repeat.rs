//! How reminders repeat: the days they fall on, their next time, and what happens to a missed one.

use super::{Day, Rem, When};

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum Every {
    #[default]
    Once,
    Day,
    Weekday,
    Selected(WeekMask),
    Week,
    Month(i32), // the day of the month it was set for: `at` has an earlier one in a shorter month
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct WeekMask(u8);

impl WeekMask {
    pub(super) const WEEKEND: Self = Self(0b1100000);

    pub(super) fn new(bits: u8) -> Option<Self> {
        (1..=127).contains(&bits).then_some(Self(bits))
    }

    pub(super) fn bits(self) -> u8 { self.0 }

    pub(super) fn parse(tag: &str) -> Option<Self> {
        let days = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
        let mut bits = 0;
        for name in tag.strip_prefix('/')?.split(',') {
            let bit = 1 << days.iter().position(|day| day.eq_ignore_ascii_case(name))?;
            if bits & bit != 0 { return None; }
            bits |= bit;
        }
        Self::new(bits)
    }
}

pub(super) fn month_days(y: i32, m: i32) -> i32 {
    let first = |y: i32, m: i32| days_from_civil(y, m as u32, 1);
    if m == 12 { 31 } else { first(y, m + 1) - first(y, m) }
}

pub(super) fn next_day((y, m, d): Day) -> Day {
    if d < month_days(y, m) { (y, m, d + 1) } else if m < 12 { (y, m + 1, 1) } else { (y + 1, 1, 1) }
}

/// Those of `rows` on day `d` by their hour: the list itself goes by each one's next time, a repeating one's may be today.
pub(super) fn day_rows<'a>(rows: impl Iterator<Item = &'a Rem>, d: Day) -> Vec<Rem> {
    let mut v: Vec<Rem> = rows.filter(|r| occurs(r, d)).cloned().collect();
    v.sort_by_key(|r| (r.at.3, r.at.4));
    v
}

/// Is `r` set for this day? One that repeats: from its next time on.
pub(super) fn occurs(r: &Rem, day: Day) -> bool {
    let start = (r.at.0, r.at.1, r.at.2);
    let days = |d: Day| days_from_civil(d.0, d.1 as u32, d.2 as u32);
    match r.every {
        Every::Once => day == start,
        Every::Day => day >= start,
        Every::Weekday => day >= start && (days(day) + 3).rem_euclid(7) < 5,
        Every::Selected(mask) => day >= start && mask.bits() & (1 << (days(day) + 3).rem_euclid(7)) != 0,
        Every::Week => day >= start && (days(day) - days(start)) % 7 == 0,
        Every::Month(d) => day >= start && day.2 == d.min(month_days(day.0, day.1)), // the 31st: the last day of a shorter month
    }
}

/// The first time of `r` after `n`; the ones in between are skipped. By the clock on the wall, so daylight saving does not
/// move it; a time in the hour the clock skips is due when it jumps, one in the hour it repeats is due once.
pub(super) fn next_after(r: &Rem, n: When) -> When {
    if r.every == Every::Once {
        return r.at;
    }
    let mut day = (r.at.0, r.at.1, r.at.2).max((n.0, n.1, n.2));
    loop {
        let at = (day.0, day.1, day.2, r.at.3, r.at.4);
        if at > n && occurs(r, day) {
            return at;
        }
        day = next_day(day);
    }
}

/// `r` made to repeat, on the weekday or the day of the month it is for. A first time already gone is skipped.
pub fn repeating(mut r: Rem, every: Every, now: When) -> Rem {
    r.every = if let Every::Month(_) = every { Every::Month(r.at.2) } else { every };
    r.at = next_after(&r, now);
    r
}

fn days_from_civil(y: i32, m: u32, d: u32) -> i32 {
    let y = y - if m <= 2 { 1 } else { 0 };
    let era = (if y >= 0 { y } else { y - 399 }) / 400;
    let yoe = (y - era * 400) as u32;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i32 - 719_468
}

#[test]
fn selected_days_require_distinct_complete_names() {
    for tag in ["/mon,Monday", "/mon,,wed", "/mon,", "/mon,MON", "/,fri"] {
        assert!(WeekMask::parse(tag).is_none(), "{tag}");
    }
    assert_eq!(WeekMask::parse("/MON,fri").unwrap().bits(), 17);
}
