//! Deterministic generic redstone power graph (Phase 8a).
//!
//! **Evidence boundary:** component *state schemas* are official (see
//! `bread_resources::redstone`). The producer/conductor/consumer rules here
//! follow the Bedrock Wiki's component documentation (COMMUNITY_DOCUMENTED):
//! producers emit 0..15 power to connected faces and strongly power one face,
//! conductors relay power, insulators do not, and consumers activate at a
//! minimum power. Exact vanilla component timings, delays, update order,
//! quasi-connectivity, torch burnout and piston rules are **UNKNOWN** and are
//! deliberately not implemented.
//!
//! Wire decay (1 per block), all-six-face wire adjacency and weak-conductor
//! component coupling are **INFERRED** BREAD rules until reference captures
//! exist. The solver is a monotone fixed point: inputs are clamped to 0..15,
//! every relaxation only raises a level, and iteration is bounded, so results
//! are deterministic and cannot oscillate.

use std::collections::BTreeMap;

use bread_core::grid::BlockPos;

/// Cube face used by connectivity/strong-power rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Face {
    Down,
    Up,
    North,
    South,
    West,
    East,
}

impl Face {
    pub fn offset(self) -> [i32; 3] {
        match self {
            Self::Down => [0, -1, 0],
            Self::Up => [0, 1, 0],
            Self::North => [0, 0, -1],
            Self::South => [0, 0, 1],
            Self::West => [-1, 0, 0],
            Self::East => [1, 0, 0],
        }
    }

    pub const ALL: [Face; 6] = [
        Face::Down,
        Face::Up,
        Face::North,
        Face::South,
        Face::West,
        Face::East,
    ];

    pub fn opposite(self) -> Self {
        match self {
            Self::Down => Self::Up,
            Self::Up => Self::Down,
            Self::North => Self::South,
            Self::South => Self::North,
            Self::West => Self::East,
            Self::East => Self::West,
        }
    }
}

/// Compact set of connected faces.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FaceMask(u8);

impl FaceMask {
    pub const NONE: Self = Self(0);
    pub const ALL: Self = Self(0b111111);

    pub fn from_faces(faces: &[Face]) -> Self {
        let mut mask = Self::NONE;
        for face in faces {
            mask.insert(*face);
        }
        mask
    }

    pub fn insert(&mut self, face: Face) {
        self.0 |= 1 << face as u8;
    }

    pub fn contains(self, face: Face) -> bool {
        self.0 & (1 << face as u8) != 0
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn iter(self) -> impl Iterator<Item = Face> {
        Face::ALL.into_iter().filter(move |f| self.contains(*f))
    }
}

/// Structural role of one node. This is BREAD's model, not a vanilla parser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RedstoneRole {
    Producer {
        /// 0..=15 (clamped by the solver).
        power: u8,
        /// Faces that connect to components/dust.
        faces: FaceMask,
        /// Face that strongly powers a conductor.
        strong_face: Face,
    },
    /// Full/opaque-style conductor (relays power, blocks wire step-down).
    Conductor,
    /// Explicit non-conductor (documentation/testing; breaks adjacency).
    Insulator,
    /// Redstone dust/wire node.
    Wire,
    /// Activates when its received level reaches `min_power`.
    Consumer { min_power: u8 },
}

/// Sparse power graph. Absent positions are insulators for graph purposes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PowerGraph {
    nodes: BTreeMap<BlockPos, RedstoneRole>,
    /// Extra wire-to-wire links for step-up/down connections that are not
    /// direct cube adjacency.
    wire_links: std::collections::BTreeSet<(BlockPos, BlockPos)>,
}

