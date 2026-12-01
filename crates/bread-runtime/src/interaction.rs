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

/// Maximum stack size.
pub const MAX_STACK: u8 = 64;

/// Tool families supported by the first tool slice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ToolKind {
    Pickaxe,
    Axe,
    Shovel,
}

/// Tool material tier. Durability/speed values are BREAD-defined/community
/// approximations, not a Bedrock parity claim.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ToolTier {
    Wood,
    Stone,
    Iron,
    Diamond,
}

impl ToolTier {
    pub fn max_durability(self) -> u16 {
        match self {
            Self::Wood => 60,
            Self::Stone => 132,
            Self::Iron => 251,
            Self::Diamond => 1562,
        }
    }

    pub fn speed_multiplier(self) -> f32 {
        match self {
            Self::Wood => 2.0,
            Self::Stone => 4.0,
            Self::Iron => 6.0,
            Self::Diamond => 8.0,
        }
    }

    pub fn rank(self) -> u8 {
        match self {
            Self::Wood => 0,
            Self::Stone => 1,
            Self::Iron => 2,
            Self::Diamond => 3,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ToolStack {
    pub kind: ToolKind,
    pub tier: ToolTier,
    pub durability: u16,
}

impl ToolStack {
    pub fn new(kind: ToolKind, tier: ToolTier) -> Self {
        Self {
            kind,
            tier,
            durability: tier.max_durability(),
        }
    }

    pub fn max_durability(&self) -> u16 {
        self.tier.max_durability()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ItemKind {
    Block(StateId),
    Tool(ToolStack),
}

impl ItemKind {
    pub fn as_block(self) -> Option<StateId> {
        match self {
            Self::Block(state) => Some(state),
            Self::Tool(_) => None,
        }
    }

    pub fn tool(self) -> Option<ToolStack> {
        match self {
            Self::Tool(tool) => Some(tool),
            Self::Block(_) => None,
        }
    }

    fn max_stack(self) -> u8 {
        match self {
            Self::Block(_) => MAX_STACK,
            Self::Tool(_) => 1,
        }
    }
}

/// One hotbar item stack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemStack {
    pub kind: ItemKind,
    pub count: u8,
}

impl ItemStack {
    /// Block-item constructor (compatibility with earlier slices).
    pub fn new(state: StateId, count: u8) -> Option<Self> {
        Self::block(state, count)
    }

    pub fn block(state: StateId, count: u8) -> Option<Self> {
        (count > 0).then_some(Self {
            kind: ItemKind::Block(state),
            count: count.min(MAX_STACK),
        })
    }

    pub fn tool(kind: ToolKind, tier: ToolTier) -> Self {
        Self {
            kind: ItemKind::Tool(ToolStack::new(kind, tier)),
            count: 1,
        }
    }

    pub fn state(&self) -> Option<StateId> {
        self.kind.as_block()
    }

    pub fn tool_stack(&self) -> Option<ToolStack> {
        self.kind.tool()
    }
}

/// Nine-slot hotbar with item stacks and one selected slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inventory {
    slots: [Option<ItemStack>; HOTBAR_SLOTS],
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
    /// Compatibility constructor: one item per non-empty slot.
    pub fn with_slots(slots: [Option<StateId>; HOTBAR_SLOTS]) -> Self {
        Self {
            slots: slots.map(|s| s.and_then(|state| ItemStack::new(state, 1))),
            selected: 0,
        }
    }

    pub fn with_stacks(slots: [Option<(StateId, u8)>; HOTBAR_SLOTS]) -> Self {
        Self {
            slots: slots.map(|s| s.and_then(|(state, count)| ItemStack::new(state, count))),
            selected: 0,
        }
    }

    pub fn with_items(slots: [Option<ItemStack>; HOTBAR_SLOTS]) -> Self {
        Self { slots, selected: 0 }
    }

    pub fn selected_index(&self) -> usize {
        self.selected
    }

    /// Selected block-item state (tools return `None`).
    pub fn selected_item(&self) -> Option<StateId> {
        self.slots[self.selected].and_then(|s| s.state())
    }

    pub fn selected_kind(&self) -> Option<ItemKind> {
        self.slots[self.selected].map(|s| s.kind)
    }

    pub fn selected_tool(&self) -> Option<ToolStack> {
        self.slots[self.selected].and_then(|s| s.tool_stack())
    }

    pub fn selected_stack(&self) -> Option<ItemStack> {
        self.slots[self.selected]
    }

    pub fn slot(&self, index: usize) -> Option<StateId> {
        self.slots
            .get(index)
            .and_then(|s| s.and_then(|s| s.state()))
    }

    pub fn slot_stack(&self, index: usize) -> Option<ItemStack> {
        self.slots.get(index).and_then(|s| *s)
    }

    pub fn set_stack(&mut self, index: usize, stack: Option<ItemStack>) -> bool {
        if index >= HOTBAR_SLOTS {
            return false;
        }
        self.slots[index] = stack;
        true
    }

    /// Insert block items, filling matching stacks first and then empty slots
    /// in index order. Returns the leftover count when the hotbar is full.
    pub fn add_item(&mut self, state: StateId, count: u8) -> u8 {
        self.add_units(ItemKind::Block(state), count)
    }

    /// Insert a non-stackable tool into the first empty slot.
    pub fn add_tool(&mut self, tool: ToolStack) -> bool {
        self.add_units(ItemKind::Tool(tool), 1) == 0
    }

    fn add_units(&mut self, kind: ItemKind, mut count: u8) -> u8 {
        let max = kind.max_stack();
        if max > 1 {
            for slot in &mut self.slots {
                if count == 0 {
                    break;
                }
                if let Some(stack) = slot {
                    if stack.kind == kind && stack.count < max {
                        let take = (max - stack.count).min(count);
                        stack.count += take;
                        count -= take;
                    }
                }
            }
        } else {
            count = count.min(1);
        }
        for slot in &mut self.slots {
            if count == 0 {
                break;
            }
            if slot.is_none() {
                let take = count.min(max);
                *slot = Some(ItemStack { kind, count: take });
                count -= take;
            }
        }
        count
    }

    /// Damage the selected tool; removes it when durability reaches zero.
    /// Returns true when a tool was present.
    pub fn damage_selected_tool(&mut self, amount: u16) -> bool {
        let Some(stack) = self.slots[self.selected].as_mut() else {
            return false;
        };
        let ItemKind::Tool(tool) = &mut stack.kind else {
            return false;
        };
        tool.durability = tool.durability.saturating_sub(amount);
        if tool.durability == 0 {
            self.slots[self.selected] = None;
        }
        true
    }

    /// Consume `count` items from the selected stack.
    pub fn consume_selected(&mut self, count: u8) -> bool {
        let Some(stack) = self.slots[self.selected].as_mut() else {
            return false;
        };
        if stack.count < count {
            return false;
        }
        stack.count -= count;
        if stack.count == 0 {
            self.slots[self.selected] = None;
        }
        true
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

/// Result of matching a selected tool against a block requirement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BreakPlan {
    pub seconds: f64,
    pub can_drop: bool,
    pub durability_cost: u16,
    pub correct_tool: bool,
}

/// BREAD-defined tool-dependent break plan. A required tool class/tier that is
/// missing or too weak slows breaking and suppresses the drop. Vanilla
/// break-speed formulas and drop rules are UNKNOWN; this is not a parity claim.
pub fn break_plan(
    hardness: f32,
    required: Option<(ToolKind, u8)>,
    tool: Option<ToolStack>,
) -> BreakPlan {
    let correct_tool = match required {
        None => true,
        Some((kind, tier)) => tool.is_some_and(|t| t.kind == kind && t.tier.rank() >= tier),
    };
    let speed = if required.is_some() && !correct_tool {
        0.25
    } else {
        tool.map(|t| t.tier.speed_multiplier()).unwrap_or(1.0)
    };
    BreakPlan {
        seconds: ((hardness.max(0.0) as f64 * 0.25) / speed as f64).max(0.05),
        can_drop: correct_tool,
        durability_cost: if tool.is_some() { 1 } else { 0 },
        correct_tool,
    }
}

/// Held-break progress for the targeted block.
#[derive(Clone, Debug, Default)]
pub struct MiningProgress {
    target: Option<BlockPos>,
    elapsed: f64,
}

impl MiningProgress {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn target(&self) -> Option<BlockPos> {
        self.target
    }

    /// BREAD-defined break time: `max(0.05s, hardness × 0.25s)`. Bedrock
    /// hardness timing is not published; this is not a parity claim.
    pub fn break_seconds(hardness: f32) -> f64 {
        (hardness.max(0.0) as f64 * 0.25).max(0.05)
    }

    /// Advance progress. Returns true exactly once when the target completes.
    pub fn update(&mut self, target: Option<BlockPos>, hardness: f32, held: bool, dt: f64) -> bool {
        if !held || target.is_none() {
            self.target = None;
            self.elapsed = 0.0;
            return false;
        }
        let target = target.expect("target checked");
        if self.target != Some(target) {
            self.target = Some(target);
            self.elapsed = 0.0;
        }
        if hardness <= 0.0 {
            self.target = None;
            self.elapsed = 0.0;
            return true;
        }
        self.elapsed += dt.max(0.0);
        if self.elapsed >= Self::break_seconds(hardness) {
            self.target = None;
            self.elapsed = 0.0;
            true
        } else {
            false
        }
    }

    /// Same state machine with an explicit break duration (tool-adjusted).
    pub fn update_with_time(
        &mut self,
        target: Option<BlockPos>,
        break_seconds: f64,
        held: bool,
        dt: f64,
    ) -> bool {
        if !held || target.is_none() {
            self.target = None;
            self.elapsed = 0.0;
            return false;
        }
        let target = target.expect("target checked");
        if self.target != Some(target) {
            self.target = Some(target);
            self.elapsed = 0.0;
        }
        self.elapsed += dt.max(0.0);
        if self.elapsed >= break_seconds.max(0.0) {
            self.target = None;
            self.elapsed = 0.0;
            true
        } else {
            false
        }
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

    #[test]
    fn stacks_fill_existing_then_empty_slots_and_keep_leftover() {
        let mut inv = Inventory::with_stacks([
            Some((STONE, 60)),
            None,
            Some((StateId(2), 1)),
            None,
            None,
            None,
            None,
            None,
            None,
        ]);
        assert_eq!(inv.add_item(STONE, 10), 0);
        assert_eq!(inv.slot_stack(0), ItemStack::block(STONE, 64));
        assert_eq!(inv.slot_stack(1), ItemStack::block(STONE, 6));
        assert_eq!(inv.add_item(STONE, 255), 0);
        assert_eq!(inv.slot_stack(1).unwrap().count, 64);
        assert_eq!(inv.slot_stack(6).unwrap().count, 5);
        assert!(inv.slot_stack(7).is_none());
    }

    #[test]
    fn selected_stack_consumes_and_clears_at_zero() {
        let mut inv = Inventory::with_stacks([
            Some((STONE, 2)),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        ]);
        assert_eq!(inv.selected_stack().unwrap().count, 2);
        assert!(inv.consume_selected(1));
        assert_eq!(inv.selected_item(), Some(STONE));
        assert!(inv.consume_selected(1));
        assert_eq!(inv.selected_item(), None);
        assert!(!inv.consume_selected(1));
    }

    #[test]
    fn mining_progress_resets_on_target_change_and_completes_once() {
        let mut mining = MiningProgress::new();
        let a = BlockPos::new(1, 2, 3);
        let b = BlockPos::new(2, 2, 3);
        assert!(!mining.update(Some(a), 1.0, true, 0.1));
        assert!(!mining.update(Some(b), 1.0, true, 0.1));
        assert_eq!(mining.target(), Some(b));
        assert!(!mining.update(Some(b), 1.0, false, 0.1));
        assert_eq!(mining.target(), None);
        assert!(mining.update(Some(a), 0.0, true, 0.0));
        assert_eq!(mining.target(), None);
        assert!(!mining.update(Some(a), 0.0, false, 0.0));
    }

    #[test]
    fn tool_break_plan_matches_requirement_and_tier() {
        let pick = ToolStack::new(ToolKind::Pickaxe, ToolTier::Stone);
        let correct = break_plan(2.0, Some((ToolKind::Pickaxe, 0)), Some(pick));
        assert!(correct.correct_tool);
        assert!(correct.can_drop);
        assert_eq!(correct.durability_cost, 1);
        assert!(correct.seconds < 0.5);

        let weak = ToolStack::new(ToolKind::Pickaxe, ToolTier::Wood);
        let too_weak = break_plan(2.0, Some((ToolKind::Pickaxe, 2)), Some(weak));
        assert!(!too_weak.correct_tool);
        assert!(!too_weak.can_drop);

        let wrong = pressure_plan();
        assert!(!wrong.correct_tool);
        assert!(!wrong.can_drop);
        assert!(wrong.seconds > correct.seconds);

        let hand = break_plan(1.0, None, None);
        assert!(hand.correct_tool);
        assert_eq!(hand.durability_cost, 0);
    }

    fn pressure_plan() -> BreakPlan {
        let axe = ToolStack::new(ToolKind::Axe, ToolTier::Diamond);
        break_plan(2.0, Some((ToolKind::Pickaxe, 0)), Some(axe))
    }

    #[test]
    fn tool_damage_removes_stack_at_zero_durability() {
        let mut inv = Inventory::with_items([
            Some(ItemStack {
                kind: ItemKind::Tool(ToolStack {
                    kind: ToolKind::Pickaxe,
                    tier: ToolTier::Wood,
                    durability: 2,
                }),
                count: 1,
            }),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        ]);
        assert!(inv.selected_tool().is_some());
        assert!(inv.damage_selected_tool(1));
        assert_eq!(inv.selected_tool().unwrap().durability, 1);
        assert!(inv.damage_selected_tool(1));
        assert!(inv.selected_tool().is_none());
        assert!(!inv.damage_selected_tool(1));
    }

    #[test]
    fn mining_time_is_bread_defined_and_positive() {
        assert!(MiningProgress::break_seconds(0.0) >= 0.05);
        assert!(MiningProgress::break_seconds(4.0) > MiningProgress::break_seconds(1.0));
    }
}
