//! World-integrated generic redstone syncing (Phase 8b, BREAD fixture family).
//!
//! This is **not** a vanilla Bedrock redstone implementation. It maps BREAD's
//! own fixture blocks to the generic power graph (`bread-simulation::redstone`)
//! and toggles consumer off/on states. Vanilla component timing/order remains
//! UNKNOWN (ADR-0020/0021).

use std::collections::BTreeMap;

use bread_core::grid::BlockPos;
use bread_simulation::{PowerGraph, RedstoneRole};
use bread_world::{StateId, StateRegistry, World};

/// Off/on states for one consumer family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ConsumerPair {
    off: StateId,
    on: StateId,
}

/// Deterministic redstone bindings + world scan/sync.
#[derive(Clone, Debug, Default)]
pub struct RedstoneSystem {
    roles: BTreeMap<StateId, RedstoneRole>,
    consumers: Vec<ConsumerPair>,
}

impl RedstoneSystem {
    pub fn new() -> Self {
        Self::default()
    }

    /// Bind one canonical state to a graph role.
    pub fn bind(&mut self, registry: &StateRegistry, name: &str, role: RedstoneRole) -> bool {
        let Some(state) = registry.find(name) else {
            return false;
        };
        self.roles.insert(state, role);
        true
    }

    /// Bind an off/on consumer pair at the same minimum power.
    pub fn bind_consumer(
        &mut self,
        registry: &StateRegistry,
        off_name: &str,
        on_name: &str,
        min_power: u8,
    ) -> bool {
        let (Some(off), Some(on)) = (registry.find(off_name), registry.find(on_name)) else {
            return false;
        };
        let role = RedstoneRole::Consumer { min_power };
        self.roles.insert(off, role);
        self.roles.insert(on, role);
        self.consumers.push(ConsumerPair { off, on });
        true
    }

    pub fn bound_state_count(&self) -> usize {
        self.roles.len()
    }

    pub fn is_empty(&self) -> bool {
        self.roles.is_empty()
    }

    fn consumer_pair(&self, state: StateId) -> Option<ConsumerPair> {
        self.consumers
            .iter()
            .find(|p| p.off == state || p.on == state)
            .copied()
    }

    /// Scan loaded chunks, solve the graph and toggle consumer states.
    /// Returns changed positions in deterministic order.
    pub fn sync(&self, world: &mut World) -> Vec<BlockPos> {
        if self.roles.is_empty() {
            return Vec::new();
        }
        let mut graph = PowerGraph::new();
        let mut consumers: Vec<(BlockPos, StateId)> = Vec::new();

        for chunk_pos in world.chunk_positions() {
            let Some(chunk) = world.chunk(chunk_pos) else {
                continue;
            };
            for section_y in chunk.section_ys() {
                let Some(section) = chunk.section(section_y) else {
                    continue;
                };
                for ly in 0..16 {
                    for lz in 0..16 {
                        for lx in 0..16 {
                            let Ok(state) = section.get(lx, ly, lz) else {
                                continue;
                            };
                            let Some(&role) = self.roles.get(&state) else {
                                continue;
                            };
                            let pos = BlockPos::new(
                                chunk_pos.x * 16 + lx as i32,
                                section_y * 16 + ly as i32,
                                chunk_pos.z * 16 + lz as i32,
                            );
                            graph.insert(pos, role);
                            if matches!(role, RedstoneRole::Consumer { .. }) {
                                consumers.push((pos, state));
                            }
                        }
                    }
                }
            }
        }

        if graph.is_empty() {
            return Vec::new();
        }
        let power = graph.solve();
        let mut changed = Vec::new();
        for (pos, state) in consumers {
            let Some(pair) = self.consumer_pair(state) else {
                continue;
            };
            let desired = if power.is_lit(pos) { pair.on } else { pair.off };
            if desired != state && world.set_block(pos, desired).is_ok() {
                changed.push(pos);
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AIR: StateId = StateId(0);

    fn registry() -> (StateRegistry, StateId, StateId, StateId, StateId, StateId) {
        let mut r = StateRegistry::new();
        r.register("test:air").unwrap();
        let torch = r.register("test:torch").unwrap();
        let wire = r.register("test:wire").unwrap();
        let lamp_off = r.register("test:lamp_off").unwrap();
        let lamp_on = r.register("test:lamp_on").unwrap();
        let stone = r.register("test:stone").unwrap();
        (r, torch, wire, lamp_off, lamp_on, stone)
    }

    fn system(reg: &StateRegistry) -> RedstoneSystem {
        let mut s = RedstoneSystem::new();
        assert!(s.bind(
            reg,
            "test:torch",
            RedstoneRole::Producer {
                power: 15,
                faces: bread_simulation::FaceMask::ALL,
                strong_face: bread_simulation::Face::Up,
            },
        ));
        assert!(s.bind(reg, "test:wire", RedstoneRole::Wire));
        assert!(s.bind_consumer(reg, "test:lamp_off", "test:lamp_on", 1));
        s
    }

    fn circuit_world(torch: StateId, wire: StateId, lamp: StateId) -> World {
        let mut w = World::new(AIR);
        w.set_block(BlockPos::new(0, 1, 0), torch).unwrap();
        for x in 1..=3 {
            w.set_block(BlockPos::new(x, 1, 0), wire).unwrap();
        }
        w.set_block(BlockPos::new(4, 1, 0), lamp).unwrap();
        w
    }

    #[test]
    fn powered_lamp_turns_on_and_unpowered_turns_off() {
        let (reg, torch, wire, lamp_off, lamp_on, _) = registry();
        let sys = system(&reg);
        let mut world = circuit_world(torch, wire, lamp_off);
        let changed = sys.sync(&mut world);
        assert_eq!(changed, vec![BlockPos::new(4, 1, 0)]);
        assert_eq!(world.get_block(BlockPos::new(4, 1, 0)), lamp_on);
        assert!(sys.sync(&mut world).is_empty(), "second sync is a no-op");

        world.set_block(BlockPos::new(0, 1, 0), AIR).unwrap();
        let changed = sys.sync(&mut world);
        assert_eq!(changed, vec![BlockPos::new(4, 1, 0)]);
        assert_eq!(world.get_block(BlockPos::new(4, 1, 0)), lamp_off);
    }

    #[test]
    fn unbound_blocks_are_ignored_and_insulators_break_power() {
        let (reg, torch, wire, lamp_off, lamp_on, stone) = registry();
        let sys = system(&reg);
        let mut world = circuit_world(torch, wire, lamp_off);
        world.set_block(BlockPos::new(2, 1, 0), stone).unwrap();
        let changed = sys.sync(&mut world);
        assert!(changed.is_empty());
        assert_eq!(world.get_block(BlockPos::new(4, 1, 0)), lamp_off);
        assert_ne!(world.get_block(BlockPos::new(2, 1, 0)), lamp_on);
    }

    #[test]
    fn sync_is_deterministic_for_identical_worlds() {
        let (reg, torch, wire, lamp_off, _, _) = registry();
        let sys = system(&reg);
        let mut a = circuit_world(torch, wire, lamp_off);
        let mut b = circuit_world(torch, wire, lamp_off);
        assert_eq!(sys.sync(&mut a), sys.sync(&mut b));
        assert_eq!(a.chunk_positions(), b.chunk_positions());
    }

    #[test]
    fn empty_system_is_a_no_op() {
        let (_, torch, _, _, _, _) = registry();
        let mut world = World::new(AIR);
        world.set_block(BlockPos::new(0, 0, 0), torch).unwrap();
        assert!(RedstoneSystem::new().sync(&mut world).is_empty());
    }
}