impl PowerGraph {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, pos: BlockPos, role: RedstoneRole) {
        self.nodes.insert(pos, role);
    }

    /// Add a non-adjacent wire link (wire step-up/down). The link is stored in
    /// canonical endpoint order and only participates when both endpoints are
    /// wire nodes.
    pub fn link_wires(&mut self, a: BlockPos, b: BlockPos) {
        let pair = if a <= b { (a, b) } else { (b, a) };
        self.wire_links.insert(pair);
    }

    pub fn remove(&mut self, pos: BlockPos) -> Option<RedstoneRole> {
        self.nodes.remove(&pos)
    }

    pub fn role(&self, pos: BlockPos) -> Option<RedstoneRole> {
        self.nodes.get(&pos).copied()
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn positions(&self) -> impl Iterator<Item = BlockPos> + '_ {
        self.nodes.keys().copied()
    }

    /// Solve the monotone fixed point. Deterministic: iteration is in
    /// block-position order and only raises levels.
    pub fn solve(&self) -> PowerState {
        let mut wire = BTreeMap::new();
        let mut consumer = BTreeMap::new();
        let mut strong_conductor = BTreeMap::<BlockPos, u8>::new();

        for (&pos, &role) in &self.nodes {
            if role == RedstoneRole::Wire {
                wire.insert(pos, 0u8);
            }
            if matches!(role, RedstoneRole::Consumer { .. }) {
                consumer.insert(pos, 0u8);
            }
        }

        // Producers: direct connections and strong-conductor seeding.
        for (&pos, &role) in &self.nodes {
            let RedstoneRole::Producer {
                power,
                faces,
                strong_face,
            } = role
            else {
                continue;
            };
            let power = power.min(15);
            for face in faces.iter() {
                let next = offset(pos, face);
                match self.nodes.get(&next) {
                    Some(RedstoneRole::Wire) => raise(&mut wire, next, power),
                    Some(RedstoneRole::Consumer { .. }) => raise(&mut consumer, next, power),
                    _ => {}
                }
            }
            // Strong power is independent of the connected-faces set.
            let strong = offset(pos, strong_face);
            if self.nodes.get(&strong) == Some(&RedstoneRole::Conductor) {
                strong_conductor
                    .entry(strong)
                    .and_modify(|v| *v = (*v).max(power))
                    .or_insert(power);
            }
        }

        // Strong conductors connect adjacent dust and components at the
        // producer's power.
        for (&pos, &power) in &strong_conductor {
            for face in Face::ALL {
                let next = offset(pos, face);
                match self.nodes.get(&next) {
                    Some(RedstoneRole::Wire) => raise(&mut wire, next, power),
                    Some(RedstoneRole::Consumer { .. }) => raise(&mut consumer, next, power),
                    _ => {}
                }
            }
        }

        // Wire relaxation: adjacent wire loses one level. All wires start at
        // their seeded producer/strong-conductor power.
        let max_rounds = self.nodes.len().saturating_mul(16).max(16);
        for _ in 0..max_rounds {
            let mut changed = false;
            for (&pos, &level) in wire.clone().iter() {
                for face in Face::ALL {
                    let next = offset(pos, face);
                    if let Some(target) = wire.get(&next) {
                        let candidate = level.saturating_sub(1);
                        if candidate > *target {
                            wire.insert(next, candidate);
                            changed = true;
                        }
                    }
                }
            }
            for &(a, b) in &self.wire_links {
                if let (Some(&la), Some(&lb)) = (wire.get(&a), wire.get(&b)) {
                    let ca = lb.saturating_sub(1);
                    let cb = la.saturating_sub(1);
                    if ca > la {
                        wire.insert(a, ca);
                        changed = true;
                    }
                    if cb > lb {
                        wire.insert(b, cb);
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }

        // Conductors weakly powered by adjacent dust pass power to adjacent
        // components but not to adjacent dust.
        let mut conductor_power: BTreeMap<BlockPos, u8> = strong_conductor.clone();
        for (&pos, &role) in &self.nodes {
            if role != RedstoneRole::Conductor {
                continue;
            }
            let mut weak = 0u8;
            for face in Face::ALL {
                let next = offset(pos, face);
                if let Some(&level) = wire.get(&next) {
                    weak = weak.max(level);
                }
            }
            if weak > 0 {
                conductor_power
                    .entry(pos)
                    .and_modify(|v| *v = (*v).max(weak))
                    .or_insert(weak);
            }
        }

        // Consumers receive the maximum of direct producer, adjacent wire,
        // strong conductor, and weakly powered conductor.
        for (&pos, &role) in &self.nodes {
            if !matches!(role, RedstoneRole::Consumer { .. }) {
                continue;
            }
            let mut level = consumer.get(&pos).copied().unwrap_or(0);
            for face in Face::ALL {
                let next = offset(pos, face);
                if let Some(&power) = wire.get(&next) {
                    level = level.max(power);
                }
                if let Some(&power) = conductor_power.get(&next) {
                    level = level.max(power);
                }
            }
            consumer.insert(pos, level);
        }

        let mut levels = wire;
        levels.extend(consumer.iter().map(|(p, v)| (*p, *v)));
        for (&pos, &power) in &conductor_power {
            levels.insert(pos, power);
        }
        for (&pos, &role) in &self.nodes {
            if let RedstoneRole::Producer { power, .. } = role {
                levels.insert(pos, power.min(15));
            }
        }

        let mut lit = BTreeMap::new();
        for (&pos, &role) in &self.nodes {
            if let RedstoneRole::Consumer { min_power } = role {
                let level = levels.get(&pos).copied().unwrap_or(0);
                lit.insert(pos, level > 0 && level >= min_power.min(15));
            }
        }
        PowerState { levels, lit }
    }
}

fn offset(pos: BlockPos, face: Face) -> BlockPos {
    let [dx, dy, dz] = face.offset();
    BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz)
}

fn raise(map: &mut BTreeMap<BlockPos, u8>, pos: BlockPos, value: u8) {
    map.entry(pos)
        .and_modify(|v| *v = (*v).max(value))
        .or_insert(value);
}

/// Solved levels and consumer activation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PowerState {
    levels: BTreeMap<BlockPos, u8>,
    lit: BTreeMap<BlockPos, bool>,
}

