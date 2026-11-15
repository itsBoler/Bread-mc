//! Simulation snapshot container (`BREADSIM1`).
//!
//! Wraps a world snapshot plus runtime state that is not part of the world:
//! scheduler tick, pending block updates, counters, and opaque redstone
//! timer/pulse bytes. World-only `BREADW01` snapshots remain readable by the
//! engine for backward compatibility.

use bread_simulation::{BlockUpdate, BlockUpdateKind, BlockUpdateQueue};

const CONTAINER_MAGIC: &[u8; 8] = b"BREADSIM";
const CONTAINER_VERSION: u16 = 1;

#[derive(Debug, thiserror::Error)]
pub enum SimulationStateError {
    #[error("invalid simulation snapshot: {0}")]
    Invalid(String),
}

/// Decoded simulation runtime state.
pub struct SimulationSnapshot {
    pub tick: u64,
    pub block_updates: BlockUpdateQueue,
    pub block_updates_processed: u64,
    pub redstone_changes: u64,
    pub redstone: Option<Vec<u8>>,
}

/// Wrap world + simulation bytes in a deterministic container.
pub fn wrap(world: &[u8], simulation: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(16 + world.len() + simulation.len());
    out.extend_from_slice(CONTAINER_MAGIC);
    put_u16(&mut out, CONTAINER_VERSION);
    put_u32(&mut out, world.len() as u32);
    out.extend_from_slice(world);
    put_u32(&mut out, simulation.len() as u32);
    out.extend_from_slice(simulation);
    out
}

type ContainerParts<'a> = Option<(&'a [u8], &'a [u8])>;

/// Split a container. Returns `None` for a raw `BREADW01` snapshot.
pub fn unwrap_container(bytes: &[u8]) -> Result<ContainerParts<'_>, SimulationStateError> {
    if bytes.len() < CONTAINER_MAGIC.len() || &bytes[..8] != CONTAINER_MAGIC.as_slice() {
        return Ok(None);
    }
    let mut r = Reader { bytes, at: 8 };
    if r.u16()? != CONTAINER_VERSION {
        return Err(invalid("unsupported container version"));
    }
    let world_len = r.u32()? as usize;
    let world_start = r.at;
    r.bytes(world_len)?;
    let world_end = r.at;
    let sim_len = r.u32()? as usize;
    let sim_start = r.at;
    r.bytes(sim_len)?;
    let sim_end = r.at;
    if r.at != bytes.len() {
        return Err(invalid("trailing container bytes"));
    }
    Ok(Some((
        &bytes[world_start..world_end],
        &bytes[sim_start..sim_end],
    )))
}

/// Encode scheduler tick, pending updates, counters and redstone bytes.
pub fn encode_simulation(
    tick: u64,
    queue: &BlockUpdateQueue,
    block_updates_processed: u64,
    redstone_changes: u64,
    redstone: Option<&[u8]>,
) -> Vec<u8> {
    let mut out = Vec::new();
    put_u16(&mut out, CONTAINER_VERSION);
    put_u64(&mut out, tick);
    put_u32(&mut out, queue.len() as u32);
    for update in queue.entries() {
        put_u64(&mut out, update.fire_tick);
        put_u64(&mut out, update.sequence);
        put_i32(&mut out, update.pos.x);
        put_i32(&mut out, update.pos.y);
        put_i32(&mut out, update.pos.z);
        out.push(update.kind.to_u8());
    }
    put_u64(&mut out, queue.next_sequence());
    put_u64(&mut out, block_updates_processed);
    put_u64(&mut out, redstone_changes);
    match redstone {
        Some(bytes) => {
            out.push(1);
            put_u32(&mut out, bytes.len() as u32);
            out.extend_from_slice(bytes);
        }
        None => out.push(0),
    }
    out
}

