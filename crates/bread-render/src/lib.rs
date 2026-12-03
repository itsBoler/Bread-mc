//! bread-render — render frontend (camera, frustum, rendering).
//!
//! Two layers:
//! - **Scene/data types** ([`Mesh`], [`BlockArt`], vertex/shader/material
//!   definitions): CPU-side, testable without a GPU.
//! - **Executable renderer** ([`RendererCore`], [`RenderWorld`],
//!   [`SurfaceRenderer`]): wgpu (Vulkan, TDR-0001), usable headless (golden
//!   tests/CI) and on-screen.
//!
//! BREAD-specific behavior that the renderer must never own: authoritative
//! world state. The renderer consumes read-only world snapshots produced by
//! `bread-world` via the meshing pipeline; it never mutates them.

pub mod animation;
pub mod camera;
pub mod chunk;
pub mod entity;
pub mod frustum;
pub mod item;
pub mod lighting;
pub mod material;
pub mod material_resources;
pub mod mesh;
pub mod renderer;
pub mod shader;
pub mod shape;
pub mod texture;
pub mod ui;
pub mod vertex;

mod error;
pub use animation::{
    AnimationCatalog, AnimationSkipReason, AnimationStats, AtlasAnimator, SkippedAnimation,
    VisualTickClock,
};
pub use camera::{PLACEHOLDER_FOV_Y_RADIANS, PerspectiveCamera};
pub use chunk::{
    BlockArt, BlockVisual, MaterialKind, MeshBuildStats, SectionMesher, SectionMeshes,
    TintResolver, mesh_section,
};
pub use entity::{EntityInstance, build_entity_mesh};
pub use error::RenderError;
pub use frustum::{Aabb, Frustum, Plane};
pub use item::{ItemInstance, build_item_mesh};
pub use lighting::{AmbientLight, DirectionalLight, LightingUniform, WorldLighting};
pub use material::{CameraUniform, MATERIAL_CUTOUT, MATERIAL_OPAQUE, MaterialSystem};
pub use material_resources::{MaterialResources, NEUTRAL_MER, NEUTRAL_NORMAL};
pub use mesh::{FaceUv, Mesh, MeshBuffers};
pub use renderer::{
    AtlasUpload, DEPTH_FORMAT, FrameDiagnostics, FrameRenderStats, MeshStore, MeshStoreUpdate,
    RenderWorld, RendererCore, StoredSection, SurfaceRenderer,
};
pub use texture::Texture2D;
pub use ui::{UiOverlay, UiRect};
pub use vertex::{Vertex, vertex_buffer_layout};
