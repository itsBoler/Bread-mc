//! Deterministic chunk streaming policy (Phase 6d).
//!
//! The streamer owns no world data: given a center chunk and a radius it
//! activates missing columns and parks columns outside the hysteresis band.
//! Ordering is a total order `(distance², x, z)` so two engines fed the same
//! commands produce identical load/unload sequences and snapshots.
//!
//! Bedrock's exact chunk-streaming order is not published. This policy is
//! BREAD-defined infrastructure; it is not a Bedrock parity claim.

use bread_core::grid::ChunkPos;

use crate::error::WorldError;
use crate::world::World;

/// Streaming distances in chunks (Chebyshev).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamConfig {
    /// Load every column within this radius of the center.
    pub radius: u32,
    /// Keep already-loaded columns until they exceed this radius
    /// (hysteresis). Values below `radius` are raised to `radius`.
    pub keep_radius: u32,
}

impl StreamConfig {
    pub fn new(radius: u32, keep_radius: u32) -> Self {
        Self {
            radius,
            keep_radius: keep_radius.max(radius),
        }
    }

    pub fn effective_keep_radius(&self) -> u32 {
        self.keep_radius.max(self.radius)
    }
}

impl Default for StreamConfig {
    fn default() -> Self {
        Self::new(8, 10)
    }
}

/// Result of one streaming update.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StreamDelta {
    /// Newly activated columns, nearest first.
    pub loaded: Vec<ChunkPos>,
    /// Parked columns, farthest first.
    pub unloaded: Vec<ChunkPos>,
}

/// Deterministic chunk-streaming policy.
pub struct ChunkStreamer {
    config: StreamConfig,
    center: ChunkPos,
}

impl ChunkStreamer {
    pub fn new(config: StreamConfig, center: ChunkPos) -> Self {
        Self { config, center }
    }

    pub fn config(&self) -> StreamConfig {
        self.config
    }

    pub fn center(&self) -> ChunkPos {
        self.center
    }

    /// Apply the policy around `center`. Idempotent when nothing changed.
    ///
    /// Unloads run first (farthest first) so the active set never exceeds the
    /// previous budget by the load batch. Loads run nearest-first. Both orders
    /// are total and deterministic.
    pub fn update(
        &mut self,
        world: &mut World,
        center: ChunkPos,
    ) -> Result<StreamDelta, WorldError> {
        self.center = center;
        let radius = self.config.radius.min(MAX_STREAM_RADIUS) as i64;
        let keep = self.config.effective_keep_radius().min(MAX_STREAM_RADIUS) as i64;
        let mut delta = StreamDelta::default();

        let mut unload: Vec<ChunkPos> = world
            .loaded_chunks()
            .into_iter()
            .filter(|pos| chebyshev(*pos, center) > keep)
            .collect();
        unload.sort_by_key(|pos| std::cmp::Reverse(distance_key(*pos, center)));
        for pos in unload {
            if world.park_chunk(pos) {
                delta.unloaded.push(pos);
            }
        }

        let mut desired = Vec::new();
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                let x = center.x as i64 + dx;
                let z = center.z as i64 + dz;
                let (Ok(x), Ok(z)) = (i32::try_from(x), i32::try_from(z)) else {
                    continue;
                };
                let pos = ChunkPos::new(x, z);
                if !world.is_chunk_loaded(pos) {
                    desired.push(pos);
                }
            }
        }
        desired.sort_by_key(|pos| distance_key(*pos, center));
        for pos in desired {
            world.activate_chunk(pos)?;
            delta.loaded.push(pos);
        }
        Ok(delta)
    }
}

/// Upper bound on a single streaming radius. Large radii are a render-distance
/// policy decision; clamping keeps one call from exhausting memory.
pub const MAX_STREAM_RADIUS: u32 = 64;

fn chebyshev(a: ChunkPos, b: ChunkPos) -> i64 {
    (a.x as i64 - b.x as i64)
        .abs()
        .max((a.z as i64 - b.z as i64).abs())
}

