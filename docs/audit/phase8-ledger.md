# Phase 8 Ledger — Redstone Engine

**Date:** 2026-12-03
**Source of truth:** `docs/PRD.md` §12 (Phase 8 — Redstone Engine)
**Reference commit:** `f80444bb` (HEAD)
**Evidence classes:** VERIFIED_IMPLEMENTATION, VERIFIED_BEDROCK (none), COMMUNITY_DOCUMENTED, INFERRED/BREAD-defined, UNKNOWN, BLOCKED, NOT IMPLEMENTED.

## PRD requirement → implementation status

| # | PRD requirement (Phase 8) | Implementation location | Status | Tests / evidence | Gap / blocker |
|---|---------------------------|-------------------------|--------|------------------|---------------|
| 8.1 | Bedrock-specific redstone components | `bread_simulation::redstone` (PowerGraph, Repeater, RedstoneTorch, Observer, Piston), `bread_runtime::vanilla_redstone` (VanillaWireStates/VanillaWireSystem) | VERIFIED_IMPLEMENTATION (wiring), UNKNOWN (parity) | wire/torch/repeater/comparator/observer/piston/redstone-block/lamp state schemas; world-level `step()` synchronizer | Exact Bedrock component timings/order not verified against a live client — parity UNKNOWN |
| 8.2 | Update scheduling | `TickScheduler` (fixed timestep, catch-up cap), `BlockUpdateQueue` (deterministic `(fire_tick, sequence)` total order), `Engine::set_block` schedules cell + 6 neighbors | VERIFIED_IMPLEMENTATION | scheduler determinism tests, update-queue ordering tests, 7-neighbor scheduling test | Intra-tick ordering across component types is Bedrock UNKNOWN — documented below |
| 8.3 | Signal propagation | `PowerGraph::solve()` monotone fixed point (wire decay 1/block, producer→conductor→consumer, strong/weak conduction, explicit wire links) | VERIFIED_IMPLEMENTATION | 4 graph corpus cases (wire_decay, insulator_blocks, strong_conductor, weak_conductor) | Wire decay/conduction model is COMMUNITY_DOCUMENTED, not live-client verified |
| 8.4 | Behavioral validation | `tests/reference/behavioral/vanilla-redstone/` (44 cases: 23 baseline + 21 added, incl. comparator subtract/compare side inputs with explicit attenuation to zero, comparator clock regression, comparator clock under perturbation, long comparator chain (24 elements, >16 fixed-point iterations), observer repeated pulses, observer clock, observer-triggered repeater, unrelated change immunity, multiple observers, repeated piston, comparator partial strength → wire → repeater → signal removed, lamp at strength 1/0) | PARTIAL | wire/repeater/torch/comparator/observer/piston/slime cases; snapshot round-trip persistence; save/load during pending transitions; revision cache invalidation | Not yet exhaustive across interacting components; exact Bedrock timing/order unverified |
| 8.5 | Performance optimization | Revision-based scan cache (`scan_if_dirty`) added in `9e7d85b2`; regression tests for cache invalidation (block change, component state write, cache reuse on idle) | PARTIAL | Scheduler catch-up cap (64 ticks/adjust), bounded fixed-point iterations; cache regression tests pass; VanillaWireSystem wired into Game/Android with step_vanilla_redstone() each sim tick; Android AVD dynamic circuit validated (comparator→repeater→lamp) | No large-circuit benchmarks; ARM64 hardware blocked |

## Update-order correctness — documented semantics

BREAD's redstone tick (`VanillaWireSystem::step`) processes components in this fixed order within each game tick:

1. **Repeaters** — sample back input on P-ticks (odd), write output on C-ticks (even); delay 1–4 redstone ticks (2–8 game ticks); pulse extension and short-pulse suppression; locking holds output.
2. **Torches** — sample support on P-ticks, write lit state on following C-tick (1 redstone tick delay); burnout/wake is INFERRED.
3. **Comparators** — combinational analog fixed point (iterate to stability within the tick, bounded 16 iterations); compare/subtract transfer.
4. **Observers** — edge detector on front-state change, emits 1 redstone-tick pulse from back.
5. **Pistons** — INFERRED 4-game-tick action; push/retract with slime/honey recursion (12-block limit); immovable refusal (obsidian/bedrock).
6. **Wire/lamp recomputation** — `apply_static` recomputes wire decay and lamp states after component updates.

