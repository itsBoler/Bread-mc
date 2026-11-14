//! Block geometry: box sets for slabs, stairs, walls, fences, plants.
//!
//! Coordinate system: **1/16 voxel units** relative to the block cell
//! (Bedrock's own unit system). The mesher converts to world units.
//!
//! Evidence (Bedrock Samples v1.26.60.5, `behavior_pack/shapes/*.json`,
//! `minecraft:voxel_shape` format):
//! - `minecraft:wall_up` → post box (4,0,4)-(12,16,12).
//! - `minecraft:wall_north_low` → arm box (5,0,0)-(11,14,11): 6/16 wide,
//!   reaching 11/16 into the cell (so adjacent arms meet exactly), 14/16 tall.
//! - `minecraft:wall_north_tall` → same arm at full height (0..16).
//! - `minecraft:wall_east_low` → arm (5,0,5)-(16,14,11) (mirrored per side).
//! - `minecraft:slab_type_top` → (0,8,0)-(16,16,16); bottom is the mirror.
//! - `minecraft:fence` → post (6,0,6)-(10,16,10).
//!
//! Not covered by the samples (INFERRED, documented in
//! docs/decisions/block-geometry.md): stair box layouts, wall/fence
//! *connection* state derivation, and the plant cross. Stair shapes ship with
//! no sample geometry, so their coordinates follow the standard voxel stair
//! model and are labelled INFERRED until a reference capture confirms them.

/// Axis-aligned box in 1/16 voxel units, relative to the block cell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapeBox {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl ShapeBox {
    pub const fn new(min: [f32; 3], max: [f32; 3]) -> Self {
        Self { min, max }
    }

    /// Width/height/depth in 1/16 units.
    pub fn size(&self) -> [f32; 3] {
        [
            self.max[0] - self.min[0],
            self.max[1] - self.min[1],
            self.max[2] - self.min[2],
        ]
    }
}

/// Cardinal directions, ordered north(-Z), south(+Z), east(+X), west(-X).
pub const DIRECTIONS: [Direction; 4] = [
    Direction::North,
    Direction::South,
    Direction::East,
    Direction::West,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    North,
    South,
    East,
    West,
}

impl Direction {
    pub fn offset(self) -> [i32; 3] {
        match self {
            Direction::North => [0, 0, -1],
            Direction::South => [0, 0, 1],
            Direction::East => [1, 0, 0],
            Direction::West => [-1, 0, 0],
        }
    }

    /// Arm box for a wall reaching toward this direction.
    /// Post footprint is 4..12 on both horizontal axes; arms are 6/16 wide
    /// (5..11) and reach 11/16 into the cell so neighbouring arms meet.
    fn wall_arm(self, tall: bool) -> ShapeBox {
        let height = if tall { 16.0 } else { 14.0 };
        match self {
            Direction::North => ShapeBox::new([5.0, 0.0, 0.0], [11.0, height, 11.0]),
            Direction::South => ShapeBox::new([5.0, 0.0, 5.0], [11.0, height, 16.0]),
            Direction::East => ShapeBox::new([5.0, 0.0, 5.0], [16.0, height, 11.0]),
            Direction::West => ShapeBox::new([0.0, 0.0, 5.0], [11.0, height, 11.0]),
        }
    }

    /// Fence rail box toward this direction: post is 6..10; rails are 4/16
    /// thick (6..10) reaching the cell edge.
    fn fence_arm(self) -> ShapeBox {
        match self {
            Direction::North => ShapeBox::new([6.0, 6.0, 0.0], [10.0, 10.0, 6.0]),
            Direction::South => ShapeBox::new([6.0, 6.0, 10.0], [10.0, 10.0, 16.0]),
            Direction::East => ShapeBox::new([10.0, 6.0, 6.0], [16.0, 10.0, 10.0]),
            Direction::West => ShapeBox::new([0.0, 6.0, 6.0], [6.0, 10.0, 10.0]),
        }
    }
}

/// Wall post box — evidence: `minecraft:wall_up`.
pub const WALL_POST: ShapeBox = ShapeBox::new([4.0, 0.0, 4.0], [12.0, 16.0, 12.0]);

/// Fence post box — evidence: `minecraft:fence`.
pub const FENCE_POST: ShapeBox = ShapeBox::new([6.0, 0.0, 6.0], [10.0, 16.0, 10.0]);

/// Half slab (bottom) — evidence: `minecraft:slab_type_top` mirrored.
pub const SLAB_BOTTOM: ShapeBox = ShapeBox::new([0.0, 0.0, 0.0], [16.0, 8.0, 16.0]);

