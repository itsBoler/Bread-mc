//! bread-simulation — deterministic tick infrastructure.
//!
//! Guarantees this crate is designed around:
//! - Same input sequence → same tick sequence, always (no wall-clock reads
//!   inside the scheduler's decision path).
//! - Scheduled block updates execute in a total, deterministic order:
//!   by (fire tick, insertion sequence). Section position is carried as a
//!   payload, not as an ordering key, until ordering semantics are pinned by
//!   Tier-1 evidence (Bedrock's exact intra-tick order is not published;
//!   treated as UNKNOWN — see docs/validation/validation-strategy.md).
//!
//! Nothing here knows about redstone yet. That lands in Phase 9 on top of
//! these primitives.

pub mod block_update;
pub mod event;
pub mod redstone;
pub mod scheduler;
pub mod update_queue;

mod error;
pub use block_update::{BlockUpdate, BlockUpdateKind, BlockUpdateQueue};
pub use error::SimulationError;
pub use event::{EventQueue, QueuedEvent, SimulationEvent};
pub use redstone::{
    Face, FaceMask, Observer, ObserverSnapshot, PISTON_ACTION_GAME_TICKS, Piston, PistonSnapshot,
    PowerGraph, PowerState, RedstoneRole, RedstoneTorch, RedstoneTorchSnapshot, Repeater,
    RepeaterSnapshot,
};
pub use scheduler::{DEFAULT_TICK_RATE_HZ, MAX_TICKS_PER_ADVANCE, TickScheduler};
pub use update_queue::{UpdateKind, UpdateQueue};
