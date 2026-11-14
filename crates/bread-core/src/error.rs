//! Error taxonomy shared at engine boundaries.
//!
//! Libraries in BREAD derive their own `thiserror` enums for internal detail;
//! `CoreError` is the small shared set used for cross-crate glue (configuration
//! and engine-lifecycle failures). Application edges (`main`) use `anyhow`.

#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    /// Engine configuration is invalid (e.g. tick rate out of range, bad path).
    #[error("invalid configuration: {0}")]
    Config(String),
}
