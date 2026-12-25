//! Ephemeral filename-page results. No paths, content or queries are logged or persisted.
//! The caller is identified by Windows, never by an ID supplied in a request.
use std::mem::size_of_val;

const MAX_ENTRIES: usize = 16;
const MAX_BYTES: usize = 32 * 1024; // owned key bytes and record IDs, in addition to 16 fixed-size headers
const MAX_ROWS: usize = super::SHOW;

pub(super) struct Page {
    pub(super) ids: Box<[u32]>,
    pub(super) total: usize,
    pub(super) offset: usize,
}

struct Entry { client: u32, drive: char, request: Box<str>, page: Page }

impl Entry {
    fn bytes(&self) -> usize { self.request.len() + size_of_val(&*self.page.ids) }
}

#[derive(Default)]
pub(super) struct ReplyCache { entries: Vec<Entry>, bytes: usize, suspended: bool }

impl ReplyCache {
    pub(super) fn get(&self, client: u32, drive: char, request: &str) -> Option<&Page> {
        self.entries.iter().rev().find(|e| e.client == client && e.drive == drive && &*e.request == request).map(|e| &e.page)
    }

    pub(super) fn remember(&mut self, client: u32, drive: char, request: &str, ids: impl ExactSizeIterator<Item=u32>, total: usize, offset: usize) {
        if self.suspended || ids.len() > MAX_ROWS || client == 0 { return; }
        let bytes = request.len().saturating_add(ids.len() * size_of::<u32>());
        if bytes > MAX_BYTES { return; }
        while self.entries.len() == MAX_ENTRIES || self.bytes + bytes > MAX_BYTES {
            self.bytes -= self.entries.remove(0).bytes();
        }
        self.entries.push(Entry { client, drive, request: request.into(), page: Page { ids: ids.collect(), total, offset } });
        self.bytes += bytes;
    }

    pub(super) fn suspend(&mut self) {
        self.clear();
        self.suspended = true;
    }

    pub(super) fn clear(&mut self) {
        self.entries.clear();
        self.bytes = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_key_includes_client_drive_page_and_all_exclusions() {
        let mut c = ReplyCache::default();
        c.remember(12, 'C', "abc\n\\hidden", [].into_iter(), 0, 0);
        assert!(c.get(12, 'C', "abc\n\\hidden").unwrap().ids.is_empty());
        for (id,d,q) in [(15, 'C', "abc\n\\hidden"), (12, 'D', "abc\n\\hidden"), (12, 'c', "abc\n\\hidden"),
            (12, 'C', "abc"), (12, 'C', "page:2 abc\n\\hidden")] {
            assert!(c.get(id, d, q).is_none());
        }
        c.clear();
        assert!(c.get(12, 'C', "abc\n\\hidden").is_none());
    }

    #[test]
    fn bounds_owned_bytes_and_entries_even_for_empty_results() {
        let mut c = ReplyCache::default();
        let first = "x".repeat(MAX_BYTES / 2);
        let next = "y".repeat(MAX_BYTES / 2);
        c.remember(12, 'C', &first, [1].into_iter(), 1, 0);
        c.remember(12, 'C', &next, [2].into_iter(), 1, 0);
        assert!(c.get(12, 'C', &first).is_none());
        assert!(c.get(12, 'C', &next).is_some());
        c.remember(12, 'C', &"x".repeat(MAX_BYTES + 1), [].into_iter(), 0, 0);
        c.remember(12, 'C', "big", 0..MAX_ROWS as u32 + 1, 1000, 0);
        assert!(c.get(12, 'C', "big").is_none());
        assert!(c.get(12, 'C', &next).is_some(), "oversize input should not evict a useful result");
        for n in 0..=MAX_ENTRIES { c.remember(12, 'C', &n.to_string(), [].into_iter(), 0, 0); }
        assert!(c.get(12, 'C', "0").is_none());
        assert!(c.get(12, 'C', "1").is_some());
        assert_eq!(c.entries.len(), MAX_ENTRIES);
        assert_eq!(c.bytes, c.entries.iter().map(Entry::bytes).sum::<usize>());
    }
}
