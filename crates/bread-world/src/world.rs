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
use crate::error::WorldError;
use crate::section::SectionDelta;

/// The authoritative world. Owns all block state; nothing else holds it.
#[derive(Clone, Debug)]
pub struct World {
    default_state: StateId,
    chunks: HashMap<ChunkPos, Chunk>,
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

    /// Monotonic counter bumped on every effective block change.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn chunk_count(&self) -> usize {
        self.chunks.len()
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
}
