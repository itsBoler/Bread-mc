#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    /// Projection/aspect parameters are not usable.
    #[error("invalid aspect ratio {0}; expected a finite positive value")]
    InvalidAspect(f32),

    /// Near/far planes are inconsistent.
    #[error("invalid near/far planes: near={near}, far={far}; expected 0 < near < far")]
    InvalidPlanes { near: f32, far: f32 },

    /// The camera eye and target coincide (no view direction).
    #[error("camera target coincides with its eye position")]
    DegenerateViewDirection,

    /// No Vulkan adapter that supports this surface exists.
    #[error("no Vulkan adapter found that supports the requested surface")]
    NoAdapter,

    /// Device request failed (features/limits unavailable).
    #[error("failed to request a Vulkan device: {0}")]
    Device(String),

    /// Surface or texture setup failed.
    #[error("surface/texture setup failed: {0}")]
    Texture(String),

    /// Shader or pipeline creation failed.
    #[error("pipeline creation failed: {0}")]
    Pipeline(String),

    /// GPU readback (copy to buffer) failed.
    #[error("gpu readback failed: {0}")]
    Readback(String),

    /// Lighting values are unusable (bad direction/range).
    #[error("invalid lighting: {0}")]
    Lighting(String),
}
