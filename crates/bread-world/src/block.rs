//! Block-state identifiers and the engine's state registry.
//!
//! A `StateId` is an opaque engine-global handle to one fully-specified block
//! state (e.g. `"minecraft:stone"`, later `"minecraft:oak_stairs[facing=north]"`).
//! IDs are assigned sequentially by `StateRegistry` in registration order;
//! registries built from the same input sequence produce identical IDs
//! (important for reproducible tests and saves).
//!
//! Vanilla Bedrock assigns ~1500 blocks and thousands of states — `u16` holds
//! 65,536, far above today's needs, and the registry rejects overflow loudly.

use std::collections::HashMap;

use crate::error::WorldError;

/// Opaque, engine-global block-state handle. `0` is conventionally air when
/// the registry is bootstrapped with air first, but the registry imposes no
/// semantic meaning on any id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StateId(pub u16);

/// A single registered block state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockStateDef {
    /// Canonical name, e.g. `minecraft:stone`.
    pub name: String,
}

/// Sequential registry of block states.
///
/// Not valid to clone-and-extend divergently for persistence; persistence
/// will serialize the registry name list itself (Phase 6).
#[derive(Clone, Debug, Default)]
pub struct StateRegistry {
    defs: Vec<BlockStateDef>,
    by_name: HashMap<String, StateId>,
}

impl StateRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a named state; re-registering the same name returns the
    /// existing id instead of allocating a new one.
    pub fn register(&mut self, name: impl Into<String>) -> Result<StateId, WorldError> {
        let name = name.into();
        if let Some(&id) = self.by_name.get(&name) {
            return Ok(id);
        }
        if self.defs.len() > u16::MAX as usize {
            return Err(WorldError::TooManyStates(self.defs.len()));
        }
        let id = StateId(self.defs.len() as u16);
        self.defs.push(BlockStateDef { name: name.clone() });
        self.by_name.insert(name, id);
        Ok(id)
    }

    pub fn state(&self, id: StateId) -> Option<&BlockStateDef> {
        self.defs.get(id.0 as usize)
    }

    pub fn find(&self, name: &str) -> Option<StateId> {
        self.by_name.get(name).copied()
    }

    pub fn len(&self) -> usize {
        self.defs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.defs.is_empty()
    }

    /// Registered names in id order — the canonical serialization order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.defs.iter().map(|d| d.name.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_sequential_and_stable() {
        let mut reg = StateRegistry::new();
        let a = reg.register("minecraft:air").unwrap();
        let b = reg.register("minecraft:stone").unwrap();
        assert_eq!(a, StateId(0));
        assert_eq!(b, StateId(1));
        assert_eq!(reg.find("minecraft:stone"), Some(StateId(1)));
        assert_eq!(reg.state(StateId(0)).unwrap().name, "minecraft:air");
    }

    #[test]
    fn re_registering_returns_same_id() {
        let mut reg = StateRegistry::new();
        let a = reg.register("minecraft:dirt").unwrap();
        let b = reg.register("minecraft:dirt").unwrap();
        assert_eq!(a, b);
        assert_eq!(reg.len(), 1);
    }

    #[test]
    fn registry_names_preserve_id_order() {
        let mut reg = StateRegistry::new();
        reg.register("minecraft:a").unwrap();
        reg.register("minecraft:b").unwrap();
        let names: Vec<_> = reg.names().collect();
        assert_eq!(names, ["minecraft:a", "minecraft:b"]);
    }
}
