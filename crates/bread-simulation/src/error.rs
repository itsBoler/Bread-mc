#[derive(Debug, thiserror::Error)]
pub enum SimulationError {
    /// Tick rate must be a small positive number of Hz.
    #[error("invalid tick rate {0} Hz; expected 1..=1000")]
    InvalidTickRate(u32),
}
