//! bread-render — render frontend (camera, frustum, render-facing types).
//!
//! No GPU types here yet; the wgpu adapter (TDR-0001) enters in Phase 2
//! behind a BREAD-owned boundary. What lives here is everything that can be
//! specified, unit-tested and validated without a device: camera math and
//! visibility. Rendering policy (pipelines, atlases, materials) follows in
//! Phase 3.

pub mod camera;
pub mod frustum;

mod error;
pub use camera::{PLACEHOLDER_FOV_Y_RADIANS, PerspectiveCamera};
pub use error::RenderError;
pub use frustum::{Aabb, Frustum, Plane};
