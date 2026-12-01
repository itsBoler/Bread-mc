# ADR-0039 — Directional placement orientation (Phase 7h)

**Date:** 2026-11-15
**Status:** ACCEPTED INCREMENT — BREAD-defined yaw-to-facing orientation for directional fixture blocks.
**Scope:** `bread-runtime::placement`, fixture east stair state, Game placement.

---

## 1. Evidence

| Item | Class |
|---|---|
| Directional properties (`weirdo_direction`, `minecraft:cardinal_direction`, `facing`, `direction`) | VERIFIED_OFFICIAL schema names |
| Yaw quadrant mapping and fixture stair-name rewrite | BREAD-defined / INFERRED |
| Exact Bedrock placement orientation rules | UNKNOWN |

No Bedrock parity claim is made.

---

## 2. Implementation

- `facing_from_yaw` maps yaw to north/west/south/east quadrants.
- `oriented_state_name` rewrites a supported directional property in a canonical state name.
- `oriented_fixture_name` rewrites fixture block-name stair families (`bread:stairs_north` → `bread:stairs_east`).
- Added append-only `bread:stairs_east` fixture state and `stair_east` block-table geometry.
- `Game::place_target` resolves the oriented selected state before placement and logs the placed state id.
- Inventory exposes `bread:stairs_north` for orientation testing.

---

## 3. Validation

- **407** workspace tests (+3), **10/10** samples-gated, **32/32** goldens
  unchanged; Clippy/fmt clean.
- Unit tests: yaw quadrants, property rewrite, fixture stair-name rewrite.
- Clean-room APKs: arm64 `edaca495…`, x86_64 `4f48cf48…`; 44-file audit;
  AVD harness 4/4.

## 4. Limitations

1. Only fixture stair-name families and generic directional properties are handled.
2. Doors/trapdoors/repeaters are not yet in the playable fixture.
3. Exact Bedrock orientation/placement rules remain UNKNOWN.
4. ARM64 hardware performance and Bedrock parity remain **NOT VERIFIED**.