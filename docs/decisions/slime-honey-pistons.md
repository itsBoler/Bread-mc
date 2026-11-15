# ADR-0033 — Slime/honey piston propagation (Phase 8m)

**Date:** 2026-11-15
**Status:** ACCEPTED INCREMENT — recursive sticky-block push propagation with the 12-block limit. Not a full Bedrock piston model.
**Scope:** canonical slime/honey states, piston push planner, world corpus.

---

## 1. Evidence

| Item | Source | Class |
|---|---|---|
| Slime/honey blocks drag adjacent movable blocks when moved by a piston | Minecraft Wiki Piston/Slime Block (accessed 2026-11-15) | **COMMUNITY_DOCUMENTED** |
| 12-block move limit applies to the whole structure | Minecraft Wiki / community docs | **COMMUNITY_DOCUMENTED** |
| `minecraft:slime_block` / `minecraft:honey_block` state names | Bedrock Samples | **VERIFIED_OFFICIAL** |
| BREAD's recursive one-step expansion, destination validation and clear-then-write movement order | BREAD model | **INFERRED** |
| Honey/slime entity transport, slime-block bouncing, full sticky retraction chains, exact Bedrock move ordering | — | **UNKNOWN / not implemented** |

No vanilla parity claim is made for the simplified propagation model.

---

## 2. Implementation

- `VanillaWireStates` registers `minecraft:slime_block` and
  `minecraft:honey_block` in a `sticky_move` set.
- `plan_push`:
  1. collects the contiguous front blocks (up to 12), rejecting immovable
     blocks or a 13th block;
  2. BFS-expands from every sticky block to all six neighboring movable blocks,
     recursively, bounded by 12;
  3. skips the pushing piston itself;
  4. validates every destination is either air or another moving source cell.
- `extend_piston` applies the plan by clearing all source cells, writing all
  destinations, then placing the piston head. Changed positions are returned in
  block order for deterministic meshing.
- `can_extend` is now plan-based, so over-limit structures never start moving.

---

## 3. Validation

- **384** workspace tests (+2), **10/10** samples-gated, **30/30** goldens
  unchanged; Clippy/fmt clean.
- Unit tests: slime drags an adjacent stone and the direct line; a structure
  exceeding 12 blocks refuses to extend.
- World corpus `slime_piston_push` asserts head, slime, direct stone and
  dragged side stone states.
- APK: clean-room reproducible arm64 `d68460ba…`, x86_64 `6bb8ce2f…`;
  44-file asset audit; AVD harness 4/4.

## 4. Limitations

1. Sticky-block propagation is one recursive push pass; no slime/honey
   retraction chains or flying-machine multi-piston ordering.
2. No entity pushing/bouncing, block breaking on movement, waterlogged heads or
   block-entity restrictions beyond the current immovable set.
3. Exact Bedrock update/move ordering remains **UNKNOWN**.
4. Piston action timing remains the inferred four-game-tick model.
5. ARM64 hardware performance and Bedrock behavioral parity remain **NOT
   VERIFIED**.
