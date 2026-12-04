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
pub mod atmosphere;
pub mod block_table;
pub mod cache;
pub mod colormap;
pub mod flipbook;
pub mod fog;
pub mod jsonc;
pub mod lighting;
pub mod model;
pub mod pack;
pub mod pbr_atlas;
pub mod redstone;
pub mod texture_atlas;
pub mod texture_set;

mod error;
pub use atlas::{
    AtlasError, AtlasImage, AtlasOptions, TileLoader, TileRect, build_atlas, build_atlas_with,
    image_bytes_to_rgba8,
};
pub use atmosphere::{AtmosphereSettings, parse_atmosphere_settings};
pub use block_table::{
    AmbientOcclusion, BlockCollision, BlockDef, BlockMaterial, BlockTable, CardinalDirection,
    CollisionBox, FaceTint, GeometrySpec, Occlusion, StairCorner, StairDir, StateBox, TintSlot,
    ToolClass, VerticalHalf, stair_boxes,
};
pub use cache::ResourceCache;
pub use colormap::{
    BiomeColors, BiomePalette, ClientBiome, Climate, Colormap, ColormapIndexing, ColormapLibrary,
    Rgb, TintSource, parse_client_biome, parse_climate,
};
pub use error::ResourceError;
pub use flipbook::{FlipbookEntry, FlipbookLibrary};
pub use fog::{FogDefinition, FogDistance, FogRenderDistance, FogTransition, parse_fog_definition};
pub use lighting::{
    AmbientDef, BedrockDirectional, BedrockLighting, FlashLight, FogSettings, KeyframedColor,
    KeyframedScalar, OrbitalLight, SkySettings, WorldLightingSettings, parse_bedrock_lighting,
    parse_world_lighting, validate_world_lighting,
};
pub use model::{BlockModel, Cube, CubeFace, load_geo_model, load_geo_models_from_dir};
pub use pack::{BlockTextureEntry, BlockTextureMap, PackManifest, ResourcePack, TextureMapping};
pub use pbr_atlas::build_data_atlas;
pub use redstone::{RedstoneCatalog, RedstoneComponentSchema, RedstoneKind};
pub use texture_atlas::{AtlasEntry, AtlasFrame, TextureAtlas};
pub use texture_set::{
    CpuImage, LayerValue, LoadedTextureSet, MER_CHANNELS, MerChannel, TextureSet, load_texture_sets,
};
