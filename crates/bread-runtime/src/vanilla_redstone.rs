//! Vanilla redstone-wire/component state wiring (Phase 8d/8e).
//!
//! Operates on canonical Bedrock states:
//! `minecraft:redstone_wire` (`redstone_signal` 0..15 plus directional
//! `none`/`side` connections), lit/unlit torches, powered/unpowered repeaters,
//! redstone blocks and lamps.
//!
//! **Evidence boundary**
//! - State names/property names: Bedrock Samples (VERIFIED_OFFICIAL).
//! - Wire signal 0..15, repeater delay 0..3 (1–4 redstone ticks), cardinal
//!   directions: Minecraft Wiki/Microsoft Learn (COMMUNITY_DOCUMENTED /
//!   VERIFIED_OFFICIAL listings).
//! - Wire directional values `none`/`side` are COMMUNITY_DOCUMENTED/upcoming
//!   BE 26.60; `up` step-down is not generated yet.
//! - Repeater/torch timing and pulse extension: Microsoft Learn guide
//!   (VERIFIED_OFFICIAL guide-level) + P/C phase community docs.
//! - Wire decay, horizontal-only connectivity, solid-block weak-conductor
//!   treatment and repeater `cardinal_direction` as output direction are
//!   **INFERRED**.
//! - Torch burnout, repeater locking, comparators, observers, pistons and
//!   exact update ordering are **UNKNOWN / not implemented**.
//!
//! The renderer is not involved; this is authoritative world-state simulation.

use std::collections::{BTreeMap, BTreeSet};

use bread_core::grid::BlockPos;
use bread_simulation::{Face, FaceMask, PowerGraph, RedstoneRole, RedstoneTorch, Repeater};
use bread_world::{StateId, StateRegistry, World};

const NORTH: u8 = 1 << 0;
const EAST: u8 = 1 << 1;
const SOUTH: u8 = 1 << 2;
const WEST: u8 = 1 << 3;

fn face_bit(face: Face) -> Option<u8> {
    match face {
        Face::North => Some(NORTH),
        Face::East => Some(EAST),
        Face::South => Some(SOUTH),
        Face::West => Some(WEST),
        Face::Up | Face::Down => None,
    }
}

fn horizontal_faces() -> [Face; 4] {
    [Face::North, Face::East, Face::South, Face::West]
}

fn cardinal_name(face: Face) -> &'static str {
    match face {
        Face::North => "north",
        Face::South => "south",
        Face::East => "east",
        Face::West => "west",
        Face::Up => "up",
        Face::Down => "down",
    }
}

fn torch_value(attached: Face) -> &'static str {
    match attached {
        Face::Down => "top",
        Face::North => "north",
        Face::South => "south",
        Face::West => "west",
        Face::East => "east",
        Face::Up => "top",
    }
}

/// All fixture/vanilla component states used by the wire system.
#[derive(Clone, Debug)]
pub struct VanillaWireStates {
    air: StateId,
    wire: BTreeMap<(u8, u8), StateId>,
    wire_info: BTreeMap<StateId, (u8, u8)>,
    torches: BTreeMap<(Face, bool), StateId>,
    torch_info: BTreeMap<StateId, (Face, bool)>,
    repeaters: BTreeMap<(Face, u8, bool), StateId>,
    repeater_info: BTreeMap<StateId, (Face, u8, bool)>,
    redstone_block: StateId,
    lamp_off: StateId,
    lamp_on: StateId,
    connectable: BTreeSet<StateId>,
}

