//! Engine lifecycle — headless-first implementation.
//!
//! `initialize` builds the engine bottom-up and validates everything it can
//! without a GPU: registry bootstrap, optional resource-pack open/validation.
//! `run_headless` drives the tick scheduler deterministically and reports a
//! summary. Android brings the frame loop in Phase 2; the structure here
//! (init order, diagnostics, teardown symmetry) is what it will plug into.

use bread_core::grid::{BlockPos, ChunkPos};
use bread_core::version::build_banner;
use bread_resources::{ResourcePack, TextureMapping};
use bread_simulation::{BlockUpdateKind, BlockUpdateQueue, TickScheduler};
use bread_world::{
    BiomeRegistry, ChunkStreamer, EntityId, EntityStore, StateId, StreamConfig, StreamDelta, World,
    decode_world, encode_world_with_entities,
};

use crate::config::EngineConfig;
use crate::error::RuntimeError;
use crate::vanilla_redstone::VanillaWireSystem;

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
    pub entity_count: usize,
    pub redstone_changes: u64,
}

/// The engine. Owns all subsystem handles; borrowing runs through methods.
pub struct Engine {
    config: EngineConfig,
    registry: bread_world::block::StateRegistry,
    default_state: StateId,
    world: World,
    biomes: BiomeRegistry,
    entities: EntityStore,
    scheduler: TickScheduler,
    block_updates: BlockUpdateQueue,
    block_updates_processed: u64,
    loaded_pack: Option<ResourcePack>,
    streamer: Option<ChunkStreamer>,
    vanilla_wire: Option<VanillaWireSystem>,
    redstone_changes: u64,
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
            entities: EntityStore::new(),
            scheduler,
            block_updates: BlockUpdateQueue::new(),
            block_updates_processed: 0,
            loaded_pack,
            streamer: None,
            vanilla_wire: None,
            redstone_changes: 0,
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

    /// Serialize the authoritative world + entities (registry/biomes included).
    pub fn save_world(&self) -> Vec<u8> {
        encode_world_with_entities(&self.world, &self.registry, &self.biomes, &self.entities)
    }

    /// Replace the world/registries/entities from a saved snapshot.
    pub fn restore_world(&mut self, bytes: &[u8]) -> Result<(), RuntimeError> {
        let snap = decode_world(bytes).map_err(RuntimeError::World)?;
        self.registry = snap.states;
        self.biomes = snap.biomes;
        self.world = snap.world;
        self.entities = snap.entities;
        self.default_state = self.world.default_state_id();
        self.streamer = None;
        Ok(())
    }

    /// Spawn a deterministic entity (ids allocated in order).
    pub fn spawn_entity(&mut self, kind: impl Into<String>, position: [f64; 3]) -> EntityId {
        self.entities.spawn(kind, position)
    }

    pub fn remove_entity(&mut self, id: EntityId) -> Option<bread_world::Entity> {
        self.entities.remove(id)
    }

    pub fn entity_count(&self) -> usize {
        self.entities.len()
    }

    pub fn entities(&self) -> &EntityStore {
        &self.entities
    }

