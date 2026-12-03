//! Top-level world object: chunk map + global revision counter.
//!
//! The `revision` is the only synchronization the renderer needs: it rebuilds
//! derived data (meshes, visibility) whenever the world revision changes.
//! `revision` is bumped only on actual block changes, so no-op writes are free.

use std::collections::HashMap;

use bread_core::grid::{BlockPos, ChunkPos};

use crate::biome::BiomeId;
use crate::block::StateId;
use crate::chunk::Chunk;
use crate::entity::{Entity, EntityId, EntityStore};
use crate::error::WorldError;
use crate::item_entity::{ItemEntity, ItemEntityStore};
use crate::section::SectionDelta;

/// The authoritative world. Owns all block state and ordinary entities;
/// nothing else holds them.
#[derive(Clone, Debug)]
pub struct World {
    default_state: StateId,
    chunks: HashMap<ChunkPos, Chunk>,
    /// Parked columns: unloaded from the active set but retained as encoded
    /// payloads so streaming actually frees their sparse section maps.
    cold_chunks: HashMap<ChunkPos, Vec<u8>>,
    items: ItemEntityStore,
    /// Ordinary (non-item) entities: stable id, kind, position, velocity.
    entities: EntityStore,
    revision: u64,
    /// Biome per chunk column (biome colours live in the resource layer).
    biomes: HashMap<ChunkPos, BiomeId>,
}

impl World {
    /// An empty world whose "everything unwritten" state is `default_state`
    /// (conventionally air at id 0, but the world does not enforce that).
    pub fn new(default_state: StateId) -> Self {
        Self {
            default_state,
            chunks: HashMap::new(),
            cold_chunks: HashMap::new(),
            items: ItemEntityStore::new(),
            entities: EntityStore::new(),
            revision: 0,
            biomes: HashMap::new(),
        }
    }

    /// Assign a biome to the column containing (x, z).
    pub fn set_biome_column(&mut self, x: i32, z: i32, biome: BiomeId) {
        self.biomes.insert(BlockPos::new(x, 0, z).chunk(), biome);
    }

    /// Biome of the column containing (x, z) (default id 0 when unset).
    pub fn biome_at(&self, x: i32, z: i32) -> BiomeId {
        self.biomes
            .get(&BlockPos::new(x, 0, z).chunk())
            .copied()
            .unwrap_or(BiomeId(0))
    }

    pub fn default_state_id(&self) -> StateId {
        self.default_state
    }

    /// Monotonic counter bumped on every effective block change.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Columns in the active (hot) set.
    pub fn chunk_count(&self) -> usize {
        self.chunks.len()
    }

    /// Columns retained in encoded cold storage.
    pub fn parked_chunk_count(&self) -> usize {
        self.cold_chunks.len()
    }

    /// Hot + parked columns. A position is never in both sets.
    pub fn total_chunk_count(&self) -> usize {
        self.chunks.len() + self.cold_chunks.len()
    }

    /// Whether column data exists, active or parked.
    pub fn has_chunk_data(&self, pos: ChunkPos) -> bool {
        self.chunks.contains_key(&pos) || self.cold_chunks.contains_key(&pos)
    }

    /// State at any block position; unwritten space reads as the default.
    pub fn get_block(&self, pos: BlockPos) -> StateId {
        let chunk_pos = pos.chunk();
        match self.chunks.get(&chunk_pos) {
            Some(chunk) => chunk.get_block(pos),
            None => self.default_state,
        }
    }

    /// Set a block; bumps `revision` iff the cell actually changed.
    ///
    /// A no-op write matching uniform default state never allocates a chunk
    /// or section.
    pub fn set_block(
        &mut self,
        pos: BlockPos,
        state: StateId,
    ) -> Result<Option<SectionDelta>, WorldError> {
        let chunk_pos = pos.chunk();
        // Writing into a parked column must restore it first; otherwise the
        // write would allocate a fresh column and silently lose parked cells.
        if !self.chunks.contains_key(&chunk_pos) && self.cold_chunks.contains_key(&chunk_pos) {
            self.activate_chunk(chunk_pos)?;
        }
        if let Some(chunk) = self.chunks.get_mut(&chunk_pos) {
            let delta = chunk.set_block(pos, state)?;
            if delta.is_some() {
                self.revision += 1;
            }
            return Ok(delta);
        }
        if state == self.default_state {
            return Ok(None);
        }
        let default_state = self.default_state;
        let chunk = self
            .chunks
            .entry(chunk_pos)
            .or_insert_with(|| Chunk::new(chunk_pos, default_state));
        let delta = chunk.set_block(pos, state)?;
        if delta.is_some() {
            self.revision += 1;
        }
        Ok(delta)
    }

