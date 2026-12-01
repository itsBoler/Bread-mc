# ADR-0040 — Crafting model and panel (Phase 7i)

**Date:** 2026-11-15
**Status:** ACCEPTED INCREMENT — deterministic shapeless crafting model and a minimal panel; panel visuals were not confirmed on the AVD screenshot.
**Scope:** `bread-runtime::crafting`, Game crafting panel, touch craft mode, Android routing.

---

## 1. Evidence

| Item | Class |
|---|---|
| Crafting grid/recipes are BREAD-defined | BREAD-defined |
| Recipe matching by ingredient multiset | BREAD-defined |
| Exact Bedrock recipe data, UI layout, and crafting behavior | UNKNOWN / not implemented |

No Bedrock parity claim is made.

---

## 2. Implementation

- `CraftingGrid` (3×3) stores item stacks.
- `Recipe` lists ingredient `ItemKind`s and an output stack.
- `CraftingSystem` matches by ingredient multiset (position-independent), previews output, crafts by consuming ingredients, and adds output to the inventory.
- BREAD fixture recipes:
  - 3 stone → 6 slabs
  - 2 slabs → 1 stone
- `Game` owns the grid/system and a `crafting_open` panel:
  - top-right toggle;
  - 3×3 grid + output preview + close;
  - item icons from the atlas/tool colours;
  - touch craft mode routes normalized panel taps.
- Android toggles/crafts through the panel; movement/look are suspended while open.

---

## 3. Validation

- **412** workspace tests (+1), **10/10** samples-gated, **32/32** goldens
  unchanged; Clippy/fmt clean.
- Unit tests: multiset matching, wrong/extra ingredients, output add/stack limit, tool add.
- Clean-room APKs: arm64 `b168c6ca…`, x86_64 `3990aaa5…`; 44-file audit;
  AVD harness 4/4.
- The crafting panel state is in the HUD overlay (168 rects), but the AVD
  screenshot did not visibly show the panel; visual confirmation is still open.

## 4. Limitations

1. Recipes are BREAD fixture recipes, not vanilla recipe data.
2. Panel visuals are unverified; no text labels or recipe book.
3. Crafting grid state is not persisted (inventory is).
4. No crafting UI scaling, drag/drop, or recipe unlocks.
5. ARM64 hardware performance and Bedrock parity remain **NOT VERIFIED**.