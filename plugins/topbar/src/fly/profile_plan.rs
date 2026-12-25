use std::collections::HashSet;

#[cfg(test)]
#[path = "profile_plan_tests.rs"]
mod tests;

const COMMAND_HOSTS: &[&str] = &[
    "cmd.exe", "powershell.exe", "pwsh.exe", "powershell_ise.exe", "wscript.exe", "cscript.exe",
    "mshta.exe", "rundll32.exe", "regsvr32.exe", "msiexec.exe", "runas.exe", "mmc.exe", "control.exe",
    "conhost.exe", "explorer.exe", "wt.exe", "windowsterminal.exe", "topbar.exe", "elevenrust.exe",
];

pub(crate) fn drive_path(path: &str) -> Option<&str> {
    let b = path.as_bytes();
    if b.len() < 4 || !b[0].is_ascii_alphabetic() || b[1] != b':' || !matches!(b[2], b'\\' | b'/') {
        return None;
    }
    let rel = &path[3..];
    (!rel.contains([':', '"', '<', '>', '|', '?', '*'])
        && !rel.chars().any(char::is_control)
        && !rel.split(['\\', '/']).any(|part| part.is_empty() || part.ends_with(['.', ' ']))).then_some(rel)
}

pub(crate) fn candidate(path: &str) -> bool {
    let Some(rel) = drive_path(path) else { return false };
    let name = rel.rsplit(['\\', '/']).next().unwrap_or_default();
    name.rsplit_once('.').is_some_and(|(stem, ext)| !stem.is_empty() && ext.eq_ignore_ascii_case("exe"))
        && !COMMAND_HOSTS.iter().any(|host| name.eq_ignore_ascii_case(host))
}

#[derive(Default)]
pub(crate) struct Plan {
    pub(crate) start: Vec<String>,
    pub(crate) running: usize,
    pub(crate) unsupported: usize,
}

pub(crate) fn plan(items: impl IntoIterator<Item = Option<String>>, mut running: impl FnMut(&str) -> bool) -> Plan {
    let mut out = Plan::default();
    let mut seen = HashSet::new();
    for item in items {
        let Some(path) = item.filter(|path| candidate(path)) else {
            out.unsupported += 1;
            continue;
        };
        if !seen.insert(path.replace('/', "\\").to_lowercase()) {
            continue;
        }
        if running(&path) {
            out.running += 1;
        } else {
            out.start.push(path);
        }
    }
    out
}
