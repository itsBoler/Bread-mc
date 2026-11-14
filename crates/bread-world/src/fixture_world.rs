//! Fixture world construction — the canonical BREAD test/demo world.
//!
//! Everything here is *synthetic* test content (not Minecraft content) and
//! is shared by tests, benchmarks, the headless renderer and the fixture APK
//! so all of them observe the identical world.
//!
//! Layout (32×32 island, two chunks per axis):
//! y 0..=2 stone, y=3 dirt, y=4 grass, with a slab staircase at the island
//! center and two `bread:glass` markers on the grass ring.
//!
//! `FIXTURE_BLOCK_NAMES` defines the fixture registry's registration order;
//! state ids are assigned in this order (air = 0). Append-only.

use bread_core::grid::BlockPos;

use crate::block::{StateId, StateRegistry};
use crate::world::World;

/// Registration order of fixture states (append-only): air is always id 0.
/// Matches the alphabetical order in `tests/reference/assets/fixtures/block_table.json`.
pub const FIXTURE_BLOCK_NAMES: [&str; 6] = [
    "minecraft:air",
    "bread:dirt",
    "bread:glass",
    "bread:grass",
    "bread:slab",
    "bread:stone",
];

/// Build the fixture registry: air + the five fixture blocks.
pub fn fixture_registry() -> StateRegistry {
    let mut registry = StateRegistry::new();
    for name in FIXTURE_BLOCK_NAMES {
        registry
            .register(name)
            .expect("fixture registration cannot overflow");
    }
    registry
}

/// The fixture registry's state id for `name` (panics if absent — names are
/// compile-time constants here).
pub fn fixture_state(registry: &StateRegistry, name: &str) -> StateId {
    registry
        .find(name)
        .expect("fixture block must be registered")
}

/// Build the 32×32×8 fixture island.
pub fn build_fixture_world(world: &mut World, registry: &StateRegistry) {
    let stone = fixture_state(registry, "bread:stone");
    let dirt = fixture_state(registry, "bread:dirt");
    let grass = fixture_state(registry, "bread:grass");
    let slab = fixture_state(registry, "bread:slab");
    let glass = fixture_state(registry, "bread:glass");

    for x in 0..32 {
        for z in 0..32 {
            for y in 0..=2 {
                world.set_block(BlockPos::new(x, y, z), stone).unwrap();
            }
            world.set_block(BlockPos::new(x, 3, z), dirt).unwrap();
            world.set_block(BlockPos::new(x, 4, z), grass).unwrap();
        }
    }

    // Slab staircase rising toward the center (3 steps).
    for (x, z, y) in [
        (13, 13, 5),
        (14, 13, 5),
        (15, 13, 5),
        (16, 13, 5),
        (14, 13, 6),
        (15, 13, 6),
        (15, 13, 7),
    ] {
        world.set_block(BlockPos::new(x, y, z), slab).unwrap();
    }

    // Glass markers flanking the staircase on the grass ring.
    for (x, z) in [(11, 13), (18, 13)] {
        world.set_block(BlockPos::new(x, 5, z), glass).unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixture_registry_is_stable() {
        let registry = fixture_registry();
        assert_eq!(registry.find("minecraft:air"), Some(StateId(0)));
        assert_eq!(registry.find("bread:stone"), Some(StateId(5)));
        assert_eq!(registry.len(), 6);
    }

    #[test]
    fn fixture_world_builds_deterministically() {
        let registry = fixture_registry();
        let mut a = World::new(StateId(0));
        let mut b = World::new(StateId(0));
        build_fixture_world(&mut a, &registry);
        build_fixture_world(&mut b, &registry);
        assert_eq!(
            a.get_block(BlockPos::new(0, 0, 0)),
            b.get_block(BlockPos::new(0, 0, 0))
        );
        assert_eq!(
            a.get_block(BlockPos::new(15, 7, 13)),
            fixture_state(&registry, "bread:slab")
        );
        assert_eq!(
            a.get_block(BlockPos::new(11, 5, 13)),
            fixture_state(&registry, "bread:glass")
        );
        assert_eq!(
            a.get_block(BlockPos::new(31, 4, 31)),
            fixture_state(&registry, "bread:grass")
        );
        assert_eq!(a.revision(), b.revision());
    }
}
