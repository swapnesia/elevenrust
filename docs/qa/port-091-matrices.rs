//! Independent native probes against the same Rust modules that the Windows apps compile.
//! No window activation, input capture, network, registry or installation. See the integration audit.
#![allow(dead_code, unused_imports)]
#[path = "../../plugins/topbar/src/clip/ui/mod.rs"]
mod ui;
#[path = "../../common/src/search/wildcard.rs"]
mod wc;
// Production takes this limit from the parent Notepad module.
const MAX: u64 = 50 << 20;
#[path = "../../plugins/wintools/src/notepad_replace.rs"]
mod planner;

#[test]
fn screenshot_actions_fit_and_are_clickable_in_twenty_work_areas() {
    use ui::{Rect, hit_sel_bar, sel_bar_layout};
    let displays = [(1920, 1080, 1.0), (2560, 1440, 1.5), (3840, 2160, 2.0),
                    (1280, 720, 1.75), (1080, 1920, 1.5)];
    let offsets = [(0, 0), (-1920, 100), (312, 1150), (-1080, -1920)];
    for (width, height, scale) in displays {
        for (edge, (x, y)) in offsets.into_iter().enumerate() {
            let crop = Rect { left: x, top: y, right: x + width, bottom: y + height };
            let mut work = crop;
            match edge {
                0 => work.left += 60,
                1 => work.top += 60,
                2 => work.right -= 60,
                _ => work.bottom -= 60,
            }
            let avoid = Rect { left: work.left, top: work.top, right: work.left, bottom: work.top };
            let layout = sel_bar_layout(crop, work, avoid, false, true, scale);
            let panel = layout.bar;
            assert!(panel.top >= work.top && panel.left >= work.left &&
                    panel.bottom <= work.bottom && panel.right <= work.right,
                    "{width}x{height}, scale={scale}, edge={edge}, panel={panel:?}, work={work:?}");
            for &(action, item) in &layout.items {
                let center = ((item.left + item.right) / 2, (item.top + item.bottom) / 2);
                assert_eq!(hit_sel_bar(&layout, center), Some(action));
            }
        }
    }
}

fn words(alphabet: &[char], limit: usize) -> Vec<String> {
    let mut frontier = vec![String::new()];
    let mut all = frontier.clone();
    for _ in 0..limit {
        frontier = frontier.iter().flat_map(|s| alphabet.iter().map(move |c| format!("{s}{c}"))).collect();
        all.extend(frontier.iter().cloned());
    }
    all
}

// Reference uses dynamic programming; the production matcher retries the last wildcard instead.
fn reference_glob(name: &str, pattern: &str) -> bool {
    let text: Vec<char> = name.to_lowercase().chars().collect();
    let mut last = vec![false; text.len() + 1];
    last[0] = true;
    for p in pattern.chars() {
        let mut next = vec![false; text.len() + 1];
        next[0] = p == '*' && last[0];
        for (i, c) in text.iter().enumerate() {
            next[i + 1] = if p == '*' { last[i + 1] || next[i] } else { last[i] && (p == '?' || *c == p) };
        }
        last = next;
    }
    *last.last().unwrap()
}

#[test]
fn filename_matcher_agrees_with_reference_in_94501_cases() {
    let names = words(&['A', 'б', '😀'], 4);
    let patterns = words(&['a', 'б', '😀', '*', '?'], 4);
    assert_eq!(names.len() * patterns.len(), 94_501);
    for name in &names {
        for pattern in &patterns {
            assert_eq!(wc::wildcard_match(name, pattern), reference_glob(name, pattern),
                       "name={name:?} pattern={pattern:?}");
        }
    }
}

#[test]
fn replace_all_matches_std_in_27280_cases_and_tracks_end_of_text() {
    let alphabet = ['a', 'b', 'я', '😂'];
    let all_texts = words(&alphabet, 4);
    let needles = words(&alphabet, 2);
    let mut count = 0;
    for text in &all_texts {
        for needle in needles.iter().skip(1) {
            for with in ["", "яЯ", "😂", "aba"] {
                let plan = planner::Plan::new(text, needle, with, true).unwrap();
                let expected = text.replace(needle, with);
                let (utf16, end_caret) = plan.build(text.encode_utf16().count()).unwrap();
                let output = utf16.strip_suffix(&[0]).expect("RichEdit requires NUL termination");
                assert_eq!(plan.count, text.matches(needle).count());
                assert_eq!(String::from_utf16(output).unwrap(), expected);
                assert_eq!(end_caret, expected.encode_utf16().count());
                count += 1;
            }
        }
    }
    assert_eq!(count, 27_280);
}
