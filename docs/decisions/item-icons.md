# ADR-0031 — Atlas-sampled hotbar item icons (Phase 7d)

**Date:** 2026-11-15
**Status:** ACCEPTED INCREMENT — real block-atlas icons in the HUD; not vanilla item-model rendering.
**Scope:** `bread-render::ui`, UI icon pipeline, `Game::hud_overlay`, HUD golden.

---

## 1. Evidence

| Item | Class |
|---|---|
| Block face UVs come from the same atlas/BlockArt used by world rendering | VERIFIED_IMPLEMENTATION |
| Icon shape = block's up-face tile (flat quad) | BREAD-defined simplification |
| Vanilla item models, held-item transforms, icon lighting/overlays | **UNKNOWN / not implemented** |

No vanilla item-model parity is claimed.

---

## 2. Implementation

- `UiOverlay` now carries solid rectangles and atlas-sampled icons
  (`UiIcon` with normalized screen rect + atlas UVs + tint).
- `icon_vertices` expands icons to textured quads; deterministic vertex/index
  order.
- New `UI_ICON_WGSL` pipeline:
  - samples the shared albedo atlas/sampler bind group;
  - top-left normalized positions, depth ignored, alpha blending;
  - drawn after solid HUD rectangles, before the count digits.
- `Game::hud_overlay` draws each occupied slot's up-face tile inside the slot
  (placeholder colour remains underneath/fallback) and keeps count digits on
  top.
- Icons are re-uploaded only when the overlay changes.

---

## 3. Validation

- **368** workspace tests (+2), **10/10** samples-gated, **30/30** goldens
  (all prior 29 unchanged; HUD golden intentionally regenerated with icons),
  Clippy/fmt clean.
- Icon vertex/UV expansion test; icon WGSL parse/validation test.
- AVD x86_64: harness 4/4; screenshot shows atlas-sampled stack icons and
  count digits.
- Clean-room reproducible APKs: arm64 `c81a08a0…`, x86_64 `4821929b…`;
  44-file BREAD-only asset audit.

## 4. Limitations

1. Icons are flat top-face atlas tiles, not vanilla item models/isometric icons.
2. No held-item/hand rendering or item transforms.
3. No per-item overlays (damage, enchantment, durability bars).
4. Count digits use a 3×5 BREAD bitmap font, not vanilla UI scaling/fonts.
5. ARM64 hardware performance and Bedrock visual parity remain **NOT VERIFIED**.
