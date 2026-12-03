# Phase 6 Ledger — World & Simulation Foundations

**Date:** 2026-12-03
**Source of truth:** `docs/PRD.md` §12 (Phase 6 — World and Simulation Foundations)
**Reference commit:** `9b31f488` (Phase 6e regression tests) / `d94e0c99` (Phase 6e entity rendering fix)
**Evidence classes:** VERIFIED_IMPLEMENTATION, VERIFIED_BEDROCK (none), INFERRED/BREAD-defined, UNKNOWN, NOT VERIFIED.

## PRD requirement → implementation status

| # | PRD requirement (Phase 6) | Implementation location | Status | Tests / evidence | Missing work |
|---|---------------------------|-------------------------|--------|------------------|--------------|
| 6.1 | World storage | `bread_world::World`, `snapshot.rs` (BREADW01 v3), `engine.rs` save/restore | VERIFIED_IMPLEMENTATION | round-trip save/load, corrupt/truncated fail loudly, parked chunks survive snapshot, determinism, streaming tests | none |
| 6.2 | Block state management | `block.rs` StateRegistry (Phase 6a), canonical namespaced states + properties | VERIFIED_IMPLEMENTATION | schema parse/validate, deterministic ids, collider tests | none |
| 6.3 | Chunk lifecycle | `world.rs` load/unload/park/reactivate, `streaming.rs` ChunkStreamer, `engine.rs` stream_chunks | VERIFIED_IMPLEMENTATION | radius/hysteresis, load/unload/eviction, parked-data persistence, deterministic deltas | background/background tuning is optimization, not a hard requirement |
| 6.4 | Tick scheduler | `TickScheduler`, `engine.rs` run_headless fixed timestep | VERIFIED_IMPLEMENTATION | deterministic tick advance, scheduler tick restore on save/restore | none |
| 6.5 | Block update system | `block_update.rs` BlockUpdateQueue (BTreeSet total order), `engine.rs` set_block schedules cell + 6 neighbors | VERIFIED_IMPLEMENTATION | deterministic update order, seven neighbor updates, duplicate/stale handling via BTreeSet, chunk boundaries, save/restore of pending queue | none |
| 6.6 | Entity infrastructure | `entity.rs` EntityStore, `world.rs` World.entities (single source of truth), `engine.rs` spawn/remove/save/restore/integrate, `game.rs` entity_mesh rendering path | VERIFIED_IMPLEMENTATION | spawn/lookup/mutation/removal/stable ids/counts, restore validation (empty kind, duplicate ids), removed entities don't reappear after reload, rendering integration (entities not double-rendered with items) | Entity behavior/AI/pathfinding is future work, not a Phase 6 requirement |

## Deliverable

**Functional world and simulation foundations** (PRD Phase 6 deliverable): MET.

All six Phase 6 components are implemented, tested, and wired together through the deterministic headless tick loop with save/restore.

## Scope notes (explicitly documented, not silently deferred as Phase 6 gaps)

- **Entity behavior/AI/pathfinding:** The PRD Phase 6 requires *entity infrastructure*, not behavior. Behavior/AI remains future work (no speculative mob-AI system added). Bedrock entity parity is UNKNOWN.
- **Budgeted/background chunk generation:** A performance optimization, not a hard Phase 6 requirement (PRD §10: no premature micro-optimization; establish benchmarks first). Deterministic `generate_chunks(budget)` exists; background/streaming tuning is future work.
- **Terrain generation (6h):** BREAD-defined/inferred, supports PRD World/Chunk requirements but is not itself an explicit PRD requirement. Bedrock worldgen parity is UNKNOWN.

## Android / ARM64 validation

NOT VERIFIED — no Android SDK/NDK/emulator available in this environment; the APK was never built or installed and no frame was captured on a device. Physical ARM64 remains a separate standing requirement. This does not block Phase 6 completion, which is verified on host (x86_64, headless, Lavapipe).