/// Half slab (top) — evidence: `minecraft:slab_type_top`.
pub const SLAB_TOP: ShapeBox = ShapeBox::new([0.0, 8.0, 0.0], [16.0, 16.0, 16.0]);

/// Wall connection state derived from the neighbourhood.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WallConnections {
    /// Arms per direction; `tall` = the arm reaches full height (neighbour
    /// is a full solid block), otherwise the arm is 14/16 tall.
    pub arms: [Option<bool>; 4],
}

impl WallConnections {
    pub fn connected(&self, dir: Direction) -> bool {
        self.arms[dir_index(dir)].is_some()
    }

    pub fn set(&mut self, dir: Direction, tall: bool) {
        self.arms[dir_index(dir)] = Some(tall);
    }

    pub fn count(&self) -> usize {
        self.arms.iter().filter(|a| a.is_some()).count()
    }

    /// A post is rendered unless the wall continues in a straight line
    /// (two opposite connections of the same height) — matches vanilla's
    /// visual behaviour where a run of walls shows posts only at the ends.
    pub fn renders_post(&self) -> bool {
        if self.count() == 2 {
            let n = self.arms[dir_index(Direction::North)];
            let s = self.arms[dir_index(Direction::South)];
            let e = self.arms[dir_index(Direction::East)];
            let w = self.arms[dir_index(Direction::West)];
            if let (Some(n), Some(s)) = (n, s) {
                return !(n == s);
            }
            if let (Some(e), Some(w)) = (e, w) {
                return !(e == w);
            }
            return true;
        }
        true
    }
}

fn dir_index(dir: Direction) -> usize {
    match dir {
        Direction::North => 0,
        Direction::South => 1,
        Direction::East => 2,
        Direction::West => 3,
    }
}

/// Fence connection state derived from the neighbourhood.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FenceConnections {
    pub arms: [bool; 4],
}

impl FenceConnections {
    pub fn set(&mut self, dir: Direction, connected: bool) {
        self.arms[dir_index(dir)] = connected;
    }

    pub fn connected(&self, dir: Direction) -> bool {
        self.arms[dir_index(dir)]
    }
}

/// Box set for a wall with the given connections.
pub fn wall_boxes(connections: &WallConnections) -> Vec<ShapeBox> {
    let mut boxes = Vec::new();
    if connections.renders_post() {
        boxes.push(WALL_POST);
    }
    for dir in DIRECTIONS {
        if let Some(tall) = connections.arms[dir_index(dir)] {
            boxes.push(dir.wall_arm(tall));
        }
    }
    boxes
}

/// Box set for a fence with the given connections.
pub fn fence_boxes(connections: &FenceConnections) -> Vec<ShapeBox> {
    let mut boxes = vec![FENCE_POST];
    for dir in DIRECTIONS {
        if connections.connected(dir) {
            boxes.push(dir.fence_arm());
        }
    }
    boxes
}

/// Stair geometry (INFERRED — the samples ship no stair shapes).
///
/// Model: the lower half is a full-footprint slab and the upper half carries
/// the step:
/// - straight: the step covers the half of the cell the stair ascends toward,
/// - inner corner: the step covers three quarters (the ascending half plus the
///   quarter that joins the second leg),
/// - outer corner: the step covers a single quarter (the corner piece).
///
/// `half = Top` mirrors the shape vertically (upside-down stairs).
/// **Evidence class: INFERRED** — the Bedrock Samples contain no stair voxel
/// shapes, so these coordinates follow the standard voxel stair model and must
/// be validated against a live reference before any parity claim.
pub fn stair_boxes(
    dir: bread_resources::StairDir,
    half: bread_resources::VerticalHalf,
    corner: bread_resources::StairCorner,
) -> Vec<ShapeBox> {
    use bread_resources::{StairCorner, StairDir, VerticalHalf};

    // Vertical placement: the base slab occupies the opposite half of the step.
    let (base_y0, base_y1) = match half {
        VerticalHalf::Bottom => (0.0, 8.0),
        VerticalHalf::Top => (8.0, 16.0),
    };
    let (step_y0, step_y1) = match half {
        VerticalHalf::Bottom => (8.0, 16.0),
        VerticalHalf::Top => (0.0, 8.0),
    };

    let mut boxes = vec![ShapeBox::new([0.0, base_y0, 0.0], [16.0, base_y1, 16.0])];

    // The half of the cell the stair ascends toward.
    let ascending = match dir {
        StairDir::North => ShapeBox::new([0.0, 0.0, 0.0], [16.0, 16.0, 8.0]),
        StairDir::South => ShapeBox::new([0.0, 0.0, 8.0], [16.0, 16.0, 16.0]),
        StairDir::East => ShapeBox::new([8.0, 0.0, 0.0], [16.0, 16.0, 16.0]),
        StairDir::West => ShapeBox::new([0.0, 0.0, 0.0], [8.0, 16.0, 16.0]),
    };

    match corner {
        StairCorner::None => boxes.push(ShapeBox::new(
            [ascending.min[0], step_y0, ascending.min[2]],
            [ascending.max[0], step_y1, ascending.max[2]],
        )),
        StairCorner::InnerLeft | StairCorner::InnerRight => {
            // Three quarters: the ascending half plus the joining quarter.
            boxes.push(ShapeBox::new(
                [ascending.min[0], step_y0, ascending.min[2]],
                [ascending.max[0], step_y1, ascending.max[2]],
            ));
            let (qx0, qx1, qz0, qz1) = corner_quarter(dir, corner);
            boxes.push(ShapeBox::new([qx0, step_y0, qz0], [qx1, step_y1, qz1]));
        }
        StairCorner::OuterLeft | StairCorner::OuterRight => {
            // A single quarter: the corner piece only.
            let (qx0, qx1, qz0, qz1) = corner_quarter(dir, corner);
            boxes.push(ShapeBox::new([qx0, step_y0, qz0], [qx1, step_y1, qz1]));
        }
    }
    boxes
}

