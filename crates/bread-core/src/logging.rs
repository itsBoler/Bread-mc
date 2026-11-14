//! Tracing initialization.
//!
//! One global subscriber per process; safe to call multiple times (subsequent
//! calls are ignored). Android builds route the same records to logcat via the
//! `bread-android` sink (Phase 2); desktop/CI use compact stdout.
//!
//! Level control: `BREAD_LOG=bread_runtime=debug,bread_resources=trace` etc.
//! Defaults to `info` when unset.

/// Initialize the global tracing subscriber. Never panics; returns whether
/// the subscriber was installed by this call.
pub fn init_tracing(default_level: &str) -> bool {
    let filter = tracing_subscriber::EnvFilter::try_from_env("BREAD_LOG")
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new(default_level));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(true)
        .compact()
        .try_init()
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn init_twice_does_not_panic() {
        let _ = init_tracing("warn");
        let _ = init_tracing("debug");
    }
}
