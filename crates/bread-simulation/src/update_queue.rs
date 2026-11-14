//! Ordered queue for scheduled block updates.
//!
//! Determinism rule: entries fire strictly ordered by `(fire_tick, sequence)`.
//! `sequence` is a monotonically increasing insertion counter, so the total
//! order is total even for same-tick inserts. Ordering by block position is
//! deliberately *not* applied: Bedrock's intra-tick ordering is not publicly
//! documented, so we do not invent it (directive §12/§14). When evidence
//! lands, it becomes an explicit, tested change here — not a silent reorder.

use std::collections::BTreeSet;

use bread_core::grid::SectionPos;

/// Opaque kind of scheduled update (e.g. scheduled tick of a block).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct UpdateKind(pub u16);

/// A pending scheduled update.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScheduledUpdate {
    pub fire_tick: u64,
    pub section: SectionPos,
    pub kind: UpdateKind,
    /// Insertion order — tie-breaks same-tick entries deterministically.
    pub sequence: u64,
}

impl PartialOrd for ScheduledUpdate {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for ScheduledUpdate {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.fire_tick, self.sequence).cmp(&(other.fire_tick, other.sequence))
    }
}

/// Priority queue of scheduled updates with a total, stable order.
#[derive(Default)]
pub struct UpdateQueue {
    entries: BTreeSet<ScheduledUpdate>,
    next_sequence: u64,
}

impl UpdateQueue {
    pub fn new() -> Self {
        Self::default()
    }

    /// Schedule `kind` of `section` to fire at `fire_tick`.
    pub fn schedule(&mut self, fire_tick: u64, section: SectionPos, kind: UpdateKind) {
        let sequence = self.next_sequence;
        self.next_sequence += 1;
        self.entries.insert(ScheduledUpdate {
            fire_tick,
            section,
            kind,
            sequence,
        });
    }

    /// Pop the next update due at or before `now_tick`, if any.
    pub fn pop_due(&mut self, now_tick: u64) -> Option<ScheduledUpdate> {
        let first = self.entries.iter().next().copied()?;
        if first.fire_tick > now_tick {
            return None;
        }
        self.entries.remove(&first);
        Some(first)
    }

    /// Drain all updates due at or before `now_tick`, in firing order.
    pub fn drain_due(&mut self, now_tick: u64) -> Vec<ScheduledUpdate> {
        let mut due = Vec::new();
        while let Some(u) = self.pop_due(now_tick) {
            due.push(u);
        }
        due
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Most recent sequence value issued (diagnostics/tests).
    pub fn last_sequence(&self) -> Option<u64> {
        self.next_sequence.checked_sub(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: UpdateKind = UpdateKind(1);
    const B: UpdateKind = UpdateKind(2);

    fn s(x: i32) -> SectionPos {
        SectionPos::new(x, 0, 0)
    }

    #[test]
    fn fires_in_tick_order() {
        let mut q = UpdateQueue::new();
        q.schedule(30, s(0), A);
        q.schedule(10, s(0), A);
        q.schedule(20, s(0), A);
        assert_eq!(
            q.drain_due(100)
                .iter()
                .map(|u| u.fire_tick)
                .collect::<Vec<_>>(),
            vec![10, 20, 30]
        );
        assert!(q.is_empty());
    }

    #[test]
    fn same_tick_order_is_insertion_order() {
        let mut q = UpdateQueue::new();
        q.schedule(10, s(99), A);
        q.schedule(10, s(-3), B);
        q.schedule(10, s(42), A);
        let seq: Vec<u64> = q.drain_due(10).iter().map(|u| u.sequence).collect();
        assert_eq!(
            seq,
            vec![0, 1, 2],
            "same-tick entries must fire in insertion order"
        );
    }

    #[test]
    fn pop_due_respects_future_ticks() {
        let mut q = UpdateQueue::new();
        q.schedule(50, s(0), A);
        assert!(q.pop_due(49).is_none());
        assert_eq!(q.pop_due(50).unwrap().fire_tick, 50);
        assert!(q.is_empty());
    }

    #[test]
    fn interleaved_inserts_still_total_order() {
        let mut a = UpdateQueue::new();
        let mut b = UpdateQueue::new();
        let script: Vec<(u64, i32, UpdateKind)> =
            vec![(5, 3, A), (5, 1, B), (2, 9, A), (5, -7, B), (2, 100, B)];
        for &(t, x, k) in &script {
            a.schedule(t, s(x), k);
        }
        // Same schedules, reversed insertion order — order must still match
        // because sequence follows insertion.
        for &(t, x, k) in script.iter().rev() {
            b.schedule(t, s(x), k);
        }
        let a_fired: Vec<_> = a
            .drain_due(100)
            .into_iter()
            .map(|u| (u.fire_tick, u.section.x))
            .collect();
        let b_fired: Vec<_> = b
            .drain_due(100)
            .into_iter()
            .map(|u| (u.fire_tick, u.section.x))
            .collect();
        assert_eq!(a_fired, vec![(2, 9), (2, 100), (5, 3), (5, 1), (5, -7)]);
        assert_eq!(b_fired, vec![(2, 100), (2, 9), (5, -7), (5, 1), (5, 3)]);
    }
}
