//! bread-world — authoritative world state.
//!
//! This crate owns what is *true* about the world: block states per cell,
//! chunk/section storage layout, and the block-state registry. It never sees
//! GPU types, files, or Android. The renderer consumes read-only snapshots
//! produced by `bread-runtime`; it does not mutate this state.
//!
//! `fixture_world` builds BREAD's shared fixture world (test/demo content).

pub mod biome;
pub mod block;
pub mod chunk;
pub mod entity;
pub mod fixture_world;
pub mod item_entity;
pub mod light;
pub mod section;
pub mod snapshot;
pub mod streaming;
pub mod terrain;
pub mod world;

mod error;
pub use biome::{BiomeId, BiomeRegistry};
pub use block::{BlockStateDef, StateId, StateRegistry};
pub use chunk::Chunk;
pub use entity::{Entity, EntityId, EntityStore};
pub use error::WorldError;
pub use fixture_world::{
    FIXTURE_BLOCK_NAMES, build_fixture_world, fixture_registry, fixture_state,
};
pub use item_entity::{ItemEntity, ItemEntityStore, MAX_ITEM_ENTITIES};
pub use light::{
    LightSection, LightStore, SkyLightStore, recompute_region, recompute_skylight_region,
};
pub use section::{Section, SectionDelta};
pub use snapshot::{WorldSnapshot, decode_world, encode_world, encode_world_with_entities};
pub use streaming::{ChunkStreamer, StreamConfig, StreamDelta};
pub use terrain::{GeneratedChunk, TerrainConfig, TerrainGenerator};
pub use world::World;