/// The quarter contributed by a corner stair, in cell space.
/// Inner corners add the quarter beside the ascending half; outer corners are
/// that quarter alone.
fn corner_quarter(
    dir: bread_resources::StairDir,
    corner: bread_resources::StairCorner,
) -> (f32, f32, f32, f32) {
    use bread_resources::{StairCorner, StairDir};
    match (dir, corner) {
        (_, StairCorner::None) => (0.0, 0.0, 0.0, 0.0),
        // Inner corner: the quarter beyond the ascending half, on the left
        // (counter-clockwise) or right of the ascending direction.
        (StairDir::North, StairCorner::InnerLeft) => (0.0, 8.0, 8.0, 16.0),
        (StairDir::North, StairCorner::InnerRight) => (8.0, 16.0, 8.0, 16.0),
        (StairDir::South, StairCorner::InnerLeft) => (0.0, 8.0, 0.0, 8.0),
        (StairDir::South, StairCorner::InnerRight) => (8.0, 16.0, 0.0, 8.0),
        (StairDir::East, StairCorner::InnerLeft) => (0.0, 8.0, 0.0, 8.0),
        (StairDir::East, StairCorner::InnerRight) => (0.0, 8.0, 8.0, 16.0),
        (StairDir::West, StairCorner::InnerLeft) => (8.0, 16.0, 8.0, 16.0),
        (StairDir::West, StairCorner::InnerRight) => (8.0, 16.0, 0.0, 8.0),
        // Outer corner: the corner piece alone.
        (StairDir::North, StairCorner::OuterLeft) => (0.0, 8.0, 0.0, 8.0),
        (StairDir::North, StairCorner::OuterRight) => (8.0, 16.0, 0.0, 8.0),
        (StairDir::South, StairCorner::OuterLeft) => (0.0, 8.0, 8.0, 16.0),
        (StairDir::South, StairCorner::OuterRight) => (8.0, 16.0, 8.0, 16.0),
        (StairDir::East, StairCorner::OuterLeft) => (8.0, 16.0, 0.0, 8.0),
        (StairDir::East, StairCorner::OuterRight) => (8.0, 16.0, 8.0, 16.0),
        (StairDir::West, StairCorner::OuterLeft) => (0.0, 8.0, 8.0, 16.0),
        (StairDir::West, StairCorner::OuterRight) => (0.0, 8.0, 0.0, 8.0),
    }
}