impl VanillaWireStates {
    pub fn register(registry: &mut StateRegistry) -> Result<Self, bread_world::WorldError> {
        let air = registry.find("minecraft:air").unwrap_or(StateId(0));
        let mut wire = BTreeMap::new();
        let mut wire_info = BTreeMap::new();
        for signal in 0..=15u8 {
            for mask in 0..=15u8 {
                let id = registry.register(wire_name(mask, signal))?;
                wire.insert((signal, mask), id);
                wire_info.insert(id, (signal, mask));
            }
        }

        let mut torches = BTreeMap::new();
        let mut torch_info = BTreeMap::new();
        for attached in [Face::Down, Face::North, Face::South, Face::West, Face::East] {
            for lit in [false, true] {
                let block = if lit {
                    "minecraft:redstone_torch"
                } else {
                    "minecraft:unlit_redstone_torch"
                };
                let id = registry.register(format!(
                    "{block}[torch_facing_direction={}]",
                    torch_value(attached)
                ))?;
                torches.insert((attached, lit), id);
                torch_info.insert(id, (attached, lit));
            }
        }

        let mut repeaters = BTreeMap::new();
        let mut repeater_info = BTreeMap::new();
        for front in [Face::North, Face::South, Face::East, Face::West] {
            for delay in 0..=3u8 {
                for powered in [false, true] {
                    let block = if powered {
                        "minecraft:powered_repeater"
                    } else {
                        "minecraft:unpowered_repeater"
                    };
                    let id = registry.register(format!(
                        "{block}[minecraft:cardinal_direction={},repeater_delay={delay}]",
                        cardinal_name(front)
                    ))?;
                    repeaters.insert((front, delay, powered), id);
                    repeater_info.insert(id, (front, delay, powered));
                }
            }
        }

        let redstone_block = registry.register("minecraft:redstone_block")?;
        let lamp_off = registry.register("minecraft:redstone_lamp")?;
        let lamp_on = registry.register("minecraft:lit_redstone_lamp")?;

        let mut connectable: BTreeSet<StateId> = BTreeSet::new();
        connectable.extend(wire.values().copied());
        connectable.extend(torches.values().copied());
        connectable.extend(repeaters.values().copied());
        connectable.insert(redstone_block);
        connectable.insert(lamp_off);
        connectable.insert(lamp_on);

        Ok(Self {
            air,
            wire,
            wire_info,
            torches,
            torch_info,
            repeaters,
            repeater_info,
            redstone_block,
            lamp_off,
            lamp_on,
            connectable,
        })
    }

    pub fn air(&self) -> StateId {
        self.air
    }

    pub fn wire_state(&self, signal: u8, mask: u8) -> StateId {
        self.wire[&(signal.min(15), mask & 0x0F)]
    }

    pub fn wire_signal(&self, state: StateId) -> Option<u8> {
        self.wire_info.get(&state).map(|(signal, _)| *signal)
    }

    pub fn wire_connections(&self, state: StateId) -> Option<u8> {
        self.wire_info.get(&state).map(|(_, mask)| *mask)
    }

    pub fn is_wire(&self, state: StateId) -> bool {
        self.wire_info.contains_key(&state)
    }

    pub fn torch_state(&self, attached: Face, lit: bool) -> StateId {
        self.torches[&(attached, lit)]
    }

    pub fn torch_info(&self, state: StateId) -> Option<(Face, bool)> {
        self.torch_info.get(&state).copied()
    }

    pub fn repeater_state(&self, front: Face, delay: u8, powered: bool) -> StateId {
        self.repeaters[&(front, delay.min(3), powered)]
    }

    pub fn repeater_info(&self, state: StateId) -> Option<(Face, u8, bool)> {
        self.repeater_info.get(&state).copied()
    }

    pub fn redstone_block(&self) -> StateId {
        self.redstone_block
    }

    pub fn lamp_off(&self) -> StateId {
        self.lamp_off
    }

    pub fn lamp_on(&self) -> StateId {
        self.lamp_on
    }

    fn is_connectable(&self, state: StateId) -> bool {
        self.connectable.contains(&state)
    }

    fn is_lamp(&self, state: StateId) -> bool {
        state == self.lamp_off || state == self.lamp_on
    }
}

fn wire_name(mask: u8, signal: u8) -> String {
    let side = |bit: u8| if mask & bit != 0 { "side" } else { "none" };
    format!(
        "minecraft:redstone_wire[redstone_east={},redstone_north={},redstone_signal={},redstone_south={},redstone_west={}]",
        side(EAST),
        side(NORTH),
        signal.min(15),
        side(SOUTH),
        side(WEST)
    )
}

