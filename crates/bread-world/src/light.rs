//! Dynamic block-light storage and deterministic propagation (Phase 5a).
//!
//! Lighting is **derived, authoritative-adjacent** state: block light levels
//! (0–15) are computed from the authoritative block data in [`World`] and kept
//! in a separate [`LightStore`] owned by the engine/game layer. The renderer
//! only ever reads baked values; the GPU is never a source of gameplay state.
//!
//! Model (BREAD-defined; exact Bedrock lighting is UNKNOWN and not claimed):
//! - One block-light channel, 0–15, emitted by source blocks and attenuated by
//!   opaque blocks; light spreads to the 6 face neighbours, losing 1 per step.
//! - Recompute is a bounded flood over a 3×3 chunk box around an edit. Because
//!   the light range (15) is below one chunk (16), sources outside the box
//!   cannot affect the centre column, so the result is independent of
//!   generation/processing order (max is commutative).
//! - Light is **not persisted**; it is recomputed deterministically from blocks
//!   on load, so saves stay compatible and stale light can never survive.

use std::collections::{BTreeMap, HashMap, VecDeque};

use bread_core::grid::{BlockPos, ChunkPos};

use crate::block::StateId;
use crate::world::World;

/// Blocks per section edge.
const SIDE: usize = 16;
/// Blocks per section.
const SECTION_BLOCKS: usize = SIDE * SIDE * SIDE;

/// One 16³ section of block-light levels (0–15), one byte per block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LightSection {
    levels: Vec<u8>,
}

impl LightSection {
    fn new() -> Self {
        Self {
            levels: vec![0; SECTION_BLOCKS],
        }
    }

    #[inline]
    fn index(lx: usize, ly: usize, lz: usize) -> usize {
        (ly << 8) | (lz << 4) | lx
    }

    pub fn get(&self, lx: usize, ly: usize, lz: usize) -> u8 {
        self.levels[Self::index(lx, ly, lz)]
    }

    pub fn set(&mut self, lx: usize, ly: usize, lz: usize, level: u8) {
        let i = Self::index(lx, ly, lz);
        self.levels[i] = level.min(15);
    }

    pub fn is_empty(&self) -> bool {
        self.levels.iter().all(|l| *l == 0)
    }
}

/// Block-light levels per chunk column, sparse by section Y.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LightStore {
    columns: HashMap<ChunkPos, BTreeMap<i32, LightSection>>,
}

impl LightStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Light level at any block position (0 when unset).
    pub fn get(&self, pos: BlockPos) -> u8 {
        let sy = pos.y.div_euclid(SIDE as i32);
        let (lx, ly, lz) = pos.local_in_section();
        self.columns
            .get(&pos.chunk())
            .and_then(|m| m.get(&sy))
            .map(|s| s.get(lx, ly, lz))
            .unwrap_or(0)
    }

    fn set(&mut self, pos: BlockPos, level: u8) {
        let sy = pos.y.div_euclid(SIDE as i32);
        let (lx, ly, lz) = pos.local_in_section();
        let column = self.columns.entry(pos.chunk()).or_default();
        let section = column.entry(sy).or_insert_with(LightSection::new);
        section.set(lx, ly, lz, level);
    }

    /// Drop all light in a column.
    pub fn clear_column(&mut self, pos: ChunkPos) {
        self.columns.remove(&pos);
    }

    /// Columns with any light, ascending (deterministic).
    pub fn lit_columns(&self) -> Vec<ChunkPos> {
        let mut v: Vec<_> = self
            .columns
            .iter()
            .filter(|(_, m)| m.values().any(|s| !s.is_empty()))
            .map(|(p, _)| *p)
            .collect();
        v.sort();
        v
    }
}

