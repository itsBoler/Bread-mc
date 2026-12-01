//! Deterministic shapeless crafting (Phase 7i).
//!
//! BREAD-defined recipes and grid; exact Bedrock recipe/UI behavior is UNKNOWN.
//! Recipes are matched by ingredient multiset, independent of grid position.

use std::collections::BTreeMap;

use crate::interaction::{Inventory, ItemKind, ItemStack};

pub const GRID_SLOTS: usize = 9;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CraftingGrid {
    slots: [Option<ItemStack>; GRID_SLOTS],
}

impl CraftingGrid {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn slot(&self, index: usize) -> Option<ItemStack> {
        self.slots.get(index).copied().flatten()
    }

    pub fn set_slot(&mut self, index: usize, stack: Option<ItemStack>) -> bool {
        if index >= GRID_SLOTS {
            return false;
        }
        self.slots[index] = stack;
        true
    }

    pub fn clear(&mut self) {
        self.slots = [None; GRID_SLOTS];
    }

    fn ingredient_counts(&self) -> BTreeMap<ItemKind, u32> {
        let mut counts = BTreeMap::new();
        for slot in self.slots.iter().flatten() {
            *counts.entry(slot.kind).or_insert(0) += u32::from(slot.count);
        }
        counts
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recipe {
    pub name: String,
    pub ingredients: Vec<ItemKind>,
    pub output: ItemStack,
}

impl Recipe {
    fn matches(&self, grid: &CraftingGrid) -> bool {
        let mut available = grid.ingredient_counts();
        for ingredient in &self.ingredients {
            let Some(count) = available.get_mut(ingredient) else {
                return false;
            };
            if *count == 0 {
                return false;
            }
            *count -= 1;
        }
        available.values().all(|count| *count == 0)
    }

    fn consume(&self, grid: &mut CraftingGrid) {
        for ingredient in &self.ingredients {
            for slot in &mut grid.slots {
                if let Some(stack) = slot {
                    if stack.kind == *ingredient {
                        stack.count -= 1;
                        if stack.count == 0 {
                            *slot = None;
                        }
                        break;
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct CraftingSystem {
    recipes: Vec<Recipe>,
}

impl CraftingSystem {
    pub fn with_recipes(recipes: Vec<Recipe>) -> Self {
        Self { recipes }
    }

    pub fn recipes(&self) -> &[Recipe] {
        &self.recipes
    }

    pub fn preview(&self, grid: &CraftingGrid) -> Option<ItemStack> {
        self.recipes
            .iter()
            .find(|recipe| recipe.matches(grid))
            .map(|recipe| recipe.output)
    }

    /// Craft the first matching recipe, consuming its ingredients.
    pub fn craft(&self, grid: &mut CraftingGrid) -> Option<ItemStack> {
        let recipe = self.recipes.iter().find(|recipe| recipe.matches(grid))?;
        let output = recipe.output;
        recipe.consume(grid);
        Some(output)
    }

    /// Add a crafted output to the inventory, returning leftovers.
    pub fn add_output(inventory: &mut Inventory, output: ItemStack) -> u8 {
        match output.kind {
            ItemKind::Block(state) => inventory.add_item(state, output.count),
            ItemKind::Tool(tool) => {
                if output.count == 1 && inventory.add_tool(tool) {
                    0
                } else {
                    output.count
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interaction::{MAX_STACK, ToolKind, ToolTier};
    use bread_world::StateId;

    fn block(id: u16) -> StateId {
        StateId(id)
    }

    fn recipe() -> Recipe {
        Recipe {
            name: "3 stone -> 6 slabs".into(),
            ingredients: vec![
                ItemKind::Block(block(1)),
                ItemKind::Block(block(1)),
                ItemKind::Block(block(1)),
            ],
            output: ItemStack::block(block(2), 6).unwrap(),
        }
    }

    fn grid_with(items: &[(usize, u16, u8)]) -> CraftingGrid {
        let mut grid = CraftingGrid::new();
        for (slot, state, count) in items {
            grid.set_slot(*slot, ItemStack::block(block(*state), *count));
        }
        grid
    }

    #[test]
    fn recipe_matches_by_multiset_not_position() {
        let system = CraftingSystem::with_recipes(vec![recipe()]);
        let grid = grid_with(&[(0, 1, 1), (4, 1, 1), (8, 1, 1)]);
        assert_eq!(system.preview(&grid).unwrap().count, 6);
        let mut grid = grid;
        let output = system.craft(&mut grid).unwrap();
        assert_eq!(output.count, 6);
        assert!(grid.slot(0).is_none());
        assert!(grid.slot(4).is_none());
        assert!(grid.slot(8).is_none());
    }

    #[test]
    fn recipe_rejects_wrong_ingredients_or_counts() {
        let system = CraftingSystem::with_recipes(vec![recipe()]);
        assert!(
            system
                .preview(&grid_with(&[(0, 1, 1), (1, 1, 1)]))
                .is_none()
        );
        assert!(
            system
                .preview(&grid_with(&[(0, 1, 3), (1, 1, 1)]))
                .is_none()
        );
        assert!(
            system
                .preview(&grid_with(&[(0, 1, 1), (1, 2, 1), (2, 1, 1)]))
                .is_none()
        );
    }

    #[test]
    fn output_add_respects_stack_limit_and_tools() {
        let mut inventory = Inventory::default();
        let leftover =
            CraftingSystem::add_output(&mut inventory, ItemStack::block(block(1), 64).unwrap());
        assert_eq!(leftover, 0);
        let leftover =
            CraftingSystem::add_output(&mut inventory, ItemStack::block(block(1), 1).unwrap());
        assert_eq!(leftover, 0);
        assert_eq!(inventory.slot(1), Some(block(1)));
        assert_eq!(
            CraftingSystem::add_output(
                &mut inventory,
                ItemStack::tool(ToolKind::Pickaxe, ToolTier::Wood)
            ),
            0
        );
        assert!(inventory.slot_stack(2).is_some());
    }

    #[test]
    fn max_stack_constant_is_respected() {
        assert_eq!(MAX_STACK, 64);
    }
}
