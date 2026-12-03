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
    BiomeRegistry, ChunkStreamer, EntityId, EntityStore, StateId, StreamConfig, StreamDelta,
    TerrainConfig, TerrainGenerator, World, decode_world, encode_world_with_entities,
};

use crate::config::EngineConfig;
use crate::error::RuntimeError;
use crate::simulation_state::{
    SimulationStateError, decode_simulation, encode_simulation, unwrap_container, wrap,
};
use crate::vanilla_redstone::{VanillaWireStates, VanillaWireSystem};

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
    scheduler: TickScheduler,
    block_updates: BlockUpdateQueue,
    block_updates_processed: u64,
    loaded_pack: Option<ResourcePack>,
    streamer: Option<ChunkStreamer>,
    terrain: Option<TerrainGenerator>,
    /// Chunks awaiting generation, in deterministic (stream) order.
    pending_generation: Vec<ChunkPos>,
    /// Columns already generated (or restored with data).
    generated: std::collections::HashSet<ChunkPos>,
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
            scheduler,
            block_updates: BlockUpdateQueue::new(),
            block_updates_processed: 0,
            loaded_pack,
            streamer: None,
            terrain: None,
            pending_generation: Vec::new(),
            generated: std::collections::HashSet::new(),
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

    pub fn world_mut(&mut self) -> &mut World {
        &mut self.world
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

    /// Serialize the authoritative world, entities and in-flight simulation
    /// state (scheduler tick, pending block updates, redstone timers).
    pub fn save_world(&self) -> Vec<u8> {
        let world = encode_world_with_entities(
            &self.world,
            &self.registry,
            &self.biomes,
            self.world.entities(),
        );
        let redstone = self
            .vanilla_wire
            .as_ref()
            .map(VanillaWireSystem::encode_runtime);
        let sim = encode_simulation(
            self.scheduler.tick(),
            &self.block_updates,
            self.block_updates_processed,
            self.redstone_changes,
            redstone.as_deref(),
        );
        wrap(&world, &sim)
    }

    /// Replace world/registries/entities and resume in-flight simulation state
    /// from a `BREADSIM1` snapshot. Raw `BREADW01` snapshots are accepted for
    /// backward compatibility and reset runtime timers/queues.
    pub fn restore_world(&mut self, bytes: &[u8]) -> Result<(), RuntimeError> {
        let (world_bytes, sim_bytes) = match unwrap_container(bytes)? {
            Some(parts) => parts,
            None => (bytes, &[][..]),
        };
        let snap = decode_world(world_bytes).map_err(RuntimeError::World)?;
        self.registry = snap.states;
        self.biomes = snap.biomes;
        self.world = snap.world;
        self.world.set_entities(snap.entities);
        self.default_state = self.world.default_state_id();
        self.streamer = None;
        // Terrain generator config is not persisted; callers re-enable it. Any
        // restored column with data counts as generated; empty columns await
        // generation in deterministic (sorted) order.
        self.terrain = None;
        self.pending_generation.clear();
        self.generated.clear();
        for pos in self.world.loaded_chunks() {
            let empty = self
                .world
                .chunk(pos)
                .map(|c| c.section_count() == 0)
                .unwrap_or(true);
            if empty {
                self.pending_generation.push(pos);
            } else {
                self.generated.insert(pos);
            }
        }

        if sim_bytes.is_empty() {
            self.scheduler.restore_tick(0);
            self.block_updates = BlockUpdateQueue::new();
            self.block_updates_processed = 0;
            self.redstone_changes = 0;
            self.vanilla_wire = None;
        } else {
            let sim = decode_simulation(sim_bytes)?;
            self.scheduler.restore_tick(sim.tick);
            self.block_updates = sim.block_updates;
            self.block_updates_processed = sim.block_updates_processed;
            self.redstone_changes = sim.redstone_changes;
            self.vanilla_wire = match sim.redstone {
                Some(bytes) => {
                    let states = VanillaWireStates::register(&mut self.registry)?;
                    let mut system = VanillaWireSystem::new(states);
                    system.restore_runtime(&bytes).map_err(|e| {
                        RuntimeError::SimulationState(SimulationStateError::Invalid(e))
                    })?;
                    Some(system)
                }
                None => None,
            };
        }
        Ok(())
    }

    /// Spawn a deterministic entity (ids allocated in order).
    pub fn spawn_entity(&mut self, kind: impl Into<String>, position: [f64; 3]) -> EntityId {
        self.world.spawn_entity(kind, position)
    }

    pub fn remove_entity(&mut self, id: EntityId) -> Option<bread_world::Entity> {
        self.world.remove_entity(id)
    }

    pub fn entity_count(&self) -> usize {
        self.world.entity_count()
    }

    pub fn entities(&self) -> &EntityStore {
        self.world.entities()
    }

    pub fn entities_mut(&mut self) -> &mut EntityStore {
        self.world.entities_mut()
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
        let delta = {
            let streamer = self.streamer.as_mut().expect("streamer just ensured");
            streamer.update(&mut self.world, center)?
        };
        if self.terrain.is_some() {
            for pos in &delta.loaded {
                if !self.generated.contains(pos) && !self.pending_generation.contains(pos) {
                    self.pending_generation.push(*pos);
                }
            }
        }
        Ok(delta)
    }

    /// Active + parked chunk counts (streaming diagnostics).
    pub fn chunk_counts(&self) -> (usize, usize) {
        (self.world.chunk_count(), self.world.parked_chunk_count())
    }

    pub fn stream_center(&self) -> Option<ChunkPos> {
        self.streamer.as_ref().map(ChunkStreamer::center)
    }

    /// Enable deterministic terrain generation. Registers the configured
    /// blocks/biome so generated names resolve to state ids. Idempotent.
    pub fn enable_terrain(&mut self, config: TerrainConfig) -> Result<(), RuntimeError> {
        config
            .validate()
            .map_err(|e| RuntimeError::Args(e.to_owned()))?;
        for name in [config.fill_block, config.top_block, config.water_block] {
            self.registry.register(name)?;
        }
        self.biomes.register(config.biome);
        self.terrain = Some(TerrainGenerator::new(config));
        Ok(())
    }

    pub fn terrain_enabled(&self) -> bool {
        self.terrain.is_some()
    }

    /// Chunks still awaiting generation.
    pub fn pending_generation_count(&self) -> usize {
        self.pending_generation.len()
    }

    /// Generate up to `budget` pending chunks. Deterministic; bounded work per
    /// call so generation never runs an entire world synchronously.
    pub fn generate_chunks(&mut self, budget: usize) -> usize {
        let Some(terrain) = self.terrain else {
            return 0;
        };
        let mut done = 0;
        while done < budget {
            let Some(pos) = self.pending_generation.first().copied() else {
                break;
            };
            self.pending_generation.remove(0);
            let generated = terrain.generate(pos);
            let biome = self
                .biomes
                .find(generated.biome)
                .unwrap_or_else(|| self.biomes.register(generated.biome));
            for (block_pos, name) in generated.blocks {
                let state = self.registry.find(name).unwrap_or(self.default_state);
                let _ = self.world.set_block(block_pos, state);
            }
            self.world.set_biome_column(pos.x * 16, pos.z * 16, biome);
            self.generated.insert(pos);
            done += 1;
        }
        done
    }

    /// Register canonical vanilla wire/component states and enable wire
    /// synchronization in the headless tick loop.
    pub fn enable_vanilla_wire(&mut self) -> Result<(), RuntimeError> {
        if self.vanilla_wire.is_some() {
            return Ok(());
        }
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
            let air = self.world.default_state_id();
            crate::entities::tick_entities(&mut self.world, |state| state != air, dt);
            // Headless item infrastructure: age/physics/despawn only. Any
            // non-air state is treated as a floor; full collision and pickup
            // live in the gameplay layer (Game).
            crate::items::tick_items(
                &mut self.world,
                None,
                None,
                |state| state != air,
                crate::items::ItemsConfig::default(),
                dt,
            );
            let changed = self.step_vanilla_redstone();
            self.redstone_changes += changed.len() as u64;
        }
        let summary = RunSummary {
            ticks_run: self.scheduler.tick(),
            world_revision: self.world.revision(),
            states_registered: self.registry.len(),
            block_updates_processed: self.block_updates_processed,
            entity_count: self.world.entity_count(),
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

    fn assert_same_blocks(a: &Engine, b: &Engine, positions: &[BlockPos]) {
        for pos in positions {
            assert_eq!(
                a.world().get_block(*pos),
                b.world().get_block(*pos),
                "{pos:?}"
            );
        }
    }

    #[test]
    fn pending_repeater_timer_survives_save_restore() {
        let mut a = Engine::initialize(EngineConfig::default()).unwrap();
        a.enable_vanilla_wire().unwrap();
        let states = a.vanilla_wire().unwrap().states().clone();
        let block = states.redstone_block();
        let repeater = states.repeater_state(bread_simulation::Face::East, 3, false);
        let wire = states.wire_state(0, 0);
        let lamp = states.lamp_off();
        a.set_block(BlockPos::new(0, 1, 0), block).unwrap();
        a.set_block(BlockPos::new(1, 1, 0), repeater).unwrap();
        a.set_block(BlockPos::new(2, 1, 0), wire).unwrap();
        a.set_block(BlockPos::new(3, 1, 0), lamp).unwrap();
        a.run_headless(1); // P-tick schedules the 4-redstone-tick output
        let saved = a.save_world();
        let mut b = Engine::initialize(EngineConfig::default()).unwrap();
        b.restore_world(&saved).unwrap();
        b.enable_vanilla_wire().unwrap();
        a.run_headless(7);
        b.run_headless(7);
        assert_same_blocks(
            &a,
            &b,
            &[
                BlockPos::new(1, 1, 0),
                BlockPos::new(2, 1, 0),
                BlockPos::new(3, 1, 0),
            ],
        );
        assert_eq!(
            a.world().get_block(BlockPos::new(3, 1, 0)),
            states.lamp_on()
        );
    }

    #[test]
    fn pending_torch_transition_survives_save_restore() {
        let mut a = Engine::initialize(EngineConfig::default()).unwrap();
        a.enable_vanilla_wire().unwrap();
        let states = a.vanilla_wire().unwrap().states().clone();
        let block = states.redstone_block();
        let stone = a.registry().find("minecraft:stone").unwrap();
        let torch = states.torch_state(bread_simulation::Face::Down, true);
        a.set_block(BlockPos::new(0, 1, 0), block).unwrap();
        a.set_block(BlockPos::new(0, 2, 0), stone).unwrap();
        a.set_block(BlockPos::new(0, 3, 0), torch).unwrap();
        a.run_headless(1); // P-tick schedules off
        let saved = a.save_world();
        let mut b = Engine::initialize(EngineConfig::default()).unwrap();
        b.restore_world(&saved).unwrap();
        a.run_headless(1);
        b.run_headless(1);
        assert_same_blocks(&a, &b, &[BlockPos::new(0, 3, 0)]);
        assert_eq!(
            a.world().get_block(BlockPos::new(0, 3, 0)),
            states.torch_state(bread_simulation::Face::Down, false)
        );
    }

    #[test]
    fn active_observer_pulse_survives_save_restore() {
        let mut a = Engine::initialize(EngineConfig::default()).unwrap();
        a.enable_vanilla_wire().unwrap();
        let states = a.vanilla_wire().unwrap().states().clone();
        let stone = a.registry().find("minecraft:stone").unwrap();
        let observer = states.observer_state(bread_simulation::Face::East, false);
        let wire = states.wire_state(0, 0);
        let lamp = states.lamp_off();
        a.set_block(BlockPos::new(0, 1, 0), observer).unwrap();
        a.set_block(BlockPos::new(-1, 1, 0), wire).unwrap();
        a.set_block(BlockPos::new(-2, 1, 0), lamp).unwrap();
        a.run_headless(1); // initialize last-seen front
        a.set_block(BlockPos::new(1, 1, 0), stone).unwrap();
        a.run_headless(1); // pulse active
        let saved = a.save_world();
        let mut b = Engine::initialize(EngineConfig::default()).unwrap();
        b.restore_world(&saved).unwrap();
        a.run_headless(3);
        b.run_headless(3);
        assert_same_blocks(
            &a,
            &b,
            &[
                BlockPos::new(0, 1, 0),
                BlockPos::new(-1, 1, 0),
                BlockPos::new(-2, 1, 0),
            ],
        );
        assert_eq!(
            a.world().get_block(BlockPos::new(-2, 1, 0)),
            states.lamp_off()
        );
    }

    #[test]
    fn analog_comparator_output_survives_save_restore() {
        let mut a = Engine::initialize(EngineConfig::default()).unwrap();
        a.enable_vanilla_wire().unwrap();
        let states = a.vanilla_wire().unwrap().states().clone();
        let block = states.redstone_block();
        let wire = states.wire_state(0, 0);
        let comparator = states.comparator_state(bread_simulation::Face::East, false, false);
        let lamp = states.lamp_off();
        a.set_block(BlockPos::new(0, 1, 0), block).unwrap();
        for x in 1..=4 {
            a.set_block(BlockPos::new(x, 1, 0), wire).unwrap();
        }
        a.set_block(BlockPos::new(5, 1, 0), comparator).unwrap();
        a.set_block(BlockPos::new(6, 1, 0), wire).unwrap();
        a.set_block(BlockPos::new(7, 1, 0), lamp).unwrap();
        a.run_headless(1);
        let saved = a.save_world();
        let mut b = Engine::initialize(EngineConfig::default()).unwrap();
        b.restore_world(&saved).unwrap();
        a.run_headless(1);
        b.run_headless(1);
        assert_same_blocks(&a, &b, &[BlockPos::new(5, 1, 0), BlockPos::new(6, 1, 0)]);
        assert_eq!(
            states.wire_signal(a.world().get_block(BlockPos::new(6, 1, 0))),
            Some(12),
            "comparator preserves the analog back strength"
        );
        assert_eq!(
            a.world().get_block(BlockPos::new(7, 1, 0)),
            states.lamp_on()
        );
    }

    #[test]
    fn pending_piston_action_survives_save_restore() {
        let mut a = Engine::initialize(EngineConfig::default()).unwrap();
        a.enable_vanilla_wire().unwrap();
        let states = a.vanilla_wire().unwrap().states().clone();
        let stone = a.registry().find("minecraft:stone").unwrap();
        let piston = states.piston_state(bread_simulation::Face::East, false);
        let block = states.redstone_block();
        a.set_block(BlockPos::new(0, 1, 0), piston).unwrap();
        a.set_block(BlockPos::new(1, 1, 0), stone).unwrap();
        a.set_block(BlockPos::new(-1, 1, 0), block).unwrap();
        a.run_headless(1); // pending action
        let saved = a.save_world();
        let mut b = Engine::initialize(EngineConfig::default()).unwrap();
        b.restore_world(&saved).unwrap();
        a.run_headless(5);
        b.run_headless(5);
        assert_same_blocks(&a, &b, &[BlockPos::new(1, 1, 0), BlockPos::new(2, 1, 0)]);
        assert_eq!(
            a.world().get_block(BlockPos::new(1, 1, 0)),
            states.head_state(bread_simulation::Face::East, false)
        );
    }

    #[test]
    fn pending_block_update_queue_survives_save_restore() {
        let mut a = Engine::initialize(EngineConfig::default()).unwrap();
        let stone = a.registry().find("minecraft:stone").unwrap();
        a.set_block(BlockPos::new(4, 1, 4), stone).unwrap();
        assert_eq!(a.pending_block_updates(), 7);
        let saved = a.save_world();
        let mut b = Engine::initialize(EngineConfig::default()).unwrap();
        b.restore_world(&saved).unwrap();
        assert_eq!(b.pending_block_updates(), 7);
        let sa = a.run_headless(1);
        let sb = b.run_headless(1);
        assert_eq!(sa.block_updates_processed, 7);
        assert_eq!(sb.block_updates_processed, 7);
        assert_eq!(sa.ticks_run, sb.ticks_run);
        assert_eq!(a.pending_block_updates(), 0);
        assert_eq!(b.pending_block_updates(), 0);
    }

    #[test]
    fn item_entities_survive_engine_save_restore_and_resume() {
        let mut a = Engine::initialize(EngineConfig::default()).unwrap();
        let stone = a.registry().find("minecraft:stone").unwrap();
        a.world_mut()
            .spawn_item(stone, 3, [1.5, 4.0, 1.5], [0.0, 1.0, 0.0])
            .unwrap();
        a.run_headless(4);
        let saved = a.save_world();
        let mut b = Engine::initialize(EngineConfig::default()).unwrap();
        b.restore_world(&saved).unwrap();
        assert_eq!(b.world().item_count(), 1);
        assert_same_items(&a, &b);
        a.run_headless(20);
        b.run_headless(20);
        assert_same_items(&a, &b);
    }

    fn assert_same_items(a: &Engine, b: &Engine) {
        let ia: Vec<_> = a.world().items().iter().copied().collect();
        let ib: Vec<_> = b.world().items().iter().copied().collect();
        assert_eq!(ia, ib);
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
        for (actual, expected) in position.iter().zip([1.05, 63.765, -1.8]) {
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
    fn removed_entities_do_not_reappear_after_reload() {
        let mut a = Engine::initialize(EngineConfig::default()).unwrap();
        let pig = a.spawn_entity("minecraft:pig", [1.0, 64.0, -2.0]);
        let saved_with_entity = a.save_world();
        assert_eq!(a.entity_count(), 1);

        assert!(a.remove_entity(pig).is_some());
        assert_eq!(a.entity_count(), 0);
        let saved_without_entity = a.save_world();

        // Restoring the snapshot taken while the entity existed brings it back.
        let mut b = Engine::initialize(EngineConfig::default()).unwrap();
        b.restore_world(&saved_with_entity).unwrap();
        assert_eq!(b.entity_count(), 1);
        assert!(b.entities().get(pig).is_some());

        // Restoring the snapshot taken after removal does not resurrect it.
        let mut c = Engine::initialize(EngineConfig::default()).unwrap();
        c.restore_world(&saved_without_entity).unwrap();
        assert_eq!(c.entity_count(), 0);
        assert!(c.entities().get(pig).is_none());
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

    #[test]
    fn terrain_generation_is_deterministic_and_budgeted() {
        let mut a = Engine::initialize(EngineConfig::default()).unwrap();
        a.enable_terrain(TerrainConfig::default()).unwrap();
        a.stream_chunks(ChunkPos::new(0, 0), StreamConfig::new(1, 1))
            .unwrap();
        assert_eq!(a.pending_generation_count(), 9);
        // Budget limits work per call.
        assert_eq!(a.generate_chunks(2), 2);
        assert_eq!(a.pending_generation_count(), 7);
        let mut total = 2;
        while a.pending_generation_count() > 0 {
            total += a.generate_chunks(4);
        }
        assert_eq!(total, 9);
        let stone = a.registry().find("minecraft:stone").unwrap();
        assert_eq!(a.world().get_block(BlockPos::new(0, 1, 0)), stone);
        assert!(
            a.world()
                .chunk(ChunkPos::new(0, 0))
                .unwrap()
                .section_count()
                > 0
        );
    }

    fn column_blocks(e: &Engine, cx: i32, cz: i32) -> Vec<(i32, i32, i32, StateId)> {
        let mut v = Vec::new();
        for lx in 0..16 {
            for lz in 0..16 {
                for y in 0..80 {
                    let p = BlockPos::new(cx * 16 + lx, y, cz * 16 + lz);
                    v.push((lx, y, lz, e.world().get_block(p)));
                }
            }
        }
        v
    }

    #[test]
    fn terrain_column_is_independent_of_generation_order() {
        // Engine A: generate only (0,0).
        let mut a = Engine::initialize(EngineConfig::default()).unwrap();
        a.enable_terrain(TerrainConfig::default()).unwrap();
        a.stream_chunks(ChunkPos::new(0, 0), StreamConfig::new(0, 0))
            .unwrap();
        a.generate_chunks(1);
        let want = column_blocks(&a, 0, 0);

        // Engine B: generate a far chunk first, then (0,0).
        let mut b = Engine::initialize(EngineConfig::default()).unwrap();
        b.enable_terrain(TerrainConfig::default()).unwrap();
        b.stream_chunks(ChunkPos::new(5, 5), StreamConfig::new(0, 0))
            .unwrap();
        b.generate_chunks(1);
        b.stream_chunks(ChunkPos::new(0, 0), StreamConfig::new(0, 0))
            .unwrap();
        b.generate_chunks(1);
        assert_eq!(column_blocks(&b, 0, 0), want);
    }

    #[test]
    fn terrain_survives_save_restore() {
        let mut a = Engine::initialize(EngineConfig::default()).unwrap();
        a.enable_terrain(TerrainConfig::default()).unwrap();
        a.stream_chunks(ChunkPos::new(0, 0), StreamConfig::new(1, 1))
            .unwrap();
        while a.pending_generation_count() > 0 {
            a.generate_chunks(8);
        }
        let saved = a.save_world();
        let mut b = Engine::initialize(EngineConfig::default()).unwrap();
        b.restore_world(&saved).unwrap();
        // Restored columns with data are not pending.
        assert_eq!(b.pending_generation_count(), 0);
        let stone = b.registry().find("minecraft:stone").unwrap();
        assert_eq!(b.world().get_block(BlockPos::new(0, 1, 0)), stone);
        assert_eq!(b.world().chunk_count(), a.world().chunk_count());
    }

    #[test]
    fn terrain_never_overwrites_modified_chunks() {
        let mut a = Engine::initialize(EngineConfig::default()).unwrap();
        a.enable_terrain(TerrainConfig::default()).unwrap();
        a.stream_chunks(ChunkPos::new(0, 0), StreamConfig::new(0, 0))
            .unwrap();
        a.generate_chunks(1);
        // Player carves a block out of the generated column.
        a.set_block(BlockPos::new(0, 1, 0), a.default_state())
            .unwrap();
        let saved = a.save_world();

        let mut b = Engine::initialize(EngineConfig::default()).unwrap();
        b.restore_world(&saved).unwrap();
        // Re-enable with the same config; the modified column has data, so it is
        // not pending and must not be regenerated.
        b.enable_terrain(TerrainConfig::default()).unwrap();
        assert_eq!(b.pending_generation_count(), 0);
        assert_eq!(b.generate_chunks(8), 0);
        assert_eq!(
            b.world().get_block(BlockPos::new(0, 1, 0)),
            b.default_state(),
            "player modification must survive re-enabled terrain"
        );
    }

    /// Reproducible chunk-generation baseline (PRD §10). Run ignored in release:
    /// `cargo test --release -p bread-runtime --lib chunk_generation_baseline -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn chunk_generation_baseline() {
        let mut a = Engine::initialize(EngineConfig::default()).unwrap();
        a.enable_terrain(TerrainConfig::default()).unwrap();
        a.stream_chunks(ChunkPos::new(0, 0), StreamConfig::new(7, 7))
            .unwrap();
        let pending = a.pending_generation_count();
        let start = std::time::Instant::now();
        let mut done = 0;
        while a.pending_generation_count() > 0 {
            done += a.generate_chunks(64);
        }
        let elapsed = start.elapsed();
        let per = elapsed.as_secs_f64() / done.max(1) as f64;
        let rss_kb = std::fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|s| {
                s.lines()
                    .find(|l| l.starts_with("VmRSS:"))
                    .and_then(|l| l.split_whitespace().nth(1).map(|v| v.to_owned()))
            })
            .unwrap_or_default();
        println!(
            "CHUNK_GEN_BASELINE chunks={done} pending={pending} total_ms={:.3} per_chunk_ms={:.3} chunk_count={} rss_kb={rss_kb}",
            elapsed.as_secs_f64() * 1000.0,
            per * 1000.0,
            a.world().chunk_count()
        );
    }
}
