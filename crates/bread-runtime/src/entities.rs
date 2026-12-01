//! Generic entity physics (Phase 6).
//!
//! BREAD-defined vertical gravity with block-floor collision for non-item
//! entities. This is deterministic infrastructure, not Bedrock entity behavior
//! or AI; full behavior/AI remains open.

use bread_core::grid::BlockPos;
use bread_world::{EntityStore, StateId, World};

/// Downward acceleration (blocks/s²). BREAD-defined.
pub const ENTITY_GRAVITY: f64 = 18.0;
/// Entity half-height used for floor collision (blocks).
pub const ENTITY_HALF_HEIGHT: f64 = 0.4;

/// Advance entity positions with gravity and block-floor collision.
///
/// `is_solid` decides floor collision (Game passes the canonical collision
/// table; headless passes a non-air approximation). Deterministic in id order.
pub fn tick_entities(
    entities: &mut EntityStore,
    world: &World,
    is_solid: impl Fn(StateId) -> bool,
    dt: f64,
) {
    if !dt.is_finite() || dt < 0.0 {
        return;
    }
    let ids: Vec<bread_world::EntityId> = entities.iter().map(|e| e.id).collect();
    for id in ids {
        let Some(entity) = entities.get(id) else {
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
        if let Some(stored) = entities.get_mut(id) {
            stored.position = position;
            stored.velocity = velocity;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bread_world::StateId;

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
        let world = floor_world();
        let mut entities = EntityStore::new();
        let id = entities.spawn("minecraft:pig", [0.5, 5.0, 0.5]);
        for _ in 0..200 {
            tick_entities(&mut entities, &world, solid, 0.05);
        }
        let e = entities.get(id).unwrap();
        assert!((e.position[1] - (1.0 + ENTITY_HALF_HEIGHT)).abs() < 1e-6);
        assert_eq!(e.velocity, [0.0; 3]);
    }

    #[test]
    fn entity_physics_is_deterministic_across_stores() {
        let world = floor_world();
        let mut a = EntityStore::new();
        let mut b = EntityStore::new();
        a.spawn("minecraft:pig", [0.5, 4.0, 0.5]);
        b.spawn("minecraft:pig", [0.5, 4.0, 0.5]);
        for _ in 0..50 {
            tick_entities(&mut a, &world, solid, 0.05);
            tick_entities(&mut b, &world, solid, 0.05);
        }
        assert_eq!(
            a.iter().next().unwrap().position,
            b.iter().next().unwrap().position
        );
    }
}