    /// Read-only view of a chunk, if present.
    pub fn chunk(&self, pos: ChunkPos) -> Option<&Chunk> {
        self.chunks.get(&pos)
    }

    /// Load a chunk column (idempotent). Restores parked data when present;
    /// otherwise creates an empty column. Unloaded space reads as the default
    /// state; loading makes the presence explicit for lifecycle policy.
    pub fn load_chunk(&mut self, pos: ChunkPos) {
        // Parked payloads are produced by `park_chunk`; a decode failure means
        // the process corrupted its own invariant, so fail loudly.
        self.activate_chunk(pos)
            .expect("parked chunk payloads are encoded by this crate");
    }

    /// Park a loaded column in cold storage. Its cells are encoded, the hot
    /// sparse map is dropped, and the column reads as unloaded space.
    pub fn park_chunk(&mut self, pos: ChunkPos) -> bool {
        let Some(chunk) = self.chunks.remove(&pos) else {
            return false;
        };
        let payload = crate::snapshot::encode_chunk_sections(&chunk);
        self.cold_chunks.insert(pos, payload);
        true
    }

    /// Activate a column, restoring parked data if present. Returns `true`
    /// when parked data was restored, `false` when an empty column was made.
    pub fn activate_chunk(&mut self, pos: ChunkPos) -> Result<bool, WorldError> {
        if self.chunks.contains_key(&pos) {
            return Ok(false);
        }
        match self.cold_chunks.remove(&pos) {
            Some(payload) => {
                let chunk = crate::snapshot::decode_chunk_sections(
                    pos,
                    self.default_state,
                    &payload,
                    usize::MAX,
                )?;
                self.chunks.insert(pos, chunk);
                Ok(true)
            }
            None => {
                self.chunks.insert(pos, Chunk::new(pos, self.default_state));
                Ok(false)
            }
        }
    }

    /// Unload a chunk column, dropping active and parked block data. Persist a
    /// snapshot first if the data must survive (lifecycle policy is explicit).
    pub fn unload_chunk(&mut self, pos: ChunkPos) -> bool {
        let removed = self.chunks.remove(&pos).is_some() | self.cold_chunks.remove(&pos).is_some();
        self.biomes.remove(&pos);
        if removed {
            self.revision += 1;
        }
        removed
    }

    pub fn is_chunk_loaded(&self, pos: ChunkPos) -> bool {
        self.chunks.contains_key(&pos)
    }

    pub fn loaded_chunks(&self) -> Vec<ChunkPos> {
        self.chunk_positions()
    }

    /// Evict chunks outside a square radius (Chebyshev, in chunks). Returns the
    /// evicted positions in deterministic order. This is the memory-policy
    /// primitive; callers decide when to snapshot.
    pub fn retain_chunks_within(&mut self, center: ChunkPos, radius: u32) -> Vec<ChunkPos> {
        let r = radius as i64;
        let mut evicted: Vec<ChunkPos> = self
            .chunks
            .keys()
            .chain(self.cold_chunks.keys())
            .copied()
            .filter(|p| {
                (p.x as i64 - center.x as i64).abs() > r || (p.z as i64 - center.z as i64).abs() > r
            })
            .collect();
        evicted.sort();
        evicted.dedup();
        for pos in &evicted {
            self.chunks.remove(pos);
            self.cold_chunks.remove(pos);
            self.biomes.remove(pos);
        }
        if !evicted.is_empty() {
            self.revision += 1;
        }
        evicted
    }

    pub(crate) fn chunk_map(&self) -> &HashMap<ChunkPos, Chunk> {
        &self.chunks
    }

    pub(crate) fn cold_chunk_map(&self) -> &HashMap<ChunkPos, Vec<u8>> {
        &self.cold_chunks
    }

    pub fn items(&self) -> &ItemEntityStore {
        &self.items
    }

    pub fn items_mut(&mut self) -> &mut ItemEntityStore {
        &mut self.items
    }

    pub fn spawn_item(
        &mut self,
        state: StateId,
        count: u8,
        position: [f64; 3],
        velocity: [f64; 3],
    ) -> Option<u64> {
        self.items.spawn(state, count, position, velocity)
    }

    pub fn remove_item(&mut self, id: u64) -> Option<ItemEntity> {
        self.items.remove(id)
    }

    pub fn item_count(&self) -> usize {
        self.items.len()
    }

