//! Block targeting, break/place and the hotbar model (Phase 7b).
//!
//! Ray traversal is a deterministic voxel DDA. Reach and instant-break
//! behaviour are BREAD-defined; Bedrock's exact reach/hardness timing is
//! **UNKNOWN** and is not claimed here.

use bread_core::grid::BlockPos;
use bread_world::{StateId, World};

/// Default interaction reach in blocks. BREAD-defined approximation.
pub const DEFAULT_REACH: f64 = 5.0;

/// Hotbar slot count.
pub const HOTBAR_SLOTS: usize = 9;

/// Face of the targeted block that the ray entered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitFace {
    Down,
    Up,
    North,
    South,
    West,
    East,
}

/// Result of a successful block raycast.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockHit {
    /// Targeted (existing) block.
    pub block: BlockPos,
    /// Empty cell adjacent to the entered face, where placement goes.
    pub adjacent: BlockPos,
    pub face: HitFace,
    pub distance: f64,
}

/// Axis-aligned voxel traversal from `origin` along `direction`.
///
/// `air` is the world's empty state; every other state is targetable.
pub fn raycast(
    world: &World,
    origin: [f64; 3],
    direction: [f64; 3],
    reach: f64,
    air: StateId,
) -> Option<BlockHit> {
    let len =
        (direction[0] * direction[0] + direction[1] * direction[1] + direction[2] * direction[2])
            .sqrt();
    if !(len.is_finite() && len > 0.0 && reach > 0.0) {
        return None;
    }
    let dir = [direction[0] / len, direction[1] / len, direction[2] / len];

    let mut cell = [
        origin[0].floor() as i32,
        origin[1].floor() as i32,
        origin[2].floor() as i32,
    ];
    let step = [
        if dir[0] > 0.0 {
            1
        } else if dir[0] < 0.0 {
            -1
        } else {
            0
        },
        if dir[1] > 0.0 {
            1
        } else if dir[1] < 0.0 {
            -1
        } else {
            0
        },
        if dir[2] > 0.0 {
            1
        } else if dir[2] < 0.0 {
            -1
        } else {
            0
        },
    ];

    let mut t_max = [f64::INFINITY; 3];
    let mut t_delta = [f64::INFINITY; 3];
    for axis in 0..3 {
        if step[axis] == 0 {
            continue;
        }
        let boundary = if step[axis] > 0 {
            (cell[axis] + 1) as f64
        } else {
            cell[axis] as f64
        };
        t_max[axis] = (boundary - origin[axis]) / dir[axis];
        t_delta[axis] = 1.0 / dir[axis].abs();
    }

    // Skip the origin cell: the eye is inside empty space in normal play.
    for _ in 0..512 {
        let axis = if t_max[0] <= t_max[1] && t_max[0] <= t_max[2] {
            0
        } else if t_max[1] <= t_max[2] {
            1
        } else {
            2
        };
        let distance = t_max[axis];
        if distance > reach {
            return None;
        }
        cell[axis] += step[axis];
        t_max[axis] += t_delta[axis];
        let pos = BlockPos::new(cell[0], cell[1], cell[2]);
        if world.get_block(pos) == air {
            continue;
        }
        let (face, adjacent) = match axis {
            0 if step[0] > 0 => (HitFace::West, BlockPos::new(pos.x - 1, pos.y, pos.z)),
            0 => (HitFace::East, BlockPos::new(pos.x + 1, pos.y, pos.z)),
            1 if step[1] > 0 => (HitFace::Down, BlockPos::new(pos.x, pos.y - 1, pos.z)),
            1 => (HitFace::Up, BlockPos::new(pos.x, pos.y + 1, pos.z)),
            2 if step[2] > 0 => (HitFace::North, BlockPos::new(pos.x, pos.y, pos.z - 1)),
            _ => (HitFace::South, BlockPos::new(pos.x, pos.y, pos.z + 1)),
        };
        return Some(BlockHit {
            block: pos,
            adjacent,
            face,
            distance,
        });
    }
    None
}

/// Whether a block cell intersects an axis-aligned player hitbox.
pub fn player_intersects_block(player_min: [f64; 3], player_max: [f64; 3], pos: BlockPos) -> bool {
    let block_min = [pos.x as f64, pos.y as f64, pos.z as f64];
    let block_max = [block_min[0] + 1.0, block_min[1] + 1.0, block_min[2] + 1.0];
    (0..3).all(|i| player_min[i] < block_max[i] - 1e-7 && player_max[i] > block_min[i] + 1e-7)
}

/// Placement requires an empty (world-default) cell in this slice.
pub fn is_replaceable(world: &World, pos: BlockPos, air: StateId) -> bool {
    world.get_block(pos) == air
}

/// Nine-slot hotbar with one selected slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inventory {
    slots: [Option<StateId>; HOTBAR_SLOTS],
    selected: usize,
}

impl Default for Inventory {
    fn default() -> Self {
        Self {
            slots: [None; HOTBAR_SLOTS],
            selected: 0,
        }
    }
}