impl PowerState {
    pub fn level(&self, pos: BlockPos) -> u8 {
        self.levels.get(&pos).copied().unwrap_or(0)
    }

    pub fn is_lit(&self, pos: BlockPos) -> bool {
        self.lit.get(&pos).copied().unwrap_or(false)
    }

    pub fn levels(&self) -> impl Iterator<Item = (BlockPos, u8)> + '_ {
        self.levels.iter().map(|(p, v)| (*p, *v))
    }

    pub fn lit_consumers(&self) -> impl Iterator<Item = BlockPos> + '_ {
        self.lit.iter().filter(|(_, lit)| **lit).map(|(p, _)| *p)
    }
}

/// Phase check: Bedrock outputs on odd (P) ticks and applies reads/writes on
/// even (C) ticks (Microsoft Learn redstone guide, 2024-03-28).
fn is_produce_tick(now: u64) -> bool {
    now % 2 == 1
}

/// One scheduled output change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Transition {
    due: u64,
    output: u8,
}

/// Serializable repeater runtime state, including pending transitions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepeaterSnapshot {
    pub delay_game_ticks: u64,
    pub output: u8,
    pub last_sampled: u8,
    /// Pending `(due_tick, output)` transitions in order.
    pub queue: Vec<(u64, u8)>,
}

/// Scheduled redstone repeater state machine.
///
/// Evidence: Microsoft Learn, "Guide to Redstone" (2024-03-28):
/// - a signal of 1+ at the back outputs full strength 15 at the front;
/// - delay is 1–4 redstone ticks (2–8 game ticks), default 1;
/// - only the component directly in front is powered;
/// - pulses shorter than the delay are extended to the delay and short
///   off-pulses are suppressed.
///
/// The P/C-tick phase split follows the same guide. This state machine models
/// one repeater; back/front placement and world updates are the caller's job.
/// Exact vanilla edge-case scheduling remains **COMMUNITY_DOCUMENTED/GUIDE**,
/// not verified against a running Bedrock client.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repeater {
    delay_game_ticks: u64,
    output: u8,
    last_sampled: u8,
    queue: std::collections::VecDeque<Transition>,
}

impl Repeater {
    /// `delay_redstone_ticks` must be 1..=4.
    pub fn new(delay_redstone_ticks: u8) -> Option<Self> {
        if !(1..=4).contains(&delay_redstone_ticks) {
            return None;
        }
        Some(Self {
            delay_game_ticks: delay_redstone_ticks as u64 * 2,
            output: 0,
            last_sampled: 0,
            queue: std::collections::VecDeque::new(),
        })
    }

    /// Rebuild a repeater at a persisted output level (used when loading a
    /// world whose repeater state already reflects an output).
    pub fn with_output(delay_redstone_ticks: u8, powered: bool) -> Option<Self> {
        let mut repeater = Self::new(delay_redstone_ticks)?;
        repeater.output = if powered { 15 } else { 0 };
        repeater.last_sampled = repeater.output;
        Some(repeater)
    }

    pub fn delay_redstone_ticks(&self) -> u8 {
        (self.delay_game_ticks / 2) as u8
    }

    pub fn output(&self) -> u8 {
        self.output
    }

    /// Advance one game tick with the current back-side input. Returns the new
    /// output when it changes on this tick.
    pub fn tick(&mut self, now: u64, input_power: u8) -> Option<u8> {
        self.tick_with_lock(now, input_power, false)
    }

