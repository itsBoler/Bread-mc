# Phase 7 Ledger — Gameplay Integration

**Date:** 2026-12-03
**Source of truth:** `docs/PRD.md` §12 (Phase 7 — Gameplay Integration)
**Reference commit:** `9b31f488`
**Evidence classes:** VERIFIED_IMPLEMENTATION, VERIFIED_BEDROCK (none), INFERRED/BREAD-defined, UNKNOWN, NOT VERIFIED.

## PRD requirement → implementation status

| # | PRD requirement (Phase 7) | Implementation location | Status | Tests / evidence | Notes |
|---|---------------------------|-------------------------|--------|------------------|-------|
| 7.1 | Player controller | `player.rs` PlayerController, `game.rs` Phase 7a | VERIFIED_IMPLEMENTATION | first-person camera, touch look/move/jump, gravity/collision/AABB, 20 Hz ticks | Bedrock constants/parity UNKNOWN |
| 7.2 | Collision | `player.rs` collision table, `block_table.rs` collision boxes | VERIFIED_IMPLEMENTATION | AABB collision, slab/stair/wall/fence geometry | exact Bedrock boxes UNKNOWN |
| 7.3 | Physics | `entities.rs` tick_entities (gravity + floor), player physics | VERIFIED_IMPLEMENTATION | deterministic entity physics | behavior/AI not part of physics |
| 7.4 | Block interaction | `interaction.rs` raycast break/place, `game.rs` 7b | VERIFIED_IMPLEMENTATION | voxel DDA targeting, occupied-cell/player-overlap rejection | — |
| 7.5 | Inventory | `interaction.rs` Inventory, hotbar, slot selection | VERIFIED_IMPLEMENTATION | nine-slot hotbar, selected slot | — |
| 7.6 | Gameplay interface | `game.rs` HUD overlay, item icons, viewmodel (7l) | VERIFIED_IMPLEMENTATION | HUD panel, atlas-sampled icons, held-item flat-cube viewmodel | vanilla hand models/swing animation open |

## Deliverable

**First playable BREAD environment:** All six Phase 7 requirements are implemented and tested. The reproducible gameplay loop (world load → player spawn → movement/camera → block interaction → inventory/item changes → block updates → entity lifecycle → save player state → reload → verify state) is covered by the end-to-end integration test added in `game.rs` (`gameplay_loop_is_reproducible`).

## Scope notes (explicitly documented)

- **Vanilla models:** BREAD ships only its own fixtures (licensing boundary). No vanilla block/item models — not a Phase 7 requirement, and Mojang assets must never enter the APK.
- **Hand rendering / swing animation:** The viewmodel renders as a flat tinted cube (7l). Vanilla hand models and swing animation are future polish, not required for a playable environment. Bedrock UI/recipe parity is UNKNOWN.
- **Entity behavior/AI:** Not a Phase 7 requirement (Phase 6 specifies entity infrastructure only). Remains future work.

## Android / ARM64 validation

NOT VERIFIED — no Android SDK/NDK/emulator available. Physical ARM64 remains a separate standing requirement.