    /// Ordinary (non-item) entities owned by this world.
    pub fn entities(&self) -> &EntityStore {
        &self.entities
    }

    /// Ordinary (non-item) entities owned by this world (mutable).
    pub fn entities_mut(&mut self) -> &mut EntityStore {
        &mut self.entities
    }

    /// Spawn an ordinary entity and return its stable id.
    pub fn spawn_entity(&mut self, kind: impl Into<String>, position: [f64; 3]) -> EntityId {
        self.entities.spawn(kind, position)
    }

    /// Remove an ordinary entity by id.
    pub fn remove_entity(&mut self, id: EntityId) -> Option<Entity> {
        self.entities.remove(id)
    }

    /// Number of ordinary entities in the world.
    pub fn entity_count(&self) -> usize {
        self.entities.len()
    }

    pub(crate) fn insert_persisted_items(
        &mut self,
        items: impl IntoIterator<Item = ItemEntity>,
    ) -> Result<(), WorldError> {
        self.items = ItemEntityStore::restore(items)?;
        Ok(())
    }

    pub fn set_entities(&mut self, entities: EntityStore) {
        self.entities = entities;
    }

    pub(crate) fn biome_map(&self) -> &HashMap<ChunkPos, BiomeId> {
        &self.biomes
    }

    pub(crate) fn insert_persisted_chunk(&mut self, chunk: Chunk) {
        self.chunks.insert(chunk.pos, chunk);
    }

    pub(crate) fn set_persisted_biome(&mut self, pos: ChunkPos, biome: BiomeId) {
        self.biomes.insert(pos, biome);
    }

