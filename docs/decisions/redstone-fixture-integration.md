# ADR-0021 — Generic redstone fixture world integration (Phase 8b)

**Date:** 2026-11-14
**Status:** ACCEPTED INCREMENT — BREAD-authored circuit components + deterministic sync. **Not a vanilla Bedrock redstone implementation.**
**Scope:** fixture assets, `bread-runtime::RedstoneSystem`, `Game` edit sync, inventory, redstone golden.

---

## 1. Evidence

| Item | Class |
|---|---|
| Producer/conductor/consumer concepts, power 0–15, connected/strong faces | COMMUNITY_DOCUMENTED (`wiki.bedrock.dev/blocks/redstone-components`, accessed 2026-11-14) |
| Wire decay, six-face graph adjacency, weak-power level | INFERRED (BREAD model, ADR-0020) |
| `bread:redstone_*` block names, geometry, textures, lamp thresholds | BREAD-authored fixture content — no vanilla parity claim |
| Vanilla redstone block behavior, timings, update order, torch burnout, pistons, observers | UNKNOWN / not implemented |

The new blocks are synthetic fixture content (like the existing `bread:*`
family), not Mojang assets.

---

## 2. Implementation

### Fixture components

- Added append-only states: `bread:redstone_wire` (cross/cutout, no collision),
  `bread:redstone_torch` (producer, opaque), `bread:redstone_lamp_off` and
  `bread:redstone_lamp_on` (consumer pair; on state uses PBR).
- Four BREAD-authored 16×16 textures + atlas/table entries; inventory now
  exposes wire, torch and lamp-off in its nine slots.
- No fixture-world placement: existing world/shape/HUD goldens are unchanged.

### World sync (`bread-runtime::RedstoneSystem`)

- Binds canonical state ids to generic roles (`bind`, `bind_consumer`).
- `sync` scans loaded chunk sections in deterministic order, builds a
  `PowerGraph` from bound states, solves the bounded fixed point, and toggles
  each consumer between off/on according to `is_lit`.
- Changed positions are returned for incremental meshing; repeated syncs are
  no-ops. The scan is O(loaded block volume) and runs only after block edits in
  this slice.
- `Game` binds wire/torch/lamp, syncs after break/place/`set_block`, and
  notifies the mesher for lamp state changes.

### Rendering

- New `redstone_320x180.png` golden shows the torch, wire cross line and lamp
  off/on as BREAD-authored visual controls.

---

## 3. Validation

- **311** workspace tests (+5), **10/10** samples-gated, **30/30** goldens
  (29 unchanged + redstone), Clippy `-D warnings`, formatting clean.
- System tests: torch→wire→lamp turns on; removing the torch turns it off;
  second sync is a no-op; stone/insulator breaks power; unbound blocks are
  ignored; two identical worlds produce identical changes.
- APK: 44-file BREAD-only asset audit; clean-room reproducible arm64
  `b39251d9…`, x86_64 `51b80350…`; AVD harness 4/4.
- APK startup resolves 29/30 fixture states (air intentionally unresolved).

## 4. Limitations

1. No vanilla redstone components or behaviors; only BREAD fixture blocks.
2. No torch off/burnout, repeater/comparator delay, observer pulse, piston
   movement, wire step-down/shape connectivity, quasi-connectivity or update
   ordering.
3. Full loaded-volume scan per edit; no incremental circuit bounding or
   performance benchmark.
4. Lamps change block state but emit no light (lighting model has no dynamic
   block-light propagation).
5. No on-device circuit-building smoke test yet; simulation is covered by unit
   tests and the render golden.
6. Bedrock behavioral parity and ARM64 hardware performance remain
   **NOT VERIFIED**.
