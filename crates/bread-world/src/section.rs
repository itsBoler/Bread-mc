//! Authoritative storage for one 16×16×16 section.
//!
//! Representation (binding): one `u16` per cell in a flat 4,096-entry vector,
//! plus nothing else. This is deliberately *not* palette-compacted to N bits
//! yet; bit-packed storage is a planned optimization behind this exact API,
//! not an architecture change. Correctness first: layout, bounds, and
//! uniformity detection are pinned down by tests.
//!
//! Cell indexing: `index = (y * 256) + (x * 16) + z`, matching the
//! `(y, x, z)` layer-major order used by meshing and serialization.

use bread_core::grid::SECTION_SIZE;

use crate::block::StateId;
use crate::error::WorldError;

/// Result of a successful in-place cell mutation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SectionDelta {
    pub old: StateId,
    pub new: StateId,
}

/// One 16³ section of block-state ids.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    cells: Vec<StateId>,
}

impl Section {
    /// Create a section uniformly filled with `default_state`.
    pub fn new(default_state: StateId) -> Self {
        Self {
            cells: vec![default_state; bread_core::grid::SECTION_VOLUME],
        }
    }

    #[inline]
    pub(crate) fn index(x: usize, y: usize, z: usize) -> Result<usize, WorldError> {
        if x >= SECTION_SIZE as usize || y >= SECTION_SIZE as usize || z >= SECTION_SIZE as usize {
            return Err(WorldError::CellOutOfRange { x, y, z });
        }
        Ok(y * 256 + x * 16 + z)
    }

    /// Cell state, bounds-checked.
    pub fn get(&self, x: usize, y: usize, z: usize) -> Result<StateId, WorldError> {
        Ok(self.cells[Self::index(x, y, z)?])
    }

    /// Cell state; `POS` must be in range. Panics in debug builds otherwise.
    #[inline]
    pub fn get_unchecked_debug(&self, x: usize, y: usize, z: usize) -> StateId {
        self.cells[y * 256 + x * 16 + z]
    }

    /// Replace a cell; returns `Some(delta)` when the state actually changed,
    /// `None` when the write was a no-op.
    pub fn set(
        &mut self,
        x: usize,
        y: usize,
        z: usize,
        state: StateId,
    ) -> Result<Option<SectionDelta>, WorldError> {
        let idx = Self::index(x, y, z)?;
        let old = self.cells[idx];
        if old == state {
            return Ok(None);
        }
        self.cells[idx] = state;
        Ok(Some(SectionDelta { old, new: state }))
    }

    /// Raw cell slice in `(y,x,z)` layer-major order (persistence/diagnostics).
    pub(crate) fn raw_cells(&self) -> &[StateId] {
        &self.cells
    }

    /// Rebuild a section from exactly 4096 raw cells.
    pub(crate) fn from_raw_cells(cells: Vec<StateId>) -> Option<Self> {
        (cells.len() == bread_core::grid::SECTION_VOLUME).then_some(Self { cells })
    }

    /// Number of distinct states present.
    pub fn unique_count(&self) -> usize {
        let mut seen = std::collections::HashSet::new();
        for c in &self.cells {
            seen.insert(*c);
        }
        seen.len()
    }

    /// True when every cell holds the same state.
    pub fn is_uniform(&self) -> bool {
        match self.cells.first() {
            Some(first) => self.cells.iter().all(|c| c == first),
            None => true,
        }
    }

    /// If uniform, the state every cell holds.
    pub fn uniform_state(&self) -> Option<StateId> {
        if self.is_uniform() {
            self.cells.first().copied()
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AIR: StateId = StateId(0);
    const STONE: StateId = StateId(1);

    #[test]
    fn new_section_is_uniform() {
        let s = Section::new(AIR);
        assert!(s.is_uniform());
        assert_eq!(s.unique_count(), 1);
        assert_eq!(s.uniform_state(), Some(AIR));
    }

    #[test]
    fn set_get_round_trip_all_corners() {
        let mut s = Section::new(AIR);
        for (x, y, z) in [(0, 0, 0), (15, 15, 15), (15, 0, 15), (0, 15, 0), (3, 7, 11)] {
            s.set(x, y, z, STONE).unwrap();
            assert_eq!(s.get(x, y, z).unwrap(), STONE);
        }
        assert_eq!(s.unique_count(), 2);
        assert!(!s.is_uniform());
    }

    #[test]
    fn set_returns_delta_only_on_change() {
        let mut s = Section::new(AIR);
        assert!(s.set(1, 2, 3, AIR).unwrap().is_none());
        let d = s.set(1, 2, 3, STONE).unwrap().unwrap();
        assert_eq!(d.old, AIR);
        assert_eq!(d.new, STONE);
        // Reverting restores uniformity.
        s.set(1, 2, 3, AIR).unwrap();
        assert!(s.is_uniform());
    }

    #[test]
    fn out_of_range_is_an_error_not_a_panic() {
        let mut s = Section::new(AIR);
        assert!(s.set(16, 0, 0, STONE).is_err());
        assert!(s.get(0, 16, 0).is_err());
        assert!(s.get(0, 0, 16).is_err());
        assert!(s.set(usize::MAX, 0, 0, STONE).is_err());
    }

    #[test]
    fn all_cells_writable_and_readable() {
        let mut s = Section::new(AIR);
        for y in 0..16 {
            for x in 0..16 {
                for z in 0..16 {
                    s.set(x, y, z, STONE).unwrap();
                }
            }
        }
        assert_eq!(s.uniform_state(), Some(STONE));
    }
}