    /// Advance one game tick with a lock input. A locked repeater holds its
    /// current output and discards pending transitions; unlocking resumes
    /// sampling on the next P-tick. Locking is documented by the Minecraft
    /// Wiki as side-powering by another repeater/comparator.
    pub fn tick_with_lock(&mut self, now: u64, input_power: u8, locked: bool) -> Option<u8> {
        if locked {
            self.queue.clear();
            self.last_sampled = self.output;
            return None;
        }
        let mut changed = None;
        if !is_produce_tick(now) {
            while self.queue.front().is_some_and(|t| t.due <= now) {
                let transition = self.queue.pop_front().expect("front exists");
                self.output = transition.output;
                changed = Some(self.output);
            }
        }
        if is_produce_tick(now) {
            let desired = if input_power > 0 { 15 } else { 0 };
            if desired != self.last_sampled {
                self.last_sampled = desired;
                if let Some(last) = self.queue.back().copied() {
                    if last.output != desired {
                        self.queue.push_back(Transition {
                            due: last.due + self.delay_game_ticks,
                            output: desired,
                        });
                    }
                } else if desired != self.output {
                    self.queue.push_back(Transition {
                        due: now + self.delay_game_ticks - 1,
                        output: desired,
                    });
                }
            }
        }
        changed
    }

    pub fn pending_transitions(&self) -> usize {
        self.queue.len()
    }

    pub fn snapshot(&self) -> RepeaterSnapshot {
        RepeaterSnapshot {
            delay_game_ticks: self.delay_game_ticks,
            output: self.output,
            last_sampled: self.last_sampled,
            queue: self.queue.iter().map(|t| (t.due, t.output)).collect(),
        }
    }

    pub fn from_snapshot(snapshot: RepeaterSnapshot) -> Option<Self> {
        if !(2..=8).contains(&snapshot.delay_game_ticks)
            || snapshot.delay_game_ticks % 2 != 0
            || snapshot.output > 15
            || snapshot.last_sampled > 15
            || snapshot.queue.iter().any(|(_, output)| *output > 15)
        {
            return None;
        }
        Some(Self {
            delay_game_ticks: snapshot.delay_game_ticks,
            output: snapshot.output,
            last_sampled: snapshot.last_sampled,
            queue: snapshot
                .queue
                .into_iter()
                .map(|(due, output)| Transition { due, output })
                .collect(),
        })
    }
}

/// Piston extension/retraction scheduler.
///
/// Evidence is conflicting: the Microsoft Learn guide says one tick to extend
/// and zero to retract, while the Minecraft Wiki documents a fixed 2-game-tick
/// start delay plus 2-game-tick movement on Bedrock. BREAD uses the detailed
/// community timing as an explicit **INFERRED** choice: four game ticks from a
/// power change to the head state change. Push limits/movement are handled by
/// the world adapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piston {
    extended: bool,
    pending: Option<(u64, bool)>,
}

pub const PISTON_ACTION_GAME_TICKS: u64 = 4;

/// Serializable piston timer state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PistonSnapshot {
    pub extended: bool,
    pub pending: Option<(u64, bool)>,
}

impl Piston {
    pub fn new() -> Self {
        Self {
            extended: false,
            pending: None,
        }
    }

    pub fn with_extended(extended: bool) -> Self {
        Self {
            extended,
            pending: None,
        }
    }

    pub fn is_extended(&self) -> bool {
        self.extended
    }

    pub fn pending(&self) -> bool {
        self.pending.is_some()
    }

    pub fn snapshot(&self) -> PistonSnapshot {
        PistonSnapshot {
            extended: self.extended,
            pending: self.pending,
        }
    }

    pub fn from_snapshot(snapshot: PistonSnapshot) -> Self {
        Self {
            extended: snapshot.extended,
            pending: snapshot.pending,
        }
    }

    /// Advance one game tick. Returns the new extended state on the tick the
    /// head state changes.
    pub fn tick(&mut self, now: u64, powered: bool) -> Option<bool> {
        if let Some((due, desired)) = self.pending {
            if now >= due {
                self.pending = None;
                self.extended = desired;
                return Some(self.extended);
            }
            if desired != powered {
                self.pending = Some((now + PISTON_ACTION_GAME_TICKS, powered));
            }
            return None;
        }
        if powered != self.extended {
            self.pending = Some((now + PISTON_ACTION_GAME_TICKS, powered));
        }
        None
    }
}

