//! Reminders of the calendar flyout: added for a day with "HH:MM text", kept in `%APPDATA%\topbar-reminders.txt`
//! (one `yyyy-mm-dd hh:mm|text` per line), shown in a message box when they fall due.

use std::sync::{LazyLock, Mutex};

#[derive(Clone, Debug, PartialEq)]
pub struct Rem {
    pub at: (i32, i32, i32, i32, i32), // y, m, d, hh, mm
    pub text: String,
}

static LIST: LazyLock<Mutex<Vec<Rem>>> = LazyLock::new(|| Mutex::new(load()));

fn file() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("topbar-reminders.txt")
}

fn load() -> Vec<Rem> {
    let mut v: Vec<Rem> = std::fs::read_to_string(file()).unwrap_or_default().lines().filter_map(line).collect();
    v.sort_by_key(|r| r.at);
    v
}

fn line(l: &str) -> Option<Rem> {
    let (when, text) = l.split_once('|')?;
    let (date, time) = when.split_once(' ')?;
    let mut d = date.split('-').map(|x| x.parse::<i32>());
    let mut t = time.split(':').map(|x| x.parse::<i32>());
    let at = (d.next()?.ok()?, d.next()?.ok()?, d.next()?.ok()?, t.next()?.ok()?, t.next()?.ok()?);
    Some(Rem { at, text: text.to_string() })
}

fn save(v: &[Rem]) {
    let s: String = v.iter().map(|r| format!("{:04}-{:02}-{:02} {:02}:{:02}|{}\n", r.at.0, r.at.1, r.at.2, r.at.3, r.at.4, r.text)).collect();
    let _ = std::fs::write(file(), s);
}

/// "15:30 call mum" → 15:30 on `day`; without a time: 09:00, or an hour from now when the day is today.
pub fn parse(input: &str, day: (i32, i32, i32), now: (i32, i32, i32, i32, i32)) -> Option<Rem> {
    let s: String = input.chars().map(|c| if c == '|' || c.is_control() { ' ' } else { c }).collect();
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let (first, rest) = s.split_once(' ').unwrap_or((s, ""));
    let timed = first.split_once(':').and_then(|(h, m)| Some((h.parse::<i32>().ok()?, m.parse::<i32>().ok()?))).filter(|&(h, m)| (0..24).contains(&h) && (0..60).contains(&m));
    let ((h, m), text) = match timed {
        Some(hm) => (hm, if rest.trim().is_empty() { "Reminder" } else { rest.trim() }),
        None => {
            let later = (now.3 * 60 + now.4 + 60).min(23 * 60 + 59);
            (if day == (now.0, now.1, now.2) { (later / 60, later % 60) } else { (9, 0) }, s)
        }
    };
    Some(Rem { at: (day.0, day.1, day.2, h, m), text: text.to_string() })
}

pub fn now() -> (i32, i32, i32, i32, i32) {
    use windows_sys::Win32::{Foundation::SYSTEMTIME, System::SystemInformation::GetLocalTime};
    let mut t: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut t) };
    (t.wYear as i32, t.wMonth as i32, t.wDay as i32, t.wHour as i32, t.wMinute as i32)
}

pub fn add(r: Rem) {
    let mut v = LIST.lock().unwrap();
    v.push(r);
    v.sort_by_key(|r| r.at);
    save(&v);
}

pub fn remove(r: &Rem) {
    let mut v = LIST.lock().unwrap();
    if let Some(i) = v.iter().position(|x| x == r) {
        v.remove(i);
        save(&v);
    }
}

/// The reminders of one day, in time order.
pub fn on_day(d: (i32, i32, i32)) -> Vec<Rem> {
    LIST.lock().unwrap().iter().filter(|r| (r.at.0, r.at.1, r.at.2) == d).cloned().collect()
}

