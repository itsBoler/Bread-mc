//! Fixed-timestep tick scheduler with an accumulator.
//!
//! Determinism rules:
//! - `advance(delta)` performs *at most* `MAX_TICKS_PER_ADVANCE` ticks; if the
//!   accumulator would fire more (spiral of death), the excess is dropped and
//!   the caller is told how many ticks actually ran. No unbounded catch-up.
//! - All arithmetic is integer nanoseconds; no floating point in the decision
//!   path.

use std::time::Duration;

use crate::error::SimulationError;

/// Hard cap on ticks per `advance()` call (50 ms at 20 Hz). Prevents
/// unbounded catch-up loops on hitches; dropping time beats bursting.
pub const MAX_TICKS_PER_ADVANCE: u32 = 64;

/// Bedrock's game tick rate.
pub const DEFAULT_TICK_RATE_HZ: u32 = 20;

/// Fixed-timestep scheduler.
#[derive(Clone, Debug)]
pub struct TickScheduler {
    tick_rate_hz: u32,
    tick_duration: Duration,
    accumulator_ns: u64,
    current_tick: u64,
}

impl TickScheduler {
    /// Create a scheduler at `tick_rate_hz` (1..=1000).
    pub fn new(tick_rate_hz: u32) -> Result<Self, SimulationError> {
        if tick_rate_hz == 0 || tick_rate_hz > 1000 {
            return Err(SimulationError::InvalidTickRate(tick_rate_hz));
        }
        let tick_duration = Duration::from_nanos(1_000_000_000 / u64::from(tick_rate_hz));
        Ok(Self {
            tick_rate_hz,
            tick_duration,
            accumulator_ns: 0,
            current_tick: 0,
        })
    }

    pub fn tick_rate_hz(&self) -> u32 {
        self.tick_rate_hz
    }

    pub fn tick_duration(&self) -> Duration {
        self.tick_duration
    }

    /// Ticks elapsed since construction.
    pub fn tick(&self) -> u64 {
        self.current_tick
    }

    /// Restore the tick counter after a snapshot. The accumulator is reset:
    /// wall-clock remainder is not authoritative simulation state.
    pub fn restore_tick(&mut self, tick: u64) {
        self.current_tick = tick;
        self.accumulator_ns = 0;
    }

    /// Accumulate `delta`; run and count all due ticks (capped at
    /// [`MAX_TICKS_PER_ADVANCE`]); returns the number of ticks executed.
    ///
    /// The fraction of a tick left in the accumulator is preserved, so a
    /// steady stream of small deltas yields the same tick count as fewer,
    /// larger ones.
    pub fn advance(&mut self, delta: Duration) -> u32 {
        self.accumulator_ns = self.accumulator_ns.saturating_add(delta.as_nanos() as u64);
        let tick_ns = self.tick_duration.as_nanos() as u64;
        let mut ran = 0u32;
        while self.accumulator_ns >= tick_ns && ran < MAX_TICKS_PER_ADVANCE {
            self.accumulator_ns -= tick_ns;
            self.current_tick += 1;
            ran += 1;
        }
        if ran == MAX_TICKS_PER_ADVANCE {
            // Spiral-of-death guard: shed backlog, keep determinism by
            // resetting the accumulator rather than bursting.
            self.accumulator_ns = 0;
        }
        ran
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn twenty_hz_ticks_exactly_20_times_in_one_second() {
        let mut s = TickScheduler::new(20).unwrap();
        let mut ran = 0;
        for _ in 0..100 {
            ran += s.advance(Duration::from_millis(10));
        }
        assert_eq!(ran, 20);
        assert_eq!(s.tick(), 20);
    }

    #[test]
    fn sub_tick_deltas_accumulate_exactly() {
        let mut s = TickScheduler::new(DEFAULT_TICK_RATE_HZ).unwrap();
        // 49 ms is not enough; the 1 ms remainder completes the first tick.
        assert_eq!(s.advance(Duration::from_millis(49)), 0);
        assert_eq!(s.advance(Duration::from_millis(1)), 1);
        assert_eq!(s.tick(), 1);
        // Two more whole ticks follow from 100 ms, no remainder left over.
        assert_eq!(s.advance(Duration::from_millis(100)), 2);
        assert_eq!(s.tick(), 3);
    }

    #[test]
    fn invalid_rates_are_rejected() {
        assert!(matches!(
            TickScheduler::new(0),
            Err(SimulationError::InvalidTickRate(0))
        ));
        assert!(matches!(
            TickScheduler::new(1001),
            Err(SimulationError::InvalidTickRate(1001))
        ));
        assert!(TickScheduler::new(1000).is_ok());
    }

    #[test]
    fn huge_delta_is_capped_and_deterministic() {
        let mut a = TickScheduler::new(20).unwrap();
        let mut b = TickScheduler::new(20).unwrap();
        let huge = Duration::from_secs(3600);
        let ran_a = a.advance(huge);
        let ran_b = b.advance(huge);
        assert_eq!(ran_a, MAX_TICKS_PER_ADVANCE);
        assert_eq!(ran_a, ran_b);
        assert_eq!(a.tick(), b.tick());
    }

    #[test]
    fn restore_tick_resumes_without_accumulator_state() {
        let mut s = TickScheduler::new(20).unwrap();
        s.advance(Duration::from_millis(50));
        s.restore_tick(1000);
        assert_eq!(s.tick(), 1000);
        assert_eq!(s.advance(Duration::from_millis(50)), 1);
        assert_eq!(s.tick(), 1001);
    }

    #[test]
    fn repeated_runs_produce_identical_tick_counts() {
        let mut counts = Vec::new();
        for _ in 0..10 {
            let mut s = TickScheduler::new(20).unwrap();
            let mut ran = 0;
            for _ in 0..60 {
                ran += s.advance(Duration::from_millis(16));
            }
            counts.push(ran);
        }
        assert!(counts.windows(2).all(|w| w[0] == w[1]));
    }
}