/// Plant cross: two diagonal double-sided quads. Returned as corner
/// positions (x0,z0)-(x1,z1) pairs; the renderer builds the quads.
pub fn plant_cross_corners() -> [[[f32; 3]; 4]; 2] {
    let h = 16.0;
    [
        [
            [0.0, 0.0, 0.0],
            [16.0, 0.0, 16.0],
            [16.0, h, 16.0],
            [0.0, h, 0.0],
        ],
        [
            [16.0, 0.0, 0.0],
            [0.0, 0.0, 16.0],
            [0.0, h, 16.0],
            [16.0, h, 0.0],
        ],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wall_post_matches_sample_evidence() {
        // minecraft:wall_up -> (4,0,4)-(12,16,12)
        assert_eq!(WALL_POST.min, [4.0, 0.0, 4.0]);
        assert_eq!(WALL_POST.max, [12.0, 16.0, 12.0]);
    }

    #[test]
    fn north_arm_matches_sample_evidence() {
        // minecraft:wall_north_low -> (5,0,0)-(11,14,11)
        let arm = Direction::North.wall_arm(false);
        assert_eq!(arm.min, [5.0, 0.0, 0.0]);
        assert_eq!(arm.max, [11.0, 14.0, 11.0]);
        // minecraft:wall_north_tall -> height 16
        assert_eq!(Direction::North.wall_arm(true).max[1], 16.0);
        // minecraft:wall_east_low -> (5,0,5)-(16,14,11)
        let east = Direction::East.wall_arm(false);
        assert_eq!(east.min, [5.0, 0.0, 5.0]);
        assert_eq!(east.max, [16.0, 14.0, 11.0]);
    }

    #[test]
    fn wall_arms_match_the_sample_reach() {
        // Evidence (samples): north arm (5,0,0)-(11,14,11); south arm
        // (5,0,5)-(11,14,16); east arm (5,0,5)-(16,14,11); west arm
        // (0,0,5)-(11,14,11).
        let n = Direction::North.wall_arm(false);
        let s = Direction::South.wall_arm(false);
        let e = Direction::East.wall_arm(false);
        let w = Direction::West.wall_arm(false);
        assert_eq!((n.min, n.max), ([5.0, 0.0, 0.0], [11.0, 14.0, 11.0]));
        assert_eq!((s.min, s.max), ([5.0, 0.0, 5.0], [11.0, 14.0, 16.0]));
        assert_eq!((e.min, e.max), ([5.0, 0.0, 5.0], [16.0, 14.0, 11.0]));
        assert_eq!((w.min, w.max), ([0.0, 0.0, 5.0], [11.0, 14.0, 11.0]));
    }

    #[test]
    fn post_hidden_in_straight_run_but_shown_at_ends() {
        let mut c = WallConnections::default();
        c.set(Direction::North, false);
        c.set(Direction::South, false);
        assert!(!c.renders_post(), "straight wall run has no post");
        let boxes = wall_boxes(&c);
        assert_eq!(boxes.len(), 2, "only the two arms");

        let mut end = WallConnections::default();
        end.set(Direction::North, false);
        assert!(end.renders_post(), "wall end keeps its post");
        assert_eq!(wall_boxes(&end).len(), 2);
    }

    #[test]
    fn slab_boxes_match_sample_evidence() {
        assert_eq!(SLAB_TOP.min, [0.0, 8.0, 0.0]);
        assert_eq!(SLAB_TOP.max, [16.0, 16.0, 16.0]);
        assert_eq!(SLAB_BOTTOM.min, [0.0, 0.0, 0.0]);
        assert_eq!(SLAB_BOTTOM.max, [16.0, 8.0, 16.0]);
    }

    #[test]
    fn stair_has_two_boxes_and_flips_when_upside_down() {
        use bread_resources::{StairCorner, StairDir, VerticalHalf};
        let straight = stair_boxes(StairDir::North, VerticalHalf::Bottom, StairCorner::None);
        assert_eq!(straight.len(), 2);
        let flipped = stair_boxes(StairDir::North, VerticalHalf::Top, StairCorner::None);
        assert_eq!(
            flipped[0].min[1], 8.0,
            "upside-down stair's base is the upper half"
        );
        let corner = stair_boxes(
            StairDir::North,
            VerticalHalf::Bottom,
            StairCorner::InnerLeft,
        );
        assert_eq!(corner.len(), 3, "corner stair adds a quarter box");
    }

    #[test]
    fn stair_orientation_moves_the_upper_box() {
        use bread_resources::{StairCorner, StairDir, VerticalHalf};
        let north = stair_boxes(StairDir::North, VerticalHalf::Bottom, StairCorner::None);
        let east = stair_boxes(StairDir::East, VerticalHalf::Bottom, StairCorner::None);
        assert_eq!(
            north[1].max[2], 8.0,
            "north stair's upper box is on the north half"
        );
        assert_eq!(
            east[1].min[0], 8.0,
            "east stair's upper box is on the east half"
        );
    }

    #[test]
    fn fence_post_and_arm_follow_the_samples() {
        assert_eq!(FENCE_POST.min, [6.0, 0.0, 6.0]);
        assert_eq!(FENCE_POST.max, [10.0, 16.0, 10.0]);
        let mut c = FenceConnections::default();
        c.set(Direction::North, true);
        let boxes = fence_boxes(&c);
        assert_eq!(boxes.len(), 2, "post + one arm");
    }
}