fn distance_key(pos: ChunkPos, center: ChunkPos) -> (i64, i32, i32) {
    let dx = pos.x as i64 - center.x as i64;
    let dz = pos.z as i64 - center.z as i64;
    (dx * dx + dz * dz, pos.x, pos.z)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::StateId;
    use bread_core::grid::BlockPos;

    const AIR: StateId = StateId(0);
    const STONE: StateId = StateId(1);

    fn streamer(radius: u32, keep: u32) -> ChunkStreamer {
        ChunkStreamer::new(StreamConfig::new(radius, keep), ChunkPos::new(0, 0))
    }

    #[test]
    fn radius_one_loads_nine_columns_nearest_first() {
        let mut world = World::new(AIR);
        let mut s = streamer(1, 1);
        let delta = s.update(&mut world, ChunkPos::new(0, 0)).unwrap();
        assert_eq!(delta.loaded.len(), 9);
        assert_eq!(delta.loaded[0], ChunkPos::new(0, 0));
        assert!(delta.unloaded.is_empty());
        assert_eq!(world.loaded_chunks().len(), 9);
        for x in -1..=1 {
            for z in -1..=1 {
                assert!(world.is_chunk_loaded(ChunkPos::new(x, z)));
            }
        }
    }

    #[test]
    fn second_update_is_idempotent() {
        let mut world = World::new(AIR);
        let mut s = streamer(1, 1);
        s.update(&mut world, ChunkPos::new(0, 0)).unwrap();
        let again = s.update(&mut world, ChunkPos::new(0, 0)).unwrap();
        assert_eq!(again, StreamDelta::default());
        assert_eq!(world.loaded_chunks().len(), 9);
    }

    #[test]
    fn moving_beyond_keep_radius_parks_and_reactivates_data() {
        let mut world = World::new(AIR);
        let mut s = streamer(0, 0);
        world.set_block(BlockPos::new(0, 5, 0), STONE).unwrap();
        s.update(&mut world, ChunkPos::new(0, 0)).unwrap();

        let delta = s.update(&mut world, ChunkPos::new(4, 0)).unwrap();
        assert_eq!(delta.unloaded, vec![ChunkPos::new(0, 0)]);
        assert_eq!(delta.loaded, vec![ChunkPos::new(4, 0)]);
        assert_eq!(
            world.get_block(BlockPos::new(0, 5, 0)),
            AIR,
            "parked columns read as unloaded space"
        );
        assert_eq!(world.parked_chunk_count(), 1);

        let back = s.update(&mut world, ChunkPos::new(0, 0)).unwrap();
        assert_eq!(back.loaded, vec![ChunkPos::new(0, 0)]);
        assert_eq!(back.unloaded, vec![ChunkPos::new(4, 0)]);
        assert_eq!(
            world.get_block(BlockPos::new(0, 5, 0)),
            STONE,
            "reactivated columns restore their block data"
        );
    }

    #[test]
    fn hysteresis_keeps_columns_between_radius_and_keep_radius() {
        let mut world = World::new(AIR);
        let mut s = streamer(1, 2);
        s.update(&mut world, ChunkPos::new(0, 0)).unwrap();
        let delta = s.update(&mut world, ChunkPos::new(1, 0)).unwrap();
        assert!(delta.unloaded.is_empty(), "within keep radius");
        assert!(world.is_chunk_loaded(ChunkPos::new(-1, 0)));
        assert!(world.is_chunk_loaded(ChunkPos::new(2, 0)));
    }

    #[test]
    fn radius_zero_streams_exactly_one_column() {
        let mut world = World::new(AIR);
        let mut s = streamer(0, 0);
        let delta = s.update(&mut world, ChunkPos::new(-3, 7)).unwrap();
        assert_eq!(delta.loaded, vec![ChunkPos::new(-3, 7)]);
        assert_eq!(world.loaded_chunks(), vec![ChunkPos::new(-3, 7)]);
    }

    #[test]
    fn keep_radius_is_clamped_to_load_radius() {
        let cfg = StreamConfig::new(3, 1);
        assert_eq!(cfg.effective_keep_radius(), 3);
        let cfg = StreamConfig::new(2, 5);
        assert_eq!(cfg.effective_keep_radius(), 5);
    }

    #[test]
    fn delta_ordering_is_distance_then_position() {
        let mut world = World::new(AIR);
        let mut s = streamer(1, 1);
        let delta = s.update(&mut world, ChunkPos::new(0, 0)).unwrap();
        let expected = vec![
            ChunkPos::new(0, 0),
            ChunkPos::new(-1, 0),
            ChunkPos::new(0, -1),
            ChunkPos::new(0, 1),
            ChunkPos::new(1, 0),
            ChunkPos::new(-1, -1),
            ChunkPos::new(-1, 1),
            ChunkPos::new(1, -1),
            ChunkPos::new(1, 1),
        ];
        assert_eq!(delta.loaded, expected);
        assert!(chebyshev(ChunkPos::new(0, 0), ChunkPos::new(1, 1)) == 1);
    }
}
