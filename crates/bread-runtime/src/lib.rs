//! bread-runtime — the engine orchestrator.
//!
//! Owns the lifecycle: configuration → logging → (optional) resource loading
//! → world → tick scheduler → diagnostics. Runs headless today so CI and dev
//! machines can prove engine integrity without a GPU. The Android lifecycle
//! enters in Phase 2 as a thin `bread-android` shim above this crate.

pub mod config;
pub mod crafting;
pub mod engine;
pub mod entities;
pub mod entity_render;
pub mod game;
pub mod interaction;
pub mod items;
pub mod placement;
pub mod player;
pub mod player_state;
pub mod redstone;
pub mod simulation_state;
pub mod touch;
pub mod vanilla_redstone;

mod error;
pub use crafting::{CraftingGrid, CraftingSystem, GRID_SLOTS, Recipe, ShapedRecipe};
pub use engine::Engine;
pub use entity_render::{EntityLike, EntityModel, EntityModelRegistry, build_instances};
pub use error::RuntimeError;
pub use interaction::{
    BlockHit, BreakPlan, DEFAULT_REACH, HOTBAR_SLOTS, HitFace, Inventory, ItemKind, ItemStack,
    MAX_STACK, MiningProgress, ToolKind, ToolStack, ToolTier, break_plan, is_replaceable,
    player_intersects_block, raycast,
};
pub use items::{ItemEvent, ItemsConfig, item_summary, spawn_block_drop, tick_items};
pub use placement::{facing_from_yaw, oriented_fixture_name, oriented_state_name};
pub use player::{
    PLAYER_TICK_SECONDS, Player, PlayerConfig, PlayerController, PlayerInput, PlayerTickResult,
    build_collision_table,
};
pub use player_state::{PlayerStateError, SavedPlayer, decode_player_state, encode_player_state};
pub use redstone::RedstoneSystem;
pub use simulation_state::{
    SimulationSnapshot, SimulationStateError, decode_simulation, encode_simulation,
    unwrap_container, wrap,
};
pub use touch::TouchInput;
pub use vanilla_redstone::{VanillaWireStates, VanillaWireSystem};
