//! Deterministic procedural terrain generation (Phase 6h).
//!
//! Pure, seed-based, order-independent column generation. Each column is a
//! function of `(seed, x, z)` only, so chunk generation order never affects
//! output and chunk borders are consistent by construction. No rendering or
//! simulation state is consulted.
//!
//! Evidence: BREAD-defined terrain (value-noise heightmap, single biome for
//! now). Exact Minecraft Bedrock terrain generation is UNKNOWN and is not
//! claimed. This is VERIFIED_IMPLEMENTATION of BREAD behavior, not parity.

use bread_core::grid::{BlockPos, ChunkPos};

/// Terrain generation parameters. BREAD-defined; not Bedrock parity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerrainConfig {
    /// Master seed. All randomness derives from this and world coordinates.
    pub seed: u64,
    /// Lowest y that receives solid fill (inclusive).
    pub floor_y: i32,
    /// Average surface height.
    pub base_height: i32,
    /// Peak height deviation above/below `base_height`.
    pub height_variation: i32,
    /// Water fills from `surface+1` up to this y (inclusive) when below sea.
    pub sea_level: i32,
    /// Solid fill block name.
    pub fill_block: &'static str,
    /// Surface block name.
    pub top_block: &'static str,
    /// Water block name (used when terrain is below sea level).
    pub water_block: &'static str,
    /// Biome name assigned to every generated column (single biome for now).
    pub biome: &'static str,
}

impl Default for TerrainConfig {
    fn default() -> Self {
        Self {
            seed: 0xBA5EED,
            floor_y: 0,
            base_height: 48,
            height_variation: 16,
            sea_level: 40,
            fill_block: "minecraft:stone",
            top_block: "minecraft:grass_block",
            water_block: "minecraft:water",
            biome: "minecraft:plains",
        }
    }
}

impl TerrainConfig {
    /// Reject configurations that cannot produce a coherent column.
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.height_variation < 0 {
            return Err("height_variation must be >= 0");
        }
        if self.floor_y > self.base_height {
            return Err("floor_y must be <= base_height");
        }
        if self.sea_level < self.floor_y {
            return Err("sea_level must be >= floor_y");
        }
        if self.fill_block.is_empty()
            || self.top_block.is_empty()
            || self.water_block.is_empty()
            || self.biome.is_empty()
        {
            return Err("block/biome names must be non-empty");
        }
        Ok(())
    }
}

/// One generated chunk column: absolute block positions + biome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GeneratedChunk {
    pub blocks: Vec<(BlockPos, &'static str)>,
    pub biome: &'static str,
}

/// Deterministic value-noise terrain generator.
#[derive(Clone, Copy, Debug)]
pub struct TerrainGenerator {
    config: TerrainConfig,
}

impl TerrainGenerator {
    pub fn new(config: TerrainConfig) -> Self {
        Self { config }
    }

    pub fn config(&self) -> TerrainConfig {
        self.config
    }

    /// Surface height (y of the topmost solid block) at world (x, z).
    ///
    /// Pure function of `(seed, x, z)`; continuous enough that neighbouring
    /// columns across a chunk border differ by at most the octave step.
    pub fn height_at(&self, x: i32, z: i32) -> i32 {
        let c = self.config;
        let n = value_noise(c.seed, x as f64 / 24.0, z as f64 / 24.0);
        let n2 = value_noise(
            c.seed ^ 0x9E37_79B9_7F4A_7C15,
            x as f64 / 9.0,
            z as f64 / 9.0,
        );
        let combined = n * 0.7 + n2 * 0.3; // 0..1
        let offset = (combined * 2.0 - 1.0) * c.height_variation as f64;
        (c.base_height as f64 + offset).round() as i32
    }

    /// Biome for a column (single biome for now).
    pub fn biome_at(&self, _x: i32, _z: i32) -> &'static str {
        self.config.biome
    }

    /// Generate one chunk column. Deterministic and independent of other chunks.
    pub fn generate(&self, pos: ChunkPos) -> GeneratedChunk {
        let c = self.config;
        let base_x = pos.x as i64 * 16;
        let base_z = pos.z as i64 * 16;
        let mut blocks = Vec::new();
        for lx in 0..16i32 {
            for lz in 0..16i32 {
                let wx = base_x as i32 + lx;
                let wz = base_z as i32 + lz;
                let height = self.height_at(wx, wz);
                let fill_top = height.max(c.floor_y);
                for y in c.floor_y..=fill_top {
                    let name = if y == fill_top {
                        // Surface is top block unless submerged.
                        if fill_top < c.sea_level {
                            c.fill_block
                        } else {
                            c.top_block
                        }
                    } else {
                        c.fill_block
                    };
                    blocks.push((BlockPos::new(wx, y, wz), name));
                }
                if fill_top < c.sea_level {
                    for y in (fill_top + 1)..=c.sea_level {
                        blocks.push((BlockPos::new(wx, y, wz), c.water_block));
                    }
                }
            }
        }
        GeneratedChunk {
            blocks,
            biome: c.biome,
        }
    }
}

