//! Dropped-item physics, pickup and despawn (Phase 7f).
//!
//! Items are authoritative world entities. Motion is BREAD-defined vertical
//! gravity with block-floor collision; pickup radius/delay and despawn lifetime
//! are configurable approximations, not Bedrock parity claims.

use bread_core::grid::BlockPos;
use bread_world::{ItemEntity, StateId, World};

use crate::interaction::{Inventory, MAX_STACK};

/// Item lifecycle tuning. BREAD-defined.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemsConfig {
    /// Downward acceleration (blocks/s²).
    pub gravity: f64,
    /// Player-to-item pickup distance (blocks).
    pub pickup_radius: f64,
    /// Ticks an item must exist before pickup.
    pub pickup_delay: u32,
    /// Ticks before an item despawns.
    pub despawn_ticks: u32,
    /// Items of the same state within this distance merge (blocks).
    pub merge_radius: f64,
}

impl Default for ItemsConfig {
    fn default() -> Self {
        Self {
            gravity: 18.0,
            pickup_radius: 1.6,
            pickup_delay: 10,
            despawn_ticks: 6000,
            merge_radius: 0.5,
        }
    }
}

/// Deterministic item lifecycle events (for logging/tests).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemEvent {
    PickedUp { id: u64, state: StateId, count: u8 },
    Despawned { id: u64 },
    Merged { into: u64, from: u64, count: u8 },
}

/// Advance item physics and lifecycle for one tick.
///
/// `player_feet` is the authoritative player position when a player exists;
/// `inventory` receives picked-up block items. `is_solid` decides block-floor
/// collision (renderer/Game passes the canonical collision table).
pub fn tick_items(
    world: &mut World,
    player_feet: Option<[f64; 3]>,
    mut inventory: Option<&mut Inventory>,
    is_solid: impl Fn(StateId) -> bool,
    config: ItemsConfig,
    dt: f64,
) -> Vec<ItemEvent> {
    if !dt.is_finite() || dt < 0.0 {
        return Vec::new();
    }
    world.items_mut().tick(dt);
    let mut events = merge_items(world, config.merge_radius);

    let ids: Vec<u64> = world.items().iter().map(|item| item.id).collect();
    for id in ids {
        let Some(item) = world.items().get(id).copied() else {
            continue;
        };
        // Vertical physics with floor collision at the block under the item.
        let mut position = item.position;
        let mut velocity = item.velocity;
        velocity[1] -= config.gravity * dt;
        position[1] += velocity[1] * dt;
        let bx = position[0].floor() as i32;
        let bz = position[2].floor() as i32;
        let bottom = position[1] - 0.25;
        let by = bottom.floor() as i32;
        if velocity[1] <= 0.0
            && is_solid(world.get_block(BlockPos::new(bx, by, bz)))
            && bottom < (by + 1) as f64
        {
            position[1] = (by + 1) as f64 + 0.25;
            velocity[1] = 0.0;
            velocity[0] = 0.0;
            velocity[2] = 0.0;
        }
        if let Some(stored) = world.items_mut().get_mut(id) {
            stored.position = position;
            stored.velocity = velocity;
        }

        // Pickup.
        if item.age >= config.pickup_delay {
            if let (Some(feet), Some(inventory)) = (player_feet, inventory.as_deref_mut()) {
                let dx = position[0] - feet[0];
                let dy = position[1] - (feet[1] + 0.9);
                let dz = position[2] - feet[2];
                if (dx * dx + dy * dy + dz * dz).sqrt() <= config.pickup_radius {
                    let leftover = inventory.add_item(item.state, item.count);
                    if leftover == 0 {
                        world.remove_item(id);
                        events.push(ItemEvent::PickedUp {
                            id,
                            state: item.state,
                            count: item.count,
                        });
                        continue;
                    }
                    if leftover < item.count {
                        if let Some(stored) = world.items_mut().get_mut(id) {
                            stored.count = leftover;
                        }
                        events.push(ItemEvent::PickedUp {
                            id,
                            state: item.state,
                            count: item.count - leftover,
                        });
                        continue;
                    }
                }
            }
        }

        // Despawn.
        if item.age >= config.despawn_ticks {
            world.remove_item(id);
            events.push(ItemEvent::Despawned { id });
        }
    }
    events
}

