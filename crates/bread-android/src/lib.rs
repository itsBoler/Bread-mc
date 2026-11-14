//! bread-android — the only crate in the workspace that knows Android exists.
//!
//! Responsibilities (thin by design):
//! - The `android_main` NativeActivity entry point and activity-lifecycle logging.
//! - ANativeWindow → wgpu surface lifecycle (create on `InitWindow`, drop on
//!   `TerminateWindow`, reconfigure on `WindowResized`) — wgpu's Android rules.
//! - GPU instance/adapter/device/pipeline bootstrap and the frame loop.
//! - logcat diagnostics (`BREAD*` tags) and crash reporting.
//!
//! Everything platform-neutral lives upstream in the engine crates; this crate
//! holds no world, resource or simulation logic. Host builds compile to an
//! empty stub so `cargo test --workspace` stays portable.

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "android")]
pub mod gpu;
#[cfg(target_os = "android")]
pub mod logcat;

#[cfg(target_os = "android")]
pub use android::android_main;
