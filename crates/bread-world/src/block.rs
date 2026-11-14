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

use std::collections::{BTreeMap, HashMap};

use crate::error::WorldError;

/// Opaque, engine-global block-state handle. `0` is conventionally air when
/// the registry is bootstrapped with air first, but the registry imposes no
/// semantic meaning on any id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StateId(pub u16);

/// A single registered block state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockStateDef {
    /// Canonical full name, e.g. `minecraft:oak_stairs[facing=north,half=bottom]`.
    pub name: String,
    /// Base block identifier without properties.
    pub block: String,
    /// Property values, canonically sorted by key.
    pub properties: BTreeMap<String, String>,
}

impl BlockStateDef {
    pub fn property(&self, key: &str) -> Option<&str> {
        self.properties.get(key).map(String::as_str)
    }
}

/// Parse and canonicalize `namespace:block[k=v,k2=v2]`.
/// Properties are sorted by key so equivalent spellings map to one state id.
pub fn canonical_state_name(raw: &str) -> Result<(String, BTreeMap<String, String>), WorldError> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(WorldError::InvalidStateName(raw.to_owned()));
    }
    let (block, prop_text) = match raw.split_once('[') {
        Some((block, rest)) => {
            let inner = rest
                .strip_suffix(']')
                .ok_or_else(|| WorldError::InvalidStateName(raw.to_owned()))?;
            (block.trim(), Some(inner))
        }
        None => (raw, None),
    };
    if block.is_empty() {
        return Err(WorldError::InvalidStateName(raw.to_owned()));
    }
    let mut properties = BTreeMap::new();
    if let Some(inner) = prop_text {
        if inner.trim().is_empty() {
            return Err(WorldError::InvalidStateName(raw.to_owned()));
        }
        for pair in inner.split(',') {
            let (key, value) = pair
                .split_once('=')
                .ok_or_else(|| WorldError::InvalidStateName(raw.to_owned()))?;
            let (key, value) = (key.trim(), value.trim());
            if key.is_empty() || value.is_empty() || properties.contains_key(key) {
                return Err(WorldError::InvalidStateName(raw.to_owned()));
            }
            properties.insert(key.to_owned(), value.to_owned());
        }
    }
    Ok((block.to_owned(), properties))
}

fn format_state(block: &str, properties: &BTreeMap<String, String>) -> String {
    if properties.is_empty() {
        return block.to_owned();
    }
    let props = properties
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join(",");
    format!("{block}[{props}]")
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

    /// Register a named state; re-registering the same canonical state
    /// returns the existing id instead of allocating a new one.
    pub fn register(&mut self, name: impl Into<String>) -> Result<StateId, WorldError> {
        let raw = name.into();
        let (block, properties) = canonical_state_name(&raw)?;
        let name = format_state(&block, &properties);
        if let Some(&id) = self.by_name.get(&name) {
            return Ok(id);
        }
        if self.defs.len() > u16::MAX as usize {
            return Err(WorldError::TooManyStates(self.defs.len()));
        }
        let id = StateId(self.defs.len() as u16);
        self.defs.push(BlockStateDef {
            name: name.clone(),
            block,
            properties,
        });
        self.by_name.insert(name, id);
        Ok(id)
    }

    /// Register a state from a block name and property pairs.
    pub fn register_with_properties(
        &mut self,
        block: &str,
        properties: &[(&str, &str)],
    ) -> Result<StateId, WorldError> {
        let mut map = BTreeMap::new();
        for (k, v) in properties {
            if map.insert((*k).to_owned(), (*v).to_owned()).is_some() {
                return Err(WorldError::InvalidStateName(block.to_owned()));
            }
        }
        self.register(format_state(block, &map))
    }

    pub fn state(&self, id: StateId) -> Option<&BlockStateDef> {
        self.defs.get(id.0 as usize)
    }

    pub fn find(&self, name: &str) -> Option<StateId> {
        let (block, properties) = canonical_state_name(name).ok()?;
        self.by_name
            .get(&format_state(&block, &properties))
            .copied()
    }

    /// Base block name of a state (no properties).
    pub fn block_name(&self, id: StateId) -> Option<&str> {
        self.state(id).map(|s| s.block.as_str())
    }

    /// Property value of a state.
    pub fn property(&self, id: StateId, key: &str) -> Option<&str> {
        self.state(id).and_then(|s| s.property(key))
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

    /// Rebuild a registry from canonical names in id order.
    pub fn from_names(names: &[String]) -> Result<Self, WorldError> {
        let mut registry = Self::new();
        for name in names {
            registry.register(name.clone())?;
        }
        Ok(registry)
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
    fn canonical_states_with_properties_are_deterministic() {
        let mut reg = StateRegistry::new();
        let a = reg
            .register("minecraft:oak_stairs[facing=north,half=bottom]")
            .unwrap();
        let b = reg
            .register("minecraft:oak_stairs[half=bottom,facing=north]")
            .unwrap();
        assert_eq!(a, b, "property order must not create a new state");
        assert_eq!(
            reg.state(a).unwrap().name,
            "minecraft:oak_stairs[facing=north,half=bottom]"
        );
        assert_eq!(reg.block_name(a), Some("minecraft:oak_stairs"));
        assert_eq!(reg.property(a, "facing"), Some("north"));
        assert_eq!(
            reg.find("minecraft:oak_stairs[facing=south,half=bottom]"),
            None
        );
        let c = reg
            .register_with_properties("bread:wire", &[("power", "0"), ("lit", "false")])
            .unwrap();
        assert_eq!(reg.property(c, "power"), Some("0"));
    }

    #[test]
    fn malformed_state_names_are_errors() {
        let mut reg = StateRegistry::new();
        for bad in ["", "a[b=c", "a[]", "a[b]", "a[b=c,b=d]", "a[b=]"] {
            assert!(reg.register(bad).is_err(), "must reject {bad:?}");
        }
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