pub fn decode_simulation(bytes: &[u8]) -> Result<SimulationSnapshot, SimulationStateError> {
    let mut r = Reader { bytes, at: 0 };
    if r.u16()? != CONTAINER_VERSION {
        return Err(invalid("unsupported simulation version"));
    }
    let tick = r.u64()?;
    let count = r.u32()? as usize;
    let mut updates = Vec::new();
    for _ in 0..count {
        let fire_tick = r.u64()?;
        let sequence = r.u64()?;
        let pos = bread_core::grid::BlockPos::new(r.i32()?, r.i32()?, r.i32()?);
        let kind = BlockUpdateKind::from_u8(r.u8()?)
            .ok_or_else(|| invalid("unknown block-update kind"))?;
        updates.push(BlockUpdate {
            fire_tick,
            sequence,
            pos,
            kind,
        });
    }
    let next_sequence = r.u64()?;
    let block_updates = BlockUpdateQueue::from_entries(updates, next_sequence)
        .ok_or_else(|| invalid("duplicate update or invalid sequence"))?;
    let block_updates_processed = r.u64()?;
    let redstone_changes = r.u64()?;
    let redstone = match r.u8()? {
        0 => None,
        1 => {
            let len = r.u32()? as usize;
            Some(r.bytes(len)?.to_vec())
        }
        _ => return Err(invalid("bad redstone presence flag")),
    };
    if r.at != bytes.len() {
        return Err(invalid("trailing simulation bytes"));
    }
    Ok(SimulationSnapshot {
        tick,
        block_updates,
        block_updates_processed,
        redstone_changes,
        redstone,
    })
}

fn invalid(message: &str) -> SimulationStateError {
    SimulationStateError::Invalid(message.to_owned())
}

fn put_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn put_u64(out: &mut Vec<u8>, v: u64) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn put_i32(out: &mut Vec<u8>, v: i32) {
    out.extend_from_slice(&v.to_le_bytes());
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}
impl Reader<'_> {
    fn bytes(&mut self, n: usize) -> Result<&[u8], SimulationStateError> {
        let end = self
            .at
            .checked_add(n)
            .filter(|e| *e <= self.bytes.len())
            .ok_or_else(|| invalid("truncated"))?;
        let out = &self.bytes[self.at..end];
        self.at = end;
        Ok(out)
    }
    fn u8(&mut self) -> Result<u8, SimulationStateError> {
        Ok(self.bytes(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, SimulationStateError> {
        Ok(u16::from_le_bytes(self.bytes(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> Result<u32, SimulationStateError> {
        Ok(u32::from_le_bytes(self.bytes(4)?.try_into().unwrap()))
    }
    fn u64(&mut self) -> Result<u64, SimulationStateError> {
        Ok(u64::from_le_bytes(self.bytes(8)?.try_into().unwrap()))
    }
    fn i32(&mut self) -> Result<i32, SimulationStateError> {
        Ok(i32::from_le_bytes(self.bytes(4)?.try_into().unwrap()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bread_core::grid::BlockPos;

    #[test]
    fn container_and_simulation_roundtrip_deterministically() {
        let mut queue = BlockUpdateQueue::new();
        queue.schedule(9, BlockPos::new(1, 2, 3), BlockUpdateKind::Scheduled);
        queue.schedule(4, BlockPos::new(-1, 0, 2), BlockUpdateKind::NeighborChanged);
        let sim = encode_simulation(42, &queue, 7, 3, Some(&[1u8, 2, 3][..]));
        let wrapped = wrap(b"world", &sim);
        let (world, sim_bytes) = unwrap_container(&wrapped).unwrap().unwrap();
        assert_eq!(world, b"world");
        let decoded = decode_simulation(sim_bytes).unwrap();
        assert_eq!(decoded.tick, 42);
        assert_eq!(decoded.block_updates_processed, 7);
        assert_eq!(decoded.redstone_changes, 3);
        assert_eq!(decoded.redstone.as_deref(), Some(&[1, 2, 3][..]));
        assert_eq!(decoded.block_updates.len(), 2);
        assert_eq!(
            encode_simulation(
                decoded.tick,
                &decoded.block_updates,
                decoded.block_updates_processed,
                decoded.redstone_changes,
                decoded.redstone.as_deref()
            ),
            sim
        );
    }

    #[test]
    fn raw_world_snapshot_is_not_a_container() {
        assert!(unwrap_container(b"BREADW01....").unwrap().is_none());
    }

    #[test]
    fn corrupt_simulation_state_fails() {
        let queue = BlockUpdateQueue::new();
        let sim = encode_simulation(1, &queue, 0, 0, None);
        for cut in [0, 1, 4, sim.len() - 1] {
            assert!(decode_simulation(&sim[..cut]).is_err());
        }
        let mut bad = sim.clone();
        bad[0] = 0xFF;
        assert!(decode_simulation(&bad).is_err());
        let wrapped = wrap(b"world", &sim);
        assert!(unwrap_container(&wrapped[..wrapped.len() - 1]).is_err());
    }
}