#[derive(Clone, Debug)]
struct Scan {
    graph: PowerGraph,
    wires: BTreeMap<BlockPos, StateId>,
    lamps: BTreeMap<BlockPos, StateId>,
    repeaters: Vec<RepeaterEntry>,
    torches: Vec<TorchEntry>,
}

#[derive(Clone, Copy, Debug)]
struct RepeaterEntry {
    pos: BlockPos,
    front: Face,
    delay: u8,
    powered: bool,
}

#[derive(Clone, Copy, Debug)]
struct TorchEntry {
    pos: BlockPos,
    attached: Face,
    lit: bool,
}

#[derive(Clone, Debug)]
struct RepeaterRuntime {
    machine: Repeater,
    front: Face,
    delay: u8,
}

#[derive(Clone, Debug)]
struct TorchRuntime {
    machine: RedstoneTorch,
    attached: Face,
}

/// World-level vanilla component synchronizer.
#[derive(Clone, Debug)]
pub struct VanillaWireSystem {
    states: VanillaWireStates,
    repeaters: BTreeMap<BlockPos, RepeaterRuntime>,
    torches: BTreeMap<BlockPos, TorchRuntime>,
    tick: u64,
}

impl VanillaWireSystem {
    pub fn new(states: VanillaWireStates) -> Self {
        Self {
            states,
            repeaters: BTreeMap::new(),
            torches: BTreeMap::new(),
            tick: 0,
        }
    }

    pub fn states(&self) -> &VanillaWireStates {
        &self.states
    }

    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// Pure wire/lamp recomputation from current component states (no
    /// component timing). Useful for static edits and the 8d milestone.
    pub fn sync(&self, world: &mut World) -> Vec<BlockPos> {
        self.apply_static(world)
    }

    /// Advance one game tick: sample torch/repeater inputs on P-ticks, write
    /// outputs on C-ticks, then recompute wires/lamps from the new component
    /// states.
    pub fn step(&mut self, world: &mut World) -> Vec<BlockPos> {
        self.tick += 1;
        let scan = self.scan(world);
        let power = scan.graph.solve();
        let mut changed = Vec::new();
        let mut seen_repeaters = BTreeSet::new();
        let mut seen_torches = BTreeSet::new();

        for entry in &scan.repeaters {
            seen_repeaters.insert(entry.pos);
            let runtime = self
                .repeaters
                .entry(entry.pos)
                .or_insert_with(|| RepeaterRuntime {
                    machine: Repeater::with_output(entry.delay + 1, entry.powered)
                        .expect("delay in range"),
                    front: entry.front,
                    delay: entry.delay,
                });
            if runtime.front != entry.front
                || runtime.delay != entry.delay
                || (runtime.machine.pending_transitions() == 0
                    && (runtime.machine.output() > 0) != entry.powered)
            {
                *runtime = RepeaterRuntime {
                    machine: Repeater::with_output(entry.delay + 1, entry.powered)
                        .expect("delay in range"),
                    front: entry.front,
                    delay: entry.delay,
                };
            }
            let back = offset(entry.pos, entry.front.opposite());
            let input = power.level(back);
            if let Some(output) = runtime.machine.tick(self.tick, input) {
                let desired = self
                    .states
                    .repeater_state(entry.front, entry.delay, output > 0);
                if world.set_block(entry.pos, desired).is_ok() {
                    changed.push(entry.pos);
                }
            }
        }

        for entry in &scan.torches {
            seen_torches.insert(entry.pos);
            let runtime = self
                .torches
                .entry(entry.pos)
                .or_insert_with(|| TorchRuntime {
                    machine: RedstoneTorch::with_lit(entry.lit),
                    attached: entry.attached,
                });
            if runtime.attached != entry.attached
                || (!runtime.machine.has_pending() && runtime.machine.is_lit() != entry.lit)
            {
                *runtime = TorchRuntime {
                    machine: RedstoneTorch::with_lit(entry.lit),
                    attached: entry.attached,
                };
            }
            let support = offset(entry.pos, entry.attached);
            let powered = power.level(support) > 0;
            if let Some(lit) = runtime.machine.tick(self.tick, powered) {
                let desired = self.states.torch_state(entry.attached, lit);
                if world.set_block(entry.pos, desired).is_ok() {
                    changed.push(entry.pos);
                }
            }
        }

        self.repeaters.retain(|pos, _| seen_repeaters.contains(pos));
        self.torches.retain(|pos, _| seen_torches.contains(pos));

        changed.extend(self.apply_static(world));
        changed
    }

