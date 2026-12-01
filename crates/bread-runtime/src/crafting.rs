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

/// A shaped recipe: an exact 3×3 pattern (row-major) of ingredients.
/// `None` cells must be empty. BREAD-defined; no offset shifting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShapedRecipe {
    pub name: String,
    pub pattern: [Option<ItemKind>; GRID_SLOTS],
    pub output: ItemStack,
}

impl ShapedRecipe {
    fn matches(&self, grid: &CraftingGrid) -> bool {
        for (i, want) in self.pattern.iter().enumerate() {
            match (*want, grid.slot(i)) {
                (Some(kind), Some(stack)) if stack.kind == kind => {}
                (None, None) => {}
                _ => return false,
            }
        }
        true
    }

    fn consume(&self, grid: &mut CraftingGrid) {
        for (i, want) in self.pattern.iter().enumerate() {
            if want.is_none() {
                continue;
            }
            if let Some(mut stack) = grid.slot(i) {
                stack.count -= 1;
                grid.set_slot(i, if stack.count == 0 { None } else { Some(stack) });
            }
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct CraftingSystem {
    recipes: Vec<Recipe>,
    shaped: Vec<ShapedRecipe>,
}

impl CraftingSystem {
    pub fn with_recipes(recipes: Vec<Recipe>) -> Self {
        Self {
            recipes,
            shaped: Vec::new(),
        }
    }

    pub fn with_recipes_and_shaped(recipes: Vec<Recipe>, shaped: Vec<ShapedRecipe>) -> Self {
        Self { recipes, shaped }
    }

    pub fn recipes(&self) -> &[Recipe] {
        &self.recipes
    }

    pub fn shaped_recipes(&self) -> &[ShapedRecipe] {
        &self.shaped
    }

    pub fn preview(&self, grid: &CraftingGrid) -> Option<ItemStack> {
        if let Some(recipe) = self.recipes.iter().find(|recipe| recipe.matches(grid)) {
            return Some(recipe.output);
        }
        self.shaped
            .iter()
            .find(|recipe| recipe.matches(grid))
            .map(|recipe| recipe.output)
    }

    /// Craft the first matching recipe (shapeless, then shaped), consuming it.
    pub fn craft(&self, grid: &mut CraftingGrid) -> Option<ItemStack> {
        if let Some(recipe) = self.recipes.iter().find(|recipe| recipe.matches(grid)) {
            let output = recipe.output;
            recipe.consume(grid);
            return Some(output);
        }
        let recipe = self.shaped.iter().find(|recipe| recipe.matches(grid))?;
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

    #[test]
    fn shaped_recipe_matches_exact_pattern() {
        let shaped = ShapedRecipe {
            name: "2 stone vertical -> 2 slabs".into(),
            pattern: [
                Some(ItemKind::Block(block(1))),
                None,
                None,
                Some(ItemKind::Block(block(1))),
                None,
                None,
                None,
                None,
                None,
            ],
            output: ItemStack::block(block(2), 2).unwrap(),
        };
        let system = CraftingSystem::with_recipes_and_shaped(Vec::new(), vec![shaped]);
        // Exact vertical pair matches.
        let mut grid = grid_with(&[(0, 1, 1), (3, 1, 1)]);
        assert_eq!(system.preview(&grid).unwrap().count, 2);
        assert_eq!(system.craft(&mut grid).unwrap().count, 2);
        assert!(grid.slot(0).is_none());
        assert!(grid.slot(3).is_none());
        // Extra stone in an empty cell breaks the exact pattern.
        assert!(
            system
                .preview(&grid_with(&[(0, 1, 1), (3, 1, 1), (8, 1, 1)]))
                .is_none()
        );
        // Wrong ingredient breaks the pattern.
        assert!(
            system
                .preview(&grid_with(&[(0, 1, 1), (3, 2, 1)]))
                .is_none()
        );
    }
}
