//! Calendar reminders in local time. A repeat rule follows the optional clock, e.g. 3pm /weekdays sync.
//! New series live in a separate, versioned APPDATA file so pre-series builds only read and write
//! their usual one-shot file. Recognized reminders already in that file keep their original store.

use std::{collections::HashSet, io, path::{Path, PathBuf}, sync::{LazyLock, Mutex}};

mod repeat;
mod text;
mod time;
pub use repeat::Every;
use repeat::repeating;
use repeat::{day_rows, month_days, next_after, occurs};
#[cfg(test)]
use text::to_line;
use time::clock;
use time::bad_time;

type Day = (i32, i32, i32); // y, m, d
type When = (i32, i32, i32, i32, i32); // y, m, d, hh, mm

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Store { Legacy, Series }

impl Store {
    const BOTH: [Self; 2] = [Self::Legacy, Self::Series];

    fn file(self, dir: &Path) -> PathBuf {
        dir.join(match self {
            Self::Legacy => "topbar-reminders.txt",
            Self::Series => "topbar-reminders-series-v1.txt",
        })
    }
}


#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Rem {
    pub at: When, // of one that repeats: the next time
    pub text: String,
    pub every: Every,
    store: Store,
}

#[derive(Default)]
struct Queue {
    rows: [Vec<Rem>; 2],
    shown: [HashSet<Rem>; 2],
}

impl Queue {
    fn load(dir: &Path) -> Self {
        Self {
            rows: Store::BOTH.map(|store| read_file(&store.file(dir)).map(|s| text::rows(&s, store)).unwrap_or_default()),
            ..Self::default()
        }
    }

    fn all(&self) -> impl Iterator<Item = &Rem> { self.rows.iter().flatten() }

    fn add(&mut self, dir: &Path, r: Rem) -> io::Result<()> {
        let store = r.store;
        change_at(&store.file(dir), store, &mut self.rows[store as usize], |v| v.push(r))
    }

    fn remove(&mut self, dir: &Path, r: &Rem) -> io::Result<()> {
        let store = r.store;
        change_at(&store.file(dir), store, &mut self.rows[store as usize], |v| {
            if let Some(i) = v.iter().position(|x| x == r) { v.remove(i); }
        })
    }

    fn check(&mut self, dir: &Path, n: When) -> Vec<Rem> {
        let mut due = Vec::new();
        for store in Store::BOTH {
            let i = store as usize;
            if self.rows[i].first().is_some_and(|r| r.at <= n) {
                due.extend(due_at(&store.file(dir), store, &mut self.rows[i], &mut self.shown[i], n));
            }
        }
        due.sort_by_key(|r| r.at);
        due
    }
}

static LIST: LazyLock<Mutex<Queue>> = LazyLock::new(|| Mutex::new(directory().map(|dir| Queue::load(&dir)).unwrap_or_default()));

fn directory() -> io::Result<PathBuf> {
    let app_data = std::env::var_os("APPDATA").filter(|p| !p.is_empty())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "APPDATA"))?;
    Ok(PathBuf::from(app_data))
}

fn read_file(path: &Path) -> io::Result<String> {
    match std::fs::read_to_string(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        result => result,
    }
}

