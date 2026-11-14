//! Biome identity: which biome a column belongs to.
//!
//! Biome *identity* is world state (bread-world); biome *colours* are
//! resource data (bread-resources: client biomes + colour maps). The two are
//! deliberately separate so that colour data can be reloaded (or swapped per
//! resource pack) without touching the world.

use std::collections::BTreeMap;

/// Identifier of a biome within a [`BiomeRegistry`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BiomeId(pub u16);

/// Name ↔ id mapping for biomes.
#[derive(Clone, Debug, Default)]
pub struct BiomeRegistry {
    names: Vec<String>,
    ids: BTreeMap<String, BiomeId>,
}

impl BiomeRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a biome name; re-registering returns the existing id.
    pub fn register(&mut self, name: impl Into<String>) -> BiomeId {
        let name = name.into();
        if let Some(&id) = self.ids.get(&name) {
            return id;
        }
        let id = BiomeId(self.names.len() as u16);
        self.names.push(name.clone());
        self.ids.insert(name, id);
        id
    }

    pub fn name(&self, id: BiomeId) -> Option<&str> {
        self.names.get(id.0 as usize).map(String::as_str)
    }

    pub fn find(&self, name: &str) -> Option<BiomeId> {
        self.ids.get(name).copied()
    }

    pub fn len(&self) -> usize {
        self.names.len()
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.names.iter().map(String::as_str)
    }

    pub fn from_names(names: &[String]) -> Self {
        let mut registry = Self::new();
        for name in names {
            registry.register(name.clone());
        }
        registry
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_assigns_stable_ids() {
        let mut r = BiomeRegistry::new();
        let a = r.register("minecraft:plains");
        let b = r.register("minecraft:swampland");
        assert_eq!(a, BiomeId(0));
        assert_eq!(b, BiomeId(1));
        assert_eq!(r.name(b), Some("minecraft:swampland"));
        assert_eq!(r.find("minecraft:plains"), Some(a));
        assert_eq!(
            r.register("minecraft:plains"),
            a,
            "re-registration is stable"
        );
    }
}
