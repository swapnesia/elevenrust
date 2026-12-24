//! Default component selection for the installer window and `install all`.

pub(crate) const RUST_EXPLORER: &str = "rust-explorer";

pub(crate) fn selected_by_default(name: &str, installed: bool) -> bool {
    name != RUST_EXPLORER || installed
}

/// Resolve explicit names and "all" in installer table order, regardless of the argument order.
pub(crate) fn install_order<'a, I: Iterator<Item = usize>>(
    names: &[&'a str],
    defaults: impl Fn() -> I,
    find: impl Fn(&str) -> Option<usize>,
) -> Result<Vec<usize>, &'a str> {
    let mut indices = Vec::new();
    for &name in names {
        if name == "all" {
            indices.extend(defaults());
        } else {
            indices.push(find(name).ok_or(name)?);
        }
    }
    indices.sort_unstable();
    indices.dedup();
    Ok(indices)
}

/// What the window's button does with the switches: (to remove, to install). A switch says "I want this installed", so
/// only the difference is touched. `rows` is in install order; removal runs backwards (rust-explorer before topbar).
pub(crate) fn plan(rows: &[usize], installed: impl Fn(usize) -> bool, wanted: impl Fn(usize) -> bool) -> (Vec<usize>, Vec<usize>) {
    let remove = rows.iter().rev().copied().filter(|&i| installed(i) && !wanted(i)).collect();
    let install = rows.iter().copied().filter(|&i| !installed(i) && wanted(i)).collect();
    (remove, install)
}

/// A confirmation is bound to exactly these ordered actions, never a fresh expanded selection.
pub(crate) fn confirmed_steps_match(confirmed: &[(usize, bool)], current: &[(usize, bool)]) -> bool {
    !confirmed.is_empty() && confirmed == current
}

/// The desktop preset ignores pending custom choices. Undo the shell before its taskbar.
pub(crate) fn desktop_plan<'a>(components: impl IntoIterator<Item = (usize, &'a str, bool)>, install: bool, topbar_leftovers: bool) -> Vec<usize> {
    let mut steps = Vec::new();
    for (i, name, installed) in components {
        let cleanup = !install && name == "topbar" && topbar_leftovers;
        if cleanup || (matches!(name, "topbar" | RUST_EXPLORER) && installed != install) {
            steps.push(i);
        }
    }
    if !install {
        steps.reverse();
    }
    steps
}

/// A switch that drags another along: rust-explorer needs topbar (on pulls topbar on, topbar off pulls rust-explorer off).
pub(crate) fn linked(name: &str, on: bool) -> Option<(&'static str, bool)> {
    match (name, on) {
        (RUST_EXPLORER, true) => Some(("topbar", true)),
        ("topbar", false) => Some((RUST_EXPLORER, false)),
        _ => None,
    }
}

/// A failed step leaves its dependency in place: keep the bar if restoring Explorer failed,
/// and never switch away from Explorer if installing the bar failed.
pub(crate) fn run_steps<'a>(steps: impl IntoIterator<Item = (usize, &'a str, bool)>, mut apply: impl FnMut(usize, bool) -> bool) {
    let mut blocked = None;
    for (i, name, install) in steps {
        if blocked == Some((name, install)) {
            continue;
        }
        if !apply(i, install) {
            blocked = match (name, install) {
                ("topbar", true) => Some((RUST_EXPLORER, true)),
                (RUST_EXPLORER, false) => Some(("topbar", false)),
                _ => blocked,
            };
        }
    }
}

/// Fresh-install defaults are not an update policy: optional wintools can refresh only
/// its existing executable. Cleanup and the other non-bulk extras are still opt-in.
pub(crate) fn update_eligible(name: &str, has_actions: bool, bulk: bool, installed: bool) -> bool {
    has_actions && installed && (bulk || name == "wintools")
}

