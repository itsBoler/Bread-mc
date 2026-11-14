//! Grid coordinate types.
//!
//! Conventions (binding for the whole engine):
//! - Sections are 16×16×16 blocks (Minecraft's storage section).
//! - Chunk columns are 16×16 in X/Z. Section Y is the *section* Y index.
//! - `div_euclid`/`rem_euclid` are used so negative coordinates floor correctly.

/// Edge length of a storage section (and of a chunk column in X/Z).
pub const SECTION_SIZE: i32 = 16;
pub const SECTION_VOLUME: usize = 4096;
pub const SECTION_AREA: usize = 256;

/// Chunk-column coordinate (16×16 in X/Z).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ChunkPos {
    pub x: i32,
    pub z: i32,
}

impl ChunkPos {
    pub const fn new(x: i32, z: i32) -> Self {
        Self { x, z }
    }

    /// Chunk that contains the given block-space X/Z.
    pub fn from_block(x: i32, z: i32) -> Self {
        Self::new(x.div_euclid(SECTION_SIZE), z.div_euclid(SECTION_SIZE))
    }
}

/// Section coordinate (one 16³ voxel section). `y` is the section index, not the block Y.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SectionPos {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl SectionPos {
    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        Self { x, y, z }
    }

    /// Section that contains the given block position.
    pub fn from_block(x: i32, y: i32, z: i32) -> Self {
        Self::new(
            x.div_euclid(SECTION_SIZE),
            y.div_euclid(SECTION_SIZE),
            z.div_euclid(SECTION_SIZE),
        )
    }

    pub const fn chunk(&self) -> ChunkPos {
        ChunkPos::new(self.x, self.z)
    }

    /// Block-space origin (minimum corner) of this section.
    pub const fn block_origin(&self) -> BlockPos {
        BlockPos {
            x: self.x * SECTION_SIZE,
            y: self.y * SECTION_SIZE,
            z: self.z * SECTION_SIZE,
        }
    }
}

/// Absolute block position.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BlockPos {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl BlockPos {
    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        Self { x, y, z }
    }

    pub fn section(&self) -> SectionPos {
        SectionPos::from_block(self.x, self.y, self.z)
    }

    pub fn chunk(&self) -> ChunkPos {
        ChunkPos::new(
            self.x.div_euclid(SECTION_SIZE),
            self.z.div_euclid(SECTION_SIZE),
        )
    }

    /// Local cell index within the owning section, using euclid rem for negatives.
    pub fn local_in_section(&self) -> (usize, usize, usize) {
        (
            self.x.rem_euclid(SECTION_SIZE) as usize,
            self.y.rem_euclid(SECTION_SIZE) as usize,
            self.z.rem_euclid(SECTION_SIZE) as usize,
        )
    }

    /// Local cell index within the owning chunk column (X/Z in 0..16).
    pub fn local_in_chunk(&self) -> (usize, usize) {
        (
            self.x.rem_euclid(SECTION_SIZE) as usize,
            self.z.rem_euclid(SECTION_SIZE) as usize,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_from_block_floors_for_negative_coords() {
        assert_eq!(ChunkPos::from_block(0, 0), ChunkPos::new(0, 0));
        assert_eq!(ChunkPos::from_block(15, 15), ChunkPos::new(0, 0));
        assert_eq!(ChunkPos::from_block(16, 0), ChunkPos::new(1, 0));
        assert_eq!(ChunkPos::from_block(-1, -1), ChunkPos::new(-1, -1));
        assert_eq!(ChunkPos::from_block(-16, -16), ChunkPos::new(-1, -1));
        assert_eq!(ChunkPos::from_block(-17, 31), ChunkPos::new(-2, 1));
    }

    #[test]
    fn section_from_block_floors_for_negative_coords() {
        assert_eq!(SectionPos::from_block(0, 0, 0), SectionPos::new(0, 0, 0));
        assert_eq!(SectionPos::from_block(15, 15, 15), SectionPos::new(0, 0, 0));
        assert_eq!(SectionPos::from_block(16, 16, 16), SectionPos::new(1, 1, 1));
        assert_eq!(
            SectionPos::from_block(-1, -1, -1),
            SectionPos::new(-1, -1, -1)
        );
    }

    #[test]
    fn section_block_origin_round_trips() {
        let s = SectionPos::new(-2, 3, 1);
        let origin = s.block_origin();
        assert_eq!(origin, BlockPos::new(-32, 48, 16));
        assert_eq!(origin.section(), s);
    }

    #[test]
    fn local_indices_are_non_negative() {
        assert_eq!(BlockPos::new(-1, -1, -1).local_in_section(), (15, 15, 15));
        assert_eq!(BlockPos::new(-1, -1, -1).local_in_chunk(), (15, 15));
        assert_eq!(BlockPos::new(17, 17, 17).local_in_section(), (1, 1, 1));
    }
}
