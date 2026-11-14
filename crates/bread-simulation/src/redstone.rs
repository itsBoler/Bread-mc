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
}

impl PowerGraph {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, pos: BlockPos, role: RedstoneRole) {
        self.nodes.insert(pos, role);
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
}