pub(crate) fn updatable_all<'a>(plugins: impl IntoIterator<Item = (usize, &'a str, bool, bool, bool)>) -> Vec<usize> {
    plugins.into_iter().filter(|&(_, name, has_actions, bulk, installed)| update_eligible(name, has_actions, bulk, installed)).map(|(i, ..)| i).collect()
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum UpdateAction { Confirm, RefreshPurge, RefreshDebloat, Install }

pub(crate) fn update_action(name: &str, bulk: bool, yes: bool) -> UpdateAction {
    if !bulk && name != "wintools" && !yes { return UpdateAction::Confirm; }
    // These installers invoke --apply. An update may replace the tool but must not run it.
    match name {
        "purge" => UpdateAction::RefreshPurge,
        "debloat" => UpdateAction::RefreshDebloat,
        _ => UpdateAction::Install,
    }
}

/// The window's "Recommended" choice: the tools that replace nothing. (the ones to add, true when all of them are
/// already there and the list is the installed ones instead).
pub(crate) fn safe_plan<'a>(components: impl IntoIterator<Item = (usize, &'a str, bool)>) -> (Vec<usize>, bool) {
    let mut add = Vec::new();
    let mut installed = Vec::new();
    for (index, name, is_installed) in components {
        if matches!(name, "wiztree" | "photoview" | "rust-settings") {
            if is_installed {
                installed.push(index);
            } else {
                add.push(index);
            }
        }
    }
    if add.is_empty() { (installed, true) } else { (add, false) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setup_confirmation_cannot_authorize_a_changed_plan() {
        let confirmed = [(2, false), (4, true)];
        assert!(confirmed_steps_match(&confirmed, &confirmed));
        assert!(!confirmed_steps_match(&confirmed, &[(4, true), (2, false)]));
        assert!(!confirmed_steps_match(&confirmed, &[(2, false), (4, true), (5, true)]));
        assert!(!confirmed_steps_match(&confirmed, &[(2, true), (4, true)]));
        assert!(!confirmed_steps_match(&[], &[]));
    }

    #[test]
    fn install_order_expands_defaults_and_deduplicates_in_table_order() {
        let plugins = ["rust-search", "topbar", RUST_EXPLORER, "purge"];
        let defaults = || [0, 1].into_iter();
        let find = |name: &str| plugins.iter().position(|&plugin| plugin == name);
        assert_eq!(install_order(&[RUST_EXPLORER, "all", "topbar"], defaults, find), Ok(vec![0, 1, 2]));
        assert_eq!(install_order(&["purge", "unknown"], defaults, find), Err("unknown"));
    }

    #[test]
    fn plan_touches_only_the_difference() {
        // 0 installed+wanted, 1 installed+unwanted, 2 new+wanted, 3 new+unwanted, 4 installed+unwanted
        let inst = [true, true, false, false, true];
        let want = [true, false, true, false, false];
        let (rm, add) = plan(&[0, 1, 2, 3, 4], |i| inst[i], |i| want[i]);
        assert_eq!(rm, vec![4, 1]); // backwards
        assert_eq!(add, vec![2]);
    }

    #[test]
    fn explorer_and_topbar_go_together() {
        assert_eq!(linked(RUST_EXPLORER, true), Some(("topbar", true)));
        assert_eq!(linked("topbar", false), Some((RUST_EXPLORER, false)));
        assert_eq!(linked("topbar", true), None);
    }

    #[test]
    fn fresh_install_does_not_replace_explorer_by_default() {
        assert!(!selected_by_default(RUST_EXPLORER, false));
        assert!(selected_by_default("topbar", false));
        assert!(selected_by_default("rust-search", false));
    }

    #[test]
    fn existing_rust_explorer_is_selected_for_gui_updates() {
        assert!(selected_by_default(RUST_EXPLORER, true));
    }

    #[test]
    fn missing_topbar_binary_with_leftovers_can_be_restored_or_reinstalled() {
        let components = [(1, "topbar", false), (3, "rust-explorer", false)];
        assert_eq!(desktop_plan(components, false, true), [1]);
        assert_eq!(desktop_plan(components, true, true), [1, 3]);
    }

    #[test]
    fn failed_prerequisite_skips_only_its_dependent_step() {
        for (install, first, second) in [(true, "topbar", "rust-explorer"), (false, "rust-explorer", "topbar")] {
            let steps = [(0, first, install), (1, "wiztree", install), (2, second, install)];
            for (success, expected) in [(false, vec![0, 1]), (true, vec![0, 1, 2])] {
                let mut attempted = Vec::new();
                run_steps(steps, |i, _| {
                    attempted.push(i);
                    i != 0 || success
                });
                assert_eq!(attempted, expected);
            }
        }
    }

    #[test]
    fn desktop_only_adds_missing_shell_components() {
        assert_eq!(desktop(&[], true), [1, 3]);
        assert_eq!(desktop(&[0, 1, 2, 4], true), [3]);
        assert_eq!(desktop(&[3], true), [1]);
        assert!(desktop(&[1, 3], true).is_empty());
    }

    #[test]
    fn restore_removes_only_installed_shell_components_in_reverse_order() {
        assert_eq!(desktop(&[0, 1, 2, 3, 4], false), [3, 1]);
        assert_eq!(desktop(&[1, 2], false), [1]);
        assert_eq!(desktop(&[3], false), [3]);
        assert!(desktop(&[0, 2, 4], false).is_empty());
    }

    fn desktop(installed: &[usize], install: bool) -> Vec<usize> {
        let names = ["rust-search", "topbar", "rust-explorer-app", "rust-explorer", "purge"];
        desktop_plan(names.into_iter().enumerate().map(|(i, name)| (i, name, installed.contains(&i))), install, false)
    }

    #[test]
    fn recommended_only_adds_the_tools_that_replace_nothing() {
        let names = [
            "rust-search", "rtaskmgr-win32", "topbar", RUST_EXPLORER, "wiztree", "photoview",
            "rust-settings", "debloat", "purge", "future-plugin",
        ];
        let plan = |installed: &[usize]| safe_plan(
            names.into_iter().enumerate().map(|(i, name)| (i, name, installed.contains(&i)))
        );
        assert_eq!(plan(&[]), (vec![4, 5, 6], false));
        assert_eq!(plan(&[0, 1, 2, 3, 4, 7, 8]), (vec![5, 6], false));
        assert_eq!(plan(&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]), (vec![4, 5, 6], true));
    }

    #[test]
    fn explicit_cleanup_updates_never_apply_cleanup() {
        use UpdateAction::*;
        for (name, action) in [("purge", RefreshPurge), ("debloat", RefreshDebloat)] {
            assert_eq!(update_action(name, false, false), Confirm);
            assert_eq!(update_action(name, false, true), action);
        }
        assert_eq!(update_action("topbar", true, false), Install);
        assert_eq!(update_action("wintools", false, false), Install);
        assert_eq!(update_action("extra", false, false), Confirm);
        assert_eq!(update_action("extra", false, true), Install);
    }

    #[test]
    fn update_all_skips_non_bulk_extras_and_single_extra_needs_yes() {
        // (index, name, has_actions, bulk, installed)
        let plugins = [
            (0, "topbar", true, true, true),
            (1, "photoview", true, true, false),
            (2, "stub", false, true, true),
            (3, "purge", true, false, true),
            (4, "wintools", true, false, true),
            (5, "debloat", true, false, true),
            (6, "wintools", true, false, false),
            (7, "future-extra", true, false, true),
        ];
        assert_eq!(updatable_all(plugins), vec![0, 4]);
    }
}
