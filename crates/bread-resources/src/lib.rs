//! bread-resources — resource pack loading and validation.
//!
//! Produces GPU-ready *descriptions* (atlas metadata, texture mappings), never
//! GPU objects and never redistributed Mojang content. All parsing is
//! JSONC-tolerant: vanilla Bedrock files carry `//` and `/* */` comments
//! (254 of 9,022 files in the 1.26.60.5 samples are comment-bearing).
//!
//! Licensing: packs loaded here may be used for local development and testing.
//! BREAD distributes no Mojang assets; see docs/audit/asset-inventory.md.

pub mod atlas;
pub mod block_table;
pub mod jsonc;
pub mod pack;
pub mod texture_atlas;

mod error;
pub use atlas::{
    AtlasError, AtlasImage, AtlasOptions, TileLoader, TileRect, build_atlas, build_atlas_with,
    image_bytes_to_rgba8,
};
pub use block_table::{
    BlockDef, BlockMaterial, BlockTable, CardinalDirection, GeometrySpec, Occlusion, StairCorner,
    StairDir, VerticalHalf,
};
pub use error::ResourceError;
pub use pack::{BlockTextureEntry, BlockTextureMap, PackManifest, ResourcePack, TextureMapping};
pub use texture_atlas::{AtlasEntry, AtlasFrame, TextureAtlas};
