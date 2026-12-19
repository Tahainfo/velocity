//! Work pool with dynamic segmentation (work stealing).
//!
//! The pool starts with the ranges that still need downloading. A worker
//! claims a pending range; when nothing is pending it *splits* the active
//! range with the most bytes left, taking the upper half. Slow connections
//! therefore never leave a long tail: fast workers keep taking work from
//! them until pieces would become smaller than `min_split`.

use std::collections::{HashMap, VecDeque};
use velocity_core::ByteRange;

const ALIGN: u64 = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Active {
    /// Next byte this worker will hand to the writer.
    pub pos: u64,
    /// Exclusive end; may shrink when another worker steals the tail.
    pub end: u64,
}

#[derive(Debug)]
pub struct WorkPool {
    pending: VecDeque<ByteRange>,
    active: HashMap<u64, Active>,
    /// A range is only split if both halves would be at least this large.
    min_split: u64,
    pub steals: u64,
}

impl WorkPool {
    pub fn new(gaps: Vec<ByteRange>, min_split: u64) -> Self {
        Self {
            pending: gaps.into_iter().filter(|r| !r.is_empty()).collect(),
            active: HashMap::new(),
            min_split: min_split.max(1),
            steals: 0,
        }
    }

    /// Claim work for `worker`. Returns the assigned range.
    pub fn claim(&mut self, worker: u64) -> Option<ByteRange> {
        debug_assert!(!self.active.contains_key(&worker));
        if let Some(r) = self.pending.pop_front() {
            self.active.insert(
                worker,
                Active {
                    pos: r.start,
                    end: r.end,
                },
            );
            return Some(r);
        }
        let (&victim, a) = self
            .active
            .iter()
            .max_by_key(|(_, a)| a.end.saturating_sub(a.pos))?;
        let remaining = a.end.saturating_sub(a.pos);
        if a.end == u64::MAX || remaining < self.min_split.saturating_mul(2) {
            return None;
        }
        let mut mid = a.pos + remaining / 2;
        let aligned = mid - mid % ALIGN;
        if aligned >= a.pos + self.min_split {
            mid = aligned;
        }
        let stolen = ByteRange::new(mid, a.end);
        self.active.get_mut(&victim).unwrap().end = mid;
        self.active.insert(
            worker,
            Active {
                pos: stolen.start,
                end: stolen.end,
            },
        );
        self.steals += 1;
        Some(stolen)
    }

    pub fn get(&self, worker: u64) -> Option<Active> {
        self.active.get(&worker).copied()
    }

    /// Record that the worker handed bytes up to `pos` to the writer.
    /// Returns the (possibly shrunk) end of its range.
    pub fn advance(&mut self, worker: u64, pos: u64) -> u64 {
        let a = self
            .active
            .get_mut(&worker)
            .expect("advance on unknown worker");
        debug_assert!(pos >= a.pos && pos <= a.end);
        a.pos = pos;
        a.end
    }

    /// Current end for a worker (to trim buffered data before handing it off).
    pub fn end_of(&self, worker: u64) -> u64 {
        self.active.get(&worker).map_or(0, |a| a.end)
    }

    /// For streams of unknown length: fix the end once EOF is seen.
    pub fn set_end(&mut self, worker: u64, end: u64) {
        if let Some(a) = self.active.get_mut(&worker) {
            a.end = end;
        }
    }

    /// The worker finished its range.
    pub fn finish(&mut self, worker: u64) {
        if let Some(a) = self.active.remove(&worker) {
            debug_assert!(a.pos >= a.end, "finish with {} bytes left", a.end - a.pos);
        }
    }

    /// The worker stops (retire / error / pause): return what's left.
    pub fn release(&mut self, worker: u64) {
        if let Some(a) = self.active.remove(&worker) {
            if a.pos < a.end {
                self.pending.push_front(ByteRange::new(a.pos, a.end));
            }
        }
    }

    pub fn remaining(&self) -> u64 {
        self.pending.iter().map(|r| r.len()).sum::<u64>()
            + self
                .active
                .values()
                .map(|a| a.end.saturating_sub(a.pos))
                .sum::<u64>()
    }