/// Reminders use local calendar time, so the grace period starts yesterday at this same minute.
fn oldest_fresh((y, m, d, h, min): (i32, i32, i32, i32, i32)) -> (i32, i32, i32, i32, i32) {
    if d > 1 { return (y, m, d - 1, h, min) }
    if m == 1 { return (y - 1, 12, 31, h, min) }
    let month = m - 1;
    let last = match month {
        2 if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (y, month, last, h, min)
}

/// Drain all due entries from the sorted queue. An empty result still means stale entries were removed.
fn take_due(v: &mut Vec<Rem>, n: (i32, i32, i32, i32, i32)) -> Option<Vec<Rem>> {
    let end = v.partition_point(|r| r.at <= n);
    if end == 0 { return None }
    let cutoff = oldest_fresh(n);
    Some(v.drain(..end).filter(|r| r.at >= cutoff).collect())
}

/// Called every second: show recently due reminders together and discard expired entries silently.
pub fn check() {
    let n = now();
    let due = {
        let mut v = LIST.lock().unwrap();
        let Some(due) = take_due(&mut v, n) else { return };
        save(&v);
        due
    };
    if due.is_empty() { return } // pruning only: don't show an empty or stale notification
    for r in &due {
        crate::island::remind(&r.text); // the island shows it too, without taking the keyboard
    }
    std::thread::spawn(move || {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_SETFOREGROUND, MB_TOPMOST, MessageBoxW};
        let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
        let body: String = due.iter().map(|r| format!("{:02}:{:02}  {}", r.at.3, r.at.4, r.text)).collect::<Vec<_>>().join("\n");
        unsafe { MessageBoxW(std::ptr::null_mut(), wide(&body).as_ptr(), wide("Reminder").as_ptr(), MB_TOPMOST | MB_SETFOREGROUND | MB_ICONINFORMATION) };
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    const NOW: (i32, i32, i32, i32, i32) = (2026, 12, 9, 14, 30);

    fn reminder(at: (i32, i32, i32, i32, i32), text: &str) -> Rem {
        Rem { at, text: text.into() }
    }

    #[test]
    fn only_reminders_due_within_the_last_local_day_are_replayed() {
        let boundary = reminder((2026, 12, 31, 8, 15), "exactly one day late");
        let due_now = reminder((2027, 1, 1, 8, 15), "due now");
        let future = reminder((2027, 1, 1, 8, 16), "still pending");
        let mut pending = vec![
            reminder((2026, 12, 12, 13, 0), "weeks late"),
            reminder((2026, 12, 31, 8, 14), "one minute too old"),
            boundary.clone(),
            due_now.clone(),
            future.clone(),
        ];

        assert_eq!(take_due(&mut pending, (2027, 1, 1, 8, 15)), Some(vec![boundary, due_now]));
        assert_eq!(pending, vec![future]);
    }

    #[test]
    fn stale_only_is_drained_without_an_alert_and_is_not_replayed_next_tick() {
        let future = reminder((2026, 12, 14, 9, 0), "still pending");
        let mut pending = vec![reminder((2026, 12, 11, 8, 59), "stale"), future.clone()];
        let n = (2026, 12, 12, 9, 0);

        assert_eq!(take_due(&mut pending, n), Some(vec![]));
        assert_eq!(pending, vec![future]);
        assert_eq!(take_due(&mut pending, n), None);
    }

    #[test]
    fn march_first_uses_the_correct_last_day_of_february() {
        for (year, last_day) in [(1900, 28), (2000, 29), (2028, 29), (2029, 28)] {
            let yesterday = reminder((year, 2, last_day, 8, 0), "due yesterday");
            let mut pending = vec![reminder((year, 2, last_day, 7, 59), "stale"), yesterday.clone()];
            assert_eq!(take_due(&mut pending, (year, 3, 1, 8, 0)), Some(vec![yesterday]));
            assert!(pending.is_empty());
        }
    }

    #[test]
    fn timed_untimed_and_junk() {
        assert_eq!(parse("15:30 call mum", (2026, 12, 10), NOW).unwrap().at, (2026, 12, 10, 15, 30));
        assert_eq!(parse("buy milk", (2026, 12, 10), NOW).unwrap().at, (2026, 12, 10, 9, 0)); // other day: 09:00
        assert_eq!(parse("buy milk", (2026, 12, 9), NOW).unwrap().at, (2026, 12, 9, 15, 30)); // today: in an hour
        assert_eq!(parse("25:00 x", (2026, 12, 10), NOW).unwrap().text, "25:00 x"); // not a time: all text
        assert!(parse("   ", (2026, 12, 10), NOW).is_none());
        assert_eq!(parse("9:05 a|b", (2026, 12, 10), NOW).unwrap().text, "a b");
    }

    #[test]
    fn file_line_round_trip() {
        let r = Rem { at: (2026, 1, 2, 3, 4), text: "x y".into() };
        assert_eq!(line("2026-01-02 03:04|x y"), Some(r));
    }
}
