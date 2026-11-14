//! Deterministic simulation event queue.
//!
//! Events have a total `(tick, insertion sequence)` order. Entity ids are
//! carried as `u64` so this module does not depend on world storage.

use std::collections::BTreeSet;

use bread_core::grid::BlockPos;

/// Simulation-level events (infrastructure; consumers arrive with gameplay).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SimulationEvent {
    BlockChanged { pos: BlockPos, state: u16 },
    EntitySpawned { id: u64 },
    EntityRemoved { id: u64 },
}

/// Event with deterministic ordering metadata.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QueuedEvent {
    pub tick: u64,
    pub sequence: u64,
    pub event: SimulationEvent,
}

impl PartialOrd for QueuedEvent {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for QueuedEvent {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.tick, self.sequence).cmp(&(other.tick, other.sequence))
    }
}

/// Stable event queue.
#[derive(Default)]
pub struct EventQueue {
    entries: BTreeSet<QueuedEvent>,
    next_sequence: u64,
}

impl EventQueue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, tick: u64, event: SimulationEvent) {
        let sequence = self.next_sequence;
        self.next_sequence += 1;
        self.entries.insert(QueuedEvent {
            tick,
            sequence,
            event,
        });
    }

    pub fn drain_due(&mut self, now: u64) -> Vec<QueuedEvent> {
        let mut out = Vec::new();
        while let Some(first) = self.entries.iter().next().copied() {
            if first.tick > now {
                break;
            }
            self.entries.remove(&first);
            out.push(first);
        }
        out
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_fire_at_ticks_in_insertion_order() {
        let mut q = EventQueue::new();
        q.push(5, SimulationEvent::EntityRemoved { id: 1 });
        q.push(2, SimulationEvent::EntitySpawned { id: 2 });
        q.push(2, SimulationEvent::EntitySpawned { id: 3 });
        let due = q.drain_due(2);
        assert_eq!(due.len(), 2);
        assert_eq!(due[0].event, SimulationEvent::EntitySpawned { id: 2 });
        assert_eq!(due[1].event, SimulationEvent::EntitySpawned { id: 3 });
        assert_eq!(q.len(), 1);
    }
}