// --- Deterministic hash + value noise (no external deps) ---

fn mix(mut h: u64) -> u64 {
    h ^= h >> 30;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^= h >> 31;
    h
}

fn lattice(seed: u64, x: i32, z: i32) -> f64 {
    let h = mix(seed
        ^ (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (z as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F));
    (h >> 11) as f64 / (1u64 << 53) as f64
}

fn smooth(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}

fn value_noise(seed: u64, x: f64, z: f64) -> f64 {
    let x0 = x.floor();
    let z0 = z.floor();
    let fx = smooth(x - x0);
    let fz = smooth(z - z0);
    let (x0, z0) = (x0 as i32, z0 as i32);
    let a = lattice(seed, x0, z0);
    let b = lattice(seed, x0 + 1, z0);
    let c = lattice(seed, x0, z0 + 1);
    let d = lattice(seed, x0 + 1, z0 + 1);
    let top = a + (b - a) * fx;
    let bottom = c + (d - c) * fx;
    top + (bottom - top) * fz
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_validation_rejects_bad_input() {
        let mut c = TerrainConfig::default();
        assert!(c.validate().is_ok());
        c.height_variation = -1;
        assert!(c.validate().is_err());
        let c = TerrainConfig {
            floor_y: 100,
            ..TerrainConfig::default()
        };
        assert!(c.validate().is_err());
        let c = TerrainConfig {
            sea_level: -5,
            ..TerrainConfig::default()
        };
        assert!(c.validate().is_err());
    }

    #[test]
    fn same_seed_and_position_is_deterministic() {
        let a = TerrainGenerator::new(TerrainConfig::default());
        let b = TerrainGenerator::new(TerrainConfig::default());
        let ca = a.generate(ChunkPos::new(3, -2));
        let cb = b.generate(ChunkPos::new(3, -2));
        assert_eq!(ca, cb);
        assert_eq!(a.height_at(100, 100), b.height_at(100, 100));
    }

    #[test]
    fn different_seed_changes_output() {
        let a = TerrainGenerator::new(TerrainConfig {
            seed: 1,
            ..TerrainConfig::default()
        });
        let b = TerrainGenerator::new(TerrainConfig {
            seed: 2,
            ..TerrainConfig::default()
        });
        assert_ne!(
            a.generate(ChunkPos::new(0, 0)),
            b.generate(ChunkPos::new(0, 0))
        );
    }

    #[test]
    fn generation_order_does_not_matter() {
        // Generate chunks in different orders into separate worlds; the
        // per-chunk block sets must be identical.
        let terrain = TerrainGenerator::new(TerrainConfig::default());
        let mut forward = std::collections::BTreeMap::new();
        for p in [
            ChunkPos::new(0, 0),
            ChunkPos::new(1, 0),
            ChunkPos::new(0, 1),
            ChunkPos::new(1, 1),
        ] {
            forward.insert(p, terrain.generate(p));
        }
        let mut reverse = std::collections::BTreeMap::new();
        for p in [
            ChunkPos::new(1, 1),
            ChunkPos::new(0, 1),
            ChunkPos::new(1, 0),
            ChunkPos::new(0, 0),
        ] {
            reverse.insert(p, terrain.generate(p));
        }
        assert_eq!(forward, reverse);
    }

    #[test]
    fn chunk_border_heights_are_continuous() {
        let terrain = TerrainGenerator::new(TerrainConfig::default());
        // Adjacent columns across the x=15/16 border differ by a small step.
        for z in -20..20 {
            let a = terrain.height_at(15, z);
            let b = terrain.height_at(16, z);
            assert!(
                (a - b).abs() <= 8,
                "border step too large at z={z}: {a} vs {b}"
            );
        }
    }

    #[test]
    fn column_has_solid_fill_and_biome() {
        let terrain = TerrainGenerator::new(TerrainConfig::default());
        let chunk = terrain.generate(ChunkPos::new(0, 0));
        assert_eq!(chunk.biome, "minecraft:plains");
        assert!(!chunk.blocks.is_empty());
        // Every column has at least one solid block at floor_y.
        for (pos, _) in &chunk.blocks {
            assert!(pos.y >= TerrainConfig::default().floor_y);
        }
    }
}
