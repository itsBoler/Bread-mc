//! bread-runtime — the engine orchestrator.
//!
//! Owns the lifecycle: configuration → logging → (optional) resource loading
//! → world → tick scheduler → diagnostics. Runs headless today so CI and dev
//! machines can prove engine integrity without a GPU. The Android lifecycle
//! enters in Phase 2 as a thin `bread-android` shim above this crate.

pub mod config;
pub mod engine;
pub mod game;

mod error;
pub use engine::Engine;
pub use error::RuntimeError;
