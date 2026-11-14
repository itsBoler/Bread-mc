//! Deterministic entity storage (infrastructure only).
//!
//! Entity identities are allocated in spawn order. No Bedrock entity behavior
//! is implemented here; this is the ownership/lifecycle foundation for later
//! simulation.

use std::collections::BTreeMap;

use crate::error::WorldError;

/// Stable entity identifier within one simulation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EntityId(pub u64);

/// Minimal entity record.
#[derive(Clone, Debug, PartialEq)]
pub struct Entity {
    pub id: EntityId,
    pub kind: String,
    pub position: [f64; 3],
    pub velocity: [f64; 3],
}

/// Deterministic entity store. Iteration is id order, never hash order.
#[derive(Clone, Debug, Default)]
pub struct EntityStore {
    next_id: u64,
    entities: BTreeMap<EntityId, Entity>,
}

impl EntityStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Spawn and return a new entity id (deterministic allocation order).
    pub fn spawn(&mut self, kind: impl Into<String>, position: [f64; 3]) -> EntityId {
        let id = EntityId(self.next_id);
        self.next_id += 1;
        self.entities.insert(
            id,
            Entity {
                id,
                kind: kind.into(),
                position,
                velocity: [0.0; 3],
            },
        );
        id
    }

    pub fn remove(&mut self, id: EntityId) -> Option<Entity> {
        self.entities.remove(&id)
    }

    pub fn get(&self, id: EntityId) -> Option<&Entity> {
        self.entities.get(&id)
    }

    pub fn get_mut(&mut self, id: EntityId) -> Option<&mut Entity> {
        self.entities.get_mut(&id)
    }

    pub fn len(&self) -> usize {
        self.entities.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entities.is_empty()
    }

    /// Entities in id order.
    pub fn iter(&self) -> impl Iterator<Item = &Entity> {
        self.entities.values()
    }

    /// Advance positions by velocity × `dt` (seconds). No collision or AI:
    /// this is deterministic infrastructure, not entity behavior.
    pub fn integrate(&mut self, dt: f64) {
        if !dt.is_finite() || dt < 0.0 {
            return;
        }
        for entity in self.entities.values_mut() {
            for axis in 0..3 {
                entity.position[axis] += entity.velocity[axis] * dt;
            }
        }
    }

    /// Rebuild a store from persisted entities. Ids must be unique, kinds
    /// non-empty, and positions/velocities finite; the next spawned id is
    /// `max(id) + 1`.
    pub fn restore(entities: impl IntoIterator<Item = Entity>) -> Result<Self, WorldError> {
        let mut store = Self::new();
        for entity in entities {
            if entity.kind.is_empty() {
                return Err(WorldError::InvalidSnapshot("empty entity kind".into()));
            }
            if !entity.position.iter().all(|v| v.is_finite())
                || !entity.velocity.iter().all(|v| v.is_finite())
            {
                return Err(WorldError::InvalidSnapshot(
                    "non-finite entity state".into(),
                ));
            }
            if entity.id.0 == u64::MAX {
                return Err(WorldError::InvalidSnapshot("entity id overflow".into()));
            }
            let id = entity.id;
            if store.entities.insert(id, entity).is_some() {
                return Err(WorldError::InvalidSnapshot("duplicate entity id".into()));
            }
            store.next_id = store.next_id.max(id.0 + 1);
        }
        Ok(store)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_and_iteration_are_deterministic() {
        let mut a = EntityStore::new();
        let mut b = EntityStore::new();
        for (kind, pos) in [
            ("minecraft:pig", [1.0, 2.0, 3.0]),
            ("minecraft:zombie", [4.0, 5.0, 6.0]),
        ] {
            assert_eq!(a.spawn(kind, pos), b.spawn(kind, pos));
        }
        let ids: Vec<_> = a.iter().map(|e| e.id).collect();
        assert_eq!(ids, vec![EntityId(0), EntityId(1)]);
        assert_eq!(a.get(EntityId(1)).unwrap().kind, "minecraft:zombie");
        assert!(a.remove(EntityId(0)).is_some());
        assert_eq!(a.len(), 1);
        assert!(a.remove(EntityId(9)).is_none());
    }

    #[test]
    fn integration_moves_by_velocity_deterministically() {
        let mut a = EntityStore::new();
        let mut b = EntityStore::new();
        for store in [&mut a, &mut b] {
            let id = store.spawn("minecraft:pig", [1.0, 2.0, 3.0]);
            store.get_mut(id).unwrap().velocity = [0.5, -1.0, 2.0];
        }
        a.integrate(0.5);
        b.integrate(0.5);
        let ea = a.get(EntityId(0)).unwrap();
        let eb = b.get(EntityId(0)).unwrap();
        assert_eq!(ea.position, [1.25, 1.5, 4.0]);
        assert_eq!(ea.position, eb.position);
        assert_eq!(ea.velocity, eb.velocity);
        a.integrate(0.0);
        assert_eq!(a.get(EntityId(0)).unwrap().position, [1.25, 1.5, 4.0]);
    }

    #[test]
    fn restore_preserves_ids_and_next_allocation() {
        let entities = vec![
            Entity {
                id: EntityId(3),
                kind: "minecraft:pig".into(),
                position: [-1.0, 64.0, 9.0],
                velocity: [0.0, -0.5, 0.0],
            },
            Entity {
                id: EntityId(7),
                kind: "minecraft:zombie".into(),
                position: [2.0, 60.0, -3.0],
                velocity: [0.1, 0.0, 0.2],
            },
        ];
        let mut store = EntityStore::restore(entities).unwrap();
        assert_eq!(store.len(), 2);
        assert_eq!(store.get(EntityId(7)).unwrap().kind, "minecraft:zombie");
        assert_eq!(store.spawn("minecraft:cow", [0.0; 3]), EntityId(8));
    }

    #[test]
    fn restore_rejects_duplicate_ids_and_bad_values() {
        let base = Entity {
            id: EntityId(0),
            kind: "minecraft:pig".into(),
            position: [0.0; 3],
            velocity: [0.0; 3],
        };
        assert!(EntityStore::restore(vec![base.clone(), base.clone()]).is_err());
        let mut non_finite = base.clone();
        non_finite.position[1] = f64::NAN;
        assert!(EntityStore::restore(vec![non_finite]).is_err());
        let mut empty_kind = base;
        empty_kind.kind.clear();
        assert!(EntityStore::restore(vec![empty_kind]).is_err());
    }
}