    pub fn entities_mut(&mut self) -> &mut EntityStore {
        &mut self.entities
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

    /// Apply the deterministic chunk-streaming policy around `center`.
    /// Changing the config rebuilds the streamer; changing only the center
    /// preserves hysteresis.
    pub fn stream_chunks(
        &mut self,
        center: ChunkPos,
        config: StreamConfig,
    ) -> Result<StreamDelta, RuntimeError> {
        let rebuild = self
            .streamer
            .as_ref()
            .is_none_or(|streamer| streamer.config() != config);
        if rebuild {
            self.streamer = Some(ChunkStreamer::new(config, center));
        }
        let streamer = self.streamer.as_mut().expect("streamer just ensured");
        Ok(streamer.update(&mut self.world, center)?)
    }

    /// Active + parked chunk counts (streaming diagnostics).
    pub fn chunk_counts(&self) -> (usize, usize) {
        (self.world.chunk_count(), self.world.parked_chunk_count())
    }

    pub fn stream_center(&self) -> Option<ChunkPos> {
        self.streamer.as_ref().map(ChunkStreamer::center)
    }

    /// Register canonical vanilla wire/component states and enable wire
    /// synchronization in the headless tick loop.
    pub fn enable_vanilla_wire(&mut self) -> Result<(), RuntimeError> {
        let states = crate::vanilla_redstone::VanillaWireStates::register(&mut self.registry)?;
        self.vanilla_wire = Some(VanillaWireSystem::new(states));
        Ok(())
    }

    pub fn vanilla_wire(&self) -> Option<&VanillaWireSystem> {
        self.vanilla_wire.as_ref()
    }

    /// Recompute vanilla wire signal/connection states and lamps. Returns the
    /// changed block positions.
    pub fn sync_vanilla_wire(&mut self) -> Vec<BlockPos> {
        let Some(system) = self.vanilla_wire.as_ref() else {
            return Vec::new();
        };
        system.sync(&mut self.world)
    }

    /// Advance one redstone game tick (torch/repeater sampling/writes) and
    /// recompute dependent wire/lamp states.
    pub fn step_vanilla_redstone(&mut self) -> Vec<BlockPos> {
        let Some(system) = self.vanilla_wire.as_mut() else {
            return Vec::new();
        };
        system.step(&mut self.world)
    }

    /// Advance the simulation `ticks` times. Deterministic: driven purely by
    /// the scheduler's fixed timestep, never by wall clock.
    pub fn run_headless(&mut self, ticks: u64) -> RunSummary {
        let dt = 1.0 / self.config.tick_rate_hz as f64;
        for _ in 0..ticks {
            self.scheduler.advance(self.scheduler.tick_duration());
            let due = self.block_updates.drain_due(self.scheduler.tick());
            self.block_updates_processed += due.len() as u64;
            self.entities.integrate(dt);
            let changed = self.step_vanilla_redstone();
            self.redstone_changes += changed.len() as u64;
        }
        let summary = RunSummary {
            ticks_run: self.scheduler.tick(),
            world_revision: self.world.revision(),
            states_registered: self.registry.len(),
            block_updates_processed: self.block_updates_processed,
            entity_count: self.entities.len(),
            redstone_changes: self.redstone_changes,
        };
        tracing::info!(
            ticks_run = summary.ticks_run,
            world_revision = summary.world_revision,
            states_registered = summary.states_registered,
            block_updates_processed = summary.block_updates_processed,
            entity_count = summary.entity_count,
            redstone_changes = summary.redstone_changes,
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
    fn vanilla_wire_states_run_in_the_headless_tick_loop() {
        let mut e = Engine::initialize(EngineConfig::default()).unwrap();
        e.enable_vanilla_wire().unwrap();
        let states = e.vanilla_wire().unwrap().states();
        let block = states.redstone_block();
        let wire = states.wire_state(0, 0);
        let lamp_off = states.lamp_off();
        let lamp_on = states.lamp_on();
        e.set_block(BlockPos::new(0, 1, 0), block).unwrap();
        for x in 1..=3 {
            e.set_block(BlockPos::new(x, 1, 0), wire).unwrap();
        }
        e.set_block(BlockPos::new(4, 1, 0), lamp_off).unwrap();
        let summary = e.run_headless(1);
        assert_eq!(summary.redstone_changes, 4);
        let states = e.vanilla_wire().unwrap().states();
        let w1 = e.world().get_block(BlockPos::new(1, 1, 0));
        let w3 = e.world().get_block(BlockPos::new(3, 1, 0));
        assert_eq!(states.wire_signal(w1), Some(15));
        assert_eq!(states.wire_signal(w3), Some(13));
        assert_eq!(e.world().get_block(BlockPos::new(4, 1, 0)), lamp_on);
        let stable = e.run_headless(1);
        assert_eq!(
            stable.redstone_changes, summary.redstone_changes,
            "stable wiring must not add writes"
        );
    }

    #[test]
    fn vanilla_repeater_runs_in_the_headless_tick_loop() {
        let mut e = Engine::initialize(EngineConfig::default()).unwrap();
        e.enable_vanilla_wire().unwrap();
        let states = e.vanilla_wire().unwrap().states();
        let block = states.redstone_block();
        let repeater = states.repeater_state(bread_simulation::Face::East, 0, false);
        let wire = states.wire_state(0, 0);
        let lamp_off = states.lamp_off();
        let lamp_on = states.lamp_on();
        e.set_block(BlockPos::new(0, 1, 0), block).unwrap();
        e.set_block(BlockPos::new(1, 1, 0), repeater).unwrap();
        e.set_block(BlockPos::new(2, 1, 0), wire).unwrap();
        e.set_block(BlockPos::new(3, 1, 0), lamp_off).unwrap();
        e.run_headless(1); // P-tick samples input
        assert_eq!(e.world().get_block(BlockPos::new(3, 1, 0)), lamp_off);
        e.run_headless(1); // C-tick writes repeater output
        assert_eq!(e.world().get_block(BlockPos::new(3, 1, 0)), lamp_on);
        let states = e.vanilla_wire().unwrap().states();
        assert_eq!(
            states.repeater_info(e.world().get_block(BlockPos::new(1, 1, 0))),
            Some((bread_simulation::Face::East, 0, true))
        );
        assert_eq!(
            states.wire_signal(e.world().get_block(BlockPos::new(2, 1, 0))),
            Some(15)
        );
    }

    #[test]
    fn vanilla_redstone_states_survive_engine_snapshot_restore() {
        let mut e = Engine::initialize(EngineConfig::default()).unwrap();
        e.enable_vanilla_wire().unwrap();
        let states = e.vanilla_wire().unwrap().states();
        let block = states.redstone_block();
        let repeater = states.repeater_state(bread_simulation::Face::East, 0, false);
        let wire = states.wire_state(0, 0);
        let lamp_off = states.lamp_off();
        let lamp_on = states.lamp_on();
        e.set_block(BlockPos::new(0, 1, 0), block).unwrap();
        e.set_block(BlockPos::new(1, 1, 0), repeater).unwrap();
        e.set_block(BlockPos::new(2, 1, 0), wire).unwrap();
        e.set_block(BlockPos::new(3, 1, 0), lamp_off).unwrap();
        e.run_headless(2);
        assert_eq!(e.world().get_block(BlockPos::new(3, 1, 0)), lamp_on);
        let saved = e.save_world();

        let mut restored = Engine::initialize(EngineConfig::default()).unwrap();
        restored.restore_world(&saved).unwrap();
        restored.enable_vanilla_wire().unwrap();
        restored.run_headless(1);
        let states = restored.vanilla_wire().unwrap().states();
        assert_eq!(
            restored.world().get_block(BlockPos::new(1, 1, 0)),
            states.repeater_state(bread_simulation::Face::East, 0, true)
        );
        assert_eq!(
            states.wire_signal(restored.world().get_block(BlockPos::new(2, 1, 0))),
            Some(15)
        );
        assert_eq!(
            restored.world().get_block(BlockPos::new(3, 1, 0)),
            states.lamp_on()
        );
    }

    #[test]
    fn entities_survive_engine_save_restore_and_tick() {
        let mut a = Engine::initialize(EngineConfig::default()).unwrap();
        let pig = a.spawn_entity("minecraft:pig", [1.0, 64.0, -2.0]);
        a.entities_mut().get_mut(pig).unwrap().velocity = [0.5, -1.0, 2.0];
        let saved = a.save_world();
        let mut b = Engine::initialize(EngineConfig::default()).unwrap();
        b.restore_world(&saved).unwrap();
        assert_eq!(b.entity_count(), 1);
        assert_eq!(b.entities().get(pig).unwrap().kind, "minecraft:pig");
        let summary = b.run_headless(2);
        assert_eq!(summary.entity_count, 1);
        let position = b.entities().get(pig).unwrap().position;
        for (actual, expected) in position.iter().zip([1.05, 63.9, -1.8]) {
            assert!((actual - expected).abs() < 1e-9, "{position:?}");
        }
        assert_eq!(b.save_world(), {
            let mut c = Engine::initialize(EngineConfig::default()).unwrap();
            c.restore_world(&saved).unwrap();
            c.run_headless(2);
            c.save_world()
        });
    }

    #[test]
    fn chunk_streaming_is_deterministic_and_preserves_parked_blocks() {
        let config = StreamConfig::new(0, 0);
        let mut a = Engine::initialize(EngineConfig::default()).unwrap();
        let mut b = Engine::initialize(EngineConfig::default()).unwrap();
        let stone = a.registry().find("minecraft:stone").unwrap();
        a.set_block(BlockPos::new(0, 5, 0), stone).unwrap();
        b.set_block(BlockPos::new(0, 5, 0), stone).unwrap();

        let da = a.stream_chunks(ChunkPos::new(0, 0), config).unwrap();
        let db = b.stream_chunks(ChunkPos::new(0, 0), config).unwrap();
        assert_eq!(da, db);
        assert_eq!(da, StreamDelta::default(), "column is already active");
        assert_eq!(a.chunk_counts(), (1, 0));

        let da = a.stream_chunks(ChunkPos::new(4, 0), config).unwrap();
        let db = b.stream_chunks(ChunkPos::new(4, 0), config).unwrap();
        assert_eq!(da, db);
        assert_eq!(da.unloaded, vec![ChunkPos::new(0, 0)]);
        assert_eq!(a.world().get_block(BlockPos::new(0, 5, 0)), StateId(0));

        let saved = a.save_world();
        let mut restored = Engine::initialize(EngineConfig::default()).unwrap();
        restored.restore_world(&saved).unwrap();
        assert_eq!(
            restored.world().get_block(BlockPos::new(0, 5, 0)),
            stone,
            "a parked column's blocks must survive save/restore"
        );

        let back = a.stream_chunks(ChunkPos::new(0, 0), config).unwrap();
        assert_eq!(back.loaded, vec![ChunkPos::new(0, 0)]);
        assert_eq!(a.world().get_block(BlockPos::new(0, 5, 0)), stone);
        assert_eq!(
            StreamDelta {
                loaded: vec![ChunkPos::new(0, 0)],
                unloaded: vec![ChunkPos::new(4, 0)],
            },
            back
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
