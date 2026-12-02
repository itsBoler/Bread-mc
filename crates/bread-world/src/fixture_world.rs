//! Fixture world construction — the canonical BREAD test/demo world.
//!
//! Everything here is *synthetic* test content (not Minecraft content) and
//! is shared by tests, benchmarks, the headless renderer and the fixture APK
//! so all of them observe the identical world.
//!
//! Layout (32×32 island, two chunks per axis):
//! - y 0..=2 stone, y=3 dirt, y=4 grass (the island body)
//! - a slab staircase rising at the centre (half-height slabs)
//! - a stair run beside it (straight + corner variants)
//! - a three-block wall run and a two-block fence run (connection shapes)
//! - a plant (cross geometry) next to the fence
//!
//! `FIXTURE_BLOCK_NAMES` defines the fixture registry's registration order;
//! state ids are assigned in this order (air = 0). Append-only.

use bread_core::grid::BlockPos;

use crate::block::{StateId, StateRegistry};
use crate::world::World;

/// Registration order of fixture states (append-only): air is always id 0.
/// Matches the alphabetical order in
/// `tests/reference/assets/fixtures/block_table.json`.
pub const FIXTURE_BLOCK_NAMES: [&str; 51] = [
    "minecraft:air",
    "bread:dirt",
    "bread:fence",
    "bread:glass",
    "bread:grass",
    "bread:grass_tinted",
    "bread:leaves",
    "bread:plant",
    "bread:slab_bottom",
    "bread:slab_top",
    "bread:stairs_north",
    "bread:stairs_north_inner_left",
    "bread:stairs_south",
    "bread:stairs_west",
    "bread:stone",
    "bread:wall",
    // Untinted grayscale-mask control for the biome-tint golden (append-only:
    // state ids above are pinned by tests).
    "bread:mask",
    // PBR material showcase (one effect per block).
    "bread:pbr_metal",
    "bread:pbr_rough",
    "bread:pbr_emissive",
    "bread:pbr_normal",
    "bread:pbr_foliage",
    // AO showcase blocks (not placed in the shared fixture world, so the
    // existing world golden remains pixel-identical).
    "bread:ao_stone",
    "bread:ao_control",
    "bread:ao_leaves",
    "bread:ao_pbr",
    // Generic redstone fixture family (BREAD-authored; not vanilla parity).
    "bread:redstone_wire",
    "bread:redstone_torch",
    "bread:redstone_lamp_off",
    "bread:redstone_lamp_on",
    "bread:stairs_east",
    "bread:pane",
    "bread:pane[connection_north=true]",
    "bread:door[facing=north,open_bit=false,door_hinge_bit=false,upper_block_bit=false]",
    "bread:door[facing=south,open_bit=false,door_hinge_bit=true,upper_block_bit=false]",
    "bread:door[facing=east,open_bit=true,door_hinge_bit=false,upper_block_bit=false]",
    "bread:door[facing=west,open_bit=true,door_hinge_bit=true,upper_block_bit=true]",
    "bread:trapdoor[facing=north,open_bit=false,upside_down_bit=false]",
    "bread:trapdoor[facing=south,open_bit=true,upside_down_bit=false]",
    "bread:trapdoor[facing=east,open_bit=false,upside_down_bit=true]",
    "bread:trapdoor[facing=west,open_bit=true,upside_down_bit=true]",
    "bread:composter[composter_fill_level=0]",
    "bread:composter[composter_fill_level=4]",
    "bread:composter[composter_fill_level=8]",
    "bread:cake[bite_counter=0]",
    "bread:cake[bite_counter=3]",
    "bread:cake[bite_counter=6]",
    "bread:box",
    "bread:translucent",
    "bread:water",
    "bread:fence_gate_north",
];

