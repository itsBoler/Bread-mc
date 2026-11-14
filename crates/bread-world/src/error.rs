#[derive(Debug, thiserror::Error)]
pub enum WorldError {
    /// The block-state registry is full; no new state can be assigned an id.
    #[error("block-state registry is full ({0} states)")]
    TooManyStates(usize),

    /// Cell coordinates exceeded the valid range of a section.
    #[error("cell coordinates out of range: ({x}, {y}, {z}); expected 0..16")]
    CellOutOfRange { x: usize, y: usize, z: usize },

    /// Malformed canonical block state name.
    #[error("invalid block state name `{0}`")]
    InvalidStateName(String),

    /// Corrupt or incompatible world snapshot.
    #[error("invalid world snapshot: {0}")]
    InvalidSnapshot(String),
}
