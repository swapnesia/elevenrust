/// Rank a lowercase app name: name prefix (0), word prefix (1), initials (2), then substring (3).
/// Start and Search pass the same precomputed initials and query character count.
pub fn score_pre(lower: &str, initials: &str, q: &str, q_chars: usize) -> Option<u8> {
    if q.is_empty() { return None; }
    if lower.starts_with(q) { return Some(0); }
    let by_initials = q_chars >= 2 && initials.starts_with(q);
    // Most apps do not match a keystroke. Avoid splitting every name into Unicode words on a miss.
    if !lower.contains(q) { return by_initials.then_some(2); }
    if lower.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(q)) { Some(1) }
    else if by_initials { Some(2) } else { Some(3) }
}

#[cfg(test)]
mod tests {
    use super::score_pre;

    // Keep the order of prefix, later word, initials and substring matches stable across both UIs.
    #[test]
    fn ranks_match_reference_for_unicode_punctuation_and_partial_input() {
        for name in ["visual studio code", "files / shell", "winrust settings", "системный монитор",
            "écran・réglages", "тест—пуск", "应用 设置", "a-a-aa.a", "árbol 4", "", "a\u{301}bc"] {
            let initials: String = name.split(|c: char| !c.is_alphanumeric()).filter_map(|w| w.chars().next()).collect();
            let boundaries: Vec<_> = name.char_indices().map(|(i, _)| i).chain([name.len()]).collect();
            let mut queries = vec!["", "zz", "ws", "vs", "s", "ё", "/", "—", "应用", "a a", "sm", initials.as_str()];
            for (i, &start) in boundaries.iter().enumerate() {
                for &end in &boundaries[i..] { queries.push(&name[start..end]); }
            }
            for q in queries {
                let n = q.chars().count();
                let expected = if q.is_empty() { None } else if name.starts_with(q) { Some(0) }
                    else if name.split(|c: char| !c.is_alphanumeric()).any(|w| !w.is_empty() && w.starts_with(q)) { Some(1) }
                    else if n >= 2 && initials.starts_with(q) { Some(2) } else if name.contains(q) { Some(3) } else { None };
                assert_eq!(score_pre(name, &initials, q, n), expected, "{name:?} / {q:?}");
            }
        }
    }
}
