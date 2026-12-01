# ADR-0037 — Item entities, block drops, pickup and persistence (Phase 7f)

**Date:** 2026-11-15
**Status:** ACCEPTED INCREMENT — real dropped-item entities with deterministic physics/pickup and snapshot persistence. Not a Bedrock item-physics parity claim.
**Scope:** `bread-world::ItemEntityStore`, `BREADW01` v3, `bread-runtime::items`, Game/Engine/Android integration.

---

## 1. Evidence

| Item | Source | Class |
|---|---|---|
| Blocks drop as items; items can be picked up | Minecraft Bedrock observable behavior / PRD gameplay | **COMMUNITY_DOCUMENTED / PRD requirement** |
| Gravity, pickup radius/delay, despawn lifetime | BREAD-defined approximations | **INFERRED** |
| Item entity snapshot layout | BREAD `BREADW01` v3 | **BREAD-defined** |
| Exact Bedrock item physics, merge/stacking, pickup timing, despawn and rendering | — | **UNKNOWN / not implemented** |

No Bedrock parity claim is made.

---

## 2. Implementation

### Authoritative item store

- `bread_world::ItemEntityStore` stores id-ordered `ItemEntity` records
  (state, count, position, velocity, age), capped at 256 entities.
- `World` owns the store; `spawn_item`, `remove_item`, `items`, `items_mut`.
- Restore validates count, finite pose/velocity, unique ids and cap; next id is
  max+1.

### Drops and lifecycle

- Breaking a block with drop permission spawns an item at the block centre with
  a small upward toss instead of directly filling the hotbar.
- `bread_runtime::items::tick_items`:
  - ages items and applies gravity with block-floor collision via a caller
    `is_solid` predicate (Game uses the canonical collision table);
  - picks up items within radius after a delay into the hotbar, respecting
    partial inventory space;
  - despawns items after the lifetime.
- Game runs item ticks at the fixed 20 Hz simulation rate; Engine runs a
  headless infrastructure tick (age/physics/despawn, non-air treated as floor).
- Android logs `block drop spawned`, `item picked up`, and `item despawned`.

### Persistence

- `BREADW01` v3 appends item entities after entity records.
- v1/v2 snapshots decode with no items; new snapshots are v3.
- Engine save/restore resumes item age/pose/velocity; continuation tests compare
  uninterrupted and restored item state.

---

## 3. Validation

- **401** workspace tests (+15), **10/10** samples-gated, **31/31** goldens
  unchanged; Clippy/fmt clean.
- Unit tests: drop floor rest, pickup after delay, radius/partial-space,
  despawn lifetime, cross-world determinism.
- Snapshot tests: item round-trip byte-identical, v3 item section.
- Engine test: item entities survive save/restore and resume deterministically.
- Clean-room APKs: arm64 `839c0355…`, x86_64 `092a541c…`; 44-file audit;
  AVD harness 4/4.
- Item rendering is not implemented; the AVD smoke test verifies stability,
  not visual item entities.

## 4. Limitations

1. No item entity rendering, merging/stacking of nearby drops, or item models.
2. Physics is vertical-only with a simple floor check; no horizontal collision,
   water/lava behavior, or pickup animation.
3. Pickup/despawn constants are BREAD-defined, not Bedrock-verified.
4. Headless Engine uses a non-air-as-floor approximation; Game uses the real
   collision table.
5. No crafting, item drops from block loot tables, or tool-specific drop rules.
6. ARM64 hardware performance and Bedrock parity remain **NOT VERIFIED**.