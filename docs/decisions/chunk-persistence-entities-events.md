# ADR-0015 — Chunk lifecycle, persistence, entities, and events (Phase 6b/6c)

**Date:** 2026-11-14
**Status:** ACCEPTED INCREMENT — world persistence/lifecycle and simulation infrastructure; entity behavior and redstone still open.
**Scope:** Deterministic snapshots, explicit chunk lifecycle/eviction, entity storage, event queue. No rendering behavior changes.

---

## 1. World persistence

`bread-world::snapshot` implements `BREADW01` v1 (little-endian):

```
magic · version · canonical state-name table · biome-name table
· default state id · sorted chunks { x, z, biome-or-none,
    sorted sections { y, RLE(state,count) × runs } }
```

- State ids are not portable: the snapshot stores names and rebuilds the
  registry in id order.
- Biomes are stored as a name table + id; chunks without a biome use a sentinel.
- RLE runs must total exactly 4096 cells per section; all state/biome ids and
  string lengths are bounds-checked; truncation, bad magic, duplicate chunks/
  sections, overflow/underflow and trailing bytes fail loudly.
- Chunks/sections are sorted; encoding the same world is byte-identical.
  Runtime revision is derived and resets to 0 after restore.
- `Engine::save_world` / `restore_world` exercise the round trip through the
  headless engine with registry + biomes restored.

## 2. Chunk lifecycle and memory policy

`World` gains explicit lifecycle primitives:

- `load_chunk(pos)` inserts an empty column idempotently.
- `unload_chunk(pos)` drops block/biome data and bumps revision if present.
- `is_chunk_loaded`, `loaded_chunks` (deterministic order).
- `retain_chunks_within(center, radius)` evicts outside a Chebyshev chunk radius,
  returns evicted positions in sorted order, and bumps revision once.

The policy is explicit: callers snapshot before eviction when persistence is
required. No automatic background streaming is enabled yet.

## 3. Entities and events

- `bread-world::EntityStore`: deterministic `EntityId` allocation in spawn
  order, `BTreeMap` storage, spawn/get/update/remove/iteration in id order.
  This is infrastructure only; no Bedrock entity behavior.
- `bread-simulation::EventQueue`: deterministic `(tick, insertion sequence)`
  ordering for block-change/entity-spawn/entity-remove events.

## 4. Validation

- Snapshot round trip with negative/positive chunk coordinates, multiple
  sections, canonical property states, and biomes; byte-identical re-encode.
- Corruption/truncation/oversized id/RLE boundary tests.
- Chunk load/unload/eviction determinism and cleanup tests.
- Entity id/order/removal tests; event ordering tests.
- Workspace tests **247/247**; samples-gated **10/10**; all 25 goldens green.
- Android builds/asset audit/reproducibility/AVD harness recorded with the slice.
- ARM64 hardware remains **NOT VERIFIED**.

## 5. Remaining work (unchanged priorities)

- Automatic chunk streaming/loading policy tied to render distance and
  persistence integration in the Android runtime.
- Entity simulation behavior and serialization.
- Block behavior/redstone handlers consuming the update/event queues.
- Specialized block families and gameplay.
