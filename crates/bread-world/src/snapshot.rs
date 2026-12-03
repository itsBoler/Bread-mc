//! Deterministic world snapshots (persistence).
//!
//! Format `BREADW01` v3, little-endian:
//! magic · version · state-name table · biome-name table · default state id ·
//! chunks (position, biome id or none, sections in Y order with RLE cells) ·
//! entities (id, kind, position, velocity) ·
//! item entities (id, state, count, position, velocity, age).
//!
//! v1 (no entity section) and v2 (no item section) remain decodable. State ids are not portable across
//! registries; the snapshot stores the canonical state-name list and rebuilds
//! the registry in id order. Biomes are stored by name table + id. Runtime
//! revision is derived state and resets to 0 after restore. The format is
//! deterministic: chunks/sections/entities are sorted, strings are
//! length-prefixed, and RLE runs cover exactly 4096 cells.

use std::collections::BTreeMap;

use bread_core::grid::ChunkPos;

use crate::biome::{BiomeId, BiomeRegistry};
use crate::block::{StateId, StateRegistry};
use crate::chunk::Chunk;
use crate::entity::{Entity, EntityId, EntityStore};
use crate::error::WorldError;
use crate::item_entity::ItemEntity;
use crate::section::Section;
use crate::world::World;

const MAGIC: &[u8; 8] = b"BREADW01";
const VERSION: u16 = 3;
const NO_BIOME: u16 = u16::MAX;

/// Restored world + the registries needed to interpret its ids.
pub struct WorldSnapshot {
    pub states: StateRegistry,
    pub biomes: BiomeRegistry,
    pub world: World,
    pub entities: EntityStore,
}

/// Serialize a world deterministically (empty entity store).
pub fn encode_world(world: &World, states: &StateRegistry, biomes: &BiomeRegistry) -> Vec<u8> {
    encode_world_with_entities(world, states, biomes, world.entities())
}

