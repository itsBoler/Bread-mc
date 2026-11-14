//! Engine lifecycle — headless-first implementation.
//!
//! `initialize` builds the engine bottom-up and validates everything it can
//! without a GPU: registry bootstrap, optional resource-pack open/validation.
//! `run_headless` drives the tick scheduler deterministically and reports a
//! summary. Android brings the frame loop in Phase 2; the structure here
//! (init order, diagnostics, teardown symmetry) is what it will plug into.

use bread_core::grid::BlockPos;
use bread_core::version::build_banner;
use bread_resources::{ResourcePack, TextureMapping};
use bread_simulation::{BlockUpdateKind, BlockUpdateQueue, TickScheduler};
use bread_world::{BiomeRegistry, StateId, World, decode_world, encode_world};

use crate::config::EngineConfig;
use crate::error::RuntimeError;

/// Blocks the engine bootstraps on its own. This is engine plumbing, not
/// vanilla content — BREAD ships no Mojang assets (see asset-inventory.md).
const BOOTSTRAP_BLOCKS: &[&str] = &["minecraft:air", "minecraft:stone"];

/// Result of a headless run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunSummary {
    pub ticks_run: u64,
    pub world_revision: u64,
    pub states_registered: usize,
    pub block_updates_processed: u64,
}

/// The engine. Owns all subsystem handles; borrowing runs through methods.
pub struct Engine {
    config: EngineConfig,
    registry: bread_world::block::StateRegistry,
    default_state: StateId,
    world: World,
    biomes: BiomeRegistry,
    scheduler: TickScheduler,
    block_updates: BlockUpdateQueue,
    block_updates_processed: u64,
    loaded_pack: Option<ResourcePack>,
}

impl Engine {
    /// Build the engine from configuration.
    ///
    /// Failure to open `--samples` is fatal on purpose: a pack you asked to be
    /// validated must actually validate.
    pub fn initialize(config: EngineConfig) -> Result<Self, RuntimeError> {
        tracing::info!(banner = %build_banner(), "engine initializing");

        let mut registry = bread_world::block::StateRegistry::new();
        for name in BOOTSTRAP_BLOCKS {
            registry.register(*name)?;
        }
        let default_state = registry
            .find("minecraft:air")
            .expect("air registered above");

        let loaded_pack = match &config.samples_dir {
            Some(dir) => {
                let pack = ResourcePack::open(dir)?;
                let terrain = pack.terrain_atlas()?;
                let blocks = pack.block_textures()?;
                let missing_textures = blocks
                    .entries
                    .values()
                    .filter(|e| e.textures.is_none())
                    .count();
                let face_mapped = blocks
                    .entries
                    .values()
                    .filter(|e| matches!(e.textures, Some(TextureMapping::Faces(_))))
                    .count();
                tracing::info!(
                    pack = %pack.manifest().name,
                    uuid = %pack.manifest().uuid,
                    terrain_tiles = terrain.len(),
                    block_entries = blocks.len(),
                    face_mapped,
                    blocks_without_textures = missing_textures,
                    "resource pack validated"
                );
                Some(pack)
            }
            None => None,
        };

        let world = World::new(default_state);
        let scheduler = TickScheduler::new(config.tick_rate_hz)?;

        Ok(Self {
            config,
            registry,
            default_state,
            world,
            biomes: BiomeRegistry::new(),
            scheduler,
            block_updates: BlockUpdateQueue::new(),
            block_updates_processed: 0,
            loaded_pack,
        })
    }

    pub fn config(&self) -> &EngineConfig {
        &self.config
    }

    pub fn world(&self) -> &World {
        &self.world
    }

    pub fn registry(&self) -> &bread_world::block::StateRegistry {
        &self.registry
    }

    pub fn loaded_pack(&self) -> Option<&ResourcePack> {
        self.loaded_pack.as_ref()
    }

    pub fn default_state(&self) -> StateId {
        self.default_state
    }

    /// Serialize the authoritative world (registry + biomes included).
    pub fn save_world(&self) -> Vec<u8> {
        encode_world(&self.world, &self.registry, &self.biomes)
    }

    /// Replace the world/registries from a previously saved snapshot.
    pub fn restore_world(&mut self, bytes: &[u8]) -> Result<(), RuntimeError> {
        let snap = decode_world(bytes).map_err(RuntimeError::World)?;
        self.registry = snap.states;
        self.biomes = snap.biomes;
        self.world = snap.world;
        self.default_state = self.world.default_state_id();
        Ok(())
    }

