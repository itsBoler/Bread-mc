# ADR-0014 — Block states, collision metadata, and block updates (Phase 6a/6c foundation)

**Date:** 2026-11-14
**Status:** PARTIAL PHASE 6 FOUNDATION — accepted increment; chunk lifecycle/persistence and entities remain.
**Scope:** Canonical block states with properties, collision/interaction metadata, deterministic block-update queue. No rendering changes, no redstone behavior yet.

---

## 1. Canonical block states

`bread-world::StateRegistry` now stores:

```text
BlockStateDef {
  name: "minecraft:oak_stairs[facing=north,half=bottom]",
  block: "minecraft:oak_stairs",
  properties: { facing: "north", half: "bottom" }   // BTreeMap, sorted
}
```

- `canonical_state_name` parses `block[k=v,...]`, validates syntax, rejects
  duplicate/empty properties, sorts keys, and rejects malformed names.
- Equivalent property orders map to the same state id (deterministic ids).
- `register_with_properties` provides a typed construction path.
- `find` accepts any equivalent property order; `block_name`/`property`
  expose base identity and values.
- Existing plain-name registrations and rendering behavior are unchanged.

## 2. Collision/interaction metadata

`bread-resources::block_table::BlockDef` gains:

- `collision: Auto | None | Boxes(Vec<CollisionBox>)` in 1/16 block units.
  `Auto` derives full collision for cubes, none for cross plants, and full for
  other partial geometry (conservative; documented).
- `hardness` (finite 0..1000, default 1.0) and `replaceable` (default false).
  These are **BREAD interaction metadata**, not Bedrock parity values.

Parsing validates box extents and metadata ranges. This provides the data
needed by Phase 7 physics/interaction without coupling rendering to gameplay.

## 3. Deterministic block-update foundation

`bread-simulation::BlockUpdateQueue`:

- Entries are block positions with `NeighborChanged` / `Scheduled` kinds.
- Total order `(fire_tick, insertion sequence)`; position is payload, not an
  ordering key. Bedrock intra-tick ordering remains **UNKNOWN** — no invented
  ordering is claimed.
- New `Engine::set_block` queues the changed cell and its six neighbours on the
  next tick after an effective change. `run_headless` drains due updates and
  reports `block_updates_processed`.
- Deterministic duplicate-engine tests cover scheduling/processing.

## 4. Validation

- Workspace tests **241/241**; samples-gated **10/10**.
- New tests: state canonicalization/order/error handling, collision/metadata
  parse/validation, update queue ordering/duplication, engine schedules exactly
  7 neighbour updates and processes them deterministically.
- No renderer/golden changes; all 25 goldens remain green.
- Android builds pass; 40-file BREAD-only asset audit; clean-room reproducible
  (arm64/ x86_64 hashes in the environment report); AVD harness PASS.
- ARM64 hardware remains **NOT VERIFIED**.

## 5. Remaining Phase 6 work

- Chunk lifecycle (load/unload/streaming) and persistence/serialization.
- Entity infrastructure and event queues.
- Redstone/block behavior handlers on the update queue.
- Generic Bedrock property schemas/interaction parity.