    pub fn is_done(&self) -> bool {
        self.pending.is_empty() && self.active.is_empty()
    }

    pub fn active_count(&self) -> usize {
        self.active.len()
    }

    /// Whether a new worker could get something to do right now.
    pub fn has_claimable(&self) -> bool {
        !self.pending.is_empty()
            || self.active.values().any(|a| {
                a.end != u64::MAX && a.end.saturating_sub(a.pos) >= self.min_split.saturating_mul(2)
            })
    }

    /// Upper bound on useful parallelism given what is left.
    pub fn useful_parallelism(&self) -> usize {
        let r = self.remaining();
        ((r / self.min_split.max(1)) as usize).max(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use velocity_core::RangeSet;

    #[test]
    fn steal_splits_largest() {
        let mut p = WorkPool::new(vec![ByteRange::new(0, 10 << 20)], 1 << 20);
        let a = p.claim(1).unwrap();
        assert_eq!(a, ByteRange::new(0, 10 << 20));
        let b = p.claim(2).unwrap();
        assert_eq!(b.end, 10 << 20);
        assert_eq!(p.get(1).unwrap().end, b.start);
        assert_eq!(b.start % ALIGN, 0);
        assert_eq!(p.steals, 1);
        // too small to split further after enough steals
        let mut n = 3;
        while p.claim(n).is_some() {
            n += 1;
        }
        assert!(p.active.values().all(|a| a.end - a.pos < 2 << 20));
        assert_eq!(p.remaining(), 10 << 20);
    }

    #[test]
    fn unknown_length_is_never_split() {
        let mut p = WorkPool::new(vec![ByteRange::new(0, u64::MAX)], 1);
        p.claim(1).unwrap();
        assert!(p.claim(2).is_none());
        assert!(!p.has_claimable());
    }

    #[derive(Debug, Clone)]
    enum Op {
        Claim(u64),
        Advance(u64, u64),
        Finish(u64),
        Release(u64),
    }

    fn op() -> impl Strategy<Value = Op> {
        prop_oneof![
            (0u64..6).prop_map(Op::Claim),
            (0u64..6, 0u64..400_000).prop_map(|(w, n)| Op::Advance(w, n)),
            (0u64..6).prop_map(Op::Finish),
            (0u64..6).prop_map(Op::Release),
        ]
    }

    proptest! {
        /// Written ∪ pending ∪ active-remaining always tiles [0,total) exactly
        /// once, whatever the sequence of claims, steals, progress and releases.
        #[test]
        fn coverage_is_exact(total in 1u64..3_000_000, min in 1u64..200_000, ops in proptest::collection::vec(op(), 0..200)) {
            let mut p = WorkPool::new(vec![ByteRange::new(0, total)], min);
            let mut written = RangeSet::new();
            for o in ops {
                match o {
                    Op::Claim(w) => { if p.get(w).is_none() { p.claim(w); } }
                    Op::Advance(w, n) => if let Some(a) = p.get(w) {
                        let to = (a.pos + n).min(a.end);
                        written.insert(ByteRange::new(a.pos, to));
                        p.advance(w, to);
                    }
                    Op::Finish(w) => if let Some(a) = p.get(w) {
                        written.insert(ByteRange::new(a.pos, a.end));
                        p.advance(w, a.end);
                        p.finish(w);
                    }
                    Op::Release(w) => p.release(w),
                }
                // invariant
                let mut parts: Vec<ByteRange> = p.pending.iter().copied().collect();
                parts.extend(p.active.values().filter(|a| a.pos < a.end).map(|a| ByteRange::new(a.pos, a.end)));
                parts.extend(written.ranges().iter().copied());
                parts.sort();
                let mut cursor = 0;
                for r in &parts {
                    prop_assert_eq!(r.start, cursor, "overlap or hole at {}", cursor);
                    cursor = r.end;
                }
                prop_assert_eq!(cursor, total);
                prop_assert_eq!(p.remaining() + written.covered(), total);
            }
        }
    }
}