/// Re-read the current file before each mutation. Only publish the new queue after its atomic write succeeds.
fn change_at<T>(path: &Path, store: Store, cache: &mut Vec<Rem>, f: impl FnOnce(&mut Vec<Rem>) -> T) -> io::Result<T> {
    let original = read_file(path)?;
    let mut rows = text::rows(&original, store);
    let value = f(&mut rows);
    rows.sort_by_key(|r| r.at);
    let edited = text::rewrite(&original, &rows, store);
    if original != edited {
        winrust_common::style::write_atomic_bytes(path, edited.as_bytes())?;
    }
    *cache = rows;
    Ok(value)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InputError { Time, Repeat, Text }

/// "15:30 call mum" → 15:30 on `day`; without a time: 09:00, or an hour from now when the day is today.
pub fn parse(input: &str, day: (i32, i32, i32), now: (i32, i32, i32, i32, i32)) -> Result<Rem, InputError> {
    let s: String = input.chars().map(|c| if c == '|' || c.is_control() { ' ' } else { c }).collect();
    let s = s.trim();
    if s.is_empty() {
        return Err(InputError::Text);
    }
    let (first, rest) = s.split_once(char::is_whitespace).unwrap_or((s, ""));
    if bad_time(s) { return Err(InputError::Time) }
    let timed = clock(first);
    let ((h, m), text) = match timed {
        Some(hm) => (hm, if rest.trim().is_empty() { "Reminder" } else { rest.trim() }),
        None => {
            let later = (now.3 * 60 + now.4 + 60).min(23 * 60 + 59);
            (if day == (now.0, now.1, now.2) { (later / 60, later % 60) } else { (9, 0) }, s)
        }
    };
    let (tag, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    let every = match tag.to_ascii_lowercase().as_str() {
        "/daily" => Every::Day,
        "/weekdays" => Every::Weekday,
        "/weekly" => Every::Week,
        "/monthly" => Every::Month(day.2),
        "/weekends" => Every::Selected(repeat::WeekMask::WEEKEND),
        rule if rule.starts_with('/') => Every::Selected(repeat::WeekMask::parse(rule).ok_or(InputError::Repeat)?),
        _ => Every::Once,
    };
    let text = if every == Every::Once { text } else { rest.trim() };
    if every != Every::Once && text.starts_with(['/', ',']) { return Err(InputError::Repeat) }
    if text.is_empty() { return Err(InputError::Text) }
    // Older topbar releases parse a recurrence as a one-shot, then erase its rule on any save.
    let store = if every == Every::Once { Store::Legacy } else { Store::Series };
    let r = Rem { at: (day.0, day.1, day.2, h, m), text: text.to_string(), every, store };
    Ok(repeating(r, every, now))
}

pub fn now() -> (i32, i32, i32, i32, i32) {
    use windows_sys::Win32::{Foundation::SYSTEMTIME, System::SystemInformation::GetLocalTime};
    let mut t: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut t) };
    (t.wYear as i32, t.wMonth as i32, t.wDay as i32, t.wHour as i32, t.wMinute as i32)
}

pub fn add(r: Rem) -> io::Result<()> {
    LIST.lock().unwrap().add(&directory()?, r)
}

pub fn remove(r: &Rem) -> io::Result<()> {
    LIST.lock().unwrap().remove(&directory()?, r)
}

pub fn marked_days((year, month): (i32, i32)) -> u32 {
    let queue = LIST.lock().unwrap();
    (1..=month_days(year, month)).filter(|&d| queue.all().any(|r| occurs(r, (year, month, d)))).fold(0, |bits, d| bits | (1 << d))
}

/// The reminders of one day, in time order.
pub fn on_day(d: (i32, i32, i32)) -> Vec<Rem> {
    day_rows(LIST.lock().unwrap().all(), d)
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
    let mut due = Vec::new();
    let mut pending = Vec::new();
    for mut r in v.drain(..end) {
        if r.every != Every::Once {
            let mut next = r.clone();
            next.at = next_after(&r, n);
            pending.push(next);
            let today = (n.0, n.1, n.2);
            let yesterday = (cutoff.0, cutoff.1, cutoff.2);
            let day = if occurs(&r, today) && (r.at.3, r.at.4) <= (n.3, n.4) { today }
                else if occurs(&r, yesterday) { yesterday } else { continue };
            r.at = (day.0, day.1, day.2, r.at.3, r.at.4);
        }
        if r.at >= cutoff { due.push(r); }
    }
    v.extend(pending);
    v.sort_by_key(|r| r.at);
    due.sort_by_key(|r| r.at);
    Some(due)
}

/// A locked or temporarily unreadable file must not silence alarms. Only suppress occurrences already
/// displayed by this process while it retries the disk update; no unknown data is rewritten.
fn due_at(path: &Path, store: Store, cache: &mut Vec<Rem>, shown: &mut HashSet<Rem>, n: When) -> Vec<Rem> {
    let mut due = None;
    let saved = change_at(path, store, cache, |v| due = Some(take_due(v, n).unwrap_or_default())).is_ok();
    let due = due.unwrap_or_else(|| take_due(&mut cache.clone(), n).unwrap_or_default());
    let fresh = due.iter().filter(|r| !shown.contains(*r)).cloned().collect();
    if saved { shown.clear(); } else {
        let cutoff = oldest_fresh(n);
        shown.retain(|r| r.at >= cutoff);
        shown.extend(due);
    }
    fresh
}