impl Inventory {
    pub fn with_slots(slots: [Option<StateId>; HOTBAR_SLOTS]) -> Self {
        Self { slots, selected: 0 }
    }

    pub fn selected_index(&self) -> usize {
        self.selected
    }

    pub fn selected_item(&self) -> Option<StateId> {
        self.slots[self.selected]
    }

    pub fn slot(&self, index: usize) -> Option<StateId> {
        self.slots.get(index).copied().flatten()
    }

    pub fn select(&mut self, index: usize) -> bool {
        if index >= HOTBAR_SLOTS {
            return false;
        }
        self.selected = index;
        true
    }

    /// Select the next non-empty slot, wrapping. Returns the new index.
    pub fn select_next(&mut self) -> usize {
        for offset in 1..=HOTBAR_SLOTS {
            let index = (self.selected + offset) % HOTBAR_SLOTS;
            if self.slots[index].is_some() {
                self.selected = index;
                break;
            }
        }
        self.selected
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AIR: StateId = StateId(0);
    const STONE: StateId = StateId(1);

    fn world() -> World {
        let mut w = World::new(AIR);
        for x in 0..8 {
            for z in 0..8 {
                w.set_block(BlockPos::new(x, 0, z), STONE).unwrap();
            }
        }
        w.set_block(BlockPos::new(3, 1, 4), STONE).unwrap();
        w
    }

    #[test]
    fn ray_hits_west_face_and_reports_placement_cell() {
        let w = world();
        let hit = raycast(&w, [0.5, 1.5, 4.5], [1.0, 0.0, 0.0], DEFAULT_REACH, AIR).unwrap();
        assert_eq!(hit.block, BlockPos::new(3, 1, 4));
        assert_eq!(hit.face, HitFace::West);
        assert_eq!(hit.adjacent, BlockPos::new(2, 1, 4));
        assert!((hit.distance - 2.5).abs() < 1e-9);
    }

    #[test]
    fn downward_ray_hits_top_face() {
        let w = world();
        let hit = raycast(&w, [2.5, 4.0, 2.5], [0.0, -1.0, 0.0], DEFAULT_REACH, AIR).unwrap();
        assert_eq!(hit.block, BlockPos::new(2, 0, 2));
        assert_eq!(hit.face, HitFace::Up);
        assert_eq!(hit.adjacent, BlockPos::new(2, 1, 2));
        assert!((hit.distance - 3.0).abs() < 1e-9);
    }

    #[test]
    fn negative_direction_hits_east_face() {
        let w = world();
        let hit = raycast(&w, [5.0, 1.5, 4.5], [-1.0, 0.0, 0.0], DEFAULT_REACH, AIR).unwrap();
        assert_eq!(hit.block, BlockPos::new(3, 1, 4));
        assert_eq!(hit.face, HitFace::East);
        assert_eq!(hit.adjacent, BlockPos::new(4, 1, 4));
    }

    #[test]
    fn ray_beyond_reach_misses() {
        let w = world();
        let hit = raycast(&w, [0.5, 1.5, 4.5], [1.0, 0.0, 0.0], 1.0, AIR);
        assert!(hit.is_none());
    }

    #[test]
    fn diagonal_ray_is_deterministic_and_hits_a_face() {
        let w = world();
        let a = raycast(&w, [0.5, 1.5, 3.5], [1.0, 0.0, 0.5], DEFAULT_REACH, AIR).unwrap();
        let b = raycast(&w, [0.5, 1.5, 3.5], [1.0, 0.0, 0.5], DEFAULT_REACH, AIR).unwrap();
        assert_eq!(a, b);
        assert!(a.distance <= DEFAULT_REACH);
    }

    #[test]
    fn placement_rejects_occupied_and_player_overlapping_cells() {
        let w = world();
        assert!(is_replaceable(&w, BlockPos::new(1, 1, 1), AIR));
        assert!(!is_replaceable(&w, BlockPos::new(3, 1, 4), AIR));

        let (pmin, pmax) = ([1.7, 1.0, 1.7], [2.3, 2.8, 2.3]);
        assert!(player_intersects_block(pmin, pmax, BlockPos::new(2, 1, 2)));
        assert!(!player_intersects_block(pmin, pmax, BlockPos::new(3, 1, 2)));
        assert!(!player_intersects_block(pmin, pmax, BlockPos::new(2, 0, 2)));
    }

    #[test]
    fn inventory_selection_and_next_non_empty() {
        let mut inv = Inventory::with_slots([
            Some(STONE),
            None,
            Some(StateId(2)),
            None,
            None,
            None,
            None,
            None,
            None,
        ]);
        assert_eq!(inv.selected_item(), Some(STONE));
        assert!(inv.select(2));
        assert_eq!(inv.selected_item(), Some(StateId(2)));
        assert_eq!(inv.select_next(), 0, "wraps to the first non-empty slot");
        assert!(!inv.select(HOTBAR_SLOTS));
        assert_eq!(inv.selected_index(), 0);
        assert_eq!(inv.slot(1), None);
    }
}
