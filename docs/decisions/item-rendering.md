# ADR-0038 — Dropped-item rendering (Phase 7g)

**Date:** 2026-11-15
**Status:** ACCEPTED INCREMENT — dropped items render as textured cubes through the shared world pipeline.
**Scope:** `bread_render::item`, RenderWorld item buffer, Game item mesh, Android upload, golden.

---

## 1. Evidence

| Item | Class |
|---|---|
| Dropped items are visible in-world | PRD gameplay / observable Bedrock behavior |
| Cube item visual with block atlas tile | BREAD-defined presentation |
| Vanilla item models, merging, hand rendering | UNKNOWN / not implemented |

No Bedrock model parity is claimed.

---

## 2. Implementation

- `build_item_mesh` creates six-face cubes (0.3 blocks) in world space using
  the shared `Vertex` format and a block atlas tile.
- `RenderWorld::set_items` uploads a combined item mesh; `draw_store` draws it
  with the opaque pipeline, atlas/camera bind groups and depth testing before
  the HUD.
- `Game::item_mesh` maps authoritative item entities to item instances using
  `BlockArt` face UVs; Android uploads the mesh each frame.
- `items_320x180.png` golden covers the render path; item mesh tests assert
  vertex/index counts and bounds.

---

## 3. Validation

- **404** workspace tests (+3), **10/10** samples-gated, **32/32** goldens
  (prior 31 unchanged + items), Clippy/fmt clean.
- Clean-room APKs: arm64 `4d2afd47…`, x86_64 `dc69545f…`; 44-file audit;
  AVD harness 4/4.
- AVD smoke test exercises the app with item rendering available; visual item
  comparison against Bedrock is not claimed.

## 4. Limitations

1. Items are flat cubes with a single tile; no vanilla item models or rotation.
2. No item merging/stacking visuals, pickup animation, or shadows.
3. Item mesh is rebuilt/uploaded each frame; no caching by item revision.
4. ARM64 hardware performance and Bedrock visual parity remain **NOT VERIFIED**.