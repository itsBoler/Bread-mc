# ADR-0022 — Entity persistence and deterministic integration (Phase 6e)

**Date:** 2026-11-14
**Status:** ACCEPTED INCREMENT — entity storage/persistence/integration only; no Bedrock entity behavior.
**Scope:** `bread-world::EntityStore`, `BREADW01` v2 snapshot section, `bread-runtime::Engine` entity lifecycle.

---

## 1. Evidence

No entity AI, movement constants or Bedrock lifecycle rules are published in
the supplied data. This slice is **BREAD-defined infrastructure**:

| Item | Class |
|---|---|
| Entity ids allocated in spawn order; iteration in id order | BREAD-defined determinism |
| Position += velocity × fixed dt | BREAD-defined kinematic integration |
| Snapshot entity section layout | BREAD format v2 |
| Bedrock entity behavior/spawning/despawn/AI | **UNKNOWN / not implemented** |

---

## 2. Implementation

### `EntityStore`

- `integrate(dt)` advances every entity position by `velocity × dt` in id
  order; negative/non-finite `dt` is ignored. No collision or AI.
- `restore(entities)` rebuilds a store with unique ids, non-empty kinds, finite
  positions/velocities, rejects `u64::MAX`, and sets `next_id = max(id)+1`.
- Existing spawn/remove/get/iter semantics are unchanged.

### `BREADW01` v2

- After the chunk records, v2 stores `entity_count` then, per entity in id
  order: `u64 id`, kind string, three `f64` position components, three `f64`
  velocity components.
- `encode_world` remains the world-only convenience (empty entities);
  `encode_world_with_entities` is the engine path. Both emit v2.
- `decode_world` accepts v1 (entities default empty) and v2, validates every
  entity through `EntityStore::restore`, and still rejects trailing bytes.
- `WorldSnapshot` now carries the restored `EntityStore`.

### Engine

- Owns an `EntityStore`; exposes `spawn_entity`, `remove_entity`,
  `entity_count`, `entities`/`entities_mut`.
- `save_world`/`restore_world` include entities; `restore` resets the streamer.
- `run_headless` integrates entities at the configured fixed tick rate and
  reports `entity_count` in `RunSummary`.

---

## 3. Validation

- **317** workspace tests (+6), **10/10** samples-gated, **30/30** goldens
  unchanged; Clippy `-D warnings`, formatting clean.
- Tests: deterministic integration, id/next-id restore, duplicate/non-finite/
  empty-kind rejection, full world+entity round-trip byte-identical, truncated
  entity sections fail, engine save/restore + fixed-tick integration.
- No renderer/asset changes; APK hashes remain `b39251d9…` / `51b80350…`.

## 4. Limitations

1. No Bedrock entity behavior, AI, collision, gravity, spawning rules, despawn
   ranges or chunk-lifecycle binding.
2. Entities are not rendered and do not emit events.
3. `integrate` is pure kinematics; behavior consumers are future work.
4. Snapshot v1 worlds are readable but not re-emitted as v1.
5. Bedrock behavioral parity and ARM64 hardware performance remain
   **NOT VERIFIED**.
