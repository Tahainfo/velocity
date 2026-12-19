//! Byte-range arithmetic. All ranges are half-open: `[start, end)`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
pub struct ByteRange {
    pub start: u64,
    pub end: u64,
}

impl ByteRange {
    pub fn new(start: u64, end: u64) -> Self {
        assert!(start <= end, "invalid range {start}..{end}");
        Self { start, end }
    }
    pub fn len(&self) -> u64 {
        self.end - self.start
    }
    pub fn is_empty(&self) -> bool {
        self.start == self.end
    }
    /// The value for an HTTP `Range` header (inclusive end).
    pub fn http_header(&self) -> String {
        debug_assert!(!self.is_empty());
        format!("bytes={}-{}", self.start, self.end - 1)
    }
}

/// Split `[0, total)` into at most `parts` contiguous ranges, each at least
/// `min_size` bytes (except when `total < min_size`, which yields one range).
pub fn partition(total: u64, parts: usize, min_size: u64) -> Vec<ByteRange> {
    if total == 0 {
        return Vec::new();
    }
    let min_size = min_size.max(1);
    let max_parts_by_size = (total / min_size).max(1);
    let parts = (parts.max(1) as u64).min(max_parts_by_size);
    let base = total / parts;
    let rem = total % parts;
    let mut out = Vec::with_capacity(parts as usize);
    let mut start = 0;
    for i in 0..parts {
        let len = base + u64::from(i < rem);
        out.push(ByteRange::new(start, start + len));
        start += len;
    }
    debug_assert_eq!(start, total);
    out
}

/// A normalized set of non-overlapping, non-adjacent ranges, kept sorted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RangeSet {
    ranges: Vec<ByteRange>,
}

impl RangeSet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_ranges<I: IntoIterator<Item = ByteRange>>(it: I) -> Self {
        let mut s = Self::new();
        for r in it {
            s.insert(r);
        }
        s
    }

    pub fn ranges(&self) -> &[ByteRange] {
        &self.ranges
    }

    /// Total number of bytes covered.
    pub fn covered(&self) -> u64 {
        self.ranges.iter().map(ByteRange::len).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.ranges.is_empty()
    }

    /// Insert a range, merging with overlapping or adjacent ranges.
    pub fn insert(&mut self, r: ByteRange) {
        if r.is_empty() {
            return;
        }
        // first index whose end >= r.start (candidate for merge)
        let i = self.ranges.partition_point(|x| x.end < r.start);
        let mut j = i;
        let mut merged = r;
        while j < self.ranges.len() && self.ranges[j].start <= merged.end {
            merged.start = merged.start.min(self.ranges[j].start);
            merged.end = merged.end.max(self.ranges[j].end);
            j += 1;
        }
        self.ranges.splice(i..j, std::iter::once(merged));
    }

    pub fn contains_range(&self, r: ByteRange) -> bool {
        if r.is_empty() {
            return true;
        }
        let i = self.ranges.partition_point(|x| x.end <= r.start);
        self.ranges
            .get(i)
            .is_some_and(|x| x.start <= r.start && x.end >= r.end)
    }

    /// Ranges inside `[0, total)` that are NOT covered by this set.
    pub fn gaps(&self, total: u64) -> Vec<ByteRange> {
        let mut out = Vec::new();
        let mut cursor = 0;
        for r in &self.ranges {
            if r.start >= total {
                break;
            }
            if r.start > cursor {
                out.push(ByteRange::new(cursor, r.start));
            }
            cursor = cursor.max(r.end);
        }
        if cursor < total {
            out.push(ByteRange::new(cursor, total));
        }
        out
    }

    /// Remove everything at or beyond `limit`.
    pub fn truncate(&mut self, limit: u64) {
        self.ranges.retain(|r| r.start < limit);
        if let Some(last) = self.ranges.last_mut() {
            last.end = last.end.min(limit);
        }
    }

    pub fn max_end(&self) -> u64 {
        self.ranges.last().map_or(0, |r| r.end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn partition_basic() {
        let p = partition(10, 3, 1);
        assert_eq!(
            p,
            vec![
                ByteRange::new(0, 4),
                ByteRange::new(4, 7),
                ByteRange::new(7, 10)
            ]
        );
        assert_eq!(partition(10, 8, 5).len(), 2);
        assert_eq!(partition(3, 8, 5), vec![ByteRange::new(0, 3)]);
        assert!(partition(0, 4, 1).is_empty());
    }

    #[test]
    fn rangeset_merge_and_gaps() {
        let mut s = RangeSet::new();
        s.insert(ByteRange::new(10, 20));
        s.insert(ByteRange::new(30, 40));
        s.insert(ByteRange::new(20, 30)); // adjacent on both sides
        assert_eq!(s.ranges(), &[ByteRange::new(10, 40)]);
        assert_eq!(
            s.gaps(50),
            vec![ByteRange::new(0, 10), ByteRange::new(40, 50)]
        );
        assert!(s.contains_range(ByteRange::new(15, 35)));
        assert!(!s.contains_range(ByteRange::new(5, 15)));
        s.truncate(25);
        assert_eq!(s.ranges(), &[ByteRange::new(10, 25)]);
    }

    #[test]
    fn http_header_is_inclusive() {
        assert_eq!(ByteRange::new(0, 100).http_header(), "bytes=0-99");
    }

    proptest! {
        #[test]
        fn partition_covers_exactly(total in 0u64..10_000_000, parts in 1usize..64, min in 1u64..1_000_000) {
            let p = partition(total, parts, min);
            let mut cursor = 0;
            for r in &p {
                prop_assert_eq!(r.start, cursor, "gap or overlap");
                prop_assert!(!r.is_empty());
                cursor = r.end;
            }
            prop_assert_eq!(cursor, total);
            prop_assert!(p.len() <= parts);
            if p.len() > 1 { prop_assert!(p.iter().all(|r| r.len() >= min)); }
        }

        #[test]
        fn rangeset_matches_bitmap(ops in proptest::collection::vec((0u64..500, 0u64..60), 0..60)) {
            let total = 600u64;
            let mut bitmap = vec![false; total as usize];
            let mut s = RangeSet::new();
            for (start, len) in ops {
                let end = (start + len).min(total);
                for b in &mut bitmap[start as usize..end as usize] { *b = true; }
                s.insert(ByteRange::new(start, end));
            }
            // invariants: sorted, disjoint, non-adjacent
            for w in s.ranges().windows(2) { prop_assert!(w[0].end < w[1].start); }
            let covered = bitmap.iter().filter(|b| **b).count() as u64;
            prop_assert_eq!(s.covered(), covered);
            let gap_total: u64 = s.gaps(total).iter().map(|g| g.len()).sum();
            prop_assert_eq!(gap_total + covered, total);
            for g in s.gaps(total) {
                for i in g.start..g.end { prop_assert!(!bitmap[i as usize]); }
            }
        }
    }
}