/// Serialize a world + entity store deterministically.
pub fn encode_world_with_entities(
    world: &World,
    states: &StateRegistry,
    biomes: &BiomeRegistry,
    entities: &EntityStore,
) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(MAGIC);
    put_u16(&mut out, VERSION);
    let state_names: Vec<&str> = states.names().collect();
    put_u32(&mut out, state_names.len() as u32);
    for name in state_names {
        put_str(&mut out, name);
    }
    let biome_names: Vec<&str> = biomes.names().collect();
    put_u32(&mut out, biome_names.len() as u32);
    for name in biome_names {
        put_str(&mut out, name);
    }
    put_u16(&mut out, world.default_state_id().0);

    enum Stored<'a> {
        Hot(&'a Chunk),
        Cold(&'a Vec<u8>),
    }
    let mut chunks: Vec<(ChunkPos, Stored<'_>)> = world
        .chunk_map()
        .iter()
        .map(|(pos, chunk)| (*pos, Stored::Hot(chunk)))
        .chain(
            world
                .cold_chunk_map()
                .iter()
                .map(|(pos, payload)| (*pos, Stored::Cold(payload))),
        )
        .collect();
    chunks.sort_by_key(|(pos, _)| *pos);
    put_u32(&mut out, chunks.len() as u32);
    for (pos, source) in chunks {
        put_i32(&mut out, pos.x);
        put_i32(&mut out, pos.z);
        let biome = world.biome_map().get(&pos).map(|b| b.0).unwrap_or(NO_BIOME);
        put_u16(&mut out, biome);
        match source {
            Stored::Hot(chunk) => out.extend_from_slice(&encode_chunk_sections(chunk)),
            Stored::Cold(payload) => out.extend_from_slice(payload),
        }
    }

    put_u32(&mut out, entities.len() as u32);
    for entity in entities.iter() {
        put_u64(&mut out, entity.id.0);
        put_str(&mut out, &entity.kind);
        for value in entity.position {
            put_f64(&mut out, value);
        }
        for value in entity.velocity {
            put_f64(&mut out, value);
        }
    }

    put_u32(&mut out, world.items().len() as u32);
    for item in world.items().iter() {
        put_u64(&mut out, item.id);
        put_u16(&mut out, item.state.0);
        out.push(item.count);
        for value in item.position {
            put_f64(&mut out, value);
        }
        for value in item.velocity {
            put_f64(&mut out, value);
        }
        put_u32(&mut out, item.age);
    }
    out
}

/// Encode one column's sections (section count + Y/RLE records). Shared by
/// active chunks and cold parked payloads, so both serialize identically.
pub(crate) fn encode_chunk_sections(chunk: &Chunk) -> Vec<u8> {
    let mut out = Vec::new();
    put_u32(&mut out, chunk.section_map().len() as u32);
    for (y, section) in chunk.section_map() {
        put_i32(&mut out, *y);
        let mut runs: Vec<(u16, u32)> = Vec::new();
        for cell in section.raw_cells() {
            match runs.last_mut() {
                Some((state, count)) if *state == cell.0 => *count += 1,
                _ => runs.push((cell.0, 1)),
            }
        }
        put_u32(&mut out, runs.len() as u32);
        for (state, count) in runs {
            put_u16(&mut out, state);
            put_u32(&mut out, count);
        }
    }
    out
}

/// Decode a standalone parked payload. `state_count` bounds state ids;
/// `usize::MAX` trusts internally generated payloads.
pub(crate) fn decode_chunk_sections(
    pos: ChunkPos,
    default: StateId,
    bytes: &[u8],
    state_count: usize,
) -> Result<Chunk, WorldError> {
    let mut r = Reader { bytes, at: 0 };
    let chunk = read_chunk_sections(&mut r, pos, default, state_count)?;
    if r.at != bytes.len() {
        return Err(WorldError::InvalidSnapshot("trailing chunk bytes".into()));
    }
    Ok(chunk)
}

fn read_chunk_sections(
    r: &mut Reader<'_>,
    pos: ChunkPos,
    default: StateId,
    state_count: usize,
) -> Result<Chunk, WorldError> {
    let section_count = r.u32()? as usize;
    let mut sections = BTreeMap::new();
    for _ in 0..section_count {
        let y = r.i32()?;
        let runs = r.u32()? as usize;
        let mut cells = Vec::with_capacity(4096);
        for _ in 0..runs {
            let state = StateId(r.u16()?);
            if state.0 as usize >= state_count {
                return Err(WorldError::InvalidSnapshot("state id out of range".into()));
            }
            let count = r.u32()? as usize;
            if cells.len() + count > 4096 {
                return Err(WorldError::InvalidSnapshot("section RLE overflow".into()));
            }
            cells.extend(std::iter::repeat_n(state, count));
        }
        if cells.len() != 4096 {
            return Err(WorldError::InvalidSnapshot("section RLE underflow".into()));
        }
        let section = Section::from_raw_cells(cells)
            .ok_or_else(|| WorldError::InvalidSnapshot("bad section".into()))?;
        if sections.insert(y, section).is_some() {
            return Err(WorldError::InvalidSnapshot("duplicate section".into()));
        }
    }
    Ok(Chunk::from_sections(pos, default, sections))
}

/// Restore a world snapshot, validating every length/id.
pub fn decode_world(bytes: &[u8]) -> Result<WorldSnapshot, WorldError> {
    let mut r = Reader { bytes, at: 0 };
    if r.bytes(8)? != MAGIC {
        return Err(WorldError::InvalidSnapshot("bad magic".into()));
    }
    let version = r.u16()?;
    if !(1..=VERSION).contains(&version) {
        return Err(WorldError::InvalidSnapshot(format!(
            "unsupported version {version}"
        )));
    }
    let state_count = r.u32()? as usize;
    let mut state_names = Vec::with_capacity(state_count);
    for _ in 0..state_count {
        state_names.push(r.string()?);
    }
    let states = StateRegistry::from_names(&state_names)?;
    let biome_count = r.u32()? as usize;
    let mut biome_names = Vec::with_capacity(biome_count);
    for _ in 0..biome_count {
        biome_names.push(r.string()?);
    }
    let biomes = BiomeRegistry::from_names(&biome_names);
    let default = StateId(r.u16()?);
    if default.0 as usize >= states.len() {
        return Err(WorldError::InvalidSnapshot(
            "default state out of range".into(),
        ));
    }
    let mut world = World::new(default);
    let chunk_count = r.u32()? as usize;
    let mut seen = std::collections::HashSet::new();
    for _ in 0..chunk_count {
        let x = r.i32()?;
        let z = r.i32()?;
        let pos = ChunkPos::new(x, z);
        if !seen.insert(pos) {
            return Err(WorldError::InvalidSnapshot("duplicate chunk".into()));
        }
        let biome = r.u16()?;
        if biome != NO_BIOME && biome as usize >= biomes.len() {
            return Err(WorldError::InvalidSnapshot("biome id out of range".into()));
        }
        let chunk = read_chunk_sections(&mut r, pos, default, states.len())?;
        world.insert_persisted_chunk(chunk);
        if biome != NO_BIOME {
            world.set_persisted_biome(pos, BiomeId(biome));
        }
    }
    let mut entities = Vec::new();
    if version >= 2 {
        let entity_count = r.u32()? as usize;
        entities.reserve(entity_count);
        for _ in 0..entity_count {
            let id = EntityId(r.u64()?);
            let kind = r.string()?;
            let mut position = [0.0; 3];
            for value in &mut position {
                *value = r.f64()?;
            }
            let mut velocity = [0.0; 3];
            for value in &mut velocity {
                *value = r.f64()?;
            }
            entities.push(Entity {
                id,
                kind,
                position,
                velocity,
            });
        }
    }
    let mut items = Vec::new();
    if version >= 3 {
        let item_count = r.u32()? as usize;
        for _ in 0..item_count {
            let id = r.u64()?;
            let state = StateId(r.u16()?);
            if state.0 as usize >= states.len() {
                return Err(WorldError::InvalidSnapshot(
                    "item state id out of range".into(),
                ));
            }
            let count = r.u8()?;
            let mut position = [0.0; 3];
            for value in &mut position {
                *value = r.f64()?;
            }
            let mut velocity = [0.0; 3];
            for value in &mut velocity {
                *value = r.f64()?;
            }
            let age = r.u32()?;
            items.push(ItemEntity {
                id,
                state,
                count,
                position,
                velocity,
                age,
            });
        }
    }
    if r.at != bytes.len() {
        return Err(WorldError::InvalidSnapshot("trailing bytes".into()));
    }
    let restored_entities = EntityStore::restore(entities)?;
    world.insert_persisted_items(items)?;
    world.set_entities(restored_entities.clone());
    Ok(WorldSnapshot {
        states,
        biomes,
        world,
        entities: restored_entities,
    })
}

fn put_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn put_i32(out: &mut Vec<u8>, v: i32) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn put_u64(out: &mut Vec<u8>, v: u64) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn put_f64(out: &mut Vec<u8>, v: f64) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn put_str(out: &mut Vec<u8>, s: &str) {
    put_u32(out, s.len() as u32);
    out.extend_from_slice(s.as_bytes());
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}
impl Reader<'_> {
    fn bytes(&mut self, n: usize) -> Result<&[u8], WorldError> {
        let end = self
            .at
            .checked_add(n)
            .filter(|e| *e <= self.bytes.len())
            .ok_or_else(|| WorldError::InvalidSnapshot("truncated".into()))?;
        let out = &self.bytes[self.at..end];
        self.at = end;
        Ok(out)
    }
    fn u8(&mut self) -> Result<u8, WorldError> {
        Ok(self.bytes(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, WorldError> {
        Ok(u16::from_le_bytes(self.bytes(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> Result<u32, WorldError> {
        Ok(u32::from_le_bytes(self.bytes(4)?.try_into().unwrap()))
    }
    fn i32(&mut self) -> Result<i32, WorldError> {
        Ok(i32::from_le_bytes(self.bytes(4)?.try_into().unwrap()))
    }
    fn u64(&mut self) -> Result<u64, WorldError> {
        Ok(u64::from_le_bytes(self.bytes(8)?.try_into().unwrap()))
    }
    fn f64(&mut self) -> Result<f64, WorldError> {
        Ok(f64::from_le_bytes(self.bytes(8)?.try_into().unwrap()))
    }
    fn string(&mut self) -> Result<String, WorldError> {
        let len = self.u32()? as usize;
        let raw = self.bytes(len)?;
        String::from_utf8(raw.to_vec())
            .map_err(|_| WorldError::InvalidSnapshot("non-UTF-8 name".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bread_core::grid::BlockPos;

    #[test]
    fn roundtrip_preserves_states_sections_biomes_and_negative_coords() {
        let mut states = StateRegistry::new();
        let air = states.register("minecraft:air").unwrap();
        let stone = states.register("minecraft:stone").unwrap();
        let stairs = states
            .register("minecraft:oak_stairs[facing=north,half=bottom]")
            .unwrap();
        let mut biomes = BiomeRegistry::new();
        let plains = biomes.register("minecraft:plains");
        let swamp = biomes.register("minecraft:swampland");
        let mut world = World::new(air);
        world.set_block(BlockPos::new(-1, 0, -1), stone).unwrap();
        world.set_block(BlockPos::new(-20, 17, 33), stairs).unwrap();
        world.set_block(BlockPos::new(40, -16, 9), stone).unwrap();
        world.set_biome_column(-1, -1, plains);
        world.set_biome_column(-20, 33, swamp);

        let bytes = encode_world(&world, &states, &biomes);
        let restored = decode_world(&bytes).unwrap();
        assert_eq!(
            restored.states.names().collect::<Vec<_>>(),
            states.names().collect::<Vec<_>>()
        );
        assert_eq!(restored.world.default_state_id(), air);
        for (pos, state) in [
            (BlockPos::new(-1, 0, -1), stone),
            (BlockPos::new(-20, 17, 33), stairs),
            (BlockPos::new(40, -16, 9), stone),
        ] {
            assert_eq!(restored.world.get_block(pos), state);
        }
        assert_eq!(restored.world.biome_at(-1, -1), plains);
        assert_eq!(restored.world.biome_at(-20, 33), swamp);
        let again = encode_world(&restored.world, &restored.states, &restored.biomes);
        assert_eq!(bytes, again, "snapshots must be deterministic");
    }

    #[test]
    fn truncated_or_corrupt_snapshots_fail_loudly() {
        let mut states = StateRegistry::new();
        let air = states.register("minecraft:air").unwrap();
        let world = World::new(air);
        let biomes = BiomeRegistry::new();
        let bytes = encode_world(&world, &states, &biomes);
        for cut in [0, 1, 7, 9, bytes.len() - 1] {
            assert!(decode_world(&bytes[..cut]).is_err(), "cut {cut}");
        }
        let mut bad = bytes.clone();
        bad[0] = b'X';
        assert!(decode_world(&bad).is_err());
    }

    #[test]
    fn chunk_lifecycle_eviction_is_deterministic() {
        let mut world = World::new(StateId(0));
        for pos in [
            ChunkPos::new(0, 0),
            ChunkPos::new(3, 0),
            ChunkPos::new(-3, 0),
            ChunkPos::new(0, 4),
        ] {
            world.load_chunk(pos);
        }
        assert!(!world.is_chunk_loaded(ChunkPos::new(4, 4)));
        let evicted = world.retain_chunks_within(ChunkPos::new(0, 0), 3);
        assert_eq!(evicted, vec![ChunkPos::new(0, 4)]);
        assert!(!world.is_chunk_loaded(ChunkPos::new(0, 4)));
        world.load_chunk(ChunkPos::new(0, 4));
        assert_eq!(world.get_block(BlockPos::new(0, 0, 64)), StateId(0));
        assert!(world.unload_chunk(ChunkPos::new(3, 0)));
        assert!(!world.unload_chunk(ChunkPos::new(3, 0)));
    }

    #[test]
    fn entities_roundtrip_with_world_deterministically() {
        let mut states = StateRegistry::new();
        let air = states.register("minecraft:air").unwrap();
        let stone = states.register("minecraft:stone").unwrap();
        let biomes = BiomeRegistry::new();
        let mut world = World::new(air);
        world.set_block(BlockPos::new(1, 2, 3), stone).unwrap();
        let mut entities = EntityStore::new();
        let pig = entities.spawn("minecraft:pig", [1.5, 2.0, 3.5]);
        entities.get_mut(pig).unwrap().velocity = [0.25, -0.5, 0.0];
        entities.spawn("minecraft:zombie", [-4.0, 60.0, 8.0]);

        let bytes = encode_world_with_entities(&world, &states, &biomes, &entities);
        let restored = decode_world(&bytes).unwrap();
        assert_eq!(restored.entities.len(), 2);
        assert_eq!(restored.entities.get(pig).unwrap().kind, "minecraft:pig");
        assert_eq!(
            restored.entities.get(pig).unwrap().velocity,
            [0.25, -0.5, 0.0]
        );
        let before = restored.entities.clone();
        let mut after = restored.entities.clone();
        assert_eq!(after.spawn("minecraft:cow", [0.0; 3]), EntityId(2));
        let again = encode_world_with_entities(
            &restored.world,
            &restored.states,
            &restored.biomes,
            &before,
        );
        assert_eq!(bytes, again, "entity snapshots must be deterministic");
    }

    #[test]
    fn item_entities_roundtrip_with_world() {
        let mut states = StateRegistry::new();
        let air = states.register("minecraft:air").unwrap();
        let stone = states.register("minecraft:stone").unwrap();
        let biomes = BiomeRegistry::new();
        let mut world = World::new(air);
        world
            .spawn_item(stone, 3, [1.5, 2.25, 3.5], [0.0, 1.0, 0.0])
            .unwrap();
        let bytes = encode_world(&world, &states, &biomes);
        let restored = decode_world(&bytes).unwrap();
        assert_eq!(restored.world.item_count(), 1);
        let item = restored.world.items().iter().next().unwrap();
        assert_eq!(item.state, stone);
        assert_eq!(item.count, 3);
        assert_eq!(item.position, [1.5, 2.25, 3.5]);
        let again = encode_world(&restored.world, &restored.states, &restored.biomes);
        assert_eq!(bytes, again);
    }

    #[test]
    fn corrupt_entity_sections_fail_loudly() {
        let mut states = StateRegistry::new();
        let air = states.register("minecraft:air").unwrap();
        let biomes = BiomeRegistry::new();
        let world = World::new(air);
        let mut entities = EntityStore::new();
        entities.spawn("minecraft:pig", [0.0; 3]);
        let bytes = encode_world_with_entities(&world, &states, &biomes, &entities);
        for cut in [bytes.len() - 1, bytes.len() - 9, bytes.len() - 20] {
            assert!(decode_world(&bytes[..cut]).is_err(), "truncated at {cut}");
        }
    }

    #[test]
    fn parked_chunks_survive_snapshot_roundtrip() {
        let mut states = StateRegistry::new();
        let air = states.register("minecraft:air").unwrap();
        let stone = states.register("minecraft:stone").unwrap();
        let biomes = BiomeRegistry::new();
        let mut world = World::new(air);
        world.set_block(BlockPos::new(5, 40, 5), stone).unwrap();
        assert!(world.park_chunk(ChunkPos::new(0, 0)));
        assert_eq!(world.parked_chunk_count(), 1);

        let bytes = encode_world(&world, &states, &biomes);
        let restored = decode_world(&bytes).unwrap();
        assert_eq!(
            restored.world.get_block(BlockPos::new(5, 40, 5)),
            stone,
            "parking must not drop block data from persistence"
        );
        assert_eq!(
            restored.world.parked_chunk_count(),
            0,
            "restored chunks are active on load"
        );
        let again = encode_world(&restored.world, &restored.states, &restored.biomes);
        assert_eq!(bytes, again);
    }
}
