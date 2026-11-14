# ADR-0019 — Block interaction, hotbar inventory and HUD (Phase 7b)

**Date:** 2026-11-14
**Status:** ACCEPTED INCREMENT — first playable break/place loop and minimal HUD; no Bedrock parity claim.
**Scope:** `bread-runtime` raycast/inventory, `bread-render` 2D overlay, Android touch actions. No world-render pipeline change.

---

## 1. Evidence

Bedrock's exact reach distance, break timing, placement rules and HUD layout
are not published in the supplied data. This slice is **BREAD-defined**:

| Item | Class |
|---|---|
| Voxel DDA traversal and face/adjacent derivation | BREAD-defined determinism |
| Reach = 5 blocks (configurable constant) | **INFERRED** approximation |
| Instant break (no hardness progress/drops) | **NOT IMPLEMENTED**; no parity claim |
| Placement requires an empty cell that does not intersect the player | BREAD rule |
| Nine-slot hotbar, no item icons/text | Minimal BREAD HUD |
| Touch action markers / hotbar hit zones | BREAD-defined UX |

Block hardness/replaceable metadata is parsed by the resource layer but is not
used for timing or drops yet.

---

## 2. Implementation

### Interaction (`bread-runtime::interaction`)

- `raycast` traverses voxel cells with a deterministic DDA, skipping empty
  cells, returning the hit block, entered face, adjacent placement cell and
  distance; capped at 512 cells and the configured reach.
- `player_intersects_block` rejects placement inside the player hitbox.
- `is_replaceable` currently accepts only the world's empty/default state.
- `Inventory` provides nine slots, selection bounds, selected item and
  next-non-empty selection.
- `Game` owns the inventory, reach, target query, `break_target` and
  `place_target`; block writes notify the incremental mesher so the next frame
  rebuilds only affected sections.
- Placement is skipped with an explicit diagnostic when there is no target,
  an empty slot, an occupied adjacent cell, or player overlap.

### HUD (`bread-render::ui`)

- `UiOverlay` expands normalized top-left rectangles into quads.
- A dedicated `ui` pipeline (WGSL `vs_ui`/`fs_ui`, no bind groups, depth-always,
  alpha blending) draws after the sky pass. The overlay is only re-uploaded
  when its contents change.
- `Game::hud_overlay` draws a crosshair, a nine-slot hotbar with deterministic
  pseudo-item colours and selection border, and touch-action markers.
- A `hud_320x180.png` golden covers the overlay path; all prior goldens are
  unchanged.

### Touch (`bread-runtime::touch`, `bread-android`)

- Added one-shot place/break buttons and hotbar slot selection; retained the
  existing joystick, look drag and jump button. Action zones are checked before
  movement/look.
- Android consumes the one-shot actions in the frame loop and logs
  `block broken` / `block placed` results.

---

## 3. Validation

- **295** workspace tests (+13), **10/10** samples-gated, **29/29** goldens
  (28 unchanged + HUD), Clippy `-D warnings`, formatting clean.
- Unit coverage: ray faces/adjacent cells, reach limit, negative/diagonal rays,
  placement occupancy/player overlap, inventory selection, HUD quad expansion,
  UI shader validation, touch action/slot one-shots.
- AVD x86_64: harness 4/4; on-device look-down targeting, `block broken` at
  `(18,4,22)`, then `block placed` at the same cell; HUD visible in the
  screenshot; no crash/fatal logs.
- Clean-room reproducible APKs: arm64 `4b55c585…`, x86_64 `3f98dc69…`;
  40-file BREAD-only asset audit.

## 4. Limitations

1. No break progress, hardness timing, drops, durability, tool requirements or
   block sounds; breaking is instantaneous.
2. No block-state orientation on placement (stairs/doors/etc. use their default
   state), no replaceable-plant rules, no adjacency rules (torches, rails).
3. Inventory has no item icons, counts, drag/drop, crafting or persistence of
   the selected slot; item colours are placeholders.
4. HUD has no text/font rendering, scaling options or Bedrock-style layout;
   action buttons are colour markers rather than labelled controls.
5. No hand/held-item rendering, hit feedback, particles or animations.
6. Reach, placement rules and touch layout are **INFERRED/BREAD-defined**;
   Bedrock behavioral parity remains **NOT VERIFIED**, as does ARM64 hardware
   performance.
