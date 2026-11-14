#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    /// Projection/aspect parameters are not usable.
    #[error("invalid aspect ratio {0}; expected a finite positive value")]
    InvalidAspect(f32),

    /// Near/far planes are inconsistent.
    #[error("invalid near/far planes: near={near}, far={far}; expected 0 < near < far")]
    InvalidPlanes { near: f32, far: f32 },
}
