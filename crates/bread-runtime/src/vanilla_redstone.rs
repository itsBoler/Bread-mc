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
use bread_simulation::{
    Face, FaceMask, Observer, ObserverSnapshot, Piston, PistonSnapshot, PowerGraph, RedstoneRole,
    RedstoneTorch, RedstoneTorchSnapshot, Repeater, RepeaterSnapshot,
};
use bread_world::{StateId, StateRegistry, World};

const NORTH: u8 = 1 << 0;
const EAST: u8 = 1 << 1;
const SOUTH: u8 = 1 << 2;
const WEST: u8 = 1 << 3;
const UP_NORTH: u8 = 1 << 4;
const UP_EAST: u8 = 1 << 5;
const UP_SOUTH: u8 = 1 << 6;
const UP_WEST: u8 = 1 << 7;

fn side_bit(face: Face) -> Option<u8> {
    match face {
        Face::North => Some(NORTH),
        Face::East => Some(EAST),
        Face::South => Some(SOUTH),
        Face::West => Some(WEST),
        Face::Up | Face::Down => None,
    }
}

fn up_bit(face: Face) -> Option<u8> {
    match face {
        Face::North => Some(UP_NORTH),
        Face::East => Some(UP_EAST),
        Face::South => Some(UP_SOUTH),
        Face::West => Some(UP_WEST),
        Face::Up | Face::Down => None,
    }
}

fn valid_wire_mask(mask: u8) -> bool {
    (0..4).all(|i| {
        let side = 1 << i;
        let up = 1 << (i + 4);
        !(mask & side != 0 && mask & up != 0)
    })
}

fn horizontal_faces() -> [Face; 4] {
    [Face::North, Face::East, Face::South, Face::West]
}

