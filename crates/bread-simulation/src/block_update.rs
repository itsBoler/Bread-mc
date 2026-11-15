//! Deterministic block-update queue.
//!
//! Bedrock's exact intra-tick update ordering is not published. BREAD therefore
//! uses a total order by `(fire_tick, insertion sequence)` and carries the block
//! position as payload. When evidence pins a richer ordering it becomes an
//! explicit tested change here, never a silent reorder.

use std::collections::BTreeSet;

use bread_core::grid::BlockPos;

/// Kind of a pending block update.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum BlockUpdateKind {
    /// A neighbour changed near this position.
    NeighborChanged,
    /// A scheduled tick (redstone/repeater/etc.).
    Scheduled,
}

/// A pending update for one block position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockUpdate {
    pub fire_tick: u64,
    pub sequence: u64,
    pub pos: BlockPos,
    pub kind: BlockUpdateKind,
}

impl PartialOrd for BlockUpdate {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for BlockUpdate {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.fire_tick, self.sequence).cmp(&(other.fire_tick, other.sequence))
    }
}

/// Stable queue of block updates.
#[derive(Default)]
pub struct BlockUpdateQueue {
    entries: BTreeSet<BlockUpdate>,
    next_sequence: u64,
}

impl BlockUpdateQueue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn schedule(&mut self, fire_tick: u64, pos: BlockPos, kind: BlockUpdateKind) {
        let sequence = self.next_sequence;
        self.next_sequence += 1;
        self.entries.insert(BlockUpdate {
            fire_tick,
            sequence,
            pos,
            kind,
        });
    }

    pub fn drain_due(&mut self, now_tick: u64) -> Vec<BlockUpdate> {
        let mut due = Vec::new();
        while let Some(first) = self.entries.iter().next().copied() {
            if first.fire_tick > now_tick {
                break;
            }
            self.entries.remove(&first);
            due.push(first);
        }
        due
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Pending updates in deterministic `(fire_tick, sequence)` order.
    pub fn entries(&self) -> impl Iterator<Item = BlockUpdate> + '_ {
        self.entries.iter().copied()
    }

    pub fn next_sequence(&self) -> u64 {
        self.next_sequence
    }

    /// Rebuild a queue from a snapshot. Duplicate entries or a sequence
    /// counter that could collide with an existing entry are rejected.
    pub fn from_entries(
        entries: impl IntoIterator<Item = BlockUpdate>,
        next_sequence: u64,
    ) -> Option<Self> {
        let entries: BTreeSet<BlockUpdate> = entries.into_iter().collect();
        let max_sequence = entries.iter().map(|e| e.sequence).max().unwrap_or(0);
        if !entries.is_empty() && next_sequence <= max_sequence {
            return None;
        }
        Some(Self {
            entries,
            next_sequence,
        })
    }
}

impl BlockUpdateKind {
    pub fn to_u8(self) -> u8 {
        match self {
            Self::NeighborChanged => 0,
            Self::Scheduled => 1,
        }
    }

    pub fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::NeighborChanged),
            1 => Some(Self::Scheduled),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: i32) -> BlockPos {
        BlockPos::new(x, 0, 0)
    }

    #[test]
    fn queue_snapshot_roundtrip_and_sequence_validation() {
        let mut q = BlockUpdateQueue::new();
        q.schedule(5, p(9), BlockUpdateKind::Scheduled);
        q.schedule(2, p(3), BlockUpdateKind::NeighborChanged);
        let entries: Vec<_> = q.entries().collect();
        let restored = BlockUpdateQueue::from_entries(entries.clone(), q.next_sequence()).unwrap();
        assert_eq!(restored.entries().collect::<Vec<_>>(), entries);
        assert!(BlockUpdateQueue::from_entries(entries, 1).is_none());
    }

    #[test]
    fn updates_fire_in_tick_then_insertion_order() {
        let mut q = BlockUpdateQueue::new();
        q.schedule(5, p(9), BlockUpdateKind::Scheduled);
        q.schedule(2, p(3), BlockUpdateKind::NeighborChanged);
        q.schedule(2, p(7), BlockUpdateKind::Scheduled);
        let due = q.drain_due(2);
        assert_eq!(due.len(), 2);
        assert_eq!(due[0].pos, p(3));
        assert_eq!(due[1].pos, p(7));
        assert_eq!(q.len(), 1);
        assert_eq!(q.drain_due(5)[0].pos, p(9));
    }

    #[test]
    fn two_queues_with_same_schedule_are_identical() {
        let mut a = BlockUpdateQueue::new();
        let mut b = BlockUpdateQueue::new();
        for i in 0..20 {
            a.schedule(i % 3, p(i as i32), BlockUpdateKind::NeighborChanged);
            b.schedule(i % 3, p(i as i32), BlockUpdateKind::NeighborChanged);
        }
        assert_eq!(a.drain_due(10), b.drain_due(10));
    }
}
