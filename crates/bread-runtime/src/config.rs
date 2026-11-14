//! Engine configuration, parsed from process arguments (no clap — two flags
//! don't justify the dependency; revisit when the surface grows).

use std::path::PathBuf;

use crate::error::RuntimeError;

/// Static engine configuration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineConfig {
    /// Simulation tick rate in Hz (default 20).
    pub tick_rate_hz: u32,
    /// Run without any graphics/platform layer (default true for this phase).
    pub headless: bool,
    /// Number of ticks to advance in headless mode (default 100).
    pub headless_ticks: u64,
    /// Optional resource pack directory to load and validate at startup.
    pub samples_dir: Option<PathBuf>,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            tick_rate_hz: 20,
            headless: true,
            headless_ticks: 100,
            samples_dir: None,
        }
    }
}

impl EngineConfig {
    /// Parse CLI args (excluding argv[0]).
    ///
    /// Supported flags:
    /// `--headless-smoke`        force headless mode (default anyway)
    /// `--ticks <n>`             ticks to run in headless mode
    /// `--tick-rate <hz>`        simulation tick rate
    /// `--samples <dir>`         resource pack to open and validate at startup
    ///
    /// `--help`/`--version` are intercepted by the binary before this runs.
    pub fn from_args(args: impl Iterator<Item = String>) -> Result<Self, RuntimeError> {
        let mut cfg = Self::default();
        let mut args = args.peekable();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--headless-smoke" => cfg.headless = true,
                "--ticks" => {
                    let value = args
                        .next()
                        .ok_or_else(|| RuntimeError::Args("--ticks requires a value".into()))?;
                    cfg.headless_ticks = value.parse().map_err(|_| {
                        RuntimeError::Args(format!(
                            "--ticks expects a positive integer, got `{value}`"
                        ))
                    })?;
                }
                "--tick-rate" => {
                    let value = args
                        .next()
                        .ok_or_else(|| RuntimeError::Args("--tick-rate requires a value".into()))?;
                    cfg.tick_rate_hz = value.parse().map_err(|_| {
                        RuntimeError::Args(format!("--tick-rate expects 1..=1000, got `{value}`"))
                    })?;
                    if cfg.tick_rate_hz == 0 || cfg.tick_rate_hz > 1000 {
                        return Err(RuntimeError::Args(format!(
                            "--tick-rate expects 1..=1000, got {}",
                            cfg.tick_rate_hz
                        )));
                    }
                }
                "--samples" => {
                    let value = args.next().ok_or_else(|| {
                        RuntimeError::Args("--samples requires a directory".into())
                    })?;
                    cfg.samples_dir = Some(PathBuf::from(value));
                }
                other => {
                    return Err(RuntimeError::Args(format!(
                        "unknown argument `{other}`\n{}",
                        usage()
                    )));
                }
            }
        }
        Ok(cfg)
    }

    pub fn usage() -> &'static str {
        usage()
    }
}

fn usage() -> &'static str {
    "bread-headless [--headless-smoke] [--ticks <n>] [--tick-rate <hz>] [--samples <pack-dir>]\n\
     Headless engine smoke run. With --samples, opens and validates the pack (manifest, terrain atlas, blocks.json)."
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> impl Iterator<Item = String> {
        list.iter().map(|s| s.to_string())
    }

    #[test]
    fn defaults_are_sane() {
        let cfg = EngineConfig::from_args(args(&[])).unwrap();
        assert_eq!(cfg.tick_rate_hz, 20);
        assert_eq!(cfg.headless_ticks, 100);
        assert!(cfg.samples_dir.is_none());
    }

    #[test]
    fn parses_all_flags() {
        let cfg = EngineConfig::from_args(args(&[
            "--ticks",
            "5",
            "--tick-rate",
            "60",
            "--samples",
            "/tmp/pack",
            "--headless-smoke",
        ]))
        .unwrap();
        assert_eq!(cfg.headless_ticks, 5);
        assert_eq!(cfg.tick_rate_hz, 60);
        assert_eq!(cfg.samples_dir, Some(PathBuf::from("/tmp/pack")));
    }

    #[test]
    fn unknown_flag_is_rejected() {
        assert!(EngineConfig::from_args(args(&["--bogus"])).is_err());
    }

    #[test]
    fn bad_tick_rate_is_rejected() {
        assert!(EngineConfig::from_args(args(&["--tick-rate", "0"])).is_err());
        assert!(EngineConfig::from_args(args(&["--tick-rate", "fast"])).is_err());
    }

    #[test]
    fn missing_value_is_rejected() {
        assert!(EngineConfig::from_args(args(&["--ticks"])).is_err());
        assert!(EngineConfig::from_args(args(&["--samples"])).is_err());
    }
}
