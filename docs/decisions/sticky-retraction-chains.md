# ADR-0034 — Sticky retraction chains and piston edge validation (Phase 8n)

**Date:** 2026-11-15
**Status:** ACCEPTED INCREMENT — reverse sticky structures and stricter piston planning. Not a Bedrock parity claim.
**Scope:** sticky piston retraction planner, slime/honey chain pulls, conflicting-destination/adjacent-piston validation, corpus.

---

## 1. Evidence

| Item | Source | Class |
|---|---|---|
| Sticky pistons pull the block in front of the head; slime/honey drag adjacent movable blocks | Minecraft Wiki Sticky Piston/Slime Block (accessed 2026-11-15) | **COMMUNITY_DOCUMENTED** |
| 12-block structure limit; pistons/heads/obsidian/bedrock immovable | Minecraft Wiki / community docs | **COMMUNITY_DOCUMENTED** |
| BREAD reverse BFS, destination validation, head-cell-vacated rule and clear-then-write order | BREAD model | **INFERRED** |
| Entity transport by pistons/slime, exact Bedrock move ordering, full block-specific immovable list | — | **UNKNOWN / not implemented** |

---

## 2. Implementation

- `plan_retract` starts from the block behind the piston head, pulls it toward
  the piston, and if it is slime/honey recursively includes movable neighbours.
- Destination validation allows the vacated head cell and other moving source
  cells; any other occupied destination rejects the entire retraction (the head
  still retracts, leaving the structure).
- Retraction clears the head and all sources first, writes all destinations,
  then returns changed positions in block order.
- Push edge validation now covered by tests:
  - dragged block whose destination is an immovable cell → no push;
  - adjacent piston in the push path → no push;
  - sticky structure over 12 blocks → no push.
- Retraction chains are bounded by the same 12-block limit.

---

## 3. Validation

- **387** workspace tests (+3), **10/10** samples-gated, **30/30** goldens
  unchanged; Clippy/fmt clean.
- Unit tests: sticky slime-chain push/retract round trip; conflicting
  destination; adjacent-piston obstruction; over-limit sticky structure.
- World corpus `sticky_slime_retract` with canonical states/events.
- APK: clean-room reproducible arm64 `2d1010ac…`, x86_64 `bb5525c4…`;
  44-file audit; AVD harness 4/4.

## 4. Limitations

1. Entity pushing/transport by pistons, slime and honey is not implemented.
2. No full Bedrock immovable-block list, slime/honey flying-machine ordering,
   block breaking on move, or waterlogged heads.
3. Sticky structure traversal is one recursive component; exact Bedrock
   multi-piston/ordering semantics remain **UNKNOWN**.
4. Piston timing remains the inferred four-game-tick action.
5. ARM64 hardware performance and Bedrock behavioral parity remain **NOT
   VERIFIED**.
