# ADR-0017 — Automatic chunk streaming and cold parking (Phase 6d)

**Date:** 2026-11-14
**Status:** ACCEPTED INCREMENT — deterministic streaming policy implemented; budgeted/background generation and frame-loop scheduling remain open.
**Scope:** `bread-world` streaming policy + encoded cold storage; `bread-runtime` engine API; renderer mesh eviction API. No render-path or pipeline change.

---

## 1. Evidence

Bedrock does not publish its exact chunk streaming/load order. This slice is
therefore **BREAD-defined infrastructure**, not a Bedrock parity claim:

| Decision | Class |
|---|---|
| Load radius = Chebyshev square around the center chunk | INFERRED (common voxel-engine policy) |
| Total order `(distance², x, z)` for loads and reverse for unloads | BREAD-defined determinism |
| Hysteresis band (`keep_radius >= radius`) | BREAD-defined policy |
| Encoded cold storage for parked columns | BREAD implementation choice |
| Block-state contents preserved across park/activate/save/restore | PRD §7.2 requirement, verified by tests |

No Minecraft Bedrock behavioral observation was available to validate ordering.

---

## 2. Implementation

### Streaming policy (`bread-world::streaming`)

- `StreamConfig { radius, keep_radius }`; `keep_radius` is clamped to at
  least `radius`. `MAX_STREAM_RADIUS = 64` bounds a single update.
- `ChunkStreamer::update(world, center)`:
  1. parks active columns beyond `keep_radius`, farthest first;
  2. activates missing columns inside `radius`, nearest first.
- Both orders are total `(distance², x, z)` sorts; repeated updates are
  idempotent and two engines fed identical centers produce identical deltas.

### Cold parking (`World`)

- `World::park_chunk` encodes the column's sections (`u32 count`, Y/RLE
  records) and drops the active sparse map. Parked columns read as unloaded
  space (`get_block` returns the world default) but still count as data.
- `World::activate_chunk` restores the encoded payload (or creates an empty
  column). `World::set_block` activates a parked column before writing, so a
  later write cannot discard parked cells.
- `unload_chunk` and `retain_chunks_within` now evict parked payloads too.
- `encode_world` serializes active and parked columns in one sorted list using
  the identical section payload; the `BREADW01` byte layout is unchanged.
  Restored snapshots materialize every column active (streaming re-parks them).

### Engine and renderer integration

- `Engine::stream_chunks(center, config)` applies the policy and returns a
  deterministic `StreamDelta { loaded, unloaded }`; `chunk_counts()` exposes
  active/parked diagnostics. `restore_world` resets the streamer.
- `MeshStore::remove_batch` / `RenderWorld::remove_meshes` drop GPU meshes for
  unloaded sections (the renderer-side counterpart of `StreamDelta::unloaded`).
  The fixture `Game` is unchanged; frame-loop streaming arrives with the
  player/render-distance controller.

---

## 3. Validation

- New tests: 9 streaming/policy, 4 world parking/lifecycle, 1 snapshot
  round-trip, 1 engine determinism/persistence, 1 mesh-eviction; **266**
  workspace tests, **10/10** samples-gated, **28/28** goldens unchanged.
- Clippy `-D warnings` and formatting clean.
- No shader/pipeline/vertex change; ordinary cube and specialized-block
  rendering untouched.

## 4. Limitations

1. Streaming is synchronous and unbudgeted: one call may activate
   `(2r+1)²` columns. Background generation/budgeting is future work.
2. Cold payloads live in RAM; disk paging and per-chunk dirty persistence are
   not implemented.
3. The Android fixture frame loop does not yet drive a player-centered
   streamer; the mesh-eviction API is ready but unused there.
4. Entity streaming/despawn tied to chunk lifecycle is not implemented.
5. Bedrock streaming order/radius behavior is **UNKNOWN/UNVERIFIED**.
