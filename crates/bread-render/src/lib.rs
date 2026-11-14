//! bread-render — render frontend (camera, frustum, rendering).
//!
//! Two layers:
//! - **Scene/data types** ([`Scene`], [`GpuScene`], [`Mesh`], vertex/shader/
//!   material definitions): CPU-side, testable without a GPU.
//! - **Executable renderer** ([`RendererCore`], [`SurfaceRenderer`]): wgpu
//!   (Vulkan, TDR-0001), usable headless (golden tests/CI) and on-screen.
//!
//! BREAD-specific behavior that the renderer must never own: authoritative
//! world state. The renderer consumes scenes produced by `bread-runtime`.

pub mod camera;
pub mod frustum;
pub mod material;
pub mod mesh;
pub mod renderer;
pub mod scene;
pub mod shader;
pub mod texture;
pub mod vertex;

mod error;
pub use camera::{PLACEHOLDER_FOV_Y_RADIANS, PerspectiveCamera};
pub use error::RenderError;
pub use frustum::{Aabb, Frustum, Plane};
pub use material::{CameraUniform, MATERIAL_CUTOUT, MATERIAL_OPAQUE, MaterialSystem};
pub use mesh::{FaceSet, FaceUv, Mesh, MeshBuffers, cube};
pub use renderer::{AtlasUpload, DEPTH_FORMAT, FrameDiagnostics, RendererCore, SurfaceRenderer};
pub use scene::{GpuScene, Scene, SceneDraw};
pub use texture::Texture2D;
pub use vertex::{Vertex, vertex_buffer_layout};
