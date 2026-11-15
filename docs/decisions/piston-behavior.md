# ADR-0027 — Piston extension, push limit and sticky retraction (Phase 8i)

**Date:** 2026-11-15
**Status:** ACCEPTED INCREMENT — simplified canonical-state pistons in the headless world. Not a Bedrock parity claim.
**Scope:** `bread-simulation::Piston`, `bread-runtime::vanilla_redstone`, piston/head states, world corpus.

---

## 1. Evidence

| Item | Source | Class |
|---|---|---|
| Piston pushes up to 12 blocks; immovable blocks are refused | Minecraft Wiki Piston; Microsoft Learn guide mentions pistons | **COMMUNITY_DOCUMENTED** |
| Sticky piston pulls one block back on retraction | Minecraft Wiki / community docs | **COMMUNITY_DOCUMENTED** |
| Piston `facing_direction` 0..5 mapping (down/up/south/north/east/west) | Minecraft Wiki Bedrock data values | **COMMUNITY_DOCUMENTED** |
| `minecraft:piston`, `sticky_piston`, `*_arm_collision` state names | Bedrock Samples | **VERIFIED_OFFICIAL (schema)** |
| Start delay/extension timing | Microsoft Learn says 1 tick extend/0 retract; Minecraft Wiki says fixed 2-game-tick start delay + 2-game-tick movement | **CONFLICTING / INFERRED** |
| Slime/honey propagation, block breaking on movement, entity pushing, block-entity restrictions | — | **UNKNOWN / not implemented** |

BREAD chooses the detailed community timing (four game ticks from power change
to head state change) and labels it INFERRED. Switching to a different timing is
a constant/state-machine change once reference evidence exists.

---

## 2. Implementation

### Scheduler

- `Piston::tick(now, powered)` schedules extension/retraction four game ticks
  after a power change; a reversed input reschedules the pending action.
- Persisted extended state is supported (`with_extended`).
- `PISTON_ACTION_GAME_TICKS` exposes the inferred timing.

### World states

- Registers `minecraft:piston` / `minecraft:sticky_piston` for all six
  `facing_direction` values, plus `piston_arm_collision` /
  `sticky_piston_arm_collision` head states.
- Registers `minecraft:obsidian` and `minecraft:bedrock` as immovable.
- Pistons/heads are excluded from generic conductor treatment; pistons join
  wire connection targets.

### Movement

- A piston is powered by the maximum power of its six neighbours excluding the
  head side.
- Extension checks contiguous front blocks up to 12: any piston/head,
  obsidian/bedrock or 13th block blocks the action.
- Moves blocks farthest-first, then places the matching head state in the
  front cell.
- Normal retraction removes the head and leaves pushed blocks; sticky
  retraction pulls one movable block from behind the head into the front cell.
- All writes return changed positions for incremental meshing; runs in the
  deterministic headless redstone tick.

---

## 3. Validation

- **354** workspace tests (+4), **10/10** samples-gated, **30/30** goldens
  unchanged; Clippy/fmt clean.
- Unit tests: timing schedule, one-block push/head, sticky pull-back,
  13-block refusal.
- World corpus: `piston_push`, `sticky_piston_retract` (canonical states,
  evidence-tagged), plus the existing wire/repeater/torch/comparator/observer
  cases.
- APK: clean-room reproducible arm64 `db72f742…`, x86_64 `2028c929…`;
  44-file BREAD-only asset audit; AVD harness 4/4.
- Renderer/Game fixture path unchanged.

## 4. Limitations

1. Exact Bedrock piston timing/order is unresolved; the four-game-tick action
   is inferred and timing sources conflict.
2. No slime/honey block propagation, block-breaking-on-move rules, entity
   pushing, waterlogged heads, or block-entity restrictions beyond the
   immovable set.
3. Piston movement handles one contiguous line only; no multi-block structures
   or sticky-block chains.
4. Base/head block-entity state is not persisted; only block states.
5. Piston sounds, particles, arm collision refinement and rendering are not
   implemented.
6. No live Bedrock comparison; ARM64 hardware performance remains
   **NOT VERIFIED**.
