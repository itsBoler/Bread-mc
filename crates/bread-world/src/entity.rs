//! Deterministic entity storage (infrastructure only).
//!
//! Entity identities are allocated in spawn order. No Bedrock entity behavior
//! is implemented here; this is the ownership/lifecycle foundation for later
//! simulation.

use std::collections::BTreeMap;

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
}