/// Build the fixture registry: air + the fixture blocks.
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
    let slab_bottom = fixture_state(registry, "bread:slab_bottom");
    let slab_top = fixture_state(registry, "bread:slab_top");
    let stairs_north = fixture_state(registry, "bread:stairs_north");
    let stairs_north_inner = fixture_state(registry, "bread:stairs_north_inner_left");
    let stairs_south = fixture_state(registry, "bread:stairs_south");
    let stairs_west = fixture_state(registry, "bread:stairs_west");
    let wall = fixture_state(registry, "bread:wall");
    let grass_tinted = fixture_state(registry, "bread:grass_tinted");
    let leaves = fixture_state(registry, "bread:leaves");
    let pbr_metal = fixture_state(registry, "bread:pbr_metal");
    let pbr_rough = fixture_state(registry, "bread:pbr_rough");
    let pbr_emissive = fixture_state(registry, "bread:pbr_emissive");
    let pbr_normal = fixture_state(registry, "bread:pbr_normal");
    let pbr_foliage = fixture_state(registry, "bread:pbr_foliage");
    let fence = fixture_state(registry, "bread:fence");
    let plant = fixture_state(registry, "bread:plant");

    for x in 0..32 {
        for z in 0..32 {
            for y in 0..=2 {
                world.set_block(BlockPos::new(x, y, z), stone).unwrap();
            }
            world.set_block(BlockPos::new(x, 3, z), dirt).unwrap();
            world.set_block(BlockPos::new(x, 4, z), grass).unwrap();
        }
    }

    // Slab staircase (bottom slabs) climbing to a top slab landing.
    for (x, z, y) in [
        (13, 13, 5),
        (14, 13, 5),
        (15, 13, 5),
        (16, 13, 5),
        (14, 13, 6),
        (15, 13, 6),
        (15, 13, 7),
    ] {
        world
            .set_block(BlockPos::new(x, y, z), slab_bottom)
            .unwrap();
    }
    // A top slab next to the staircase (the other vertical half).
    world.set_block(BlockPos::new(17, 5, 13), slab_top).unwrap();

    // Stair run: straight north, inner corner and a west-facing stair.
    world
        .set_block(BlockPos::new(19, 5, 13), stairs_north)
        .unwrap();
    world
        .set_block(BlockPos::new(20, 5, 13), stairs_north_inner)
        .unwrap();
    world
        .set_block(BlockPos::new(21, 5, 13), stairs_south)
        .unwrap();
    world
        .set_block(BlockPos::new(22, 5, 13), stairs_west)
        .unwrap();

    // Three-block wall run (middle block drops its post) and a fence run.
    for x in 5..8 {
        world.set_block(BlockPos::new(x, 5, 8), wall).unwrap();
    }
    for x in 5..7 {
        world.set_block(BlockPos::new(x, 5, 11), fence).unwrap();
    }
    // A plant (cross geometry) next to the fence run.
    world.set_block(BlockPos::new(7, 5, 11), plant).unwrap();

    // Biome-tinted grass patch (grayscale mask × biome grass colour) and a
    // small foliage blob (grayscale mask × biome foliage colour).
    for x in 24..27 {
        for z in 20..23 {
            world
                .set_block(BlockPos::new(x, 5, z), grass_tinted)
                .unwrap();
        }
    }
    for (x, y, z) in [(25, 6, 21), (26, 6, 21), (25, 6, 22), (25, 7, 21)] {
        world.set_block(BlockPos::new(x, y, z), leaves).unwrap();
    }

    // PBR material showcase row (metal, rough, emissive, normal-mapped).
    for (i, state) in [pbr_metal, pbr_rough, pbr_emissive, pbr_normal]
        .into_iter()
        .enumerate()
    {
        world
            .set_block(BlockPos::new(18 + i as i32, 5, 18), state)
            .unwrap();
    }
    // Combined biome tint + PBR material (foliage tint on a rough dielectric).
    world
        .set_block(BlockPos::new(22, 5, 18), pbr_foliage)
        .unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixture_registry_is_stable() {
        let registry = fixture_registry();
        assert_eq!(registry.find("minecraft:air"), Some(StateId(0)));
        assert_eq!(registry.find("bread:stone"), Some(StateId(14)));
        assert_eq!(registry.len(), FIXTURE_BLOCK_NAMES.len());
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
            fixture_state(&registry, "bread:slab_bottom")
        );
        assert_eq!(
            a.get_block(BlockPos::new(17, 5, 13)),
            fixture_state(&registry, "bread:slab_top")
        );
        assert_eq!(
            a.get_block(BlockPos::new(19, 5, 13)),
            fixture_state(&registry, "bread:stairs_north")
        );
        assert_eq!(
            a.get_block(BlockPos::new(6, 5, 8)),
            fixture_state(&registry, "bread:wall")
        );
        assert_eq!(
            a.get_block(BlockPos::new(5, 5, 11)),
            fixture_state(&registry, "bread:fence")
        );
        assert_eq!(
            a.get_block(BlockPos::new(7, 5, 11)),
            fixture_state(&registry, "bread:plant")
        );
        assert_eq!(
            a.get_block(BlockPos::new(25, 5, 21)),
            fixture_state(&registry, "bread:grass_tinted")
        );
        assert_eq!(
            a.get_block(BlockPos::new(25, 7, 21)),
            fixture_state(&registry, "bread:leaves")
        );
        assert_eq!(
            a.get_block(BlockPos::new(31, 4, 31)),
            fixture_state(&registry, "bread:grass")
        );
        assert_eq!(a.revision(), b.revision());
    }
}
