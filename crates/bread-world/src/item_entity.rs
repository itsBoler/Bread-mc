//! Deterministic dropped-item entities.
//!
//! Items are world state (not renderer state) and are bounded to avoid
//! unbounded growth. Physics/pickup policy lives in the gameplay layer; this
//! store owns identity, pose, age and item payload.

use std::collections::BTreeMap;

use crate::block::StateId;
use crate::error::WorldError;

/// Hard cap on simultaneous dropped-item entities.
pub const MAX_ITEM_ENTITIES: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemEntity {
    pub id: u64,
    pub state: StateId,
    pub count: u8,
    pub position: [f64; 3],
    pub velocity: [f64; 3],
    /// Game ticks since spawn.
    pub age: u32,
}

/// Deterministic, id-ordered item entity store.
#[derive(Clone, Debug, Default)]
pub struct ItemEntityStore {
    next_id: u64,
    items: BTreeMap<u64, ItemEntity>,
}

impl ItemEntityStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Spawn an item if capacity allows. Counts are clamped to 1..=64 by the
    /// caller-layer item model; this store accepts 1..=64.
    pub fn spawn(
        &mut self,
        state: StateId,
        count: u8,
        position: [f64; 3],
        velocity: [f64; 3],
    ) -> Option<u64> {
        if self.items.len() >= MAX_ITEM_ENTITIES
            || count == 0
            || count > 64
            || !position
                .iter()
                .chain(velocity.iter())
                .all(|v| v.is_finite())
        {
            return None;
        }
        let id = self.next_id;
        if id == u64::MAX {
            return None;
        }
        self.next_id += 1;
        self.items.insert(
            id,
            ItemEntity {
                id,
                state,
                count,
                position,
                velocity,
                age: 0,
            },
        );
        Some(id)
    }

    pub fn remove(&mut self, id: u64) -> Option<ItemEntity> {
        self.items.remove(&id)
    }

    pub fn get(&self, id: u64) -> Option<&ItemEntity> {
        self.items.get(&id)
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut ItemEntity> {
        self.items.get_mut(&id)
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &ItemEntity> {
        self.items.values()
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut ItemEntity> {
        self.items.values_mut()
    }

    /// Advance age and position by velocity × dt.
    pub fn tick(&mut self, dt: f64) {
        if !dt.is_finite() || dt < 0.0 {
            return;
        }
        for item in self.items.values_mut() {
            item.age = item.age.saturating_add(1);
            for axis in 0..3 {
                item.position[axis] += item.velocity[axis] * dt;
            }
        }
    }

    /// Remove items at/after `lifetime_ticks`; returns removed ids.
    pub fn despawn_aged(&mut self, lifetime_ticks: u32) -> Vec<u64> {
        let expired: Vec<u64> = self
            .items
            .iter()
            .filter(|(_, item)| item.age >= lifetime_ticks)
            .map(|(id, _)| *id)
            .collect();
        for id in &expired {
            self.items.remove(id);
        }
        expired
    }

    /// Restore from a snapshot. Ids must be unique, payload/pose valid, and
    /// `next_id` is derived as max(id)+1.
    pub fn restore(items: impl IntoIterator<Item = ItemEntity>) -> Result<Self, WorldError> {
        let mut store = Self::new();
        for item in items {
            if item.count == 0 || item.count > 64 {
                return Err(WorldError::InvalidSnapshot(
                    "invalid item entity count".into(),
                ));
            }
            if !item
                .position
                .iter()
                .chain(item.velocity.iter())
                .all(|v| v.is_finite())
            {
                return Err(WorldError::InvalidSnapshot(
                    "non-finite item entity state".into(),
                ));
            }
            if item.id == u64::MAX {
                return Err(WorldError::InvalidSnapshot(
                    "item entity id overflow".into(),
                ));
            }
            store.next_id = store.next_id.max(item.id + 1);
            if store.items.insert(item.id, item).is_some() {
                return Err(WorldError::InvalidSnapshot(
                    "duplicate item entity id".into(),
                ));
            }
        }
        if store.items.len() > MAX_ITEM_ENTITIES {
            return Err(WorldError::InvalidSnapshot("too many item entities".into()));
        }
        Ok(store)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STONE: StateId = StateId(1);

    #[test]
    fn spawn_iterate_tick_and_capacity_are_deterministic() {
        let mut a = ItemEntityStore::new();
        let mut b = ItemEntityStore::new();
        for store in [&mut a, &mut b] {
            assert_eq!(
                store.spawn(STONE, 2, [1.0, 2.0, 3.0], [0.5, 1.0, -1.0]),
                Some(0)
            );
            assert_eq!(store.spawn(STONE, 1, [4.0; 3], [0.0; 3]), Some(1));
        }
        a.tick(0.5);
        b.tick(0.5);
        let item = a.get(0).unwrap();
        assert_eq!(item.position, [1.25, 2.5, 2.5]);
        assert_eq!(item.age, 1);
        assert_eq!(a.get(0), b.get(0));
        assert_eq!(a.despawn_aged(1), vec![0, 1]);
        assert!(a.is_empty());
    }

    #[test]
    fn restore_preserves_ids_and_validates_payloads() {
        let item = ItemEntity {
            id: 7,
            state: STONE,
            count: 3,
            position: [0.0; 3],
            velocity: [0.0; 3],
            age: 9,
        };
        let mut store = ItemEntityStore::restore(vec![item]).unwrap();
        assert_eq!(store.get(7).unwrap(), &item);
        assert_eq!(store.spawn(STONE, 1, [0.0; 3], [0.0; 3]), Some(8));
        assert!(ItemEntityStore::restore(vec![item, item]).is_err());
        let mut bad = ItemEntity {
            id: 1,
            state: STONE,
            count: 0,
            position: [0.0; 3],
            velocity: [0.0; 3],
            age: 0,
        };
        assert!(ItemEntityStore::restore(vec![bad]).is_err());
        bad.count = 1;
        bad.position[1] = f64::NAN;
        assert!(ItemEntityStore::restore(vec![bad]).is_err());
    }
}