impl Default for Piston {
    fn default() -> Self {
        Self::new()
    }
}

/// Observer edge detector: emits a one-redstone-tick pulse when the block in
/// front changes state.
///
/// Evidence: Minecraft Wiki / Bedrock redstone community docs describe the
/// observer as an edge detector emitting a short 1-tick pulse from its back.
/// Exact Bedrock phase/update order is **COMMUNITY_DOCUMENTED/UNKNOWN**.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Observer {
    last_seen: u16,
    powered: bool,
    pulse_until: Option<u64>,
}

/// Serializable observer pulse/edge state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObserverSnapshot {
    pub last_seen: u16,
    pub powered: bool,
    pub pulse_until: Option<u64>,
}

impl Observer {
    pub fn new(initial_front_state: u16) -> Self {
        Self {
            last_seen: initial_front_state,
            powered: false,
            pulse_until: None,
        }
    }

    pub fn with_state(initial_front_state: u16, powered: bool, now: u64) -> Self {
        Self {
            last_seen: initial_front_state,
            powered,
            pulse_until: powered.then_some(now + 2),
        }
    }

    pub fn is_powered(&self) -> bool {
        self.powered
    }

    pub fn has_pulse(&self) -> bool {
        self.pulse_until.is_some()
    }

    pub fn snapshot(&self) -> ObserverSnapshot {
        ObserverSnapshot {
            last_seen: self.last_seen,
            powered: self.powered,
            pulse_until: self.pulse_until,
        }
    }

    pub fn from_snapshot(snapshot: ObserverSnapshot) -> Self {
        Self {
            last_seen: snapshot.last_seen,
            powered: snapshot.powered,
            pulse_until: snapshot.pulse_until,
        }
    }

    /// Advance one game tick. Returns the new powered state when it changes.
    pub fn tick(&mut self, now: u64, front_state: u16) -> Option<bool> {
        let before = self.powered;
        if self.pulse_until.is_some_and(|until| now >= until) {
            self.powered = false;
            self.pulse_until = None;
        }
        if front_state != self.last_seen {
            self.last_seen = front_state;
            self.powered = true;
            self.pulse_until = Some(now + 2);
        }
        (self.powered != before).then_some(self.powered)
    }
}

/// Scheduled redstone torch state machine.
///
/// Evidence: Microsoft Learn, "Guide to Redstone" (2024-03-28): a torch can be
/// deactivated by powering the block it is attached to, and a torch adds about
/// one redstone tick of delay (community-documented timing).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RedstoneTorch {
    lit: bool,
    last_support: bool,
    pending: Option<(u64, bool)>,
    off_events: std::collections::VecDeque<u64>,
    burned_out: bool,
}

/// Serializable torch timer/burnout state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RedstoneTorchSnapshot {
    pub lit: bool,
    pub last_support: bool,
    pub pending: Option<(u64, bool)>,
    pub off_events: Vec<u64>,
    pub burned_out: bool,
}

impl Default for RedstoneTorch {
    fn default() -> Self {
        Self::new()
    }
}

impl RedstoneTorch {
    pub fn new() -> Self {
        Self {
            lit: true,
            last_support: false,
            pending: None,
            off_events: std::collections::VecDeque::new(),
            burned_out: false,
        }
    }

    /// Rebuild a torch at a persisted lit state.
    pub fn with_lit(lit: bool) -> Self {
        Self {
            lit,
            last_support: !lit,
            pending: None,
            off_events: std::collections::VecDeque::new(),
            burned_out: false,
        }
    }

    pub fn is_lit(&self) -> bool {
        self.lit
    }

    pub fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    pub fn is_burned_out(&self) -> bool {
        self.burned_out
    }

    pub fn off_event_count(&self) -> usize {
        self.off_events.len()
    }

    pub fn snapshot(&self) -> RedstoneTorchSnapshot {
        RedstoneTorchSnapshot {
            lit: self.lit,
            last_support: self.last_support,
            pending: self.pending,
            off_events: self.off_events.iter().copied().collect(),
            burned_out: self.burned_out,
        }
    }

    pub fn from_snapshot(snapshot: RedstoneTorchSnapshot) -> Self {
        Self {
            lit: snapshot.lit,
            last_support: snapshot.last_support,
            pending: snapshot.pending,
            off_events: snapshot.off_events.into_iter().collect(),
            burned_out: snapshot.burned_out,
        }
    }