    /// All chunk columns currently holding storage, in chunk-pos order.
    /// (`HashMap` iteration is nondeterministic; callers needing order must
    /// sort — this method exists for diagnostics, not for frame loops.)
    pub fn chunk_positions(&self) -> Vec<ChunkPos> {
        let mut v: Vec<_> = self.chunks.keys().copied().collect();
        v.sort();
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AIR: StateId = StateId(0);
    const STONE: StateId = StateId(1);

    #[test]
    fn unwritten_world_reads_as_default() {
        let w = World::new(AIR);
        assert_eq!(w.get_block(BlockPos::new(0, 64, 0)), AIR);
        assert_eq!(
            w.get_block(BlockPos::new(i32::MAX - 1, -64, i32::MAX - 1)),
            AIR
        );
        assert_eq!(w.revision(), 0);
    }

    #[test]
    fn set_block_creates_chunk_and_bumps_revision() {
        let mut w = World::new(AIR);
        let delta = w
            .set_block(BlockPos::new(100, 70, -40), STONE)
            .unwrap()
            .unwrap();
        assert_eq!(delta.new, STONE);
        assert_eq!(w.get_block(BlockPos::new(100, 70, -40)), STONE);
        assert_eq!(w.revision(), 1);
        assert_eq!(w.chunk_count(), 1);
    }

    #[test]
    fn no_op_write_does_not_bump_revision() {
        let mut w = World::new(AIR);
        assert!(w.set_block(BlockPos::new(0, 0, 0), AIR).unwrap().is_none());
        assert_eq!(w.revision(), 0);
        assert_eq!(w.chunk_count(), 0, "no-op write must not allocate a chunk");
    }

    #[test]
    fn rewrite_to_default_still_counts_as_change() {
        let mut w = World::new(AIR);
        w.set_block(BlockPos::new(1, 1, 1), STONE).unwrap();
        w.set_block(BlockPos::new(1, 1, 1), AIR).unwrap();
        assert_eq!(w.revision(), 2);
        assert_eq!(w.get_block(BlockPos::new(1, 1, 1)), AIR);
    }

    #[test]
    fn chunks_align_with_block_positions() {
        let mut w = World::new(AIR);
        // x=15 and x=16 are different chunks.
        w.set_block(BlockPos::new(15, 0, 0), STONE).unwrap();
        w.set_block(BlockPos::new(16, 0, 0), STONE).unwrap();
        assert_eq!(
            w.chunk_positions(),
            vec![ChunkPos::new(0, 0), ChunkPos::new(1, 0)]
        );
    }

    #[test]
    fn parked_chunk_reactivation_preserves_cells() {
        let mut w = World::new(AIR);
        w.set_block(BlockPos::new(0, 1, 0), STONE).unwrap();
        w.set_block(BlockPos::new(1, 1, 0), STONE).unwrap();
        let pos = ChunkPos::new(0, 0);
        assert!(w.park_chunk(pos));
        assert_eq!(w.get_block(BlockPos::new(0, 1, 0)), AIR);
        assert!(w.has_chunk_data(pos));
        assert_eq!(w.parked_chunk_count(), 1);
        assert!(w.activate_chunk(pos).unwrap());
        assert_eq!(w.get_block(BlockPos::new(0, 1, 0)), STONE);
        assert_eq!(w.get_block(BlockPos::new(1, 1, 0)), STONE);
        assert_eq!(w.parked_chunk_count(), 0);
    }

    #[test]
    fn set_block_activates_a_parked_chunk_before_writing() {
        let mut w = World::new(AIR);
        w.set_block(BlockPos::new(0, 1, 0), STONE).unwrap();
        assert!(w.park_chunk(ChunkPos::new(0, 0)));
        w.set_block(BlockPos::new(2, 1, 0), STONE).unwrap();
        assert_eq!(
            w.get_block(BlockPos::new(0, 1, 0)),
            STONE,
            "parked cells must not be lost by a later write"
        );
        assert_eq!(w.get_block(BlockPos::new(2, 1, 0)), STONE);
    }

    #[test]
    fn unloading_drops_parked_data() {
        let mut w = World::new(AIR);
        w.set_block(BlockPos::new(0, 1, 0), STONE).unwrap();
        assert!(w.park_chunk(ChunkPos::new(0, 0)));
        assert!(w.unload_chunk(ChunkPos::new(0, 0)));
        assert!(!w.has_chunk_data(ChunkPos::new(0, 0)));
        assert_eq!(w.parked_chunk_count(), 0);
        assert_eq!(w.total_chunk_count(), 0);
    }

    #[test]
    fn retain_chunks_within_evicts_parked_data_outside_radius() {
        let mut w = World::new(AIR);
        w.set_block(BlockPos::new(0, 1, 0), STONE).unwrap();
        w.set_block(BlockPos::new(160, 1, 0), STONE).unwrap();
        assert!(w.park_chunk(ChunkPos::new(0, 0)));
        assert!(w.park_chunk(ChunkPos::new(10, 0)));
        let evicted = w.retain_chunks_within(ChunkPos::new(0, 0), 2);
        assert_eq!(evicted, vec![ChunkPos::new(10, 0)]);
        assert_eq!(w.parked_chunk_count(), 1);
        assert!(w.has_chunk_data(ChunkPos::new(0, 0)));
        assert!(!w.has_chunk_data(ChunkPos::new(10, 0)));
    }

    #[test]
    fn entity_spawn_returns_stable_sequential_ids() {
        let mut w = World::new(AIR);
        let pig = w.spawn_entity("minecraft:pig", [1.0, 2.0, 3.0]);
        let cow = w.spawn_entity("minecraft:cow", [4.0, 5.0, 6.0]);
        assert_eq!(pig.0, 0);
        assert_eq!(cow.0, 1);
        assert_eq!(w.entity_count(), 2);
    }

    #[test]
    fn entity_lookup_mutation_and_removal() {
        let mut w = World::new(AIR);
        let id = w.spawn_entity("minecraft:pig", [1.0, 2.0, 3.0]);
        // Lookup.
        let e = w.entities().get(id).unwrap();
        assert_eq!(e.kind, "minecraft:pig");
        assert_eq!(e.position, [1.0, 2.0, 3.0]);
        // Mutation through the mutable accessor.
        w.entities_mut().get_mut(id).unwrap().position = [7.0, 8.0, 9.0];
        assert_eq!(w.entities().get(id).unwrap().position, [7.0, 8.0, 9.0]);
        // Removal.
        let removed = w.remove_entity(id).unwrap();
        assert_eq!(removed.kind, "minecraft:pig");
        assert!(w.entities().get(id).is_none());
        assert_eq!(w.entity_count(), 0);
    }

    #[test]
    fn remove_unknown_entity_returns_none() {
        let mut w = World::new(AIR);
        assert!(w.remove_entity(EntityId(42)).is_none());
        assert_eq!(w.entity_count(), 0);
    }

    #[test]
    fn entity_iteration_is_id_ordered() {
        let mut w = World::new(AIR);
        w.spawn_entity("minecraft:pig", [1.0, 0.0, 0.0]);
        w.spawn_entity("minecraft:cow", [2.0, 0.0, 0.0]);
        w.spawn_entity("minecraft:zombie", [3.0, 0.0, 0.0]);
        let ids: Vec<_> = w.entities().iter().map(|e| e.id).collect();
        assert_eq!(ids, vec![EntityId(0), EntityId(1), EntityId(2)]);
    }
}
