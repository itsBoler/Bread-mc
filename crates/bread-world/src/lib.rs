//! bread-world — authoritative world state.
//!
//! This crate owns what is *true* about the world: block states per cell,
//! chunk/section storage layout, and the block-state registry. It never sees
//! GPU types, files, or Android. The renderer consumes read-only snapshots
//! produced by `bread-runtime`; it does not mutate this state.

pub mod block;
pub mod chunk;
pub mod section;
pub mod world;

mod error;
pub use block::{BlockStateDef, StateId, StateRegistry};
pub use chunk::Chunk;
pub use error::WorldError;
pub use section::{Section, SectionDelta};
pub use world::World;