/// Called every second: show recently due reminders together and discard expired entries silently.
pub fn check() {
    let n = now();
    // Times resolve to a minute. Do not hammer a locked file on every taskbar tick.
    thread_local! {
        static LAST_TRY: std::cell::Cell<Option<When>> = const { std::cell::Cell::new(None) };
    }
    if LAST_TRY.replace(Some(n)) == Some(n) { return }
    let Ok(dir) = directory() else { return };
    let due = LIST.lock().unwrap().check(&dir, n);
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
fn line(l: &str) -> Option<Rem> { text::line(l, Store::Legacy) }

#[cfg(test)]
mod tests {
    use super::*;
    const NOW: (i32, i32, i32, i32, i32) = (2026, 12, 9, 14, 30);

    fn reminder(at: (i32, i32, i32, i32, i32), text: &str) -> Rem {
        Rem { at, text: text.into(), every: Every::Once, store: Store::Legacy }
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
        assert!(parse("25:00 x", (2026, 12, 10), NOW).is_err());
        assert!(parse("   ", (2026, 12, 10), NOW).is_err());
        assert_eq!(parse("9:05 a|b", (2026, 12, 10), NOW).unwrap().text, "a b");
    }

    #[test]
    fn file_line_round_trip() {
        let r = Rem { at: (2026, 1, 2, 3, 4), text: "x y".into(), every: Every::Once, store: Store::Legacy };
        assert_eq!(line("2026-01-02 03:04|x y"), Some(r));
    }
}

#[cfg(test)]
mod recurring_tests {
    use super::*;

    #[test]
    fn custom_days_survive_restart_and_roll_over() {
        let now = (2026, 12, 25, 16, 0);
        let r = parse("09:30 /mon,wed,fri sync", (2026, 12, 25), now).unwrap();
        assert_eq!(r.at, (2026, 12, 28, 9, 30));
        assert_eq!(r.text, "sync");
        assert_eq!(next_after(&r, r.at), (2026, 12, 30, 9, 30));
        assert_eq!(text::line(to_line(&r).trim_end(), Store::Series), Some(r));
        let sat = parse("10:00 /weekends walk", (2026, 12, 25), now).unwrap();
        assert_eq!(sat.at, (2026, 12, 26, 10, 0));
        assert_eq!(next_after(&sat, sat.at), (2026, 12, 27, 10, 0));
    }

    #[test]
    fn corrupt_schedule_is_never_queued() {
        for row in ["2026-02-29 10:00|x", "2026-12-25 24:10|x", "2026-12-25 09:00:days0|x", "2026-12-25 09:00:days128|x"] {
            assert!(line(row).is_none(), "{row}");
        }
    }

    #[test]
    fn mistakes_stay_in_the_editor_instead_of_becoming_one_time_reminders() {
        let day = (2026, 12, 31);
        let now = (2026, 12, 31, 8, 0);
        for input in ["/daliy task", "9am /mon,mno task", "/mon, wed task", "/mon ,wed task", "/daily /weekly task"] {
            assert_eq!(parse(input, day, now), Err(InputError::Repeat), "{input}");
        }
        for input in ["24:00 task", "09: task", "9:3:5 task", "0pm task", "123pm task"] {
            assert_eq!(parse(input, day, now), Err(InputError::Time), "{input}");
        }
        assert_eq!(parse("/weekends", day, now), Err(InputError::Text));
        assert_eq!(parse("9am\u{a0}/daily\u{a0}task", day, now).unwrap().every, Every::Day);
        assert_eq!(parse("Read /home/todo", day, now).unwrap().every, Every::Once);
    }

    #[test]
    fn restart_and_wall_clock_jumps_do_not_replay_a_series_twice() {
        let mut q = vec![line("2026-03-28 02:30:daily|review").unwrap()];
        let spring = (2026, 3, 29, 3, 0); // 02:30 did not occur on the wall clock
        assert_eq!(take_due(&mut q, spring).unwrap()[0].at, (2026, 3, 29, 2, 30));
        q = text::rows(&text::rewrite("", &q, Store::Legacy), Store::Legacy);
        assert_eq!(q[0].at, (2026, 3, 30, 2, 30));
        let fall = (2026, 10, 25, 2, 30);
        assert_eq!(take_due(&mut q, fall).unwrap().len(), 1);
        assert!(take_due(&mut q, (2026, 10, 25, 2, 0)).is_none());
        assert!(take_due(&mut q, fall).is_none());
    }

    #[test]
    fn edits_keep_external_rows_and_read_or_write_errors_do_not_change_the_queue() {
        use std::{fs, os::windows::fs::OpenOptionsExt, time::{SystemTime, UNIX_EPOCH}};
        let id = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let path = std::env::temp_dir().join(format!("elevenrust-rem-{}-{id}.txt", std::process::id()));
        let old = "2026-12-31 9:05|old";
        let late = "2027-01-01 10:30|added outside";
        let unknown = "2027-01-02 09:00:future-rule|leave me alone";
        let original = format!("\u{feff}# someone’s note\r\n{old}\r\n\r\n{old}\r\n{late}\r\n{unknown}");
        fs::write(&path, &original).unwrap();
        let mut cache = vec![line(old).unwrap()]; // stale view, before the external edit
        let new = line("2027-01-01 23:30:days17|task").unwrap();
        change_at(&path, Store::Legacy, &mut cache, |rows| { rows.remove(0); rows.push(new.clone()); }).unwrap();
        let expected = format!("\u{feff}# someone’s note\r\n{old}\r\n\r\n{late}\r\n{unknown}\r\n2027-01-01 23:30:days17|task\r\n");
        assert_eq!(fs::read_to_string(&path).unwrap(), expected);
        assert_eq!(cache, text::rows(&expected, Store::Legacy));
        let held = fs::OpenOptions::new().read(true).share_mode(1).open(&path).unwrap();
        let previous = cache.clone();
        assert!(change_at(&path, Store::Legacy, &mut cache, |v| v.clear()).is_err());
        assert_eq!(cache, previous);
        assert_eq!(fs::read_to_string(&path).unwrap(), expected);
        let mut shown = std::collections::HashSet::new();
        let now = (2027, 1, 1, 10, 30);
        assert_eq!(due_at(&path, Store::Legacy, &mut cache, &mut shown, now), vec![line(late).unwrap()]);
        assert!(due_at(&path, Store::Legacy, &mut cache, &mut shown, now).is_empty());
        assert_eq!(fs::read_to_string(&path).unwrap(), expected);
        drop(held);
        assert!(due_at(&path, Store::Legacy, &mut cache, &mut shown, now).is_empty()); // retry saves, without a second alert
        assert!(!fs::read_to_string(&path).unwrap().contains(late));
        let previous = cache.clone();
        fs::write(&path, [0xff, 0x00]).unwrap();
        assert!(change_at(&path, Store::Legacy, &mut cache, |v| v.clear()).is_err());
        assert_eq!(cache, previous);
        assert_eq!(fs::read(&path).unwrap(), [0xff, 0x00]);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn an_old_topbar_save_cannot_turn_a_new_series_into_a_one_shot() {
        use std::fs;
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("elevenrust-rem-series-{}-{stamp}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let legacy = dir.join("topbar-reminders.txt");
        let series = dir.join("topbar-reminders-series-v1.txt");
        let one_shot = "2027-01-01 09:30|old one-shot";
        fs::write(&legacy, format!("{one_shot}\n")).unwrap();

        let r = parse("10:30 /daily sync", (2027, 1, 1), (2027, 1, 1, 8, 0)).unwrap();
        let mut queue = Queue::load(&dir);
        queue.add(&dir, r.clone()).unwrap();

        // 0.8.25 ignores the recurrence suffix when reading and writes only HH:MM on the next save.
        let old_save: String = fs::read_to_string(&legacy).unwrap().lines().map(|line| {
            let (when, title) = line.split_once('|').unwrap();
            let minute = when.split(':').take(2).collect::<Vec<_>>().join(":");
            format!("{minute}|{title}\n")
        }).collect();
        fs::write(&legacy, format!("{old_save}2027-01-01 12:00|created in old topbar\n")).unwrap();
        let legacy_after = fs::read_to_string(&legacy).unwrap();
        let saved = read_file(&series).unwrap();
        let mut reopened = Queue::load(&dir);
        let next = parse("15:00 new one-shot", (2027, 1, 1), (2027, 1, 1, 8, 0)).unwrap();
        reopened.add(&dir, next).unwrap();
        let legacy_with_new = fs::read_to_string(&legacy).unwrap();
        let series_with_new = fs::read_to_string(&series).unwrap();
        fs::remove_file(series).unwrap();
        fs::remove_file(legacy).unwrap();
        fs::remove_dir(dir).unwrap();

        assert_eq!(legacy_after, format!("{one_shot}\n2027-01-01 12:00|created in old topbar\n"));
        assert_eq!(legacy_with_new, format!("{legacy_after}2027-01-01 15:00|new one-shot\n"));
        assert_eq!(series_with_new, saved);
        assert_eq!(text::rows(&saved, Store::Series), vec![r]);
        let rows = day_rows(reopened.all(), (2027, 1, 1));
        assert_eq!(rows.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(), ["old one-shot", "sync", "created in old topbar", "new one-shot"]);
    }

    #[test]
    fn series_mutations_preserve_legacy_and_do_not_depend_on_its_writability() {
        use std::{fs, os::windows::fs::OpenOptionsExt};
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("elevenrust-rem-provenance-{}-{stamp}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let legacy = Store::Legacy.file(&dir);
        let sidecar = Store::Series.file(&dir);
        let legacy_raw = "2027-01-01 10:30:daily|sync\n2027-01-02 09:00:future-rule|legacy unknown\n";
        let sidecar_raw = "2027-01-01 07:00|manual line\n2027-01-02 09:00:future-rule|sidecar unknown\n";
        fs::write(&legacy, legacy_raw).unwrap();
        fs::write(&sidecar, sidecar_raw).unwrap();
        let mut queue = Queue::load(&dir);
        assert_eq!(queue.all().count(), 1);

        let day = (2027, 1, 1);
        let early = (2027, 1, 1, 8, 0);
        let r = parse("10:30 /daily sync", day, early).unwrap();
        let held = fs::OpenOptions::new().read(true).share_mode(1).open(&legacy).unwrap();
        assert!(queue.add(&dir, parse("11:00 one-shot", day, early).unwrap()).is_err());
        queue.add(&dir, r.clone()).unwrap();
        assert_eq!(queue.all().count(), 2);
        queue.remove(&dir, &r).unwrap(); // Do not delete the identically scheduled legacy series.
        assert_eq!(queue.all().count(), 1);
        assert_eq!(fs::read_to_string(&legacy).unwrap(), legacy_raw);
        assert_eq!(fs::read_to_string(&sidecar).unwrap(), sidecar_raw);

        queue.add(&dir, r).unwrap();
        let due = queue.check(&dir, (2027, 1, 1, 10, 30));
        assert_eq!(due.iter().map(|r| r.store).collect::<Vec<_>>(), Store::BOTH);
        assert_eq!(fs::read_to_string(&legacy).unwrap(), legacy_raw);
        assert_eq!(fs::read_to_string(&sidecar).unwrap(), format!("{sidecar_raw}2027-01-02 10:30:daily|sync\n"));

        drop(held);
        assert!(queue.check(&dir, (2027, 1, 1, 10, 31)).is_empty());
        assert_eq!(fs::read_to_string(&legacy).unwrap(), "2027-01-02 09:00:future-rule|legacy unknown\n2027-01-02 10:30:daily|sync\n");
        fs::remove_file(sidecar).unwrap();
        fs::remove_file(legacy).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn friday_skips_the_weekend_and_reloads() {
        let now = (2026, 12, 25, 16, 0);
        let r = parse("3pm /weekdays sync", (2026, 12, 25), now).unwrap();
        assert_eq!(r.at, (2026, 12, 28, 15, 0));
        assert_eq!(r.text, "sync");
        assert_eq!(text::line("2026-12-28 15:00:weekdays|sync", Store::Series), Some(r));
    }

    #[test]
    fn month_end_returns_to_the_31st() {
        let mut q = vec![line("2028-01-31 10:00:monthly31|bills").unwrap()];
        assert_eq!(take_due(&mut q, (2028, 1, 31, 10, 0)).unwrap().len(), 1);
        assert_eq!(q.first().map(|r| r.at), Some((2028, 2, 29, 10, 0)));
        take_due(&mut q, (2028, 2, 29, 10, 0));
        assert_eq!(q[0].at, (2028, 3, 31, 10, 0));
    }

    #[test]
    fn missed_weeks_only_replay_the_latest_due_occurrence() {
        let mut q = vec![line("2026-01-01 11:00:daily|review").unwrap()];
        let due = take_due(&mut q, (2026, 12, 28, 11, 1)).unwrap();
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].at, (2026, 12, 28, 11, 0));
        assert_eq!(q[0].at, (2026, 12, 29, 11, 0));
        assert!(take_due(&mut q, (2026, 12, 28, 11, 2)).is_none());
    }
}
