//! Generic entity physics (Phase 6).
//!
//! BREAD-defined vertical gravity with block-floor collision for non-item
//! entities. This is deterministic infrastructure, not Bedrock entity behavior
//! or AI; full behavior/AI remains open.

use bread_core::grid::BlockPos;
use bread_world::{EntityId, StateId, World};

/// Downward acceleration (blocks/s²). BREAD-defined.
pub const ENTITY_GRAVITY: f64 = 18.0;
/// Entity half-height used for floor collision (blocks).
pub const ENTITY_HALF_HEIGHT: f64 = 0.4;

/// Advance entity positions with gravity and block-floor collision.
///
/// `is_solid` decides floor collision (Game passes the canonical collision
/// table; headless passes a non-air approximation). Deterministic in id order.
pub fn tick_entities(world: &mut World, is_solid: impl Fn(StateId) -> bool, dt: f64) {
    if !dt.is_finite() || dt < 0.0 {
        return;
    }
    let ids: Vec<EntityId> = world.entities().iter().map(|e| e.id).collect();
    for id in ids {
        let Some(entity) = world.entities().get(id) else {
            continue;
        };
        let mut position = entity.position;
        let mut velocity = entity.velocity;
        velocity[1] -= ENTITY_GRAVITY * dt;
        for axis in 0..3 {
            position[axis] += velocity[axis] * dt;
        }
        let bx = position[0].floor() as i32;
        let bz = position[2].floor() as i32;
        let bottom = position[1] - ENTITY_HALF_HEIGHT;
        let by = bottom.floor() as i32;
        if velocity[1] <= 0.0
            && is_solid(world.get_block(BlockPos::new(bx, by, bz)))
            && bottom < (by + 1) as f64
        {
            position[1] = (by + 1) as f64 + ENTITY_HALF_HEIGHT;
            velocity = [0.0; 3];
        }
        // Horizontal wall collision (point sample at the entity's body y).
        // Deterministic per-axis revert so entities cannot pass through walls.
        let body_y = position[1].floor() as i32;
        let hx = position[0].floor() as i32;
        let hz = position[2].floor() as i32;
        if is_solid(world.get_block(BlockPos::new(hx, body_y, hz))) {
            position[0] = entity.position[0];
            velocity[0] = 0.0;
        }
        let hx = position[0].floor() as i32;
        let hz = position[2].floor() as i32;
        if is_solid(world.get_block(BlockPos::new(hx, body_y, hz))) {
            position[2] = entity.position[2];
            velocity[2] = 0.0;
        }
        if let Some(stored) = world.entities_mut().get_mut(id) {
            stored.position = position;
            stored.velocity = velocity;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bread_world::{EntityStore, StateId};

    const AIR: StateId = StateId(0);
    const STONE: StateId = StateId(1);

    fn floor_world() -> World {
        let mut world = World::new(AIR);
        for x in -2..=2 {
            for z in -2..=2 {
                world.set_block(BlockPos::new(x, 0, z), STONE).unwrap();
            }
        }
        world
    }

    fn solid(state: StateId) -> bool {
        state == STONE
    }

    #[test]
    fn entity_falls_and_rests_on_the_floor() {
        let mut world = floor_world();
        let id = world.spawn_entity("minecraft:pig", [0.5, 5.0, 0.5]);
        for _ in 0..200 {
            tick_entities(&mut world, solid, 0.05);
        }
        let e = world.entities().get(id).unwrap();
        assert!((e.position[1] - (1.0 + ENTITY_HALF_HEIGHT)).abs() < 1e-6);
        assert_eq!(e.velocity, [0.0; 3]);
    }

    #[test]
    fn entity_horizontal_wall_collision_stops_motion() {
        let mut world = floor_world();
        // Wall column at x=2.
        for y in 1..=3 {
            world.set_block(BlockPos::new(2, y, 0), STONE).unwrap();
        }
        let id = world.spawn_entity("minecraft:pig", [1.5, 1.4, 0.5]);
        world.entities_mut().get_mut(id).unwrap().velocity = [2.0, 0.0, 0.0];
        for _ in 0..100 {
            tick_entities(&mut world, solid, 0.05);
        }
        let e = world.entities().get(id).unwrap();
        assert!(e.position[0] < 2.0, "entity entered the wall: {e:?}");
        assert_eq!(e.velocity[0], 0.0);
    }

    #[test]
    fn entity_physics_is_deterministic_across_stores() {
        let mut a = floor_world();
        let mut b = floor_world();
        a.spawn_entity("minecraft:pig", [0.5, 4.0, 0.5]);
        b.spawn_entity("minecraft:pig", [0.5, 4.0, 0.5]);
        for _ in 0..50 {
            tick_entities(&mut a, solid, 0.05);
            tick_entities(&mut b, solid, 0.05);
        }
        assert_eq!(
            a.entities().iter().next().unwrap().position,
            b.entities().iter().next().unwrap().position
        );
    }

    #[test]
    fn entity_store_restore_rejects_empty_kind() {
        let result = EntityStore::restore(std::iter::once(bread_world::Entity {
            id: EntityId(0),
            kind: String::new(),
            position: [0.0; 3],
            velocity: [0.0; 3],
        }));
        assert!(
            result.is_err(),
            "restore must reject an entity with an empty kind"
        );
    }

    #[test]
    fn entity_store_restore_rejects_duplicate_ids() {
        let e1 = bread_world::Entity {
            id: EntityId(5),
            kind: "minecraft:pig".into(),
            position: [0.0; 3],
            velocity: [0.0; 3],
        };
        assert!(EntityStore::restore(std::iter::once(e1)).is_ok());
        // Two entities sharing an id within one restore call are rejected.
        let a = bread_world::Entity {
            id: EntityId(5),
            kind: "minecraft:pig".into(),
            position: [0.0; 3],
            velocity: [0.0; 3],
        };
        let b = bread_world::Entity {
            id: EntityId(5),
            kind: "minecraft:cow".into(),
            position: [1.0; 3],
            velocity: [0.0; 3],
        };
        assert!(EntityStore::restore([a, b].into_iter()).is_err());
    }
}