fn piston_value(face: Face) -> u8 {
    match face {
        Face::Down => 0,
        Face::Up => 1,
        Face::South => 2,
        Face::North => 3,
        Face::East => 4,
        Face::West => 5,
    }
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
    comparators: BTreeMap<(Face, bool, bool), StateId>,
    comparator_info: BTreeMap<StateId, (Face, bool, bool)>,
    observers: BTreeMap<(Face, bool), StateId>,
    observer_info: BTreeMap<StateId, (Face, bool)>,
    pistons: BTreeMap<(Face, bool), StateId>,
    piston_info: BTreeMap<StateId, (Face, bool)>,
    heads: BTreeMap<(Face, bool), StateId>,
    head_info: BTreeMap<StateId, (Face, bool)>,
    immovable: BTreeSet<StateId>,
    sticky_move: BTreeSet<StateId>,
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
            for mask in 0..=u8::MAX {
                if !valid_wire_mask(mask) {
                    continue;
                }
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

        let mut comparators = BTreeMap::new();
        let mut comparator_info = BTreeMap::new();
        for front in [Face::North, Face::South, Face::East, Face::West] {
            for lit in [false, true] {
                for subtract in [false, true] {
                    let block = if lit {
                        "minecraft:powered_comparator"
                    } else {
                        "minecraft:unpowered_comparator"
                    };
                    let id = registry.register(format!(
                        "{block}[minecraft:cardinal_direction={},output_lit_bit={lit},output_subtract_bit={subtract}]",
                        cardinal_name(front)
                    ))?;
                    comparators.insert((front, subtract, lit), id);
                    comparator_info.insert(id, (front, subtract, lit));
                }
            }
        }

        let mut observers = BTreeMap::new();
        let mut observer_info = BTreeMap::new();
        for front in Face::ALL {
            for powered in [false, true] {
                let id = registry.register(format!(
                    "minecraft:observer[minecraft:facing_direction={},powered_bit={powered}]",
                    cardinal_name(front)
                ))?;
                observers.insert((front, powered), id);
                observer_info.insert(id, (front, powered));
            }
        }

        let mut pistons = BTreeMap::new();
        let mut piston_info = BTreeMap::new();
        let mut heads = BTreeMap::new();
        let mut head_info = BTreeMap::new();
        for front in Face::ALL {
            for sticky in [false, true] {
                let base = if sticky {
                    "minecraft:sticky_piston"
                } else {
                    "minecraft:piston"
                };
                let id = registry
                    .register(format!("{base}[facing_direction={}]", piston_value(front)))?;
                pistons.insert((front, sticky), id);
                piston_info.insert(id, (front, sticky));
                let head = if sticky {
                    "minecraft:sticky_piston_arm_collision"
                } else {
                    "minecraft:piston_arm_collision"
                };
                let id = registry
                    .register(format!("{head}[facing_direction={}]", piston_value(front)))?;
                heads.insert((front, sticky), id);
                head_info.insert(id, (front, sticky));
            }
        }
        let mut immovable = BTreeSet::new();
        immovable.insert(registry.register("minecraft:obsidian")?);
        immovable.insert(registry.register("minecraft:bedrock")?);
        let mut sticky_move = BTreeSet::new();
        sticky_move.insert(registry.register("minecraft:slime_block")?);
        sticky_move.insert(registry.register("minecraft:honey_block")?);

        let redstone_block = registry.register("minecraft:redstone_block")?;
        let lamp_off = registry.register("minecraft:redstone_lamp")?;
        let lamp_on = registry.register("minecraft:lit_redstone_lamp")?;

        let mut connectable: BTreeSet<StateId> = BTreeSet::new();
        connectable.extend(wire.values().copied());
        connectable.extend(torches.values().copied());
        connectable.extend(repeaters.values().copied());
        connectable.extend(comparators.values().copied());
        connectable.extend(observers.values().copied());
        connectable.extend(pistons.values().copied());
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
            comparators,
            comparator_info,
            observers,
            observer_info,
            pistons,
            piston_info,
            heads,
            head_info,
            immovable,
            sticky_move,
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
        self.wire[&(signal.min(15), if valid_wire_mask(mask) { mask } else { 0 })]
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

    pub fn comparator_state(&self, front: Face, subtract: bool, lit: bool) -> StateId {
        self.comparators[&(front, subtract, lit)]
    }

    pub fn comparator_info(&self, state: StateId) -> Option<(Face, bool, bool)> {
        self.comparator_info.get(&state).copied()
    }

    pub fn observer_state(&self, front: Face, powered: bool) -> StateId {
        self.observers[&(front, powered)]
    }

    pub fn observer_info(&self, state: StateId) -> Option<(Face, bool)> {
        self.observer_info.get(&state).copied()
    }

    pub fn piston_state(&self, front: Face, sticky: bool) -> StateId {
        self.pistons[&(front, sticky)]
    }

    pub fn piston_info(&self, state: StateId) -> Option<(Face, bool)> {
        self.piston_info.get(&state).copied()
    }

    pub fn head_state(&self, front: Face, sticky: bool) -> StateId {
        self.heads[&(front, sticky)]
    }

    pub fn head_info(&self, state: StateId) -> Option<(Face, bool)> {
        self.head_info.get(&state).copied()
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

fn wire_connection(mask: u8, side: u8, up: u8) -> &'static str {
    if mask & up != 0 {
        "up"
    } else if mask & side != 0 {
        "side"
    } else {
        "none"
    }
}

fn wire_name(mask: u8, signal: u8) -> String {
    format!(
        "minecraft:redstone_wire[redstone_east={},redstone_north={},redstone_signal={},redstone_south={},redstone_west={}]",
        wire_connection(mask, EAST, UP_EAST),
        wire_connection(mask, NORTH, UP_NORTH),
        signal.min(15),
        wire_connection(mask, SOUTH, UP_SOUTH),
        wire_connection(mask, WEST, UP_WEST)
    )
}

#[derive(Clone, Debug)]
struct Scan {
    graph: PowerGraph,
    wires: BTreeMap<BlockPos, StateId>,
    lamps: BTreeMap<BlockPos, StateId>,
    repeaters: Vec<RepeaterEntry>,
    torches: Vec<TorchEntry>,
    comparators: Vec<ComparatorEntry>,
    observers: Vec<ObserverEntry>,
    pistons: Vec<PistonEntry>,
}

#[derive(Clone, Copy, Debug)]
struct RepeaterEntry {
    pos: BlockPos,
    front: Face,
    delay: u8,
    powered: bool,
    locked: bool,
}

#[derive(Clone, Copy, Debug)]
struct TorchEntry {
    pos: BlockPos,
    attached: Face,
    lit: bool,
}

#[derive(Clone, Copy, Debug)]
struct ComparatorEntry {
    pos: BlockPos,
    front: Face,
    subtract: bool,
    lit: bool,
}

#[derive(Clone, Copy, Debug)]
struct ObserverEntry {
    pos: BlockPos,
    front: Face,
    powered: bool,
}

#[derive(Clone, Copy, Debug)]
struct PistonEntry {
    pos: BlockPos,
    front: Face,
    sticky: bool,
    extended: bool,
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
    comparators: BTreeMap<BlockPos, u8>,
    observers: BTreeMap<BlockPos, ObserverRuntime>,
    pistons: BTreeMap<BlockPos, PistonRuntime>,
    tick: u64,
    /// Cached result of the last full-world scan, reused when nothing has
    /// changed (World::revision unchanged). Avoids re-scanning every cell of
    /// every loaded chunk on every tick when the circuit is idle.
    cached_scan: Option<Scan>,
    last_revision: Option<u64>,
}

#[derive(Clone, Debug)]
struct ObserverRuntime {
    machine: Observer,
    front: Face,
}

#[derive(Clone, Debug)]
struct PistonRuntime {
    machine: Piston,
    front: Face,
    sticky: bool,
}

impl VanillaWireSystem {
    pub fn new(states: VanillaWireStates) -> Self {
        Self {
            states,
            repeaters: BTreeMap::new(),
            torches: BTreeMap::new(),
            comparators: BTreeMap::new(),
            observers: BTreeMap::new(),
            pistons: BTreeMap::new(),
            tick: 0,
            cached_scan: None,
            last_revision: None,
        }
    }

    pub fn states(&self) -> &VanillaWireStates {
        &self.states
    }

    /// Returns the comparator output strength (0..15) at the given position,
    /// or None if no comparator exists there.
    pub fn comparator_output_at(&self, pos: BlockPos) -> Option<u8> {
        self.comparators.get(&pos).copied()
    }

    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// Pure wire/lamp recomputation from current component states (no
    /// component timing). Useful for static edits and the 8d milestone.
    pub fn sync(&mut self, world: &mut World) -> Vec<BlockPos> {
        self.apply_static(world)
    }

    /// Advance one game tick: sample torch/repeater inputs on P-ticks, write
    /// outputs on C-ticks, then recompute wires/lamps from the new component
    /// states.
    pub fn step(&mut self, world: &mut World) -> Vec<BlockPos> {
        self.tick += 1;
        let scan = self.scan_if_dirty(world);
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
            if let Some(output) = runtime
                .machine
                .tick_with_lock(self.tick, input, entry.locked)
            {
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

        // Comparators are combinational analog components; iterate to a fixed
        // point so chains settle deterministically within this tick. Each
        // comparator may change at most once per step to prevent uncontrolled
        // oscillation in feedback circuits (comparator clocks). Chains still
        // propagate within the step because each iteration re-scans the world
        // after any block change (World::revision increments on set_block).
        // The iteration bound is scan.comparators.len() + 1: a chain of N
        // comparators needs at most N iterations to propagate, plus one
        // iteration to confirm convergence (no changes). This is tied to the
        // actual comparator count, not an arbitrary constant.
        // Do an initial scan to determine the comparator count for the bound.
        let initial_scan = self.scan_if_dirty(world);
        let max_iterations = initial_scan.comparators.len().saturating_add(1);
        let mut seen_comparators = BTreeSet::new();
        let mut changed_comparators = BTreeSet::new();
        for _ in 0..max_iterations {
            let scan = self.scan_if_dirty(world);
            let power = scan.graph.solve();
            let mut any = false;
            for entry in &scan.comparators {
                seen_comparators.insert(entry.pos);
                if changed_comparators.contains(&entry.pos) {
                    continue;
                }
                let back = power.level(offset(entry.pos, entry.front.opposite()));
                let sides = side_faces(entry.front)
                    .into_iter()
                    .map(|face| power.level(offset(entry.pos, face)))
                    .max()
                    .unwrap_or(0);
                let output = if entry.subtract {
                    back.saturating_sub(sides)
                } else if sides > back {
                    0
                } else {
                    back
                };
                let lit = output > 0;
                let current = self.comparators.get(&entry.pos).copied().unwrap_or(0);
                let desired = self
                    .states
                    .comparator_state(entry.front, entry.subtract, lit);
                if current != output || (entry.lit != lit) {
                    self.comparators.insert(entry.pos, output);
                    if world.set_block(entry.pos, desired).is_ok() {
                        changed.push(entry.pos);
                        changed_comparators.insert(entry.pos);
                    }
                    any = true;
                }
            }
            if !any {
                break;
            }
        }
        self.comparators
            .retain(|pos, _| seen_comparators.contains(pos));

        changed.extend(self.apply_static(world));

        // Observers detect post-update front states and emit their pulse from
        // the back; a pulse change is propagated through wires/lamps in the
        // same game tick.
        let scan = self.scan_if_dirty(world);
        let mut seen_observers = BTreeSet::new();
        let mut observer_changed = false;
        for entry in &scan.observers {
            seen_observers.insert(entry.pos);
            let front_state = world.get_block(offset(entry.pos, entry.front)).0;
            let runtime = self
                .observers
                .entry(entry.pos)
                .or_insert_with(|| ObserverRuntime {
                    machine: Observer::with_state(front_state, entry.powered, self.tick),
                    front: entry.front,
                });
            if runtime.front != entry.front
                || (!runtime.machine.has_pulse() && runtime.machine.is_powered() != entry.powered)
            {
                *runtime = ObserverRuntime {
                    machine: Observer::with_state(front_state, entry.powered, self.tick),
                    front: entry.front,
                };
            }
            if let Some(powered) = runtime.machine.tick(self.tick, front_state) {
                let desired = self.states.observer_state(entry.front, powered);
                if world.set_block(entry.pos, desired).is_ok() {
                    changed.push(entry.pos);
                    observer_changed = true;
                }
            }
        }
        self.observers.retain(|pos, _| seen_observers.contains(pos));
        if observer_changed {
            changed.extend(self.apply_static(world));
        }

        let scan = self.scan_if_dirty(world);
        let power = scan.graph.solve();
        let mut seen_pistons = BTreeSet::new();
        let mut piston_changed = false;
        for entry in &scan.pistons {
            seen_pistons.insert(entry.pos);
            let can_extend = self.can_extend(world, entry.pos, entry.front);
            let runtime = self
                .pistons
                .entry(entry.pos)
                .or_insert_with(|| PistonRuntime {
                    machine: Piston::with_extended(entry.extended),
                    front: entry.front,
                    sticky: entry.sticky,
                });
            if runtime.front != entry.front
                || runtime.sticky != entry.sticky
                || (!runtime.machine.pending() && runtime.machine.is_extended() != entry.extended)
            {
                *runtime = PistonRuntime {
                    machine: Piston::with_extended(entry.extended),
                    front: entry.front,
                    sticky: entry.sticky,
                };
            }
            let mut powered = false;
            for face in Face::ALL {
                if face != entry.front {
                    powered |= power.level(offset(entry.pos, face)) > 0;
                }
            }
            let input = powered && (entry.extended || can_extend);
            if let Some(extended) = runtime.machine.tick(self.tick, input) {
                if extended {
                    changed.extend(self.extend_piston(world, entry));
                } else {
                    changed.extend(self.retract_piston(world, entry));
                }
                piston_changed = true;
            }
        }
        self.pistons.retain(|pos, _| seen_pistons.contains(pos));
        if piston_changed {
            changed.extend(self.apply_static(world));
        }
        changed
    }

    /// Serialize every in-flight redstone timer/pulse. Deterministic map order
    /// (block position) makes repeated encodes byte-identical.
    pub fn encode_runtime(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(REDSTONE_MAGIC);
        put_u16(&mut out, REDSTONE_VERSION);
        put_u64(&mut out, self.tick);

        put_u32(&mut out, self.repeaters.len() as u32);
        for (pos, runtime) in &self.repeaters {
            put_pos(&mut out, *pos);
            out.push(face_code(runtime.front));
            out.push(runtime.delay);
            let snap = runtime.machine.snapshot();
            put_u64(&mut out, snap.delay_game_ticks);
            out.push(snap.output);
            out.push(snap.last_sampled);
            put_u32(&mut out, snap.queue.len() as u32);
            for (due, output) in snap.queue {
                put_u64(&mut out, due);
                out.push(output);
            }
        }

        put_u32(&mut out, self.torches.len() as u32);
        for (pos, runtime) in &self.torches {
            put_pos(&mut out, *pos);
            out.push(face_code(runtime.attached));
            let snap = runtime.machine.snapshot();
            out.push(u8::from(snap.lit));
            out.push(u8::from(snap.last_support));
            put_opt_bool_tick(&mut out, snap.pending);
            put_u32(&mut out, snap.off_events.len() as u32);
            for tick in snap.off_events {
                put_u64(&mut out, tick);
            }
            out.push(u8::from(snap.burned_out));
        }

        put_u32(&mut out, self.comparators.len() as u32);
        for (pos, output) in &self.comparators {
            put_pos(&mut out, *pos);
            out.push(*output);
        }

        put_u32(&mut out, self.observers.len() as u32);
        for (pos, runtime) in &self.observers {
            put_pos(&mut out, *pos);
            out.push(face_code(runtime.front));
            let snap = runtime.machine.snapshot();
            put_u16(&mut out, snap.last_seen);
            out.push(u8::from(snap.powered));
            put_opt_tick(&mut out, snap.pulse_until);
        }

        put_u32(&mut out, self.pistons.len() as u32);
        for (pos, runtime) in &self.pistons {
            put_pos(&mut out, *pos);
            out.push(face_code(runtime.front));
            out.push(u8::from(runtime.sticky));
            let snap = runtime.machine.snapshot();
            out.push(u8::from(snap.extended));
            put_opt_bool_tick(&mut out, snap.pending);
        }
        out
    }

    /// Restore runtime timers/pulses from [`encode_runtime`] bytes.
    pub fn restore_runtime(&mut self, bytes: &[u8]) -> Result<(), String> {
        let mut r = Reader { bytes, at: 0 };
        if r.bytes(REDSTONE_MAGIC.len())? != REDSTONE_MAGIC.as_slice() {
            return Err("bad redstone runtime magic".into());
        }
        if r.u16()? != REDSTONE_VERSION {
            return Err("unsupported redstone runtime version".into());
        }
        let tick = r.u64()?;

        let mut repeaters = BTreeMap::new();
        for _ in 0..r.u32()? {
            let pos = r.pos()?;
            if repeaters.contains_key(&pos) {
                return Err("duplicate repeater position".into());
            }
            let front = face_from(r.u8()?).ok_or("bad repeater facing")?;
            let delay = r.u8()?;
            if delay > 3 {
                return Err("bad repeater delay".into());
            }
            let delay_game_ticks = r.u64()?;
            let output = r.u8()?;
            let last_sampled = r.u8()?;
            let queue_count = r.u32()?;
            let mut queue = Vec::new();
            for _ in 0..queue_count {
                queue.push((r.u64()?, r.u8()?));
            }
            let machine = Repeater::from_snapshot(RepeaterSnapshot {
                delay_game_ticks,
                output,
                last_sampled,
                queue,
            })
            .ok_or("invalid repeater snapshot")?;
            if machine.delay_redstone_ticks() != delay + 1 {
                return Err("repeater delay mismatch".into());
            }
            repeaters.insert(
                pos,
                RepeaterRuntime {
                    machine,
                    front,
                    delay,
                },
            );
        }

        let mut torches = BTreeMap::new();
        for _ in 0..r.u32()? {
            let pos = r.pos()?;
            if torches.contains_key(&pos) {
                return Err("duplicate torch position".into());
            }
            let attached = face_from(r.u8()?).ok_or("bad torch attachment")?;
            let lit = r.u8()? != 0;
            let last_support = r.u8()? != 0;
            let pending = r.opt_bool_tick()?;
            let event_count = r.u32()?;
            let mut off_events = Vec::new();
            for _ in 0..event_count {
                off_events.push(r.u64()?);
            }
            let burned_out = r.u8()? != 0;
            torches.insert(
                pos,
                TorchRuntime {
                    machine: RedstoneTorch::from_snapshot(RedstoneTorchSnapshot {
                        lit,
                        last_support,
                        pending,
                        off_events,
                        burned_out,
                    }),
                    attached,
                },
            );
        }

        let mut comparators = BTreeMap::new();
        for _ in 0..r.u32()? {
            let pos = r.pos()?;
            if comparators.insert(pos, r.u8()?).is_some() {
                return Err("duplicate comparator position".into());
            }
        }

        let mut observers = BTreeMap::new();
        for _ in 0..r.u32()? {
            let pos = r.pos()?;
            if observers.contains_key(&pos) {
                return Err("duplicate observer position".into());
            }
            let front = face_from(r.u8()?).ok_or("bad observer facing")?;
            let last_seen = r.u16()?;
            let powered = r.u8()? != 0;
            let pulse_until = r.opt_tick()?;
            observers.insert(
                pos,
                ObserverRuntime {
                    machine: Observer::from_snapshot(ObserverSnapshot {
                        last_seen,
                        powered,
                        pulse_until,
                    }),
                    front,
                },
            );
        }

        let mut pistons = BTreeMap::new();
        for _ in 0..r.u32()? {
            let pos = r.pos()?;
            if pistons.contains_key(&pos) {
                return Err("duplicate piston position".into());
            }
            let front = face_from(r.u8()?).ok_or("bad piston facing")?;
            let sticky = r.u8()? != 0;
            let extended = r.u8()? != 0;
            let pending = r.opt_bool_tick()?;
            pistons.insert(
                pos,
                PistonRuntime {
                    machine: Piston::from_snapshot(PistonSnapshot { extended, pending }),
                    front,
                    sticky,
                },
            );
        }
        if r.at != bytes.len() {
            return Err("trailing redstone runtime bytes".into());
        }

        self.tick = tick;
        self.repeaters = repeaters;
        self.torches = torches;
        self.comparators = comparators;
        self.observers = observers;
        self.pistons = pistons;
        Ok(())
    }

    fn can_extend(&self, world: &World, pos: BlockPos, front: Face) -> bool {
        self.plan_push(world, pos, front).is_some()
    }

    fn is_movable(&self, state: StateId) -> bool {
        state != self.states.air()
            && self.states.head_info(state).is_none()
            && self.states.piston_info(state).is_none()
            && !self.states.immovable.contains(&state)
    }

    fn is_sticky_move(&self, state: StateId) -> bool {
        self.states.sticky_move.contains(&state)
    }

    /// Plan a sticky retraction. The block directly behind the head is pulled
    /// toward the piston; if it is slime/honey, movable neighbours join the
    /// structure recursively (12-block limit). The head cell is treated as
    /// vacated, so the target block may move into it.
    fn plan_retract(
        &self,
        world: &World,
        pos: BlockPos,
        front: Face,
    ) -> Option<BTreeMap<BlockPos, StateId>> {
        let head = offset(pos, front);
        let pull = front.opposite();
        let first_pos = offset(head, front);
        let first = world.get_block(first_pos);
        if first == self.states.air() || !self.is_movable(first) {
            return None;
        }
        let mut moving = BTreeMap::new();
        moving.insert(first_pos, first);
        let mut queue = Vec::new();
        if self.is_sticky_move(first) {
            queue.push(first_pos);
        }
        let mut index = 0;
        while index < queue.len() {
            let sticky = queue[index];
            index += 1;
            for face in Face::ALL {
                let neighbor = offset(sticky, face);
                if neighbor == pos || neighbor == head || moving.contains_key(&neighbor) {
                    continue;
                }
                let state = world.get_block(neighbor);
                if state == self.states.air() || !self.is_movable(state) {
                    continue;
                }
                if moving.len() >= 12 {
                    return None;
                }
                moving.insert(neighbor, state);
                if self.is_sticky_move(state) {
                    queue.push(neighbor);
                }
            }
        }
        for source in moving.keys() {
            let dest = offset(*source, pull);
            if dest == head || moving.contains_key(&dest) {
                continue;
            }
            if world.get_block(dest) != self.states.air() {
                return None;
            }
        }
        Some(moving)
    }

    /// Plan the complete push set. Direct front blocks move unconditionally;
    /// adjacent blocks of slime/honey blocks are pulled along recursively,
    /// bounded by 12. Returns `None` when blocked or over the limit.
    fn plan_push(
        &self,
        world: &World,
        pos: BlockPos,
        front: Face,
    ) -> Option<BTreeMap<BlockPos, StateId>> {
        let mut moving = BTreeMap::new();
        let mut at = offset(pos, front);
        for _ in 0..12 {
            let state = world.get_block(at);
            if state == self.states.air() {
                break;
            }
            if !self.is_movable(state) {
                return None;
            }
            moving.insert(at, state);
            at = offset(at, front);
        }
        if moving.len() == 12 && world.get_block(at) != self.states.air() {
            return None;
        }

        let mut queue: Vec<BlockPos> = moving
            .iter()
            .filter(|(_, state)| self.is_sticky_move(**state))
            .map(|(pos, _)| *pos)
            .collect();
        let mut index = 0;
        while index < queue.len() {
            let sticky = queue[index];
            index += 1;
            for face in Face::ALL {
                let neighbor = offset(sticky, face);
                if neighbor == pos || moving.contains_key(&neighbor) {
                    continue;
                }
                let state = world.get_block(neighbor);
                if state == self.states.air() || !self.is_movable(state) {
                    continue;
                }
                if moving.len() >= 12 {
                    return None;
                }
                moving.insert(neighbor, state);
                if self.is_sticky_move(state) {
                    queue.push(neighbor);
                }
            }
        }

        for source in moving.keys() {
            let dest = offset(*source, front);
            if moving.contains_key(&dest) {
                continue;
            }
            if world.get_block(dest) != self.states.air() {
                return None;
            }
        }
        Some(moving)
    }

    fn extend_piston(&self, world: &mut World, entry: &PistonEntry) -> Vec<BlockPos> {
        let front = offset(entry.pos, entry.front);
        let Some(plan) = self.plan_push(world, entry.pos, entry.front) else {
            return Vec::new();
        };
        let mut changed = BTreeSet::new();
        for source in plan.keys() {
            if world.set_block(*source, self.states.air()).is_ok() {
                changed.insert(*source);
            }
        }
        for (source, state) in &plan {
            let dest = offset(*source, entry.front);
            if world.set_block(dest, *state).is_ok() {
                changed.insert(dest);
            }
        }
        let head = self.states.head_state(entry.front, entry.sticky);
        if world.set_block(front, head).is_ok() {
            changed.insert(front);
        }
        changed.into_iter().collect()
    }

    fn retract_piston(&self, world: &mut World, entry: &PistonEntry) -> Vec<BlockPos> {
        let front = offset(entry.pos, entry.front);
        let head_present = self.states.head_info(world.get_block(front)).is_some();
        if !head_present {
            return Vec::new();
        }
        let plan = if entry.sticky {
            self.plan_retract(world, entry.pos, entry.front)
        } else {
            None
        };
        let mut changed = BTreeSet::new();
        if world.set_block(front, self.states.air()).is_ok() {
            changed.insert(front);
        }
        if let Some(plan) = plan {
            for source in plan.keys() {
                if world.set_block(*source, self.states.air()).is_ok() {
                    changed.insert(*source);
                }
            }
            for (source, state) in &plan {
                let dest = offset(*source, entry.front.opposite());
                if world.set_block(dest, *state).is_ok() {
                    changed.insert(dest);
                }
            }
        }
        changed.into_iter().collect()
    }

    fn apply_static(&mut self, world: &mut World) -> Vec<BlockPos> {
        let scan = self.scan_if_dirty(world);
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

    /// Scan the world, reusing the cached result when nothing has changed
    /// since the last scan (`World::revision` unchanged). Returns a clone of
    /// the cached scan. This avoids re-scanning every cell of every loaded
    /// chunk on every tick when the redstone circuit is idle.
    fn scan_if_dirty(&mut self, world: &World) -> Scan {
        if self.last_revision != Some(world.revision()) {
            self.cached_scan = Some(self.scan(world));
            self.last_revision = Some(world.revision());
        }
        self.cached_scan
            .as_ref()
            .expect("scan just populated")
            .clone()
    }

    fn scan(&self, world: &World) -> Scan {
        let mut scan = Scan {
            graph: PowerGraph::new(),
            wires: BTreeMap::new(),
            lamps: BTreeMap::new(),
            repeaters: Vec::new(),
            torches: Vec::new(),
            comparators: Vec::new(),
            observers: Vec::new(),
            pistons: Vec::new(),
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
                                    locked: false,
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
                            } else if let Some((front, subtract, lit)) =
                                self.states.comparator_info(state)
                            {
                                scan.comparators.push(ComparatorEntry {
                                    pos,
                                    front,
                                    subtract,
                                    lit,
                                });
                                let output = self.comparators.get(&pos).copied().unwrap_or(0);
                                scan.graph.insert(
                                    pos,
                                    RedstoneRole::Producer {
                                        power: output,
                                        faces: FaceMask::from_faces(&[front]),
                                        strong_face: front,
                                    },
                                );
                            } else if let Some((front, powered)) = self.states.observer_info(state)
                            {
                                scan.observers.push(ObserverEntry {
                                    pos,
                                    front,
                                    powered,
                                });
                                if powered {
                                    let back = front.opposite();
                                    scan.graph.insert(
                                        pos,
                                        RedstoneRole::Producer {
                                            power: 15,
                                            faces: FaceMask::from_faces(&[back]),
                                            strong_face: back,
                                        },
                                    );
                                }
                            } else if let Some((front, sticky)) = self.states.piston_info(state) {
                                let extended = self
                                    .states
                                    .head_info(world.get_block(offset(pos, front)))
                                    .is_some();
                                scan.pistons.push(PistonEntry {
                                    pos,
                                    front,
                                    sticky,
                                    extended,
                                });
                            } else if self.states.head_info(state).is_some() {
                                // Piston heads are immovable and non-conductive.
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
        for entry in &mut scan.repeaters {
            entry.locked = self.is_repeater_locked(world, entry.pos, entry.front);
        }
        // Explicit step-up/down links: a wire climbs a solid neighbour when a
        // wire sits above it, or steps down over air to a wire below.
        for &pos in scan.wires.keys() {
            for face in horizontal_faces() {
                let neighbor = offset(pos, face);
                let state = world.get_block(neighbor);
                if state == self.states.air() {
                    let below = offset(neighbor, Face::Down);
                    if self.states.is_wire(world.get_block(below)) {
                        scan.graph.link_wires(pos, below);
                    }
                } else if !self.states.is_connectable(state)
                    && self.states.head_info(state).is_none()
                {
                    let above = offset(neighbor, Face::Up);
                    if self.states.is_wire(world.get_block(above)) {
                        scan.graph.link_wires(pos, above);
                    }
                }
            }
        }
        scan
    }

    /// A repeater is locked when a powered repeater points into either of its
    /// sides. Comparator locking is added with the comparator milestone.
    fn is_repeater_locked(&self, world: &World, pos: BlockPos, front: Face) -> bool {
        let sides = match front {
            Face::North | Face::South => [Face::East, Face::West],
            Face::East | Face::West => [Face::North, Face::South],
            Face::Up | Face::Down => return false,
        };
        for side in sides {
            let neighbor = offset(pos, side);
            let state = world.get_block(neighbor);
            if let Some((nfront, _, true)) = self.states.repeater_info(state) {
                if offset(neighbor, nfront) == pos {
                    return true;
                }
            }
            if let Some((nfront, _, true)) = self.states.comparator_info(state) {
                if offset(neighbor, nfront) == pos {
                    return true;
                }
            }
        }
        false
    }

    fn connection_mask(&self, world: &World, pos: BlockPos) -> u8 {
        let mut mask = 0;
        for face in horizontal_faces() {
            let Some(side) = side_bit(face) else {
                continue;
            };
            let Some(up) = up_bit(face) else {
                continue;
            };
            let neighbor = offset(pos, face);
            let state = world.get_block(neighbor);
            if self.states.is_connectable(state) {
                mask |= side;
            } else if state == self.states.air() {
                // Down-step over air.
                if self
                    .states
                    .is_wire(world.get_block(offset(neighbor, Face::Down)))
                {
                    mask |= side;
                }
            } else if self.states.head_info(state).is_none() {
                // Step-up over a solid neighbour.
                if self
                    .states
                    .is_wire(world.get_block(offset(neighbor, Face::Up)))
                {
                    mask |= up;
                }
            }
        }
        mask
    }
}

fn offset(pos: BlockPos, face: Face) -> BlockPos {
    let [dx, dy, dz] = face.offset();
    BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz)
}

/// Comparator transfer function. `back`/`side` are 0..15.
/// Compare mode outputs the back level unless the side is stronger; subtract
/// mode outputs `back - side` clamped at zero. Evidence: Microsoft Learn guide
/// (guide-level), with exact phase/edge behavior still INFERRED.
pub fn comparator_output(back: u8, side: u8, subtract: bool) -> u8 {
    let back = back.min(15);
    let side = side.min(15);
    if subtract {
        back.saturating_sub(side)
    } else if side > back {
        0
    } else {
        back
    }
}

fn side_faces(front: Face) -> [Face; 2] {
    match front {
        Face::North | Face::South => [Face::East, Face::West],
        Face::East | Face::West => [Face::North, Face::South],
        Face::Up | Face::Down => [Face::North, Face::South],
    }
}

fn faces_except(face: Face) -> FaceMask {
    FaceMask::from_faces(
        &Face::ALL
            .into_iter()
            .filter(|f| *f != face)
            .collect::<Vec<_>>(),
    )
}

const REDSTONE_MAGIC: &[u8; 8] = b"BREADR01";
const REDSTONE_VERSION: u16 = 1;

fn face_code(face: Face) -> u8 {
    match face {
        Face::Down => 0,
        Face::Up => 1,
        Face::North => 2,
        Face::South => 3,
        Face::West => 4,
        Face::East => 5,
    }
}

fn face_from(code: u8) -> Option<Face> {
    match code {
        0 => Some(Face::Down),
        1 => Some(Face::Up),
        2 => Some(Face::North),
        3 => Some(Face::South),
        4 => Some(Face::West),
        5 => Some(Face::East),
        _ => None,
    }
}

fn put_pos(out: &mut Vec<u8>, pos: BlockPos) {
    put_i32(out, pos.x);
    put_i32(out, pos.y);
    put_i32(out, pos.z);
}

fn put_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn put_u64(out: &mut Vec<u8>, v: u64) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn put_i32(out: &mut Vec<u8>, v: i32) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn put_opt_bool_tick(out: &mut Vec<u8>, value: Option<(u64, bool)>) {
    match value {
        Some((tick, flag)) => {
            out.push(1);
            put_u64(out, tick);
            out.push(u8::from(flag));
        }
        None => out.push(0),
    }
}

fn put_opt_tick(out: &mut Vec<u8>, value: Option<u64>) {
    match value {
        Some(tick) => {
            out.push(1);
            put_u64(out, tick);
        }
        None => out.push(0),
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}
impl Reader<'_> {
    fn bytes(&mut self, n: usize) -> Result<&[u8], String> {
        let end = self
            .at
            .checked_add(n)
            .filter(|e| *e <= self.bytes.len())
            .ok_or_else(|| "truncated redstone runtime".to_owned())?;
        let out = &self.bytes[self.at..end];
        self.at = end;
        Ok(out)
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.bytes(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_le_bytes(self.bytes(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.bytes(4)?.try_into().unwrap()))
    }
    fn u64(&mut self) -> Result<u64, String> {
        Ok(u64::from_le_bytes(self.bytes(8)?.try_into().unwrap()))
    }
    fn i32(&mut self) -> Result<i32, String> {
        Ok(i32::from_le_bytes(self.bytes(4)?.try_into().unwrap()))
    }
    fn pos(&mut self) -> Result<BlockPos, String> {
        Ok(BlockPos::new(self.i32()?, self.i32()?, self.i32()?))
    }
    fn opt_bool_tick(&mut self) -> Result<Option<(u64, bool)>, String> {
        match self.u8()? {
            0 => Ok(None),
            1 => Ok(Some((self.u64()?, self.u8()? != 0))),
            _ => Err("bad optional flag".into()),
        }
    }
    fn opt_tick(&mut self) -> Result<Option<u64>, String> {
        match self.u8()? {
            0 => Ok(None),
            1 => Ok(Some(self.u64()?)),
            _ => Err("bad optional tick flag".into()),
        }
    }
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
        let (_, mut sys) = setup();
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
        let mut mutable = sys.clone();
        assert!(mutable.sync(&mut world).is_empty());
    }

    #[test]
    fn removing_the_source_de_energizes_wire_and_lamp() {
        let (_, mut sys) = setup();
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
        let (_, mut sys) = setup();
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
    fn wire_steps_up_a_solid_block_and_powers_the_upper_line() {
        let (reg, mut sys) = setup();
        let stone = reg.find("minecraft:stone").unwrap();
        let mut world = World::new(sys.states().air());
        world
            .set_block(pos(0, 1, 0), sys.states().redstone_block())
            .unwrap();
        world
            .set_block(pos(0, 1, 1), sys.states().wire_state(0, 0))
            .unwrap();
        world.set_block(pos(1, 1, 1), stone).unwrap();
        world
            .set_block(pos(1, 2, 1), sys.states().wire_state(0, 0))
            .unwrap();
        world
            .set_block(pos(2, 2, 1), sys.states().wire_state(0, 0))
            .unwrap();
        world
            .set_block(pos(3, 2, 1), sys.states().lamp_off())
            .unwrap();
        sys.sync(&mut world);
        let lower = world.get_block(pos(0, 1, 1));
        assert_eq!(sys.states().wire_signal(lower), Some(15));
        assert_eq!(sys.states().wire_connections(lower), Some(NORTH | UP_EAST));
        let upper = world.get_block(pos(1, 2, 1));
        assert_eq!(sys.states().wire_signal(upper), Some(14));
        // It connects east to the next wire and west back down to the lower
        // wire; the `up` link itself is on the lower wire's east side.
        assert_eq!(sys.states().wire_connections(upper), Some(WEST | EAST));
        assert_eq!(world.get_block(pos(3, 2, 1)), sys.states().lamp_on());
    }

    #[test]
    fn wire_steps_down_over_air() {
        let (_, mut sys) = setup();
        let mut world = World::new(sys.states().air());
        world
            .set_block(pos(0, 2, 0), sys.states().redstone_block())
            .unwrap();
        world
            .set_block(pos(1, 2, 0), sys.states().wire_state(0, 0))
            .unwrap();
        world
            .set_block(pos(2, 1, 0), sys.states().wire_state(0, 0))
            .unwrap();
        world
            .set_block(pos(3, 1, 0), sys.states().lamp_off())
            .unwrap();
        sys.sync(&mut world);
        let upper = world.get_block(pos(1, 2, 0));
        assert_eq!(sys.states().wire_signal(upper), Some(15));
        assert_eq!(sys.states().wire_connections(upper), Some(WEST | EAST));
        let lower = world.get_block(pos(2, 1, 0));
        assert_eq!(sys.states().wire_signal(lower), Some(14));
        assert_eq!(world.get_block(pos(3, 1, 0)), sys.states().lamp_on());
    }

    #[test]
    fn isolated_wire_is_zero_with_no_connections() {
        let (_, mut sys) = setup();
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
        let (_, mut sys) = setup();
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
        let (_, mut sys) = setup();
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
    fn comparator_transfer_function_compares_and_subtracts() {
        assert_eq!(comparator_output(15, 0, false), 15);
        assert_eq!(comparator_output(10, 8, false), 10);
        assert_eq!(comparator_output(10, 12, false), 0);
        assert_eq!(comparator_output(10, 10, false), 10);
        assert_eq!(comparator_output(15, 4, true), 11);
        assert_eq!(comparator_output(4, 15, true), 0);
        assert_eq!(comparator_output(255, 0, false), 15);
    }

    #[test]
    fn comparator_drives_wire_and_lamp_and_turns_off() {
        let (_, mut sys) = setup();
        let mut world = World::new(sys.states().air());
        world
            .set_block(pos(0, 1, 0), sys.states().redstone_block())
            .unwrap();
        world
            .set_block(
                pos(1, 1, 0),
                sys.states().comparator_state(Face::East, false, false),
            )
            .unwrap();
        world
            .set_block(pos(2, 1, 0), sys.states().wire_state(0, 0))
            .unwrap();
        world
            .set_block(pos(3, 1, 0), sys.states().lamp_off())
            .unwrap();
        sys.step(&mut world);
        assert_eq!(
            world.get_block(pos(1, 1, 0)),
            sys.states().comparator_state(Face::East, false, true)
        );
        assert_eq!(wire_state_at(&world, &sys, 2).0, 15);
        assert_eq!(world.get_block(pos(3, 1, 0)), sys.states().lamp_on());

        world.set_block(pos(0, 1, 0), sys.states().air()).unwrap();
        sys.step(&mut world);
        assert_eq!(
            world.get_block(pos(1, 1, 0)),
            sys.states().comparator_state(Face::East, false, false)
        );
        assert_eq!(wire_state_at(&world, &sys, 2).0, 0);
        assert_eq!(world.get_block(pos(3, 1, 0)), sys.states().lamp_off());
    }

    #[test]
    fn comparator_compare_mode_is_blocked_by_a_stronger_side_input() {
        let (_, mut sys) = setup();
        let mut world = World::new(sys.states().air());
        world
            .set_block(pos(0, 1, 0), sys.states().redstone_block())
            .unwrap();
        for x in 1..=4 {
            world
                .set_block(pos(x, 1, 0), sys.states().wire_state(0, 0))
                .unwrap();
        }
        world
            .set_block(
                pos(5, 1, 0),
                sys.states().comparator_state(Face::East, false, false),
            )
            .unwrap();
        // Back wire is 12; side source is 15, so compare outputs zero.
        world
            .set_block(pos(5, 1, 1), sys.states().redstone_block())
            .unwrap();
        world
            .set_block(pos(6, 1, 0), sys.states().wire_state(0, 0))
            .unwrap();
        world
            .set_block(pos(7, 1, 0), sys.states().lamp_off())
            .unwrap();
        sys.step(&mut world);
        assert_eq!(
            world.get_block(pos(5, 1, 0)),
            sys.states().comparator_state(Face::East, false, false)
        );
        assert_eq!(wire_state_at(&world, &sys, 6).0, 0);
        assert_eq!(world.get_block(pos(7, 1, 0)), sys.states().lamp_off());
    }

    fn piston_world(sys: &VanillaWireSystem, sticky: bool) -> World {
        let mut world = World::new(sys.states().air());
        world
            .set_block(pos(0, 1, 0), sys.states().piston_state(Face::East, sticky))
            .unwrap();
        world
            .set_block(pos(-1, 1, 0), sys.states().redstone_block())
            .unwrap();
        world
    }

    #[test]
    fn piston_pushes_one_block_and_places_head() {
        let (reg, mut sys) = setup();
        let stone = reg.find("minecraft:stone").unwrap();
        let mut world = piston_world(&sys, false);
        world.set_block(pos(1, 1, 0), stone).unwrap();
        for _ in 0..5 {
            sys.step(&mut world);
        }
        assert_eq!(
            world.get_block(pos(1, 1, 0)),
            sys.states().head_state(Face::East, false)
        );
        assert_eq!(world.get_block(pos(2, 1, 0)), stone);
        assert_eq!(
            world.get_block(pos(0, 1, 0)),
            sys.states().piston_state(Face::East, false)
        );

        world.set_block(pos(-1, 1, 0), sys.states().air()).unwrap();
        for _ in 0..5 {
            sys.step(&mut world);
        }
        assert_eq!(world.get_block(pos(1, 1, 0)), sys.states().air());
        assert_eq!(
            world.get_block(pos(2, 1, 0)),
            stone,
            "normal piston leaves the pushed block"
        );
    }

    #[test]
    fn sticky_piston_pulls_one_block_back_on_retraction() {
        let (reg, mut sys) = setup();
        let stone = reg.find("minecraft:stone").unwrap();
        let mut world = piston_world(&sys, true);
        world.set_block(pos(1, 1, 0), stone).unwrap();
        for _ in 0..5 {
            sys.step(&mut world);
        }
        assert_eq!(world.get_block(pos(2, 1, 0)), stone);
        world.set_block(pos(-1, 1, 0), sys.states().air()).unwrap();
        for _ in 0..5 {
            sys.step(&mut world);
        }
        assert_eq!(world.get_block(pos(1, 1, 0)), stone);
        assert_eq!(world.get_block(pos(2, 1, 0)), sys.states().air());
    }

    #[test]
    fn sticky_piston_retraction_pulls_a_slime_chain_back() {
        let (reg, mut sys) = setup();
        let stone = reg.find("minecraft:stone").unwrap();
        let slime = reg.find("minecraft:slime_block").unwrap();
        let mut world = piston_world(&sys, true);
        world.set_block(pos(1, 1, 0), slime).unwrap();
        world.set_block(pos(2, 1, 0), stone).unwrap();
        world.set_block(pos(1, 2, 0), stone).unwrap();
        for _ in 0..5 {
            sys.step(&mut world);
        }
        assert_eq!(world.get_block(pos(2, 1, 0)), slime);
        assert_eq!(world.get_block(pos(3, 1, 0)), stone);
        assert_eq!(world.get_block(pos(2, 2, 0)), stone);

        world.set_block(pos(-1, 1, 0), sys.states().air()).unwrap();
        for _ in 0..5 {
            sys.step(&mut world);
        }
        assert_eq!(world.get_block(pos(1, 1, 0)), slime);
        assert_eq!(world.get_block(pos(2, 1, 0)), stone);
        assert_eq!(world.get_block(pos(1, 2, 0)), stone);
        assert_eq!(world.get_block(pos(3, 1, 0)), sys.states().air());
        assert_eq!(world.get_block(pos(2, 2, 0)), sys.states().air());
    }

    #[test]
    fn slime_piston_drags_adjacent_movable_blocks() {
        let (reg, mut sys) = setup();
        let stone = reg.find("minecraft:stone").unwrap();
        let slime = reg.find("minecraft:slime_block").unwrap();
        let mut world = piston_world(&sys, false);
        world.set_block(pos(1, 1, 0), slime).unwrap();
        world.set_block(pos(2, 1, 0), stone).unwrap();
        world.set_block(pos(1, 2, 0), stone).unwrap();
        for _ in 0..5 {
            sys.step(&mut world);
        }
        assert_eq!(
            world.get_block(pos(1, 1, 0)),
            sys.states().head_state(Face::East, false)
        );
        assert_eq!(world.get_block(pos(2, 1, 0)), slime);
        assert_eq!(world.get_block(pos(3, 1, 0)), stone);
        assert_eq!(
            world.get_block(pos(2, 2, 0)),
            stone,
            "block attached to slime is dragged along"
        );
    }

    #[test]
    fn piston_refuses_conflicting_destinations_for_dragged_blocks() {
        let (reg, mut sys) = setup();
        let stone = reg.find("minecraft:stone").unwrap();
        let slime = reg.find("minecraft:slime_block").unwrap();
        let obsidian = reg.find("minecraft:obsidian").unwrap();
        let mut world = piston_world(&sys, false);
        world.set_block(pos(1, 1, 0), slime).unwrap();
        world.set_block(pos(1, 2, 0), stone).unwrap();
        // The side stone would move into an immovable cell.
        world.set_block(pos(2, 2, 0), obsidian).unwrap();
        for _ in 0..5 {
            sys.step(&mut world);
        }
        assert_eq!(world.get_block(pos(1, 1, 0)), slime);
        assert_eq!(world.get_block(pos(1, 2, 0)), stone);
        assert_eq!(world.get_block(pos(2, 2, 0)), obsidian);
    }

    #[test]
    fn piston_refuses_to_push_into_an_adjacent_piston() {
        let (reg, mut sys) = setup();
        let stone = reg.find("minecraft:stone").unwrap();
        let mut world = piston_world(&sys, false);
        world.set_block(pos(1, 1, 0), stone).unwrap();
        world
            .set_block(pos(2, 1, 0), sys.states().piston_state(Face::West, false))
            .unwrap();
        for _ in 0..5 {
            sys.step(&mut world);
        }
        assert_eq!(world.get_block(pos(1, 1, 0)), stone);
        assert_eq!(
            world.get_block(pos(2, 1, 0)),
            sys.states().piston_state(Face::West, false)
        );
    }

    #[test]
    fn slime_piston_refuses_structures_over_twelve_blocks() {
        let (reg, mut sys) = setup();
        let stone = reg.find("minecraft:stone").unwrap();
        let slime = reg.find("minecraft:slime_block").unwrap();
        let mut world = piston_world(&sys, false);
        world.set_block(pos(1, 1, 0), slime).unwrap();
        // Twelve additional blocks around the slime exceed the 12 limit.
        let mut count = 0;
        for dy in -1..=1 {
            for dz in -1..=1 {
                for dx in -1..=1 {
                    let p = pos(2 + dx, 1 + dy, dz);
                    if p == pos(1, 1, 0) || world.get_block(p) != sys.states().air() {
                        continue;
                    }
                    if count < 12 {
                        world.set_block(p, stone).unwrap();
                        count += 1;
                    }
                }
            }
        }
        for _ in 0..5 {
            sys.step(&mut world);
        }
        assert_eq!(world.get_block(pos(1, 1, 0)), slime);
    }

    #[test]
    fn piston_refuses_to_push_thirteen_blocks() {
        let (reg, mut sys) = setup();
        let stone = reg.find("minecraft:stone").unwrap();
        let mut world = piston_world(&sys, false);
        for x in 1..=13 {
            world.set_block(pos(x, 1, 0), stone).unwrap();
        }
        for _ in 0..5 {
            sys.step(&mut world);
        }
        assert_eq!(world.get_block(pos(1, 1, 0)), stone);
        assert_eq!(world.get_block(pos(13, 1, 0)), stone);
        assert_eq!(world.get_block(pos(14, 1, 0)), sys.states().air());
    }

    #[test]
    fn observer_pulses_back_when_its_front_block_changes() {
        let (reg, mut sys) = setup();
        let stone = reg.find("minecraft:stone").unwrap();
        let mut world = World::new(sys.states().air());
        world
            .set_block(pos(0, 1, 0), sys.states().observer_state(Face::East, false))
            .unwrap();
        world
            .set_block(pos(-1, 1, 0), sys.states().wire_state(0, 0))
            .unwrap();
        world
            .set_block(pos(-2, 1, 0), sys.states().lamp_off())
            .unwrap();

        sys.step(&mut world); // initialize last-seen front (air)
        assert_eq!(world.get_block(pos(-2, 1, 0)), sys.states().lamp_off());

        world.set_block(pos(1, 1, 0), stone).unwrap();
        sys.step(&mut world); // detect change -> pulse
        assert_eq!(
            world.get_block(pos(0, 1, 0)),
            sys.states().observer_state(Face::East, true)
        );
        assert_eq!(
            sys.states().wire_signal(world.get_block(pos(-1, 1, 0))),
            Some(15)
        );
        assert_eq!(world.get_block(pos(-2, 1, 0)), sys.states().lamp_on());

        sys.step(&mut world); // pulse still held
        assert_eq!(world.get_block(pos(-2, 1, 0)), sys.states().lamp_on());
        sys.step(&mut world); // one redstone tick elapsed -> pulse ends
        assert_eq!(
            world.get_block(pos(0, 1, 0)),
            sys.states().observer_state(Face::East, false)
        );
        assert_eq!(world.get_block(pos(-2, 1, 0)), sys.states().lamp_off());

        world.set_block(pos(1, 1, 0), sys.states().air()).unwrap();
        sys.step(&mut world);
        assert_eq!(world.get_block(pos(-2, 1, 0)), sys.states().lamp_on());
    }

    #[test]
    fn powered_side_repeater_locks_output_and_unlocking_resumes() {
        let (_, mut sys) = setup();
        let mut world = repeater_world(&sys, 0);
        // Lock source on the north side, pointing south into the repeater.
        world
            .set_block(
                pos(1, 1, -1),
                sys.states().repeater_state(Face::South, 0, false),
            )
            .unwrap();
        world
            .set_block(pos(1, 1, -2), sys.states().redstone_block())
            .unwrap();
        sys.step(&mut world);
        sys.step(&mut world);
        assert_eq!(world.get_block(pos(3, 1, 0)), sys.states().lamp_on());

        // Lock and remove the input; output must freeze.
        world
            .set_block(
                pos(1, 1, -1),
                sys.states().repeater_state(Face::South, 0, true),
            )
            .unwrap();
        world.set_block(pos(0, 1, 0), sys.states().air()).unwrap();
        for _ in 0..6 {
            sys.step(&mut world);
        }
        assert_eq!(
            world.get_block(pos(1, 1, 0)),
            sys.states().repeater_state(Face::East, 0, true)
        );
        assert_eq!(world.get_block(pos(3, 1, 0)), sys.states().lamp_on());

        // Unlock: remove the lock source and let the low input turn A off.
        world.set_block(pos(1, 1, -2), sys.states().air()).unwrap();
        world
            .set_block(
                pos(1, 1, -1),
                sys.states().repeater_state(Face::South, 0, false),
            )
            .unwrap();
        sys.step(&mut world);
        sys.step(&mut world);
        assert_eq!(
            world.get_block(pos(1, 1, 0)),
            sys.states().repeater_state(Face::East, 0, false)
        );
        assert_eq!(world.get_block(pos(3, 1, 0)), sys.states().lamp_off());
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
        let (reg, mut sys) = setup();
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

    fn combined_world(sys: &VanillaWireSystem) -> World {
        let s = sys.states();
        let mut world = World::new(s.air());
        world.set_block(pos(0, 1, 0), s.redstone_block()).unwrap();
        world
            .set_block(pos(1, 1, 0), s.repeater_state(Face::East, 0, false))
            .unwrap();
        world.set_block(pos(2, 1, 0), s.wire_state(0, 0)).unwrap();
        world
            .set_block(pos(3, 1, 0), s.comparator_state(Face::East, false, false))
            .unwrap();
        world.set_block(pos(4, 1, 0), s.wire_state(0, 0)).unwrap();
        world.set_block(pos(5, 1, 0), s.lamp_off()).unwrap();
        world
    }

    #[test]
    fn combined_circuit_replay_is_deterministic() {
        let (_, mut a) = setup();
        let (_, mut b) = setup();
        let mut wa = combined_world(&a);
        let mut wb = combined_world(&b);
        for tick in 1..=12 {
            if tick == 6 {
                wa.set_block(pos(0, 1, 0), a.states().air()).unwrap();
                wb.set_block(pos(0, 1, 0), b.states().air()).unwrap();
            }
            assert_eq!(a.step(&mut wa), b.step(&mut wb), "tick {tick}");
            assert_eq!(wa.chunk_positions(), wb.chunk_positions());
        }
        for x in 0..=5 {
            assert_eq!(
                wa.get_block(pos(x, 1, 0)),
                wb.get_block(pos(x, 1, 0)),
                "block {x}"
            );
        }
    }

    #[test]
    fn redstone_runtime_snapshot_roundtrips_all_pending_states() {
        let (_, mut sys) = setup();
        sys.tick = 77;
        let mut repeater = Repeater::new(4).unwrap();
        repeater.tick(1, 15); // pending transition
        sys.repeaters.insert(
            pos(1, 1, 0),
            RepeaterRuntime {
                machine: repeater,
                front: Face::East,
                delay: 3,
            },
        );
        let mut torch = RedstoneTorch::new();
        torch.tick(1, true);
        sys.torches.insert(
            pos(2, 1, 0),
            TorchRuntime {
                machine: torch,
                attached: Face::Down,
            },
        );
        sys.comparators.insert(pos(3, 1, 0), 9);
        let mut observer = Observer::new(0);
        observer.tick(1, 1);
        sys.observers.insert(
            pos(4, 1, 0),
            ObserverRuntime {
                machine: observer,
                front: Face::East,
            },
        );
        let mut piston = Piston::new();
        piston.tick(1, true);
        sys.pistons.insert(
            pos(5, 1, 0),
            PistonRuntime {
                machine: piston,
                front: Face::Up,
                sticky: true,
            },
        );

        let bytes = sys.encode_runtime();
        let mut restored = VanillaWireSystem::new(sys.states().clone());
        restored.restore_runtime(&bytes).unwrap();
        assert_eq!(restored.tick(), 77);
        assert_eq!(restored.encode_runtime(), bytes);
        assert_eq!(
            restored.repeaters[&pos(1, 1, 0)]
                .machine
                .pending_transitions(),
            1
        );
        assert_eq!(restored.comparators[&pos(3, 1, 0)], 9);
    }

    #[test]
    fn corrupt_redstone_runtime_snapshots_fail() {
        let (_, sys) = setup();
        let bytes = sys.encode_runtime();
        for cut in [0, 1, 8, 16, bytes.len() - 1] {
            let mut target = VanillaWireSystem::new(sys.states().clone());
            assert!(target.restore_runtime(&bytes[..cut]).is_err());
        }
        let mut bad = bytes.clone();
        bad[0] = b'X';
        let mut target = VanillaWireSystem::new(sys.states().clone());
        assert!(target.restore_runtime(&bad).is_err());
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

    /// Save/load during pending observer pulse: observer pulses on step 2,
    /// save after pulse is active, restore, continue; must match uninterrupted
    /// run where pulse expires on schedule.
    #[test]
    fn save_load_during_pending_observer_pulse() {
        let (reg, mut sys_a) = setup();
        let stone = reg.find("minecraft:stone").unwrap();
        let states = sys_a.states().clone();

        let mut world_a = World::new(states.air());
        world_a
            .set_block(pos(0, 1, 0), states.observer_state(Face::East, false))
            .unwrap();
        world_a
            .set_block(pos(-1, 1, 0), states.wire_state(0, 0))
            .unwrap();
        world_a.set_block(pos(-2, 1, 0), states.lamp_off()).unwrap();

        let mut world_b = World::new(states.air());
        world_b
            .set_block(pos(0, 1, 0), states.observer_state(Face::East, false))
            .unwrap();
        world_b
            .set_block(pos(-1, 1, 0), states.wire_state(0, 0))
            .unwrap();
        world_b.set_block(pos(-2, 1, 0), states.lamp_off()).unwrap();
        let mut sys_b = VanillaWireSystem::new(states.clone());

        // Uninterrupted: 4 steps. Observer pulses at tick 2, expires at tick 4.
        sys_a.step(&mut world_a); // tick 1: init last-seen
        world_a.set_block(pos(1, 1, 0), stone).unwrap();
        sys_a.step(&mut world_a); // tick 2: detect change, pulse on
        sys_a.step(&mut world_a); // tick 3: pulse held
        sys_a.step(&mut world_a); // tick 4: pulse expired

        // Save/load: run 2 steps (pulse active at tick 2), save, restore, run 2 more.
        sys_b.step(&mut world_b); // tick 1: init last-seen
        world_b.set_block(pos(1, 1, 0), stone).unwrap();
        sys_b.step(&mut world_b); // tick 2: detect change, pulse on
        let saved = sys_b.encode_runtime();

        let states2 = sys_a.states().clone();
        let mut sys_c = VanillaWireSystem::new(states2);
        let mut world_c = World::new(sys_c.states().air());
        world_c
            .set_block(
                pos(0, 1, 0),
                sys_c.states().observer_state(Face::East, false),
            )
            .unwrap();
        world_c
            .set_block(pos(-1, 1, 0), sys_c.states().wire_state(0, 0))
            .unwrap();
        world_c
            .set_block(pos(-2, 1, 0), sys_c.states().lamp_off())
            .unwrap();
        // Restore the same world block state that existed at save time (stone
        // at [1,1,0] was placed by the uninterrupted run before save).
        world_c.set_block(pos(1, 1, 0), stone).unwrap();
        sys_c
            .restore_runtime(&saved)
            .expect("restore redstone runtime");
        sys_c.step(&mut world_c); // tick 3: pulse held
        sys_c.step(&mut world_c); // tick 4: pulse expired

        // Compare every block in bounded region.
        for x in -3..=2 {
            for y in 0..=2 {
                for z in -1..=1 {
                    let pa = world_a.get_block(pos(x, y, z));
                    let pb = world_c.get_block(pos(x, y, z));
                    assert_eq!(
                        pa, pb,
                        "save/load observer pulse mismatch at {x},{y},{z}: {pa:?} vs {pb:?}"
                    );
                }
            }
        }
    }

    /// Save/load during pending piston extension: piston powers at tick 1,
    /// extends at tick 5 (4-game-tick delay). Save mid-extension, restore,
    /// continue; must match uninterrupted run.
    #[test]
    fn save_load_during_pending_piston_extension() {
        let (reg, mut sys_a) = setup();
        let stone = reg.find("minecraft:stone").unwrap();
        let states = sys_a.states().clone();

        let mut world_a = World::new(states.air());
        world_a
            .set_block(pos(0, 1, 0), states.piston_state(Face::East, false))
            .unwrap();
        world_a
            .set_block(pos(-1, 1, 0), states.redstone_block())
            .unwrap();
        world_a.set_block(pos(1, 1, 0), stone).unwrap();

        let mut world_b = World::new(states.air());
        world_b
            .set_block(pos(0, 1, 0), states.piston_state(Face::East, false))
            .unwrap();
        world_b
            .set_block(pos(-1, 1, 0), states.redstone_block())
            .unwrap();
        world_b.set_block(pos(1, 1, 0), stone).unwrap();
        let mut sys_b = VanillaWireSystem::new(states.clone());

        // Uninterrupted: 5 steps (piston extends at tick 5).
        for _ in 0..5 {
            sys_a.step(&mut world_a);
        }

        // Save/load: run 3 steps (piston mid-extension), save, restore, run 2 more.
        for _ in 0..3 {
            sys_b.step(&mut world_b);
        }
        let saved = sys_b.encode_runtime();

        let states2 = sys_a.states().clone();
        let mut sys_c = VanillaWireSystem::new(states2);
        let mut world_c = World::new(sys_c.states().air());
        world_c
            .set_block(pos(0, 1, 0), sys_c.states().piston_state(Face::East, false))
            .unwrap();
        world_c
            .set_block(pos(-1, 1, 0), sys_c.states().redstone_block())
            .unwrap();
        world_c.set_block(pos(1, 1, 0), stone).unwrap();

        sys_c
            .restore_runtime(&saved)
            .expect("restore redstone runtime");
        sys_c.step(&mut world_c); // tick 4
        sys_c.step(&mut world_c); // tick 5: extends

        // Compare piston position and head state.
        assert_eq!(
            world_a.get_block(pos(0, 1, 0)),
            world_c.get_block(pos(0, 1, 0)),
            "piston body mismatch after save/load"
        );
        assert_eq!(
            world_a.get_block(pos(1, 1, 0)),
            world_c.get_block(pos(1, 1, 0)),
            "piston head/target mismatch after save/load"
        );
    }

    /// Revision cache: an unchanged world reuses the cached scan — stepping
    /// twice without changes produces the same wire/lamp states.
    #[test]
    fn revision_cache_reused_when_unchanged() {
        let (_, mut sys) = setup();
        let mut world = World::new(sys.states().air());
        world
            .set_block(pos(0, 1, 0), sys.states().redstone_block())
            .unwrap();
        world
            .set_block(pos(1, 1, 0), sys.states().wire_state(0, 0))
            .unwrap();
        world
            .set_block(pos(2, 1, 0), sys.states().lamp_off())
            .unwrap();

        // First step energizes the circuit.
        sys.step(&mut world);
        let signal_after_first = sys
            .states()
            .wire_signal(world.get_block(pos(1, 1, 0)))
            .unwrap();
        let lamp_after_first = world.get_block(pos(2, 1, 0));

        // Second step with no block changes — cache reused, result stable.
        sys.step(&mut world);
        let signal_after_second = sys
            .states()
            .wire_signal(world.get_block(pos(1, 1, 0)))
            .unwrap();
        let lamp_after_second = world.get_block(pos(2, 1, 0));

        assert_eq!(signal_after_first, signal_after_second);
        assert_eq!(lamp_after_first, lamp_after_second);
        assert_eq!(signal_after_first, 15);
        assert_eq!(lamp_after_second, sys.states().lamp_on());
    }

    /// Revision cache: a block change invalidates the cached scan — after
    /// removing the power source, the next step de-energizes the circuit.
    #[test]
    fn revision_cache_invalidated_on_block_change() {
        let (_, mut sys) = setup();
        let mut world = World::new(sys.states().air());
        world
            .set_block(pos(0, 1, 0), sys.states().redstone_block())
            .unwrap();
        world
            .set_block(pos(1, 1, 0), sys.states().wire_state(0, 0))
            .unwrap();
        world
            .set_block(pos(2, 1, 0), sys.states().lamp_off())
            .unwrap();

        sys.step(&mut world);
        assert_eq!(
            sys.states()
                .wire_signal(world.get_block(pos(1, 1, 0)))
                .unwrap(),
            15
        );

        // Remove the power source — cache invalidated, next step de-energizes.
        world.set_block(pos(0, 1, 0), sys.states().air()).unwrap();
        sys.step(&mut world);
        assert_eq!(
            sys.states()
                .wire_signal(world.get_block(pos(1, 1, 0)))
                .unwrap(),
            0
        );
        assert_eq!(world.get_block(pos(2, 1, 0)), sys.states().lamp_off());
    }

    /// Revision cache: a component state write invalidates the cached scan —
    /// comparator changing from unpowered to powered is picked up on the next
    /// step, preventing stale behavior.
    #[test]
    fn revision_cache_invalidated_on_component_write() {
        let (_, mut sys) = setup();
        let mut world = World::new(sys.states().air());
        world
            .set_block(pos(0, 1, 0), sys.states().redstone_block())
            .unwrap();
        world
            .set_block(
                pos(1, 1, 0),
                sys.states().comparator_state(Face::East, false, false),
            )
            .unwrap();
        world
            .set_block(pos(2, 1, 0), sys.states().wire_state(0, 0))
            .unwrap();
        world
            .set_block(pos(3, 1, 0), sys.states().lamp_off())
            .unwrap();

        // First step: comparator powers up (back=15, no side input).
        sys.step(&mut world);
        assert_eq!(
            world.get_block(pos(1, 1, 0)),
            sys.states().comparator_state(Face::East, false, true)
        );
        assert_eq!(
            sys.states()
                .wire_signal(world.get_block(pos(2, 1, 0)))
                .unwrap(),
            15
        );

        // Second step: no input change, comparator stays powered (cache reused
        // but result is stable — no oscillation).
        sys.step(&mut world);
        assert_eq!(
            world.get_block(pos(1, 1, 0)),
            sys.states().comparator_state(Face::East, false, true)
        );
        assert_eq!(world.get_block(pos(3, 1, 0)), sys.states().lamp_on());
    }

    /// Fixed-point convergence: a 24-comparator dependent chain (>16 elements)
    /// converges correctly within a single simulation step. Each comparator's
    /// back input is the previous comparator's output through redstone wire.
    /// All comparators have back=15, no side input, so all output 15.
    ///
    /// The iteration bound is scan.comparators.len() + 1 = 25. With early
    /// convergence, the loop uses exactly 25 iterations: 24 iterations to
    /// propagate through the chain, plus 1 final iteration to confirm no
    /// further changes (convergence).
    #[test]
    fn fixed_point_convergence_24_comparator_chain() {
        let (_, mut sys) = setup();
        let states = sys.states().clone();

        let mut world = World::new(states.air());
        // Back power source
        world
            .set_block(pos(-1, 1, 0), states.redstone_block())
            .unwrap();

        // Build 24-comparator chain: comp → wire → comp → wire → ... → comp → wire → lamp
        // Comparators at even positions 0,2,4,...,46; wires at odd positions 1,3,5,...,47
        for i in 0..24 {
            let comp_x = i * 2;
            let wire_x = comp_x + 1;
            world
                .set_block(
                    pos(comp_x, 1, 0),
                    states.comparator_state(Face::East, false, false),
                )
                .unwrap();
            world
                .set_block(pos(wire_x, 1, 0), states.wire_state(0, 0))
                .unwrap();
        }
        // Lamp at position 48
        world.set_block(pos(48, 1, 0), states.lamp_off()).unwrap();

        // Single step should converge the entire chain
        sys.step(&mut world);

        // All 24 comparators should be powered
        for i in 0..24 {
            let comp_x = i * 2;
            assert_eq!(
                world.get_block(pos(comp_x, 1, 0)),
                states.comparator_state(Face::East, false, true),
                "comparator {i} at x={comp_x} should be powered"
            );
        }
        // All wires should carry signal 15
        for i in 0..24 {
            let wire_x = i * 2 + 1;
            assert_eq!(
                sys.states()
                    .wire_signal(world.get_block(pos(wire_x, 1, 0)))
                    .unwrap(),
                15,
                "wire {i} at x={wire_x} should have signal 15"
            );
        }
        // Lamp should be lit
        assert_eq!(
            world.get_block(pos(48, 1, 0)),
            states.lamp_on(),
            "lamp should be lit"
        );
    }
}
