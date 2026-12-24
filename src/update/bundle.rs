//! Read the compact index from an already Ed25519-verified launcher, never from discovery JSON.
use super::{download::x64_pe, manifest::sha256_hex};
use std::{collections::BTreeMap, ops::Range, path::{Path, PathBuf}};

const MAGIC: &[u8; 16] = b"ELEVENRUSTINDEX1";
const LIMIT: usize = 16 * 1024;
const ENTRY_LIMIT: usize = 64 * 1024 * 1024;

pub(crate) struct Bundle<'a>(BTreeMap<&'a str, &'a [u8]>);
impl<'a> Bundle<'a> {
    pub(crate) fn get(&self, name: &str) -> Option<&'a [u8]> { self.0.get(name).copied() }
}

/// Derive the only writes from authenticated inputs and an existing, caller-verified
/// inventory. An absent/foreign component has no action. The version marker is last.
pub(crate) fn plan<'a>(
    bundle: &Bundle<'a>, package: &'a [u8], new_version: &'a str,
    version_path: PathBuf, old_marker: &[u8],
    destinations: Vec<(&str, PathBuf)>,
    mut read_owned: impl FnMut(&str, &Path) -> Result<Option<Vec<u8>>, String>,
) -> Result<Vec<(PathBuf, &'a [u8])>, String> {
    let mut actions = vec![];
    let mut launcher = None;
    for (name, relative) in destinations {
        let installed = read_owned(name, &relative)?;
        if name == "ElevenRust.exe" && installed.is_none() {
            return Err("installed ElevenRust launcher is missing".into());
        }
        let Some(old) = installed else { continue; };
        let new = if name == "ElevenRust.exe" { package } else { bundle.get(name).ok_or("missing authenticated component")? };
        if old != new {
            if name == "ElevenRust.exe" { launcher = Some((relative, new)); }
            else { actions.push((relative, new)); }
        }
    }
    actions.extend(launcher);
    if old_marker != new_version.as_bytes() { actions.push((version_path, new_version.as_bytes())); }
    Ok(actions)
}

fn decimal(s: &str) -> Option<usize> {
    let n = s.parse::<usize>().ok()?;
    (n.to_string() == s).then_some(n)
}

/// Older signed packages have no index, preserve the explicit open action for those only.
pub(crate) fn parse<'a>(bytes: &'a [u8], version: &str, expected_names: &[&str]) -> Result<Option<Bundle<'a>>, String> {
    let Some(prefix) = bytes.strip_suffix(MAGIC) else { return Ok(None); };
    let fail = |what: &str| format!("signed payload index: {what}");
    let footer = prefix.len().checked_sub(4).ok_or_else(|| fail("truncated footer"))?;
    let size = u32::from_le_bytes(prefix[footer..].try_into().unwrap()) as usize;
    let start = footer.checked_sub(size).filter(|_| size <= LIMIT).ok_or_else(|| fail("invalid table size"))?;
    let index = std::str::from_utf8(&prefix[start..footer]).map_err(|_| fail("invalid encoding"))?;
    if !index.ends_with('\n') || !index.is_ascii() || index.contains('\r') { return Err(fail("non-canonical table")); }
    let mut lines = index.split_terminator('\n');
    if lines.next() != Some("elevenrust-payload 1") || lines.next().and_then(|line| line.strip_prefix("version ")) != Some(version) {
        return Err(fail("schema or signed version mismatch"));
    }
    let mut names = expected_names.to_vec();
    names.sort_unstable();
    let mut bundle = BTreeMap::new();
    let mut ranges: Vec<Range<usize>> = Vec::new();
    for expected in names {
        let line = lines.next().ok_or_else(|| fail("missing payload"))?;
        let mut cols = line.split('\t');
        let (Some(name), Some(offset), Some(length), Some(hash), None) = (cols.next(), cols.next(), cols.next(), cols.next(), cols.next()) else {
            return Err(fail("invalid record"));
        };
        if name != expected || bundle.contains_key(name) { return Err(fail("unexpected, duplicated, or out-of-order name")); }
        let offset = decimal(offset).filter(|&n| n >= 64).ok_or_else(|| fail("invalid offset"))?;
        let length = decimal(length).filter(|&n| n > 0 && n <= ENTRY_LIMIT).ok_or_else(|| fail("invalid length"))?;
        let end = offset.checked_add(length).filter(|&n| n <= start).ok_or_else(|| fail("range crosses the index"))?;
        let range = offset..end;
        if ranges.iter().any(|r| offset < r.end && r.start < end) { return Err(fail("overlapping files")); }
        let data = &bytes[range.clone()];
        if !x64_pe(data) || sha256_hex(data) != hash { return Err(fail("file hash or Windows x64 format mismatch")); }
        ranges.push(range);
        bundle.insert(name, data);
    }
    if lines.next().is_some() { return Err(fail("extra payload")); }
    Ok(Some(Bundle(bundle)))
}
