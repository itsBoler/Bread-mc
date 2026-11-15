# ADR-0029 — Wire step-up/down links and `up` connection states (Phase 8k)

**Date:** 2026-11-15
**Status:** ACCEPTED INCREMENT — inferred vertical dust connectivity using canonical `none`/`side`/`up` states.
**Scope:** `bread-simulation::PowerGraph` wire links, `bread-runtime::vanilla_redstone` connection masks, world corpus.

---

## 1. Evidence

| Item | Source | Class |
|---|---|---|
| Wire directional states take `none`/`side`/`up` | Minecraft Wiki Bedrock data values (upcoming BE 26.60) | **COMMUNITY_DOCUMENTED** |
| Dust steps up the side of solid blocks and down over air | Minecraft Wiki Redstone Dust behavior | **COMMUNITY_DOCUMENTED** |
| Exact solidity/step-up/down conditions, direction precedence, cross-version differences | — | **INFERRED / UNKNOWN** |
| Wire signal decay 1 per block | Minecraft Wiki / Microsoft Learn guide | **COMMUNITY_DOCUMENTED / guide-level** |

BREAD's rule is simple: a horizontal side gets `side` when the same-level
neighbour is a wire/component; `up` when the neighbour is solid and a wire sits
above it; a down-step (`side`) when the neighbour is air and a wire sits below
it. All non-component, non-head non-air blocks count as step solids.

---

## 2. Implementation

- Wire state keys expand from 16 to 81 masks per signal (three values per
  horizontal side, signal 0..15; invalid side+up combinations rejected).
- Connection mask uses four low side bits plus four high `up` bits.
- `PowerGraph::link_wires` stores canonical non-adjacent wire pairs and
  relaxes them with the same one-level decay as direct adjacency.
- The world scan links:
  - a wire to a wire above a solid horizontal neighbour (step-up);
  - a wire to a wire below an air horizontal neighbour (step-down).
- Connection-mask generation emits `up` for the step-up side and `side` for
  direct/down connections.
- Wire power propagation and all component scans remain deterministic and
  block-ordered.

---

## 3. Validation

- **359** workspace tests (+3), **10/10** samples-gated, **30/30** goldens
  unchanged; Clippy/fmt clean.
- PowerGraph link-decay test; step-up and step-down world tests covering
  signal levels, `up`/`side` masks and lamp activation.
- World corpus case `wire_step_up` with canonical states.
- APK: clean-room reproducible arm64 `80863ea2…`, x86_64 `d80596b6…`;
  44-file audit; AVD harness 4/4.

## 4. Limitations

1. Solidity and step-up/down conditions are inferred; no reference capture
   confirms Bedrock's exact edge cases.
2. Vertical graph links may propagate where vanilla would not (e.g. unusual
   non-conductive step blocks); `up` state generation is conservative but not
   formally verified.
3. No wire shape/rendering of vertical connections; simulation only.
4. Cross-chunk step links follow scan order; exact Bedrock ordering remains
   UNKNOWN.
5. ARM64 hardware performance and live-client behavioral parity remain
   **NOT VERIFIED**.