/// Recompute block light over the 3×3 chunk box centred on `center`.
///
/// `emission(state)` returns a source's light level (0 = not a source);
/// `transparent(state)` returns whether light passes through a block. Deterministic
/// and order-independent. Only the box columns are written.
pub fn recompute_region(
    world: &World,
    light: &mut LightStore,
    center: ChunkPos,
    emission: impl Fn(StateId) -> u8,
    transparent: impl Fn(StateId) -> bool,
) {
    // Write region: the edited chunk and its immediate neighbours (3×3). Only
    // these columns are (re)computed and owned by this call.
    let mut write_chunks = Vec::new();
    for dx in -1..=1i32 {
        for dz in -1..=1i32 {
            write_chunks.push(ChunkPos::new(center.x + dx, center.z + dz));
        }
    }
    for pos in &write_chunks {
        light.clear_column(*pos);
    }

    let in_write = |p: BlockPos| -> bool {
        let c = p.chunk();
        (c.x - center.x).abs() <= 1 && (c.z - center.z).abs() <= 1
    };

    let mut queue: VecDeque<(BlockPos, u8)> = VecDeque::new();
    // Seed from every source within one chunk of the write region (5×5). A
    // source up to 15 blocks outside the write region can still reach it, so
    // the seed region must extend one chunk beyond the write region on each
    // side; otherwise external contributions would be erased. Only existing
    // sections are scanned (unloaded columns hold no sources).
    for dx in -2..=2i32 {
        for dz in -2..=2i32 {
            let chunk = ChunkPos::new(center.x + dx, center.z + dz);
            let Some(column) = world.chunk(chunk) else {
                continue;
            };
            let base_x = chunk.x as i64 * SIDE as i64;
            let base_z = chunk.z as i64 * SIDE as i64;
            for sy in column.section_ys() {
                for ly in 0..SIDE {
                    let y = sy * SIDE as i32 + ly as i32;
                    for lx in 0..SIDE {
                        for lz in 0..SIDE {
                            let wx = (base_x + lx as i64) as i32;
                            let wz = (base_z + lz as i64) as i32;
                            let p = BlockPos::new(wx, y, wz);
                            let e = emission(world.get_block(p));
                            if e > 0 {
                                if in_write(p) {
                                    light.set(p, e);
                                }
                                queue.push_back((p, e));
                            }
                        }
                    }
                }
            }
        }
    }

    while let Some((p, level)) = queue.pop_front() {
        if level <= 1 {
            continue;
        }
        let next = level - 1;
        for (dx, dy, dz) in [
            (-1, 0, 0),
            (1, 0, 0),
            (0, -1, 0),
            (0, 1, 0),
            (0, 0, -1),
            (0, 0, 1),
        ] {
            let n = BlockPos::new(p.x + dx, p.y + dy, p.z + dz);
            if !in_write(n) {
                continue; // only the write region is recomputed
            }
            let state = world.get_block(n);
            if !transparent(state) {
                continue;
            }
            if light.get(n) < next {
                light.set(n, next);
                queue.push_back((n, next));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::StateRegistry;

    const AIR: StateId = StateId(0);
    const STONE: StateId = StateId(1);
    const GLOW: StateId = StateId(2);

    fn world_with_floor() -> World {
        let mut w = World::new(AIR);
        for x in -4..=4 {
            for z in -4..=4 {
                w.set_block(BlockPos::new(x, 0, z), STONE).unwrap();
            }
        }
        w
    }

    fn emission(state: StateId) -> u8 {
        if state == GLOW { 15 } else { 0 }
    }

    fn transparent(state: StateId) -> bool {
        state != STONE
    }

    #[test]
    fn light_spreads_and_attenuates() {
        let mut w = world_with_floor();
        w.set_block(BlockPos::new(0, 1, 0), GLOW).unwrap();
        let mut light = LightStore::new();
        recompute_region(&w, &mut light, ChunkPos::new(0, 0), emission, transparent);
        assert_eq!(light.get(BlockPos::new(0, 1, 0)), 15);
        assert_eq!(light.get(BlockPos::new(1, 1, 0)), 14);
        assert_eq!(light.get(BlockPos::new(2, 1, 0)), 13);
        // Opaque floor blocks light.
        assert_eq!(light.get(BlockPos::new(0, 0, 0)), 0);
    }

    #[test]
    fn recompute_is_deterministic_and_order_independent() {
        let mut w = world_with_floor();
        w.set_block(BlockPos::new(0, 1, 0), GLOW).unwrap();
        w.set_block(BlockPos::new(3, 1, 2), GLOW).unwrap();
        let mut a = LightStore::new();
        recompute_region(&w, &mut a, ChunkPos::new(0, 0), emission, transparent);
        // Recompute in a different order / repeated; must be identical.
        let mut b = LightStore::new();
        recompute_region(&w, &mut b, ChunkPos::new(0, 0), emission, transparent);
        recompute_region(&w, &mut b, ChunkPos::new(0, 0), emission, transparent);
        assert_eq!(a, b);
    }

    #[test]
    fn chunk_boundary_light_crosses() {
        let mut w = world_with_floor();
        // Source just inside chunk 0 near the x=15/16 border.
        w.set_block(BlockPos::new(15, 1, 0), GLOW).unwrap();
        let mut light = LightStore::new();
        recompute_region(&w, &mut light, ChunkPos::new(0, 0), emission, transparent);
        // Light reaches the neighbouring chunk (x=16 -> level 14).
        assert_eq!(light.get(BlockPos::new(16, 1, 0)), 14);
        assert_eq!(light.get(BlockPos::new(17, 1, 0)), 13);
    }

    #[test]
    fn removing_source_clears_light_on_recompute() {
        let mut w = world_with_floor();
        w.set_block(BlockPos::new(0, 1, 0), GLOW).unwrap();
        let mut light = LightStore::new();
        recompute_region(&w, &mut light, ChunkPos::new(0, 0), emission, transparent);
        assert!(light.get(BlockPos::new(2, 1, 0)) > 0);
        // Break the source.
        w.set_block(BlockPos::new(0, 1, 0), AIR).unwrap();
        recompute_region(&w, &mut light, ChunkPos::new(0, 0), emission, transparent);
        assert_eq!(light.get(BlockPos::new(2, 1, 0)), 0);
    }

    /// Reproducible light-recompute baseline (run ignored in release):
    /// `cargo test --release -p bread-world --lib light_recompute_baseline -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn light_recompute_baseline() {
        let mut w = world_with_floor();
        w.set_block(BlockPos::new(0, 1, 0), GLOW).unwrap();
        w.set_block(BlockPos::new(0, 2, 0), GLOW).unwrap();
        let mut light = LightStore::new();
        let n = 50;
        let mut samples = Vec::with_capacity(n);
        for _ in 0..n {
            let start = std::time::Instant::now();
            recompute_region(&w, &mut light, ChunkPos::new(0, 0), emission, transparent);
            samples.push(start.elapsed().as_secs_f64() * 1000.0);
        }
        samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let total: f64 = samples.iter().sum();
        let lit: usize = light
            .lit_columns()
            .iter()
            .map(|c| {
                let base_x = c.x * 16;
                let base_z = c.z * 16;
                (0..16)
                    .flat_map(|lx| (0..16).map(move |lz| (lx, lz)))
                    .map(|(lx, lz)| {
                        (0..64)
                            .filter(|y| light.get(BlockPos::new(base_x + lx, *y, base_z + lz)) > 0)
                            .count()
                    })
                    .sum::<usize>()
            })
            .sum();
        println!(
            "LIGHT_RECOMPUTE_BASELINE iters={n} total_ms={total:.3} mean_ms={:.3} min_ms={:.3} median_ms={:.3} max_ms={:.3} lit_blocks={lit}",
            total / n as f64,
            samples[0],
            samples[n / 2],
            samples[n - 1],
        );
    }

    /// External source in chunk +2 (x=32) must keep lighting chunk +1 (x=31)
    /// after an unrelated edit + recompute in chunk 0.
    #[test]
    fn external_source_positive_x_is_preserved() {
        let mut w = World::new(AIR);
        w.set_block(BlockPos::new(32, 1, 0), GLOW).unwrap();
        let mut light = LightStore::new();
        recompute_region(&w, &mut light, ChunkPos::new(0, 0), emission, transparent);
        assert_eq!(light.get(BlockPos::new(31, 1, 0)), 14);
        assert_eq!(light.get(BlockPos::new(30, 1, 0)), 13);
        // Unrelated edit in chunk 0, then recompute: contribution must survive.
        w.set_block(BlockPos::new(5, 5, 5), STONE).unwrap();
        recompute_region(&w, &mut light, ChunkPos::new(0, 0), emission, transparent);
        assert_eq!(light.get(BlockPos::new(31, 1, 0)), 14);
    }

    #[test]
    fn external_source_negative_x_is_preserved() {
        let mut w = World::new(AIR);
        // x=-17 is in chunk -2 (x=-32..-17); reaches x=-16 (chunk -1).
        w.set_block(BlockPos::new(-17, 1, 0), GLOW).unwrap();
        let mut light = LightStore::new();
        recompute_region(&w, &mut light, ChunkPos::new(0, 0), emission, transparent);
        assert_eq!(light.get(BlockPos::new(-16, 1, 0)), 14);
        assert_eq!(light.get(BlockPos::new(-15, 1, 0)), 13);
    }

    #[test]
    fn external_source_positive_z_is_preserved() {
        let mut w = World::new(AIR);
        w.set_block(BlockPos::new(0, 1, 32), GLOW).unwrap();
        let mut light = LightStore::new();
        recompute_region(&w, &mut light, ChunkPos::new(0, 0), emission, transparent);
        assert_eq!(light.get(BlockPos::new(0, 1, 31)), 14);
    }

    #[test]
    fn external_source_negative_z_is_preserved() {
        let mut w = World::new(AIR);
        w.set_block(BlockPos::new(0, 1, -17), GLOW).unwrap();
        let mut light = LightStore::new();
        recompute_region(&w, &mut light, ChunkPos::new(0, 0), emission, transparent);
        assert_eq!(light.get(BlockPos::new(0, 1, -16)), 14);
    }

    #[test]
    fn vertical_source_spreads_down_and_up() {
        let mut w = World::new(AIR);
        w.set_block(BlockPos::new(0, 40, 0), GLOW).unwrap();
        let mut light = LightStore::new();
        recompute_region(&w, &mut light, ChunkPos::new(0, 0), emission, transparent);
        assert_eq!(light.get(BlockPos::new(0, 40, 0)), 15);
        assert_eq!(light.get(BlockPos::new(0, 39, 0)), 14);
        assert_eq!(light.get(BlockPos::new(0, 41, 0)), 14);
        assert_eq!(light.get(BlockPos::new(0, 30, 0)), 5);
    }

    /// Different source/edit insertion orders converge to the same light field.
    #[test]
    fn insertion_order_does_not_change_light() {
        let coords: Vec<(i32, i32, i32)> = vec![
            (0, 1, 0),
            (3, 1, 2),
            (-2, 1, 1),
            (1, 2, -1),
            (32, 1, 0),
            (-17, 1, 0),
            (0, 1, 32),
            (0, 1, -17),
        ];
        let build = |order: &[usize]| {
            let mut w = World::new(AIR);
            for &i in order {
                let (x, y, z) = coords[i];
                w.set_block(BlockPos::new(x, y, z), GLOW).unwrap();
            }
            let mut light = LightStore::new();
            recompute_region(&w, &mut light, ChunkPos::new(0, 0), emission, transparent);
            light
        };
        let forward: Vec<usize> = (0..coords.len()).collect();
        let mut reverse = forward.clone();
        reverse.reverse();
        // A deterministic shuffle.
        let mut shuffled = forward.clone();
        let mut seed = 0x1234_5678u64;
        for i in (1..shuffled.len()).rev() {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let j = (seed >> 33) as usize % (i + 1);
            shuffled.swap(i, j);
        }
        let a = build(&forward);
        let b = build(&reverse);
        let c = build(&shuffled);
        assert_eq!(a, b);
        assert_eq!(a, c);
    }

    #[test]
    fn registry_states_are_opaque_handles() {
        // Sanity: StateId is just a handle; light logic never inspects names.
        let mut r = StateRegistry::new();
        let _g = r.register("minecraft:glowstone").unwrap();
        // The store treats ids opaquely; emission is caller-provided.
        let light = LightStore::new();
        assert_eq!(light.get(BlockPos::new(0, 0, 0)), 0);
    }
}