    /// Place a block directly (used by tests/tooling; gameplay enters later).
    /// An effective change queues a neighbour update for the cell and its six
    /// neighbours on the next tick. Bedrock's exact ordering is UNKNOWN; the
    /// queue provides a deterministic total order (see simulation docs).
    pub fn set_block(&mut self, pos: BlockPos, state: StateId) -> Result<bool, RuntimeError> {
        let changed = self.world.set_block(pos, state)?.is_some();
        if changed {
            let tick = self.scheduler.tick() + 1;
            self.block_updates
                .schedule(tick, pos, BlockUpdateKind::NeighborChanged);
            for (dx, dy, dz) in [
                (-1, 0, 0),
                (1, 0, 0),
                (0, -1, 0),
                (0, 1, 0),
                (0, 0, -1),
                (0, 0, 1),
            ] {
                self.block_updates.schedule(
                    tick,
                    BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz),
                    BlockUpdateKind::NeighborChanged,
                );
            }
        }
        Ok(changed)
    }

    /// Pending deterministic block updates (diagnostics/tests).
    pub fn pending_block_updates(&self) -> usize {
        self.block_updates.len()
    }

    /// Advance the simulation `ticks` times. Deterministic: driven purely by
    /// the scheduler's fixed timestep, never by wall clock.
    pub fn run_headless(&mut self, ticks: u64) -> RunSummary {
        for _ in 0..ticks {
            self.scheduler.advance(self.scheduler.tick_duration());
            let due = self.block_updates.drain_due(self.scheduler.tick());
            self.block_updates_processed += due.len() as u64;
        }
        let summary = RunSummary {
            ticks_run: self.scheduler.tick(),
            world_revision: self.world.revision(),
            states_registered: self.registry.len(),
            block_updates_processed: self.block_updates_processed,
        };
        tracing::info!(
            ticks_run = summary.ticks_run,
            world_revision = summary.world_revision,
            states_registered = summary.states_registered,
            block_updates_processed = summary.block_updates_processed,
            "headless run complete"
        );
        summary
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initialize_and_run_is_deterministic() {
        let mut a = Engine::initialize(EngineConfig::default()).unwrap();
        let mut b = Engine::initialize(EngineConfig::default()).unwrap();
        let sa = a.run_headless(7);
        let sb = b.run_headless(7);
        assert_eq!(sa, sb);
        assert_eq!(sa.ticks_run, 7);
        assert_eq!(sa.states_registered, 2);
        assert_eq!(sa.block_updates_processed, 0);
    }

    #[test]
    fn block_change_queues_seven_neighbor_updates_deterministically() {
        let mut a = Engine::initialize(EngineConfig::default()).unwrap();
        let mut b = Engine::initialize(EngineConfig::default()).unwrap();
        let stone = a.registry().find("minecraft:stone").unwrap();
        assert!(a.set_block(BlockPos::new(4, 1, 4), stone).unwrap());
        assert!(b.set_block(BlockPos::new(4, 1, 4), stone).unwrap());
        assert_eq!(a.pending_block_updates(), 7, "cell + six neighbours");
        assert_eq!(a.pending_block_updates(), b.pending_block_updates());
        let sa = a.run_headless(1);
        let sb = b.run_headless(1);
        assert_eq!(sa.block_updates_processed, 7);
        assert_eq!(sa, sb, "update processing must be deterministic");
        assert_eq!(a.pending_block_updates(), 0);
    }

    #[test]
    fn bootstrap_registry_contains_air_and_stone() {
        let e = Engine::initialize(EngineConfig::default()).unwrap();
        assert_eq!(e.registry().find("minecraft:air"), Some(StateId(0)));
        assert_eq!(e.registry().find("minecraft:stone"), Some(StateId(1)));
    }

    #[test]
    fn missing_samples_dir_fails_loudly() {
        let cfg = EngineConfig {
            samples_dir: Some("/nonexistent/pack".into()),
            ..EngineConfig::default()
        };
        assert!(Engine::initialize(cfg).is_err());
    }

    #[test]
    fn world_snapshot_restores_through_engine() {
        let mut e = Engine::initialize(EngineConfig::default()).unwrap();
        let stone = e.registry().find("minecraft:stone").unwrap();
        e.set_block(BlockPos::new(-7, 3, 9), stone).unwrap();
        let saved = e.save_world();
        let mut f = Engine::initialize(EngineConfig::default()).unwrap();
        f.restore_world(&saved).unwrap();
        assert_eq!(f.world().get_block(BlockPos::new(-7, 3, 9)), stone);
        assert_eq!(f.world().revision(), 0, "revision is derived and resets");
        assert_eq!(
            f.save_world(),
            saved,
            "restored snapshots are deterministic"
        );
    }

    #[test]
    fn samples_pack_loads_when_present() {
        let Ok(dir) = std::env::var("BREAD_SAMPLES_DIR") else {
            eprintln!("BREAD_SAMPLES_DIR not set; skipping samples validation");
            return;
        };
        let e = Engine::initialize(EngineConfig {
            samples_dir: Some(dir.into()),
            ..EngineConfig::default()
        })
        .expect("samples pack must validate");
        assert!(e.loaded_pack().is_some());
    }
}
