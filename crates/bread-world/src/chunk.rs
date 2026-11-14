//! Chunk columns: sparse maps of sections keyed by section Y.
//!
//! Sparse on purpose: Bedrock exposes hundreds of blocks of vertical range,
//! almost none of it non-air near sea level. Unloaded cells resolve to the
//! world default outside this crate; inside a chunk, absent sections are
//! uniform-default (callers must not assume presence).

use std::collections::BTreeMap;

use bread_core::grid::{BlockPos, ChunkPos};

use crate::block::StateId;
use crate::error::WorldError;
use crate::section::{Section, SectionDelta};

/// One 16×16 chunk column.
#[derive(Clone, Debug)]
pub struct Chunk {
    pub pos: ChunkPos,
    default_state: StateId,
    sections: BTreeMap<i32, Section>,
}

impl Chunk {
    pub fn new(pos: ChunkPos, default_state: StateId) -> Self {
        Self {
            pos,
            default_state,
            sections: BTreeMap::new(),
        }
    }

    pub fn section_count(&self) -> usize {
        self.sections.len()
    }

    pub fn section(&self, y: i32) -> Option<&Section> {
        self.sections.get(&y)
    }

    /// Block state at absolute block position; `None` when the owning section
    /// has never been touched by a write (callers fall back to world default).
    pub fn get_block(&self, pos: BlockPos) -> StateId {
        let (lx, ly, lz) = pos.local_in_section();
        let sy = pos.y.div_euclid(bread_core::grid::SECTION_SIZE);
        match self.sections.get(&sy) {
            Some(section) => section.get_unchecked_debug(lx, ly, lz),
            None => self.default_state,
        }
    }

    /// Set a block at an absolute position owned by this chunk.
    ///
    /// Returns `Some(delta)` only when the state changed. A no-op write that
    /// matches uniform default state never allocates a section.
    pub fn set_block(
        &mut self,
        pos: BlockPos,
        state: StateId,
    ) -> Result<Option<SectionDelta>, WorldError> {
        let (lx, ly, lz) = pos.local_in_section();
        let sy = pos.y.div_euclid(bread_core::grid::SECTION_SIZE);
        if let Some(section) = self.sections.get_mut(&sy) {
            return section.set(lx, ly, lz, state);
        }
        if state == self.default_state {
            return Ok(None);
        }
        let mut section = Section::new(self.default_state);
        let delta = section.set(lx, ly, lz, state)?;
        self.sections.insert(sy, section);
        Ok(delta)
    }

    /// All present section Y indices, ascending — deterministic iteration.
    pub fn section_ys(&self) -> impl Iterator<Item = i32> + '_ {
        self.sections.keys().copied()
    }

    /// Sections in deterministic Y order (persistence).
    pub(crate) fn section_map(&self) -> &BTreeMap<i32, Section> {
        &self.sections
    }

    /// Rebuild a chunk from persisted sections.
    pub(crate) fn from_sections(
        pos: ChunkPos,
        default_state: StateId,
        sections: BTreeMap<i32, Section>,
    ) -> Self {
        Self {
            pos,
            default_state,
            sections,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AIR: StateId = StateId(0);
    const STONE: StateId = StateId(1);

    #[test]
    fn missing_section_reads_as_default() {
        let c = Chunk::new(ChunkPos::new(0, 0), AIR);
        assert_eq!(c.get_block(BlockPos::new(3, 70, 9)), AIR);
        assert_eq!(c.section_count(), 0);
    }

    #[test]
    fn set_then_get() {
        let mut c = Chunk::new(ChunkPos::new(2, -1), AIR);
        let p = BlockPos::new(33, 65, -10); // chunk x = 2 (0..16, 17..32, 33..48), z = -1
        c.set_block(p, STONE).unwrap();
        assert_eq!(c.get_block(p), STONE);
        assert_eq!(c.section_count(), 1);
    }

    #[test]
    fn set_is_noop_returns_none() {
        let mut c = Chunk::new(ChunkPos::new(0, 0), AIR);
        assert!(c.set_block(BlockPos::new(0, 0, 0), AIR).unwrap().is_none());
        assert_eq!(
            c.section_count(),
            0,
            "no-op write must not allocate storage"
        );
    }

    #[test]
    fn sections_over_vertical_range_are_independent() {
        let mut c = Chunk::new(ChunkPos::new(0, 0), AIR);
        c.set_block(BlockPos::new(0, -64, 0), STONE).unwrap();
        c.set_block(BlockPos::new(0, 320, 0), STONE).unwrap();
        assert_eq!(c.section_count(), 2);
        let ys: Vec<i32> = c.section_ys().collect();
        assert_eq!(ys, vec![-4, 20]);
    }
}