    fn apply_static(&self, world: &mut World) -> Vec<BlockPos> {
        let scan = self.scan(world);
        if scan.graph.is_empty() {
            return Vec::new();
        }
        let power = scan.graph.solve();
        let mut changed = Vec::new();
        for (&pos, &state) in &scan.wires {
            let mask = self.connection_mask(world, pos);
            let desired = self.states.wire_state(power.level(pos), mask);
            if desired != state && world.set_block(pos, desired).is_ok() {
                changed.push(pos);
            }
        }
        for (&pos, &state) in &scan.lamps {
            let desired = if power.is_lit(pos) {
                self.states.lamp_on()
            } else {
                self.states.lamp_off()
            };
            if desired != state && world.set_block(pos, desired).is_ok() {
                changed.push(pos);
            }
        }
        changed
    }

    fn scan(&self, world: &World) -> Scan {
        let mut scan = Scan {
            graph: PowerGraph::new(),
            wires: BTreeMap::new(),
            lamps: BTreeMap::new(),
            repeaters: Vec::new(),
            torches: Vec::new(),
        };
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
                            let pos = BlockPos::new(
                                chunk_pos.x * 16 + lx as i32,
                                section_y * 16 + ly as i32,
                                chunk_pos.z * 16 + lz as i32,
                            );
                            if self.states.is_wire(state) {
                                scan.wires.insert(pos, state);
                                scan.graph.insert(pos, RedstoneRole::Wire);
                            } else if let Some((attached, lit)) = self.states.torch_info(state) {
                                scan.torches.push(TorchEntry { pos, attached, lit });
                                if lit {
                                    scan.graph.insert(
                                        pos,
                                        RedstoneRole::Producer {
                                            power: 15,
                                            faces: faces_except(attached),
                                            strong_face: attached.opposite(),
                                        },
                                    );
                                }
                            } else if let Some((front, delay, powered)) =
                                self.states.repeater_info(state)
                            {
                                scan.repeaters.push(RepeaterEntry {
                                    pos,
                                    front,
                                    delay,
                                    powered,
                                });
                                if powered {
                                    scan.graph.insert(
                                        pos,
                                        RedstoneRole::Producer {
                                            power: 15,
                                            faces: FaceMask::from_faces(&[front]),
                                            strong_face: front,
                                        },
                                    );
                                }
                            } else if state == self.states.redstone_block() {
                                scan.graph.insert(
                                    pos,
                                    RedstoneRole::Producer {
                                        power: 15,
                                        faces: FaceMask::ALL,
                                        strong_face: Face::Up,
                                    },
                                );
                            } else if self.states.is_lamp(state) {
                                scan.lamps.insert(pos, state);
                                scan.graph
                                    .insert(pos, RedstoneRole::Consumer { min_power: 1 });
                            } else if state != self.states.air() {
                                // Solid/unknown blocks behave as generic
                                // conductors for strong/weak power.
                                scan.graph.insert(pos, RedstoneRole::Conductor);
                            }
                        }
                    }
                }
            }
        }
        scan
    }

    fn connection_mask(&self, world: &World, pos: BlockPos) -> u8 {
        let mut mask = 0;
        for face in horizontal_faces() {
            let Some(bit) = face_bit(face) else {
                continue;
            };
            let neighbor = offset(pos, face);
            let state = world.get_block(neighbor);
            if self.states.is_connectable(state) {
                mask |= bit;
            }
        }
        mask
    }
}

