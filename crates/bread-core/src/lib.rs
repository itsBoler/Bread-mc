//! bread-core — primitives shared by every BREAD crate.
//!
//! Responsibilities: grid position types, the shared error taxonomy,
//! tracing/logging initialization, and build versioning.
//! Explicitly out of scope: world state, GPU handles, Android types.

pub mod grid;
pub mod logging;
pub mod version;

mod error;
pub use error::CoreError;