    /// Advance one game tick with the support block's powered state.
    ///
    /// **Burnout is INFERRED/COMMUNITY_DOCUMENTED:** more than eight off
    /// transitions within 60 game ticks burns the torch out; a block update
    /// wakes it again. Bedrock's exact self-power-loop requirement and wake
    /// behavior are not fully published.
    pub fn tick(&mut self, now: u64, support_powered: bool) -> Option<bool> {
        if self.burned_out {
            return None;
        }
        let mut changed = None;
        if !is_produce_tick(now) {
            if let Some((due, desired)) = self.pending {
                if due <= now {
                    self.pending = None;
                    self.lit = desired;
                    if !desired {
                        self.off_events.push_back(now);
                        while self.off_events.front().is_some_and(|tick| *tick + 60 < now) {
                            self.off_events.pop_front();
                        }
                        if self.off_events.len() > 8 {
                            self.burned_out = true;
                        }
                    }
                    changed = Some(desired);
                }
            }
        }
        if is_produce_tick(now) && support_powered != self.last_support {
            self.last_support = support_powered;
            // One redstone tick = 2 game ticks; the write lands on the
            // following C-tick (odd P + 1).
            self.pending = Some((now + 1, !support_powered));
        }
        changed
    }

    /// A block update wakes a burned-out torch. Returns true when the torch
    /// was actually burned out.
    pub fn wake(&mut self, support_powered: bool) -> bool {
        if !self.burned_out {
            return false;
        }
        self.burned_out = false;
        self.off_events.clear();
        self.pending = None;
        self.last_support = support_powered;
        self.lit = !support_powered;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pos(x: i32, y: i32, z: i32) -> BlockPos {
        BlockPos::new(x, y, z)
    }

    fn producer(power: u8, faces: &[Face], strong: Face) -> RedstoneRole {
        RedstoneRole::Producer {
            power,
            faces: FaceMask::from_faces(faces),
            strong_face: strong,
        }
    }

    fn wire_line_graph() -> PowerGraph {
        let mut g = PowerGraph::new();
        g.insert(pos(0, 0, 0), producer(15, &[Face::East], Face::Up));
        for x in 1..=5 {
            g.insert(pos(x, 0, 0), RedstoneRole::Wire);
        }
        g.insert(pos(6, 0, 0), RedstoneRole::Consumer { min_power: 10 });
        g
    }

    #[test]
    fn wire_line_decays_one_per_block_and_lights_consumer() {
        let state = wire_line_graph().solve();
        for (x, expected) in [(1, 15), (2, 14), (3, 13), (4, 12), (5, 11)] {
            assert_eq!(state.level(pos(x, 0, 0)), expected, "wire at x={x}");
        }
        assert_eq!(state.level(pos(6, 0, 0)), 11);
        assert!(state.is_lit(pos(6, 0, 0)));
    }

    #[test]
    fn insulator_breaks_the_chain() {
        let mut g = PowerGraph::new();
        g.insert(pos(0, 0, 0), producer(15, &[Face::East], Face::Up));
        g.insert(pos(1, 0, 0), RedstoneRole::Insulator);
        g.insert(pos(2, 0, 0), RedstoneRole::Consumer { min_power: 1 });
        let state = g.solve();
        assert_eq!(state.level(pos(2, 0, 0)), 0);
        assert!(!state.is_lit(pos(2, 0, 0)));
    }

    #[test]
    fn strong_conductor_powers_adjacent_component_and_wire() {
        let mut g = PowerGraph::new();
        g.insert(pos(0, 0, 0), producer(15, &[], Face::Up));
        g.insert(pos(0, 1, 0), RedstoneRole::Conductor);
        g.insert(pos(0, 2, 0), RedstoneRole::Consumer { min_power: 15 });
        g.insert(pos(1, 1, 0), RedstoneRole::Wire);
        let state = g.solve();
        assert_eq!(state.level(pos(0, 1, 0)), 15);
        assert_eq!(state.level(pos(0, 2, 0)), 15);
        assert!(state.is_lit(pos(0, 2, 0)));
        assert_eq!(state.level(pos(1, 1, 0)), 15);
    }

    #[test]
    fn weak_conductor_powers_components_but_not_dust() {
        let mut g = PowerGraph::new();
        g.insert(pos(0, 0, 0), producer(15, &[Face::East], Face::Up));
        g.insert(pos(1, 0, 0), RedstoneRole::Wire);
        g.insert(pos(1, 1, 0), RedstoneRole::Conductor);
        g.insert(pos(1, 2, 0), RedstoneRole::Consumer { min_power: 15 });
        g.insert(pos(2, 1, 0), RedstoneRole::Wire);
        let state = g.solve();
        assert_eq!(state.level(pos(1, 1, 0)), 15);
        assert!(state.is_lit(pos(1, 2, 0)));
        assert_eq!(
            state.level(pos(2, 1, 0)),
            0,
            "weak conductors must not feed adjacent dust"
        );
    }

    #[test]
    fn disconnected_faces_do_not_power() {
        let mut g = PowerGraph::new();
        g.insert(pos(0, 0, 0), producer(15, &[Face::East], Face::Up));
        g.insert(pos(0, 1, 0), RedstoneRole::Consumer { min_power: 1 });
        let state = g.solve();
        assert_eq!(state.level(pos(0, 1, 0)), 0);
        assert!(!state.is_lit(pos(0, 1, 0)));
    }

    #[test]
    fn explicit_wire_links_decay_like_adjacency() {
        let mut g = PowerGraph::new();
        g.insert(pos(0, 0, 0), producer(15, &[Face::East], Face::Up));
        g.insert(pos(1, 0, 0), RedstoneRole::Wire);
        // Non-adjacent step-up wire at (2, 1, 0).
        g.insert(pos(2, 1, 0), RedstoneRole::Wire);
        g.link_wires(pos(1, 0, 0), pos(2, 1, 0));
        let state = g.solve();
        assert_eq!(state.level(pos(1, 0, 0)), 15);
        assert_eq!(state.level(pos(2, 1, 0)), 14);
    }

    #[test]
    fn wire_loop_is_bounded_and_deterministic() {
        let mut g = PowerGraph::new();
        g.insert(pos(0, 0, 0), producer(15, &[Face::East], Face::Up));
        for (x, z) in [(1, 0), (2, 0), (2, 1), (1, 1), (0, 1)] {
            g.insert(pos(x, 0, z), RedstoneRole::Wire);
        }
        let a = g.solve();
        let b = g.solve();
        assert_eq!(a, b);
        assert!(a.levels().all(|(_, v)| v <= 15));
    }

    #[test]
    fn empty_graph_is_zero() {
        let state = PowerGraph::new().solve();
        assert_eq!(state, PowerState::default());
    }

    #[test]
    fn repeater_one_redstone_tick_outputs_full_power_on_c_tick() {
        let mut r = Repeater::new(1).unwrap();
        assert_eq!(r.output(), 0);
        assert_eq!(r.tick(1, 15), None, "P-tick samples input");
        assert_eq!(r.tick(2, 15), Some(15), "C-tick writes output");
        assert_eq!(r.output(), 15);
    }

    #[test]
    fn repeater_weak_input_is_boosted_to_fifteen() {
        let mut r = Repeater::new(2).unwrap();
        r.tick(1, 1);
        assert_eq!(r.tick(4, 1), Some(15));
    }

    #[test]
    fn repeater_delay_four_redstone_ticks_is_eight_game_ticks() {
        let mut r = Repeater::new(4).unwrap();
        assert_eq!(r.delay_redstone_ticks(), 4);
        r.tick(1, 15);
        for tick in 2..8 {
            assert_eq!(r.tick(tick, 15), None, "tick {tick}");
        }
        assert_eq!(r.tick(8, 15), Some(15));
    }

    #[test]
    fn repeater_extends_short_on_pulses_to_the_delay() {
        let mut r = Repeater::new(4).unwrap();
        r.tick(1, 15); // schedule on at 8
        r.tick(3, 0); // input already off; extend on until 16
        assert_eq!(r.tick(8, 0), Some(15));
        assert_eq!(r.output(), 15);
        assert_eq!(r.tick(16, 0), Some(0));
    }

    #[test]
    fn repeater_suppresses_short_off_pulses() {
        let mut r = Repeater::new(4).unwrap();
        r.tick(1, 15);
        assert_eq!(r.tick(8, 15), Some(15));
        r.tick(9, 0); // schedule off at 16
        r.tick(11, 15); // extend off until 24
        assert_eq!(r.tick(15, 15), None);
        assert_eq!(r.tick(16, 15), Some(0));
        assert_eq!(r.tick(24, 15), Some(15));
    }

    #[test]
    fn repeater_rejects_delays_outside_one_to_four() {
        assert!(Repeater::new(0).is_none());
        assert!(Repeater::new(5).is_none());
        assert!(Repeater::new(4).is_some());
    }

    #[test]
    fn repeater_lock_holds_output_and_discards_pending_transitions() {
        let mut r = Repeater::new(1).unwrap();
        r.tick(1, 15);
        assert_eq!(r.tick(2, 15), Some(15));
        assert_eq!(r.tick_with_lock(3, 0, true), None);
        assert_eq!(r.output(), 15);
        for tick in 4..=10 {
            assert_eq!(r.tick_with_lock(tick, 0, true), None);
            assert_eq!(r.output(), 15);
        }
        // Unlock: next P-tick samples the low input, C-tick writes off.
        assert_eq!(r.tick_with_lock(11, 0, false), None);
        assert_eq!(r.tick_with_lock(12, 0, false), Some(0));
    }

    #[test]
    fn lock_before_a_pending_output_cancels_it() {
        let mut r = Repeater::new(4).unwrap();
        r.tick(1, 15); // scheduled for tick 8
        assert_eq!(r.tick_with_lock(3, 15, true), None);
        assert_eq!(r.tick_with_lock(8, 15, true), None);
        assert_eq!(r.output(), 0);
        assert_eq!(r.pending_transitions(), 0);
    }

    #[test]
    fn all_component_snapshots_roundtrip_pending_state() {
        let mut repeater = Repeater::new(4).unwrap();
        repeater.tick(1, 15);
        let repeater2 = Repeater::from_snapshot(repeater.snapshot()).unwrap();
        assert_eq!(repeater, repeater2);

        let mut torch = RedstoneTorch::new();
        torch.tick(1, true);
        let torch2 = RedstoneTorch::from_snapshot(torch.snapshot());
        assert_eq!(torch, torch2);

        let mut observer = Observer::new(0);
        observer.tick(1, 1);
        let observer2 = Observer::from_snapshot(observer.snapshot());
        assert_eq!(observer, observer2);

        let mut piston = Piston::new();
        piston.tick(1, true);
        let piston2 = Piston::from_snapshot(piston.snapshot());
        assert_eq!(piston, piston2);
    }

    #[test]
    fn piston_extends_and_retracts_after_the_inferred_delay() {
        let mut piston = Piston::new();
        assert_eq!(piston.tick(1, true), None);
        for tick in 2..5 {
            assert_eq!(piston.tick(tick, true), None, "tick {tick}");
        }
        assert_eq!(piston.tick(5, true), Some(true));
        assert_eq!(piston.tick(6, false), None);
        for tick in 7..10 {
            assert_eq!(piston.tick(tick, false), None, "tick {tick}");
        }
        assert_eq!(piston.tick(10, false), Some(false));
    }

    #[test]
    fn torch_burns_out_after_nine_off_events_and_wakes_on_update() {
        let mut torch = RedstoneTorch::new();
        let mut now = 1;
        for _ in 0..9 {
            torch.tick(now, true); // P: schedule off
            torch.tick(now + 1, true); // C: off event
            torch.tick(now + 2, false); // P: schedule on
            torch.tick(now + 3, false); // C: on
            now += 4;
        }
        assert!(torch.is_burned_out());
        assert!(!torch.is_lit());
        assert_eq!(torch.off_event_count(), 9);
        assert_eq!(torch.tick(now, false), None);
        assert!(torch.wake(false));
        assert!(torch.is_lit());
        assert!(!torch.is_burned_out());
        assert_eq!(torch.off_event_count(), 0);
    }

    #[test]
    fn observer_pulses_for_one_redstone_tick_on_front_change() {
        let mut observer = Observer::new(0);
        assert_eq!(observer.tick(1, 0), None);
        assert_eq!(observer.tick(2, 1), Some(true));
        assert_eq!(observer.tick(3, 1), None);
        assert_eq!(observer.tick(4, 1), Some(false));
        assert!(!observer.is_powered());
        assert_eq!(observer.tick(5, 0), Some(true));
    }

    #[test]
    fn torch_turns_off_and_on_after_one_redstone_tick() {
        let mut torch = RedstoneTorch::new();
        assert!(torch.is_lit());
        assert_eq!(torch.tick(1, true), None);
        assert_eq!(torch.tick(2, true), Some(false));
        assert!(!torch.is_lit());
        assert_eq!(torch.tick(3, false), None);
        assert_eq!(torch.tick(4, false), Some(true));
        assert!(torch.is_lit());
    }
}