fn offset(pos: BlockPos, face: Face) -> BlockPos {
    let [dx, dy, dz] = face.offset();
    BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz)
}

fn faces_except(face: Face) -> FaceMask {
    FaceMask::from_faces(
        &Face::ALL
            .into_iter()
            .filter(|f| *f != face)
            .collect::<Vec<_>>(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (StateRegistry, VanillaWireSystem) {
        let mut registry = StateRegistry::new();
        registry.register("minecraft:air").unwrap();
        registry.register("minecraft:stone").unwrap();
        let states = VanillaWireStates::register(&mut registry).unwrap();
        (registry, VanillaWireSystem::new(states))
    }

    fn line_world(states: &VanillaWireStates) -> World {
        let mut world = World::new(states.air());
        world
            .set_block(BlockPos::new(0, 1, 0), states.redstone_block())
            .unwrap();
        for x in 1..=3 {
            world
                .set_block(BlockPos::new(x, 1, 0), states.wire_state(0, 0))
                .unwrap();
        }
        world
            .set_block(BlockPos::new(4, 1, 0), states.lamp_off())
            .unwrap();
        world
    }

    fn wire_state_at(world: &World, sys: &VanillaWireSystem, x: i32) -> (u8, u8) {
        let state = world.get_block(BlockPos::new(x, 1, 0));
        (
            sys.states().wire_signal(state).expect("wire signal"),
            sys.states().wire_connections(state).expect("wire mask"),
        )
    }

    fn pos(x: i32, y: i32, z: i32) -> BlockPos {
        BlockPos::new(x, y, z)
    }

    #[test]
    fn vanilla_wire_line_stores_decayed_signal_and_connections() {
        let (_, sys) = setup();
        let mut world = line_world(sys.states());
        let changed = sys.sync(&mut world);
        assert_eq!(changed.len(), 4);
        assert_eq!(wire_state_at(&world, &sys, 1).0, 15);
        assert_eq!(wire_state_at(&world, &sys, 2).0, 14);
        assert_eq!(wire_state_at(&world, &sys, 3).0, 13);
        assert_eq!(wire_state_at(&world, &sys, 1).1, EAST | WEST);
        assert_eq!(wire_state_at(&world, &sys, 2).1, EAST | WEST);
        assert_eq!(wire_state_at(&world, &sys, 3).1, EAST | WEST);
        assert_eq!(world.get_block(pos(4, 1, 0)), sys.states().lamp_on());
        let mutable = sys.clone();
        assert!(mutable.sync(&mut world).is_empty());
    }

    #[test]
    fn removing_the_source_de_energizes_wire_and_lamp() {
        let (_, sys) = setup();
        let mut world = line_world(sys.states());
        sys.sync(&mut world);
        world.set_block(pos(0, 1, 0), sys.states().air()).unwrap();
        let changed = sys.sync(&mut world);
        assert_eq!(changed.len(), 4);
        for x in 1..=3 {
            assert_eq!(wire_state_at(&world, &sys, x).0, 0);
        }
        assert_eq!(world.get_block(pos(4, 1, 0)), sys.states().lamp_off());
    }

    #[test]
    fn corner_wire_connections_are_directional() {
        let (_, sys) = setup();
        let mut world = World::new(sys.states().air());
        world
            .set_block(pos(0, 1, 0), sys.states().redstone_block())
            .unwrap();
        world
            .set_block(pos(1, 1, 0), sys.states().wire_state(0, 0))
            .unwrap();
        world
            .set_block(pos(1, 1, 1), sys.states().wire_state(0, 0))
            .unwrap();
        world
            .set_block(pos(1, 1, 2), sys.states().lamp_off())
            .unwrap();
        sys.sync(&mut world);
        let (signal, mask) = wire_state_at(&world, &sys, 1);
        assert_eq!(signal, 15);
        assert_eq!(mask, SOUTH | WEST);
        let corner = world.get_block(pos(1, 1, 1));
        assert_eq!(sys.states().wire_signal(corner), Some(14));
        assert_eq!(sys.states().wire_connections(corner), Some(NORTH | SOUTH));
        assert_eq!(world.get_block(pos(1, 1, 2)), sys.states().lamp_on());
    }

    #[test]
    fn isolated_wire_is_zero_with_no_connections() {
        let (_, sys) = setup();
        let mut world = World::new(sys.states().air());
        world
            .set_block(pos(5, 5, 5), sys.states().wire_state(7, 15))
            .unwrap();
        let changed = sys.sync(&mut world);
        assert_eq!(changed, vec![pos(5, 5, 5)]);
        let state = world.get_block(pos(5, 5, 5));
        assert_eq!(sys.states().wire_signal(state), Some(0));
        assert_eq!(sys.states().wire_connections(state), Some(0));
    }

    #[test]
    fn unlighted_torch_and_unpowered_lamp_do_not_emit_power() {
        let (_, sys) = setup();
        let mut world = World::new(sys.states().air());
        world
            .set_block(pos(0, 1, 0), sys.states().torch_state(Face::Down, false))
            .unwrap();
        world
            .set_block(pos(1, 1, 0), sys.states().wire_state(0, 0))
            .unwrap();
        world
            .set_block(pos(2, 1, 0), sys.states().lamp_off())
            .unwrap();
        sys.sync(&mut world);
        assert_eq!(wire_state_at(&world, &sys, 1).0, 0);
        assert_eq!(world.get_block(pos(2, 1, 0)), sys.states().lamp_off());
    }

    #[test]
    fn sync_is_deterministic_for_identical_worlds() {
        let (_, sys) = setup();
        let mut a = line_world(sys.states());
        let mut b = line_world(sys.states());
        assert_eq!(sys.sync(&mut a), sys.sync(&mut b));
        assert_eq!(a.chunk_positions(), b.chunk_positions());
        for x in 1..=3 {
            assert_eq!(a.get_block(pos(x, 1, 0)), b.get_block(pos(x, 1, 0)));
        }
    }

    fn repeater_world(sys: &VanillaWireSystem, delay: u8) -> World {
        let states = sys.states();
        let mut world = World::new(states.air());
        world
            .set_block(pos(0, 1, 0), states.redstone_block())
            .unwrap();
        world
            .set_block(
                pos(1, 1, 0),
                states.repeater_state(Face::East, delay, false),
            )
            .unwrap();
        world
            .set_block(pos(2, 1, 0), states.wire_state(0, 0))
            .unwrap();
        world.set_block(pos(3, 1, 0), states.lamp_off()).unwrap();
        world
    }

    #[test]
    fn repeater_outputs_after_delay_and_drives_wire_and_lamp() {
        let (_, mut sys) = setup();
        let mut world = repeater_world(&sys, 0);
        sys.step(&mut world); // tick 1 P: sample input
        assert_eq!(
            world.get_block(pos(1, 1, 0)),
            sys.states().repeater_state(Face::East, 0, false)
        );
        assert_eq!(wire_state_at(&world, &sys, 2).0, 0);
        sys.step(&mut world); // tick 2 C: output
        assert_eq!(
            world.get_block(pos(1, 1, 0)),
            sys.states().repeater_state(Face::East, 0, true)
        );
        assert_eq!(wire_state_at(&world, &sys, 2).0, 15);
        assert_eq!(world.get_block(pos(3, 1, 0)), sys.states().lamp_on());

        world.set_block(pos(0, 1, 0), sys.states().air()).unwrap();
        sys.step(&mut world); // tick 3 P: sample off
        assert_eq!(wire_state_at(&world, &sys, 2).0, 15);
        sys.step(&mut world); // tick 4 C: output off
        assert_eq!(wire_state_at(&world, &sys, 2).0, 0);
        assert_eq!(world.get_block(pos(3, 1, 0)), sys.states().lamp_off());
    }

    #[test]
    fn repeater_four_tick_delay_waits_eight_game_ticks() {
        let (_, mut sys) = setup();
        let mut world = repeater_world(&sys, 3);
        for tick in 1..=7 {
            sys.step(&mut world);
            assert_eq!(
                wire_state_at(&world, &sys, 2).0,
                0,
                "no output at tick {tick}"
            );
        }
        sys.step(&mut world); // tick 8
        assert_eq!(wire_state_at(&world, &sys, 2).0, 15);
        assert_eq!(world.get_block(pos(3, 1, 0)), sys.states().lamp_on());
    }

    #[test]
    fn repeater_is_one_way_and_does_not_power_its_back() {
        let (_, mut sys) = setup();
        let mut world = World::new(sys.states().air());
        // Source is in front of the repeater; back wire/lamp must stay off.
        world
            .set_block(pos(2, 1, 0), sys.states().redstone_block())
            .unwrap();
        world
            .set_block(
                pos(1, 1, 0),
                sys.states().repeater_state(Face::East, 0, false),
            )
            .unwrap();
        world
            .set_block(pos(0, 1, 0), sys.states().wire_state(0, 0))
            .unwrap();
        world
            .set_block(pos(-1, 1, 0), sys.states().lamp_off())
            .unwrap();
        for _ in 0..4 {
            sys.step(&mut world);
        }
        assert_eq!(wire_state_at_back(&world, &sys, 0), 0);
        assert_eq!(world.get_block(pos(-1, 1, 0)), sys.states().lamp_off());
    }

    fn wire_state_at_back(world: &World, sys: &VanillaWireSystem, x: i32) -> u8 {
        let state = world.get_block(pos(x, 1, 0));
        sys.states().wire_signal(state).expect("wire signal")
    }

    #[test]
    fn torch_turns_off_when_its_support_block_is_powered() {
        let (reg, mut sys) = setup();
        let stone = reg.find("minecraft:stone").unwrap();
        let mut world = World::new(sys.states().air());
        world
            .set_block(pos(0, 1, 0), sys.states().redstone_block())
            .unwrap();
        world.set_block(pos(0, 2, 0), stone).unwrap();
        world
            .set_block(pos(0, 3, 0), sys.states().torch_state(Face::Down, true))
            .unwrap();
        sys.step(&mut world); // P: support powered -> schedule off
        assert_eq!(
            world.get_block(pos(0, 3, 0)),
            sys.states().torch_state(Face::Down, true)
        );
        sys.step(&mut world); // C: off
        assert_eq!(
            world.get_block(pos(0, 3, 0)),
            sys.states().torch_state(Face::Down, false)
        );

        world.set_block(pos(0, 1, 0), sys.states().air()).unwrap();
        sys.step(&mut world); // P: support unpowered -> schedule on
        sys.step(&mut world); // C: on
        assert_eq!(
            world.get_block(pos(0, 3, 0)),
            sys.states().torch_state(Face::Down, true)
        );
    }

    #[test]
    fn wire_weakly_powers_a_component_through_a_solid_block() {
        let (reg, sys) = setup();
        let stone = reg.find("minecraft:stone").unwrap();
        let mut world = World::new(sys.states().air());
        world
            .set_block(pos(0, 1, 0), sys.states().redstone_block())
            .unwrap();
        world
            .set_block(pos(1, 1, 0), sys.states().wire_state(0, 0))
            .unwrap();
        world.set_block(pos(1, 2, 0), stone).unwrap();
        world
            .set_block(pos(2, 2, 0), sys.states().lamp_off())
            .unwrap();
        sys.sync(&mut world);
        assert_eq!(world.get_block(pos(2, 2, 0)), sys.states().lamp_on());
    }

    #[test]
    fn component_stepping_is_deterministic_for_identical_worlds() {
        let (_, mut a) = setup();
        let (_, mut b) = setup();
        let mut wa = repeater_world(&a, 1);
        let mut wb = repeater_world(&b, 1);
        for _ in 0..10 {
            assert_eq!(a.step(&mut wa), b.step(&mut wb));
            assert_eq!(wa.chunk_positions(), wb.chunk_positions());
        }
        for p in [pos(1, 1, 0), pos(2, 1, 0), pos(3, 1, 0)] {
            assert_eq!(wa.get_block(p), wb.get_block(p));
        }
    }
}
