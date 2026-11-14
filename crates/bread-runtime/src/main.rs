//! bread-headless — the Phase 1 smoke binary.
//!
//! Exits 0 only when the engine initializes and advances the requested number
//! of ticks. Used by CI and by `tests/integration/headless_smoke.rs`.
//!
//! Usage: bread-headless [--headless-smoke] [--ticks <n>] [--tick-rate <hz>]
//!                       [--samples <pack-dir>] [--help] [--version]

use bread_runtime::{Engine, RuntimeError};

fn main() -> anyhow::Result<()> {
    // Intercept informational flags before the strict engine parser sees them.
    let raw: Vec<String> = std::env::args().skip(1).collect();
    if raw.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "bread-headless [--headless-smoke] [--ticks <n>] [--tick-rate <hz>] [--samples <pack-dir>]"
        );
        std::process::exit(0);
    }
    if raw.iter().any(|a| a == "--version" || a == "-V") {
        println!("{}", bread_core::version::build_banner());
        std::process::exit(0);
    }

    bread_core::logging::init_tracing("info");

    let config = bread_runtime::config::EngineConfig::from_args(raw.into_iter())
        .map_err(|e: RuntimeError| anyhow::anyhow!("{e}"))?;

    let mut engine = Engine::initialize(config)?;
    let ticks = engine.config().headless_ticks;
    let summary = engine.run_headless(ticks);

    println!(
        "BREAD headless smoke: ticks={} world_revision={} states_registered={}",
        summary.ticks_run, summary.world_revision, summary.states_registered
    );
    Ok(())
}
