//! One reminder as a line of the file, and back.

use super::{Every, Rem, Store, month_days};

pub(super) fn line(l: &str, store: Store) -> Option<Rem> {
    let (when, text) = l.split_once('|')?;
    let (date, time) = when.split_once(' ')?;
    let mut d = date.split('-').map(|x| x.parse::<i32>());
    let mut t = time.split(':');
    let at = (d.next()?.ok()?, d.next()?.ok()?, d.next()?.ok()?, t.next()?.parse().ok()?, t.next()?.parse().ok()?);
    // only a date that exists can be counted on from
    let real = (1..=9999).contains(&at.0) && (1..=12).contains(&at.1) && (1..=month_days(at.0, at.1)).contains(&at.2);
    if !real || !(0..24).contains(&at.3) || !(0..60).contains(&at.4) || d.next().is_some() {
        return None;
    }
    let every = match t.next() {
        Some("daily") => Every::Day,
        Some("weekdays") => Every::Weekday,
        Some("weekly") => Every::Week,
        Some(m) if m.starts_with("days") => Every::Selected(super::repeat::WeekMask::new(m[4..].parse().ok()?)?),
        Some(m) => Every::Month(m.strip_prefix("monthly")?.parse().ok().filter(|d| (1..=31).contains(d))?),
        None => Every::Once,
    };
    if t.next().is_some() || (store == Store::Series && every == Every::Once) { return None; }
    Some(Rem { at, text: text.to_string(), every, store })
}

pub(super) fn to_line(r: &Rem) -> String {
    let every = match r.every {
        Every::Once => String::new(),
        Every::Day => ":daily".into(),
        Every::Weekday => ":weekdays".into(),
        Every::Selected(mask) => format!(":days{}", mask.bits()),
        Every::Week => ":weekly".into(),
        Every::Month(d) => format!(":monthly{d}"),
    };
    format!("{:04}-{:02}-{:02} {:02}:{:02}{every}|{}\n", r.at.0, r.at.1, r.at.2, r.at.3, r.at.4, r.text)
}

pub(super) fn rows(original: &str, store: Store) -> Vec<Rem> {
    let mut rows: Vec<_> = original.strip_prefix('\u{feff}').unwrap_or(original).lines().filter_map(|l| line(l, store)).collect();
    rows.sort_by_key(|r| r.at);
    rows
}

/// Keep unrecognised records, BOM, line endings and the original spelling of unchanged reminders.
/// Count equal records separately: removing one of two identical reminders must not remove both.
pub(super) fn rewrite(original: &str, wanted: &[Rem], store: Store) -> String {
    let mut remaining = std::collections::HashMap::new();
    for r in wanted { *remaining.entry(r).or_insert(0usize) += 1; }
    let mut take = |r: &Rem| remaining.get_mut(r).is_some_and(|n| {
        if *n == 0 { return false; }
        *n -= 1;
        true
    });
    let body = original.strip_prefix('\u{feff}').unwrap_or(original);
    let mut out = String::from(&original[..original.len() - body.len()]);
    for chunk in body.split_inclusive('\n') {
        let record = chunk.strip_suffix('\n').map_or(chunk, |s| s.strip_suffix('\r').unwrap_or(s));
        if line(record, store).as_ref().is_none_or(&mut take) { out.push_str(chunk); }
    }
    let eol = if body.contains("\r\n") { "\r\n" } else { "\n" };
    for r in wanted.iter().filter(|r| take(r)) {
        if !out.is_empty() && out != "\u{feff}" && !out.ends_with('\n') { out.push_str(eol); }
        let encoded = to_line(r);
        out.push_str(encoded.trim_end_matches('\n'));
        out.push_str(eol);
    }
    out
}