/// Merge nearby dropped items of the same state, keeping the lower id and
/// respecting the stack limit. Deterministic (id order). BREAD-defined.
fn merge_items(world: &mut World, radius: f64) -> Vec<ItemEvent> {
    let snap: Vec<ItemEntity> = world.items().iter().copied().collect();
    let mut events = Vec::new();
    let mut removed: Vec<u64> = Vec::new();
    for a in 0..snap.len() {
        if removed.contains(&snap[a].id) {
            continue;
        }
        for b in (a + 1)..snap.len() {
            if removed.contains(&snap[b].id) || snap[a].state != snap[b].state {
                continue;
            }
            let dx = snap[a].position[0] - snap[b].position[0];
            let dy = snap[a].position[1] - snap[b].position[1];
            let dz = snap[a].position[2] - snap[b].position[2];
            if dx * dx + dy * dy + dz * dz > radius * radius {
                continue;
            }
            let combined = snap[a].count as u16 + snap[b].count as u16;
            if combined > MAX_STACK as u16 {
                continue;
            }
            if let Some(stored) = world.items_mut().get_mut(snap[a].id) {
                stored.count = combined as u8;
            }
            removed.push(snap[b].id);
            events.push(ItemEvent::Merged {
                into: snap[a].id,
                from: snap[b].id,
                count: combined as u8,
            });
        }
    }
    for id in removed {
        world.remove_item(id);
    }
    events
}

/// Spawn one dropped block item at a block centre with a small upward toss.
pub fn spawn_block_drop(world: &mut World, state: StateId, pos: BlockPos) -> Option<u64> {
    world.spawn_item(
        state,
        1,
        [pos.x as f64 + 0.5, pos.y as f64 + 0.5, pos.z as f64 + 0.5],
        [0.0, 1.0, 0.0],
    )
}