**Determinism guarantees BREAD actually provides:**
- Same input sequence → same tick sequence (no wall-clock reads in the decision path).
- `UpdateQueue` fires strictly by `(fire_tick, sequence)`; sequence is insertion order, so same-tick order is total and stable. Ordering by block position is deliberately NOT applied.
- `PowerGraph::solve()` is a monotone fixed point (levels only raise), bounded iterations, deterministic block-position iteration — cannot oscillate.
- Save/restore of every in-flight timer/pulse is byte-identical (deterministic map order by block position).

**What is UNKNOWN (not invented):**
- Bedrock's exact intra-tick update order across component types is not publicly documented. BREAD does not invent a position-based ordering; the component processing order above is a BREAD-defined, documented choice.
- Exact vanilla component timings (repeater/torch delays match the Microsoft Learn guide at the guide level, but P/C phase edge cases are community-documented, not live-client verified).
- Quasi-connectivity, torch self-power-loop requirements, and comparator/observer edge timing are not implemented as Bedrock-specific behaviors.

**Reference-dependent blocker:** `LIVE_CLIENT_VALIDATION` — no Bedrock client or reference device available, so exact update-order parity cannot be established. Recorded as UNKNOWN/BLOCKED rather than invented.

## Slime / honey correctness

**Implementation:** `plan_push` / `plan_retract` in `VanillaWireSystem`:
- Direct front blocks move unconditionally.
- Adjacent blocks touching slime/honey are pulled along recursively (sticky structure), bounded by 12 blocks total.
- Immovable blocks (obsidian, bedrock) stop the structure; push/retract returns `None` (no movement) when blocked or over the limit.
- Sticky piston retraction pulls the block directly behind the head and drags any attached sticky structure.

**Test coverage:** `slime_piston_push`, `sticky_slime_retract`, `sticky_piston_retract` corpus cases (COMMUNITY_DOCUMENTED evidence). Verified against BREAD's own inferred rules, NOT a live Bedrock client.

**Unknown:** exact Bedrock sticky-chain limits, direction-specific drag behavior, and interactions with other movable blocks beyond the tested cases.

## Evidence class summary

| Class | Meaning | Count in ledger |
|-------|---------|-----------------|
| VERIFIED_IMPLEMENTATION | implemented + tested on host | wiring, scheduler, update queue, power graph solver, comparator oscillation fix, revision cache |
| VERIFIED_BEDROCK | verified against live Bedrock client | **none** |
| COMMUNITY_DOCUMENTED | wiki/guide-level evidence | wire decay, comparator guide, slime/honey cases |
| INFERRED / BREAD-defined | project-defined choice | piston 4-tick delay, torch burnout, sticky recursion |
| UNKNOWN | not published / not verifiable | exact update order, exact timings, parity |
| BLOCKED | external reference unavailable | live-client validation |
| NOT IMPLEMENTED | no code | performance benchmarks |
| VERIFIED_ANDROID | validated in actual BREAD APK on x86_64 AVD | vanilla dynamic circuit (comparator→repeater→lamp) end-to-end in com.bread.engine |

## Original Fixture Root Cause (Corrected)

The original `comparator_partial_wire_decay.json` fixture had a flawed side-input topology. The side wire chain ran east from x=0 to x=5 at z=-1, with the back redstone block at [4,1,0]. Wire [4,1,-1] (part of the side chain) is directly adjacent to the back redstone block. Since redstone blocks are PowerGraph producers with faces=ALL, they power adjacent wire blocks directly with strength 15 — not through air, but through direct block adjacency. This shorted the side chain at x=4, making side input = 14 instead of the intended 10, and comparator output = 1 instead of 5.

**Correction:** Relocated the side chain to run north from [5,1,7] to [5,1,1]. No part of this chain is adjacent to the back redstone block at [4,1,0]. Side input = 10, comparator output = 5, as designed.

**Clarification:** Air cells are excluded from the PowerGraph (they are not graph nodes), but wire blocks are graph nodes and ARE directly powered by adjacent producers. The shorting was caused by wire-block adjacency, not air-cell conduction.