/// Snapshot/replay-friendly item state summary.
pub fn item_summary(world: &World) -> Vec<ItemEntity> {
    world.items().iter().copied().collect()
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
    fn nearby_same_state_items_merge() {
        let mut world = floor_world();
        let a = world
            .spawn_item(STONE, 1, [0.5, 1.5, 0.5], [0.0, 0.0, 0.0])
            .unwrap();
        let b = world
            .spawn_item(STONE, 1, [0.6, 1.5, 0.5], [0.0, 0.0, 0.0])
            .unwrap();
        let events = tick_items(&mut world, None, None, solid, ItemsConfig::default(), 0.05);
        assert!(events.iter().any(|e| matches!(e, ItemEvent::Merged { .. })));
        assert_eq!(world.items().iter().count(), 1);
        assert_eq!(world.items().get(a).unwrap().count, 2);
        assert!(world.items().get(b).is_none());
    }

    #[test]
    fn different_states_and_over_stack_do_not_merge() {
        let mut world = floor_world();
        // Different state: no merge.
        world.spawn_item(STONE, 1, [0.5, 1.5, 0.5], [0.0, 0.0, 0.0]);
        world.spawn_item(AIR, 1, [0.5, 1.5, 0.5], [0.0, 0.0, 0.0]);
        tick_items(&mut world, None, None, solid, ItemsConfig::default(), 0.05);
        assert_eq!(world.items().iter().count(), 2);
        // Over the stack limit: no merge.
        let mut world = floor_world();
        world.spawn_item(STONE, 63, [0.5, 1.5, 0.5], [0.0, 0.0, 0.0]);
        world.spawn_item(STONE, 2, [0.5, 1.5, 0.5], [0.0, 0.0, 0.0]);
        tick_items(&mut world, None, None, solid, ItemsConfig::default(), 0.05);
        assert_eq!(world.items().iter().count(), 2);
    }

    #[test]
    fn dropped_item_falls_and_rests_on_the_floor() {
        let mut world = floor_world();
        world
            .spawn_item(STONE, 1, [0.5, 3.0, 0.5], [0.0, 0.0, 0.0])
            .unwrap();
        for _ in 0..60 {
            tick_items(&mut world, None, None, solid, ItemsConfig::default(), 0.05);
        }
        let item = world.items().iter().next().unwrap();
        assert!(
            (item.position[1] - 1.25).abs() < 1e-6,
            "{:?}",
            item.position
        );
        assert_eq!(item.velocity[1], 0.0);
    }

    #[test]
    fn pickup_moves_items_into_the_inventory_after_delay() {
        let mut world = floor_world();
        world
            .spawn_item(STONE, 4, [0.5, 1.25, 0.5], [0.0, 0.0, 0.0])
            .unwrap();
        let mut inventory = Inventory::default();
        let mut picked = false;
        for _ in 0..40 {
            let events = tick_items(
                &mut world,
                Some([0.5, 1.0, 0.5]),
                Some(&mut inventory),
                solid,
                ItemsConfig::default(),
                0.05,
            );
            picked |= events
                .iter()
                .any(|e| matches!(e, ItemEvent::PickedUp { count: 4, .. }));
        }
        assert!(picked);
        assert!(world.items().is_empty());
        assert_eq!(inventory.slot(0), Some(STONE));
        assert_eq!(inventory.slot_stack(0).unwrap().count, 4);
    }

    #[test]
    fn pickup_respects_radius_and_partial_inventory_space() {
        let mut world = floor_world();
        world
            .spawn_item(STONE, 10, [0.5, 1.25, 0.5], [0.0, 0.0, 0.0])
            .unwrap();
        let mut inventory = Inventory::with_stacks([
            Some((StateId(9), 60)),
            Some((StateId(8), 60)),
            Some((StateId(7), 60)),
            Some((StateId(6), 60)),
            Some((StateId(5), 60)),
            Some((StateId(4), 60)),
            Some((StateId(3), 60)),
            Some((StateId(2), 60)),
            Some((StateId(2), 64)),
        ]);
        for _ in 0..20 {
            tick_items(
                &mut world,
                Some([20.0, 1.0, 20.0]),
                Some(&mut inventory),
                solid,
                ItemsConfig::default(),
                0.05,
            );
        }
        assert_eq!(world.items().len(), 1, "out of pickup range");

        for _ in 0..20 {
            tick_items(
                &mut world,
                Some([0.5, 1.0, 0.5]),
                Some(&mut inventory),
                solid,
                ItemsConfig::default(),
                0.05,
            );
        }
        // Partial matching stacks cannot take STONE (different state); only the
        // last full slot blocks the rest, so the whole stack remains.
        assert_eq!(world.items().len(), 1);
        assert_eq!(world.items().iter().next().unwrap().count, 10);
    }

    #[test]
    fn items_despawn_after_the_lifetime() {
        let mut world = floor_world();
        world
            .spawn_item(STONE, 1, [0.5, 1.25, 0.5], [0.0, 0.0, 0.0])
            .unwrap();
        let config = ItemsConfig {
            despawn_ticks: 3,
            ..ItemsConfig::default()
        };
        let mut despawned = false;
        for _ in 0..5 {
            for event in tick_items(&mut world, None, None, solid, config, 0.05) {
                despawned |= matches!(event, ItemEvent::Despawned { .. });
            }
        }
        assert!(despawned);
        assert!(world.items().is_empty());
    }

    #[test]
    fn item_lifecycle_is_deterministic_across_worlds() {
        let mut a = floor_world();
        let mut b = floor_world();
        for world in [&mut a, &mut b] {
            world
                .spawn_item(STONE, 2, [0.5, 2.5, 0.5], [0.0, 0.5, 0.0])
                .unwrap();
        }
        for _ in 0..30 {
            tick_items(&mut a, None, None, solid, ItemsConfig::default(), 0.05);
            tick_items(&mut b, None, None, solid, ItemsConfig::default(), 0.05);
        }
        assert_eq!(item_summary(&a), item_summary(&b));
    }
}
